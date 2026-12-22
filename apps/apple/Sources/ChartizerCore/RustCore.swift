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

    // MARK: Indicators

    // MARK: Formulas

    // MARK: Options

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


    // MARK: Volume profiles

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

    // MARK: Data

}
