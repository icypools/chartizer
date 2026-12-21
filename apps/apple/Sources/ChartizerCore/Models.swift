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
    var change: Double { price - previousClose }
    var changePercent: Double { previousClose == 0 ? 0 : change / previousClose * 100 }
    /// Pre-market / after-hours / overnight price (stocks), and which session it's from ("pre" / "post" / "night").
    var ext: Double? = nil
    var extLabel: String? = nil
    /// When `price` and `ext` were traded (seconds since 1970), and the session of the source's newest price, as the
    /// source says (the core's Quote: E*TRADE's quoteStatus, Yahoo's trading periods); nil when it doesn't say.
    var time: Double? = nil
    var extTime: Double? = nil
    var session: String? = nil
    var extChangePercent: Double? { ext.map { price == 0 ? 0 : ($0 - price) / price * 100 } }
}

/// US stock session for a bar time: regular 9:30–16:00 ET, pre 4:00–9:30, post 16:00–20:00, else overnight.
enum USSession { case regular, pre, post, overnight
    static func of(_ t: Date) -> USSession {
        switch RustCore.usSession(t) { case 0: .regular; case 1: .pre; case 2: .post; default: .overnight }
    }
}

extension SymbolMap {
    /// US-listed stock or ETF on Yahoo (has pre/post-market sessions), as opposed to futures, indices, FX, crypto, bonds.
    /// A company (stock/ETF on Yahoo) that can have earnings, i.e. not an index, future, FX pair, crypto, bond, macro series or formula.
    static func hasFinancials(_ raw: String) -> Bool { RustCore.flag("hasFinancials", raw) ?? false }

    static func hasExtendedSession(_ raw: String) -> Bool { RustCore.flag("hasExtended", raw) ?? false }
}

/// Timeframe range (seconds left out). Raw values are what the toolbar shows.
/// A chart timeframe: one of the built-in ones (`allCases`) or one the person added ("7m", "90m", "5h", "4D", "3W",
/// "2M": any whole number of minutes, hours, days, weeks or months; model.rs `Interval::Custom`). Its name is what the
/// toolbar shows and what settings save.
struct Interval: RawRepresentable, Hashable, Identifiable, Codable {
    let rawValue: String
    /// Bars span `count` of `unit` ("m", "h", "D", "W", "M").
    private let count: Int
    private let unit: Character

    /// Nil for anything that isn't a timeframe. A name for a built-in span is that built-in ("60m" is 1h).
    init?(rawValue: String) {
        guard let u = rawValue.last, "mhDWM".contains(u) else { return nil }
        let digits = rawValue.dropLast()
        var n = 1
        if digits.isEmpty {
            guard "DWM".contains(u) else { return nil }
        } else {
            guard digits.allSatisfy({ $0.isASCII && $0.isNumber }), let v = Int(digits) else { return nil }
            n = v
        }
        let most: Int = switch u { case "m": 1439; case "h": 23; case "D": 365; case "W": 52; default: 12 }
        guard n >= 1, n <= most else { return nil }
        // Whole hours are named in hours; one day, week or month by its letter alone.
        if u == "m", n % 60 == 0 { self.init(n / 60, "h") } else { self.init(n, u) }
    }

    private init(_ n: Int, _ u: Character) {
        count = n
        unit = u
        rawValue = (n == 1 && "DWM".contains(u)) ? String(u) : "\(n)\(u)"
    }

    static let m1 = Interval(1, "m"), m2 = Interval(2, "m"), m3 = Interval(3, "m"), m5 = Interval(5, "m"), m10 = Interval(10, "m")
    static let m15 = Interval(15, "m"), m30 = Interval(30, "m"), m45 = Interval(45, "m")
    static let h1 = Interval(1, "h"), h2 = Interval(2, "h"), h3 = Interval(3, "h"), h4 = Interval(4, "h"), h6 = Interval(6, "h")
    static let h8 = Interval(8, "h"), h12 = Interval(12, "h")
    static let d1 = Interval(1, "D"), d2 = Interval(2, "D"), d3 = Interval(3, "D"), w1 = Interval(1, "W"), w2 = Interval(2, "W")
    static let mo1 = Interval(1, "M"), mo3 = Interval(3, "M"), mo6 = Interval(6, "M"), mo12 = Interval(12, "M")

    /// The built-in timeframes, in the picker's order.
    static let allCases: [Interval] = [.m1, .m2, .m3, .m5, .m10, .m15, .m30, .m45, .h1, .h2, .h3, .h4, .h6, .h8, .h12,
                                       .d1, .d2, .d3, .w1, .w2, .mo1, .mo3, .mo6, .mo12]
    var id: String { rawValue }

    /// One the person added (not a built-in).
    var isCustom: Bool { !Self.allCases.contains(self) }

    /// The picker's order: sub-day timeframes by their minutes, then days, weeks and months.
    var sortKey: Int {
        switch unit {
        case "m": count
        case "h": count * 60
        case "D": 100_000 + count
        case "W": 200_000 + count
        default: 300_000 + count
        }
    }

    /// `list` in the picker's order, each once.
    static func ordered(_ list: [Interval]) -> [Interval] {
        var seen: Set<Interval> = []
        return list.filter { seen.insert($0).inserted }.sorted { $0.sortKey < $1.sortKey }
    }

    /// Groups for the timeframe picker, as a dropdown (the built-in ones; the picker adds the person's own).
    static let groups: [(String, [Interval])] = [
        ("Minutes", [.m1, .m2, .m3, .m5, .m10, .m15, .m30, .m45]),
        ("Hours", [.h1, .h2, .h3, .h4, .h6, .h8, .h12]),
        ("Days", [.d1, .d2, .d3]),
        ("Weeks", [.w1, .w2]),
        ("Months", [.mo1, .mo3, .mo6, .mo12]),
    ]

    /// Long name for the picker ("6 hours", "90 minutes").
    var longName: String {
        if let m = minutes {
            return m < 60 || m % 60 != 0 ? "\(m) minute\(m == 1 ? "" : "s")" : "\(m / 60) hour\(m == 60 ? "" : "s")"
        }
        if let d = days { return "\(d) day\(d == 1 ? "" : "s")" }
        if let w = weeks { return "\(w) week\(w == 1 ? "" : "s")" }
        switch months ?? 1 {
        case 3: return "3 months (quarterly)"
        case 6: return "6 months (half-year)"
        case 12: return "12 months (1 year)"
        case let n: return "\(n) month\(n == 1 ? "" : "s")"
        }
    }

    /// Minutes per bar for intraday timeframes, nil otherwise.
    var minutes: Int? { unit == "m" ? count : unit == "h" ? count * 60 : nil }
    var days: Int? { unit == "D" ? count : nil }
    var weeks: Int? { unit == "W" ? count : nil }
    var months: Int? { unit == "M" ? count : nil }
    var isIntraday: Bool { minutes != nil }

    /// Largest base resolution (in minutes) from `supported` that divides this timeframe evenly.
    func base(from supported: [Int]) -> Int { RustCore.intervalBase(self, supported) ?? 1 }
}

/// Bars from a series of snapshots (a value at each time, no ranges): each sample becomes a bar that opens at the
/// previous sample and closes at its own, so resampled candles show the real move instead of flat dots.
func candlesFromSamples(_ pts: [(Date, Double)]) -> [Bar] { RustCore.candlesFromSamples(pts) ?? [] }

/// Groups bars into this timeframe's buckets. Intraday buckets are clock-aligned (the core's bars.rs `period_start`:
/// 1h bars at 09:00, 10:00 …). Safe to apply to bars already at the target size.
func resample(_ bars: [Bar], to interval: Interval, timeZone: TimeZone = TimeZone(identifier: "America/New_York")!) -> [Bar] {
    guard bars.count > 1 else { return bars }
    return RustCore.resample(bars, to: interval, timeZone: timeZone) ?? bars
}

struct Watchlist: Codable, Identifiable, Hashable {
    var id = UUID()
    var name: String
    var symbols: [String]

    /// The "Portfolios" list: every saved portfolio, kept up to date by the app (one fixed id, so synced devices
    /// share it). Read-only in the watchlist; portfolios are edited in the Portfolios panel.
    static let portfoliosID = UUID(uuidString: "0F0F0F0F-0000-4000-8000-00000000F0F0")!
    var isPortfolios: Bool { id == Self.portfoliosID }
}

struct MovingAverage: Codable, Identifiable, Hashable {
    /// SMMA is Wilder's smoothing (RMA).
    enum Kind: String, Codable, CaseIterable { case sma = "SMA", ema = "EMA", wma = "WMA", hma = "HMA", vwma = "VWMA", smma = "SMMA", dema = "DEMA", tema = "TEMA" }
    var id = UUID()
    var kind: Kind
    var length: Int
    var colorHex: String
    // Optional so settings saved before they existed still load (nil = close, no offset, 1.2 pt, solid).
    var source: PriceSource? = nil
    var offset: Int? = nil
    var width: Double? = nil
    var dashed: Bool? = nil

    var label: String { "\(kind.rawValue) \(length)" + ((source ?? .close) == .close ? "" : " \(source!.rawValue)") + (offset.map { $0 == 0 ? "" : " \($0 > 0 ? "+" : "")\($0)" } ?? "") }
}

/// Combines consecutive bars into groups of `size` (used to make 1h bars from 15m bars).
func aggregate(_ bars: [Bar], size: Int) -> [Bar] {
    guard size > 1 else { return bars }
    return RustCore.aggregate(bars, size: size) ?? bars
}

// MARK: - Drawings

struct ChartPoint: Codable, Hashable {
    var time: Date
    var price: Double
}

enum DrawingTool: String, Codable, CaseIterable, Identifiable {
    // Default favorites first, in favorites-bar order.
    case horizontalRay = "Horizontal ray"
    case trendLine = "Trend line"
    case parallelChannel = "Parallel channel"
    case priceRange = "Date & price range"
    case longPosition = "Long position"
    case shortPosition = "Short position"
    case fibRetracement = "Fib retracement"
    // Extras
    case horizontalLine = "Horizontal line"
    case verticalLine = "Vertical line"
    case ray = "Ray"
    case rectangle = "Rectangle"

    var id: String { rawValue }
    static let favorites: [DrawingTool] = [.horizontalRay, .trendLine, .parallelChannel, .priceRange,
                                           .longPosition, .shortPosition, .fibRetracement]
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
    /// Clicks needed to place the drawing.
    var clicks: Int {
        switch self {
        case .horizontalRay, .horizontalLine, .verticalLine: 1
        case .parallelChannel: 3
        default: 2
        }
    }
}

struct Drawing: Codable, Identifiable, Hashable {
    var id = UUID()
    var tool: DrawingTool
    var a: ChartPoint
    var b: ChartPoint
    var c: ChartPoint? = nil      // channel width point, or stop level for positions
    var colorHex = "#2962FF"
}

// MARK: - Symbols

/// Exchange-prefixed symbols ("NASDAQ:AAPL", "COINBASE:BTCUSD") -> what each data source expects.
enum SymbolMap {
    static let cryptoQuotes = ["USD", "USDT", "USDC", "EUR", "BTC"]

    /// A perpetual futures market: a ".P" suffix (HYPERLIQUID:HYPEUSD.P, OKX:BTCUSDT.P).
    static func isPerp(_ raw: String) -> Bool { RustCore.flag("isPerp", raw) ?? false }

    /// Exchange prefix, base and quote of a crypto symbol ("KRAKEN:KASUSD" -> KRAKEN, KAS, USD; "BTC-USD" -> "", BTC, USD).
    static func cryptoParts(_ raw: String) -> (String, String, String)? { RustCore.cryptoParts(raw) ?? nil }

    /// "BASE-QUOTE" (stablecoins shown as USD) if the symbol is crypto, else nil. Where it's fetched from is
    /// CryptoDirectory.resolve's job.
    static func cryptoProduct(_ raw: String) -> String? { RustCore.optString("cryptoProduct", raw) ?? nil }

    /// Yahoo ticker for a stock / ETF / index symbol.
    static func yahoo(_ raw: String) -> String { RustCore.string("yahoo", raw) ?? raw.uppercased() }

    /// Series that come from FRED (St. Louis Fed) rather than Yahoo. Daily, weekly or monthly only.
    static func fredSeries(_ raw: String) -> String? { RustCore.optString("fred", raw) ?? nil }

    /// CNBC symbol for government bond yields (real OHLC, unlike FRED's daily closes).
    static func cnbcSymbol(_ raw: String) -> String? { RustCore.optString("cnbc", raw) ?? nil }

    /// Deribit volatility index currency for DVOL symbols.
    static func dvolCurrency(_ raw: String) -> String? { RustCore.optString("dvol", raw) ?? nil }

    /// Symbols with no free data source yet (computed crypto market caps, China 10Y).
    static func unsupported(_ raw: String) -> Bool { RustCore.flag("unsupported", raw) ?? false }

    /// Short name for display.
    static func display(_ raw: String) -> String { RustCore.string("display", raw) ?? raw }
}

/// Elapsed calendar time between two bars, for the range tool: days only on daily and longer timeframes ("92d"),
/// the two largest units on intraday ones ("3d 4h", "4h 15m", "45m").
enum Elapsed {
    static func format(_ seconds: TimeInterval, intraday: Bool) -> String { RustCore.elapsed(seconds, intraday: intraday) ?? "" }
}
