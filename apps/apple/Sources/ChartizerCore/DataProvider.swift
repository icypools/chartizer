import Foundation

protocol DataProvider: Sendable {
    func bars(symbol: String, interval: Interval) async throws -> [Bar]
    func quotes(symbols: [String]) async throws -> [String: Quote]
    func events(symbol: String) async throws -> [ChartEvent]
}

extension DataProvider {
    func events(symbol: String) async throws -> [ChartEvent] { [] }
}

enum DataError: LocalizedError {
    case badResponse(String)
    var errorDescription: String? {
        switch self { case .badResponse(let s): return s }
    }
}

// MARK: - Yahoo Finance's dividends, earnings and splits (chartizer-data; its bars and quotes go through the router).

struct YahooProvider {
    /// Dividends (and earnings, where Yahoo includes them), oldest first: chartizer-data's yahoo_events.
    func events(symbol: String) async throws -> [ChartEvent] {
        Self.events(try await RustData.call("yahooEvents", ["symbol": symbol]))
    }

    /// The events of a data call's answer (`{"events": [[kind, time, value, estimate]]}`).
    static func events(_ r: [String: Any]) -> [ChartEvent] {
        ((r["events"] as? [[Any]]) ?? []).compactMap { a -> ChartEvent? in
            guard a.count == 4, let kind = a[0] as? String, let t = RustCore.num(a[1]) else { return nil }
            return ChartEvent(time: Date(timeIntervalSince1970: t), kind: kind == "dividend" ? .dividend : .earnings,
                              value: RustCore.num(a[2]), estimate: RustCore.num(a[3]))
        }
    }

    /// Share splits, oldest first, as (date, factor): 2 for a 2-for-1, 0.125 for a 1-for-8 reverse split. Yahoo also
    /// books some spinoffs as splits with an odd ratio (GE: 1281:1000 for GE HealthCare); they're returned too.
    /// chartizer-data's splits (one weekly chart with dividends and splits, kept 30 minutes).
    func splits(symbol: String) async throws -> [(date: Date, factor: Double, ratio: String)] {
        let r = try await RustData.call("splits", ["symbol": symbol])
        return ((r["splits"] as? [[Any]]) ?? []).compactMap { a -> (Date, Double, String)? in
            guard a.count == 3, let t = RustCore.num(a[0]), let f = RustCore.num(a[1]), let ratio = a[2] as? String else { return nil }
            return (Date(timeIntervalSince1970: t), f, ratio)
        }
    }
}

// MARK: - Router: crypto -> Coinbase/Kraken/Binance/OKX/Hyperliquid, everything else -> Yahoo.

/// Every series goes through this: drops non-finite bars, sorts and dedupes times (keeping the latest copy), turns
/// snapshot feeds into candles, repairs zero-volume bad prints and makes every candle hold its open and close
/// (the Rust core's bars.rs).
enum BarCleaner {
    static func clean(_ input: [Bar], despike: Bool, snapshots: Bool = false) -> [Bar] {
        RustCore.clean(input, despike: despike, snapshots: snapshots) ?? input
    }
}

struct RoutedProvider: DataProvider {
    /// Connected brokers first for what Yahoo would serve (the data check asks the free sources alone).
    var brokers = true

    /// Portfolios, formulas and plain symbols alike, routed by the core (router.rs).
    func bars(symbol: String, interval: Interval) async throws -> [Bar] {
        try await RustRoute.bars(symbol, interval, brokers: brokers)
    }

    func quotes(symbols: [String]) async throws -> [String: Quote] {
        await RustRoute.quotes(symbols, brokers: brokers)
    }

    /// The D / E markers of a symbol Yahoo serves: its dividends and earnings and SEC's earnings releases, from
    /// chartizer-data (events()).
    func events(symbol: String) async throws -> [ChartEvent] {
        guard !Portfolio.isPortfolio(symbol), Expr.parse(symbol) == nil, Self.yahooServed(symbol) else { return [] }
        return YahooProvider.events(try await RustData.call("events", ["symbol": symbol]))
    }

    /// Not a market cap, crypto, CNBC yield, FRED series, DVOL or a symbol with no free source.
    static func yahooServed(_ s: String) -> Bool {
        CapSeries.of(s) == nil && SymbolMap.cryptoProduct(s) == nil && SymbolMap.cnbcSymbol(s) == nil && SymbolMap.fredSeries(s) == nil
            && SymbolMap.dvolCurrency(s) == nil && !SymbolMap.unsupported(s)
    }
}


// MARK: - The core's routing of plain symbols

/// RoutedProvider's leaves routed by the core (chartizer_data::router): it is handed the feed picks and the ETH setting
/// from prefs.json, and gives back, with the data, the names and currencies Yahoo answered and where each crypto chart's
/// bars came from, noted here as the Swift providers noted them.
enum RustRoute {
    static func args(brokers: Bool) -> [String: Any] {
        if brokers { BrokerHub.shared.prepare() }
        FREDKey.ensureLoaded()
        let prefs: [String: Any] = ["crypto.feeds": LocalPrefs.shared.stringMap("crypto.feeds"),
                                    "index.feeds": LocalPrefs.shared.stringMap("index.feeds")]
        return ["brokers": brokers, "prefs": prefs, "eth": LocalPrefs.shared.bool("chart.eth"), "tz": TimeZone.current.identifier]
    }

    /// The currencies SymbolNames knows for the holdings of the portfolios among `symbols` (what the Swift engine read).
    static func currencies(_ symbols: [String]) -> [String: String] {
        var out: [String: String] = [:]
        for s in symbols where Portfolio.isPortfolio(s) {
            for h in PortfolioBook.shared.portfolio(s)?.holdings ?? [] {
                if let c = SymbolNames.shared.currency(h.symbol) { out[h.symbol] = c }
            }
        }
        return out
    }

    static func apply(_ r: [String: Any], brokers: Bool) {
        let n = r["notes"] as? [String: Any] ?? [:]
        for (s, c) in (n["currencies"] as? [String: String]) ?? [:] { SymbolNames.shared.noteCurrency(s, c) }
        for (s, a) in (n["names"] as? [String: [Any]]) ?? [:] where a.count == 3 {
            SymbolNames.shared.note(s, name: a[0] as? String, exchange: a[1] as? String)
            SymbolNames.shared.noteCurrency(s, a[2] as? String)
        }
        for (s, i) in (n["crypto"] as? [String: [String: Any]]) ?? [:] {
            CryptoSources.shared.record(s, sources: (i["sources"] as? [String]) ?? [], seams: (i["seams"] as? [[String: Any]]) ?? [],
                                        note: i["note"] as? String)
        }
        if brokers { BrokerHub.shared.applyState(r) }
    }

    static func bars(_ symbol: String, _ interval: Interval, brokers: Bool) async throws -> [Bar] {
        var a = args(brokers: brokers)
        a["symbol"] = symbol
        a["interval"] = interval.rawValue
        a["currencies"] = currencies([symbol])
        guard let r = await RustData.reply("routeBars", a) else { throw DataError.badResponse("Unexpected response") }
        apply(r, brokers: brokers)
        if let e = (r["failed"] ?? r["error"]) as? String { throw DataError.badResponse(e) }
        guard let b = RustCore.bars(r["bars"]) else { throw DataError.badResponse("Unexpected response") }
        return b
    }

    /// Fetches what a chart asked for beside its bars (its "extrasRequest" answer); the ticket it takes them with.
    static func extras(_ request: [String: Any], symbol: String) async -> Int? {
        var a = args(brokers: true)
        a["request"] = request
        a["currencies"] = currencies([symbol])
        guard let r = await RustData.reply("fetchExtras", a) else { return nil }
        apply(r, brokers: true)
        return (r["ticket"] as? NSNumber)?.intValue
    }

    static func quotes(_ symbols: [String], brokers: Bool) async -> [String: Quote] {
        guard !symbols.isEmpty else { return [:] }
        var a = args(brokers: brokers)
        a["symbols"] = symbols
        a["currencies"] = currencies(symbols)
        guard let r = await RustData.reply("routeQuotes", a) else { return [:] }
        apply(r, brokers: brokers)
        return quotes(r["quotes"])
    }

    /// Quotes as the core answers them, by symbol.
    static func quotes(_ v: Any?) -> [String: Quote] {
        var out: [String: Quote] = [:]
        for (s, o) in (v as? [String: [String: Any]]) ?? [:] {
            guard let price = RustCore.num(o["price"]), let prev = RustCore.num(o["prev"]) else { continue }
            var q = Quote(price: price, previousClose: prev)
            q.ext = RustCore.num(o["ext"])
            q.extLabel = o["extLabel"] as? String
            q.time = RustCore.num(o["time"]); q.extTime = RustCore.num(o["extTime"]); q.session = o["session"] as? String
            out[s] = q
        }
        return out
    }
}
