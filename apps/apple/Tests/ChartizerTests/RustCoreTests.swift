import XCTest
import SwiftUI
@testable import Chartizer

/// The Rust core against the Swift code's recorded answers on the same inputs: `swift test --filter RustCoreTests`.
/// Every Swift function that wraps a Rust call must return the Rust core's answer, and the Rust answers must match
/// what the Swift copies returned when they still existed (the digests below; they were equal to the last bit, Apple's
/// libm on both sides).
final class RustCoreTests: XCTestCase {
    var checked: [String: Int] = [:]
    var failures: [String] = []

    /// Where the Swift copy was asked once (its inputs are built with it): the wrapper, the Rust core's answer.
    func swiftOnly<T>(_ f: () -> T) -> T { f() }

    @nonobjc func same(_ a: Double, _ b: Double) -> Bool { a.bitPattern == b.bitPattern || (a.isNaN && b.isNaN) }
    @nonobjc func same(_ a: Double?, _ b: Double?) -> Bool {
        switch (a, b) { case (nil, nil): true; case let (x?, y?): same(x, y); default: false }
    }
    @nonobjc func same(_ a: [Double], _ b: [Double]) -> Bool { a.count == b.count && zip(a, b).allSatisfy { same($0, $1) } }
    @nonobjc func same(_ a: [Bar], _ b: [Bar]) -> Bool {
        a.count == b.count && zip(a, b).allSatisfy {
            same($0.time.timeIntervalSince1970, $1.time.timeIntervalSince1970) && $0.time == $1.time && same($0.open, $1.open)
                && same($0.high, $1.high) && same($0.low, $1.low) && same($0.close, $1.close) && same($0.volume, $1.volume)
        }
    }
    @nonobjc func same(_ a: OptionGreeks, _ b: OptionGreeks) -> Bool {
        same([a.delta, a.gamma, a.theta, a.vega, a.rho], [b.delta, b.gamma, b.theta, b.vega, b.rho])
    }
    @nonobjc func same(_ a: StudyOutput, _ b: StudyOutput) -> Bool {
        a.lines.count == b.lines.count && zip(a.lines, b.lines).allSatisfy { x, y in
            x.name == y.name && same(x.values, y.values) && x.colorHex == y.colorHex && x.style == y.style
                && same(Double(x.width), Double(y.width)) && x.colors == y.colors && x.hidden == y.hidden
        } && same(a.levels, b.levels) && same(a.range?.0, b.range?.0) && same(a.range?.1, b.range?.1)
            && a.fills.count == b.fills.count && zip(a.fills, b.fills).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 && $0.2 == $1.2 }
            && a.levelFill == b.levelFill && a.precision == b.precision && a.note == b.note && a.noteDetail == b.noteDetail
    }
    @nonobjc func same(_ a: VPProfile?, _ b: VPProfile?) -> Bool {
        switch (a, b) {
        case (nil, nil): return true
        case let (x?, y?):
            return x.start == y.start && x.end == y.end && same(x.lo, y.lo) && same(x.step, y.step) && x.poc == y.poc && x.vaLow == y.vaLow
                && x.vaHigh == y.vaHigh && same(x.rows.map(\.up), y.rows.map(\.up)) && same(x.rows.map(\.down), y.rows.map(\.down))
        default: return false
        }
    }
    @nonobjc func same(_ a: PortfolioResult, _ b: PortfolioResult) -> Bool {
        same(a.bars, b.bars) && same(a.geometric, b.geometric) && a.weights.count == b.weights.count
            && zip(a.weights, b.weights).allSatisfy { same($0, $1) } && same(a.pnl, b.pnl) && same(a.cash, b.cash)
            && a.startedAt == b.startedAt && a.rebalances == b.rebalances && a.interval == b.interval && same(a.shares, b.shares)
            && same(a.fxRates, b.fxRates) && a.states.count == b.states.count
            && zip(a.states, b.states).allSatisfy { same($0.shares, $1.shares) && same($0.cash, $1.cash) && same($0.paid, $1.paid)
                && same($0.geoBase, $1.geoBase) && $0.period == $1.period }
    }
    @nonobjc func same(_ a: StrategyAnalysis, _ b: StrategyAnalysis) -> Bool {
        same(a.cost, b.cost) && same(a.maxProfit, b.maxProfit) && same(a.maxLoss, b.maxLoss) && same(a.breakevens, b.breakevens)
            && same(a.probProfit, b.probProfit) && same(a.greeks, b.greeks) && a.expiry == b.expiry && same(a.prices, b.prices)
            && same(a.atExpiry, b.atExpiry) && same(a.atDate, b.atDate)
    }

    // MARK: Reference results
    //
    // What the Swift code returned for the inputs here is kept in Tests/ChartizerTests/fixtures/rust-core/<test>.json:
    // per area, the count and the sum of 64-bit FNV-1a hashes of every input's name and exact result text (doubles by their
    // bits), written while the Swift copies still existed (with the Swift side's answers). The Rust core must still give
    // what the Swift code gave. A digest says only that an area differs: to find the input, check out the commit before
    // the Swift copies went (the port's last step, docs/port-plan.md) and run the live comparison there. `RUSTCORE_RECORD=1` now
    // writes the Rust core's answers: only for a new area, never to make a changed answer pass. Recorded in one time
    // zone (the answers for "local" and for local days depend on it); in another the digests are skipped.

    static let fixtureDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("fixtures/rust-core")
    let recordMode = ProcessInfo.processInfo.environment["RUSTCORE_RECORD"] == "1"
    var digests: [String: (n: Int, h: UInt64)] = [:]
    var testName: String { String(name.split(separator: " ").last?.dropLast() ?? "test") }
    lazy var fixture: [String: Any]? = (try? Data(contentsOf: Self.fixtureDir.appendingPathComponent("\(testName).json")))
        .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
    var reference: [String: [String: Any]]? { fixture?["areas"] as? [String: [String: Any]] }
    /// The clock and zone the reference was recorded with (time-dependent answers are compared at that time).
    lazy var refNow: Date = recordMode ? Date(timeIntervalSince1970: Date().timeIntervalSince1970.rounded(.down))
        : Date(timeIntervalSince1970: (fixture?["now"] as? Double) ?? Date().timeIntervalSince1970)
    var refZone: String { (fixture?["zone"] as? String) ?? TimeZone.current.identifier }

    /// A result's exact text: doubles by their bits, dictionaries and sets sorted, every stored field of structs.
    static func fingerprint(_ x: Any) -> String {
        switch x {
        case let d as Double: return d.isNaN ? "nan" : String(d.bitPattern, radix: 16)
        case let d as CGFloat: return fingerprint(Double(d))
        case let d as Float: return fingerprint(Double(d))
        case let d as Date: return "@" + fingerprint(d.timeIntervalSinceReferenceDate)
        case let s as String: return s.debugDescription
        case let b as Bool: return b ? "T" : "F"
        case let i as Int: return String(i)
        case let i as Int32: return String(i)
        case let z as TimeZone: return "tz:" + z.identifier
        case let a as [Double]: return "[" + a.map { fingerprint($0) }.joined(separator: ",") + "]"
        case let b as [Bar]: return "[" + b.map { fingerprint([$0.time.timeIntervalSinceReferenceDate, $0.open, $0.high, $0.low, $0.close, $0.volume]) }.joined(separator: ";") + "]"
        default: break
        }
        let m = Mirror(reflecting: x)
        // A timeframe is written as it was recorded (the old enum's case names: m5, h4, d1, w1, mo3).
        if m.displayStyle != .optional, let iv = x as? Interval {
            if let n = iv.minutes { return n >= 60 && n % 60 == 0 ? "h\(n / 60)" : "m\(n)" }
            if let d = iv.days { return "d\(d)" }
            if let w = iv.weeks { return "w\(w)" }
            return "mo\(iv.months ?? 1)"
        }
        switch m.displayStyle {
        case .optional: return m.children.first.map { "?" + fingerprint($0.value) } ?? "nil"
        case .collection: return "[" + m.children.map { fingerprint($0.value) }.joined(separator: ",") + "]"
        case .set: return "{" + m.children.map { fingerprint($0.value) }.sorted().joined(separator: ",") + "}"
        case .dictionary:
            return "{" + m.children.map { c -> String in
                let kv = Mirror(reflecting: c.value).children.map { fingerprint($0.value) }
                return kv.joined(separator: ":")
            }.sorted().joined(separator: ",") + "}"
        case .enum:
            guard let c = m.children.first else { return String(describing: x) }
            return "\(c.label ?? "")(\(fingerprint(c.value)))"
        case .tuple, .struct, .class:
            return "(" + m.children.map { "\($0.label ?? ""):\(fingerprint($0.value))" }.joined(separator: ",") + ")"
        default: return String(describing: x)
        }
    }

    static func fnv(_ s: String, _ seed: UInt64 = 0xcbf29ce484222325) -> UInt64 {
        var h = seed
        for b in s.utf8 { h = (h ^ UInt64(b)) &* 0x100000001b3 }
        return h
    }

    func key(_ area: String, _ what: String) -> String { "\(area)|\(what)" }

    /// Adds one result to its area's digest (checked against the recorded Swift one in report()).
    func checkReference(_ area: String, _ k: String, _ value: Any) {
        // A sum, so the order of the inputs (some come from dictionaries) doesn't matter.
        let d = digests[area] ?? (0, 0)
        digests[area] = (d.n + 1, d.h &+ Self.fnv(k + "=" + Self.fingerprint(value)))
    }

    /// The Swift wrapper (`swift`) against the Rust core (`rust`, which must answer), and the Rust answer against the
    /// recorded Swift one. `live: false`: the answer depends on the clock, and the Rust side is asked at the recorded
    /// time (refNow) while the wrapper reads the clock, so the two are compared only while recording.
    func check<T>(_ area: String, _ what: @autoclosure () -> String, swift: () -> T, rust: () -> T?, live: Bool = true, _ eq: (T, T) -> Bool) {
        checked[area, default: 0] += 1
        let k = key(area, what())
        guard let r = rust() else { failures.append("\(k): the Rust core gave no answer"); return }
        if live || recordMode {
            let s = swift()
            if !eq(s, r) { failures.append("\(k): the Swift wrapper didn't return the Rust result" + (failures.count < 30 ? " (\(String(describing: s).prefix(200)) vs \(String(describing: r).prefix(200)))" : "")) }
        }
        checkReference(area, k, r as Any)
    }

    /// A function with no Swift copy left: the Rust core's answer against the recorded Swift one.
    func check<T>(_ area: String, _ what: @autoclosure () -> String, rust: () -> T?) {
        checked[area, default: 0] += 1
        let k = key(area, what())
        guard let r = rust() else { failures.append("\(k): the Rust core gave no answer"); return }
        checkReference(area, k, r as Any)
    }

    func firstDifference(_ a: [Bar], _ b: [Bar]) -> String {
        guard a.count == b.count else { return "\(a.count) vs \(b.count) bars" }
        for (i, (x, y)) in zip(a, b).enumerated() where !same([x], [y]) {
            return "bar \(i): Swift \([x.time.timeIntervalSince1970, x.open, x.high, x.low, x.close, x.volume]), Rust \([y.time.timeIntervalSince1970, y.open, y.high, y.low, y.close, y.volume])"
        }
        return "same"
    }

    func report() {
        let areas = digests.mapValues { ["n": $0.n, "h": String($0.h, radix: 16)] as [String: Any] }
        if recordMode {
            try? FileManager.default.createDirectory(at: Self.fixtureDir, withIntermediateDirectories: true)
            let f: [String: Any] = ["zone": TimeZone.current.identifier, "now": refNow.timeIntervalSince1970, "areas": areas]
            if let d = try? JSONSerialization.data(withJSONObject: f, options: [.sortedKeys, .prettyPrinted]) {
                try? d.write(to: Self.fixtureDir.appendingPathComponent("\(testName).json"))
            }
        } else if let ref = reference {
            if refZone != TimeZone.current.identifier {
                print("RustCoreTests: recorded in \(refZone), running in \(TimeZone.current.identifier): recorded Swift results skipped")
            } else {
                // Deliberate changes since the recording: the fixture's "changed" holds, per area, the answers' digest
                // after the change, with why and the commit. Those answers are then pinned as exactly as the recorded
                // ones; an area listed there that matches the recording again is a difference too.
                let changed = (fixture?["changed"] as? [String: [String: Any]]) ?? [:]
                for (area, d) in areas.sorted(by: { $0.key < $1.key }) {
                    guard let r = ref[area] else { failures.append("\(area): no recorded Swift results"); continue }
                    let same = { (x: [String: Any]) in (x["n"] as? Int) == d["n"] as? Int && (x["h"] as? String) == d["h"] as? String }
                    if let c = changed[area] {
                        if same(r) { failures.append("\(area): listed as changed (\(c["why"] ?? "")) but matches the recorded Swift results") }
                        else if !same(c) { failures.append("\(area): differs from its declared change (\(d["n"]!) results, digest \(d["h"]!))") }
                    } else if !same(r) {
                        failures.append("\(area): differs from the recorded Swift results (\(d["n"]!) results, \(r["n"] ?? 0) recorded; digest \(d["h"]!))")
                    }
                }
                for area in ref.keys where areas[area] == nil { failures.append("\(area): recorded but no longer checked") }
            }
        } else {
            failures.append("no recorded Swift results for \(testName) in \(Self.fixtureDir.path)")
        }
        print("RustCoreTests: " + checked.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", ")
              + "; \(failures.count) differences")
        for f in failures.prefix(40) { print("  " + f) }
        XCTAssert(failures.isEmpty, "\(failures.count) differences, first: \(failures.first ?? "")")
    }

    static func bars(_ n: Int, seed: UInt64 = 42, start: Double = 100, t0: Double = 1_700_000_000, step: Double = 86_400) -> [Bar] {
        GoldenExportTests.bars(n, seed: seed, start: start, t0: t0, step: step)
    }

    // MARK: -

    func testIndicators() {
        let b = Self.bars(400, seed: 42, start: 100, t0: 1_700_000_000, step: 86_400)
        var x = b.map(\.close)
        for i in [120, 121, 260] { x[i] = .nan }
        for n in [1, 2, 5, 14, 20, 50] {
            for f in ["sma", "ema", "rma", "wma", "stdev", "highest", "lowest", "rsi", "change"] {
                check("ta", "\(f) \(n)", rust: { RustCore.ta(f, x: x, n: n) })
            }
            check("ta", "atr \(n)", rust: { RustCore.ta("atr", bars: b, n: n) })
        }
        check("ta", "trueRange", rust: { RustCore.ta("trueRange", bars: b) })

        // Every indicator on long, short, two-bar and empty series; moving-average types, price sources, odd parameters.
        let series: [String: [Bar]] = ["main": Self.bars(400, seed: 7), "short": Self.bars(3, seed: 9), "two": Self.bars(2, seed: 11), "empty": [],
                                       "intraday": Self.bars(500, seed: 12, t0: 1_709_900_000, step: 300)]
        func add(_ st: Study, _ name: String, intraday: Bool = false, utc: Bool = false) {
            check("study", "\(st.kind.rawValue) \(st.params) \(name)", swift: { st.compute(series[name] ?? GoldenExportTests.calendarSeries[name]!, intraday: intraday, utcSessions: utc) },
                  rust: { RustCore.study(st, series[name] ?? GoldenExportTests.calendarSeries[name]!, intraday: intraday, utc: utc) }, same)
        }
        for k in StudyKind.allCases where k != .vpVisible && k != .vpFixed {
            for name in ["main", "short", "two", "empty", "intraday"] { add(Study(k), name, intraday: name == "intraday") }
        }
        for k in [StudyKind.bb, .keltner, .macd, .envelope, .bbPct, .bbWidth] {
            for m in MovingAverage.Kind.allCases { var st = Study(k); var y = StudyStyle(); y.maType = m; st.style = y; add(st, "main") }
        }
        for k in StudyKind.allCases where k.defaultSource != nil {
            for src in PriceSource.allCases { var st = Study(k); var y = StudyStyle(); y.source = src; st.style = y; add(st, "main") }
        }
        let tweaks: [(StudyKind, [Double])] = [(.bb, [10, 1.5]), (.psar, [0.01, 0.01, 0.1]), (.supertrend, [7, 2.5]), (.ichimoku, [7, 22, 44]),
                                               (.linreg, [30, 1]), (.linreg, [500, 2]), (.aroon, [10]), (.hma, [9]), (.hma, [1]),
                                               (.stochRSI, [7, 9, 2, 4]), (.ultimate, [3, 6, 12]), (.keltner, [15, 1.5, 5]),
                                               (.envelope, [10, 5]), (.roc, [400]), (.cci, [0]), (.rsi, [2.6]), (.macd, [3, 2, 1]), (.atr, [-4])]
        for (k, ps) in tweaks { var st = Study(k); st.params = ps; add(st, "main") }
        // VWAP: every anchor, New York and UTC sessions, bands and fills, and one saved before anchors existed.
        for name in ["daily", "hourly", "m15", "crypto"] {
            for a in [nil, "D", "W", "M", "3M", "6M", "12M", "visible", "t:1709800000", "t:0", "4h", "bogus"] as [String?] {
                for utc in [false, true] {
                    var st = Study(.vwap); st.vw?.anchor = a
                    add(st, name, intraday: name != "daily", utc: utc)
                }
            }
        }
        var bands = Study(.vwap); bands.vw?.bands = [true, true, true]; bands.vw?.fill = false; bands.params = [1.5, 2.25, 0.75, 0.2]
        add(bands, "hourly", intraday: true)
        var legacy = Study(.vwap); legacy.vw = nil
        add(legacy, "daily")
        // A chart's studies in one call (ChartView.recompute): the same as each on its own.
        let batch = StudyKind.allCases.filter { $0 != .vpVisible && $0 != .vpFixed }.map { Study($0) } + [bands, legacy]
        for (name, intraday, utc) in [("main", false, false), ("intraday", true, false), ("intraday", true, true), ("empty", false, false)] {
            check("studies", "all \(name) utc \(utc)", swift: { Study.computeAll(batch, series[name]!, intraday: intraday, utcSessions: utc) },
                  rust: { RustCore.studies(batch, series[name]!, intraday: intraday, utc: utc) }) { a, b in a.count == b.count && zip(a, b).allSatisfy { same($0, $1) } }
        }
        // Moving averages (chart MA lines).
        let v = b.map(\.volume)
        for k in MovingAverage.Kind.allCases {
            for n in [1, 3, 9, 20, 200, 500] {
                check("ma", "\(k.rawValue) \(n)", swift: { k.compute(x, n, volume: v) }, rust: { RustCore.movingAverage(k, x, n, volume: v) }, same)
            }
        }
        report()
    }

    func testBars() {
        var messy = Self.bars(120, seed: 21)
        messy.swapAt(10, 11); messy.insert(messy[30], at: 31)
        let b40 = messy[40]; messy[40] = Bar(time: b40.time, open: b40.open, high: b40.high, low: b40.low, close: b40.close * 30, volume: 0)
        let b60 = messy[60]; messy[60] = Bar(time: b60.time, open: b60.open * 25, high: b60.high * 25, low: b60.low, close: b60.close, volume: 0)
        let b70 = messy[70]; messy[70] = Bar(time: b70.time, open: .nan, high: b70.high, low: b70.low, close: b70.close, volume: 1)
        let b80 = messy[80]; messy[80] = Bar(time: b80.time, open: b80.open, high: b80.high * 40, low: b80.low / 40, close: b80.close, volume: 0)
        let b90 = messy[90]; messy[90] = Bar(time: b90.time, open: b90.open, high: b90.low, low: b90.high, close: b90.close, volume: 5)
        let flat = Self.bars(60, seed: 22).map { Bar(time: $0.time, open: $0.close, high: $0.close, low: $0.close, close: $0.close, volume: 0) }
        let cs = GoldenExportTests.calendarSeries
        for (name, input) in [("messy", messy), ("flat", flat), ("short", Array(messy.prefix(15))), ("main", Self.bars(400, seed: 7)),
                              ("hourly", cs["hourly"]!), ("one", Array(messy.prefix(1))), ("empty", [])] {
            for (d, s) in [(false, false), (true, false), (true, true), (false, true)] {
                check("clean", "\(name) \(d) \(s)", swift: { BarCleaner.clean(input, despike: d, snapshots: s) },
                      rust: { RustCore.clean(input, despike: d, snapshots: s) }, same)
            }
        }
        let zones = ["America/New_York", "UTC", "Europe/Rome", "Asia/Tokyo", "Australia/Sydney", TimeZone.current.identifier]
        for (name, input) in cs {
            for iv in Interval.allCases {
                for tz in zones {
                    let z = TimeZone(identifier: tz)!
                    check("resample", "\(name) \(iv.rawValue) \(tz)", swift: { resample(input, to: iv, timeZone: z) },
                          rust: { RustCore.resample(input, to: iv, timeZone: z) }, same)
                }
            }
        }
        for size in [1, 2, 3, 7, 1000] {
            check("aggregate", "\(size)", swift: { aggregate(cs["hourly"]!, size: size) }, rust: { RustCore.aggregate(cs["hourly"]!, size: size) }, same)
        }
        var samples: [(Date, Double)] = []
        for k in 0..<300 {
            let v: Double = k % 7 == 3 ? .nan : k % 41 == 0 ? .infinity : 1.1 + Double(k % 5) * 0.001
            samples.append((Date(timeIntervalSince1970: 1_700_000_000 + Double(k) * 60), v))
        }
        check("samples", "300", swift: { candlesFromSamples(samples) }, rust: { RustCore.candlesFromSamples(samples) }, same)
        for (name, input) in cs {
            check("heikinAshi", name, swift: { heikinAshi(input) }, rust: { RustCore.heikinAshi(input) }, same)
        }
        report()
    }

    static func tree(_ e: Expr?) -> String {
        guard let e else { return "nil" }
        switch e {
        case .num(let n): return String(n.bitPattern, radix: 16)
        case .sym(let s): return s
        case .unary(let c, let x): return "(\(c) \(tree(x)))"
        case .bin(let c, let a, let b): return "(\(c) \(tree(a)) \(tree(b)))"
        }
    }

    func testFormulas() {
        let texts = ["AAPL/COST", "(NVDA+AMD)/2", "SPY*2-QQQ", "aapl", "2330", "BTC-USD/ETH-USD", "BRK-B*2", "-SPY", "--SPY+1", "SPY/0",
                     "SPY/(QQQ-QQQ)", "1/SPY", "SPY+", "(SPY", "SPY)", "  spy  /  qqq ", "ES1!/NQ1!", "^GSPC/^IXIC", "EURUSD=X*2",
                     "COINBASE:BTCUSD/COINBASE:ETHUSD", "A-1", "A - B", "3.5*X", "1.2.3*X", "X*.5", "", "+", "SPY QQQ", "X_Y/Z", "A-B-C",
                     "(A+B)*(C-D)/E", "2*3", "SPY*-1", "0.1*SPY+0.30000000000000004", "ÄPFEL/straße", "日経/SPY", "FRED:SOFR - FRED:IORB",
                     "1e5*SPY", "SPY/1234567890.123456789", "((((A))))", "A/B/C/D", "PF:X/SPY"]
        for t in texts {
            check("exprParse", t, swift: { Self.tree(Expr.parse(t)) }, rust: { RustCore.parse(t).map { Self.tree($0) } }, ==)
        }
        let cs = GoldenExportTests.calendarSeries
        for (text, names, iv) in [("AAPL/COST", ["daily", "daily"], Interval.d1), ("(NVDA+AMD)/2", ["hourly", "crypto"], .h1),
                                  ("NVDA*2-AMD", ["hourly", "crypto"], .d1), ("NVDA/(AMD-AMD)", ["daily", "daily"], .d1),
                                  ("-NVDA*0.5+AMD/3", ["m15", "hourly"], .m15)] {
            let e = Expr.parse(text)!
            var series: [String: [Date: Bar]] = [:]
            var times: Set<Date>?
            for (k, sym) in ["NVDA", "AMD", "AAPL", "COST"].filter({ text.contains($0) }).enumerated() {
                var m: [Date: Bar] = [:]
                for bar in (k == 1 ? Array(cs[names[k]]!.dropFirst(5)) : cs[names[k]]!) {
                    m[ExpressionProvider.bucket(bar.time, iv, timeZone: TimeZone(identifier: "America/New_York")!)] = bar
                }
                series[sym] = m
                times = times.map { $0.intersection(m.keys) } ?? Set(m.keys)
            }
            check("exprCombine", text, rust: { RustCore.combine(e, series: series, times: times ?? []) })
        }
        report()
    }

    func testOptions() {
        for right in OptionRight.allCases {
            for s in [0.0, 50, 95, 100, 105, 250] {
                for k in [0.0, 90, 100, 110] {
                    for t in [0.0, 1.0 / 365, 0.1, 0.5, 2] {
                        for (r, q) in [(0.0, 0.0), (0.04, 0.0), (0.05, 0.02)] {
                            for vol in [0.0, 0.05, 0.25, 1.2] {
                                let tag = "\(right) \([s, k, t, r, q, vol])"
                                check("optionPrice", tag, swift: { OptionMath.price(right, s: s, k: k, t: t, r: r, q: q, vol: vol) },
                                      rust: { RustCore.price(right, s: s, k: k, t: t, r: r, q: q, vol: vol) }, same)
                                check("optionGreeks", tag, swift: { OptionMath.greeks(right, s: s, k: k, t: t, r: r, q: q, vol: vol) },
                                      rust: { RustCore.greeks(right, s: s, k: k, t: t, r: r, q: q, vol: vol) }, same)
                                let p = swiftOnly { OptionMath.price(right, s: s, k: k, t: t, r: r, q: q, vol: vol) }
                                for target in [p, p * 1.37 + 0.01] {
                                    check("impliedVol", tag, swift: { OptionMath.impliedVol(right, price: target, s: s, k: k, t: t, r: r, q: q) },
                                          rust: { RustCore.impliedVol(right, price: target, s: s, k: k, t: t, r: r, q: q) }, same)
                                }
                            }
                        }
                    }
                }
            }
        }
        for x in stride(from: -9.0, through: 9.0, by: 0.37) {
            check("ncdf", "\(x)", swift: { OptionMath.ncdf(x) }, rust: { RustCore.scalar(3, x) }, same)
            check("npdf", "\(x)", swift: { OptionMath.npdf(x) }, rust: { RustCore.scalar(4, x) }, same)
        }
        // Every preset, several models, dates and zooms; one evaluated at a clock time with a fraction of a second.
        let now = 1_750_000_000.0
        for (pi, p) in StrategyPreset.allCases.enumerated() {
            for variant in 0..<5 {
                var st = OptionStrategy(symbol: "X")
                st.model = variant == 2 ? .black76 : .bsm
                st.yield = variant == 1 ? 0.015 : 0
                st.multiplier = variant == 3 ? 50 : 100
                let spot = variant == 3 ? 4000.0 : 100.0, step = spot * 0.05
                for (li, l) in p.legs.enumerated() {
                    let expiry = now + (l.3 ? 60 : 30) * 86400 + Double(variant) * 86400
                    let k = spot + Double(l.2) * step
                    let iv = 0.22 + Double((pi + li) % 5) * 0.03
                    let t = OptionMath.years(Date(timeIntervalSince1970: expiry), from: Date(timeIntervalSince1970: now))
                    let px = l.0.right.map { r in swiftOnly { OptionMath.price(r, s: spot, k: k, t: t, r: st.rate, q: st.model == .black76 ? st.rate : st.yield, vol: iv) } } ?? 0
                    st.legs.append(OptionLeg(kind: l.0, quantity: l.1, strike: l.0 == .underlying ? spot : k, expiry: Date(timeIntervalSince1970: expiry), price: px, iv: iv))
                }
                let date = variant == 4 ? Date(timeIntervalSince1970: now + 0.123456789) : Date(timeIntervalSince1970: now + Double(variant * 5) * 86400)
                let shift = variant == 1 ? 0.1 : variant == 2 ? -0.2 : 0
                let range: ClosedRange<Double>? = variant == 3 ? spot * 0.8...spot * 1.2 : nil
                let points = variant == 0 ? 241 : 61
                let sp = spot * (variant == 2 ? 1.03 : 1)
                check("analyze", "\(p.rawValue) #\(variant)", swift: { st.analyze(spot: sp, date: date, ivShift: shift, range: range, points: points) },
                      rust: { RustCore.analyze(st, spot: sp, date: date, ivShift: shift, range: range, points: points) }, same)
            }
        }
        report()
    }

    func testPortfolios() {
        // Daily bars are matched by date in the device's zone: run with TZ=Europe/Rome, TZ=Asia/Tokyo… to try others.
        do {
            let zone = TimeZone.current.identifier
            var ny = Calendar(identifier: .gregorian); ny.timeZone = TimeZone(identifier: "America/New_York")!
            let t0 = 1_700_000_000.0
            let inputs: [String: [Bar]] = [
                "a": Self.bars(400, seed: 31, start: 100, t0: t0),
                "b": Self.bars(400, seed: 32, start: 50, t0: t0 + 3600).filter { !ny.isDateInWeekend($0.time) },
                "c": Self.bars(380, seed: 33, start: 20, t0: t0 + 20 * 86_400 - 5 * 3600),
                "fx": Self.bars(400, seed: 34, start: 1.1, t0: t0 - 2 * 3600).map { Bar(time: $0.time, open: $0.open / 100 + 1.05, high: $0.high / 100 + 1.05, low: $0.low / 100 + 1.05, close: $0.close / 100 + 1.05, volume: 0) },
                "ha": Self.bars(300, seed: 35, t0: 1_709_900_000, step: 3600),
                "hb": Self.bars(300, seed: 36, start: 30, t0: 1_709_900_000, step: 3600).enumerated().filter { $0.offset % 7 != 3 }.map(\.element),
            ]
            let regular: [ChartEvent] = (0..<5).map { (k: Int) -> ChartEvent in
                let day: Double = Double(40 + k * 90) * 86_400
                return ChartEvent(time: Date(timeIntervalSince1970: t0 + day), kind: .dividend, value: 0.5 + Double(k) * 0.1, estimate: nil)
            }
            let earnings = ChartEvent(time: Date(timeIntervalSince1970: t0 + 100 * 86_400), kind: .earnings, value: 3, estimate: 2.5)
            let unpaid = ChartEvent(time: Date(timeIntervalSince1970: t0 + 130 * 86_400), kind: .dividend, value: nil, estimate: nil)
            let divs: [ChartEvent] = regular + [earnings, unpaid]
            func h(_ s: String, _ w: Double, short: Bool = false, cur: String? = nil) -> Holding { Holding(symbol: s, weight: w, short: short, currency: cur) }
            let specs: [(String, [Holding], Double, Double, Rebalance, Bool)] = [
                ("6040", [h("a", 60), h("b", 40)], t0, 10_000, .never, false),
                ("ls", [h("a", 80), h("c", 30, short: true)], t0 + 50 * 86_400, 25_000, .monthly, false),
                ("fx3", [h("a", 30), h("b", 30), h("c", 20, cur: "EUR")], t0 + 20 * 86_400, 10_000, .quarterly, true),
                ("yearly", [h("a", 50), h("c", 50, short: true)], t0 - 100 * 86_400, 1_000, .yearly, true),
                ("empty", [], t0, 10_000, .never, false),
                ("late", [h("a", 100)], t0 + 900 * 86_400, 10_000, .never, false),
            ]
            for (name, hs, start, value, reb, div) in specs {
                let p = Portfolio(name: name, holdings: hs, start: Date(timeIntervalSince1970: start), startValue: value, rebalance: reb, dividends: div)
                let input = PortfolioEngine.Input(bars: hs.map { inputs[$0.symbol]! }, fx: hs.map { $0.currency == nil ? nil : inputs["fx"]! },
                                                  dividends: hs.map { $0.symbol == "a" || $0.symbol == "c" ? divs : [] })
                check("portfolio", "\(name) D \(zone)", swift: { PortfolioEngine.build(p, input, interval: .d1) },
                      rust: { RustCore.portfolio(p, input, interval: .d1, daily: nil) }) { a, b in
                    let ok = self.same(a, b)
                    if !ok { print("portfolio \(name) \(zone): \(self.firstDifference(a.bars, b.bars)); started \(String(describing: a.startedAt)) / \(String(describing: b.startedAt)); rebalances \(a.rebalances.count) / \(b.rebalances.count); tz \(TimeZone.current.identifier)") }
                    return ok
                }
                let daily = swiftOnly { PortfolioEngine.build(p, input, interval: .d1) }
                for iv in [Interval.w1, .w2, .mo1, .mo3, .mo12] {
                    check("portfolioLonger", "\(name) \(iv.rawValue) \(zone)", swift: { PortfolioEngine.longer(daily, interval: iv) },
                          rust: { RustCore.longer(daily, interval: iv) }, same)
                }
            }
            // Intraday continuing the daily series.
            let hp = Portfolio(name: "Hourly", holdings: [h("ha", 70), h("hb", 20, short: true)], start: Date(timeIntervalSince1970: 1_709_900_000), startValue: 10_000, rebalance: .monthly)
            let hd = [inputs["ha"]!, inputs["hb"]!].map { b in swiftOnly { resample(b, to: .d1) } }
            let daily = swiftOnly { PortfolioEngine.build(hp, .init(bars: hd, fx: [nil, nil], dividends: [[], []]), interval: .d1) }
            let hi = PortfolioEngine.Input(bars: [inputs["ha"]!, inputs["hb"]!], fx: [nil, nil], dividends: [[], []])
            check("portfolio", "hourly resumed \(zone)", swift: { PortfolioEngine.build(hp, hi, interval: .h1, daily: daily) },
                  rust: { RustCore.portfolio(hp, hi, interval: .h1, daily: daily) }, same)
        }
        report()
    }

    func testVolumeProfiles() {
        let cs = GoldenExportTests.calendarSeries
        let d = cs["daily"]!
        for (rows, va) in [(24, 70.0), (1, 70.0), (7, 50.0), (100, 100.0), (24, 0.5), (24, 150.0), (0, 70.0)] {
            check("profile", "\(rows) \(va)", swift: { VolumeProfile.build(d[...], rows: rows, valueArea: va) },
                  rust: { RustCore.profile(d[...], rows: rows, valueArea: va, from: nil, to: nil) }, same)
        }
        check("profile", "range", swift: { VolumeProfile.build(d[10..<300], rows: 24, valueArea: 70, from: d[100].time, to: d[160].time) },
              rust: { RustCore.profile(d[10..<300], rows: 24, valueArea: 70, from: d[100].time, to: d[160].time) }, same)
        for (chart, iv, fine) in [("hourly", Interval.h1, "m15"), ("hourly", .h1, ""), ("m15", .m15, ""), ("daily", .d1, "hourly"), ("daily", .d1, ""), ("crypto", .h1, "")] {
            for p in [Interval.m15, .h4, .d1, .w1, .mo1, .mo3, .mo12, .m1, .d2, .w2] {
                for utc in [false, true] {
                    check("profilesFixed", "\(chart) \(p.rawValue) \(fine) \(utc)",
                          swift: { VolumeProfile.fixed(chart: cs[chart]!, fine: fine.isEmpty ? nil : cs[fine]!, chartInterval: iv, period: p, rows: 24, valueArea: 70, utc: utc) },
                          rust: { RustCore.profiles(chart: cs[chart]!, fine: fine.isEmpty ? nil : cs[fine]!, chartInterval: iv, period: p, rows: 24, valueArea: 70, utc: utc) },
                          { $0.count == $1.count && zip($0, $1).allSatisfy { self.same($0, $1) } })
                }
            }
        }
        report()
    }

    func testSymbolsCurvesFinancials() {
        // The symbol functions are thin wrappers of the core now: check the core alone, at the recorded time.
        let now = refNow
        for raw in GoldenSymbolsTests.symbols {
            check("symbol", "yahoo \(raw)", rust: { RustCore.string("yahoo", raw, now: now) })
            check("symbol", "display \(raw)", rust: { RustCore.string("display", raw, now: now) })
            check("symbol", "fred \(raw)", rust: { RustCore.optString("fred", raw, now: now) })
            check("symbol", "cnbc \(raw)", rust: { RustCore.optString("cnbc", raw, now: now) })
            check("symbol", "dvol \(raw)", rust: { RustCore.optString("dvol", raw, now: now) })
            check("symbol", "crypto \(raw)", rust: { RustCore.optString("cryptoProduct", raw, now: now) })
            check("symbol", "unsupported \(raw)", rust: { (RustCore.symbol("unsupported", raw, now: now) as? Bool) })
            check("symbol", "hasFinancials \(raw)", rust: { (RustCore.symbol("hasFinancials", raw, now: now) as? Bool) })
            check("symbol", "hasExtended \(raw)", rust: { (RustCore.symbol("hasExtended", raw, now: now) as? Bool) })
            check("symbol", "multiplier \(raw)", rust: { RustCore.num(RustCore.symbol("multiplier", raw, now: now)) })
            check("symbol", "cap \(raw)", rust: { RustCore.optString("cap", raw, now: now) })
            check("symbol", "yahooContract \(raw)", rust: { RustCore.optString("yahooContract", raw, now: now) })
        }
        for t in [1_767_225_600.0, 1_768_435_199, 1_768_867_200, 1_781_222_400, 1_798_761_599, 1_700_000_000] {
            let d = Date(timeIntervalSince1970: t)
            for n in ["CL2!", "CL12!", "ES2!", "ZC2!", "GC2!", "6E2!", "FDAX2!", "ZC11!", "NG5!"] {
                check("symbol", "yahooContract \(n) \(t)", swift: { FuturesInfo.yahooContract(n, now: d) },
                      rust: { RustCore.optString("yahooContract", n, now: d) }, ==)
            }
        }
        var seed: UInt64 = 99
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        var priceSets: [[Double]] = [[], [70], [70, 70], [70, 71], [71, 70], [70, 70.05], [0, 0, 0], [0, 1e-12, 0], [-5, -4, -3], [.nan, 1, 2],
                                     (0..<12).map { 60 + Double($0) }, (0..<20).map { 80 - Double($0) * 0.5 }, [1, 2, 1, 2, 1, 2, 1, 2]]
        for k in 0..<60 {
            let n = k % 15 + 1, drift = (rnd() - 0.5) * 0.02, noise = rnd() * 0.01
            var p = 50 + rnd() * 100
            priceSets.append((0..<n).map { _ in p *= 1 + drift + (rnd() - 0.5) * noise; return p })
        }
        for p in priceSets {
            check("curveStructure", "\(p.count)", rust: { RustCore.curveStructure(p).map { "\($0.label) \($0.up) \($0.down) \($0.flat)" } })
        }
        for i in 0..<500 {
            let d = Date(timeIntervalSince1970: 1_672_531_200 + Double(i) * 86_400 * 2.5)
            check("financials", "key \(d)", swift: { FinancialsProvider.key(d) }, rust: { RustCore.finKey(d) }, ==)
            check("financials", "quarter \(d)", swift: { quarterLabel(d) }, rust: { RustCore.quarterLabel(d) }, ==)
        }
        report()
    }

    /// Recorded Yahoo responses (core/chartizer-data/tests/fixtures/yahoo) and a made-up one with numbers whose shortest
    /// text has 17 digits, read by chartizer-data's parser: the bars the Swift parser read (the digest, recorded while it
    /// was there and equal to the last bit) and every number read exactly.
    func testYahooParse() throws {
        let dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../core/chartizer-data/tests/fixtures/yahoo")
        var bodies: [(String, Data, Bool)] = []
        for (f, fx) in [("spy_1d.json", false), ("eurusd_1d.json", true), ("aapl_5m.json", false), ("missing.json", false)] {
            bodies.append((f, try Data(contentsOf: dir.appendingPathComponent(f)), fx))
        }
        // Made up: Yahoo's numbers are 32-bit floats written as doubles (up to 17 digits), from 1e-6 to 1e6.
        var s: UInt64 = 7
        func r() -> Double { s = s &* 6364136223846793005 &+ 1442695040888963407; return Double(s >> 11) / Double(1 << 53) }
        func chart(_ value: () -> Double) -> String {
            var ts: [String] = [], o: [String] = [], hi: [String] = [], lo: [String] = [], c: [String] = [], v: [String] = []
            for i in 0..<5000 {
                let p = value(), q = value()
                ts.append(String(1_700_000_000 + i * 60)); o.append(i % 97 == 5 ? "null" : "\(p)"); hi.append("\(max(p, q))"); lo.append("\(min(p, q))")
                c.append(i % 89 == 7 ? "\"\(q)\"" : "\(q)"); v.append(i % 13 == 0 ? "null" : "\(Int(r() * 1e9))")
            }
            return "{\"chart\":{\"result\":[{\"meta\":{\"currency\":\"EUR\",\"regularMarketPrice\":1.0812345678901234},\"timestamp\":[\(ts.joined(separator: ","))],"
                + "\"indicators\":{\"quote\":[{\"open\":[\(o.joined(separator: ","))],\"high\":[\(hi.joined(separator: ","))],\"low\":[\(lo.joined(separator: ","))],"
                + "\"close\":[\(c.joined(separator: ","))],\"volume\":[\(v.joined(separator: ","))]}]}}],\"error\":null}}"
        }
        let yahooLike = chart { Double(Float((1 + r() * 9) * pow(10, Double(Int(r() * 6))))) }
        bodies.append(("float32 prices 1…1e6", Data(yahooLike.utf8), false))
        bodies.append(("float32 prices 1…1e6, FX", Data(yahooLike.utf8), true))
        // Below 1, and any double: Foundation's JSON reader rounds some 17-digit numbers to a neighbour, where Swift's own
        // Double(String) and the Rust core (serde_json with float_roundtrip) read the nearest double. Counted, not failed.
        for (label, value) in [("float32 prices 1e-6…1", { Double(Float((1 + r() * 9) * pow(10, Double(Int(r() * 6) - 7)))) }),
                               ("arbitrary doubles 1e-15…1e15", { r() * pow(10, Double(Int(r() * 30) - 15)) })] as [(String, () -> Double)] {
          var foundationOff = 0, rustOff = 0, total = 0
          for _ in 0..<20_000 {
            let x = value(), text = "\(x)"
            let viaJSON = (try? JSONSerialization.jsonObject(with: Data("[\(text)]".utf8)) as? [NSNumber])?.first?.doubleValue
            let body = Data("{\"chart\":{\"result\":[{\"timestamp\":[0],\"indicators\":{\"quote\":[{\"open\":[\(text)],\"high\":[\(text)],\"low\":[\(text)],\"close\":[\(text)]}]}}]}}".utf8)
            let viaRust = (try? RustCore.yahooBars(body, symbol: "X", fxFix: false)?.get())?.bars.first?.close
            total += 1
            if viaJSON != Double(text) { foundationOff += 1 }
            if viaRust != Double(text) { rustOff += 1 }
        }
          print("RustCoreTests number reading, \(label): of \(total), JSONSerialization misreads \(foundationOff), the Rust core \(rustOff)")
          if rustOff > 0 { failures.append("yahoo: the Rust core misread \(rustOff) numbers") }
        }
        for (name, body, fx) in bodies {
            checked["yahoo", default: 0] += 1
            guard let rust = RustCore.yahooBars(body, symbol: "X", fxFix: fx) else { failures.append("yahoo \(name): no answer"); continue }
            let obj = try JSONSerialization.jsonObject(with: body) as? [String: Any]
            let result = ((obj?["chart"] as? [String: Any])?["result"] as? [[String: Any]])?.first
            switch (rust, result) {
            case (.success(let got), let res?):
                checkReference("yahoo", "\(name) \(fx)", got.bars)
                if got.currency != (res["meta"] as? [String: Any])?["currency"] as? String { failures.append("yahoo \(name): currency differs") }
                if got.bars.isEmpty { failures.append("yahoo \(name): no bars parsed") }
            case (.failure(let e), nil):
                if e.localizedDescription != "No data found, symbol may be delisted" { failures.append("yahoo \(name): error \(e.localizedDescription)") }
            default: failures.append("yahoo \(name): one side failed")
            }
        }
        report()
    }

    // MARK: Pure functions with no Swift copy left

    static func fi(_ f: FuturesInfo?) -> String {
        guard let f else { return "nil" }
        return "\(f.root)|\(f.name)|\(f.exchange)|\(f.month ?? "-")|\(f.nth.map(String.init) ?? "-")|\(f.contract.map { "\($0.month)/\($0.year)" } ?? "-")|\(f.label)"
    }

    static let extraSymbols = ["", " ", "aapl", " es1! ", "btc-usd", "binance:btcusdt.p", "OKX:BTCUSDT.P", "HYPERLIQUID:HYPEUSD.P", "BYBIT:ETHUSDT.P",
                               "KRAKEN:KASUSD", "GEMINI:BTCUSD", "COINBASE:BTC", "COINBASE:USDTUSD", "CRYPTO:BTCEUR", "X:BTCUSD", "BTC-USD.P",
                               "AAPL261218C00200000", "SPY 261218P00450500", "BRK.B270115C00450000", "AAPL261218X00200000", "AAPL2612180200000",
                               "SPX261218C04500000", "A261218C00000001", "ABCDEFG261218C00200000", "FRED:SOFR", "ECONOMICS:CPI", "CRYPTOCAP:TOTAL",
                               "CRYPTOCAP:BTC.D", "TOTAL", "BTC.D", "USDT", "DERIBIT:DVOL", "ETHDVOL", "PF:MY PORTFOLIO", "PFG:X", "NVDA/AMD",
                               "(NVDA+AMD)/2", "ES1!/NQ1!", "COINBASE:BTCUSD/COINBASE:ETHUSD", "日経", "ÄPFEL", "ZCZ6", "ZCZ5", "ZC5!", "6EZ6"]
    /// Every futures root the app knows (the table is in the Rust core: futures.rs).
    static let futuresRoots = ["6A", "6B", "6C", "6E", "6J", "6L", "6M", "6N", "6S", "ALI", "BTC", "BZ", "CC", "CL", "CT", "DC", "DX", "EMD", "ES", "ETH", "FBTP", "FDAX", "FDXM", "FESX", "FGBL", "FGBM", "FGBS", "FGBX", "FOAT", "FSMI", "GC", "GE", "GF", "HE", "HG", "HO", "KC", "KE", "LBR", "LBS", "LE", "M2K", "M6A", "M6B", "M6E", "MBT", "MCL", "MES", "MET", "MGC", "MHG", "MNQ", "MWE", "MYM", "NG", "NIY", "NKD", "NQ", "OJ", "PA", "PL", "QG", "QM", "RB", "RTY", "SB", "SI", "SIL", "SR1", "SR3", "TN", "UB", "VX", "VXM", "XC", "XK", "XW", "YM", "Z3N", "ZB", "ZC", "ZF", "ZL", "ZM", "ZN", "ZO", "ZQ", "ZR", "ZS", "ZT", "ZW"]
    static var allSymbols: [String] { GoldenSymbolsTests.symbols + extraSymbols }
    /// The symbols (the symbol itself, or a formula's) the app shows from a crypto perpetual right now.
    static func perps(_ raw: String) -> [String] { ([raw] + (Expr.parse(raw)?.symbols.sorted() ?? [])).filter(IndexCFD.perpBacked) }

    func testPureSymbols() {
        let now = refNow
        for raw in Self.allSymbols {
            check("isPerp", raw, swift: { SymbolMap.isPerp(raw) }, rust: { RustCore.flag("isPerp", raw) }, ==)
            check("cryptoParts", raw, swift: { SymbolMap.cryptoParts(raw).map { "\($0.0)|\($0.1)|\($0.2)" } },
                  rust: { RustCore.cryptoParts(raw).map { $0.map { "\($0.0)|\($0.1)|\($0.2)" } } }, ==)
            check("futuresInfo", raw, swift: { Self.fi(FuturesInfo.of(raw)) }, rust: { RustCore.futuresInfo(raw, now: now).map { Self.fi($0) } }, live: false, ==)
            check("instrument", raw, swift: { Instrument.parse(raw) }, rust: { RustCore.instrumentParse(raw, now: now) }, live: false, ==)
            check("occ", raw, swift: { OCC.parse(raw) }, rust: { RustCore.occParse(raw) }, ==)
            for t in SymbolTranslators.all {
                check("translator.instrument", "\(t.provider) \(raw)", swift: { t.instrument(from: raw) },
                      rust: { RustCore.instrument(RustCore.translate(t.provider, "instrument", symbol: raw, now: now)) }, live: false, ==)
            }
        }
        // Every instrument the symbols parse to, and made-up ones: symbols, OCC symbols, each source's symbol.
        var instruments = Self.allSymbols.compactMap { Instrument.parse($0) }
        instruments += [Instrument(assetClass: .option, root: "AAPL", expiry: "2026-12-18", right: .call, strike: 202.5),
                        Instrument(assetClass: .option, root: "BRK.B", expiry: "2027-01-15", right: .put, strike: 0.001),
                        Instrument(assetClass: .option, root: "TOOLONGROOT", expiry: "2027-01-15", right: .put, strike: 1e6),
                        Instrument(assetClass: .option, root: "X", expiry: nil, right: .call, strike: 10),
                        Instrument(assetClass: .future, root: "ES", venue: "CME", contractMonth: 3, contractYear: 2031),
                        Instrument(assetClass: .future, root: "ES", venue: "CME", continuous: 3),
                        Instrument(assetClass: .future, root: "ZC", venue: nil),
                        Instrument(assetClass: .crypto, root: "ETH", venue: nil, currency: nil, perp: true),
                        Instrument(assetClass: .crypto, root: "SOL", venue: "OKX", currency: "USDC"),
                        Instrument(assetClass: .fx, root: "EUR", currency: "USD"), Instrument(assetClass: .fx, root: "EUR"),
                        Instrument(assetClass: .econ, root: "SOFR"), Instrument(assetClass: .rate, root: "US10Y", venue: "TVC"),
                        Instrument(assetClass: .equity, root: "SHOP", venue: "TSX"), Instrument(assetClass: .index, root: "SPX", venue: "US")]
        for (n, i) in instruments.enumerated() {
            let tag = "\(n) \(i.symbol)"
            check("instrument.symbol", tag, swift: { i.symbol }, rust: { RustCore.instrumentSymbol(i) }, ==)
            for padded in [false, true] {
                check("occ.symbol", "\(tag) \(padded)", swift: { OCC.symbol(i, padded: padded) }, rust: { RustCore.occSymbol(i, padded: padded) }, ==)
            }
            for t in SymbolTranslators.all {
                check("translator.symbol", "\(t.provider) \(tag)", swift: { t.symbol(for: i) },
                      rust: { (RustCore.translate(t.provider, "symbol", instrument: i, now: now)).map { $0 as? String } }, live: false, ==)
                check("translator.lookup", "\(t.provider) \(tag)", swift: { t.needsLookup(i) },
                      rust: { RustCore.translate(t.provider, "needsLookup", instrument: i) as? Bool }, ==)
            }
            check("ibkr.searchKey", tag, swift: { IBKRTranslator().searchKey(i) },
                  rust: { RustCore.translate("IBKR", "searchKey", instrument: i).map { $0 as? [String: String] } }, ==)
        }
        // Broker-side symbols read back.
        let brokerSymbols = ["$SPX", "/ES", "/ESZ26", "/ESZ6", "/ZN", "/XX", "BRK/B", "BTC/USD", "ETH/USDT", "AAPL:2026:12:18:CALL:200",
                             "AAPL:2026:12:18:PUT:202.5", "AAPL:2026:12:18:PUT:x", "AAPL  261218C00200000", "^GSPC", "^FOO", "DX-Y.NYB",
                             "0700.HK", "RCI-B.TO", "ZCZ26.CBT", "ZCZ26.XYZ", "EURUSD=X", "CL=F", "BTC-USD", "BRK-B", "7203.T", "MC.PA", "AAPL"]
        for raw in brokerSymbols {
            for t in SymbolTranslators.all {
                check("translator.instrument", "\(t.provider) \(raw)", swift: { t.instrument(from: raw) },
                      rust: { RustCore.instrument(RustCore.translate(t.provider, "instrument", symbol: raw, now: now)) }, live: false, ==)
            }
        }
        // Futures codes for every root.
        for root in Self.futuresRoots {
            for sfx in ["1!", "2!", "13!", "Z6", "H7", "Z26", "M2027", "F", "Q5", "=F", "Z26.CBT"] {
                let raw = root + sfx
                check("futuresInfo", raw, swift: { Self.fi(FuturesInfo.of(raw)) }, rust: { RustCore.futuresInfo(raw, now: now).map { Self.fi($0) } }, live: false, ==)
            }
            check("futuresRoot", root, swift: { FuturesInfo.root(root).map { "\($0.0)|\($0.1)" } },
                  rust: { RustCore.futuresRoot(root).map { $0.map { "\($0.0)|\($0.1)" } } }, ==)
        }
        for root in ["", "XX", "es", "ESX"] {
            check("futuresRoot", root, swift: { FuturesInfo.root(root).map { "\($0.0)|\($0.1)" } },
                  rust: { RustCore.futuresRoot(root).map { $0.map { "\($0.0)|\($0.1)" } } }, ==)
        }
        report()
    }

    func testPureTime() {
        let now = refNow
        // US sessions: every 7 minutes over two years (both DST changes), odd fractions, before 1970.
        var times: [Double] = stride(from: 1_700_000_000.0, to: 1_763_000_000, by: 420).map { $0 }
        times += [0, -1, -86_400.5, 1_710_052_199.999, 1_710_052_200, 1_710_052_200.5, 1_730_613_599.75, 4_102_444_800, 1e10]
        for t in times {
            check("usSession", "\(t)", swift: { "\(USSession.of(Date(timeIntervalSince1970: t)))" },
                  rust: { ["regular", "pre", "post", "overnight"][Int(RustCore.usSession(Date(timeIntervalSince1970: t)))] }, ==)
        }
        for sec in [0.0, 0.4, 0.5, 29.5, 59, 60, 89.5, 3599, 3600, 3661, 86_399, 86_400, 86_401, 129_600, 302_400.5, 1e7, 3.3e9, -45, -3_700, -200_000, .nan, .infinity] {
            for intraday in [false, true] where sec.isFinite {
                check("elapsed", "\(sec) \(intraday)", swift: { Elapsed.format(sec, intraday: intraday) }, rust: { RustCore.elapsed(sec, intraday: intraday) }, ==)
            }
        }
        for iv in Interval.allCases {
            for sup in [[1, 5, 15, 60], [1], [], [5, 60, 1440], [7], [60, 240], [-5, 5], [1440], [2, 3]] {
                check("intervalBase", "\(iv.rawValue) \(sup)", swift: { iv.base(from: sup) }, rust: { RustCore.intervalBase(iv, sup) }, ==)
            }
            check("levelName", iv.rawValue, swift: { VolumeProfile.levelName(iv) }, rust: { RustCore.intervalTable[iv]?.levelName }, ==)
            check("defaultPeriod", iv.rawValue, swift: { VolumeProfile.defaultPeriod(for: iv) }, rust: { RustCore.intervalTable[iv]?.defaultPeriod }, ==)
            check("span", iv.rawValue, swift: { VolumeProfile.span(iv) }, rust: { RustCore.intervalTable[iv]?.span }, same)
            for chart in Interval.allCases {
                check("profileSource", "\(iv.rawValue) \(chart.rawValue)", swift: { VolumeProfile.source(period: iv, chart: chart) },
                      rust: { RustCore.profileSource(period: iv, chart: chart) }, ==)
            }
        }
        check("profilePeriods", "all", swift: { VolumeProfile.periods }, rust: { RustCore.profilePeriods }, ==)
        // Calendar periods and formula buckets.
        let zones = ["America/New_York", "UTC", "Europe/Rome", "Asia/Tokyo", "Australia/Sydney", "America/Sao_Paulo", "Asia/Kolkata",
                     "Pacific/Chatham", "America/Havana", "Asia/Tehran"]
        var pts: [Double] = stride(from: 1_514_764_800.0, to: 1_800_000_000, by: 86_400 * 3.37).map { $0 }
        pts += [0, 1_710_048_600, 1_710_052_199.5, 1_730_613_600, 1_541_289_600, 1_541_300_000, 1_729_987_200, 1_711_846_800 + 0.25]
        for t in pts {
            let d = Date(timeIntervalSince1970: t)
            for p in Interval.allCases {
                for utc in [false, true] {
                    check("periodStart", "\(t) \(p.rawValue) \(utc)", swift: { VolumeProfile.periodStart(d, p, utc: utc) },
                          rust: { RustCore.periodStart(d, p, utc: utc) }, ==)
                }
            }
            for iv in [Interval.m5, .h1, .d1, .d2, .w1, .mo1, .mo12] {
                for z in zones {
                    let tz = TimeZone(identifier: z)!
                    check("bucket", "\(t) \(iv.rawValue) \(z)", swift: { ExpressionProvider.bucket(d, iv, timeZone: tz) },
                          rust: { RustCore.bucket(d, iv, timeZone: tz) }, ==)
                }
            }
        }
        // Time zones: settings for symbols, validity, offsets, cities, titles, recents.
        let settings = ["exchange", "utc", "local", "Europe/London", "Asia/Calcutta", "US/Eastern", "EST", "GMT", "UTC", "bogus", "",
                        "America/Argentina/Buenos_Aires", "Asia/Kathmandu", "Etc/GMT+5", "Exchange"]
        for setting in settings {
            check("tzValid", setting, swift: { ChartTimeZone.isValid(setting) }, rust: { RustCore.zoneValid(setting) }, ==)
        }
        for raw in Self.allSymbols {
            check("exchangeZone", raw, swift: { ChartTimeZone.exchangeZone(raw).identifier },
                  rust: { RustCore.zoneID("exchange", symbol: raw, perp: Self.perps(raw), now: now).flatMap { TimeZone(identifier: $0)?.identifier } }, live: false, ==)
            for setting in ["utc", "local", "Asia/Tokyo", "bogus"] {
                check("zone", "\(setting) \(raw)", swift: { ChartTimeZone.zone(setting, symbol: raw).identifier },
                      rust: { RustCore.zoneID(setting, symbol: raw, perp: Self.perps(raw), now: now).flatMap { TimeZone(identifier: $0)?.identifier } }, live: false, ==)
            }
        }
        let ids = ["America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles", "America/Anchorage", "Pacific/Honolulu",
                   "America/Toronto", "America/Mexico_City", "America/Sao_Paulo", "America/Argentina/Buenos_Aires", "America/St_Johns",
                   "America/Caracas", "America/Havana", "Atlantic/Azores", "Europe/London", "Europe/Dublin", "Europe/Lisbon", "Europe/Paris",
                   "Europe/Berlin", "Europe/Rome", "Europe/Zurich", "Europe/Helsinki", "Europe/Istanbul", "Europe/Moscow", "Africa/Cairo",
                   "Africa/Johannesburg", "Africa/Lagos", "Asia/Jerusalem", "Asia/Tehran", "Asia/Dubai", "Asia/Kabul", "Asia/Karachi",
                   "Asia/Kolkata", "Asia/Calcutta", "Asia/Kathmandu", "Asia/Dhaka", "Asia/Yangon", "Asia/Bangkok", "Asia/Singapore",
                   "Asia/Shanghai", "Asia/Hong_Kong", "Asia/Taipei", "Asia/Seoul", "Asia/Tokyo", "Australia/Eucla", "Australia/Adelaide",
                   "Australia/Darwin", "Australia/Sydney", "Australia/Lord_Howe", "Pacific/Auckland", "Pacific/Chatham", "Pacific/Kiritimati",
                   "Pacific/Pago_Pago", "Etc/GMT+12", "Etc/GMT-14", "Etc/GMT+5", "US/Eastern", "EST", "America/Indiana/Indianapolis",
                   "America/Kentucky/Louisville", "America/North_Dakota/New_Salem"]
        for id in ids + ["UTC", "GMT", "Foo", "A/B/C_D", "", "/", "//", "A/", "A//B_", "New_York"] {
            check("city", id, swift: { ChartTimeZone.city(id) }, rust: { RustCore.city(id) }, ==)
            guard let tz = TimeZone(identifier: id) else { continue }
            for t in [1_704_067_200.0, 1_719_792_000] {
                let d = Date(timeIntervalSince1970: t)
                check("tzOffset", "\(id) \(t)", swift: { ChartTimeZone.offset(tz, at: d) }, rust: { RustCore.offsetLabel(seconds: tz.secondsFromGMT(for: d)) }, ==)
            }
        }
        for setting in settings {
            for raw in ["AAPL", "COINBASE:BTCUSD", "ES1!", "7203.T", ""] {
                check("tzTitle", "\(setting) \(raw)", swift: { ChartTimeZone.title(setting, symbol: raw) }, rust: {
                    let tz = ChartTimeZone.zone(setting, symbol: raw)
                    return RustCore.zoneTitle(setting, zone: tz.identifier, seconds: tz.secondsFromGMT())
                }, live: false, ==)
            }
        }
        var rec: [String] = []
        for id in ["Europe/Rome", "utc", "Asia/Tokyo", "Europe/Rome", "local", "A", "B", "C", "D", "E", "Asia/Tokyo", "exchange", "F"] {
            let before = rec
            check("tzRecent", "\(before) \(id)", swift: { [ChartTimeZone.exchange, ChartTimeZone.utc, ChartTimeZone.local].contains(id) ? before : Array(([id] + before.filter { $0 != id }).prefix(6)) },
                  rust: { RustCore.noteRecent(before, id) }, ==)
            rec = RustCore.noteRecent(before, id) ?? before
        }
        // Option days.
        for t in stride(from: 1_700_000_000.0, to: 1_830_000_000, by: 86_400 * 1.73) {
            let d = Date(timeIntervalSince1970: t)
            check("optionDays.day", "\(t)", swift: { OptionDays.day(d) }, rust: { RustCore.optionDays("day", d) as? String }, ==)
            check("optionDays.label", "\(t)", swift: { OptionDays.label(d) }, rust: { RustCore.optionDays("label", d) as? String }, ==)
            check("optionDays.year", "\(t)", swift: { OptionDays.year(d) }, rust: { (RustCore.optionDays("year", d) as? NSNumber)?.intValue }, ==)
            for from in [1_700_000_000.0, 1_765_584_000, 1_765_605_600, 1_800_000_000.5] {
                let f = Date(timeIntervalSince1970: from)
                check("optionDays.dte", "\(t) \(from)", swift: { OptionDays.dte(d, from: f) },
                      rust: { (RustCore.optionDays("dte", d, now: f) as? NSNumber)?.intValue }, ==)
            }
        }
        report()
    }

    func testPureIndicators() {
        for k in StudyKind.allCases {
            check("kind.overlay", k.rawValue, swift: { k.overlay }, rust: { RustCore.kindTable.kinds[k.rawValue]?.overlay }, ==)
            check("kind.short", k.rawValue, swift: { k.short }, rust: { RustCore.kindTable.kinds[k.rawValue]?.short }, ==)
            check("kind.keywords", k.rawValue, swift: { k.keywords }, rust: { RustCore.kindTable.kinds[k.rawValue]?.keywords }, ==)
            check("kind.params", k.rawValue, swift: { k.params.map { "\($0.0)=\($0.1.bitPattern)" } },
                  rust: { RustCore.kindTable.kinds[k.rawValue]?.params.map { "\($0.0)=\($0.1.bitPattern)" } }, ==)
            check("kind.color", k.rawValue, swift: { k.defaultColor }, rust: { RustCore.kindTable.kinds[k.rawValue]?.color }, ==)
            check("kind.source", k.rawValue, swift: { k.defaultSource }, rust: { RustCore.kindTable.kinds[k.rawValue].map { $0.source } }, ==)
            check("kind.ma", k.rawValue, swift: { k.defaultMA }, rust: { RustCore.kindTable.kinds[k.rawValue].map { $0.ma } }, ==)
            check("kind.offset", k.rawValue, swift: { k.takesOffset }, rust: { RustCore.kindTable.kinds[k.rawValue]?.offset }, ==)
            for i in 0...k.params.count {
                check("kind.integer", "\(k.rawValue) \(i)", swift: { k.isInteger(i) }, rust: { RustCore.kindTable.kinds[k.rawValue]?.integer[i] }, ==)
            }
        }
        for src in PriceSource.allCases {
            check("source.title", src.rawValue, swift: { src.title }, rust: { RustCore.kindTable.sources[src.rawValue] }, ==)
        }
        for m in MovingAverage.Kind.allCases {
            check("ma.title", m.rawValue, swift: { m.title }, rust: { RustCore.kindTable.mas[m.rawValue] }, ==)
        }
        let lists: [[MovingAverage.Kind]] = [[], [.ema], [.ema, .ema], [.sma], [.sma, .sma, .sma], [.ema, .sma], [.sma, .ema, .ema], [.wma], [.ema, .wma],
                                             [.ema, .sma, .hma], [.vwma, .vwma], [.smma], [.dema, .tema]]
        for l in lists {
            let mas = l.map { MovingAverage(kind: $0, length: 20, colorHex: "#fff") }
            for narrow in [false, true] {
                check("ma.setTitle", "\(l) \(narrow)", swift: { MovingAverage.title(mas, narrow: narrow) }, rust: { RustCore.maTitle(l, narrow: narrow) }, ==)
            }
        }
        let series: [String: [Bar]] = ["main": Self.bars(400, seed: 7), "short": Self.bars(3, seed: 9), "empty": [],
                                       "nan": Self.bars(60, seed: 13).enumerated().map { i, b in i % 9 == 4 ? Bar(time: b.time, open: .nan, high: b.high, low: b.low, close: .nan, volume: b.volume) : b }]
        for (name, b) in series.sorted(by: { $0.key < $1.key }) {
            for src in PriceSource.allCases {
                check("source.values", "\(src.rawValue) \(name)", swift: { src.values(b) }, rust: { RustCore.sourceValues(src, b) }, same)
            }
            for k in MovingAverage.Kind.allCases {
                for src in [PriceSource?.none, .hl2, .ohlc4] {
                    for (len, off) in [(1, nil), (9, 0), (20, 3), (50, -7), (500, 2), (0, nil), (-3, 1)] as [(Int, Int?)] {
                        let m = MovingAverage(kind: k, length: len, colorHex: "#000", source: src, offset: off)
                        check("ma.values", "\(k.rawValue) \(src?.rawValue ?? "-") \(len) \(off ?? 0) \(name)", swift: { m.values(b) },
                              rust: { RustCore.maValues(kind: k, source: src ?? .close, length: len, offset: off ?? 0, b) }, same)
                    }
                }
            }
        }
        // Study.styled: every kind's output under a set of styles.
        let b = series["main"]!
        var styles: [StudyStyle?] = [nil, StudyStyle()]
        var s1 = StudyStyle(); s1.offset = 3; styles.append(s1)
        var s2 = StudyStyle(); s2.offset = -2; s2.precision = 4; s2.levels = [80, 20, 50]; styles.append(s2)
        var s3 = StudyStyle(); s3.lines = ["Upper": LineStyle(color: "#123456", width: 2.5, dashed: true, hidden: nil),
                                           "Signal": LineStyle(color: nil, width: nil, dashed: false, hidden: true),
                                           "MACD": LineStyle(color: "#ABCDEF"), "Histogram": LineStyle(color: "#00FF00", dashed: true),
                                           "RSI": LineStyle(width: 0.25, dashed: true)]; styles.append(s3)
        var s4 = StudyStyle(); s4.showLevels = false; s4.levelFill = true; styles.append(s4)
        var s5 = StudyStyle(); s5.levelFill = false; s5.precision = -2; styles.append(s5)
        var s6 = StudyStyle(); s6.source = .hl2; styles.append(s6)
        var s7 = StudyStyle(); s7.lines = [:]; styles.append(s7)
        var s8 = StudyStyle(); s8.levels = []; s8.offset = 0; styles.append(s8)
        var s9 = StudyStyle(); s9.precision = 2; styles.append(s9)
        for k in StudyKind.allCases where k != .vpVisible && k != .vpFixed {
            let base = swiftOnly { Study(k).compute(b, intraday: false) }
            var withMeta = base; withMeta.levelFill = true; withMeta.precision = 1; withMeta.note = "n"; withMeta.noteDetail = "d"
            for (i, st) in styles.enumerated() {
                var study = Study(k); study.style = st
                for (oi, out) in [base, withMeta].enumerated() {
                    check("styled", "\(k.rawValue) \(i) \(oi)", swift: { study.styled(out) }, rust: { RustCore.styled(st, out) }, same)
                }
            }
        }
        report()
    }

    func testPureMisc() {
        for raw in ["GBp", "GBX", "ZAc", "ZAX", "ILA", "usd", "EUR", "gbp", "", "Äb", "ılA"] {
            check("currencyMajor", raw, swift: { "\(Currencies.major(raw).0) \(Currencies.major(raw).1.bitPattern)" },
                  rust: { RustCore.currencyMajor(raw).map { "\($0.0) \($0.1.bitPattern)" } }, ==)
        }
        for h in ["#ABC", "abc", "#aabbcc", "AABBCC", " #abc ", "\t#abc\t", "#abcd", "#GGGGGG", "", "#", "##abc", "abcdef0", "#12345", "１２３",
                  "#ÀBC", " 123456\n", "\n#123456", "#ａｂｃ"] {
            check("normalizedHex", h.debugDescription, swift: { Color.normalizedHex(h) }, rust: { RustCore.normalizedHex(h) }, ==)
        }
        // Formulas evaluated with values, some missing and some zero.
        var seed: UInt64 = 5
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        for text in ["AAPL/COST", "(NVDA+AMD)/2", "SPY*2-QQQ", "-SPY", "--SPY+1", "SPY/(QQQ-QQQ)", "1/SPY", "A-B-C", "(A+B)*(C-D)/E", "SPY*-1",
                     "0.1*SPY+0.30000000000000004", "A/B/C/D", "X*.5", "1e5*SPY"] {
            guard let e = Expr.parse(text) else { continue }
            for k in 0..<12 {
                var vals: [String: Double?] = [:]
                for s in e.symbols.sorted() { vals[s] = k == 3 ? nil : k == 5 ? 0 : k == 7 ? -rnd() * 100 : rnd() * 1000 }
                let v = vals
                check("exprEval", "\(text) \(k)", swift: { e.eval { v[$0] ?? nil } }, rust: { RustCore.eval(e, v) }, same)
            }
        }
        // Option math and strategies.
        for right in OptionRight.allCases {
            for s in [0.0, 50, 99.99, 100, 250, -5, .nan] {
                for k in [0.0, 100, 1e9, -1] {
                    check("intrinsic", "\(right) \(s) \(k)", swift: { OptionMath.intrinsic(right, s: s, k: k) }, rust: { RustCore.intrinsic(right, s: s, k: k) }, same)
                }
            }
        }
        for (e, n) in [(1_750_000_000.0, 1_740_000_000.0), (1_740_000_000, 1_750_000_000), (1_750_000_000.5, 1_750_000_000), (0, 0)] {
            check("years", "\(e) \(n)", swift: { OptionMath.years(Date(timeIntervalSince1970: e), from: Date(timeIntervalSince1970: n)) },
                  rust: { RustCore.scalar(5, e, n) }, same)
        }
        let now = 1_750_000_000.0
        for (pi, p) in StrategyPreset.allCases.enumerated() {
            for variant in 0..<4 {
                var st = OptionStrategy(symbol: "X")
                st.model = variant == 2 ? .black76 : .bsm
                st.yield = variant == 1 ? 0.015 : 0
                st.multiplier = variant == 3 ? 0.5 : 100
                let spot = 100.0, step = 5.0
                for (li, l) in p.legs.enumerated() {
                    let expiry = now + (l.3 ? 60 : 30) * 86400 + Double(variant) * 86400
                    st.legs.append(OptionLeg(kind: l.0, quantity: l.1, strike: l.0 == .underlying ? spot : spot + Double(l.2) * step,
                                             expiry: Date(timeIntervalSince1970: expiry), price: 1.5 + Double(li), iv: 0.2 + Double((pi + li) % 5) * 0.04))
                }
                let tag = "\(p.rawValue) #\(variant)"
                check("strategy.entryCost", tag, swift: { st.entryCost }, rust: { RustCore.num(RustCore.strategyEval(st, "entryCost")) }, same)
                for (s, d, shift) in [(100.0, now, 0.0), (80, now + 86400 * 10, 0.1), (130, now + 86400 * 90, -0.5), (0, now, 0), (100, now + 0.5, 2)] {
                    let date = Date(timeIntervalSince1970: d)
                    check("strategy.value", "\(tag) \(s) \(d) \(shift)", swift: { st.value(at: s, on: date, ivShift: shift) },
                          rust: { RustCore.num(RustCore.strategyEval(st, "value", s: s, date: date, shift: shift)) }, same)
                    check("strategy.pnl", "\(tag) \(s) \(d) \(shift)", swift: { st.pnl(at: s, on: date, ivShift: shift) },
                          rust: { RustCore.num(RustCore.strategyEval(st, "pnl", s: s, date: date, shift: shift)) }, same)
                    check("strategy.greeks", "\(tag) \(s) \(d) \(shift)", swift: { st.greeks(spot: s, on: date, ivShift: shift) }, rust: {
                        guard let g = RustCore.strategyEval(st, "greeks", s: s, date: date, shift: shift) as? [Any], g.count == 5 else { return nil }
                        let v = g.compactMap(RustCore.num)
                        return v.count == 5 ? OptionGreeks(delta: v[0], gamma: v[1], theta: v[2], vega: v[3], rho: v[4]) : nil
                    }, same)
                }
            }
        }
        // Magnet.
        for (fi, count) in [(0.0, 10), (0.49, 10), (0.5, 10), (1.5, 10), (-0.5, 10), (-3, 10), (9.4, 10), (9.6, 10), (100, 10), (3, 0), (3, -1), (.nan, 5), (.infinity, 5)] {
            check("magnet.index", "\(fi) \(count)", swift: { Magnet.barIndex(fIndex: fi, count: count) }, rust: { RustCore.magnetIndex(fIndex: fi, count: count) }, ==)
        }
        let bar = Bar(time: Date(timeIntervalSince1970: 0), open: 10, high: 12, low: 9, close: 11, volume: 1)
        let flat = Bar(time: Date(timeIntervalSince1970: 0), open: 10, high: 10, low: 10, close: 10, volume: 1)
        for b in [bar, flat] {
            for py in stride(from: -50.0, through: 250, by: 7.5) {
                let y: (Double) -> CGFloat = { CGFloat(200 - ($0 - 8) * 40) }
                check("magnet.snap", "\(b.high) \(py)", swift: { Magnet.snapPrice(b, pointerY: CGFloat(py), y: y) },
                      rust: { RustCore.magnetSnap(b, ys: [b.high, b.low, b.open, b.close].map { Double(y($0)) }, pointerY: py) }, same)
            }
        }
        for (c, h) in [(CGPoint(x: 10, y: 10), nil), (CGPoint(x: 10, y: 10), CGPoint(x: 13, y: 14)), (CGPoint(x: 10, y: 10), CGPoint(x: 14, y: 15)),
                       (CGPoint(x: 0, y: 0), CGPoint(x: 6, y: 0)), (CGPoint(x: 0, y: 0), CGPoint(x: 6.0001, y: 0))] as [(CGPoint, CGPoint?)] {
            check("magnet.click", "\(c) \(String(describing: h))", swift: { Magnet.clickLocation(c, hover: h) }, rust: { RustCore.clickLocation(c, hover: h) }, ==)
        }
        // Visible-range VWAP (ChartView), from several first bars.
        let cs = GoldenExportTests.calendarSeries
        for (name, from) in [("hourly", 0), ("hourly", 37), ("hourly", 259), ("hourly", 400), ("daily", 100)] {
            var st = Study(.vwap); st.vw?.anchor = "visible"; st.vw?.bands = [true, false, true]
            check("vwap.visible", "\(name) \(from)", rust: { RustCore.visibleVWAP(st, cs[name]!, from: max(0, min(from, cs[name]!.count - 1)), utc: false) })
        }
        report()
    }

    /// The visual order on the price chart (Layers.swift, now the Rust core's layers.rs): shipped order, resolving a
    /// saved order, moves, titles, against the Swift answers recorded before the Swift copy went.
    func testLayers() {
        func st(_ k: StudyKind, _ n: Int) -> Study {
            var s = Study(k)
            s.id = UUID(uuidString: String(format: "00000000-0000-0000-0000-%012d", n))!
            return s
        }
        let sets: [[Study]] = [[], [st(.bb, 1)], [st(.vpVisible, 2), st(.bb, 3), st(.rsi, 4)],
                               [st(.vpFixed, 5), st(.vwap, 6), st(.ichimoku, 7), st(.macd, 8), st(.vpVisible, 9)], [st(.rsi, 10), st(.atr, 11)]]
        var seed: UInt64 = 11
        func rnd(_ n: Int) -> Int { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Int((seed >> 33) % UInt64(max(n, 1))) }
        for (si, studies) in sets.enumerated() {
            for averages in [false, true] {
                for compares in [[], ["MSFT"], ["MSFT", "QQQ"]] as [[String]] {
                    let tag = "\(si) \(averages) \(compares)"
                    check("layers.present", tag, rust: { RustCore.layersPresent(studies: studies, hasAverages: averages, compares: compares) })
                    let present = Layers.present(studies: studies, hasAverages: averages, compares: compares)
                    var orders: [[String]] = [[], present, present.reversed(), ["price", "volume", "drawings"], ["st:nope", "foo", "price", "price"]]
                    for _ in 0..<6 {
                        var o = present
                        for i in stride(from: o.count - 1, to: 0, by: -1) { o.swapAt(i, rnd(i + 1)) }
                        o = Array(o.prefix(rnd(o.count + 1)))
                        if rnd(3) == 0 { o.insert("cmp:GONE", at: rnd(o.count + 1)) }
                        orders.append(o)
                    }
                    for (oi, order) in orders.enumerated() {
                        check("layers.resolve", "\(tag) #\(oi)", rust: { RustCore.layersResolve(order, present: present, studies: studies) })
                        for key in present + ["nope"] {
                            for mv in LayerMove.allCases {
                                check("layers.moved", "\(tag) #\(oi) \(key) \(mv)", rust: { RustCore.layersMoved(order, key: key, mv.rawValue, present: present, studies: studies) })
                            }
                        }
                    }
                    for key in present + ["st:nope", "cmp:", "foo", "st:"] {
                        check("layers.title", "\(tag) \(key)", rust: { RustCore.layerTitle(key, studies: studies) })
                    }
                }
            }
        }
        // A present list that isn't in shipped order (resolve takes what it's given).
        let vp = st(.vpVisible, 12)
        for order in [["price", "volume", "drawings"], ["drawings"], [], ["ma", "st:\(vp.id)"]] {
            let present = ["drawings", "st:\(vp.id)", "volume", "price", "ma"]
            check("layers.resolve", "odd \(order)", rust: { RustCore.layersResolve(order, present: present, studies: [vp]) })
        }
        report()
    }

    /// cz_viewport's one-number answers.
    static func vp1(_ op: Int32, _ a: [Double]) -> [Double]?? { RustCore.viewport(op, a).map { $0.map { Array($0.prefix(1)) } } }

    /// The chart's viewport (ChartViewport.swift): the frame (bars in view, price range, auto range) for many views,
    /// scale modes and compare lines, and every zoom / pan / price-axis gesture.
    func testViewport() {
        var seed: UInt64 = 21
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        let long = Self.bars(500, seed: 9)
        let noVol = Self.bars(40, seed: 10).map { (x: Bar) -> Bar in Bar(time: x.time, open: x.open, high: x.high, low: x.low, close: x.close, volume: 0) }
        let negative = Self.bars(60, seed: 11).enumerated().map { (i: Int, x: Bar) -> Bar in
            (20..<30).contains(i) ? Bar(time: x.time, open: x.open, high: x.high, low: -5, close: -1, volume: x.volume) : x
        }
        let sets: [(String, [Bar])] = [("long", long), ("short", Array(long.prefix(8))), ("noVol", noVol), ("negative", negative), ("one", [long[0]]), ("empty", [])]
        func line(_ b: [Bar], _ k: Double, nanEvery: Int) -> [Double] {
            b.enumerated().map { (i: Int, x: Bar) -> Double in nanEvery > 0 && i % nanEvery == 0 ? .nan : x.close * k + Double(i % 7) }
        }
        let fitEq: (ChartViewport.Fit?, ChartViewport.Fit?) -> Bool = { Self.fingerprint($0 as Any) == Self.fingerprint($1 as Any) }
        for (name, b) in sets {
            let cmpSets: [[[Double]]] = [[], [line(b, 0.5, nanEvery: 0)], [line(b, 1.7, nanEvery: 5), line(b, 0.02, nanEvery: 0)], [[1, 2, 3]],
                                         [b.map { _ in Double.nan }]]
            for k in 0..<400 {
                let cmp = pick(cmpSets)
                let offset = pick([-30.0, -2, 0, 0.5, 3.7, 100, 480, 1000, rnd() * 600 - 100])
                let count = pick([5.0, 37.5, 150, 600, 1, rnd() * 800 + 1])
                let plot = pick([CGRect(x: 0, y: 0, width: 800, height: 500), CGRect(x: 0, y: 120, width: 1100.5, height: 380), CGRect(x: 0, y: 0, width: 10, height: 10)])
                let o = ChartOptions(log: rnd() < 0.4, inverted: rnd() < 0.3, percent: rnd() < 0.4, locked: false, autoScale: rnd() < 0.5)
                let manual: ChartViewport.Range? = rnd() < 0.4 ? (90 + rnd() * 10, 130 + rnd() * 10) : nil
                let scale: PriceScale? = rnd() < 0.5 ? PriceScale(stretch: 0.5 + rnd(), shift: rnd() - 0.5) : nil
                let vol = rnd() < 0.7
                let tag = "\(name) #\(k)"
                check("viewport.fit", tag, rust: { RustCore.viewportFit(bars: b, compares: cmp, offset: offset, count: count, plot: plot, options: o,
                                                   showVolume: vol, manual: manual, scale: scale) })
            }
        }
        // Gestures and clamps.
        let eq: ([Double]?, [Double]?) -> Bool = { Self.fingerprint($0 as Any) == Self.fingerprint($1 as Any) }
        for k in 0..<600 {
            let n = pick([0, 1, 8, 150, 5000])
            let w = CGFloat(pick([10.0, 299, 300, 800, 1337.5, 4000]))
            let c = pick([1.0, 5, 13.3, 150, 900, 1e6, rnd() * 2000])
            let off = pick([-500.0, -40, -1, 0, 2.5, 140, 1e6, rnd() * 400 - 200])
            let d = pick([-30.0, -1, 0, 0.25, 4, 120, rnd() * 200 - 100])
            let m = pick([0.01, 0.05, 0.5, 1, 1.7, 20])
            let r: ChartViewport.Range = pick([(100, 120), (0, 0), (-5, 5), (rnd() * 100, rnd() * 100 + 100)])
            let t = "\(k)"
            check("viewport.clampCount", t, rust: { Self.vp1(1, [c, Double(w), Double(n)]) })
            check("viewport.clampOffset", t, rust: { Self.vp1(2, [off, c, Double(n)]) })
            check("viewport.scrollPan", t, rust: { Self.vp1(3, [off, d, Double(w), c, Double(n)]) })
            check("viewport.dragPan", t, rust: { Self.vp1(4, [off, d, Double(w / 100), c, Double(n)]) })
            for precise in [false, true] {
                check("viewport.scrollZoom", "\(t) \(precise)", rust: { Self.vp1(5, [c, d / 10, precise ? 1 : 0, Double(w), Double(n)]) })
            }
            check("viewport.pinchZoom", t, rust: { Self.vp1(6, [c, m, Double(w), Double(n)]) })
            let target = pick([c, c + 0.005, 150, 3, rnd() * 900])
            check("viewport.applyZoom", t, rust: { RustCore.viewport(7, [target, c, off, Double(w), Double(n)]) })
            check("viewport.axisStretch", t, rust: { RustCore.viewport(8, [r.lo, r.hi, d]) })
            check("viewport.pinchPrice", t, rust: { RustCore.viewport(9, [r.lo, r.hi, m]) })
            for inv in [false, true] {
                check("viewport.dragPrice", "\(t) \(inv)", rust: { RustCore.viewport(10, [r.lo, r.hi, d, Double(w / 2), inv ? 1 : 0]) })
            }
            let a: ChartViewport.Range = pick([(90, 110), (5, 5), (10, 0), (rnd() * 50, rnd() * 50 + 60)])
            check("viewport.priceScale", t, rust: { RustCore.viewport(11, [r.lo, r.hi, a.lo, a.hi]) })
            let ps = PriceScale(stretch: m, shift: d / 100)
            check("viewport.scaleApply", t, rust: { RustCore.viewport(12, [ps.stretch, ps.shift, a.lo, a.hi]) })
        }
        report()
    }

    /// The chart's axes and crosshair (ChartAxes, axis.rs) against ChartView's Swift answers (recorded before its copy went).
    func testAxes() {
        var seed: UInt64 = 33
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        // Through DST changes, month and year ends, in several bar sizes.
        let sets: [(String, [Bar])] = [
            ("1d", Self.bars(900, seed: 3, t0: 1_690_000_000, step: 86_400)),
            ("1m", Self.bars(900, seed: 4, t0: 1_699_140_000, step: 60)),
            ("5m", Self.bars(900, seed: 5, t0: 1_710_000_000, step: 300)),
            ("1h", Self.bars(900, seed: 6, t0: 1_698_000_000, step: 3_600)),
            ("1w", Self.bars(600, seed: 7, t0: 1_500_000_000, step: 604_800)),
            ("1mo", Self.bars(300, seed: 8, t0: 1_000_000_000, step: 2_629_800)),
            ("odd", Self.bars(400, seed: 9, t0: 1_700_000_000.5, step: 1_799.25)),
            ("one", Self.bars(1, seed: 10)),
        ]
        let zones = ["America/New_York", "UTC", "Asia/Tokyo", "Europe/London", "Asia/Kolkata", "Australia/Lord_Howe", "America/Chicago"]
        for (name, b) in sets {
            for k in 0..<250 {
                let plot = pick([CGRect(x: 0, y: 0, width: 800, height: 500), CGRect(x: 0, y: 120, width: 1100.5, height: 380),
                                 CGRect(x: 0, y: 0, width: 140, height: 90), CGRect(x: 0, y: 30, width: 3000, height: 1200)])
                let o = ChartOptions(log: rnd() < 0.4, inverted: rnd() < 0.3, percent: rnd() < 0.4, locked: false, autoScale: rnd() < 0.5)
                let offset = pick([-30.0, 0, 3.7, 100, rnd() * 600 - 100])
                let count = pick([5.0, 37.5, 150, 600, 2000, rnd() * 800 + 1])
                guard let fit = RustCore.viewportFit(bars: b, compares: [], offset: offset, count: count, plot: plot, options: o,
                                                     showVolume: true, manual: nil, scale: nil) ?? nil else { continue }
                var lo = fit.lo, hi = fit.hi
                if rnd() < 0.2 { lo = pick([-50.0, 0, 1e-12, 1e6]); hi = lo + pick([1e-9, 0.37, 15, 1e7]) }
                let v = ChartAxes.View(start: fit.start, end: fit.end, lastIndexF: fit.lastIndexF, perBar: fit.perBar, lo: lo, hi: hi,
                                       plot: plot, base: fit.base, log: o.log, percent: o.percent, inverted: o.inverted)
                let fullH = plot.height + pick([0.0, 0, 120, 260.5])
                let hover: CGPoint? = rnd() < 0.15 ? nil : CGPoint(
                    x: pick([plot.minX, plot.maxX, plot.maxX - 0.001, -3, rnd() * Double(plot.width), rnd() * Double(plot.width)]),
                    y: pick([plot.minY, plot.maxY, plot.maxY - 20, fullH, fullH - 0.5, -1, rnd() * Double(fullH + 10), rnd() * Double(plot.height) + Double(plot.minY)]))
                let bottom = pick([CGFloat(22), plot.height * 0.18])
                let sync: Date? = rnd() < 0.3 ? nil
                    : pick([b[0].time.addingTimeInterval(-1), b[min(b.count - 1, Int(rnd() * Double(b.count)))].time,
                            b[min(b.count - 1, Int(rnd() * Double(b.count)))].time.addingTimeInterval(7), b[b.count - 1].time.addingTimeInterval(1e6)])
                let zone = TimeZone(identifier: pick(zones))!
                check("axes", "\(name) #\(k)",
                      rust: { ChartAxes.compute(bars: b, view: v, fullHeight: fullH, hover: hover, sync: sync, bottomZone: bottom, zone: zone).map(Self.flat) })
            }
        }
        report()
    }

    /// The legend's numbers (ChartAxes.legend, legend.rs) against ChartView's Swift answers (recorded before its copy went).
    func testLegend() {
        var seed: UInt64 = 44
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        let long = Self.bars(600, seed: 12)
        var zero = Self.bars(50, seed: 13)
        zero[20] = Bar(time: zero[20].time, open: 0, high: 0, low: 0, close: 0, volume: 0)
        let sets: [(String, [Bar])] = [("long", long), ("zero", zero), ("one", [long[0]]), ("empty", [])]
        for (name, b) in sets {
            func line(_ k: Double, nanEvery: Int, count: Int) -> [Double] {
                (0..<count).map { (i: Int) -> Double in nanEvery > 0 && i % nanEvery < 3 ? .nan : (i < b.count ? b[i].close : 100) * k + Double(i % 5) }
            }
            for k in 0..<500 {
                let plot = pick([CGRect(x: 0, y: 0, width: 800, height: 500), CGRect(x: 0, y: 120, width: 1100.5, height: 380), CGRect(x: 0, y: 0, width: 10, height: 10)])
                let o = ChartOptions(log: rnd() < 0.4, inverted: rnd() < 0.3, percent: rnd() < 0.5, locked: false, autoScale: true)
                let fit = b.isEmpty ? nil : RustCore.viewportFit(bars: b, compares: [], offset: pick([-20.0, 0, 7.5, rnd() * 300]),
                                                                  count: pick([5.0, 150, 900, rnd() * 400 + 1]), plot: plot, options: o,
                                                                  showVolume: true, manual: nil, scale: nil) ?? nil
                let v = fit.map { ChartAxes.View(start: $0.start, end: $0.end, lastIndexF: $0.lastIndexF, perBar: $0.perBar, lo: $0.lo, hi: $0.hi,
                                                 plot: plot, base: $0.base, log: o.log, percent: o.percent, inverted: o.inverted) }
                    ?? ChartAxes.View(start: 0, end: 0, lastIndexF: 0, perBar: 1, lo: 0, hi: 1, plot: plot, base: 1, log: o.log, percent: o.percent, inverted: o.inverted)
                let hover: CGPoint? = rnd() < 0.2 ? nil : CGPoint(x: pick([plot.maxX, plot.maxX - 0.01, -5, rnd() * Double(plot.width)]),
                                                                 y: pick([-1, 0, rnd() * 600]))
                let cmps: [[Double]] = pick([[], [line(0.5, nanEvery: 0, count: b.count)],
                                             [line(1.3, nanEvery: 7, count: b.count), line(0.01, nanEvery: 0, count: max(0, b.count - 10)), []],
                                             [b.map { _ in Double.nan }]])
                for needY in [true, false] {
                    check("legend", "\(name) #\(k) \(needY)",
                          rust: { () -> [Double]?? in .some(ChartAxes.legend(bars: b, view: v, hover: hover, needY: needY, compares: cmps).map(Self.flat) ?? []) })
                }
            }
        }
        report()
    }

    /// Compare lines and event markers (ChartSeries; chart.rs align_compare / compare_base / compare_tag, events.rs
    /// index_events) against ChartView's Swift answers (recorded before its copy went; events oldest first).
    func testSeries() {
        var seed: UInt64 = 66
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        var gappy = Self.bars(300, seed: 17, t0: 1_700_000_000, step: 3_600)
        gappy = gappy.enumerated().map { (i: Int, x: Bar) -> Bar in
            Bar(time: x.time.addingTimeInterval(Double(i / 7) * 172_800), open: x.open, high: x.high, low: x.low, close: x.close, volume: x.volume)
        }
        let daily = Self.bars(500, seed: 18)
        let sets: [(String, [Bar], Bool)] = [("daily", daily, false), ("gappy", gappy, true), ("one", [daily[0]], false), ("empty", [], false)]
        func shifted(_ b: [Bar], by dt: Double, drop: Int) -> [Bar] {
            b.enumerated().compactMap { (i: Int, x: Bar) -> Bar? in
                drop > 0 && i % drop == 3 ? nil
                    : Bar(time: x.time.addingTimeInterval(dt), open: x.open, high: x.high, low: x.low, close: x.close * 0.7 + Double(i % 9), volume: x.volume)
            }
        }
        for (name, b, intraday) in sets {
            // Lining up (ChartView.recompute).
            for k in 0..<120 {
                let dt: Double = pick([0.0, 1, -1, 43_200, 43_201, -43_200, 3_600 * 5, -86_400 * 3, rnd() * 200_000 - 100_000])
                let other: [Bar] = pick([shifted(b, by: dt, drop: 0), shifted(b, by: dt, drop: 4), shifted(daily, by: dt, drop: 0), [Bar](), Array(shifted(b, by: dt, drop: 0).prefix(3))])
                let intra = k % 3 == 0 ? !intraday : intraday
                check("series.align", "\(name) #\(k)", rust: { () -> [Double]? in ChartSeries.align(other, to: b, intraday: intra) })
            }
            // Scaling in a frame (the tags, the percent base of the lines and tags).
            for k in 0..<400 where !b.isEmpty {
                let plot = pick([CGRect(x: 0, y: 0, width: 800, height: 500), CGRect(x: 0, y: 120, width: 1100.5, height: 380), CGRect(x: 0, y: 0, width: 10, height: 10)])
                let o = ChartOptions(log: rnd() < 0.4, inverted: rnd() < 0.3, percent: rnd() < 0.5, locked: false, autoScale: true)
                guard let fit = RustCore.viewportFit(bars: b, compares: [], offset: pick([-20.0, 0, 7.5, rnd() * 300]), count: pick([5.0, 150, 900, rnd() * 400 + 1]),
                                                     plot: plot, options: o, showVolume: true, manual: nil, scale: nil) ?? nil else { continue }
                let v = ChartAxes.View(start: fit.start, end: fit.end, lastIndexF: fit.lastIndexF, perBar: fit.perBar, lo: fit.lo, hi: fit.hi,
                                       plot: plot, base: fit.base, log: o.log, percent: o.percent, inverted: o.inverted)
                func line(_ m: Double, nanEvery: Int, count: Int) -> [Double] {
                    (0..<count).map { (i: Int) -> Double in nanEvery > 0 && i % nanEvery < 3 ? .nan : (i < b.count ? b[i].close : 100) * m + Double(i % 5) }
                }
                let lines: [[Double]] = pick([[line(0.5, nanEvery: 0, count: b.count)],
                                              [line(1.3, nanEvery: 7, count: b.count), line(0.01, nanEvery: 0, count: max(0, b.count - 10)), []],
                                              [b.map { _ in Double.nan }, line(pick([1.0, 0.2, 5, 1e-9]), nanEvery: pick([0, 4, 50]), count: b.count)]])
                check("series.scaling", "\(name) #\(k)", rust: { () -> [Double]? in
                    ChartSeries.scaling(lines, view: v).flatMap { (s: ChartSeries.Scaling) -> [Double] in
                        [s.base ?? .nan, s.tag.map { Double($0.y) } ?? .nan, s.tag?.value ?? .nan]
                    }
                })
            }
            // Events on bars (ChartView.recompute; events oldest first, as the data calls give them).
            let t0 = b.first?.time.timeIntervalSinceReferenceDate ?? 700_000_000, t1 = b.last?.time.timeIntervalSinceReferenceDate ?? t0
            for k in 0..<150 {
                let n = pick([0, 1, 3, 12, 60])
                var times: [Double] = (0..<n).map { _ in
                    pick([t0 + (t1 - t0) * rnd(), t0 - 86_400 * rnd() * 30, t1 + 86_400 * rnd() * 30, t0, t1,
                          b.isEmpty ? t0 : b[Int(rnd() * Double(b.count)) % b.count].time.timeIntervalSinceReferenceDate])
                }
                times.sort()
                let evs: [ChartEvent] = times.map { (t: Double) -> ChartEvent in
                    ChartEvent(time: Date(timeIntervalSinceReferenceDate: t), kind: rnd() < 0.5 ? .dividend : .earnings,
                               value: rnd() < 0.2 ? nil : rnd() * 3, estimate: rnd() < 0.5 ? nil : rnd() * 3)
                }
                let now = Date(timeIntervalSinceReferenceDate: pick([t1 + 1e6, t1, t0 + (t1 - t0) * 0.6, t0 - 10]))
                func flat(_ idx: [Int: [ChartEvent]]) -> [Double] {
                    idx.keys.sorted().flatMap { (i: Int) -> [Double] in
                        [Double(i)] + idx[i]!.flatMap { (e: ChartEvent) -> [Double] in
                            [e.kind == .dividend ? 0 : 1, e.time.timeIntervalSinceReferenceDate, e.value ?? .nan, e.estimate ?? .nan]
                        }
                    }
                }
                check("series.events", "\(name) #\(k)", rust: { () -> [Double]? in flat(ChartSeries.eventIndex(evs, bars: b, now: now)) })
            }
        }
        report()
    }

    /// Indicator panes (ChartPanes, panes.rs): layout, hit tests and value scales, against ChartView's Swift answers.
    func testPanes() {
        var seed: UInt64 = 77
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        for k in 0..<3000 {
            let n = pick([0, 1, 1, 2, 3, 5, 9])
            let sizes: [Double?] = (0..<n).map { _ in pick([nil, nil, rnd() * 700, 40, 600, 39.5, 120, rnd() * 50]) }
            let above = n == 0 ? 0 : Int(rnd() * Double(n + 1)) % (n + 1)
            let size = CGSize(width: pick([1200.0, 80, 5, rnd() * 2000]), height: pick([900.0, 400, 150, 60, 10, rnd() * 1600]))
            let timeAxis: CGFloat = pick([24, 36])
            let l = ChartPanes.layout(size: size, timeAxis: timeAxis, axisWidth: 76, sizes: sizes, above: above)
            let hs = l.heights, plot = l.plot
            check("panes.layout", "#\(k)", rust: { () -> [Double]? in
                [l.plot.minX, l.plot.minY, l.plot.width, l.plot.height].map { Double($0) } + l.tops.map { Double($0) } + l.heights.map { Double($0) }
            })
            for j in 0..<4 {
                let y: CGFloat = pick([rnd() * size.height, plot.minY, plot.maxY, plot.maxY + 0.5, 0, size.height,
                                       n > 0 ? l.tops[n - 1] : 0, n > 0 ? l.tops[n - 1] + hs[n - 1] : 0])
                let x: CGFloat = pick([rnd() * size.width, 0, plot.maxX, plot.maxX - 0.25, -1])
                check("panes.at", "#\(k) \(j)", rust: { () -> [Double]? in
                    [ChartPanes.pane(atY: y, plot: plot, heights: hs, above: above).map(Double.init) ?? -1,
                     ChartPanes.pane(at: CGPoint(x: x, y: y), plot: plot, heights: hs, above: above).map(Double.init) ?? -1]
                })
            }
            for (j, h) in hs.enumerated() {
                check("panes.top", "#\(k) \(j)", rust: { () -> [Double]? in [Double(ChartPanes.top(j, plot: plot, heights: hs, above: above)), Double(h)] })
            }
        }
        // Scales (ChartView.drawPanes).
        let count = 300
        for k in 0..<4000 {
            var out = StudyOutput()
            let nl = pick([1, 1, 2, 3, 4])
            for li in 0..<nl {
                let kind = pick([0, 1, 2, 3])
                let base = pick([50.0, 0, -3, 1e6, 0.001])
                let vals: [Double] = (0..<count).map { (i: Int) -> Double in
                    kind == 3 ? .nan : (kind == 2 && i % 5 == 0 ? .nan : base + sin(Double(i + li * 7) * 0.1) * pick([10.0, 0, 1e-9, 300]))
                }
                out.lines.append(StudyLine(name: "l\(li)", values: vals, colorHex: "#fff", style: rnd() < 0.25 ? .histogram : .line, hidden: rnd() < 0.2))
            }
            out.levels = pick([[], [30, 70], [0], [-100, 0, 100], [20, 50, 80], [1e9]])
            out.range = rnd() < 0.25 ? pick([(0.0, 100.0), (-1.0, 1.0)]) : nil
            let start = pick([0, 10, 150, 299, 300, Int(rnd() * 300)])
            let end = min(count, start + pick([0, 1, 5, 150, 400]))
            let stretch = pick([1.0, 1.0, 0.5, 2.3, 0.05, 20])
            let rect = CGRect(x: 0, y: pick([0.0, 520, 700.5]), width: 900, height: pick([40.0, 140, 90.25, 600, 12]))
            let last: Double? = rnd() < 0.15 ? nil : pick([50.0, -1e9, 1e9, 0, rnd() * 100])
            check("panes.scale", "#\(k)", rust: { () -> [Double]? in
                guard let s = ChartPanes.scale(out, start: start, end: end, stretch: stretch, rect: rect, last: last) else { return [] }
                return [s.lo, s.hi, s.tagY.map { Double($0) } ?? .nan] + s.marks + [Double(s.y(42.5))]
            })
        }
        report()
    }

    /// Drawings' geometry and edits (ChartDrawings, drawings.rs) against ChartView's Swift answers (recorded before its copy
    /// went; the hit tests were Core Graphics' stroked-path `contains`).
    func testDrawings() {
        var seed: UInt64 = 55
        func rnd() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 11) / Double(1 << 53) }
        func pick<T>(_ a: [T]) -> T { a[min(Int(rnd() * Double(a.count)), a.count - 1)] }
        var gappy = Self.bars(300, seed: 14, t0: 1_700_000_000, step: 3_600)
        gappy = gappy.enumerated().map { (i: Int, x: Bar) -> Bar in
            Bar(time: x.time.addingTimeInterval(Double(i / 7) * 172_800), open: x.open, high: x.high, low: x.low, close: x.close, volume: x.volume)
        }
        let sets: [(String, [Bar])] = [("daily", Self.bars(400, seed: 15)), ("gappy", gappy), ("one", Self.bars(1, seed: 16)), ("empty", [])]
        for (name, b) in sets {
            let t0 = b.first?.time.timeIntervalSinceReferenceDate ?? 0, span = Double(max(b.count, 1)) * 3_600 * 2
            for k in 0..<300 {
                let tag = "\(name) #\(k)"
                let t = Date(timeIntervalSinceReferenceDate: pick([t0 - span * rnd(), t0 + span * rnd(), b.last.map { $0.time.timeIntervalSinceReferenceDate + rnd() * 1e5 } ?? 0,
                                                                   b.isEmpty ? 0 : b[Int(rnd() * Double(b.count)) % b.count].time.timeIntervalSinceReferenceDate]))
                let x = pick([-50.0, -0.5, 0, 0.49, 0.5, 7.5, Double(b.count) - 1, Double(b.count) + 3.2, rnd() * Double(b.count + 40) - 20])
                check("drawings.index", tag, rust: { "\(ChartDrawings.index(of: t, bars: b))" })
                if !b.isEmpty {
                    check("drawings.time", tag, rust: { "\(ChartDrawings.time(atIndex: x, bars: b).timeIntervalSinceReferenceDate)" })
                }
                // A drag: handle or body, from one chart point to another.
                func cp() -> ChartPoint {
                    ChartPoint(time: b.isEmpty ? Date(timeIntervalSinceReferenceDate: rnd() * 1e8) : ChartDrawings.time(atIndex: rnd() * Double(b.count + 20) - 10, bars: b),
                               price: 50 + rnd() * 100)
                }
                var d = Drawing(tool: pick(DrawingTool.allCases), a: cp(), b: cp())
                if rnd() < 0.5 { d.c = cp() }
                // A body drag needs bars (ChartView drags only in a chart with a frame).
                let which = b.isEmpty ? pick([0, 1, 2]) : pick([-1, 0, 1, 2])
                let s = cp(), n = cp()
                check("drawings.drag", tag, rust: { Self.dkey(ChartDrawings.dragged(d, handle: which, from: s, to: n, bars: b)) })
            }
        }
        // Outlines and hits, on screen: every tool, flat and tiny shapes, points near the outline.
        let plots = [CGRect(x: 0, y: 0, width: 800, height: 500), CGRect(x: 0, y: 120, width: 1100.5, height: 380)]
        for k in 0..<6000 {
            let tool = DrawingTool.allCases[k % DrawingTool.allCases.count]
            let plot = pick(plots)
            func pt() -> CGPoint { CGPoint(x: plot.minX + rnd() * Double(plot.width), y: plot.minY + rnd() * Double(plot.height)) }
            let a = pt()
            var b = pt()
            switch k / 11 % 7 {
            case 1: b = CGPoint(x: a.x, y: b.y)
            case 2: b = CGPoint(x: b.x, y: a.y)
            case 3: b = a
            case 4: b = CGPoint(x: a.x + rnd() * 0.002, y: b.y)
            // Around Core Graphics' shortest stroked segment (1e-4). Not both sides tiny: below about 0.1 pt each, its
            // corner joins come and go with the sizes (drawings.rs keeps them square), a shape no one can draw by hand.
            case 5: b = rnd() < 0.5 ? CGPoint(x: a.x + rnd() * 3e-4, y: rnd() < 0.5 ? b.y : a.y) : CGPoint(x: b.x, y: a.y + rnd() * 3e-4)
            default: break
            }
            let c: CGPoint? = rnd() < 0.7 ? pick([pt(), CGPoint(x: a.x, y: a.y + 40), CGPoint(x: b.x, y: b.y)]) : nil
            let tag = "\(k)"
            check("drawings.outline", tag, rust: { Self.pathKey(Self.path(ChartDrawings.outline(tool, a: a, b: b, c: c, plot: plot))) })
            for j in 0..<8 {
                // Near a point of the outline, or anywhere.
                let base = pick([a, b, c ?? a, CGPoint(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2), CGPoint(x: a.x, y: b.y), pt()])
                let p = CGPoint(x: base.x + (rnd() - 0.5) * pick([4.0, 12, 30, 60]), y: base.y + (rnd() - 0.5) * pick([4.0, 12, 30, 60]))
                let w: CGFloat = pick([10, 28])
                check("drawings.hit", "\(tag).\(j)", rust: { "\(ChartDrawings.hit(tool, a: a, b: b, c: c, plot: plot, at: p, width: w))" })
            }
            let hs = c.map { [a, b, $0] } ?? [a, b]
            let q = CGPoint(x: pick([a, b, c ?? b]).x + (rnd() - 0.5) * 40, y: pick([a, b, c ?? b]).y + (rnd() - 0.5) * 40)
            let reach: CGFloat = pick([9, 24])
            check("drawings.handle", tag, rust: { "\(String(describing: ChartDrawings.handle(at: q, in: hs, reach: reach)))" })
        }
        report()
    }

    static func dkey(_ d: Drawing) -> String {
        [d.a, d.b, d.c].map { $0.map { "\($0.time.timeIntervalSinceReferenceDate),\($0.price)" } ?? "-" }.joined(separator: ";")
    }

    static func path(_ s: ChartDrawings.Shape) -> Path {
        switch s {
        case .rect(let r): return Path(r)
        case .lines(let pts):
            var p = Path()
            for k in stride(from: 0, to: pts.count - 1, by: 2) { p.move(to: pts[k]); p.addLine(to: pts[k + 1]) }
            return p
        }
    }

    static func pathKey(_ p: Path) -> String {
        var out: [String] = []
        p.forEach { (e: Path.Element) in out.append("\(e)") }
        return out.joined(separator: " ")
    }

    static func flat(_ l: ChartAxes.Legend) -> [Double] { [Double(l.index), l.change, l.changePct] + l.compares }

    static func flat(_ a: ChartAxes.Axes) -> [Double] {
        var out: [Double] = []
        for t in a.ticks { out += [t.value, Double(t.y)] }
        out.append(-1e300)
        for l in a.labels { out += [Double(l.index), Double(l.level), Double(l.x)] }
        out.append(-1e300)
        if let c = a.cross { out += [Double(c.index), Double(c.x), c.inPlot ? 1 : 0, c.price ?? -1e299] }
        out.append(-1e300)
        out.append(a.synced.map(Double.init) ?? -1)
        return out
    }

    /// What a call costs on the chart's hot paths (5,000 bars) on the Rust core, against what the Swift code took before
    /// its copies were removed (medians on an Apple-silicon Mac, release build, December 2026):
    /// `CHARTIZER_BENCH=1 swift test -c release -Xswiftc -enable-testing --filter RustCoreTests/testPerformance`.
    /// Prints the median of many runs; fails (with CHARTIZER_BENCH=1) when a path is over 1.2× the Swift time and
    /// 0.1 ms slower.
    func testPerformance() {
        let b = Self.bars(5000, seed: 3), intra = Self.bars(5000, seed: 4, t0: 1_709_900_000, step: 300)
        var paneOut = StudyOutput()
        paneOut.lines = [StudyLine(name: "a", values: b.map { $0.close }, colorHex: "#fff"), StudyLine(name: "b", values: b.map { $0.open - 100 }, colorHex: "#fff", style: .histogram)]
        paneOut.levels = [30, 70]
        let perfEvents: [ChartEvent] = stride(from: 0, to: 5000, by: 60).map { (i: Int) -> ChartEvent in
            ChartEvent(time: intra[i].time.addingTimeInterval(30), kind: i % 120 == 0 ? .dividend : .earnings, value: 0.5, estimate: nil)
        }
        let studies = StudyKind.allCases.filter { $0 != .vpVisible && $0 != .vpFixed && $0 != .netVolume }.map { Study($0) }
        func median(_ runs: Int, _ f: () -> Void) -> Double {
            f()
            var t = [Double]()
            for _ in 0..<runs { let s = DispatchTime.now().uptimeNanoseconds; f(); t.append(Double(DispatchTime.now().uptimeNanoseconds - s) / 1e6) }
            return t.sorted()[runs / 2]
        }
        let ma = MovingAverage(kind: .ema, length: 50, colorHex: "#000", offset: 2)
        // 40 bubbles (earnings without their own numbers, dividends) over 40 quarters: one frame's markers.
        var quarters: [FinPeriod] = [], markers: [EventMarkers.Item] = []
        for k in 0..<40 {
            var p = FinPeriod(key: "", end: Date(timeIntervalSince1970: 1.2e9 + Double(k) * 91 * 86400))
            p.epsActual = 1
            p.epsEst = Estimate(avg: 0.9)
            quarters.append(p)
            let kind: EventDetailView.Kind = k % 2 == 0 ? .earnings : .dividend
            let t: Double = 1.2e9 + Double(k) * 91 * 86400 + 20 * 86400
            markers.append(EventMarkers.Item(x: Double(k * 12), kind: kind, value: nil, estimate: nil, time: Date(timeIntervalSince1970: t)))
        }
        // One frame's viewport: 150 of 5,000 bars and a compare line.
        let vpLine = b.map { $0.close * 0.5 }, vpPlot = CGRect(x: 0, y: 0, width: 900, height: 500)
        let axFit = ChartViewport.fit(bars: intra, compares: [], offset: 0, count: 300, plot: vpPlot, options: ChartOptions(), showVolume: true,
                                      manual: nil, scale: nil)!
        let axView = ChartAxes.View(start: axFit.start, end: axFit.end, lastIndexF: axFit.lastIndexF, perBar: axFit.perBar, lo: axFit.lo, hi: axFit.hi,
                                    plot: vpPlot, base: axFit.base, log: false, percent: false, inverted: false)
        let axZone = TimeZone(identifier: "America/New_York")!
        // A chart's price-chart layers (ChartView.layerKeys, twice a frame: drawing and hit tests).
        let layerStudies = [Study(.vpVisible), Study(.bb), Study(.rsi), Study(.vwap), Study(.macd), Study(.ichimoku)]
        let layerOrder = ["price", "volume", "st:\(layerStudies[1].id)", "drawings"]
        let cases: [(String, Double, () -> Void)] = [
            ("heikinAshi", 0.110, { _ = heikinAshi(b) }),
            ("heikinAshi per frame", 0.107, { _ = HeikinAshiCache.bars(b) }),
            ("RSI", 0.138, { _ = Study(.rsi).compute(b, intraday: false) }),
            ("\(studies.count) studies", 9.632, { _ = Study.computeAll(studies, b, intraday: false) }),
            ("resample 5m→1h", 5.318, { _ = resample(intra, to: .h1) }),
            ("BarCleaner", 0.888, { _ = BarCleaner.clean(b, despike: true) }),
            ("display ×100", 0.130, { for _ in 0..<100 { _ = SymbolMap.display("NASDAQ:AAPL") } }),
            ("greeks ×1000", 0.046, { for i in 0..<1000 { _ = OptionMath.greeks(.call, s: 100, k: 80 + Double(i % 40), t: 0.25, r: 0.04, q: 0.01, vol: 0.3) } }),
            ("US session ×5000", 1.464, { for x in b { _ = USSession.of(x.time) } }),
            ("EMA 50 line", 0.040, { _ = ma.values(b) }),
            ("magnet ×1000", 0.015, { for i in 0..<1000 { _ = Magnet.snapPrice(b[i], pointerY: 50, y: { CGFloat($0) }) } }),
            ("zone ×100", 0.327, { for _ in 0..<100 { _ = ChartTimeZone.zone("exchange", symbol: "AAPL") } }),
            ("marker layout ×100", 0.805, { for _ in 0..<100 { _ = EventMarkers.layout(markers, quarterly: quarters, plotMaxY: 500, r: 8) } }),
            ("viewport frame ×100", 0.039, { for k in 0..<100 {
                _ = ChartViewport.fit(bars: b, compares: [vpLine], offset: Double(k), count: 150, plot: vpPlot, options: ChartOptions(), showVolume: true,
                                      manual: nil, scale: nil)
            } }),
            ("axes ×100", 49.159, { for k in 0..<100 {
                _ = ChartAxes.compute(bars: intra, view: axView, fullHeight: 640, hover: CGPoint(x: 400, y: Double(k)), sync: nil, bottomZone: 90, zone: axZone)
            } }),
            ("legend ×100", 0.007, { for k in 0..<100 {
                _ = ChartAxes.legend(bars: intra, view: axView, hover: CGPoint(x: Double(k * 7), y: 50), needY: true, compares: [vpLine])
            } }),
            ("drawing index ×100", 0.006, { for k in 0..<100 { _ = ChartDrawings.index(of: intra[k * 37].time.addingTimeInterval(7), bars: intra) } }),
            ("compare align", 0.053, { _ = ChartSeries.align(b, to: intra, intraday: true) }),
            ("event index", 0.015, { _ = ChartSeries.eventIndex(perfEvents, bars: intra, now: Date()) }),
            ("compare scaling ×100", 0.002, { for _ in 0..<100 { for l in [vpLine, vpLine] { _ = ChartSeries.scaling(l, view: axView) } } }),
            ("pane layout ×100", 0.010, { for _ in 0..<100 {
                _ = ChartPanes.layout(size: CGSize(width: 1200, height: 900), timeAxis: 24, axisWidth: 76, sizes: [nil, 120, nil], above: 1)
            } }),
            ("pane scale ×100", 0.019, { for _ in 0..<100 {
                _ = ChartPanes.scale(paneOut, start: 4800, end: 4950, stretch: 1, rect: CGRect(x: 0, y: 600, width: 900, height: 140), last: 50)
            } }),
            ("pan step ×1000", .nan, { var o = 0.0; for _ in 0..<1000 { o = ChartViewport.scrollPan(o, dx: 3, plotWidth: 900, count: 150, n: 5000) } }),
            ("layer order ×100", 0.783, { for _ in 0..<100 {
                let present = Layers.present(studies: layerStudies, hasAverages: true, compares: ["MSFT", "QQQ"])
                _ = Layers.resolve(layerOrder, present: present, studies: layerStudies)
            } }),
        ]
        var lines = [String](), slow = [String]()
        for (name, sw, f) in cases {
            let rs = median(41, f)
            lines.append(sw.isNaN ? String(format: "%@ %.3f", name, rs) : String(format: "%@ %.3f vs %.3f (%.2f×)", name, sw, rs, rs / sw))
            if !sw.isNaN, rs > sw * 1.2 && rs - sw > 0.1 { slow.append(name) }
        }
        print("RustCoreTests performance (ms, Swift before vs Rust now): " + lines.joined(separator: "; "))
        if ProcessInfo.processInfo.environment["CHARTIZER_BENCH"] == "1" { XCTAssert(slow.isEmpty, "slower than Swift: \(slow)") }
    }
}
