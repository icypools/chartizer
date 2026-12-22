import Foundation

/// Small functions the app calls the core for.
extension RustCore {
    /// What a live quote does to a chart's newest bar (the core's live.rs, one rule on every platform): nothing, the
    /// bar moved, or the next bar started. A price never goes into a bar that has ended.
    enum LiveStep {
        case none, move(Bar), add(Bar)
        func on(_ b: [Bar]) -> [Bar] {
            switch self {
            case .none: b
            case .move(let n): b.dropLast() + [n]
            case .add(let n): b + [n]
            }
        }
    }
    static func liveStep(last: Bar?, symbol: String, interval: Interval, quote q: Quote?, eth: Bool, volume: Double = 0) -> LiveStep {
        guard let last, let q else { return .none }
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
}

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
func W(_ key: String) -> String { SharedWords.table[key] ?? "" }
/// A text with a name in it.
func W(_ key: String, _ name: String) -> String { W(key).replacingOccurrences(of: "{name}", with: name) }

private enum SharedWords {
    static let table = RustCore.call("words", ["platform": Platform.isMac ? "mac" : "ios"]) as? [String: String] ?? [:]
}
