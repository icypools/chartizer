import XCTest
@testable import Chartizer

/// The feeds that run on chartizer-data (RustData.swift, core/chartizer-ffi/src/swift_data.rs). Their parsing is
/// checked against the Swift answers recorded before the Swift copies went, in the Rust tests
/// (core/chartizer-data/tests: fred, …); here, with `CHARTIZER_LIVE=1`, each feed through the core's router and the
/// app's URLSession transport.
final class RustDataTests: XCTestCase {
    private var live: Bool { ProcessInfo.processInfo.environment["CHARTIZER_LIVE"] == "1" }

    /// FRED, CNBC yields, Deribit DVOL and crypto market caps through the core's router, as the app asks for them.
    func testLiveFeedsThroughRouter() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1 (with CHARTIZER_CACHE_DIR set: the market caps are cached on disk)")
        let r = RoutedProvider(brokers: false)
        let fred = try await r.bars(symbol: "FRED:DGS10", interval: .d1)
        XCTAssertGreaterThan(fred.count, 10_000)
        let fredW = try await r.bars(symbol: "FRED:DGS10", interval: .w1)
        XCTAssertLessThan(fredW.count, fred.count)
        let cnbc = try await r.bars(symbol: "US10Y", interval: .d1)
        XCTAssertGreaterThan(cnbc.count, 5000)
        let dvol = try await r.bars(symbol: "DVOL", interval: .d1)
        XCTAssertGreaterThan(dvol.count, 1000)
        let ethDvol = try await r.bars(symbol: "ETHDVOL", interval: .m15)
        XCTAssertGreaterThan(ethDvol.count, 100)
        let total = try await r.bars(symbol: "CRYPTOCAP:TOTAL", interval: .d1)
        XCTAssertGreaterThan(total.count, 4000)
        let btcD = try await r.bars(symbol: "BTC.D", interval: .m15)
        XCTAssertGreaterThan(btcD.count, 1000)
        let q = try await r.quotes(symbols: ["FRED:DGS10", "US10Y", "DERIBIT:DVOL", "USDT.D"])
        XCTAssertEqual(q["FRED:DGS10"]?.price, fred.last?.close)
        XCTAssertNotNil(q["US10Y"])
        XCTAssertGreaterThan(q["DERIBIT:DVOL"]?.price ?? 0, 0)
        XCTAssertGreaterThan(q["USDT.D"]?.price ?? 0, 1)
    }
}

extension RustDataTests {
    func testLiveHyperliquid() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1 (with CHARTIZER_CACHE_DIR set: the market lists are cached on disk)")
        let r = RoutedProvider(brokers: false)
        let b = try await r.bars(symbol: "HYPERLIQUID:BTCUSD.P", interval: .h1)
        XCTAssertGreaterThan(b.count, 4000)
        let q = try await r.quotes(symbols: ["HYPERLIQUID:BTCUSD.P", "HYPERLIQUID:HYPEUSDC", "HYPERLIQUID:XYZ100USD.P"])
        XCTAssertEqual(q.count, 3)
        let p = try XCTUnwrap(CryptoDirectory.shared.resolve("HYPERLIQUID:BTCUSD.P"))
        let stats = await MultiCryptoProvider().perpStats(p)
        let st = try XCTUnwrap(stats)
        XCTAssertGreaterThan(st["open_interest_usd"] as? Double ?? 0, 1e6)
    }

    func testLiveYahooThroughRust() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1")
        let r = RoutedProvider(brokers: false)
        let d = try await r.bars(symbol: "AAPL", interval: .d1)
        XCTAssertGreaterThan(d.count, 5000)
        let m = try await r.bars(symbol: "EURUSD", interval: .m15)
        XCTAssertGreaterThan(m.count, 1000)
        do { _ = try await r.bars(symbol: "NOPE_NOT_A_TICKER", interval: .d1); XCTFail("no error") } catch {}
        let ev = try await r.events(symbol: "AAPL")
        XCTAssertTrue(ev.contains { $0.kind == .dividend } && ev.contains { $0.kind == .earnings })
        let q = try await r.quotes(symbols: ["AAPL", "^GSPC", "EURUSD"])
        XCTAssertEqual(q.count, 3)
        XCTAssertGreaterThan(q["AAPL"]?.price ?? 0, 1)
        let sp = try await YahooProvider().splits(symbol: "AAPL")
        XCTAssertTrue(sp.contains { $0.ratio == "4:1" })
    }

    func testLiveCryptoExchangesThroughRust() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1")
        let dir = CryptoDirectory.shared
        await dir.ensureLoaded()
        XCTAssertTrue(dir.isLoaded)
        XCTAssertEqual(dir.resolve("KRAKEN:BTCUSD")?.ws, "BTC/USD")
        XCTAssertEqual(dir.resolve("BINANCE:BTCUSDT")?.ws, "btcusdt")
        XCTAssertTrue(dir.feeds(for: "CRYPTO:BTCUSD").contains { $0.venue == .okx && $0.perp })
        XCTAssertGreaterThan(dir.search("ETH").count, 3)
        let m = RoutedProvider(brokers: false)
        let d = try await m.bars(symbol: "CRYPTO:BTCUSD", interval: .d1)
        XCTAssertGreaterThan(d.count, 3000)      // Coinbase daily history since 2015
        XCTAssertNotNil(CryptoSources.shared.info("CRYPTO:BTCUSD"))
        for (s, iv) in [("KRAKEN:ETHUSD", Interval.h1), ("BINANCE:SOLUSDT", .m15), ("OKX:BTCUSDT.P", .h4), ("COINBASE:ETHUSD", .m5)] {
            let b = try await m.bars(symbol: s, interval: iv)
            XCTAssertGreaterThan(b.count, 100, s)
        }
        let q = try await m.quotes(symbols: ["CRYPTO:BTCUSD", "KRAKEN:ETHUSD", "BINANCE:SOLUSDT", "OKX:BTCUSDT.P"])
        XCTAssertEqual(q.count, 4)
        let p = try XCTUnwrap(dir.resolve("OKX:BTCUSDT.P"))
        let st = await MultiCryptoProvider().perpStats(p)
        XCTAssertEqual(st?["funding_period"] as? String, "8h")
    }

    /// Yahoo's crumb session through URLSession's jar (net::send_in's session header), SEC filings, Deribit and a
    /// futures contract, all fetched by chartizer-data.
    func testLiveSessionFetchesThroughRust() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1")
        let f = try await FinancialsProvider.shared.load("AAPL")
        XCTAssertGreaterThan(f.marketCap ?? 0, 1e11)
        XCTAssertFalse(f.quarterly.isEmpty)
        XCTAssertTrue(f.fromSEC)
        let c = try await OptionsProvider.chain("AAPL", expiry: nil)
        XCTAssertFalse(try XCTUnwrap(c).calls.isEmpty)
        let d = try await OptionsProvider.chain("COINBASE:BTCUSD", expiry: nil)
        XCTAssertFalse(try XCTUnwrap(d).calls.isEmpty)
        guard case .futures(let spot, _, _, let multiplier) = try await OptionsProvider.load("CL1!", expiry: nil) else { return XCTFail("a future") }
        XCTAssertGreaterThan(spot, 1)
        XCTAssertEqual(multiplier, 1000)
        let spec = try XCTUnwrap(CurveSpec.of("CL1!"))
        let curve = await CurveProvider.shared.load(spec)
        XCTAssertGreaterThan(curve.count, 6)
        let hits = await searchSymbols("apple")
        XCTAssertTrue(hits.contains { $0.symbol == "AAPL" })
        XCTAssertNotNil(searchContinuousCandidate("HE1!"))     // lean hogs: not built in, so Yahoo's chart is asked
        let fut = await searchSymbols("HE1!")
        XCTAssertEqual(fut.first?.symbol, "HE1!")
    }

    /// The core's routing, live: bars on four timeframes and quotes for every kind of source (stocks, FX, futures with
    /// the WTI fix, CNBC and FRED yields, DVOL, market caps and dominance, crypto on several exchanges, an index name, an
    /// unknown symbol), formulas and portfolios, with the names, currencies and crypto sources noted.
    func testLiveRouting() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1")
        BrokerSecrets.store = MemorySecretStore()
        let p = RoutedProvider()
        let syms = ["AAPL", "SPY", "FX:EURUSD", "CL1!", "ES1!", "GC1!", "US10Y", "DE10Y", "FRED:DGS10", "DVOL", "CRYPTOCAP:TOTAL",
                    "BTC.D", "USDT.D", "COINBASE:BTC-USD", "BINANCE:ETHUSDT", "KRAKEN:XBTUSD", "NAS100", "ZZZZQQX",
                    "AAPL/COST", "(NVDA+AMD)/2", "SPY/FX:EURUSD", "COINBASE:BTC-USD/SPY", "US10Y-DE10Y", "AAPL/ZZZZQQX",
                    "PF:TESTMIX", "PFGEO:TESTMIX", "PF:TESTGBP", "PF:TESTBAD", "PF:NOSUCH"]
        let start = Date(timeIntervalSince1970: 1717372800)   // 2024-06-03
        let book = [
            Portfolio(name: "TESTMIX", holdings: [Holding(symbol: "AAPL", weight: 40), Holding(symbol: "7203.T", weight: 20),
                                                  Holding(symbol: "COINBASE:BTC-USD", weight: 20), Holding(symbol: "SPY", weight: 10, short: true)],
                      start: start, rebalance: .monthly, dividends: true),
            Portfolio(name: "TESTGBP", holdings: [Holding(symbol: "VOD.L", weight: 50), Holding(symbol: "AAPL", weight: 50)],
                      start: start, rebalance: .quarterly, base: "GBP"),
            Portfolio(name: "TESTBAD", holdings: [Holding(symbol: "AAPL", weight: 50), Holding(symbol: "ZZZZQQX", weight: 50)], start: start),
        ]
        PortfolioBook.shared.set(book)
        defer { PortfolioBook.shared.set([]) }
        let ivs: [Interval] = [.d1, .w1, .h1, .m5]
        let formulas = syms.filter { Expr.parse($0) != nil || Portfolio.isPortfolio($0) }
        func run() async -> [String: Any] {
            var o: [String: Any] = [:]
            // Daily formulas match their tickers by date in the device's zone: once more in Tokyo.
            let zone = NSTimeZone.default
            NSTimeZone.default = TimeZone(identifier: "Asia/Tokyo")!
            for s in formulas {
                for iv in [Interval.d1, .w1] {
                    do { o["tokyo \(s) \(iv.rawValue)"] = BrokerRecordTests.enc(try await p.bars(symbol: s, interval: iv)) }
                    catch { o["tokyo \(s) \(iv.rawValue)"] = "error: \(error.localizedDescription)" }
                }
            }
            NSTimeZone.default = zone
            for s in syms {
                for iv in ivs {
                    do { o["bars \(s) \(iv.rawValue)"] = BrokerRecordTests.enc(try await p.bars(symbol: s, interval: iv)) }
                    catch { o["bars \(s) \(iv.rawValue)"] = "error: \(error.localizedDescription)" }
                }
            }
            o["quotes"] = BrokerRecordTests.enc((try? await p.quotes(symbols: syms)) ?? [:])
            for p in book {
                let r = PortfolioBook.shared.result(p.id)
                o["result \(p.name)"] = r.map { (x: PortfolioResult) -> [String: Any] in
                    ["bars": BrokerRecordTests.enc(x.bars), "shares": x.shares, "cash": x.cash, "fx": x.fxRates, "pnl": x.pnl] } ?? "-"
            }
            for s in syms where Expr.parse(s) == nil && !Portfolio.isPortfolio(s) {
                o["currency \(s)"] = SymbolNames.shared.currency(s) ?? "-"
                o["crypto \(s)"] = CryptoSources.shared.info(s) ?? "-"
            }
            return o
        }
        let new = await run()
        // The portfolios built, the bad one failed with its holding named.
        for k in ["bars PF:TESTMIX D", "bars PFGEO:TESTMIX 1h", "bars PF:TESTGBP W", "result TESTMIX", "result TESTGBP"] {
            XCTAssertFalse(new[k] is String, "\(k): \(new[k] ?? "nil")")
        }
        XCTAssertTrue((new["bars PF:TESTBAD D"] as? String)?.contains("ZZZZQQX in TESTBAD") == true, "\(new["bars PF:TESTBAD D"] ?? "nil")")
        XCTAssertEqual(new["bars PF:NOSUCH D"] as? String, "error: No portfolio called NOSUCH")
        XCTAssertNotNil((new["quotes"] as? [String: Any])?["PF:TESTMIX"], "the portfolio's quote")
        let bars = new.filter { $0.key.hasPrefix("bars") && !($0.value is String) }.count
        XCTAssertGreaterThan(bars, 50, "most series loaded")
    }

    /// The router's WTI roll fix: the May 2020 contract's -37 settlement on Apr 20, 2020 takes the second month's
    /// (EIA's table), so the continuous daily chart stays positive.
    func testLiveWTIFix() async throws {
        try XCTSkipUnless(live, "CHARTIZER_LIVE=1")
        let b = try await RoutedProvider(brokers: false).bars(symbol: "CL1!", interval: .d1)
        let day = try XCTUnwrap(b.first { abs($0.time.timeIntervalSince1970 - 1587355200) < 86_400 })
        XCTAssertGreaterThan(day.close, 0)
    }

    /// Bitcoin's trades arrive through the app's websockets: several prices within seconds, and the size traded grows.
    @MainActor func testLiveStream() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["CHARTIZER_LIVE"] == "1")
        let s = "COINBASE:BTCUSD"
        var prices: Set<Double> = [], traded = 0.0
        LiveStream.show([s], charts: [s], active: true, visible: true) { a in
            if let q = a.quotes[s] { prices.insert(q.price) }
            traded = max(traded, a.charts[s] ?? 0)
        }
        for _ in 0..<40 where prices.count < 3 || traded == 0 { try await Task.sleep(for: .milliseconds(500)) }
        LiveStream.show([], charts: [], active: true, visible: false) { _ in }
        XCTAssertGreaterThanOrEqual(prices.count, 3)
        XCTAssertGreaterThan(traded, 0)
    }
}
