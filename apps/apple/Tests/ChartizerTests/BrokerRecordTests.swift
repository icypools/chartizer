import XCTest
import CryptoKit
@testable import Chartizer

/// What the broker adapters send and what they make of the answers, for every broker, recorded from the Swift adapters
/// before their logic moved to the Rust core (fixtures/brokers/swift-recorded.json, written by this test's recording
/// mode at commit 0c733ca, the last with the Swift adapters). Each case: the canned answers (dummy values from
/// core/chartizer-data/tests/fixtures/broker, or inline), the requests made (method, URL, headers with every secret
/// replaced by a short hash, body), the parsed result or error, and for the sign-in flows what was saved. The test
/// replays every case through today's adapters (the core's, through RustBrokerClient and the sign-in wrappers) at the
/// recorded time and wants the same: 0 differences. Fake credentials only, no network, no Keychain (BrokerSecrets is a
/// dictionary here). The core checks itself against the same file (core/chartizer-data/tests/broker_swift.rs,
/// swift_broker.rs).
final class BrokerRecordTests: XCTestCase {
    static let fixtureDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("fixtures/brokers")
    static let cannedDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../../../core/chartizer-data/tests/fixtures/broker").standardizedFileURL

    static func canned(_ name: String) -> String {
        (try? String(contentsOf: cannedDir.appendingPathComponent(name), encoding: .utf8)) ?? "{}"
    }

    /// Answers by URL fragment (the first route whose fragment is in the URL wins); records every request.
    final class Recorder: HTTPTransport, @unchecked Sendable {
        let routes: [(String, Int, String)]
        private let lock = NSLock()
        private var seen: [[String: Any]] = []
        init(_ routes: [(String, Int, String)]) { self.routes = routes }
        var requests: [[String: Any]] { lock.withLock { seen } }
        func data(for request: URLRequest) async throws -> (Data, URLResponse) {
            let url = request.url?.absoluteString ?? ""
            lock.withLock { seen.append(BrokerRecordTests.describe(request)) }
            guard let r = routes.first(where: { url.contains($0.0) }) else { throw URLError(.cannotFindHost) }
            return (Data(r.2.utf8), HTTPURLResponse(url: request.url!, statusCode: r.1, httpVersion: nil, headerFields: nil)!)
        }
    }

    static func hash(_ s: String) -> String {
        "<h:" + SHA256.hash(data: Data(s.utf8)).prefix(4).map { String(format: "%02x", $0) }.joined() + ">"
    }

    /// Secrets masked: Authorization values hashed (OAuth 1: each parameter, the nonce, time and signature starred),
    /// Alpaca's key headers hashed, form bodies' secret fields hashed.
    static func maskHeader(_ k: String, _ v: String) -> String {
        if k.lowercased() == "authorization" {
            if v.hasPrefix("OAuth ") {
                let parts = v.dropFirst(6).split(separator: ",").map { p -> String in
                    let kv = p.split(separator: "=", maxSplits: 1).map(String.init)
                    guard kv.count == 2 else { return String(p) }
                    if ["oauth_nonce", "oauth_timestamp", "oauth_signature"].contains(kv[0]) { return kv[0] + "=*" }
                    if ["realm", "oauth_signature_method", "oauth_version"].contains(kv[0]) { return String(p) }
                    return kv[0] + "=" + hash(kv[1])
                }
                return "OAuth " + parts.joined(separator: ",")
            }
            let sp = v.split(separator: " ", maxSplits: 1).map(String.init)
            return sp.count == 2 ? sp[0] + " " + hash(sp[1]) : hash(v)
        }
        if k.lowercased().hasPrefix("apca-api-") { return hash(v) }
        return v
    }

    static func maskBody(_ s: String) -> String {
        s.split(separator: "&").map { p -> String in
            let kv = p.split(separator: "=", maxSplits: 1).map(String.init)
            guard kv.count == 2, ["refresh_token", "client_secret", "code", "access_token"].contains(kv[0]) else { return String(p) }
            return kv[0] + "=" + hash(kv[1])
        }.joined(separator: "&")
    }

    static func describe(_ r: URLRequest) -> [String: Any] {
        let headers = (r.allHTTPHeaderFields ?? [:]).sorted { $0.key < $1.key }.map { [$0.key, maskHeader($0.key, $0.value)] }
        var o: [String: Any] = ["method": r.httpMethod ?? "GET", "url": r.url?.absoluteString ?? "", "headers": headers]
        if let b = r.httpBody { o["body"] = maskBody(String(decoding: b, as: UTF8.self)) }
        return o
    }

    // MARK: Results as JSON

    static func enc(_ q: [String: Quote]) -> Any {
        Dictionary(uniqueKeysWithValues: q.map { (k: String, v: Quote) -> (String, Any) in
            (k, ["price": v.price, "previousClose": v.previousClose, "ext": v.ext as Any? ?? NSNull(), "extLabel": v.extLabel as Any? ?? NSNull()])
        })
    }
    static func enc(_ b: [Bar]) -> Any {
        b.map { (x: Bar) -> [Any] in [x.time.timeIntervalSince1970, x.open, x.high, x.low, x.close, x.volume].map(num) }
    }
    /// JSON has no NaN or infinity: those are written as text.
    static func num(_ d: Double) -> Any { d.isFinite ? d : String(describing: d) }
    static func opt(_ d: Double?) -> Any { d.map(num) ?? NSNull() }
    static func opt(_ d: Int?) -> Any { d.map { $0 as Any } ?? NSNull() }
    static func enc(_ c: OptionContract) -> Any {
        ["id": c.id, "right": c.right.rawValue, "strike": c.strike, "expiry": c.expiry.timeIntervalSince1970, "bid": opt(c.bid),
         "ask": opt(c.ask), "last": opt(c.last), "change": opt(c.change), "volume": opt(c.volume), "openInterest": opt(c.openInterest),
         "sourceIV": opt(c.sourceIV)] as [String: Any]
    }
    static func enc(_ c: OptionChain) -> Any {
        ["symbol": c.symbol, "underlying": c.underlying, "expiries": c.expiries.map(\.timeIntervalSince1970),
         "expiry": c.expiry.timeIntervalSince1970, "calls": c.calls.map(enc), "puts": c.puts.map(enc), "source": c.source,
         "rate": c.rate, "multiplier": c.multiplier] as [String: Any]
    }
    static func enc(_ h: [SearchHit]) -> Any {
        h.map { (x: SearchHit) -> [String] in [x.symbol, x.name, x.exchange, x.kind] }
    }

    // MARK: Cases

    struct Case {
        let name: String, broker: BrokerID, call: String
        let creds: [String: String]
        let routes: [(String, Int, String)]
        let args: [String: Any]
    }

    static let tastyToken = #"{"access_token":"fake-access","expires_in":900}"#

    static func errorText(_ e: Error) -> String {
        switch e {
        case BrokerError.auth(let s): return "auth: " + s
        case BrokerError.http(let c, let s): return "http \(c): " + s
        case BrokerError.bad(let s): return "bad: " + s
        case BrokerError.unsupported: return "unsupported"
        case BrokerError.notConnected: return "notConnected"
        default: return "other: " + e.localizedDescription
        }
    }

    /// One case through the adapters as they are now; nil adapter → "no adapter".
    static func run(_ c: Case, now: Date) async -> [String: Any] {
        let rec = Recorder(c.routes)
        forgetTokens()
        var o: [String: Any] = ["name": c.name, "broker": c.broker.rawValue, "call": c.call, "args": c.args,
                                "now": now.timeIntervalSince1970, "creds": c.creds,
                                "routes": c.routes.map { (r: (String, Int, String)) -> [Any] in [r.0, r.1, r.2] }]
        guard let a = BrokerHub.makeAdapter(c.broker, credentials: BrokerCredentials(values: c.creds), transport: rec) else {
            o["error"] = "no adapter"; return o
        }
        do {
            switch c.call {
            case "quotes": o["result"] = enc(try await a.quotes(c.args["symbols"] as! [String]))
            case "bars":
                o["result"] = enc(try await a.bars(c.args["symbol"] as! String, interval: Interval(rawValue: c.args["interval"] as! String)!))
            case "chain":
                let ex = (c.args["expiry"] as? Double).map { Date(timeIntervalSince1970: $0) }
                o["result"] = enc(try await a.optionChain(underlying: c.args["underlying"] as! String, chartSymbol: c.args["chartSymbol"] as! String,
                                                          expiry: ex, rate: c.args["rate"] as! Double))
            default: o["result"] = enc(try await a.search(c.args["query"] as! String))
            }
        } catch { o["error"] = errorText(error) }
        o["requests"] = rec.requests
        return o
    }

    /// Access tokens, conids and E*TRADE's notes were forgotten before each recorded case; IBKR's once-a-minute
    /// keep-alive was not.
    static func forgetTokens() {
        for p in ["schwab:", "tastytrade:", "ibkr:conid:", "etrade:"] { _ = RustCore.call("brokerForget", ["prefix": p]) }
    }

    /// Differences between two JSON values: numbers as doubles; Schwab's startDate / endDate within 5 s and saved
    /// times within 2 s (Swift read the clock at request time, the core takes the call's).
    /// Deliberate changes since the recording (the start of the difference, why); the same list as the core's
    /// broker_swift.rs and swift_broker.rs tests. Each must still differ, so a stale entry fails too.
    static let changed: [(String, String)] = [
        // No clock gate (owner: "don't hard code any times"): E*TRADE's answer says when a sign-in has ended.
        ("etrade.quotes.staleDay.", "the end of a sign-in comes from E*TRADE's answer, not the clock"),
        // The setup texts describe the keep-alive and the Reconnect prompt.
        ("blurbs etrade.blurb:", "Reconnect prompt"),
        ("blurbs etrade.steps[3]:", "Reconnect prompt"),
        ("blurbs ibkr.steps[3]:", "keep-alive and Reconnect"),
        ("blurbs schwab.blurb:", "Reconnect prompt"),
        ("blurbs schwab.steps[3]:", "Reconnect prompt"),
        // Sub-day bars start on the clock (an hour bar on the hour, not at the session's 9:30).
        ("tradier.bars.1h.result[0][0]:", "clock-aligned bars"),
        ("tradier.bars.4h.result[0][0]:", "clock-aligned bars"),
        ("schwab.bars.4h.result[0][0]:", "clock-aligned bars"),
        ("schwab.bars.4h.result[1][0]:", "clock-aligned bars"),
    ]

    /// `diffs` without those starting with a `changed` entry; an entry that no longer differs is itself a difference.
    static func withoutChanges(_ diffs: [String], _ changed: [(String, String)], matches: (String, String) -> Bool = { $0.hasPrefix($1) }) -> [String] {
        var out = diffs.filter { d in !changed.contains { matches(d, $0.0) } }
        for (p, why) in changed where !diffs.contains(where: { matches($0, p) }) {
            out.append("\(p) is listed as changed (\(why)) but matches the recording")
        }
        return out
    }

    static func diff(_ path: String, _ a: Any?, _ b: Any?, _ out: inout [String]) {
        switch (a, b) {
        case (let x as NSNumber, let y as NSNumber) where !(x is NSString):
            if x.doubleValue != y.doubleValue && !(x.doubleValue.isNaN && y.doubleValue.isNaN) { out.append("\(path): \(x) | \(y)") }
        case (let x as [String: Any], let y as [String: Any]):
            for k in Set(x.keys).union(y.keys) { diff(path + "." + k, x[k], y[k], &out) }
        case (let x as [Any], let y as [Any]):
            guard x.count == y.count else { out.append("\(path): \(x.count) items | \(y.count)"); return }
            for (i, (p, q)) in zip(x, y).enumerated() { diff("\(path)[\(i)]", p, q, &out) }
        case (let x as String, let y as String):
            guard x != y else { return }
            let savedTime: Bool = path.hasSuffix("lastUse") || path.hasSuffix("refreshIssued")
            if savedTime, let p = Double(x), let q = Double(y), abs(p - q) <= 2 { return }
            if sameButClock(x, y) { return }
            out.append("\(path): \(x) | \(y)")
        case (nil, nil), (is NSNull, is NSNull), (nil, is NSNull), (is NSNull, nil): break
        default: out.append("\(path): \(String(describing: a)) | \(String(describing: b))")
        }
    }

    static func sameButClock(_ a: String, _ b: String) -> Bool {
        let pa = a.split(separator: "?", maxSplits: 1).map(String.init), pb = b.split(separator: "?", maxSplits: 1).map(String.init)
        guard pa.count == 2, pb.count == 2, pa[0] == pb[0] else { return false }
        let xa = pa[1].split(separator: "&").map(String.init), xb = pb[1].split(separator: "&").map(String.init)
        guard xa.count == xb.count else { return false }
        return zip(xa, xb).allSatisfy { (p: String, q: String) -> Bool in
            if p == q { return true }
            let kp = p.split(separator: "=", maxSplits: 1).map(String.init), kq = q.split(separator: "=", maxSplits: 1).map(String.init)
            guard kp.count == 2, kq.count == 2, kp[0] == kq[0], ["startDate", "endDate"].contains(kp[0]),
                  let m = Int64(kp[1]), let n = Int64(kq[1]) else { return false }
            return abs(m - n) <= 5000
        }
    }

    /// Round-trips through JSON so both sides have the same types.
    static func normal(_ o: Any) -> Any {
        (try? JSONSerialization.jsonObject(with: JSONSerialization.data(withJSONObject: o, options: [.fragmentsAllowed]), options: [.fragmentsAllowed])) ?? o
    }

    override func setUp() { BrokerSecrets.store = MemorySecretStore() }

    /// Through the Mac's own wrapper: a NaN DXLink volume is 0. Canned answers only, no broker contacted.
    func testDXLinkNaNVolume() async throws {
        let feed = Self.canned("dxlink_feed.json")
        let r = try await RustBroker.run("brokerDxlinkBars", ["messages": [feed], "interval": Interval.d1.rawValue], transport: Recorder([]))
        let bars = try XCTUnwrap(RustCore.bars(r["bars"]))
        XCTAssertEqual(bars.count, 2)
        XCTAssertEqual(bars[1].volume, 0, "a NaN volume is 0")
        XCTAssertEqual(bars[0].volume, 48_000_000)
    }

    func testRecordedBrokerBehaviour() async throws {
        let file = Self.fixtureDir.appendingPathComponent("swift-recorded.json")
        let rec = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        let cases = try XCTUnwrap(rec["cases"] as? [[String: Any]])
        XCTAssertEqual(cases.count, 53)
        var diffs: [String] = []
        defer { RustBroker.nowOverride = nil }
        for c in cases {
            let name = c["name"] as! String
            let now = c["now"] as! Double
            RustBroker.nowOverride = now
            let routes = (c["routes"] as! [[Any]]).map { (r: [Any]) -> (String, Int, String) in (r[0] as! String, (r[1] as! NSNumber).intValue, r[2] as! String) }
            let one = Case(name: name, broker: BrokerID(rawValue: c["broker"] as! String)!, call: c["call"] as! String,
                           creds: c["creds"] as! [String: String], routes: routes, args: c["args"] as! [String: Any])
            let got = Self.normal(await Self.run(one, now: Date(timeIntervalSince1970: now))) as! [String: Any]
            for k in ["result", "error", "requests"] { Self.diff(name + "." + k, c[k], got[k], &diffs) }
        }
        // "signIns" (connecting and signing in) is replayed through the core: swift_broker.rs.
        let pure = try XCTUnwrap(rec["pure"] as? [String: Any])
        for (s, m) in (pure["brokerSymbol"] as? [String: [String: Any]]) ?? [:] {
            for (b, want) in m {
                Self.diff("brokerSymbol \(s) \(b)", want, BrokerHub.brokerSymbol(s, BrokerID(rawValue: b)!) as Any? ?? NSNull(), &diffs)
            }
        }
        for (b, t) in (pure["blurbs"] as? [String: Any]) ?? [:] {
            let id = BrokerID(rawValue: b)!
            let caps = BrokerCapability.allCases.filter { id.capabilities.contains($0) }.map(\.rawValue)
            let got: [String: Any] = ["title": id.title, "blurb": id.blurb, "steps": id.setupSteps, "url": id.setupURL.absoluteString, "caps": caps]
            Self.diff("blurbs \(b)", t, got, &diffs)
        }
        let statuses: [BrokerStatus] = [.notSetUp, .connected(until: nil), .needsSignIn("why"), .failed("boom")]
        Self.diff("statusLabels", pure["statusLabels"], statuses.map(\.label), &diffs)
        diffs = Self.withoutChanges(diffs, Self.changed)
        for d in diffs.prefix(40) { print("broker difference: " + d) }
        XCTAssertEqual(diffs.count, 0, "differences from the recorded Swift adapters: \(diffs.prefix(10))")
    }
}
