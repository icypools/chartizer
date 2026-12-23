import SwiftUI
import ChartizerFFI

/// The Rust core (core/, through chartizer-ffi's C ABI): everything of the app that isn't its look. A call is JSON
/// (`{"fn": …}`, the same as every app's); a chart is named by its number, and its draw list crosses as plain memory
/// (CoreChart.swift).
enum RustCore {
    /// The core's answer; nil when it is a failure.
    static func call(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any]? {
        let r = answer(fn, args)
        return r.isEmpty || r["error"] != nil ? nil : r
    }

    /// The same with a failure's "error" kept for the person to read. An answer that is no object is its "r".
    @discardableResult static func answer(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any] {
        var req = args
        req["fn"] = fn
        let v = text(req).flatMap { t in value(t.withCString { cz_call($0) }) }
        return v as? [String: Any] ?? v.map { ["r": $0] } ?? [:]
    }

    private static let queue = DispatchQueue(label: "chartizer.core", qos: .userInitiated, attributes: .concurrent)

    /// A call that blocks (it asks the network), away from the main thread and Swift's own.
    @discardableResult static func later(_ fn: String, _ args: [String: Any] = [:]) async -> [String: Any] {
        let (q, a) = (Carried(args), Carried([:]))
        await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
            queue.async { a.value = answer(fn, q.value); c.resume() }
        }
        return a.value
    }

    /// The core's JSON on its way from one thread to another.
    final class Carried: @unchecked Sendable {
        var value: [String: Any]
        init(_ v: [String: Any]) { value = v }
    }

    static func text(_ v: Any) -> String? {
        (try? JSONSerialization.data(withJSONObject: v)).map { String(decoding: $0, as: UTF8.self) }
    }

    /// The core's answer as JSON; its text is freed. What it says it changed ("turned") is shown at once: `wait` tells it a
    /// moment later, when a field just typed in or a row just dropped would have jumped back.
    static func value(_ p: UnsafeMutablePointer<CChar>?) -> Any? {
        guard let p else { return nil }
        defer { cz_free(p) }
        let v = try? JSONSerialization.jsonObject(with: Data(bytesNoCopy: p, count: strlen(p), deallocator: .none), options: .fragmentsAllowed)
        if let names = (v as? [String: Any])?["turned"] as? [String] {
            if Thread.isMainThread { MainActor.assumeIsolated { names.forEach { turned?($0) } } }
            else { DispatchQueue.main.async { names.forEach { turned?($0) } } }
        }
        return v
    }
    /// `Core.turned`, once there is one.
    @MainActor static var turned: ((String) -> Void)?
}

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
func W(_ key: String) -> String { SharedWords.table[key] ?? "" }
/// A text with a name in it.
func W(_ key: String, _ name: String) -> String { W(key).replacingOccurrences(of: "{name}", with: name) }

private enum SharedWords {
    static let table = RustCore.call("words", ["platform": Platform.name]) as? [String: String] ?? [:]
}

/// Reading the core's JSON in a view.
extension [String: Any] {
    func text(_ k: String) -> String { self[k] as? String ?? "" }
    func number(_ k: String) -> Double { (self[k] as? NSNumber)?.doubleValue ?? 0 }
    func on(_ k: String) -> Bool { self[k] as? Bool == true }
    func object(_ k: String) -> [String: Any] { self[k] as? [String: Any] ?? [:] }
    func list(_ k: String) -> [[String: Any]] { self[k] as? [[String: Any]] ?? [] }
    func texts(_ k: String) -> [String] { self[k] as? [String] ?? [] }
    func numbers(_ k: String) -> [Double] { self[k] as? [Double] ?? [] }
    /// Rows of values, such as [title, value] or [text, color].
    func rows(_ k: String) -> [[Any]] { self[k] as? [[Any]] ?? [] }
    /// A whole number that can be missing.
    func int(_ k: String) -> Int { self[k] as? Int ?? 0 }
    /// Choices as [value, title].
    func pairs(_ k: String) -> [(String, String)] { rows(k).map { ($0.said(0), $0.said(1)) } }
    /// A control's limits, a range also when the core gave none.
    func span(_ lowest: String, _ highest: String) -> ClosedRange<Double> { let a = number(lowest); return a...Swift.max(a, number(highest)) }
    /// The keys the core's rows go by, for ForEach.
    var id: String { text("id") }
    var key: String { text("key") }
    var symbol: String { text("symbol") }
    var name: String { text("name") }
    var title: String { text("title") }
    var label: String { text("label") }
    var value: String { text("value") }
    var section: String { text("section") }
}

/// Reading one row of values.
extension [Any] {
    func said(_ i: Int) -> String { self[safe: i] as? String ?? "" }
    /// nil: it has none of its own.
    func color(_ i: Int) -> Color? { (self[safe: i] as? String).map { Color(hex: $0) } }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

enum SymbolMap {
    /// A symbol's short name.
    static func display(_ raw: String) -> String {
        guard let p = raw.withCString({ cz_symbol_name($0) }) else { return raw }
        defer { cz_free(p) }
        return String(cString: p)
    }
}
