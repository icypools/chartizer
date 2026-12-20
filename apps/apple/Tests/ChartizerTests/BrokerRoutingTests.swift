import XCTest
@testable import Chartizer

/// How the connected brokers are routed (BrokerHub's order, on / off and statuses, BrokerFirstProvider's fallback loop,
/// the served-by record behind the chart's source label), recorded from the Swift hub before it moved to the core
/// (fixtures/brokers/routing-swift.json; BROKER_ROUTING_RECORD=1 writes it). Each scenario: the brokers with fake
/// credentials, their order and which are off, the canned answers (the adapters' recorded ones, some refused), then a
/// sequence of calls: quotes, bars, an option chain, search. Recorded per call: the result, what the free feed was
/// asked for, the requests sent, then each symbol's served-by record and each broker's status. Fake credentials only,
/// no network, no Keychain.
final class BrokerRoutingTests: XCTestCase {
    typealias Route = (String, Int, String)

    static func routes(_ name: String) -> [Route] {
        let rec = (try? JSONSerialization.jsonObject(with: Data(contentsOf: BrokerRecordTests.fixtureDir.appendingPathComponent("swift-recorded.json")))) as? [String: Any]
        let c = ((rec?["cases"] as? [[String: Any]]) ?? []).first { ($0["name"] as? String) == name }
        return ((c?["routes"] as? [[Any]]) ?? []).map { r in (r[0] as! String, (r[1] as! NSNumber).intValue, r[2] as! String) }
    }

    static let creds: [BrokerID: [String: String]] = [.tradier: ["token": "fake-token"], .alpaca: ["keyID": "fake-key-id", "secret": "fake-secret"]]

    /// The expiry the recording's chain has (the fake brokers' first, 2026-12-18): asked for by date, so the test
    /// doesn't turn on the day it runs ("the nearest expiry" moved on once that day passed).
    static let recordedExpiry = Date(timeIntervalSince1970: 1_797_627_600)

    /// The free feed: fixed answers, every request noted.
    final class Free: DataProvider, @unchecked Sendable {
        private let lock = NSLock()
        private var seen: [String] = []
        var asked: [String] { lock.withLock { seen } }
        func reset() { lock.withLock { seen = [] } }
        func quotes(symbols: [String]) async throws -> [String: Quote] {
            lock.withLock { seen.append("quotes " + symbols.sorted().joined(separator: ",")) }
            return Dictionary(uniqueKeysWithValues: symbols.map { ($0, Quote(price: 100, previousClose: 99)) })
        }
        func bars(symbol: String, interval: Interval) async throws -> [Bar] {
            lock.withLock { seen.append("bars \(symbol) \(interval.rawValue)") }
            return [Bar(time: Date(timeIntervalSince1970: 1_700_000_000), open: 1, high: 2, low: 0.5, close: 1.5, volume: 10)]
        }
    }

    struct Scenario {
        let name: String
        let brokers: [BrokerID]
        let order: [BrokerID]
        let off: Set<BrokerID>
        let routes: [Route]
        let calls: [[String: Any]]
    }

    static func scenarios() -> [Scenario] {
        let tradier = routes("tradier.quotes"), alpaca = routes("alpaca.quotes")
        let syms = ["AAPL", "SPY", "/ESZ6", "BRK.B", "COINBASE:BTC-USD", "ES1!"]
        let all: [[String: Any]] = [["call": "quotes", "symbols": syms], ["call": "bars", "symbol": "AAPL", "interval": "D"],
                                    ["call": "bars", "symbol": "AAPL", "interval": "5m"], ["call": "bars", "symbol": "ES1!", "interval": "D"],
                                    ["call": "chain", "symbol": "AAPL"], ["call": "search", "query": "aap l"]]
        return [
            Scenario(name: "none", brokers: [], order: [], off: [], routes: [], calls: all),
            Scenario(name: "tradier", brokers: [.tradier], order: [], off: [], routes: tradier, calls: all),
            Scenario(name: "alpaca-first", brokers: [.tradier, .alpaca], order: [.alpaca, .tradier], off: [], routes: alpaca + tradier, calls: all),
            Scenario(name: "tradier-first", brokers: [.tradier, .alpaca], order: [.tradier, .alpaca], off: [], routes: tradier + alpaca, calls: all),
            Scenario(name: "tradier-off", brokers: [.tradier, .alpaca], order: [.tradier, .alpaca], off: [.tradier], routes: tradier + alpaca, calls: all),
            Scenario(name: "tradier-401", brokers: [.tradier, .alpaca], order: [.tradier, .alpaca], off: [],
                     routes: [("/markets/quotes", 401, "Invalid Access Token")] + tradier + alpaca, calls: all + all),
            Scenario(name: "alpaca-500", brokers: [.alpaca, .tradier], order: [.alpaca, .tradier], off: [],
                     routes: [("/v2/stocks", 500, "oops")] + tradier, calls: all),
        ]
    }

    /// Runs a scenario through today's hub and BrokerFirstProvider.
    static func run(_ s: Scenario) async -> [String: Any] {
        BrokerSecrets.store = MemorySecretStore()
        BrokerRecordTests.forgetTokens()
        let hub = BrokerHub.shared
        for b in BrokerID.allCases { hub.disconnect(b) }
        for b in s.brokers { BrokerCredentials(values: creds[b]!).save(b) }
        let rec = BrokerRecordTests.Recorder(s.routes)
        let saved = hub.transport
        hub.transport = rec
        defer { hub.transport = saved }
        if !s.order.isEmpty { hub.order = s.order + BrokerID.allCases.filter { !s.order.contains($0) } }
        hub.disabled = s.off
        let free = Free()
        let p = BrokerFirstProvider(fallback: free)
        var steps: [[String: Any]] = []
        var seen = 0
        var symbols: Set<String> = []
        for c in s.calls {
            free.reset()
            var o: [String: Any] = ["call": c]
            do {
                switch c["call"] as! String {
                case "quotes":
                    let syms = c["symbols"] as! [String]
                    symbols.formUnion(syms)
                    o["result"] = BrokerRecordTests.enc(try await p.quotes(symbols: syms))
                case "bars":
                    let sym = c["symbol"] as! String
                    symbols.insert(sym)
                    o["result"] = BrokerRecordTests.enc(try await p.bars(symbol: sym, interval: Interval(rawValue: c["interval"] as! String)!))
                case "chain":
                    let sym = c["symbol"] as! String
                    symbols.insert(sym)
                    o["result"] = (await hub.optionChain(sym, expiry: Self.recordedExpiry, rate: 0.04)).map(BrokerRecordTests.enc) ?? NSNull()
                default:
                    o["result"] = BrokerRecordTests.enc(await hub.search(c["query"] as! String))
                }
            } catch { o["error"] = BrokerRecordTests.errorText(error) }
            o["free"] = free.asked
            let reqs = rec.requests
            o["requests"] = reqs[seen...].map { ($0["method"] as? String ?? "") + " " + ($0["url"] as? String ?? "") }
            seen = reqs.count
            o["served"] = Dictionary(uniqueKeysWithValues: symbols.sorted().map { (k: String) -> (String, Any) in
                (k, Dictionary(uniqueKeysWithValues: hub.sources(k).map { ($0.key.rawValue, $0.value) }))
            })
            o["label"] = Dictionary(uniqueKeysWithValues: symbols.sorted().map { (k: String) -> (String, Any) in (k, hub.label(k) ?? NSNull()) })
            o["status"] = Dictionary(uniqueKeysWithValues: BrokerID.allCases.map { ($0.rawValue, hub.status($0).label) })
            o["active"] = ["quotes", "bars", "options", "search"].map { (c: String) -> [String] in
                hub.active(BrokerCapability(rawValue: c)!).map(\.broker.rawValue)
            }
            steps.append(o)
        }
        for b in BrokerID.allCases { hub.disconnect(b) }
        hub.order = Defaults.dataSources.compactMap(BrokerID.init(rawValue:))
        hub.disabled = []
        BrokerSecrets.store = MemorySecretStore()
        return ["name": s.name, "steps": steps]
    }

    /// The Swift hub never cleared its served-by record on a disconnect, so the recording carries the previous
    /// scenario's records into the next until a call replaces them; the core drops a broker's records when it is
    /// disconnected. Those carried-over records (absent now, equal to an earlier scenario's) are taken out of
    /// the recording, and its labels made again from what is left (the Swift label's rule).
    static func withoutLeaks(_ want: [[String: Any]], got: [Any]) -> [Any] {
        var prev: [String: [String: String]] = [:]
        return want.enumerated().map { (k: Int, sc: [String: Any]) -> Any in
            var sc = sc
            let gotSteps = ((got[k] as? [String: Any])?["steps"] as? [[String: Any]]) ?? []
            let steps = ((sc["steps"] as? [[String: Any]]) ?? []).enumerated().map { (i: Int, st: [String: Any]) -> [String: Any] in
                var st = st
                var served = (st["served"] as? [String: [String: String]]) ?? [:]
                let now = (gotSteps.indices.contains(i) ? gotSteps[i]["served"] as? [String: [String: String]] : nil) ?? [:]
                for (sym, caps) in served {
                    for (cap, v) in caps where now[sym]?[cap] == nil && prev[sym]?[cap] == v { served[sym]?[cap] = nil }
                }
                st["served"] = served
                return st
            }
            for (sym, caps) in (steps.last?["served"] as? [String: [String: String]]) ?? [:] { prev[sym, default: [:]].merge(caps) { _, b in b } }
            sc["steps"] = steps
            return sc
        }
    }

    /// The free feed's records and the labels set aside for the comparison: the Swift hub noted Yahoo only while a
    /// broker was in play and showed no label without one; the core notes it always, and the chart's source label
    /// (chartizer_data::source) always names the source. The labels are checked against that rule on their own
    /// (`labelRule`). With `got` (for the recording): where the free feed served a capability now, the recording's
    /// older record for it (a broker that had stopped serving, kept because the Swift hub noted nothing then) goes too.
    static func withoutFreeFeed(_ v: Any, got: [Any]? = nil) -> Any {
        guard let list = v as? [Any] else { return v }
        return list.enumerated().map { (k: Int, sc: Any) -> Any in
            guard var o = sc as? [String: Any] else { return sc }
            let gotSteps = (((got.flatMap { $0.indices.contains(k) ? $0[k] : nil }) as? [String: Any])?["steps"] as? [[String: Any]]) ?? []
            o["steps"] = ((o["steps"] as? [[String: Any]]) ?? []).enumerated().map { (i: Int, st: [String: Any]) -> [String: Any] in
                var st = st
                let now = (gotSteps.indices.contains(i) ? gotSteps[i]["served"] as? [String: [String: String]] : nil) ?? [:]
                let served = (st["served"] as? [String: [String: String]]) ?? [:]
                st["served"] = Dictionary(uniqueKeysWithValues: served.map { (sym: String, caps: [String: String]) -> (String, [String: String]) in
                    (sym, caps.filter { $0.value != "Yahoo" && now[sym]?[$0.key] != "Yahoo" })
                }).filter { !$0.value.isEmpty }
                st["label"] = nil
                return st
            }
            return o
        }
    }

    /// Each step's labels follow from what served each symbol: the quote's source, then the history's when it
    /// differs (Yahoo where nothing is noted); no session in these recordings.
    static func labelRule(_ got: [Any]) -> [String] {
        var bad: [String] = []
        for sc in got {
            for st in (((sc as? [String: Any])?["steps"] as? [[String: Any]]) ?? []) {
                let served = (st["served"] as? [String: [String: String]]) ?? [:]
                for (sym, l) in (st["label"] as? [String: Any]) ?? [:] {
                    let caps = served[sym] ?? [:]
                    let q = caps["quotes"] ?? caps["bars"] ?? "Yahoo", h = caps["bars"] ?? "Yahoo"
                    let want = q == h ? q : "\(q) · \(h) history"
                    if l as? String != want, !(SymbolMap.cryptoProduct(sym) != nil || IndexCFD.family(sym) != nil) {
                        bad.append("\(sym): \(l) ≠ \(want)")
                    }
                }
            }
        }
        return bad
    }

    /// Request times (from the clock) and the order of symbols in a batch (Swift took them from a dictionary) set aside.
    static func normalized(_ v: Any) -> Any {
        guard let list = v as? [Any] else { return v }
        return list.map { (sc: Any) -> Any in
            guard var o = sc as? [String: Any] else { return sc }
            o["steps"] = ((o["steps"] as? [[String: Any]]) ?? []).map { (st: [String: Any]) -> [String: Any] in
                var st = st
                st["requests"] = ((st["requests"] as? [String]) ?? []).map { (r: String) -> String in
                    var parts = r.components(separatedBy: "&").map { (p: String) -> String in
                        if p.hasPrefix("start=") { return "start=*" }
                        return p
                    }
                    parts = parts.map { (p: String) -> String in
                        guard let eq = p.range(of: "symbols=") else { return p }
                        let syms = p[eq.upperBound...].components(separatedBy: ",").sorted().joined(separator: ",")
                        return String(p[..<eq.upperBound]) + syms
                    }
                    return parts.joined(separator: "&")
                }
                return st
            }
            return o
        }
    }

    func testRoutingAsSwiftDid() async throws {
        let file = BrokerRecordTests.fixtureDir.appendingPathComponent("routing-swift.json")
        var got: [Any] = []
        for s in Self.scenarios() { got.append(BrokerRecordTests.normal(await Self.run(s))) }
        if ProcessInfo.processInfo.environment["BROKER_ROUTING_RECORD"] == "1" {
            let d = try JSONSerialization.data(withJSONObject: ["scenarios": got], options: [.prettyPrinted, .sortedKeys])
            try d.write(to: file)
            return
        }
        let recorded = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])["scenarios"] as? [[String: Any]]
        var diffs: [String] = []
        BrokerRecordTests.diff("routing", Self.normalized(Self.withoutFreeFeed(Self.withoutLeaks(try XCTUnwrap(recorded), got: got), got: got)),
                               Self.normalized(Self.withoutFreeFeed(got)), &diffs)
        // Deliberate change since the recording: Tradier's refused token says so in its own words (reconnect.rs).
        diffs = BrokerRecordTests.withoutChanges(diffs, [(".status.tradier: Sign in again: the broker refused the sign-in (401) | Sign in again: Tradier refused the saved token", "clearer sign-in error")],
                                                 matches: { $0.hasSuffix($1) })
        // Brokers added since the recording (Public, Webull, TradeStation, moomoo): each status list has them, not connected.
        diffs.removeAll { d in ["public", "webull", "tradestation", "moomoo"].contains { d.hasSuffix(".status.\($0): nil | Optional(Not connected)") } }
        diffs += Self.labelRule(got)
        if !diffs.isEmpty { try? diffs.joined(separator: "\n").write(toFile: (ProcessInfo.processInfo.environment["ROUTING_DIFFS"] ?? "/dev/null"), atomically: true, encoding: .utf8) }
        XCTAssertEqual(diffs.count, 0, diffs.prefix(30).joined(separator: "\n"))
    }
}

/// The hub's brokers-first loop as the app ran it before the core's router took it over (router.rs, which the app uses
/// now): brokers first, in order, per capability; `fallback` for the rest. The scenarios' recordings were made with it.
struct BrokerFirstProvider: DataProvider {
    let fallback: DataProvider
    var hub: BrokerHub { .shared }

    /// The core's brokers-first calls (swift_broker.rs `brokerHubQuotes` / `brokerHubBars`), with the hub's state.
    private func routed(_ fn: String, _ args: [String: Any]) async -> [String: Any]? {
        hub.prepare()
        let r = await RustBroker.call(fn, args, transport: hub.transport)
        if let r { hub.applyState(r) }
        return r
    }

    func quotes(symbols: [String]) async throws -> [String: Quote] {
        var out = symbols.isEmpty ? [:] : RustBrokerClient.quotes(await routed("brokerHubQuotes", ["symbols": symbols]))
        let left = symbols.filter { out[$0] == nil }
        if !left.isEmpty {
            let q = try await fallback.quotes(symbols: left)
            for (s, v) in q { out[s] = v }
            for s in q.keys { hub.noteFallback(s, .quotes) }
        }
        return out
    }

    func bars(symbol: String, interval: Interval) async throws -> [Bar] {
        if let b = RustCore.bars(await routed("brokerHubBars", ["symbol": symbol, "interval": interval.rawValue])?["bars"]) { return b }
        let bars = try await fallback.bars(symbol: symbol, interval: interval)
        hub.noteFallback(symbol, .bars)
        return bars
    }

    func events(symbol: String) async throws -> [ChartEvent] { try await fallback.events(symbol: symbol) }
}
