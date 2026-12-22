import Foundation

struct Bar: Sendable, Equatable {
    let time: Date
    let open: Double
    let high: Double
    let low: Double
    let close: Double
    let volume: Double
}

struct ChartEvent: Sendable, Equatable {
    enum Kind: Sendable, Equatable { case dividend, earnings }
    let time: Date
    let kind: Kind
    let value: Double?      // dividend amount or reported EPS
    let estimate: Double?   // EPS estimate (earnings only)
}

struct Quote: Sendable, Equatable {
    let price: Double
    let previousClose: Double
    /// Pre-market / after-hours / overnight price (stocks), and which session it's from ("pre" / "post" / "night").
    var ext: Double? = nil
    var extLabel: String? = nil
    /// When `price` and `ext` were traded (seconds since 1970), and the session of the source's newest price, as the
    /// source says (the core's Quote: E*TRADE's quoteStatus, Yahoo's trading periods); nil when it doesn't say.
    var time: Double? = nil
    var extTime: Double? = nil
    var session: String? = nil
}

extension SymbolMap {
    /// Whether a symbol panel ("financials", "options", "curve", "portfolio") applies to `raw`.
    static func has(_ panel: String, _ raw: String?) -> Bool { raw.flatMap { RustCore.call("panelsFor", ["symbol": $0])?[panel] as? Bool } ?? false }

    /// The panels of a chart on `raw` in order (menus.rs `panels`).
    static func panels(_ raw: String?) -> [[String: Any]] { (RustCore.call("panelsFor", ["symbol": raw ?? ""]) ?? [:]).list("items") }
}

/// A chart timeframe, built in or added by the person ("7m", "90m", "4D"): its name, which the toolbar shows and settings
/// save, and what the core says of it (model.rs `Interval`), asked once.
struct Interval: RawRepresentable, Hashable, Identifiable, Codable {
    let rawValue: String

    /// Nil for anything that isn't a timeframe. A name for a built-in span is that built-in ("60m" is 1h).
    init?(rawValue: String) {
        guard let f = Self.facts(rawValue) else { return nil }
        self.rawValue = f.name
    }

    var id: String { rawValue }
    /// Long name for the picker ("6 Hours", "90 Minutes").
    var longName: String { Self.facts(rawValue)?.long ?? rawValue }
    /// One the person added (not a built-in).
    var isCustom: Bool { Self.facts(rawValue)?.custom ?? false }
    var isIntraday: Bool { Self.facts(rawValue)?.intraday ?? false }

    private struct Facts { let name: String, long: String, intraday: Bool, custom: Bool }
    private static let lock = NSLock()
    nonisolated(unsafe) private static var known: [String: Facts] = [:]
    private static func facts(_ name: String) -> Facts? {
        if let f = lock.withLock({ known[name] }) { return f }
        guard let r = RustCore.call("interval", ["name": name]), let n = r["name"] as? String else { return nil }
        let f = Facts(name: n, long: r.text("long"), intraday: r["intraday"] as? Bool == true, custom: r["custom"] as? Bool == true)
        lock.withLock { known[name] = f }
        return f
    }
}

struct Watchlist: Codable, Identifiable, Hashable {
    var id = UUID()
    var name: String
    var symbols: [String]

    /// A section's header row ("###NAME").
    static func isHeader(_ s: String) -> Bool { s.hasPrefix("###") }
}

// MARK: - Drawings

enum DrawingTool: String, Codable, CaseIterable, Identifiable {
    case horizontalRay = "Horizontal ray"
    case trendLine = "Trend line"
    case parallelChannel = "Parallel channel"
    case priceRange = "Date & price range"
    case longPosition = "Long position"
    case shortPosition = "Short position"
    case fibRetracement = "Fib retracement"
    case horizontalLine = "Horizontal line"
    case verticalLine = "Vertical line"
    case ray = "Ray"
    case rectangle = "Rectangle"

    var id: String { rawValue }
    /// The tools the bar shows; the rest are under More.
    static let favorites = allCases.filter { table[$0.rawValue]?["favorite"] as? Bool == true }
    var icon: String {
        switch self {
        case .horizontalRay: "arrow.right"
        case .trendLine: "line.diagonal"
        case .parallelChannel: "equal"
        case .priceRange: "arrow.up.and.down.square"
        case .longPosition: "arrow.up.forward.square"
        case .shortPosition: "arrow.down.forward.square"
        case .fibRetracement: "line.3.horizontal"
        case .horizontalLine: "minus"
        case .verticalLine: "line.3.horizontal.decrease"
        case .ray: "arrow.up.right"
        case .rectangle: "rectangle"
        }
    }
    /// What to do next, with the tool in hand on a touch screen.
    var tapHint: String { Self.table[rawValue]?["hint"] as? String ?? "" }
    /// The name in menus and tooltips ("Horizontal Ray"); `rawValue` is the saved one.
    var title: String { Self.table[rawValue]?["title"] as? String ?? rawValue }
    nonisolated(unsafe) private static let table = (RustCore.call("tools", [:]) as? [String: [String: Any]]) ?? [:]
}

// MARK: - Symbols

enum SymbolMap {
    /// Short name for display.
    static func display(_ raw: String) -> String { RustCore.symbolName(raw) }
}

extension [String: Any] {
    /// A panel item's id, for ForEach.
    var panelID: String { text("id") }
}
