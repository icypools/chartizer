import Foundation
import ChartizerFFI

/// The small pure functions the app keeps no Swift copy of (symbols and instruments, time zones, futures names, option
/// days, indicator metadata, moving averages, formulas, option strategies). Those called per bar or per frame
/// are direct C calls (swift_fast.rs); the rest JSON (swift_pure.rs), with the tables read once.
extension RustCore {
    // MARK: Per bar, per frame

    static func usSession(_ t: Date) -> Int32 { cz_us_session(t.timeIntervalSince1970) }

    /// What a live quote does to a chart's newest bar (the core's live.rs, one rule on every platform): nothing, the
    /// bar moved, or the next bar started. A price never goes into a bar that has ended.
    enum LiveStep { case none, move(Bar), add(Bar) }
    static func liveStep(last: Bar, symbol: String, interval: Interval, quote q: Quote, eth: Bool, volume: Double = 0) -> LiveStep {
        var quote: [String: Any] = ["price": q.price]
        if let e = q.ext { quote["ext"] = e }
        if let t = q.time { quote["time"] = t }
        if let t = q.extTime { quote["extTime"] = t }
        if let s = q.session { quote["session"] = s }
        let a: [String: Any] = ["bar": enc([last]), "symbol": symbol, "interval": interval.rawValue, "eth": eth, "quote": quote, "volume": volume]
        guard let r = call("liveStep", a) else { return .none }
        if let b = bars(r["move"])?.first { return .move(b) }
        if let b = bars(r["add"])?.first { return .add(b) }
        return .none
    }

    /// A direct call that fills one value per bar.
    private static func perBar(_ b: [Bar], _ f: (UnsafePointer<Double>?, Int, Double, UnsafeMutablePointer<Double>?) -> Int32) -> [Double]? {
        guard rawBars else { return nil }
        var rc: Int32 = -1
        let out = [Double](unsafeUninitializedCapacity: b.count) { buf, count in
            rc = withBars(b) { f($0, b.count, refOffset, buf.baseAddress) }
            count = rc == 1 ? b.count : 0
        }
        return rc == 1 ? out : nil
    }

    static func sourceValues(_ s: PriceSource, _ b: [Bar]) -> [Double]? {
        s.rawValue.withCString { k in perBar(b) { cz_source_values(k, $0, $1, $2, $3) } }
    }

    static func maValues(kind: MovingAverage.Kind, source: PriceSource, length: Int, offset: Int, _ b: [Bar]) -> [Double]? {
        kind.rawValue.withCString { k in source.rawValue.withCString { s in perBar(b) { cz_ma_values(k, s, Int64(length), Int64(offset), $0, $1, $2, $3) } } }
    }

    // MARK: Visual order (Layers.swift)

    static func layerArgs(_ op: String, _ studies: [Study]) -> [String: Any] {
        ["op": op, "studies": studies.map { [$0.id.uuidString, $0.kind.rawValue] }]
    }

    static func layersPresent(studies: [Study], hasAverages: Bool, hasVolume: Bool = true, compares: [String]) -> [String]? {
        var a = layerArgs("present", studies)
        a["averages"] = hasAverages; a["compares"] = compares
        if !hasVolume { a["volume"] = false }
        return r("layers", a) as? [String]
    }

    static func layersResolve(_ order: [String], present: [String], studies: [Study]) -> [String]? {
        var a = layerArgs("resolve", studies)
        a["order"] = order; a["present"] = present
        return r("layers", a) as? [String]
    }

    /// `.some(nil)`: it can't move that way.
    static func layersMoved(_ order: [String], key: String, _ move: String, present: [String], studies: [Study]) -> [String]?? {
        var a = layerArgs("moved", studies)
        a["order"] = order; a["present"] = present; a["key"] = key; a["move"] = move
        guard let reply = call("layers", a) else { return nil }
        if reply["r"] == nil || reply["r"] is NSNull { return .some(nil) }
        return (reply["r"] as? [String]).map { .some($0) }
    }

    // MARK: JSON helpers

    static func r(_ fn: String, _ args: [String: Any] = [:]) -> Any? {
        guard let reply = call(fn, args) else { return nil }
        return reply["r"]
    }

    static func string(_ fn: String, _ args: [String: Any]) -> String? { r(fn, args) as? String }

    /// `.some(nil)` for an answer of none.
    static func optString(_ fn: String, _ args: [String: Any]) -> String?? {
        guard let reply = call(fn, args) else { return nil }
        if reply["r"] == nil || reply["r"] is NSNull { return .some(nil) }
        return (reply["r"] as? String).map { .some($0) }
    }

    static func clock(_ now: Date) -> [String: Any] { ["t": hex(now.timeIntervalSince1970), "tz": deviceZone] }

    // MARK: Time zones

    static func zoneID(_ setting: String, symbol: String, now: Date = Date()) -> String? {
        var a = clock(now)
        a["setting"] = setting; a["symbol"] = symbol
        return string("tzZone", a)
    }

    static func offsetLabel(seconds: Int) -> String? { string("tzOffset", ["secs": seconds]) }
    static func zoneAbbr(_ id: String, at d: Date) -> String? { string("tzAbbr", ["id": id, "t": hex(d.timeIntervalSince1970)]) }
    static func zoneSearch(_ query: String) -> [String] { r("tzSearch", ["query": query]) as? [String] ?? [] }
    static func zoneTitle(_ setting: String, zone: String, seconds: Int) -> String? {
        string("tzTitle", ["setting": setting, "zone": zone, "secs": seconds])
    }
    static func noteRecent(_ recents: [String], _ id: String) -> [String]? { r("tzRecent", ["recents": recents, "id": id]) as? [String] }

    // MARK: Options

    static func optionDays(_ op: String, _ d: Date, now: Date = Date()) -> Any? {
        r("optionDays", ["op": op, "t": hex(d.timeIntervalSince1970), "now": hex(now.timeIntervalSince1970)])
    }

    static func strategyJSON(_ st: OptionStrategy) -> [String: Any] {
        let legs: [[String: Any]] = st.legs.map {
            ["kind": $0.kind.rawValue, "q": $0.quantity, "k": hex($0.strike), "e": hex($0.expiry.timeIntervalSince1970), "p": hex($0.price), "iv": hex($0.iv)]
        }
        return ["legs": legs, "multiplier": hex(st.multiplier), "model": st.model.rawValue, "rate": hex(st.rate), "yield": hex(st.yield)]
    }

    static func strategyEval(_ st: OptionStrategy, _ op: String, s: Double = 0, date: Date = Date(), shift: Double = 0) -> Any? {
        r("strategyEval", ["strategy": strategyJSON(st), "op": op, "s": hex(s), "date": hex(date.timeIntervalSince1970), "shift": hex(shift)])
    }

    // MARK: Small conversions

    static func currencyMajor(_ raw: String) -> (String, Double)? {
        guard let p = r("currencyMajor", ["raw": raw]) as? [Any], p.count == 2, let c = p[0] as? String, let k = num(p[1]) else { return nil }
        return (c, k)
    }

    // MARK: Indicators

    struct KindInfo {
        let short: String, keywords: String, overlay: Bool, params: [(String, Double)], color: String
        let source: PriceSource?, ma: MovingAverage.Kind?, offset: Bool, integer: [Bool]
    }

    /// Every indicator kind's metadata, and the names of price sources and moving averages (read once).
    static let kindTable: (kinds: [String: KindInfo], sources: [String: String], mas: [String: String]) = {
        guard let reply = call("studyKinds", [:]), let list = reply["r"] as? [[String: Any]] else { return ([:], [:], [:]) }
        var kinds: [String: KindInfo] = [:]
        for k in list {
            guard let name = k["name"] as? String, let short = k["short"] as? String, let kw = k["keywords"] as? String,
                  let overlay = k["overlay"] as? Bool, let ps = k["params"] as? [[Any]], let color = k["color"] as? String,
                  let offset = k["offset"] as? Bool, let integer = k["integer"] as? [Bool] else { continue }
            let params = ps.compactMap { p -> (String, Double)? in
                guard p.count == 2, let n = p[0] as? String, let v = num(p[1]) else { return nil }
                return (n, v)
            }
            kinds[name] = KindInfo(short: short, keywords: kw, overlay: overlay, params: params, color: color,
                                   source: (k["source"] as? String).flatMap(PriceSource.init(rawValue:)),
                                   ma: (k["ma"] as? String).flatMap(MovingAverage.Kind.init(rawValue:)), offset: offset, integer: integer)
        }
        return (kinds, reply["sources"] as? [String: String] ?? [:], reply["mas"] as? [String: String] ?? [:])
    }()

    static func maTitle(_ kinds: [MovingAverage.Kind], narrow: Bool) -> String? {
        string("maTitle", ["kinds": kinds.map(\.rawValue), "narrow": narrow])
    }

}

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
func W(_ key: String) -> String { SharedWords.table[key] ?? "" }
/// A text with a name in it.
func W(_ key: String, _ name: String) -> String { W(key).replacingOccurrences(of: "{name}", with: name) }

private enum SharedWords {
    static let table = RustCore.call("words", ["platform": Platform.isMac ? "mac" : "ios"]) as? [String: String] ?? [:]
}
