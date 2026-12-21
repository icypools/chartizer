import Foundation

// VWAP with an anchor: each session / week / month / quarter / year (resets at the period's start, as the volume
// profiles do), the bars in view, or a date. Bands at ±k volume-weighted standard deviations. Several can sit on one
// chart, each with its own anchor and color. Computed by the Rust core (vwap.rs) with the other indicators; a
// visible-range one again from the first bar in view (RustCore.visibleVWAP).

struct VWAPOptions: Codable, Hashable {
    /// "D", "W", "M", "3M", "12M" (an Interval), "visible", or "t:<seconds since 1970>"; nil = session on intraday
    /// charts, year on daily and longer.
    var anchor: String? = nil
    /// ±1σ, ±2σ, ±3σ bands shown.
    var bands = [true, true, false]
    /// Shade inside the innermost band shown.
    var fill = true
}

enum VWAPAnchor: Equatable {
    case period(Interval), visible, date(Date)

    init(_ raw: String?, intraday: Bool) {
        if raw == "visible" { self = .visible }
        else if let r = raw, r.hasPrefix("t:"), let t = Double(r.dropFirst(2)) { self = .date(Date(timeIntervalSince1970: t)) }
        else if let r = raw, let iv = Interval(rawValue: r) { self = .period(iv) }
        else { self = .period(intraday ? .d1 : .mo12) }
    }

    var raw: String {
        switch self {
        case .period(let iv): iv.rawValue
        case .visible: "visible"
        case .date(let d): "t:\(Int(d.timeIntervalSince1970))"
        }
    }

    /// For the legend: "D", "Q", "Y", "visible", "⚓ Mar 3 '26".
    var label: String {
        switch self {
        case .period(let iv):
            switch iv { case .d1: "D"; case .w1: "W"; case .mo1: "M"; case .mo3: "Q"; case .mo6: "H"; case .mo12: "Y"; default: iv.rawValue }
        case .visible: "visible"
        case .date(let d):
            "⚓ " + d.formatted(.dateTime.month(.abbreviated).day()) + " '" + String(Calendar.current.component(.year, from: d) % 100)
        }
    }

    static let periods: [(Interval, String)] = [(.d1, "Session (day)"), (.w1, "Week"), (.mo1, "Month"), (.mo3, "Quarter"),
                                                (.mo6, "Half Year"), (.mo12, "Year")]
}
