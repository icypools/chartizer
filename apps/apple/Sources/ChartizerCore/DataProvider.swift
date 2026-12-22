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

}

// MARK: - Router: crypto -> Coinbase/Kraken/Binance/OKX/Hyperliquid, everything else -> Yahoo.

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
        return YahooProvider.events(try await RustData.call("events", ["symbol": symbol]))
    }

}


// MARK: - The core's routing of plain symbols

/// The routed calls (chartizer_data::router): brokers first or not, the ETH setting, this device's zone.
enum RustRoute {
    static func args(brokers: Bool) -> [String: Any] {
        if brokers { BrokerHub.shared.prepare() }
        FREDKey.ensureLoaded()
        return ["brokers": brokers, "eth": LocalPrefs.shared.bool("chart.eth"), "tz": TimeZone.current.identifier]
    }

    /// After any routed call: names and currencies its answer may have brought, and the broker hub's state.
    static func apply(_ r: [String: Any], brokers: Bool) {
        SymbolInfo.forget()
        if brokers { BrokerHub.shared.applyState(r) }
    }

    static func bars(_ symbol: String, _ interval: Interval, brokers: Bool) async throws -> [Bar] {
        var a = args(brokers: brokers)
        a["symbol"] = symbol
        a["interval"] = interval.rawValue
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
        guard let r = await RustData.reply("fetchExtras", a) else { return nil }
        apply(r, brokers: true)
        return (r["ticket"] as? NSNumber)?.intValue
    }

    static func quotes(_ symbols: [String], brokers: Bool) async -> [String: Quote] {
        guard !symbols.isEmpty else { return [:] }
        var a = args(brokers: brokers)
        a["symbols"] = symbols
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
