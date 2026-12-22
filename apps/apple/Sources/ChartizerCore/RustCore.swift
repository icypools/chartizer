import Foundation
import ChartizerFFI

/// The Rust core (core/: chartizer-core, chartizer-data, through chartizer-ffi's C ABI): the app's platform-neutral
/// logic. Required (Package.swift, build.sh, build-ios.sh and ios/project.yml all link it). Most of that logic has no
/// Swift copy any more: bars (clean, resample, aggregate, Heikin-Ashi), indicators, moving averages, VWAP, symbol rules
/// and instruments, time zones, futures names, option math and strategies, formulas' values, magnet, the visual order, the chart's viewport; the Swift
/// functions are thin wrappers over the calls here (RustCorePure.swift has the small ones). Formula parsing and
/// combining, volume profiles, portfolios, financials keys and quarter labels, the futures curve and the Yahoo chart
/// parse have no Swift copy left either, nor any data feed's fetch or routing (chartizer-data does them).
///
/// The hot paths (bars, indicators, moving averages, symbols, option math, the Yahoo parse, per-bar sessions and
/// buckets, magnet) are direct C calls (core/chartizer-ffi/src/swift_fast.rs): a `[Bar]` crosses as its own storage
/// (six doubles a bar), results come back in one buffer, and a chart's studies are computed in one call. The rest goes
/// as JSON (`cz_swift_call`, `{"fn":"swift.<name>"}`, swift_call.rs and swift_pure.rs) where numbers never go through
/// decimal text: scalars cross as their bit pattern (16 hex digits), arrays as base64 of their bytes.
enum RustCore {
    /// The device's zone (what ExpressionProvider.bucket and a default Calendar use), for the functions that read one.
    static var deviceZone: String { TimeZone.current.identifier }

    // MARK: Transport

    /// A `[Bar]`'s storage is what the direct calls read and write: six doubles a bar, the time being `Date`'s seconds
    /// since 2001 (`refOffset` turns them into seconds since 1970 on the Rust side, the same addition
    /// `timeIntervalSince1970` makes). Checked once; if Swift ever laid them out otherwise, the direct calls would answer
    /// nil (and RustCoreTests fail).
    static let rawBars: Bool = {
        let d = Date(timeIntervalSinceReferenceDate: 12.5)
        return MemoryLayout<Bar>.size == 48 && MemoryLayout<Bar>.stride == 48 && MemoryLayout<Date>.size == 8
            && MemoryLayout<Bar>.offset(of: \Bar.time) == 0 && MemoryLayout<Bar>.offset(of: \Bar.open) == 8
            && MemoryLayout<Bar>.offset(of: \Bar.high) == 16 && MemoryLayout<Bar>.offset(of: \Bar.low) == 24
            && MemoryLayout<Bar>.offset(of: \Bar.close) == 32 && MemoryLayout<Bar>.offset(of: \Bar.volume) == 40
            && withUnsafeBytes(of: d) { $0.load(as: Double.self) } == 12.5
    }()
    static let refOffset = Date.timeIntervalBetween1970AndReferenceDate

    /// `f` with the bars' storage as doubles (nil for none).
    @inline(__always) static func withBars<R>(_ b: [Bar], _ f: (UnsafePointer<Double>?) -> R) -> R {
        b.withUnsafeBytes { f($0.baseAddress?.assumingMemoryBound(to: Double.self)) }
    }

    /// Bars from a Rust buffer (released here).
    static func bars(_ v: CzF64s) -> [Bar] {
        defer { cz_f64s_free(v) }
        let n = v.len / 6
        guard n > 0, let p = v.ptr else { return [] }
        return [Bar](unsafeUninitializedCapacity: n) { buf, count in
            UnsafeMutableRawPointer(buf.baseAddress!).copyMemory(from: p, byteCount: n * 48)
            count = n
        }
    }

    /// A direct call that answers bars in a buffer.
    static func barCall(_ b: [Bar], _ f: (UnsafePointer<Double>?, Int, Double, UnsafeMutablePointer<CzF64s>) -> Int32) -> [Bar]? {
        guard rawBars else { return nil }
        var out = CzF64s(ptr: nil, len: 0, cap: 0)
        let rc = withBars(b) { p in f(p, b.count, refOffset, &out) }
        guard rc == 1 else { cz_f64s_free(out); return nil }
        return bars(out)
    }

    static func call(_ fn: String, _ args: [String: Any]) -> [String: Any]? {
        var req = args
        req["fn"] = "swift." + fn
        guard let data = try? JSONSerialization.data(withJSONObject: req),
              let text = String(data: data, encoding: .utf8) else { return nil }
        guard let p = text.withCString({ cz_swift_call($0) }) else { return nil }
        defer { cz_free(p) }
        let reply = Data(bytesNoCopy: p, count: strlen(p), deallocator: .none)
        guard let obj = (try? JSONSerialization.jsonObject(with: reply)) as? [String: Any], obj["error"] == nil else { return nil }
        return obj
    }

    static func hex(_ x: Double) -> String {
        let v = x.bitPattern
        let digits = Array("0123456789abcdef".utf8)
        var out = [UInt8](repeating: 0, count: 16)
        for i in 0..<16 { out[i] = digits[Int((v >> UInt64(60 - i * 4)) & 0xf)] }
        return String(decoding: out, as: UTF8.self)
    }

    static func num(_ v: Any?) -> Double? {
        if let s = v as? String, s.count == 16, let b = UInt64(s, radix: 16) { return Double(bitPattern: b) }
        return (v as? NSNumber)?.doubleValue
    }

    static func opt(_ x: Double?) -> Any { x.map(hex) ?? NSNull() }

    static func enc(_ x: [Double]) -> String {
        x.withUnsafeBufferPointer { Data(buffer: $0) }.base64EncodedString()
    }

    static func dec(_ v: Any?) -> [Double]? {
        guard let s = v as? String, let d = Data(base64Encoded: s), d.count % 8 == 0 else { return nil }
        return d.withUnsafeBytes { raw in (0..<d.count / 8).map { raw.loadUnaligned(fromByteOffset: $0 * 8, as: Double.self) } }
    }

    static func enc(_ b: [Bar]) -> String {
        var x = [Double]()
        x.reserveCapacity(b.count * 6)
        for bar in b { x += [bar.time.timeIntervalSince1970, bar.open, bar.high, bar.low, bar.close, bar.volume] }
        return enc(x)
    }

    static func bars(_ v: Any?) -> [Bar]? {
        guard let x = dec(v), x.count % 6 == 0 else { return nil }
        return stride(from: 0, to: x.count, by: 6).map {
            Bar(time: Date(timeIntervalSince1970: x[$0]), open: x[$0 + 1], high: x[$0 + 2], low: x[$0 + 3], close: x[$0 + 4], volume: x[$0 + 5])
        }
    }

    static func bars(_ fn: String, _ args: [String: Any]) -> [Bar]? { call(fn, args).flatMap { bars($0["bars"]) } }

    // MARK: Bars

    static func clean(_ b: [Bar], despike: Bool, snapshots: Bool) -> [Bar]? {
        barCall(b) { cz_clean($0, $1, $2, despike ? 1 : 0, snapshots ? 1 : 0, $3) }
    }

    static func resample(_ b: [Bar], to iv: Interval, timeZone: TimeZone) -> [Bar]? {
        iv.rawValue.withCString { i in timeZone.identifier.withCString { z in barCall(b) { cz_resample($0, $1, $2, i, z, $3) } } }
    }

    static func aggregate(_ b: [Bar], size: Int) -> [Bar]? {
        guard size >= 0 else { return nil }
        return barCall(b) { cz_aggregate($0, $1, $2, size, $3) }
    }

    static func candlesFromSamples(_ pts: [(Date, Double)]) -> [Bar]? {
        guard rawBars else { return nil }
        let t = pts.map { $0.0.timeIntervalSince1970 }, v = pts.map(\.1)
        var out = CzF64s(ptr: nil, len: 0, cap: 0)
        let rc = t.withUnsafeBufferPointer { tp in v.withUnsafeBufferPointer { vp in cz_from_samples(tp.baseAddress, vp.baseAddress, pts.count, refOffset, &out) } }
        guard rc == 1 else { cz_f64s_free(out); return nil }
        return bars(out)
    }

    /// Written straight into the result's storage: no buffer in between.
    static func heikinAshi(_ b: [Bar]) -> [Bar]? {
        guard rawBars else { return nil }
        guard !b.isEmpty else { return [] }
        var rc: Int32 = -1
        let out = [Bar](unsafeUninitializedCapacity: b.count) { buf, count in
            rc = withBars(b) { cz_heikin_ashi($0, b.count, refOffset, UnsafeMutableRawPointer(buf.baseAddress!).assumingMemoryBound(to: Double.self)) }
            count = rc == 1 ? b.count : 0
        }
        return rc == 1 ? out : nil
    }

    // MARK: Indicators

    static func study(_ s: Study, _ b: [Bar], intraday: Bool, utc: Bool) -> StudyOutput? {
        studies([s], b, intraday: intraday, utc: utc)?.first
    }

    /// A JSON string literal.
    static func quoted(_ s: String) -> String {
        var o = "\""
        for u in s.unicodeScalars {
            switch u {
            case "\"": o += "\\\""
            case "\\": o += "\\\\"
            case _ where u.value < 0x20: o += String(format: "\\u%04x", u.value)
            default: o.unicodeScalars.append(u)
            }
        }
        return o + "\""
    }

    /// The study as swift_call.rs `study_from` reads it.
    static func spec(_ s: Study, visibleStart: Int? = nil) -> String {
        var o = "{\"kind\":\(quoted(s.kind.rawValue)),\"params\":\"\(enc(s.params))\",\"color\":\(quoted(s.colorHex))"
        if let v = visibleStart { o += ",\"visibleStart\":\(max(0, v))" }
        if let x = s.style?.source { o += ",\"source\":\(quoted(x.rawValue))" }
        if let x = s.style?.maType { o += ",\"maType\":\(quoted(x.rawValue))" }
        if let v = s.vw {
            o += ",\"vw\":{\"anchor\":\(v.anchor.map(quoted) ?? "null"),\"bands\":[\(v.bands.map { $0 ? "true" : "false" }.joined(separator: ","))],\"fill\":\(v.fill)}"
        }
        return o + "}"
    }

    /// Every study on the same bars in one call; nil when the Rust side can't answer them all.
    static func studies(_ ss: [Study], _ b: [Bar], intraday: Bool, utc: Bool, visibleStart: Int? = nil) -> [StudyOutput]? {
        guard rawBars else { return nil }
        let specs = "[" + ss.map { spec($0, visibleStart: visibleStart) }.joined(separator: ",") + "]"
        guard let h = specs.withCString({ sp in withBars(b) { cz_studies(sp, $0, b.count, refOffset, intraday ? 1 : 0, utc ? 1 : 0) } }) else { return nil }
        defer { cz_studies_free(h) }
        guard let outs = studyOutputs(h, count: ss.count) else { return nil }
        var all: [StudyOutput] = []
        all.reserveCapacity(outs.count)
        for o in outs {
            guard let o else { return nil }
            all.append(o)
        }
        return all
    }

    /// The outputs in a `cz_studies` handle (`cz_studies`, `cz_mirror_studies`): nil for a study it has none for; nil
    /// in all when the handle doesn't hold `count` of them or can't be read.
    static func studyOutputs(_ h: OpaquePointer, count: Int) -> [StudyOutput?]? {
        guard let m = cz_studies_meta(h),
              let meta = (try? JSONSerialization.jsonObject(with: Data(bytesNoCopy: UnsafeMutableRawPointer(mutating: m), count: strlen(m), deallocator: .none))) as? [Any],
              meta.count == count else { return nil }
        var outs: [StudyOutput?] = []
        outs.reserveCapacity(count)
        for (i, entry) in meta.enumerated() {
            guard let r = entry as? [String: Any] else { outs.append(nil); continue }
            var o = StudyOutput()
            for (j, l) in (r["lines"] as? [[String: Any]] ?? []).enumerated() {
                var len = 0
                guard let name = l["name"] as? String, let color = l["color"] as? String, let width = num(l["width"]),
                      let vp = cz_studies_values(h, i, j, &len) else { return nil }
                let style: StudyLine.Style
                switch l["style"] as? String {
                case "histogram": style = .histogram
                case "dots": style = .dots
                case "dashed": style = .dashed
                case "stepped": style = .stepped
                case "line": style = .line
                default: return nil
                }
                var line = StudyLine(name: name, values: Array(UnsafeBufferPointer(start: vp, count: len)), colorHex: color, style: style, width: CGFloat(width))
                if let palette = l["palette"] as? [String] {
                    var n = 0
                    let cp = cz_studies_colors(h, i, j, &n)
                    guard cp != nil || n == 0 else { return nil }
                    let idx = UnsafeBufferPointer(start: cp, count: n)
                    guard !idx.contains(where: { Int($0) >= palette.count }) else { return nil }
                    line.colors = idx.map { palette[Int($0)] }
                }
                line.hidden = l["hidden"] as? Bool ?? false
                o.lines.append(line)
            }
            let levels = (r["levels"] as? [Any] ?? []).compactMap(num)
            guard levels.count == (r["levels"] as? [Any])?.count ?? 0 else { return nil }
            o.levels = levels
            if let rg = r["range"] as? [Any], rg.count == 2, let a = num(rg[0]), let b = num(rg[1]) { o.range = (a, b) }
            for f in r["fills"] as? [[Any]] ?? [] {
                guard f.count == 3, let a = (f[0] as? NSNumber)?.intValue, let b = (f[1] as? NSNumber)?.intValue, let c = f[2] as? String else { return nil }
                o.fills.append((a, b, c))
            }
            outs.append(o)
        }
        return outs
    }

    static func movingAverage(_ kind: MovingAverage.Kind, _ x: [Double], _ n: Int, volume: [Double]) -> [Double]? {
        guard n >= 0 else { return nil }
        var rc: Int32 = -1
        let out = [Double](unsafeUninitializedCapacity: x.count) { buf, count in
            rc = kind.rawValue.withCString { k in
                x.withUnsafeBufferPointer { xp in volume.withUnsafeBufferPointer { vp in cz_ma(k, xp.baseAddress, x.count, n, vp.baseAddress, volume.count, buf.baseAddress) } }
            }
            count = rc == 1 ? x.count : 0
        }
        return rc == 1 ? out : nil
    }

    /// TA's building blocks (for the checks; the app reaches them through Study.compute).
    static func ta(_ f: String, x: [Double] = [], bars b: [Bar] = [], n: Int = 1) -> [Double]? {
        call("ta", ["f": f, "x": enc(x), "bars": enc(b), "n": n]).flatMap { dec($0["out"]) }
    }

    // MARK: Formulas

    static func tree(_ e: Expr) -> [String: Any] {
        switch e {
        case .num(let n): ["n": hex(n)]
        case .sym(let s): ["s": s]
        case .unary(_, let x): ["u": "-", "e": tree(x)]
        case .bin(let c, let a, let b): ["b": String(c), "l": tree(a), "r": tree(b)]
        }
    }

    static func expr(_ v: Any?) -> Expr? {
        guard let d = v as? [String: Any] else { return nil }
        if let s = d["s"] as? String { return .sym(s) }
        if d["n"] != nil { return num(d["n"]).map { .num($0) } }
        if d["u"] != nil { return expr(d["e"]).map { .unary("-", $0) } }
        guard let op = (d["b"] as? String)?.first, let l = expr(d["l"]), let r = expr(d["r"]) else { return nil }
        return .bin(op, l, r)
    }

    /// `.some(nil)`: not a formula.
    static func parse(_ text: String) -> Expr?? {
        guard let r = call("exprParse", ["text": text]) else { return nil }
        if r["tree"] is NSNull || r["tree"] == nil { return .some(nil) }
        return expr(r["tree"]).map { .some($0) }
    }

    static func combine(_ e: Expr, series: [String: [Date: Bar]], times: Set<Date>) -> [Bar]? {
        var s: [String: Any] = [:]
        for (sym, m) in series {
            let kv = Array(m)
            s[sym] = ["keys": enc(kv.map { $0.key.timeIntervalSince1970 }), "bars": enc(kv.map(\.value))]
        }
        return bars("exprCombine", ["tree": tree(e), "series": s, "times": enc(times.map(\.timeIntervalSince1970))])
    }

    // MARK: Options

    private static func math(_ op: Int32, _ right: OptionRight, _ a: (Double, Double, Double, Double, Double, Double)) -> (Int32, (Double, Double, Double, Double, Double)) {
        var out = (0.0, 0.0, 0.0, 0.0, 0.0)
        let rc = withUnsafeMutableBytes(of: &out) {
            cz_option_math(op, right == .call ? 1 : 0, a.0, a.1, a.2, a.3, a.4, a.5, $0.baseAddress!.assumingMemoryBound(to: Double.self))
        }
        return (rc, out)
    }

    static func price(_ right: OptionRight, s: Double, k: Double, t: Double, r: Double, q: Double, vol: Double) -> Double? {
        let (rc, o) = math(0, right, (s, k, t, r, q, vol))
        return rc == 1 ? o.0 : nil
    }

    static func greeks(_ right: OptionRight, s: Double, k: Double, t: Double, r: Double, q: Double, vol: Double) -> OptionGreeks? {
        let (rc, o) = math(1, right, (s, k, t, r, q, vol))
        return rc == 1 ? OptionGreeks(delta: o.0, gamma: o.1, theta: o.2, vega: o.3, rho: o.4) : nil
    }

    /// `.some(nil)`: no volatility gives that price.
    static func impliedVol(_ right: OptionRight, price: Double, s: Double, k: Double, t: Double, r: Double, q: Double) -> Double?? {
        let (rc, o) = math(2, right, (s, k, t, r, q, price))
        return rc == 1 ? .some(o.0) : rc == 0 ? .some(nil) : nil
    }

    static func scalar(_ op: Int32, _ a: Double, _ b: Double = 0) -> Double? {
        let (rc, o) = math(op, .call, (a, b, 0, 0, 0, 0))
        return rc == 1 ? o.0 : nil
    }

    static func intrinsic(_ right: OptionRight, s: Double, k: Double) -> Double? {
        let (rc, o) = math(6, right, (s, k, 0, 0, 0, 0))
        return rc == 1 ? o.0 : nil
    }

    static func analyze(_ st: OptionStrategy, spot: Double, date: Date, ivShift: Double, range: ClosedRange<Double>?, points: Int) -> StrategyAnalysis? {
        let legs: [[String: Any]] = st.legs.map {
            ["kind": $0.kind.rawValue, "q": $0.quantity, "k": hex($0.strike), "e": hex($0.expiry.timeIntervalSince1970), "p": hex($0.price), "iv": hex($0.iv)]
        }
        let s: [String: Any] = ["legs": legs, "multiplier": hex(st.multiplier), "model": st.model.rawValue, "rate": hex(st.rate), "yield": hex(st.yield)]
        var args: [String: Any] = ["strategy": s, "spot": hex(spot), "date": hex(date.timeIntervalSince1970), "shift": hex(ivShift), "points": points]
        if let range { args["range"] = [hex(range.lowerBound), hex(range.upperBound)] }
        guard let r = call("analyze", args), let cost = num(r["cost"]), let be = dec(r["breakevens"]), let g = r["greeks"] as? [Any], g.count == 5,
              let prices = dec(r["prices"]), let ae = dec(r["atExpiry"]), let ad = dec(r["atDate"]) else { return nil }
        let gv = g.compactMap(num)
        guard gv.count == 5 else { return nil }
        return StrategyAnalysis(cost: cost, maxProfit: num(r["maxProfit"]), maxLoss: num(r["maxLoss"]), breakevens: be, probProfit: num(r["pop"]),
                                greeks: OptionGreeks(delta: gv[0], gamma: gv[1], theta: gv[2], vega: gv[3], rho: gv[4]),
                                expiry: num(r["expiry"]).map { Date(timeIntervalSince1970: $0) }, prices: prices, atExpiry: ae, atDate: ad,
                                rows: (r["rows"] as? [[Any]] ?? []).compactMap { x in
                                    guard x.count == 3, let t = x[0] as? String, let v = x[1] as? String else { return nil }
                                    return .init(title: t, value: v, color: x[2] as? String)
                                }, note: r["note"] as? String ?? "")
    }

    // MARK: Portfolios

    static func result(_ r: PortfolioResult) -> [String: Any] {
        ["bars": enc(r.bars), "geometric": enc(r.geometric), "weights": r.weights.map { enc($0) }, "pnl": enc(r.pnl), "cash": hex(r.cash),
         "startedAt": opt(r.startedAt?.timeIntervalSince1970), "rebalances": enc(r.rebalances.map(\.timeIntervalSince1970)),
         "interval": r.interval.rawValue, "shares": enc(r.shares), "fxRates": enc(r.fxRates),
         "states": r.states.map { ["shares": enc($0.shares), "cash": hex($0.cash), "paid": enc($0.paid), "geoBase": enc($0.geoBase), "period": $0.period] as [String: Any] }]
    }

    static func result(_ v: [String: Any]) -> PortfolioResult? {
        guard let iv = (v["interval"] as? String).flatMap(Interval.init(rawValue:)), let b = bars(v["bars"]), let g = bars(v["geometric"]),
              let pnl = dec(v["pnl"]), let cash = num(v["cash"]), let reb = dec(v["rebalances"]), let shares = dec(v["shares"]),
              let fx = dec(v["fxRates"]) else { return nil }
        var r = PortfolioResult(interval: iv)
        r.bars = b; r.geometric = g; r.pnl = pnl; r.cash = cash; r.shares = shares; r.fxRates = fx
        r.startedAt = num(v["startedAt"]).map { Date(timeIntervalSince1970: $0) }
        r.rebalances = reb.map { Date(timeIntervalSince1970: $0) }
        let ws = (v["weights"] as? [Any] ?? []).map(dec)
        guard !ws.contains(where: { $0 == nil }) else { return nil }
        r.weights = ws.map { $0! }
        for s in v["states"] as? [[String: Any]] ?? [] {
            guard let sh = dec(s["shares"]), let c = num(s["cash"]), let paid = dec(s["paid"]), let gb = dec(s["geoBase"]),
                  let per = (s["period"] as? NSNumber)?.intValue else { return nil }
            r.states.append(.init(shares: sh, cash: c, paid: paid, geoBase: gb, period: per))
        }
        return r
    }

    /// `daily`: the daily series an intraday one continues (from where it stood the day before its first bar).
    static func portfolio(_ p: Portfolio, _ input: PortfolioEngine.Input, interval: Interval, daily: PortfolioResult?) -> PortfolioResult? {
        let pf: [String: Any] = [
            "name": p.name, "start": hex(p.start.timeIntervalSince1970), "startValue": hex(p.startValue), "rebalance": p.rebalance.rawValue,
            "dividends": p.dividends, "base": p.base,
            "holdings": p.holdings.map { ["symbol": $0.symbol, "weight": hex($0.weight), "short": $0.short, "currency": $0.currency ?? NSNull()] as [String: Any] },
        ]
        var args: [String: Any] = [
            "portfolio": pf, "interval": interval.rawValue, "tz": deviceZone,
            "bars": input.bars.map { enc($0) }, "fx": input.fx.map { f -> Any in f.map { enc($0) } ?? NSNull() },
            "dividends": input.dividends.map { $0.filter { $0.kind == .dividend }.map { ["t": hex($0.time.timeIntervalSince1970), "v": opt($0.value)] } },
        ]
        if let daily { args["daily"] = result(daily) }
        return call("portfolioBuild", args).flatMap(result)
    }

    static func longer(_ daily: PortfolioResult, interval: Interval) -> PortfolioResult? {
        call("portfolioLonger", ["daily": result(daily), "interval": interval.rawValue]).flatMap(result)
    }

    // MARK: Volume profiles

    static func profile(_ v: Any?) -> VPProfile?? {
        if v is NSNull { return .some(nil) }
        guard let d = v as? [String: Any], let start = num(d["start"]), let end = num(d["end"]), let lo = num(d["lo"]), let step = num(d["step"]),
              let up = dec(d["up"]), let down = dec(d["down"]), up.count == down.count,
              let poc = (d["poc"] as? NSNumber)?.intValue, let vl = (d["vaLow"] as? NSNumber)?.intValue, let vh = (d["vaHigh"] as? NSNumber)?.intValue else { return nil }
        return .some(VPProfile(start: Date(timeIntervalSince1970: start), end: Date(timeIntervalSince1970: end), lo: lo, step: step,
                               rows: zip(up, down).map { VPRow(up: $0, down: $1) }, poc: poc, vaLow: vl, vaHigh: vh))
    }

    static func profile(_ b: ArraySlice<Bar>, rows: Int, valueArea: Double, from: Date?, to: Date?) -> VPProfile?? {
        guard let r = call("profile", ["bars": enc(Array(b)), "rows": rows, "valueArea": hex(valueArea),
                                       "from": opt(from?.timeIntervalSince1970), "to": opt(to?.timeIntervalSince1970)]) else { return nil }
        return profile(r["profile"])
    }

    static func profiles(chart: [Bar], fine: [Bar]?, chartInterval: Interval, period: Interval, rows: Int, valueArea: Double, utc: Bool) -> [VPProfile]? {
        guard let r = call("profilesFixed", ["chart": enc(chart), "fine": fine.map { enc($0) } ?? NSNull(), "chartInterval": chartInterval.rawValue,
                                             "period": period.rawValue, "rows": rows, "valueArea": hex(valueArea), "utc": utc]),
              let list = r["profiles"] as? [Any] else { return nil }
        let ps = list.map { profile($0) }
        guard ps.allSatisfy({ ($0 ?? nil) != nil }) else { return nil }
        return ps.map { $0!! }
    }

    // MARK: Symbols, curves, financials

    private static let symbolOps: [String: Int32] = [
        "yahoo": 0, "display": 1, "fred": 2, "cnbc": 3, "dvol": 4, "cryptoProduct": 5, "isPerp": 6, "unsupported": 7,
        "hasFinancials": 8, "hasExtended": 9, "multiplier": 10, "cap": 11, "yahooContract": 12, "cryptoParts": 13,
        "marketLabel": 14,
    ]
    /// The ops that read only the symbol, whose answers are kept (the charts ask for the same few on every redraw).
    private static let pureOps: Set<Int32> = [1, 2, 3, 4, 5, 6, 7, 11, 13, 14]
    private struct SymbolKey: Hashable { let op: Int32; let raw: String }
    private static let memoLock = NSLock()
    nonisolated(unsafe) private static var memo: [SymbolKey: Any] = [:]

    /// SymbolMap's translations: the answer is a string, a flag, a number or NSNull (none); nil when Rust can't answer.
    static func symbol(_ op: String, _ raw: String, now: Date = Date()) -> Any? {
        guard let code = symbolOps[op] else { return nil }
        let pure = pureOps.contains(code)
        if pure {
            memoLock.lock()
            let hit = memo[SymbolKey(op: code, raw: raw)]
            memoLock.unlock()
            if let hit { return hit }
        }
        var str: UnsafeMutablePointer<CChar>?
        var x = 0.0
        let rc = raw.withCString { r in deviceZone.withCString { z in cz_symbol(code, r, now.timeIntervalSince1970, z, &str, &x) } }
        let answer: Any
        switch rc {
        case 0: answer = NSNull()
        case 1:
            guard let str else { return nil }
            answer = String(cString: str)
            cz_free(str)
        case 2: answer = x != 0
        case 3: answer = x
        default: return nil
        }
        if pure {
            memoLock.lock()
            if memo.count >= 4096 { memo.removeAll(keepingCapacity: true) }
            memo[SymbolKey(op: code, raw: raw)] = answer
            memoLock.unlock()
        }
        return answer
    }

    static func string(_ op: String, _ raw: String, now: Date = Date()) -> String? { symbol(op, raw, now: now) as? String }

    /// `.some(nil)` when the translation is none.
    static func optString(_ op: String, _ raw: String, now: Date = Date()) -> String?? {
        guard let r = symbol(op, raw, now: now) else { return nil }
        return r is NSNull ? .some(nil) : (r as? String).map { .some($0) }
    }

    static func flag(_ op: String, _ raw: String) -> Bool? { symbol(op, raw) as? Bool }

    static func number(_ op: String, _ raw: String) -> Double? { symbol(op, raw) as? Double }

    static func curveStructure(_ prices: [Double]) -> (label: String, up: Int, down: Int, flat: Int)? {
        guard let r = call("curveStructure", ["prices": enc(prices)]), let l = r["label"] as? String, let u = (r["up"] as? NSNumber)?.intValue,
              let d = (r["down"] as? NSNumber)?.intValue, let f = (r["flat"] as? NSNumber)?.intValue else { return nil }
        return (l, u, d, f)
    }

    static func finKey(_ d: Date) -> String? { call("finKey", ["t": hex(d.timeIntervalSince1970)])?["r"] as? String }
    static func quarterLabel(_ d: Date) -> String? { call("quarterLabel", ["t": hex(d.timeIntervalSince1970)])?["r"] as? String }

    // MARK: Data

    /// A Yahoo chart response's bars (as it came, `body`), or Yahoo's error. nil: Rust couldn't read the request.
    static func yahooBars(_ body: Data, symbol: String, fxFix: Bool) -> Result<(bars: [Bar], currency: String?), DataError>? {
        guard rawBars else { return nil }
        var out = CzF64s(ptr: nil, len: 0, cap: 0)
        var msg: UnsafeMutablePointer<CChar>?
        let rc = body.withUnsafeBytes { raw in
            symbol.withCString { cz_yahoo_bars(raw.baseAddress?.assumingMemoryBound(to: UInt8.self), body.count, $0, fxFix ? 1 : 0, refOffset, &out, &msg) }
        }
        let text = msg.map { String(cString: $0) }
        if let msg { cz_free(msg) }
        switch rc {
        case 1: return .success((bars(out), text))
        case 0: return .failure(.badResponse(text ?? "Unexpected response"))
        default: cz_f64s_free(out); return nil
        }
    }
}
