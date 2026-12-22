import Foundation
import ChartizerFFI

// Brokerage accounts as market-data sources (read-only: no order endpoint is ever called or even written down here).
//
// The person connects whichever accounts they have, in Settings → Data sources, and puts them in order. For each
// capability (quotes, chart history, option chains, symbol search) the first connected broker that has it and carries
// the symbol serves it; when none does, or a request fails, Yahoo does, and the chart says which source served what.
// Keys and tokens live only in the Keychain (one item per broker), never in settings files or the repository.

enum BrokerID: String, CaseIterable, Codable, Sendable, Identifiable {
    case etrade, tastytrade, schwab, tradier, alpaca, ibkr, `public`, webull, tradestation, moomoo
    var id: String { rawValue }

    /// The brokers this device can use: IBKR's gateway and moomoo's OpenD run on a Mac, so the iPhone has the others.
    static var available: [BrokerID] {
        #if os(iOS)
        allCases.filter { $0 != .ibkr && $0 != .moomoo }
        #else
        allCases
        #endif
    }

    /// Titles, texts, capabilities and addresses: the core's (`BrokerId` in chartizer_data::broker, the Mac's wording).
    private var info: [String: Any] { RustBroker.info[rawValue] ?? [:] }
    var title: String { info["title"] as? String ?? rawValue }

    /// What this broker's market-data API offers.
    var capabilities: Set<BrokerCapability> {
        Set(((info["capabilities"] as? [String]) ?? []).compactMap { (s: String) -> BrokerCapability? in BrokerCapability(rawValue: s) })
    }

    /// One line for Settings: what the person needs and what they get.
    var blurb: String { info["blurb"] as? String ?? "" }

    /// How to get access, step by step (the ⓘ next to each broker).
    var setupSteps: [String] { info["steps"] as? [String] ?? [] }

    /// Where to start (opened in the browser).
    var setupURL: URL { URL(string: info["url"] as? String ?? "https://example.invalid")! }

    /// The setup form's fields (key, label, kind "text" | "secret", placeholder), sign-in flow and button texts, for
    /// the form BrokerSetup draws.
    var fields: [[String: String]] { info["fields"] as? [[String: String]] ?? [] }
    var signsInInBrowser: Bool { (info["flow"] as? String ?? "").hasPrefix("oauth") }
    /// Settings' texts that name the broker ("use", "helpTip", "disconnect"…; the core's `BrokerId::texts`).
    func text(_ key: String) -> String { (info["texts"] as? [String: String])?[key] ?? "" }
    var connectLabel: String { info["connectLabel"] as? String ?? W("connect") }
    var codeLabel: String { info["codeLabel"] as? String ?? "Address the browser ended on" }

    /// Whether the adapter has run against a live account (the core says; the others show a note in Settings).
    var testedLive: Bool { info["testedLive"] as? Bool ?? false }
}

enum BrokerCapability: String, CaseIterable, Codable, Sendable {
    case quotes, bars, options, search
    var title: String {
        switch self { case .quotes: "quotes"; case .bars: "chart history"; case .options: "option chains"; case .search: "symbol search" }
    }
}

enum BrokerStatus: Equatable, Sendable {
    case notSetUp
    case connected(until: Date?)
    case needsSignIn(String)
    case failed(String)

    var label: String {
        switch self {
        case .notSetUp: return "Not connected"
        case .connected(let d):
            guard let d else { return "Connected" }
            return "Connected until " + d.formatted(date: .omitted, time: .shortened)
        case .needsSignIn(let why): return "Sign in again: " + why
        case .failed(let why): return "Error: " + why
        }
    }
    var isConnected: Bool { if case .connected = self { return true }; return false }
}

enum BrokerError: LocalizedError {
    case unsupported, notConnected, auth(String), http(Int, String), bad(String)
    var errorDescription: String? {
        switch self {
        case .unsupported: "Not offered by this broker"
        case .notConnected: "Not connected"
        case .auth(let s): s
        case .http(let c, let s): "HTTP \(c)" + (s.isEmpty ? "" : ": \(s)")
        case .bad(let s): s
        }
    }
}

// MARK: - Keychain-held credentials

/// Where broker secrets are kept: the Keychain in the app; tests swap in memory (`BrokerSecrets.store`), so a test never
/// reads or writes a Keychain item.
protocol SecretStore: AnyObject, Sendable {
    func read(_ key: String) -> String?
    func write(_ key: String, _ value: String)
}

final class KeychainSecretStore: SecretStore, @unchecked Sendable {
    func read(_ key: String) -> String? { Keychain.read(key) }
    func write(_ key: String, _ value: String) { Keychain.write(key, value) }
}

/// Tests' store: a dictionary.
final class MemorySecretStore: SecretStore, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String: String] = [:]
    init(_ items: [String: String] = [:]) { self.items = items }
    func read(_ key: String) -> String? { lock.withLock { items[key] } }
    func write(_ key: String, _ value: String) { lock.withLock { items[key] = value.isEmpty ? nil : value } }
}

enum BrokerSecrets {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var current: any SecretStore = KeychainSecretStore()
    /// Swapping the store (tests) hands its credentials to the core's hub.
    static var store: any SecretStore {
        get { lock.withLock { current } }
        set { lock.withLock { current = newValue }; BrokerHub.shared.reloadCredentials(); FREDKey.load() }
    }
}

/// The person's FRED API key (Settings → Data Sources): one Keychain item, "fred.key", next to the brokers'
/// "broker.<id>" items, handed to the core (fred.rs), which tries FRED's free download first and its API with this key
/// when the download fails. Never shown again once saved, and not readable or settable through AI control.
enum FREDKey {
    static let item = "fred.key"
    private static let lock = NSLock()
    nonisolated(unsafe) private static var loaded = false

    /// Reads the Keychain item into the core (again after tests swap the store).
    static func load() {
        let k = BrokerSecrets.store.read(item) ?? ""
        _ = RustCore.call("fredSetKey", ["key": k])
        lock.withLock { loaded = true }
    }
    /// Once, before the first request that may need it.
    static func ensureLoaded() {
        if !lock.withLock({ loaded }) { load() }
    }
    /// Saves (or with "" removes) the key and hands it to the core.
    static func set(_ key: String) {
        let k = key.trimmingCharacters(in: .whitespacesAndNewlines)
        BrokerSecrets.store.write(item, k)
        _ = RustCore.call("fredSetKey", ["key": k])
        lock.withLock { loaded = true }
    }
    static var status: [String: Any] {
        ensureLoaded()
        return RustCore.call("fredStatus", [:]) ?? [:]
    }
    static var isSet: Bool { status["hasKey"] as? Bool ?? false }
}

/// Everything a broker needs to sign requests, stored as one Keychain item ("broker.<id>"). Free-form keys because each
/// broker has its own (consumer key and secret, OAuth tokens, an API token…).
struct BrokerCredentials: Codable, Sendable, Equatable {
    var values: [String: String] = [:]
    subscript(_ k: String) -> String? {
        get { values[k].flatMap { $0.isEmpty ? nil : $0 } }
        set { values[k] = newValue }
    }

    static func load(_ b: BrokerID) -> BrokerCredentials {
        guard let s = BrokerSecrets.store.read("broker.\(b.rawValue)"), let d = s.data(using: .utf8),
              let c = try? JSONDecoder().decode(BrokerCredentials.self, from: d) else { return BrokerCredentials() }
        return c
    }
    /// Writes the Keychain item; `push`: hand it to the core's hub too (false when the core made the change).
    func save(_ b: BrokerID, push: Bool = true) {
        let s = (try? JSONEncoder().encode(self)).flatMap { String(data: $0, encoding: .utf8) } ?? ""
        BrokerSecrets.store.write("broker.\(b.rawValue)", values.isEmpty ? "" : s)
        if push { BrokerHub.shared.pushCredential(b) }
    }
}

// MARK: - HTTP (injectable for tests)

protocol HTTPTransport: Sendable {
    func data(for request: URLRequest) async throws -> (Data, URLResponse)
}

struct URLSessionTransport: HTTPTransport {
    static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15
        c.urlCache = nil
        return URLSession(configuration: c)
    }()
    func data(for request: URLRequest) async throws -> (Data, URLResponse) { try await Self.session.data(for: request) }
}

// MARK: - Adapters

protocol BrokerAdapter: Sendable {
    var broker: BrokerID { get }
    /// Quotes by broker symbol (the hub translates Chartizer symbols first).
    func quotes(_ symbols: [String]) async throws -> [String: Quote]
    func bars(_ symbol: String, interval: Interval) async throws -> [Bar]
    func optionChain(underlying: String, chartSymbol: String, expiry: Date?, rate: Double) async throws -> OptionChain
    func search(_ query: String) async throws -> [SearchHit]
}

extension BrokerAdapter {
    func bars(_ symbol: String, interval: Interval) async throws -> [Bar] { throw BrokerError.unsupported }
    func optionChain(underlying: String, chartSymbol: String, expiry: Date?, rate: Double) async throws -> OptionChain { throw BrokerError.unsupported }
    func search(_ query: String) async throws -> [SearchHit] { throw BrokerError.unsupported }
}

// MARK: - Hub: order, status, routing

/// The connected brokers, their order and status, and which source served what (for the chart's source label): the
/// core's hub (chartizer_data::broker, through swift_broker.rs). This keeps the Keychain (each broker's credential is
/// handed to the core when it is loaded or saved, and what the core changes is written back), prefs.json's order and
/// on / off, the URLSession transport and the change notifications.
final class BrokerHub: @unchecked Sendable {
    static let shared = BrokerHub()
    static let changed = Notification.Name("BrokerHubChanged")
    /// Order, on / off, a new connection or a disconnection: data should be loaded again.
    static let configChanged = Notification.Name("BrokerHubConfigChanged")
    private let lock = NSLock()
    private var version: UInt64 = 0
    private var connected: Set<BrokerID> = []
    private var pushedOrder: [String]?
    private var synced = false
    /// The transport of the hub's own requests (tests swap the network).
    var transport: any HTTPTransport = URLSessionTransport()
    let keepAlive = KeepAliveClock()

    // Order and on / off: prefs.json "data.sources" (synced with the other preferences), default Defaults.dataSources.
    var order: [BrokerID] {
        get {
            var o = LocalPrefs.shared.strings("data.sources").compactMap(BrokerID.init(rawValue:))
            for b in BrokerID.allCases where !o.contains(b) { o.append(b) }
            return o
        }
        set { LocalPrefs.shared.set(newValue.map(\.rawValue), forKey: "data.sources"); syncOrder(); notify(config: true) }
    }
    /// The brokers switched off, as saved ("data.sources.off"). A broker that isn't connected is off whatever this
    /// says: `isOn` is the core's rule (connected and not switched off).
    var disabled: Set<BrokerID> {
        get { Set(LocalPrefs.shared.strings("data.sources.off").compactMap(BrokerID.init(rawValue:))) }
        set { LocalPrefs.shared.set(newValue.isEmpty ? nil : newValue.map(\.rawValue).sorted(), forKey: "data.sources.off"); syncOrder(); notify(config: true) }
    }

    /// On: connected and not switched off (the core's rule; every broker ships off, as none is connected).
    func isOn(_ b: BrokerID) -> Bool { Self.ids(core("brokerHubStatus"), "on").contains(b) }

    /// Connected: only then can its switch be used (Connect or Sign in is how one that isn't switches on).
    func isConnected(_ b: BrokerID) -> Bool { Self.ids(core("brokerHubStatus"), "connected").contains(b) }

    /// The "Connected" section: the brokers set up on this device (a sign-in the broker ended included), in the
    /// person's order. Only these are ranked and moved (the core's rule).
    var ranked: [BrokerID] { Self.ids(core("brokerHubStatus"), "ranked").filter { BrokerID.available.contains($0) } }

    /// The "Not connected" section: the rest, unranked.
    var unranked: [BrokerID] {
        let r = Set(ranked)
        return order.filter { BrokerID.available.contains($0) && !r.contains($0) }
    }

    /// The person's switch; the core refuses on for a broker that isn't connected (the error's text, else nil).
    @discardableResult
    func setOn(_ b: BrokerID, _ on: Bool) -> String? {
        let r = core("brokerHubSetEnabled", ["broker": b.rawValue, "on": on])
        if let off = r?["off"] as? [String] {
            let d = Set(off.compactMap(BrokerID.init(rawValue:)))
            if d != disabled { disabled = d }
        }
        return r?["error"] as? String
    }

    /// Reset to defaults: the shipped order and every broker switched off (connections are kept).
    func resetSwitches() {
        order = Defaults.dataSources.compactMap(BrokerID.init(rawValue:))
        disabled = Set(BrokerID.allCases)
    }

    private static func ids(_ r: [String: Any]?, _ k: String) -> Set<BrokerID> {
        Set((((r?["hub"] as? [String: Any])?[k] as? [String]) ?? []).compactMap(BrokerID.init(rawValue:)))
    }

    /// A hub call (no network: answered at once).
    @discardableResult
    fileprivate func core(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any]? {
        ensureSynced()
        let r = RustCore.call(fn, args)
        if let r { apply(r) }
        return r
    }

    /// A routed call: it waits for the brokers, so it runs on the broker queue.
    fileprivate func routed(_ fn: String, _ args: [String: Any]) async -> [String: Any]? {
        ensureSynced()
        syncOrder()
        let r = await RustBroker.call(fn, args, transport: transport)
        if let r { apply(r) }
        return r
    }

    /// Before the core routes with the brokers: credentials and order handed over.
    func prepare() { ensureSynced(); syncOrder() }

    /// The hub's state in a routed call's reply (credentials to save, notifications).
    func applyState(_ r: [String: Any]) { apply(r) }

    /// The core's credentials and order, once (and again whenever the secret store is swapped: tests).
    private func ensureSynced() {
        guard lock.withLock({ () -> Bool in let first = !synced; synced = true; return first }) else { return }
        syncOrder()
        reloadCredentials()
    }

    private func syncOrder() {
        let o = order.map(\.rawValue), off = disabled.map(\.rawValue).sorted()
        let key = o + ["|"] + off
        guard lock.withLock({ () -> Bool in let c = pushedOrder != key; pushedOrder = key; return c }) else { return }
        if let r = RustCore.call("brokerHubOrder", ["order": o, "off": off]) { apply(r) }
    }

    /// Hands every broker's credential from the secret store to the core (IBKR's only on the Mac).
    func reloadCredentials() {
        lock.withLock { synced = true }
        for b in BrokerID.allCases { pushCredential(b) }
    }

    /// The credential as saved now (with the Tradier token earlier versions kept in their own item).
    fileprivate func pushCredential(_ b: BrokerID) {
        var c = BrokerCredentials.load(b)
        if b == .tradier, c["token"] == nil, let legacy = BrokerSecrets.store.read("tradier"), !legacy.isEmpty { c["token"] = legacy }
        let cred: Any = BrokerID.available.contains(b) && !c.values.isEmpty ? c.values : NSNull()
        if let r = RustCore.call("brokerHubCredential", ["broker": b.rawValue, "credential": cred]) { apply(r) }
    }

    /// After a hub call: credentials to write back, and notifications when something shown changed.
    private func apply(_ r: [String: Any]) {
        guard let h = r["hub"] as? [String: Any] else { return }
        for (id, v) in (h["saves"] as? [String: [String: String]]) ?? [:] {
            if let b = BrokerID(rawValue: id) { BrokerCredentials(values: v).save(b, push: false) }
        }
        // A connection or sign-in switched these on in the core: saved with the other preferences.
        let on = Set(((h["switchedOn"] as? [String]) ?? []).compactMap(BrokerID.init(rawValue:)))
        if !on.isEmpty, !disabled.isDisjoint(with: on) { disabled = disabled.subtracting(on) }
        let v = (h["version"] as? NSNumber)?.uint64Value ?? 0
        let now = Set(((h["status"] as? [String: [String: Any]]) ?? [:]).compactMap { (k: String, s: [String: Any]) -> BrokerID? in
            s["kind"] as? String == "connected" ? BrokerID(rawValue: k) : nil
        })
        let (moved, grew) = lock.withLock { () -> (Bool, Bool) in
            let m = v != version, g = !now.isSubset(of: connected)
            version = v; connected = now
            return (m, g)
        }
        if moved { notify(config: grew) }
    }

    static func status(_ s: [String: Any]?) -> BrokerStatus {
        let text = s?["text"] as? String ?? ""
        switch s?["kind"] as? String {
        case "connected": return .connected(until: (s?["until"] as? NSNumber).map { Date(timeIntervalSince1970: $0.doubleValue) })
        case "needsSignIn": return .needsSignIn(text)
        case "failed": return .failed(text)
        default: return .notSetUp
        }
    }

    func status(_ b: BrokerID) -> BrokerStatus {
        Self.status(((core("brokerHubStatus")?["hub"] as? [String: Any])?["status"] as? [String: [String: Any]])?[b.rawValue])
    }

    func setStatus(_ b: BrokerID, _ s: BrokerStatus) {
        var o: [String: Any]
        switch s {
        case .notSetUp: o = ["kind": "notSetUp"]
        case .connected(let d): o = ["kind": "connected"]; if let d { o["until"] = d.timeIntervalSince1970 }
        case .needsSignIn(let w): o = ["kind": "needsSignIn", "text": w]
        case .failed(let w): o = ["kind": "failed", "text": w]
        }
        core("brokerHubSetStatus", ["broker": b.rawValue, "status": o])
    }

    /// The adapter for a broker with credentials on this device, else nil.
    func adapter(_ b: BrokerID) -> (any BrokerAdapter)? {
        Self.makeAdapter(b, credentials: BrokerCredentials.load(b), transport: transport)
    }

    /// The adapter for given credentials (tests pass fake ones and a recording transport).
    static func makeAdapter(_ b: BrokerID, credentials c: BrokerCredentials, transport: any HTTPTransport) -> (any BrokerAdapter)? {
        #if os(iOS)
        if b == .ibkr || b == .moomoo { return nil }
        #endif
        return RustBrokerClient(b, credentials: c, transport: transport)
    }

    /// Connected, switched-on brokers offering `cap`, in the person's order (the core's choice).
    func active(_ cap: BrokerCapability) -> [any BrokerAdapter] {
        syncOrder()
        let ids = (core("brokerHubActive", ["cap": cap.rawValue])?["brokers"] as? [String]) ?? []
        return ids.compactMap { BrokerID(rawValue: $0).flatMap(adapter) }
    }

    func sources(_ symbol: String) -> [BrokerCapability: String] {
        let m = (core("brokerHubSources", ["symbol": symbol])?["sources"] as? [String: String]) ?? [:]
        return Dictionary(uniqueKeysWithValues: m.compactMap { (k: String, v: String) -> (BrokerCapability, String)? in BrokerCapability(rawValue: k).map { ($0, v) } })
    }

    /// The free feed served `symbol` for `cap` (for the source label).
    func noteFallback(_ symbol: String, _ cap: BrokerCapability) {
        core("brokerHubNoteFallback", ["symbol": symbol, "cap": cap.rawValue])
    }

    func disconnect(_ b: BrokerID) {
        BrokerCredentials().save(b, push: false)
        RustBroker.forget(b)
        core("brokerHubDisconnect", ["broker": b.rawValue])
        notify(config: true)
    }

    fileprivate func notify(config: Bool = false) {
        Task { @MainActor in
            NotificationCenter.default.post(name: Self.changed, object: nil)
            if config { NotificationCenter.default.post(name: Self.configChanged, object: nil) }
        }
    }

    /// The broker's symbol for a Chartizer symbol, or nil when it doesn't carry it (the core's rules; IBKR: US stocks,
    /// ETFs and indices, looked up by conid in the adapter).
    static func brokerSymbol(_ s: String, _ b: BrokerID) -> String? {
        RustCore.call("brokerSymbol", ["broker": b.rawValue, "symbol": s, "now": Date().timeIntervalSince1970])?["symbol"] as? String
    }

}

// MARK: - Sign-ins that end (the core's broker/reconnect.rs; this keeps the loop, the Keychain writes and the browser)

extension BrokerHub {
    /// The phones leave out IBKR (its gateway runs on a computer).
    static var mobile: Bool { !Platform.isMac }

    /// The one "Reconnect <broker>" prompt to show now (a sign-in the broker ended, not dismissed), else nil:
    /// {"broker","title","text","detail","button","finish" ("paste"|"auto"|"form"),"codeLabel","waiting"}.
    func reconnectPrompt() -> [String: Any]? {
        core("brokerHubPrompt", ["mobile": Self.mobile])?["prompt"] as? [String: Any]
    }

    /// "E*TRADE not connected" once the prompt for a sign-in the broker ended was closed, else nil: the red mark
    /// on the chart's source label (BrokerWarning).
    func disconnectedWarning() -> String? {
        core("brokerHubPrompt", ["mobile": Self.mobile])?["warning"] as? String
    }

    /// Closed until the broker ends a later sign-in (kept in the Keychain item by the core).
    func dismissPrompt(_ b: BrokerID) {
        core("brokerHubDismissPrompt", ["broker": b.rawValue, "mobile": Self.mobile])
        notify()
    }

    /// "connected", "needsReconnect" or "neverConnected" (Settings and AI control, read-only).
    func signIn(_ b: BrokerID) -> String {
        switch status(b) {
        case .notSetUp: return "neverConnected"
        case .needsSignIn: return "needsReconnect"
        default: return "connected"
        }
    }

    /// Reconnect, step 1, with the keys already saved: {"finish","authorizeUrl"?,"prompt","codeLabel"?} or {"error"}.
    func beginReconnect(_ b: BrokerID) async -> [String: Any] {
        let r = await routed("brokerHubReconnect", ["broker": b.rawValue]) ?? ["error": "The broker call failed"]
        if r["finish"] as? String == "auto" { kickKeepAlive() }
        return r
    }

    /// Settings' form for a key or gateway broker: checked, connected and switched on by the core.
    func connect(_ b: BrokerID, values: [String: String]) async -> (ok: Bool, said: String) {
        connected(b, await routed("brokerHubConnect", ["broker": b.rawValue, "values": values]))
    }

    /// Settings' form for a sign-in in the browser, step 1: {"authorizeUrl","prompt"} or {"error"}.
    func beginSignIn(_ b: BrokerID, values: [String: String]) async -> [String: Any] {
        await routed("brokerHubBeginOAuth", ["broker": b.rawValue, "values": values]) ?? ["error": "The broker call failed"]
    }

    /// Step 2 of a sign-in or a reconnect: what the broker's page gave back.
    func finishSignIn(_ b: BrokerID, code: String) async -> (ok: Bool, said: String) {
        connected(b, await routed("brokerHubFinishOAuth", ["broker": b.rawValue, "code": code]))
    }

    /// The new credential goes to the Keychain; the core has it, connected and switched on. What to say, or the error.
    private func connected(_ b: BrokerID, _ r: [String: Any]?) -> (ok: Bool, said: String) {
        if let c = r?["credential"] as? [String: String] { BrokerCredentials(values: c).save(b, push: false) }
        notify(config: true)
        let ok = r?["ok"] as? Bool == true
        return (ok, r?[ok ? "message" : "error"] as? String ?? (ok ? "" : "The broker call failed"))
    }

    /// The keep-alive (E*TRADE's renewal, IBKR's tickle, a gateway reconnect noticed): once at start, then as often as
    /// the core says (a minute, a few seconds while a gateway reconnect waits). Started once per app.
    func startKeepAlive() {
        guard keepAlive.start() else { return }
        Task.detached(priority: .utility) {
            while !Task.isCancelled {
                if self.keepAlive.due() {
                    let r = await self.routed("brokerHubTick", ["mobile": BrokerHub.mobile])
                    self.keepAlive.next((r?["nextTick"] as? NSNumber)?.doubleValue ?? 60)
                }
                await self.keepAlive.sleepUntilDue()
            }
        }
    }

    /// Runs the keep-alive's next tick now.
    func kickKeepAlive() { keepAlive.next(0) }
}

/// When the keep-alive runs next.
final class KeepAliveClock: @unchecked Sendable {
    private let lock = NSLock()
    private var started = false
    private var at = Date.distantPast
    func start() -> Bool { lock.withLock { let first = !started; started = true; return first } }
    func due() -> Bool { lock.withLock { Date() >= at } }
    private var sleeper: Task<Void, Never>?
    func next(_ seconds: Double) {
        let s = lock.withLock { at = Date().addingTimeInterval(max(0, seconds)); return sleeper }
        s?.cancel()
    }
    /// Sleeps until the next tick is due (woken early by `next`): no wake-ups in between.
    func sleepUntilDue() async {
        let t = lock.withLock { () -> Task<Void, Never> in
            let wait = max(0.05, at.timeIntervalSinceNow)
            let t = Task<Void, Never> { try? await Task.sleep(for: .seconds(wait)) }
            sleeper = t
            return t
        }
        await t.value
    }
}

extension BrokerHub {
    /// The chart's source label (chartizer_data::source): "Yahoo · pre-market", "E*TRADE · after hours · Yahoo
    /// history", "Coinbase · BTC/USD · spot · live"; nil for a formula or a portfolio.
    func label(_ symbol: String) -> String? {
        let prefs: [String: Any] = ["crypto.feeds": LocalPrefs.shared.stringMap("crypto.feeds"), "index.feeds": LocalPrefs.shared.stringMap("index.feeds")]
        return core("brokerHubSources", ["symbol": symbol, "prefs": prefs])?["label"] as? String
    }

    /// The option chain from the first connected broker that has one for this symbol, priced.
    func optionChain(_ symbol: String, expiry: Date?, rate: Double) async -> OptionChain? {
        var a: [String: Any] = ["symbol": symbol, "rate": rate]
        if let expiry { a["expiry"] = expiry.timeIntervalSince1970 }
        guard let c = (await routed("brokerHubChain", a))?["chain"] as? [String: Any] else { return nil }
        let b = order.first { $0.title == c["source"] as? String } ?? .tradier
        var chain = RustBrokerClient.chain(c, chartSymbol: symbol, rate: rate, broker: b)
        chain.price()
        return chain
    }

    func search(_ q: String) async -> [SearchHit] {
        RustBrokerClient.hits(await routed("brokerHubSearch", ["query": q]))
    }
}

// MARK: - The core's adapters (swift_broker.rs)

/// Brokers run in the Rust core: it builds every request and reads every answer; this shell sends the requests with
/// URLSession (or a test's transport) and keeps the Keychain, the browser and the paste-back screen. The core's calls
/// block while a request is out, so they run on a queue of their own, never on Swift's cooperative threads; each request
/// is answered there through the call's transport.
enum RustBroker {
    static let queue = DispatchQueue(label: "chartizer.broker", qos: .userInitiated, attributes: .concurrent)
    private static let lock = NSLock()
    nonisolated(unsafe) private static var transports: [Int: any HTTPTransport] = [:]
    nonisolated(unsafe) private static var nextID = 0
    /// Tests replay a recording made at a given time.
    nonisolated(unsafe) static var nowOverride: Double?

    private static let installed: Bool = {
        cz_broker_set_http(brokerHTTPCallback)
        return true
    }()

    static func transport(_ id: Int) -> (any HTTPTransport)? { lock.withLock { transports[id] } }

    /// A broker call through the core with this transport.
    static func call(_ fn: String, _ args: [String: Any], transport: any HTTPTransport) async -> [String: Any]? {
        _ = installed
        let id = lock.withLock { () -> Int in nextID += 1; transports[nextID] = transport; return nextID }
        defer { lock.withLock { transports[id] = nil } }
        var a = args
        a["call"] = id
        if a["now"] == nil { a["now"] = lock.withLock { nowOverride } ?? Date().timeIntervalSince1970 }
        let req = a
        return await withCheckedContinuation { (cont: CheckedContinuation<[String: Any]?, Never>) in
            queue.async { cont.resume(returning: RustCore.call(fn, req)) }
        }
    }

    /// Titles, texts and capabilities by broker id.
    static let info: [String: [String: Any]] = {
        let list = (RustCore.call("brokerInfo", [:])?["brokers"] as? [[String: Any]]) ?? []
        var out: [String: [String: Any]] = [:]
        for b in list { if let id = b["id"] as? String { out[id] = b } }
        return out
    }()

    static func usable(_ b: BrokerID, _ c: BrokerCredentials) -> Bool {
        RustCore.call("brokerUsable", ["broker": b.rawValue, "credential": c.values])?["usable"] as? Bool ?? false
    }

    /// Drops a broker's in-memory access tokens (disconnect).
    static func forget(_ b: BrokerID) { _ = RustCore.call("brokerForget", ["broker": b.rawValue]) }

    static func error(_ e: [String: Any]) -> Error {
        let text = e["text"] as? String ?? ""
        switch e["kind"] as? String {
        case "auth": return BrokerError.auth(text)
        case "http": return BrokerError.http((e["code"] as? NSNumber)?.intValue ?? 0, text)
        case "unsupported": return BrokerError.unsupported
        case "notConnected": return BrokerError.notConnected
        case "network": return TransportFailure(text: text)
        default: return BrokerError.bad(text)
        }
    }

    /// Runs a call and turns a broker error into a thrown one.
    static func run(_ fn: String, _ args: [String: Any], transport: any HTTPTransport) async throws -> [String: Any] {
        guard let r = await call(fn, args, transport: transport) else { throw BrokerError.bad("The broker call failed") }
        if let e = r["brokerError"] as? [String: Any] { throw error(e) }
        return r
    }
}

/// A request that got no answer (network, TLS): its own words.
struct TransportFailure: LocalizedError {
    let text: String
    var errorDescription: String? { text }
}

/// Sends one of the core's requests (JSON) through the call's transport and answers `{"status","body"}` or `{"error"}`
/// in a malloc'd string (the core frees it). Runs on RustBroker.queue; waits for the transport.
private let brokerHTTPCallback: @convention(c) (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? = { p in
    func answer(_ o: [String: Any]) -> UnsafeMutablePointer<CChar>? {
        let d = (try? JSONSerialization.data(withJSONObject: o)) ?? Data(#"{"error":"answer"}"#.utf8)
        return strdup(String(decoding: d, as: UTF8.self))
    }
    guard let p, let req = (try? JSONSerialization.jsonObject(with: Data(bytes: p, count: strlen(p)))) as? [String: Any],
          let urlText = req["url"] as? String, let url = URL(string: urlText) else { return answer(["error": "bad request"]) }
    let callID = (req["call"] as? NSNumber)?.intValue ?? -1
    var chosen: any HTTPTransport = RustBroker.transport(callID) ?? (callID == 0 ? BrokerHub.shared.transport : URLSessionTransport())
    // The hub's requests to IBKR's gateway on this Mac (self-signed certificate).
    if callID == 0, chosen is URLSessionTransport, ["localhost", "127.0.0.1", "::1"].contains(url.host ?? "") { chosen = LocalGatewayTransport() }
    let transport = chosen
    final class Box: @unchecked Sendable { var value: [String: Any] = ["error": "no answer"] }
    let box = Box()
    let done = DispatchSemaphore(value: 0)
    // tastytrade's DXLink candles: the core's messages out, the FEED_DATA messages back (the websocket stays here).
    if req["method"] as? String == "WEBSOCKET" {
        let msgs = ((req["body"] as? String).flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [String]) ?? []
        Task.detached {
            do {
                let texts = try await DXLinkCandles.fetch(url: url, messages: msgs)
                let d = (try? JSONSerialization.data(withJSONObject: texts)) ?? Data("[]".utf8)
                box.value = ["status": 200, "body": String(decoding: d, as: UTF8.self)]
            } catch BrokerError.auth(let why) {
                box.value = ["status": 401, "body": why]
            } catch {
                box.value = ["error": error.localizedDescription]
            }
            done.signal()
        }
        done.wait()
        return answer(box.value)
    }
    var r = URLRequest(url: url)
    r.httpMethod = req["method"] as? String ?? "GET"
    for h in (req["headers"] as? [[String]]) ?? [] where h.count == 2 { r.setValue(h[1], forHTTPHeaderField: h[0]) }
    if let b = req["body"] as? String { r.httpBody = Data(b.utf8) }
    let request = r
    Task.detached {
        do {
            let (d, resp) = try await transport.data(for: request)
            box.value = ["status": (resp as? HTTPURLResponse)?.statusCode ?? 0, "body": String(decoding: d, as: UTF8.self)]
        } catch {
            box.value = ["error": error.localizedDescription]
        }
        done.signal()
    }
    done.wait()
    return answer(box.value)
}

/// One adapter for every broker: the core's.
struct RustBrokerClient: BrokerAdapter {
    let broker: BrokerID
    let credentials: BrokerCredentials
    let transport: any HTTPTransport

    init?(_ b: BrokerID, credentials c: BrokerCredentials, transport t: any HTTPTransport) {
        var c = c
        // Also picks up the Tradier token saved by earlier versions (Keychain item "tradier").
        if b == .tradier, c["token"] == nil, let legacy = BrokerSecrets.store.read("tradier"), !legacy.isEmpty { c["token"] = legacy }
        guard RustBroker.usable(b, c) else { return nil }
        broker = b; credentials = c
        transport = b == .ibkr && t is URLSessionTransport ? LocalGatewayTransport() : t
    }

    private func run(_ fn: String, _ args: [String: Any]) async throws -> [String: Any] {
        var a = args
        a["broker"] = broker.rawValue
        a["credential"] = credentials.values
        guard let r = await RustBroker.call(fn, a, transport: transport) else { throw BrokerError.bad("The broker call failed") }
        // E*TRADE: the last use, saved in the Keychain when the core says so (only for the token still saved).
        if let t = r["saveLastUse"] as? String {
            var c = BrokerCredentials.load(broker)
            if c["token"] == credentials["token"] { c["lastUse"] = t; c.save(broker) }
        }
        if let e = r["brokerError"] as? [String: Any] { throw RustBroker.error(e) }
        return r
    }

    func quotes(_ symbols: [String]) async throws -> [String: Quote] {
        Self.quotes(try await run("brokerQuotes", ["symbols": symbols]))
    }

    /// Settings' Test Connection: "Connected: SPY 512.30".
    func test() async throws -> String { try await run("brokerTest", [:])["message"] as? String ?? "" }

    /// The quotes in a broker call's answer.
    static func quotes(_ r: [String: Any]?) -> [String: Quote] {
        var out: [String: Quote] = [:]
        for (s, v) in (r?["quotes"] as? [String: [String: Any]]) ?? [:] {
            guard let p = RustCore.num(v["p"]), let c = RustCore.num(v["c"]) else { continue }
            out[s] = Quote(price: p, previousClose: c, ext: RustCore.num(v["x"]), extLabel: v["xl"] as? String,
                           time: RustCore.num(v["t"]), extTime: RustCore.num(v["xt"]), session: v["s"] as? String)
        }
        return out
    }

    func bars(_ symbol: String, interval: Interval) async throws -> [Bar] {
        guard broker.capabilities.contains(.bars) else { throw BrokerError.unsupported }
        if broker == .tastytrade {
            // DXLink: the core gives the address and the messages; the websocket stays here.
            let plan = try await run("brokerDxlinkPlan", ["symbol": symbol, "interval": interval.rawValue])
            guard let u = (plan["url"] as? String).flatMap(URL.init(string:)), let msgs = plan["messages"] as? [String] else {
                throw BrokerError.bad("No DXLink token")
            }
            let texts = try await DXLinkCandles.fetch(url: u, messages: msgs)
            let r = try await run("brokerDxlinkBars", ["messages": texts, "interval": interval.rawValue])
            return RustCore.bars(r["bars"]) ?? []
        }
        let r = try await run("brokerBars", ["symbol": symbol, "interval": interval.rawValue])
        return RustCore.bars(r["bars"]) ?? []
    }

    func optionChain(underlying: String, chartSymbol: String, expiry: Date?, rate: Double) async throws -> OptionChain {
        guard broker.capabilities.contains(.options) else { throw BrokerError.unsupported }
        var a: [String: Any] = ["underlying": underlying, "chartSymbol": chartSymbol, "rate": rate]
        if let expiry { a["expiry"] = expiry.timeIntervalSince1970 }
        let r = try await run("brokerChain", a)
        guard let c = r["chain"] as? [String: Any] else { throw BrokerError.bad("No chain") }
        return Self.chain(c, chartSymbol: chartSymbol, rate: rate, broker: broker)
    }

    /// The chain in a broker call's answer.
    static func chain(_ c: [String: Any], chartSymbol: String, rate: Double, broker: BrokerID) -> OptionChain {
        func contract(_ d: [String: Any]) -> OptionContract? {
            guard let id = d["id"] as? String, let k = RustCore.num(d["strike"]), let e = RustCore.num(d["expiry"]) else { return nil }
            return OptionContract(id: id, right: (d["right"] as? String) == "C" ? .call : .put, strike: k,
                                  expiry: Date(timeIntervalSince1970: e), bid: RustCore.num(d["bid"]), ask: RustCore.num(d["ask"]),
                                  last: RustCore.num(d["last"]), change: RustCore.num(d["change"]),
                                  volume: (d["volume"] as? NSNumber)?.intValue, openInterest: (d["openInterest"] as? NSNumber)?.intValue,
                                  sourceIV: RustCore.num(d["sourceIV"]))
        }
        let calls = ((c["calls"] as? [[String: Any]]) ?? []).compactMap(contract)
        let puts = ((c["puts"] as? [[String: Any]]) ?? []).compactMap(contract)
        let expiries = ((c["expiries"] as? [Any]) ?? []).compactMap { (x: Any) -> Date? in RustCore.num(x).map { Date(timeIntervalSince1970: $0) } }
        return OptionChain(symbol: c["symbol"] as? String ?? chartSymbol, underlying: RustCore.num(c["underlying"]) ?? 0,
                           expiries: expiries, expiry: Date(timeIntervalSince1970: RustCore.num(c["expiry"]) ?? 0),
                           calls: calls, puts: puts, source: c["source"] as? String ?? broker.title, asOf: Date(), rate: rate,
                           yield: 0, model: .bsm, multiplier: RustCore.num(c["multiplier"]) ?? 100)
    }

    func search(_ query: String) async throws -> [SearchHit] {
        guard broker.capabilities.contains(.search) else { throw BrokerError.unsupported }
        return Self.hits(try await run("brokerSearch", ["query": query]))
    }

    /// The hits in a broker call's answer.
    static func hits(_ r: [String: Any]?) -> [SearchHit] {
        ((r?["hits"] as? [[String]]) ?? []).compactMap { (h: [String]) -> SearchHit? in
            h.count == 4 ? SearchHit(symbol: h[0], name: h[1], exchange: h[2], kind: h[3]) : nil
        }
    }
}
