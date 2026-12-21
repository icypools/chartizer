import XCTest
@testable import Chartizer

/// Writes the golden files the Rust core is tested against (core/golden/*.json): fixed inputs and what today's Swift
/// code returns for them. Runs only when asked: `GOLDEN_OUT=$PWD/core/golden swift test --package-path apps/apple --filter GoldenExportTests`.
/// Numbers are written as their exact bit pattern (16 hex digits), so nothing is lost to decimal formatting.
final class GoldenExportTests: XCTestCase {
    // The goldens were the Swift code's answers (the reference the Rust core is checked against). The Swift copies are
    // gone: every part comes from the Rust core now, and must export unchanged.

    var out: URL? { ProcessInfo.processInfo.environment["GOLDEN_OUT"].map { URL(fileURLWithPath: $0) } }

    /// A deterministic random walk (64-bit LCG), with a few gaps and flat and outsized bars.
    static func bars(_ n: Int, seed: UInt64 = 42, start: Double = 100, t0: Double = 1_700_000_000, step: Double = 86_400) -> [Bar] {
        var s = seed
        func r() -> Double { s = s &* 6364136223846793005 &+ 1442695040888963407; return Double(s >> 11) / Double(1 << 53) }
        var out: [Bar] = [], c = start
        let t0 = Date(timeIntervalSince1970: t0)
        for i in 0..<n {
            let o = c * (1 + (r() - 0.5) * 0.004)
            c = max(1, o * (1 + (r() - 0.5) * (i % 97 == 50 ? 0.12 : 0.03)))
            let h = max(o, c) * (1 + r() * 0.01), l = min(o, c) * (1 - r() * 0.01)
            let v = (i % 53 == 7) ? 0 : (1_000_000 * (0.5 + r()) * (i % 89 == 3 ? 6 : 1)).rounded()
            out.append(Bar(time: t0.addingTimeInterval(Double(i) * step), open: o, high: h, low: l, close: c, volume: v))
        }
        return out
    }

    /// A rebalancing period's number in the device's calendar (what portfolio.rs `period` must give): months, quarters
    /// or years since year 0.
    static func period(_ t: Date, _ r: Rebalance) -> Int {
        let c = Calendar(identifier: .gregorian).dateComponents([.year, .month], from: t)
        let y = c.year ?? 0, m = c.month ?? 1
        switch r {
        case .never: return 0
        case .monthly: return y * 12 + m
        case .quarterly: return y * 4 + (m - 1) / 3
        case .yearly: return y
        }
    }

    static func f(_ x: Double) -> String { String(format: "%016llx", x.bitPattern) }
    static func j(_ x: [Double]) -> [String] { x.map(f) }
    static func j(_ b: [Bar]) -> [[String: Any]] {
        b.map { ["t": f($0.time.timeIntervalSince1970), "o": f($0.open), "h": f($0.high), "l": f($0.low), "c": f($0.close), "v": f($0.volume)] }
    }

    func write(_ name: String, _ obj: Any) throws {
        guard let out else { return }
        try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        let d = try JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys])
        try d.write(to: out.appendingPathComponent(name))
    }

    func testTA() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let b = Self.bars(400)
        var x = b.map(\.close)
        for i in [120, 121, 260] { x[i] = .nan }          // gaps: the averages restart after them
        var cases: [[String: Any]] = []
        for n in [1, 2, 5, 14, 20, 50] {
            cases.append(["n": n, "sma": Self.j(RustCore.ta("sma", x: x, n: n)!), "ema": Self.j(RustCore.ta("ema", x: x, n: n)!), "rma": Self.j(RustCore.ta("rma", x: x, n: n)!),
                          "wma": Self.j(RustCore.ta("wma", x: x, n: n)!), "stdev": Self.j(RustCore.ta("stdev", x: x, n: n)!), "highest": Self.j(RustCore.ta("highest", x: x, n: n)!),
                          "lowest": Self.j(RustCore.ta("lowest", x: x, n: n)!), "rsi": Self.j(RustCore.ta("rsi", x: x, n: n)!), "change": Self.j(RustCore.ta("change", x: x, n: n)!),
                          "atr": Self.j(RustCore.ta("atr", bars: b, n: n)!)])
        }
        try write("ta.json", ["bars": Self.j(b), "x": Self.j(x), "true_range": Self.j(RustCore.ta("trueRange", bars: b)!), "cases": cases])
    }

    static func styleName(_ s: StudyLine.Style) -> String {
        switch s { case .line: "line"; case .histogram: "histogram"; case .dots: "dots"; case .dashed: "dashed"; case .stepped: "stepped" }
    }

    static func j(_ o: StudyOutput) -> [String: Any] {
        var d: [String: Any] = [
            "lines": o.lines.map { l -> [String: Any] in
                var x: [String: Any] = ["name": l.name, "values": j(l.values), "color": l.colorHex, "style": styleName(l.style),
                                        "width": f(Double(l.width)), "hidden": l.hidden]
                if let c = l.colors { x["colors"] = c }
                return x
            },
            "levels": j(o.levels),
            "fills": o.fills.map { [$0.0, $0.1, $0.2] as [Any] },
        ]
        if let r = o.range { d["range"] = [f(r.0), f(r.1)] }
        return d
    }

    func testStudies() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let series: [String: [Bar]] = ["main": Self.bars(400, seed: 7), "short": Self.bars(3, seed: 9), "two": Self.bars(2, seed: 11),
                                       "empty": []]
        var cases: [[String: Any]] = []
        func add(_ st: Study, _ name: String, intraday: Bool = false) {
            let o = st.compute(series[name]!, intraday: intraday)
            var c: [String: Any] = ["kind": st.kind.rawValue, "params": Self.j(st.params), "color": st.colorHex, "series": name,
                                    "intraday": intraday, "out": Self.j(o)]
            if let s = st.style?.source { c["source"] = s.rawValue }
            if let m = st.style?.maType { c["ma_type"] = m.rawValue }
            cases.append(c)
        }
        let skip: Set<StudyKind> = [.vwap, .vpVisible, .vpFixed]
        for k in StudyKind.allCases where !skip.contains(k) {
            for name in ["main", "short", "two", "empty"] { add(Study(k), name) }
        }
        for k in [StudyKind.bb, .keltner, .macd, .envelope, .bbPct] {
            for m in MovingAverage.Kind.allCases { var st = Study(k); var y = StudyStyle(); y.maType = m; st.style = y; add(st, "main") }
        }
        for k in [StudyKind.rsi, .macd, .cci, .bb, .hv, .supertrend] {
            for src in PriceSource.allCases { var st = Study(k); var y = StudyStyle(); y.source = src; st.style = y; add(st, "main") }
        }
        add(Study(.hv), "main", intraday: true)
        let tweaks: [(StudyKind, [Double])] = [(.bb, [10, 1.5]), (.psar, [0.01, 0.01, 0.1]), (.supertrend, [7, 2.5]), (.ichimoku, [7, 22, 44]),
                                               (.linreg, [30, 1]), (.linreg, [500, 2]), (.aroon, [10]), (.hma, [9]), (.hma, [1]),
                                               (.stochRSI, [7, 9, 2, 4]), (.ultimate, [3, 6, 12]), (.keltner, [15, 1.5, 5]),
                                               (.envelope, [10, 5]), (.roc, [400]), (.cci, [0])]
        for (k, ps) in tweaks { var st = Study(k); st.params = ps; add(st, "main") }
        try write("studies.json", ["series": series.mapValues { Self.j($0) }, "cases": cases])
    }

    static func j(_ p: VPProfile?) -> Any {
        guard let p else { return NSNull() }
        return ["start": f(p.start.timeIntervalSince1970), "end": f(p.end.timeIntervalSince1970), "lo": f(p.lo), "step": f(p.step),
                "up": j(p.rows.map(\.up)), "down": j(p.rows.map(\.down)), "poc": p.poc, "va_low": p.vaLow, "va_high": p.vaHigh]
    }

    /// Series for the calendar-based modules: daily over two years, hourly and 15-minute across the March 2024 DST change.
    static var calendarSeries: [String: [Bar]] {
        ["daily": bars(560, seed: 3, t0: 1_700_000_000 + 260 * 86_400), "hourly": bars(260, seed: 5, t0: 1_709_900_000, step: 3600),
         "m15": bars(300, seed: 6, t0: 1_709_990_000, step: 900),
         "crypto": bars(150, seed: 8, t0: 1_710_000_000, step: 3600)]
    }

    func testVWAPAndProfiles() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let series = Self.calendarSeries
        // Period starts for every timeframe, in New York and UTC, across DST changes and month / year ends.
        var starts: [[String: Any]] = []
        let times: [Double] = [1_709_600_000, 1_710_053_999, 1_710_054_000, 1_710_057_600, 1_710_100_000, 1_730_613_600, 1_730_617_200,
                               1_735_689_599, 1_735_689_600, 1_704_067_200, 1_711_929_600, 1_719_791_999, 1_700_000_000, 1_000_000_000,
                               1_727_740_800.5, 1_709_251_200]
        for t in times {
            for iv in Interval.allCases {
                for utc in [false, true] {
                    starts.append(["t": Self.f(t), "interval": iv.rawValue, "utc": utc,
                                   "start": Self.f(VolumeProfile.periodStart(Date(timeIntervalSince1970: t), iv, utc: utc).timeIntervalSince1970)])
                }
            }
        }
        // VWAP through Study.compute, for every anchor.
        var vwaps: [[String: Any]] = []
        let anchors: [String?] = [nil, "D", "W", "M", "3M", "6M", "12M", "visible", "t:1709800000", "t:1800000000", "t:0", "4h", "bogus"]
        for name in ["daily", "hourly", "m15", "crypto"] {
            for a in anchors {
                for utc in [false, true] where !utc || name == "crypto" || a == nil || a == "D" {
                    var st = Study(.vwap); st.vw?.anchor = a
                    let intraday = name != "daily"
                    vwaps.append(["series": name, "anchor": a ?? NSNull(), "utc": utc, "intraday": intraday, "bands": [true, true, false], "fill": true,
                                  "params": Self.j(st.params), "out": Self.j(st.compute(series[name]!, intraday: intraday, utcSessions: utc))])
                }
            }
        }
        for (bands, fill, params) in [([true, true, true], false, [1.5, 2.25, 0.75, 0.2]), ([false, true, false], true, [1, 2, 3, 2.5]),
                                      ([false, false, false], true, [1, 2, 3, 1.5])] as [([Bool], Bool, [Double])] {
            var st = Study(.vwap); st.vw?.bands = bands; st.vw?.fill = fill; st.params = params
            vwaps.append(["series": "hourly", "anchor": NSNull(), "utc": false, "intraday": true, "bands": bands, "fill": fill,
                          "params": Self.j(params), "out": Self.j(st.compute(series["hourly"]!, intraday: true))])
        }
        var legacy = Study(.vwap); legacy.vw = nil      // saved before anchors: no bands
        vwaps.append(["series": "daily", "anchor": NSNull(), "utc": false, "intraday": false, "legacy": true, "params": Self.j(legacy.params),
                      "out": Self.j(legacy.compute(series["daily"]!, intraday: false))])
        // Single profiles.
        var builds: [[String: Any]] = []
        let d = series["daily"]!
        for (rows, va) in [(24, 70.0), (1, 70.0), (7, 50.0), (100, 100.0), (24, 0.5), (24, 150.0), (0, 70.0)] {
            builds.append(["rows": rows, "va": Self.f(va), "out": Self.j(VolumeProfile.build(d[...], rows: rows, valueArea: va))])
        }
        let from = d[100].time, to = d[160].time
        builds.append(["rows": 24, "va": Self.f(70), "from": Self.f(from.timeIntervalSince1970), "to": Self.f(to.timeIntervalSince1970),
                       "out": Self.j(VolumeProfile.build(d[...], rows: 24, valueArea: 70, from: from, to: to))])
        builds.append(["rows": 24, "va": Self.f(70), "from": Self.f(9e9), "out": Self.j(VolumeProfile.build(d[...], rows: 24, valueArea: 70, from: Date(timeIntervalSince1970: 9e9)))])
        // Fixed-period profiles, with and without finer bars.
        var fixed: [[String: Any]] = []
        let h = series["hourly"]!, m15 = series["m15"]!
        for (chart, iv, fine) in [("hourly", Interval.h1, "m15"), ("hourly", .h1, ""), ("m15", .m15, ""), ("daily", .d1, "hourly"), ("daily", .d1, "")] {
            for p in [Interval.m15, .h4, .d1, .w1, .mo1, .mo3, .mo12, .m1, .d2, .w2] {
                for utc in [false, true] where !utc || p == .d1 || p == .h4 {
                    let ps = VolumeProfile.fixed(chart: series[chart]!, fine: fine.isEmpty ? nil : series[fine]!, chartInterval: iv, period: p,
                                                 rows: 24, valueArea: 70, utc: utc)
                    fixed.append(["chart": chart, "interval": iv.rawValue, "fine": fine, "period": p.rawValue, "utc": utc, "out": ps.map { Self.j($0) }])
                }
            }
        }
        _ = (h, m15)
        var meta: [[String: Any]] = []
        for iv in Interval.allCases {
            meta.append(["interval": iv.rawValue, "default_period": VolumeProfile.defaultPeriod(for: iv).rawValue, "span": Self.f(VolumeProfile.span(iv)),
                         "sources": VolumeProfile.periods.map { p in VolumeProfile.source(period: p, chart: iv)?.rawValue ?? "" }])
        }
        try write("calendar.json", ["series": series.mapValues { Self.j($0) }, "starts": starts, "vwap": vwaps, "builds": builds,
                                    "fixed": fixed, "meta": meta])
    }

    static func tree(_ e: Expr) -> String {
        switch e {
        case .num(let n): return f(n)
        case .sym(let s): return s
        case .unary(let c, let x): return "(\(c) \(tree(x)))"
        case .bin(let c, let a, let b): return "(\(c) \(tree(a)) \(tree(b)))"
        }
    }

    func testBarsAndFormulas() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let cs = Self.calendarSeries
        // Cleaning: unsorted, duplicate times, non-finite values, zero-volume spikes, snapshot (flat) bars.
        var messy = Self.bars(120, seed: 21)
        messy.swapAt(10, 11); messy.insert(messy[30], at: 31)
        let b40 = messy[40]; messy[40] = Bar(time: b40.time, open: b40.open, high: b40.high, low: b40.low, close: b40.close * 30, volume: 0)
        let b60 = messy[60]; messy[60] = Bar(time: b60.time, open: b60.open * 25, high: b60.high * 25, low: b60.low, close: b60.close, volume: 0)
        let b70 = messy[70]; messy[70] = Bar(time: b70.time, open: .nan, high: b70.high, low: b70.low, close: b70.close, volume: 1)
        let b80 = messy[80]; messy[80] = Bar(time: b80.time, open: b80.open, high: b80.high * 40, low: b80.low / 40, close: b80.close, volume: 0)
        let b90 = messy[90]; messy[90] = Bar(time: b90.time, open: b90.open, high: b90.low, low: b90.high, close: b90.close, volume: 5)
        let flat = Self.bars(60, seed: 22).map { Bar(time: $0.time, open: $0.close, high: $0.close, low: $0.close, close: $0.close, volume: 0) }
        var cleans: [[String: Any]] = []
        for (name, input) in [("messy", messy), ("flat", flat), ("short", Array(messy.prefix(15))), ("main", Self.bars(400, seed: 7))] {
            for (despike, snapshots) in [(false, false), (true, false), (true, true), (false, true)] {
                cleans.append(["input": name, "despike": despike, "snapshots": snapshots,
                               "out": Self.j(BarCleaner.clean(input, despike: despike, snapshots: snapshots))])
            }
        }
        // Resampling, in New York and UTC.
        var resamples: [[String: Any]] = []
        for (name, ivs) in [("m15", [Interval.m30, .m45, .h1, .h4, .d1]), ("hourly", [.h2, .h4, .h6, .h12, .d1, .d2, .w1]),
                            ("daily", [.d1, .d2, .d3, .w1, .w2, .mo1, .mo3, .mo6, .mo12]), ("crypto", [.h4, .d1])] {
            for iv in ivs {
                for tz in ["America/New_York", "UTC"] {
                    resamples.append(["series": name, "interval": iv.rawValue, "tz": tz,
                                      "out": Self.j(resample(cs[name]!, to: iv, timeZone: TimeZone(identifier: tz)!))])
                }
            }
        }
        var samples: [(Date, Double)] = []
        for k in 0..<30 {
            let t = Date(timeIntervalSince1970: 1_700_000_000 + Double(k) * 60)
            let v: Double = k % 7 == 3 ? .nan : 1.1 + Double(k % 5) * 0.001
            samples.append((t, v))
        }
        let fromSamples = Self.j(candlesFromSamples(samples))
        let aggregates = [1, 2, 3, 7].map { ["size": $0, "out": Self.j(aggregate(cs["hourly"]!, size: $0))] as [String: Any] }
        // Formulas.
        let texts = ["AAPL/COST", "(NVDA+AMD)/2", "SPY*2-QQQ", "aapl", "2330", "BTC-USD/ETH-USD", "BRK-B*2", "-SPY", "--SPY+1", "SPY/0",
                     "SPY/(QQQ-QQQ)", "1/SPY", "SPY+", "(SPY", "SPY)", "  spy  /  qqq ", "ES1!/NQ1!", "^GSPC/^IXIC", "EURUSD=X*2",
                     "COINBASE:BTCUSD/COINBASE:ETHUSD", "A-1", "A - B", "3.5*X", "1.2.3*X", "X*.5", "", "+", "SPY QQQ", "X_Y/Z", "A-B-C",
                     "(A+B)*(C-D)/E", "2*3", "SPY*-1"]
        let values: [String: Double] = ["AAPL": 200, "COST": 800, "NVDA": 130, "AMD": 110, "SPY": 600, "QQQ": 500, "BTC-USD": 60000,
                                        "ETH-USD": 3000, "BRK-B": 450, "ES1!": 6000, "NQ1!": 21000, "^GSPC": 6000, "^IXIC": 19000,
                                        "EURUSD=X": 1.08, "COINBASE:BTCUSD": 61000, "COINBASE:ETHUSD": 3100, "A": 3, "B": 5, "C": 7,
                                        "D": 11, "E": 13, "X": 2, "X_Y": 9, "Z": 4]
        var exprs: [[String: Any]] = []
        for t in texts {
            if let e = Expr.parse(t) {
                exprs.append(["text": t, "tree": Self.tree(e), "symbols": e.symbols.sorted(),
                              "value": e.eval { values[$0] }.map { Self.f($0) } ?? NSNull()])
            } else { exprs.append(["text": t, "tree": NSNull()]) }
        }
        // Combining leaves (bucketed by day in New York, intraday as is).
        var combos: [[String: Any]] = []
        for (text, names, iv) in [("AAPL/COST", ["daily", "daily"], Interval.d1), ("(NVDA+AMD)/2", ["hourly", "crypto"], .h1),
                                  ("NVDA*2-AMD", ["hourly", "crypto"], .d1)] {
            let e = Expr.parse(text)!
            let syms = Self.exprLeaves(text)
            var series: [String: [Date: Bar]] = [:]
            var times: Set<Date>?
            for (k, sym) in syms.enumerated() {
                var m: [Date: Bar] = [:]
                let src = cs[names[k]]!.map { b in Bar(time: b.time, open: b.open * Double(k + 1), high: b.high * Double(k + 1),
                                                                      low: b.low * Double(k + 1), close: b.close * Double(k + 1), volume: b.volume) }
                for bar in (k == 1 ? Array(src.dropFirst(5)) : src) {
                    m[ExpressionProvider.bucket(bar.time, iv, timeZone: TimeZone(identifier: "America/New_York")!)] = bar
                }
                series[sym] = m
                times = times.map { $0.intersection(m.keys) } ?? Set(m.keys)
            }
            combos.append(["text": text, "series": names, "interval": iv.rawValue, "leaves": syms,
                           "out": Self.j(RustCore.combine(e, series: series, times: times ?? []) ?? [])])
        }
        try write("bars.json", ["messy": Self.j(messy), "flat": Self.j(flat), "series": cs.mapValues { Self.j($0) }, "cleans": cleans,
                                "resamples": resamples, "samples": samples.map { [Self.f($0.0.timeIntervalSince1970), Self.f($0.1)] },
                                "from_samples": fromSamples, "aggregates": aggregates, "exprs": exprs, "combos": combos])
    }

    /// The leaves of the combine cases, in a fixed order (Expr.symbols comes from a Set).
    static func exprLeaves(_ text: String) -> [String] {
        switch text { case "AAPL/COST": ["AAPL", "COST"]; case "(NVDA+AMD)/2": ["NVDA", "AMD"]; default: ["NVDA", "AMD"] }
    }

    static func j(_ g: OptionGreeks) -> [String] { [f(g.delta), f(g.gamma), f(g.theta), f(g.vega), f(g.rho)] }
    static func o(_ x: Double?) -> Any { x.map { f($0) } ?? NSNull() }

    func testOptions() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        var pricing: [[String: Any]] = []
        for right in OptionRight.allCases {
            for s in [0.0, 50, 95, 100, 105, 250] {
                for k in [0.0, 90, 100, 110] {
                    for t in [0.0, 1.0 / 365, 0.1, 0.5, 2] {
                        for (r, q) in [(0.0, 0.0), (0.04, 0.0), (0.05, 0.02), (0.04, 0.04)] {
                            for vol in [0.0, 0.05, 0.25, 1.2] {
                                let p = OptionMath.price(right, s: s, k: k, t: t, r: r, q: q, vol: vol)
                                let g = OptionMath.greeks(right, s: s, k: k, t: t, r: r, q: q, vol: vol)
                                let iv = OptionMath.impliedVol(right, price: p, s: s, k: k, t: t, r: r, q: q)
                                let iv2 = OptionMath.impliedVol(right, price: p * 1.37 + 0.01, s: s, k: k, t: t, r: r, q: q)
                                pricing.append(["right": right.rawValue, "x": [s, k, t, r, q, vol].map { Self.f($0) }, "price": Self.f(p),
                                                "greeks": Self.j(g), "iv": Self.o(iv), "iv2": Self.o(iv2)])
                            }
                        }
                    }
                }
            }
        }
        let ncdf = stride(from: -9.0, through: 9.0, by: 0.37).map { [Self.f($0), Self.f(OptionMath.ncdf($0)), Self.f(OptionMath.npdf($0))] }
        let years = [(1_750_000_000.0, 1_750_000_000.0), (1_752_592_000, 1_750_000_000), (1_740_000_000, 1_750_000_000), (1_750_000_000.5, 1_749_999_999.25)]
            .map { e, n in [Self.f(e), Self.f(n), Self.f(OptionMath.years(Date(timeIntervalSince1970: e), from: Date(timeIntervalSince1970: n)))] }
        var views: [[String: Any]] = []
        for (lo, hi, spot, pl, ph) in [(90.0, 110.0, 100.0, nil, nil), (99.9, 100.0, 100.0, -5.0, -4.8), (-50, 10, 5, 1.0, 100.0),
                                       (0, 1e6, 100, nil, 3.0), (10, 9, 0, -1, 1)] as [(Double, Double, Double, Double?, Double?)] {
            let v = PayoffView.clamped(lo, hi, spot: spot, pnlLo: pl, pnlHi: ph)
            views.append(["in": [Self.f(lo), Self.f(hi), Self.f(spot), Self.o(pl), Self.o(ph)],
                          "out": [Self.f(v.lo), Self.f(v.hi), Self.o(v.pnlLo), Self.o(v.pnlHi)]])
        }
        // Every preset at fixed strikes around 100, priced at entry; several models and dates.
        let now = 1_750_000_000.0
        var strategies: [[String: Any]] = []
        for (pi, p) in StrategyPreset.allCases.enumerated() {
            for variant in 0..<4 {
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
                    let px = l.0.right.map { OptionMath.price($0, s: spot, k: k, t: t, r: st.rate, q: st.model == .black76 ? st.rate : st.yield, vol: iv) } ?? 0
                    st.legs.append(OptionLeg(kind: l.0, quantity: l.1, strike: l.0 == .underlying ? spot : k,
                                             expiry: Date(timeIntervalSince1970: expiry), price: px, iv: iv))
                }
                let date = now + Double(variant * 5) * 86400
                let shift = variant == 1 ? 0.1 : variant == 2 ? -0.2 : 0
                let range: ClosedRange<Double>? = variant == 3 ? spot * 0.8...spot * 1.2 : nil
                let points = variant == 0 ? 241 : 61
                let a = st.analyze(spot: spot * (variant == 2 ? 1.03 : 1), date: Date(timeIntervalSince1970: date), ivShift: shift, range: range, points: points)
                strategies.append([
                    "preset": p.rawValue, "variant": variant, "spot": Self.f(spot * (variant == 2 ? 1.03 : 1)), "date": Self.f(date),
                    "shift": Self.f(shift), "range": range.map { [Self.f($0.lowerBound), Self.f($0.upperBound)] } ?? NSNull(), "points": points,
                    "model": st.model.rawValue, "yield": Self.f(st.yield), "rate": Self.f(st.rate), "multiplier": Self.f(st.multiplier),
                    "legs": st.legs.map { ["kind": $0.kind.rawValue, "q": $0.quantity, "k": Self.f($0.strike), "e": Self.f($0.expiry.timeIntervalSince1970),
                                           "p": Self.f($0.price), "iv": Self.f($0.iv)] as [String: Any] },
                    "cost": Self.f(a.cost), "max_profit": Self.o(a.maxProfit), "max_loss": Self.o(a.maxLoss), "breakevens": a.breakevens.map { Self.f($0) },
                    "pop": Self.o(a.probProfit), "greeks": Self.j(a.greeks), "expiry": Self.o(a.expiry?.timeIntervalSince1970),
                    "prices": a.prices.map { Self.f($0) }, "at_expiry": a.atExpiry.map { Self.f($0) }, "at_date": a.atDate.map { Self.f($0) },
                ])
            }
        }
        let presets = StrategyPreset.allCases.map { p -> [String: Any] in
            ["name": p.rawValue, "group": p.group, "blurb": p.blurb, "icon": p.icon,
             "legs": p.legs.map { [$0.0.rawValue, $0.1, $0.2, $0.3, $0.4 ?? NSNull()] as [Any] }]
        }
        let lookups = ["iron condor", "Iron_Condor", "iron-condor", "call", "put", "straddle", "short", "bull", "covered call", "jade", "nope", "",
                       "broken wing butterfly", "STRIP", "long", "put calendar", "Short Put (Cash-Secured)"]
            .map { ["q": $0, "name": StrategyPreset.named($0)?.rawValue ?? NSNull()] as [String: Any] }
        try write("options.json", ["pricing": pricing, "ncdf": ncdf, "years": years, "views": views, "strategies": strategies,
                                   "presets": presets, "lookups": lookups])
    }

    static func j(_ r: PortfolioResult) -> [String: Any] {
        ["bars": j(r.bars), "geometric": j(r.geometric), "weights": r.weights.map { j($0) }, "pnl": j(r.pnl), "cash": f(r.cash),
         "started_at": o(r.startedAt?.timeIntervalSince1970), "rebalances": r.rebalances.map { f($0.timeIntervalSince1970) },
         "shares": j(r.shares), "fx_rates": j(r.fxRates),
         "states": r.states.map { ["shares": j($0.shares), "cash": f($0.cash), "paid": j($0.paid), "geo_base": j($0.geoBase), "period": $0.period] as [String: Any] }]
    }

    func testPortfoliosAndNetVolume() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        // Daily matching is by date in the device's zone: pin it to New York for the goldens.
        let savedTZ = NSTimeZone.default
        NSTimeZone.default = TimeZone(identifier: "America/New_York")!
        defer { NSTimeZone.default = savedTZ }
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
        var cases: [[String: Any]] = []
        for (name, hs, start, value, reb, div) in specs {
            let p = Portfolio(name: name, holdings: hs, start: Date(timeIntervalSince1970: start), startValue: value, rebalance: reb, dividends: div)
            let input = PortfolioEngine.Input(bars: hs.map { inputs[$0.symbol]! }, fx: hs.map { $0.currency == nil ? nil : inputs["fx"]! },
                                              dividends: hs.map { $0.symbol == "a" || $0.symbol == "c" ? divs : [] })
            let daily = PortfolioEngine.build(p, input, interval: .d1)
            var c: [String: Any] = ["name": name, "holdings": hs.map { ["symbol": $0.symbol, "weight": Self.f($0.weight), "short": $0.short, "currency": $0.currency ?? NSNull()] as [String: Any] },
                                    "start": Self.f(start), "start_value": Self.f(value), "rebalance": reb.rawValue, "dividends": div,
                                    "d1": Self.j(daily)]
            for iv in [Interval.w1, .mo1, .mo3] { c[iv.rawValue] = Self.j(PortfolioEngine.longer(daily, interval: iv)) }
            cases.append(c)
        }
        // Intraday continuing the daily series.
        let hp = Portfolio(name: "Hourly", holdings: [h("ha", 70), h("hb", 20, short: true)], start: Date(timeIntervalSince1970: 1_709_900_000), startValue: 10_000, rebalance: .monthly)
        let hd = [inputs["ha"]!, inputs["hb"]!].map { resample($0, to: .d1) }
        let daily = PortfolioEngine.build(hp, .init(bars: hd, fx: [nil, nil], dividends: [[], []]), interval: .d1)
        let hourly = PortfolioEngine.build(hp, .init(bars: [inputs["ha"]!, inputs["hb"]!], fx: [nil, nil], dividends: [[], []]), interval: .h1, daily: daily)
        let names = ["My Portfolio", "  60/40 ", "ÄÖü-ß", "a_b", "___", "", "Ünïcødé 123 long name that goes on and on", "x-y+z"]
            .map { ["name": $0, "symbol": Portfolio.symbolName($0)] }
        let problemCases: [[String: Any]] = [
            Portfolio(name: "", holdings: []), Portfolio(name: "ok", holdings: [h("SPY", 60), h("QQQ", 50)]),
            Portfolio(name: "ok", holdings: [h(" ", 10), h("PF:X", 10), h("SPY/QQQ", 10), h("T", 0)], startValue: 0),
            Portfolio(name: "fine", holdings: [h("SPY", 100), h("TLT", 40, short: true)]),
        ].map { p in ["name": p.name, "holdings": p.holdings.map { ["symbol": $0.symbol, "weight": Self.f($0.weight), "short": $0.short] as [String: Any] },
                      "start_value": Self.f(p.startValue), "problems": p.problems, "cash_weight": Self.f(p.cashWeight)] }
        let majors = ["GBp", "GBX", "ZAc", "ZAX", "ILA", "usd", "EUR", "gbp"].map { r -> [String: Any] in let (c, k) = Currencies.major(r); return ["raw": r, "cur": c, "scale": Self.f(k)] }

        // Net volume.
        func m(_ d: [Date: Double]) -> [[String]] { d.sorted { $0.key < $1.key }.map { [Self.f($0.key.timeIntervalSince1970), Self.f($0.value)] } }
        let legA = Dictionary(inputs["a"]!.map { (ExpressionProvider.bucket($0.time, .d1), NetVolumeService.dollars($0)) }, uniquingKeysWith: { _, x in x })
        let legC = Dictionary(inputs["c"]!.map { (ExpressionProvider.bucket($0.time, .d1), NetVolumeService.dollars($0)) }, uniquingKeysWith: { _, x in x })
        let (net, gross) = NetVolumeService.combine([legA, legC], signs: [1, -1])
        let converted = NetVolumeService.convert(legC, fx: Array(inputs["fx"]!.dropFirst(30)), interval: .d1)
        var rs: UInt64 = 99
        func r() -> Double { rs = rs &* 6364136223846793005 &+ 1442695040888963407; return Double(rs >> 11) / Double(1 << 53) }
        var venues: [String: [Date: (dv: Double, range: Double)]] = [:]
        for (vi, v) in ["Coinbase", "Kraken", "Binance", "OKX", "Hyperliquid", "Bitstamp"].enumerated() {
            var mm: [Date: (dv: Double, range: Double)] = [:]
            for i in 0..<200 where (i + vi) % 11 != 0 {
                let t = Date(timeIntervalSince1970: 1_710_000_000 + Double(i) * 3600)
                var dv = 1e6 * (0.5 + r()) * Double(vi + 1)
                if v == "Binance" && i % 5 == 0 { dv *= 400 }
                if v == "OKX" && i % 17 == 0 { dv = 0 }
                mm[t] = (dv, 0.002 + r() * 0.01 + (i % 23 == 0 ? -0.05 : 0))
            }
            venues[v] = mm
        }
        func venueSum(_ drop: Bool) -> [String: Any] {
            let (sum, dropped) = NetVolumeService.filtered(venues, dropOutliers: drop)
            return ["sum": m(sum), "dropped": dropped]
        }
        let medians = [[], [3.0], [1, 2], [5, 1, 3], [4, 1, 3, 2], [2, 2, 2, 9]].map { ["x": Self.j($0), "m": Self.f(NetVolumeService.median($0))] as [String: Any] }
        try write("portfolio.json", [
            "inputs": inputs.mapValues { Self.j($0) },
            "dividends": divs.map { ["t": Self.f($0.time.timeIntervalSince1970), "kind": $0.kind == .dividend ? "dividend" : "earnings", "value": Self.o($0.value)] as [String: Any] },
            "cases": cases, "hourly": ["daily": Self.j(daily), "h1": Self.j(hourly)], "names": names, "problems": problemCases, "majors": majors,
            "periods": [1_704_067_199.0, 1_704_067_200, 1_711_929_600, 1_719_791_999, 1_735_707_600].map { t in
                ["t": Self.f(t), "p": Rebalance.allCases.map { Self.period(Date(timeIntervalSince1970: t), $0) }] as [String: Any] },
            "net_volume": ["net": m(net), "gross": m(gross), "converted": m(converted), "venues": venues.mapValues { mm in mm.sorted { $0.key < $1.key }.map { [Self.f($0.key.timeIntervalSince1970), Self.f($0.value.dv), Self.f($0.value.range)] } },
                           "filtered": venueSum(true), "unfiltered": venueSum(false), "medians": medians],
        ])
    }

    @MainActor func testSyncMerge() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        // (base, local, remote, localNewer, localOnly)
        let wl = { (id: String, name: String, syms: String) in "{\"id\":\"\(id)\",\"name\":\"\(name)\",\"symbols\":[\(syms)]}" }
        var specs: [(String?, String, String, Bool, [String])] = [
            (nil, "1", "1", true, []), (nil, "1", "2", true, []), (nil, "1", "2", false, []), ("1", "1", "2", true, []), ("1", "3", "1", false, []),
            ("1", "1.0", "true", false, []), (nil, "true", "1", false, []), (nil, "null", "{}", true, []), ("{}", "[]", "{}", true, []),
            ("{\"a\":1,\"b\":2}", "{\"a\":5,\"b\":2}", "{\"a\":1,\"b\":7}", true, []),
            ("{\"a\":1,\"b\":2}", "{\"a\":5,\"b\":2}", "{\"a\":6,\"b\":7}", true, []),
            ("{\"a\":1,\"b\":2}", "{\"a\":5,\"b\":2}", "{\"a\":6,\"b\":7}", false, []),
            ("{\"a\":1,\"b\":2,\"c\":3}", "{\"a\":1,\"c\":4,\"x\":0}", "{\"b\":2,\"c\":3,\"a\":9}", true, []),
            ("{\"a\":1,\"b\":2,\"c\":3}", "{\"b\":3,\"c\":4}", "{\"a\":1,\"b\":2,\"c\":5}", false, []),
            (nil, "{\"a\":{\"x\":1},\"n\":null}", "{\"a\":{\"y\":2},\"n\":0}", true, []),
            ("{\"symbol\":\"SPY\",\"theme\":\"dark\",\"zoom\":1}", "{\"symbol\":\"AAPL\",\"theme\":\"dark\",\"zoom\":2}",
             "{\"symbol\":\"QQQ\",\"theme\":\"light\",\"zoom\":3}", false, ["symbol", "interval", "zoom"]),
            ("{\"symbol\":\"SPY\",\"x\":1}", "{\"x\":2}", "{\"symbol\":\"QQQ\",\"x\":3}", false, ["symbol"]),
            // Watchlists: symbols added and removed on both sides.
            ("[\(wl("A", "Main", "\"SPY\",\"QQQ\",\"IWM\""))]", "[\(wl("A", "Main", "\"SPY\",\"NVDA\",\"QQQ\""))]",
             "[\(wl("A", "Main", "\"SPY\",\"QQQ\",\"IWM\",\"TSLA\""))]", true, []),
            ("[\(wl("A", "Main", "\"SPY\",\"QQQ\",\"IWM\""))]", "[\(wl("A", "Main", "\"SPY\",\"NVDA\",\"QQQ\""))]",
             "[\(wl("A", "Main", "\"AMD\",\"SPY\",\"QQQ\",\"IWM\",\"TSLA\""))]", false, []),
            ("[\(wl("A", "Main", "\"SPY\""))]", "[\(wl("A", "Main", "\"SPY\"")),\(wl("B", "New", "\"X\""))]",
             "[\(wl("C", "Other", "\"Y\"")),\(wl("A", "Main", "\"SPY\",\"Z\""))]", true, []),
            ("[\(wl("A", "Main", "\"SPY\"")),\(wl("B", "Old", "\"X\""))]", "[\(wl("A", "Main", "\"SPY\""))]",
             "[\(wl("A", "Main", "\"SPY\"")),\(wl("B", "Old", "\"X\",\"Y\""))]", true, []),
            ("[\(wl("A", "Main", "\"SPY\"")),\(wl("B", "Old", "\"X\""))]", "[\(wl("A", "Main", "\"QQQ\""))]",
             "[\(wl("A", "Main", "\"SPY\"")),\(wl("B", "Old", "\"X\""))]", true, []),
            // First sync: same names, different ids; unnamed items equal but for the id.
            (nil, "[\(wl("L1", "Watchlist", "\"SPY\",\"AAPL\"")),\(wl("L2", "Crypto", "\"BTC-USD\""))]",
             "[\(wl("R1", "Watchlist", "\"SPY\",\"MSFT\""))]", true, []),
            (nil, "[{\"id\":\"m1\",\"length\":20,\"kind\":\"sma\"},{\"id\":\"m2\",\"length\":50,\"kind\":\"ema\"}]",
             "[{\"id\":\"r1\",\"length\":20,\"kind\":\"sma\"},{\"id\":\"r2\",\"length\":200,\"kind\":\"sma\"}]", false, []),
            (nil, "[\(wl("L1", "Watchlist", "\"A\"")),\(wl("L2", "Watchlist", "\"B\""))]", "[\(wl("R1", "Watchlist", "\"C\""))]", true, []),
            (nil, "[\(wl("R1", "Main", "\"A\"")),\(wl("L2", "Main", "\"B\""))]", "[\(wl("R1", "Main", "\"C\""))]", true, []),
            // Mixed arrays: newer side wins.
            ("[1,2]", "[1,2,3]", "[0,1,2]", true, []), ("[1,2]", "[1,2,3]", "[0,1,2]", false, []),
            ("[\"a\"]", "[]", "[\"a\",\"b\"]", true, []), (nil, "[]", "[\"x\"]", false, []), (nil, "[{\"id\":\"a\"}]", "[\"x\"]", true, []),
            ("[\"a\",\"b\",\"c\"]", "[\"c\",\"a\"]", "[\"b\",\"d\",\"a\",\"c\",\"e\"]", true, []),
            ("[\"a\",\"b\",\"c\"]", "[\"c\",\"a\"]", "[\"b\",\"d\",\"a\",\"c\",\"e\"]", false, []),
            (nil, "[\"x\",\"y\"]", "[\"y\",\"z\",\"x\",\"w\"]", true, []),
            // Layouts with nested ids.
            ("{\"current\":\"A\",\"layouts\":[{\"id\":\"A\",\"name\":\"Default\",\"studies\":[{\"id\":\"s1\",\"kind\":\"rsi\",\"params\":[14]}]}]}",
             "{\"current\":\"B\",\"layouts\":[{\"id\":\"A\",\"name\":\"Default\",\"studies\":[{\"id\":\"s1\",\"kind\":\"rsi\",\"params\":[21]}]},{\"id\":\"B\",\"name\":\"Mine\",\"studies\":[]}]}",
             "{\"current\":\"A\",\"layouts\":[{\"id\":\"A\",\"name\":\"Default\",\"studies\":[{\"id\":\"s1\",\"kind\":\"rsi\",\"params\":[14]},{\"id\":\"s2\",\"kind\":\"macd\",\"params\":[12,26,9]}]}]}",
             false, ["current"]),
        ]
        specs.append(("{\"k\":[1,{\"id\":\"z\"}]}", "{\"k\":[1,{\"id\":\"z\",\"v\":1}]}", "{\"k\":[2,{\"id\":\"z\"}]}", true, []))
        var cases: [[String: Any]] = []
        for (b, l, r, newer, lo) in specs {
            let m = try CloudSync.mergeJSON(base: b.map { Data($0.utf8) }, local: Data(l.utf8), remote: Data(r.utf8), localNewer: newer, localOnly: Set(lo))
            cases.append(["base": b ?? NSNull(), "local": l, "remote": r, "local_newer": newer, "local_only": lo,
                          "out": String(decoding: m, as: UTF8.self)])
        }
        try write("sync.json", ["cases": cases])
    }

    func testChartBasics() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let enc = JSONEncoder(); enc.outputFormatting = [.sortedKeys]
        // With each theme's extended-hours line color, which the core keeps beside ChartTheme (BuiltInThemes.extended).
        var themes = try JSONSerialization.jsonObject(with: enc.encode(ChartTheme.builtIn))
        if var list = themes as? [[String: Any]] {
            for i in list.indices { if let id = list[i]["id"] as? String, let e = BuiltInThemes.extended[id] { list[i]["extended"] = e } }
            themes = list
        }
        let families = ChartTheme.builtInFamilies.map { ["id": $0.id, "name": $0.name, "light": $0.light.id, "dark": $0.dark.id] }
        let style = try JSONSerialization.jsonObject(with: enc.encode(ChartStyle()))
        var custom = ChartStyle(); custom.upBody = "#123456"; custom.lineColor = "#000000"; custom.downColor = "#abcdef"; custom.type = .hlcArea
        let customJSON = try JSONSerialization.jsonObject(with: enc.encode(custom))
        let applied = try ChartTheme.builtIn.map { t in try JSONSerialization.jsonObject(with: enc.encode(t.apply(custom))) }
        let resolves = ChartTheme.builtIn.map { t in (Palette.series + Palette.movingAverages + [Palette.up, Palette.down, Palette.histUp, Palette.histDown,
                       Palette.histUpSoft, Palette.histDownSoft, Palette.gray, "#123456", "#2962ff"]).map { t.resolve($0) } }
        let partial = try JSONDecoder().decode(ChartStyle.self, from: Data(##"{"type":"Line","upBody":"#FF0000","thickness":"oops"}"##.utf8))
        let values: [Double] = [0, 1, -1, 0.5, 0.02384, 0.00001234, 1e-12, 12.345, 1234.5, -1234.5678, 999_999.995, 1e9, 1.726e12, 312.4e9, -5e9, 99.999e9,
                                100e9, .nan, .infinity, 0.1, 0.0001, 7.5e-5, 123456789, 1e15, -0.0, 2.675, 1.005, 0.000999]
        let formats = values.map { v -> [String: Any] in
            ["v": Self.f(v), "fmt": fmt(v), "compact": compact(v), "pct": pct(v), "change": fmtChange(v, price: 100), "change_big": fmtChange(v, price: 2e9),
             "nice": Self.f(niceStep(abs(v)))]
        }
        let raws: [Double] = [0, -1, .nan, .infinity, 1, 1.4, 1.5, 2.9, 3, 6.9, 7, 9.99, 0.003, 12345, 0.15, 1e-9, 4.4e7]
        let nice = raws.map { [Self.f($0), Self.f(niceStep($0))] }
        let b = Self.bars(120, seed: 77)
        // The built-in themes are also the Rust core's theme data (included at build time).
        try write("themes.json", ["themes": themes, "families": families])
        try write("chart.json", ["style": style, "custom": customJSON, "applied": applied,
                                 "resolves": resolves, "partial": try JSONSerialization.jsonObject(with: enc.encode(partial)),
                                 "formats": formats, "nice": nice, "bars": Self.j(b), "heikin_ashi": Self.j(heikinAshi(b)),
                                 "scale": [[1.0, 0.0], [1.5, 0.1], [0.5, -0.3]].map { ps in
                                     let r = PriceScale(stretch: ps[0], shift: ps[1]).apply((lo: 90, hi: 110)); return [Self.f(r.lo), Self.f(r.hi)] }])
    }

    /// Financials.swift: period keys and labels, and which quarter an earnings date reports / is upcoming.
    func testFinancials() throws {
        try XCTSkipIf(out == nil, "set GOLDEN_OUT to write goldens")
        let t0 = 1_672_531_200.0                     // 2023-01-01 UTC
        let dates = (0..<500).map { t0 + Double($0) * 86_400 * 2.5 }
        let labels = dates.map { t -> [String: Any] in
            let d = Date(timeIntervalSince1970: t)
            return ["t": Self.f(t), "key": FinancialsProvider.key(d), "quarter": quarterLabel(d), "fy": periodLabel(d, annual: true)]
        }
        var f = Financials()
        let ends = ["2025-03-29", "2025-06-28", "2025-09-27", "2025-12-27", "2026-03-28", "2026-06-27"]
        let ymd = DateFormatter()
        ymd.dateFormat = "yyyy-MM-dd"
        ymd.locale = Locale(identifier: "en_US_POSIX")
        ymd.timeZone = TimeZone(identifier: "UTC")
        for (i, e) in ends.enumerated() {
            let end = ymd.date(from: e)!
            f.quarterly.append(FinPeriod(key: FinancialsProvider.key(end), end: end, isEstimate: i >= 3))
        }
        let probes = (0..<160).map { t0 + 86_400 * 800 + Double($0) * 86_400 * 3 }
        let reported = probes.map { t -> Any in f.quarter(reportedOn: Date(timeIntervalSince1970: t))?.key ?? NSNull() }
        let upcoming = probes.map { t -> Any in
            var g = f; g.nextEarnings = Date(timeIntervalSince1970: t)
            return g.upcomingQuarter()?.key ?? NSNull()
        }
        try write("financials.json", ["labels": labels, "ends": ends, "probes": Self.j(probes), "reported": reported, "upcoming": upcoming])
    }
}

/// The chart's old Swift price-axis step (the app's axis ticks are the Rust core's now: axis.rs), kept for format.json.
fileprivate func niceStep(_ raw: Double) -> Double {
    guard raw > 0, raw.isFinite else { return 1 }
    let mag = pow(10, floor(log10(raw)))
    let n = raw / mag
    return (n < 1.5 ? 1 : n < 3 ? 2 : n < 7 ? 5 : 10) * mag
}
