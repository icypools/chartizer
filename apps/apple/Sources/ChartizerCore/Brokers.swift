import Foundation
import ChartizerFFI

// Brokerage accounts as market-data sources (read-only: no order endpoint is ever called or even written down here).
// The brokers, their page, order, status, routing, sign-ins and requests are the core's (chartizer_data::broker, through
// chartizer-ffi/src/broker_call.rs). Here: the secure store, the URLSession transport and the keep-alive's clock.

/// Where secrets are kept (the brokers' and the FRED key; the core names the items): the Keychain in the app; tests swap in
/// memory (`BrokerSecrets.store`), so a test never reads or writes a Keychain item.
protocol SecretStore: AnyObject, Sendable {
    func read(_ key: String) -> String?
    /// "" deletes the item. Why it couldn't, or nil.
    func write(_ key: String, _ value: String) -> String?
}

final class KeychainSecretStore: SecretStore, @unchecked Sendable {
    func read(_ key: String) -> String? { Keychain.read(key) }
    func write(_ key: String, _ value: String) -> String? { Keychain.write(key, value) }
}

/// Tests' store: a dictionary.
final class MemorySecretStore: SecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String: String] = [:]
    init(_ items: [String: String] = [:]) { self.items = items }
    func read(_ key: String) -> String? { lock.withLock { items[key] } }
    func write(_ key: String, _ value: String) -> String? { lock.withLock { items[key] = value.isEmpty ? nil : value }; return nil }
}

enum BrokerSecrets {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var current: any SecretStore = KeychainSecretStore()
    /// Swapping the store (tests) hands its secrets to the core.
    static var store: any SecretStore {
        get { lock.withLock { current } }
        set { lock.withLock { current = newValue }; BrokerHub.shared.load() }
    }
}

/// The way to the core's brokers: before a call it hands over the secrets (once) and prefs.json's order and on / off (when
/// they changed); after one it saves what the core changed and tells the views.
final class BrokerHub: @unchecked Sendable {
    static let shared = BrokerHub()
    /// Something shown changed: the list, a status, the prompt, what served a symbol.
    static let changed = Notification.Name("BrokerHubChanged")
    /// The brokers in use changed: prices should be loaded again.
    static let configChanged = Notification.Name("BrokerHubConfigChanged")
    private let lock = NSLock()
    private var loaded = false
    /// The order and off list last handed to the core, and the same as it answers them (nil: never yet).
    private var pushed: [[String]] = []
    private var known: NSDictionary?
    private var version: UInt64 = 0
    private var on: [String] = []
    private var ticking = false
    private var tickAsked = false
    private var sleeper: Task<Void, Never>?

    var order: [String] { LocalPrefs.shared.strings("data.sources") }
    var off: [String] { LocalPrefs.shared.strings("data.sources.off") }
    func set(order: [String], off: [String]) {
        LocalPrefs.shared.set(order, forKey: "data.sources")
        LocalPrefs.shared.set(off.isEmpty ? nil : off, forKey: "data.sources.off")
        prepare()
    }

    /// A call that needs no network.
    @discardableResult
    func ask(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any] {
        prepare()
        let r = RustCore.answer(fn, args)
        return saved(r, args)
    }

    /// A call that may wait for a broker, off the main thread.
    func run(_ fn: String, _ args: [String: Any] = [:]) async -> [String: Any] {
        prepare()
        return saved(await RustData.reply(fn, args) ?? [:], args)
    }

    /// The chart's source label (chartizer_data::source); nil for a formula or a portfolio.
    func label(_ symbol: String) -> String? { ask("sourceLabel", ["symbol": symbol])["label"] as? String }

    /// Before the core uses the brokers or FRED.
    func prepare() {
        _ = Self.transport
        let first = lock.withLock { () -> Bool in defer { loaded = true }; return !loaded }
        let o = order, d = off
        if lock.withLock({ () -> Bool in defer { pushed = [o, d] }; return pushed != [o, d] }) {
            apply(RustCore.answer("brokerOrder", ["order": o, "off": d]), pushing: true)
        }
        if first { load() }
    }

    /// Hands every stored secret to the core. In a test copy CHARTIZER_FAKE_ENDED=<broker id>[:dismissed] shows a sign-in the
    /// broker ended (dummy values).
    func load() {
        lock.withLock { loaded = true }
        var stored: [String: String] = [:]
        for a in RustCore.answer("brokerStores", [:])["accounts"] as? [String] ?? [] { stored[a] = BrokerSecrets.store.read(a) }
        let env = ProcessInfo.processInfo.environment
        let fake = env["CHARTIZER_DATA_DIR"] == nil ? nil : env["CHARTIZER_FAKE_ENDED"]
        apply(RustCore.answer("brokerLoad", ["stored": stored, "fakeEnded": fake ?? NSNull()]))
    }

    /// The answer, or what the core says when the Keychain refused its secrets.
    private func saved(_ r: [String: Any], _ args: [String: Any]) -> [String: Any] {
        guard let why = apply(r) else { return r }
        return RustCore.answer("brokerSaveFailed", ["broker": args["broker"] ?? NSNull(), "reason": why])
    }

    /// Takes the brokers' state in an answer (`hub` in a routed one): secrets to save, the order and on / off for prefs.json,
    /// and whether something shown changed. Why a secret couldn't be saved, or nil. `pushing`: the answer to our own order.
    @discardableResult
    func apply(_ r: [String: Any], pushing: Bool = false) -> String? {
        let h = r["hub"] as? [String: Any] ?? r
        var failed: String?
        for s in h.list("saves") { failed = BrokerSecrets.store.write(s.text("account"), s.text("secret")) ?? failed }
        guard let v = (h["version"] as? NSNumber)?.uint64Value, let prefs = h["prefs"] as? [String: Any] else { return failed }
        let now = h["on"] as? [String] ?? []
        let (write, moved, config) = lock.withLock { () -> (Bool, Bool, Bool) in
            guard v >= version else { return (false, false, false) }
            let new = prefs as NSDictionary
            defer { known = new; version = v; on = now }
            return (!pushing && known != nil && known != new, v != version, on != now)
        }
        if write { for (k, x) in prefs { LocalPrefs.shared.set(x is NSNull ? nil : x, forKey: k) } }
        if moved {
            Task { @MainActor in
                NotificationCenter.default.post(name: Self.changed, object: nil)
                if config { NotificationCenter.default.post(name: Self.configChanged, object: nil) }
            }
        }
        return failed
    }

    /// The keep-alive (the core's `brokerTick`): once at start, then as often as it says. Started once per app.
    func startKeepAlive() {
        guard lock.withLock({ () -> Bool in defer { ticking = true }; return !ticking }) else { return }
        Task.detached(priority: .utility) {
            while true { await self.sleep(await self.run("brokerTick")["nextTick"] as? Double ?? RustCore.pause) }
        }
    }

    /// Runs the keep-alive's next tick now (a gateway reconnect just started).
    func tickNow() { lock.withLock { tickAsked = true; sleeper?.cancel() } }

    private func sleep(_ seconds: Double) async {
        let t = lock.withLock { () -> Task<Void, Never>? in
            if !tickAsked { sleeper = Task { try? await Task.sleep(for: .seconds(seconds)) } }
            return tickAsked ? nil : sleeper
        }
        await t?.value
        lock.withLock { tickAsked = false; sleeper = nil }
    }

    // MARK: The core's requests, sent with URLSession

    private static let transport: Void = cz_broker_set_http(brokerHTTPCallback)

    /// The local gateway's (IBKR's) self-signed certificate is accepted for this computer only.
    private final class Trust: NSObject, URLSessionDelegate {
        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async
            -> (URLSession.AuthChallengeDisposition, URLCredential?) {
            guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
                  ["localhost", "127.0.0.1", "::1"].contains(challenge.protectionSpace.host), let t = challenge.protectionSpace.serverTrust
            else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(trust: t))
        }
    }
    private static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15
        c.urlCache = nil
        return URLSession(configuration: c, delegate: Trust(), delegateQueue: nil)
    }()

    fileprivate static func send(_ req: [String: Any]) async -> [String: Any] {
        guard let url = URL(string: req.text("url")) else { return ["error": "bad request"] }
        do {
            if req.text("method") == "WEBSOCKET" { return try await candles(url, req.text("body")) }
            var r = URLRequest(url: url)
            r.httpMethod = req.text("method")
            for h in req["headers"] as? [[String]] ?? [] where h.count == 2 { r.setValue(h[1], forHTTPHeaderField: h[0]) }
            r.httpBody = (req["body"] as? String).map { Data($0.utf8) }
            let (d, resp) = try await session.data(for: r)
            return ["status": (resp as? HTTPURLResponse)?.statusCode ?? 0, "body": String(decoding: d, as: UTF8.self)]
        } catch {
            return ["error": error.localizedDescription]
        }
    }

    /// tastytrade's candle socket: sends the core's messages and keeps what comes back as the core says (`brokerSocket`).
    private static func candles(_ url: URL, _ messages: String) async throws -> [String: Any] {
        let ws = session.webSocketTask(with: url)
        ws.resume()
        defer { ws.cancel(with: .normalClosure, reason: nil) }
        for m in try JSONDecoder().decode([String].self, from: Data(messages.utf8)) { try await ws.send(.string(m)) }
        var kept: [String] = []
        let start = Date()
        var last = start
        while true {
            // Up to a second for the next message.
            let m = try await withThrowingTaskGroup(of: String?.self) { g in
                g.addTask { if case .string(let s) = try await ws.receive() { return s }; return "" }
                g.addTask { try await Task.sleep(for: .seconds(1)); return nil }
                defer { g.cancelAll() }
                return try await g.next() ?? nil
            }
            let s = RustCore.answer("brokerSocket", ["message": m ?? NSNull(), "since": Date().timeIntervalSince(start),
                                                     "quiet": Date().timeIntervalSince(last), "got": !kept.isEmpty])
            if let why = s["refused"] as? String { return ["status": 401, "body": why] }
            if s["keep"] as? Bool == true, let m { kept.append(m); last = Date() }
            if s["done"] as? Bool == true { break }
        }
        return ["status": 200, "body": String(decoding: try JSONEncoder().encode(kept), as: UTF8.self)]
    }
}

/// Sends one of the core's requests (JSON) and answers `{"status","body"}` or `{"error"}` in a malloc'd string (the core frees
/// it). Runs on the data queue, never on Swift's cooperative threads; waits for the answer.
private let brokerHTTPCallback: @convention(c) (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? = { p in
    final class Box: @unchecked Sendable { var request: [String: Any] = [:]; var value: [String: Any] = [:] }
    let box = Box()
    box.request = p.flatMap { try? JSONSerialization.jsonObject(with: Data(bytes: $0, count: strlen($0))) as? [String: Any] } ?? [:]
    let done = DispatchSemaphore(value: 0)
    Task.detached {
        box.value = await BrokerHub.send(box.request)
        done.signal()
    }
    done.wait()
    let d = (try? JSONSerialization.data(withJSONObject: box.value)) ?? Data(#"{"error":"answer"}"#.utf8)
    return strdup(String(decoding: d, as: UTF8.self))
}
