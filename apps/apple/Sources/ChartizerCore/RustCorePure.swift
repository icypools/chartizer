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
}

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
func W(_ key: String) -> String { SharedWords.table[key] ?? "" }
/// A text with a name in it.
func W(_ key: String, _ name: String) -> String { W(key).replacingOccurrences(of: "{name}", with: name) }

private enum SharedWords {
    static let table = RustCore.call("words", ["platform": Platform.isMac ? "mac" : "ios"]) as? [String: String] ?? [:]
}
