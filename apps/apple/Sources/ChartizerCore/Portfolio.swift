import Foundation

// Portfolios as symbols. A portfolio is a starting composition (holdings with weights, long or short) bought at a
// start date with a starting value; "PF:NAME" charts what it's worth from then on, like any other symbol (chart,
// watchlist, compare, indicators, grid panes, MCP). "PFGEO:NAME" is the weighted geometric-mean index of the same
// holdings, the usual approximation, to compare against.
//
// Value model (true buy-and-hold): on the first bar, at its open, each holding gets weight × value of shares; the
// weights then drift with prices. A short's proceeds are held as cash: value = cash + Σ long shares × price − Σ short
// shares × price, so a short gains what its price loses. Unallocated weight is cash too (no interest). Rebalancing
// (monthly, quarterly, yearly) resets the shares to the target weights at the open of the period's first bar.
// Dividends, when on, are paid into cash on the ex-date (owed by shorts). Holdings in another currency are converted at
// the FX rate of each bar. Markets with different calendars (crypto every day, stocks on weekdays) are forward-filled:
// a holding without a bar keeps its last close.
//
// Candles: open and close are exact; high and low are bounds (every long at its high and every short at its low at
// once, and the reverse), so they can overstate the bar's range.

struct Holding: Codable, Hashable, Identifiable {
    var id = UUID()
    var symbol: String
    /// Percent of the starting value (positive; `short` says which side).
    var weight: Double
    var short = false
    /// Currency it trades in, when not the portfolio's base currency ("EUR", "JPY"); nil = base.
    var currency: String? = nil
    var sign: Double { short ? -1 : 1 }
}

enum Rebalance: String, Codable, CaseIterable, Identifiable {
    case never, monthly, quarterly, yearly
    var id: String { rawValue }
    var title: String { rawValue.capitalized }
}

struct Portfolio: Codable, Hashable, Identifiable {
    var id = UUID()
    var name: String
    var holdings: [Holding] = []
    var start: Date = Calendar(identifier: .gregorian).date(byAdding: .year, value: -1, to: Date()) ?? Date()
    var startValue: Double = Defaults.portfolioStartValue
    var rebalance: Rebalance = .never
    var dividends = false
    var base = "USD"

    static let prefix = "PF:", geoPrefix = "PFGEO:"
    /// The symbol it's charted as: letters, digits and _ only (a "-" would read as a formula).
    static func symbolName(_ name: String) -> String { PortfolioEditor.symbolName(name) }
    var symbol: String { Self.prefix + Self.symbolName(name) }
    var geoSymbol: String { Self.geoPrefix + Self.symbolName(name) }

    static func isPortfolio(_ s: String) -> Bool { s.uppercased().hasPrefix(prefix) || s.uppercased().hasPrefix(geoPrefix) }

    var longWeight: Double { PortfolioEditor.info(self).long }
    var shortWeight: Double { PortfolioEditor.info(self).short }
    /// Cash at the start, in percent: what longs don't use plus what shorts bring in.
    var cashWeight: Double { PortfolioEditor.info(self).cash }

    /// Problems that keep it from being charted.
    var problems: [String] { PortfolioEditor.info(self).problems }
}

/// The portfolios, readable from data loading (off the main actor) by symbol. Store keeps it current.
final class PortfolioBook: @unchecked Sendable {
    static let shared = PortfolioBook()
    private let lock = NSLock()
    private var byName: [String: Portfolio] = [:]
    private init() { set(PortfoliosFile.load()) }

    func set(_ ps: [Portfolio]) {
        lock.withLock { byName = Dictionary(ps.map { (Portfolio.symbolName($0.name), $0) }, uniquingKeysWith: { a, _ in a }) }
        // The core's book, which "PF:" symbols are charted from (router.rs).
        if let t = PortfoliosFile.text(ps) { _ = RustCore.call("portfoliosSet", ["text": t]) }
    }
    /// The portfolio behind "PF:NAME" or "PFGEO:NAME".
    func portfolio(_ symbol: String) -> Portfolio? {
        PortfolioEditor.bookName(symbol).flatMap { n in lock.withLock { byName[n] } }
    }
    /// The latest series the core's router computed for a portfolio (the panel's composition, MCP).
    func result(_ id: UUID) -> PortfolioResult? {
        let r: [String: Any]? = RustCore.call("portfolioResult", ["id": id.uuidString])?["r"] as? [String: Any]
        return r.flatMap { (v: [String: Any]) -> PortfolioResult? in RustCore.result(v) }
    }
}

struct PortfolioResult: Sendable {
    var bars: [Bar] = []            // value; volume = gross dollar volume of the holdings
    var geometric: [Bar] = []       // the geometric-mean index
    /// Each holding's weight (signed, of the value) at each bar's close.
    var weights: [[Double]] = []
    /// Each holding's profit or loss since the start, in the base currency, at the last bar.
    var pnl: [Double] = []
    var cash: Double = 0
    var startedAt: Date?
    var rebalances: [Date] = []
    var interval: Interval = .d1
    /// Shares held after the last bar, and each holding's FX rate then (1 in the base currency).
    var shares: [Double] = []
    var fxRates: [Double] = []
    /// The holdings after each bar.
    var states: [PortfolioEngine.State] = []
}

enum PortfolioEngine {
    /// What the engine reads, per holding (in `p.holdings` order).
    struct Input {
        var bars: [[Bar]]
        var fx: [[Bar]?]                      // per holding, nil = base currency
        var dividends: [[ChartEvent]]
    }

    /// Bars matched by date on daily and longer charts (markets close at different clock times), by time intraday.
    static func bucket(_ t: Date, _ iv: Interval) -> Date { ExpressionProvider.bucket(t, iv) }

    /// Where the holdings stand after a bar: what an intraday series starts from, so it continues the daily one.
    struct State: Sendable { var shares: [Double]; var cash: Double; var paid: [Double]; var geoBase: [Double]; var period: Int }

    /// The series from the holdings' bars (portfolio.rs). `daily`: the daily series an intraday one continues from
    /// (where it stood the day before its first bar), so every timeframe shows the same value.
    static func build(_ p: Portfolio, _ input: Input, interval: Interval, daily: PortfolioResult? = nil) -> PortfolioResult {
        RustCore.portfolio(p, input, interval: interval, daily: daily) ?? PortfolioResult(interval: interval)
    }

    /// Weekly and longer: the daily series resampled, each period's weights those after its last day.
    static func longer(_ daily: PortfolioResult, interval: Interval) -> PortfolioResult {
        RustCore.longer(daily, interval: interval) ?? daily
    }
}

/// portfolios.json, next to the watchlists; synced through iCloud like them.
/// The file's model is portfolios.rs in the Rust core: it reads the file as Swift's decoder did and writes the text.
enum PortfoliosFile {
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("portfolios.json") }
    static func load() -> [Portfolio] { UserFile.read(url).map(decode) ?? [] }

    /// The portfolios in a file's contents (none when it can't be read).
    static func decode(_ d: Data) -> [Portfolio] {
        guard let t = RustCore.call("portfoliosLoad", ["text": String(decoding: d, as: UTF8.self)])?["text"] as? String else { return [] }
        let dec = JSONDecoder(); dec.dateDecodingStrategy = .iso8601
        return (try? dec.decode([Portfolio].self, from: Data(t.utf8))) ?? []
    }

    static func text(_ p: [Portfolio]) -> String? {
        let enc = JSONEncoder(); enc.dateEncodingStrategy = .iso8601
        guard let d = try? enc.encode(p) else { return nil }
        return RustCore.call("portfoliosText", ["list": String(decoding: d, as: UTF8.self)])?["text"] as? String
    }

    static func save(_ p: [Portfolio]) {
        guard let t = text(p) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: url)
    }

    /// A unique name ("Portfolio", "Portfolio 2"…), or with `copyOf` a copy's ("NAME copy", "NAME copy 2"…).
    static func name(_ base: String, copyOf: String? = nil, among p: [Portfolio]) -> String {
        RustCore.call("portfolioName", ["names": p.map(\.name), "base": base, "copyOf": copyOf ?? NSNull()])?["r"] as? String ?? base
    }
}

extension Store {
    func portfolio(_ symbolOrName: String) -> Portfolio? {
        PortfolioEditor.find(symbolOrName, in: portfolios).map { portfolios[$0] }
    }

    /// A unique name: "Portfolio", "Portfolio 2"…
    func newPortfolioName(_ base: String = W("portfolio")) -> String { PortfoliosFile.name(base, among: portfolios) }

    /// After portfolios change: the book that data loading reads, cached bars, and a renamed portfolio's symbol wherever
    /// it's in use.
    func portfoliosChanged(from old: [Portfolio]) {
        PortfolioBook.shared.set(portfolios)
        var touched = false
        for o in old {
            let n = portfolios.first { $0.id == o.id }
            guard n != o else { continue }
            for s in [o.symbol, o.geoSymbol] + (n.map { [$0.symbol, $0.geoSymbol] } ?? []) { BarCache.shared.remove(symbol: s) }
            if let n, n.symbol != o.symbol {
                // Renamed: follow it on the chart, in compares and in watchlists.
                if selectedSymbol == o.symbol { selectedSymbol = n.symbol }
                compareSymbols = compareSymbols.map { $0 == o.symbol ? n.symbol : $0 == o.geoSymbol ? n.geoSymbol : $0 }
                for i in watchlists.indices where watchlists[i].symbols.contains(o.symbol) {
                    watchlists[i].symbols = watchlists[i].symbols.map { $0 == o.symbol ? n.symbol : $0 }
                }
            }
            touched = true
        }
        syncPortfoliosList()
        if touched || portfolios.count != old.count { Task { await reloadAll() } }
    }

    /// Keeps the "Portfolios" watchlist equal to the saved portfolios: there once one exists, gone when none is left.
    func syncPortfoliosList() { applyListEdit(["op": "syncPortfolios", "symbols": portfolios.map(\.symbol)]) }
}

/// Currencies a portfolio can be based in, and the minor units some exchanges quote in.
enum Currencies {
    static let common = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "NZD", "HKD", "SGD", "CNY", "SEK", "NOK", "DKK",
                         "KRW", "INR", "TWD", "BRL", "MXN", "ZAR", "ILS", "PLN", "TRY"]
    static func name(_ code: String) -> String { Locale.current.localizedString(forCurrencyCode: code) ?? code }
    /// A quote currency as a major currency and the factor from the quoted unit: GBp (pence) → GBP × 0.01.
    static func major(_ raw: String) -> (String, Double) { RustCore.currencyMajor(raw) ?? (raw.uppercased(), 1) }
}

/// The portfolio editor's logic (PortfolioView) and the lookups by symbol (PortfolioBook, Store.portfolio): the Rust
/// core's (portfolio.rs, swift_files.rs).
enum PortfolioEditor {
    /// One holding's figures in the "Now" section: weight at the start, weight now, P&L since the start.
    struct Row: Equatable { var start: String; var now: String; var pnl: String; var up: Bool }

    struct Info {
        var problems: [String] = []
        var summary = ""
        var overLong = false
        var long = 0.0, short = 0.0, cash = 100.0, newWeight = 1.0
    }

    static func args(_ p: Portfolio) -> [String: Any] {
        let holdings: [[String: Any]] = p.holdings.map { h in
            ["symbol": h.symbol, "weight": RustCore.hex(h.weight), "short": h.short, "currency": h.currency ?? NSNull()]
        }
        return ["id": p.id.uuidString, "name": p.name, "startValue": RustCore.hex(p.startValue), "base": p.base, "holdings": holdings]
    }

    /// Problems (with a clash of names among `all`), the weights and their summary.
    static func info(_ p: Portfolio) -> Info {
        guard let r = RustCore.call("pfEditor", ["portfolio": args(p)]) else { return Info() }
        var i = Info()
        i.problems = r["problems"] as? [String] ?? []
        i.summary = r["summary"] as? String ?? ""
        i.overLong = r["overLong"] as? Bool ?? false
        i.long = RustCore.num(r["long"]) ?? 0
        i.short = RustCore.num(r["short"]) ?? 0
        i.cash = RustCore.num(r["cash"]) ?? 100
        i.newWeight = RustCore.num(r["newWeight"]) ?? 1
        return i
    }

    /// What keeps the draft from being charted, with a clash of names among the saved portfolios. Names compare here:
    /// Swift's == treats canonically equivalent text as equal ("é" written either way).
    static func problems(_ p: Portfolio, among all: [Portfolio]) -> [String] {
        var out = info(p).problems
        let sym = p.symbol
        if all.contains(where: { $0.id != p.id && $0.symbol == sym }) { out.append("Another portfolio already has this name.") }
        return out
    }

    /// "Long 60 % · Short 0 % · Cash 40 %", and whether longs pass 100 %.
    static func weightSummary(_ p: Portfolio) -> (text: String, overLong: Bool) {
        let i = info(p)
        return (i.summary, i.overLong)
    }

    /// The weight a new holding starts with: what longs leave, at least 1 %.
    static func newHoldingWeight(_ p: Portfolio) -> Double { info(p).newWeight }

    /// Tidied as Save does: base upper-case (USD when empty), symbols trimmed and upper-cased, an empty currency none.
    static func normalized(_ p: Portfolio) -> Portfolio {
        guard let r = RustCore.call("pfNormalize", ["portfolio": args(p)]), let hs = r["holdings"] as? [[String: Any]],
              hs.count == p.holdings.count else { return p }
        var d = p
        d.base = r["base"] as? String ?? p.base
        for k in d.holdings.indices {
            d.holdings[k].symbol = hs[k]["symbol"] as? String ?? ""
            d.holdings[k].currency = hs[k]["currency"] as? String
        }
        return d
    }

    /// Symbols as their quotes are asked for ("" when blank).
    static func lookupSymbols(_ s: [String]) -> [String] { RustCore.call("pfLookup", ["symbols": s])?["symbols"] as? [String] ?? s }
    static func lookupSymbol(_ s: String) -> String { lookupSymbols([s]).first ?? s }

    /// The holdings' symbols to look currencies up for, in order (blank ones left out).
    static func symbols(_ p: Portfolio) -> [String] { lookupSymbols(p.holdings.map(\.symbol)).filter { !$0.isEmpty } }

    static func rows(_ p: Portfolio, weightsNow: [Double], pnl: [Double]) -> [Row] {
        let a: [String: Any] = ["portfolio": args(p), "weightsNow": weightsNow.map(RustCore.hex), "pnl": pnl.map(RustCore.hex)]
        let rows = RustCore.call("pfRows", a)?["rows"] as? [[String: Any]] ?? []
        return rows.map { r in
            Row(start: r["start"] as? String ?? "", now: r["now"] as? String ?? "", pnl: r["pnl"] as? String ?? "", up: r["up"] as? Bool ?? true)
        }
    }

    /// "Bought On" as the date picker shows it: the calendar day the start names (the core's `start_day`: a start at
    /// midnight UTC is that day wherever this device is), at this device's midnight.
    static func startDate(_ start: Date) -> Date {
        guard let day = RustCore.call("pfStartDay", ["start": start.timeIntervalSince1970])?["day"] as? String else { return start }
        let p = day.split(separator: "-").compactMap { Int($0) }
        guard p.count == 3 else { return start }
        return Calendar.current.date(from: DateComponents(year: p[0], month: p[1], day: p[2])) ?? start
    }

    /// The start saved for a day picked here: that calendar day's midnight UTC (as AI control and every shell save it).
    static func start(picked d: Date) -> Date {
        let c = Calendar.current.dateComponents([.year, .month, .day], from: d)
        let day = String(format: "%04d-%02d-%02d", c.year ?? 1970, c.month ?? 1, c.day ?? 1)
        guard let t = RustCore.call("pfStartDay", ["day": day])?["start"] as? Double else { return d }
        return Date(timeIntervalSince1970: t)
    }

    /// "12345.67 (+23.46 %)": the value now and the return since the start.
    static func valueLine(_ v: Double, start: Double) -> String {
        RustCore.call("pfValue", ["value": RustCore.hex(v), "start": RustCore.hex(start)])?["text"] as? String ?? ""
    }

    /// Return since the start, in percent.
    static func gain(_ v: Double?, start: Double) -> Double? {
        guard let v else { return nil }
        return RustCore.num(RustCore.call("pfValue", ["value": RustCore.hex(v), "start": RustCore.hex(start)])?["gain"])
    }

    /// The name key behind "PF:NAME" or "PFGEO:NAME" (PortfolioBook).
    static func bookName(_ symbol: String) -> String? { RustCore.call("pfBook", ["symbol": symbol])?["name"] as? String }

    /// By chart symbol, name or id (Store.portfolio).
    /// The comparison stays here for Swift's canonical string equality.
    static func find(_ symbolOrName: String, in ps: [Portfolio]) -> Int? {
        let u = symbolOrName.uppercased(), n = Portfolio.symbolName(symbolOrName)
        return ps.firstIndex { p in
            let k = Portfolio.symbolName(p.name)
            return Portfolio.prefix + k == u || Portfolio.geoPrefix + k == u || k == n || p.id.uuidString == u
        }
    }

    /// The symbol a name charts as (memoized: lists and lookups ask for it often).
    static func symbolName(_ name: String) -> String {
        if let s = names.withLock({ $0[name] }) { return s }
        let s = RustCore.call("pfSymbolName", ["name": name])?["r"] as? String ?? ""
        names.withLock { if $0.count > 2000 { $0.removeAll() }; $0[name] = s }
        return s
    }
    private static let names = Locked<[String: String]>([:])
}

/// A value behind a lock.
final class Locked<T>: @unchecked Sendable {
    private var value: T
    private let lock = NSLock()
    init(_ v: T) { value = v }
    func withLock<R>(_ f: (inout T) -> R) -> R { lock.lock(); defer { lock.unlock() }; return f(&value) }
}
