import XCTest
@testable import Chartizer

/// The app's own networking (URLSession, its cookie jar, its websockets) under the core's feeds, with `CHARTIZER_LIVE=1`
/// and `CHARTIZER_CACHE_DIR` set. How each feed is read and routed is tested in the core.
final class LiveTests: XCTestCase {
    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["CHARTIZER_LIVE"] == "1", "CHARTIZER_LIVE=1")
    }

    /// One symbol of every source, its bars and its quote.
    func testSources() async throws {
        let p = RoutedProvider(brokers: false)
        let syms = ["AAPL", "FX:EURUSD", "CL1!", "US10Y", "FRED:DGS10", "DVOL", "CRYPTOCAP:TOTAL", "COINBASE:BTC-USD", "BINANCE:ETHUSDT",
                    "KRAKEN:ETHUSD", "OKX:BTCUSDT.P", "HYPERLIQUID:BTCUSD.P", "NAS100", "AAPL/SPY"]
        for s in syms {
            let b = try await p.bars(symbol: s, interval: .d1)
            XCTAssertGreaterThan(b.count, 100, s)
        }
        let q = try await p.quotes(symbols: syms)
        XCTAssertEqual(Set(syms).subtracting(q.keys), [])
        do { _ = try await p.bars(symbol: "NOPE_NOT_A_TICKER", interval: .d1); XCTFail("no error") } catch {}
        let ev = try await p.events(symbol: "AAPL")
        XCTAssertTrue(ev.contains { $0.kind == .dividend } && ev.contains { $0.kind == .earnings })
    }

    /// Yahoo's crumb session through URLSession's jar, SEC filings, Deribit, a futures curve and the search.
    func testSessionFetches() async throws {
        let f = await RustData.reply("finView", ["symbol": "AAPL", "tab": "overview", "w": 800.0, "h": 600.0])
        XCTAssertNotNil(f)
        XCTAssertNil(f?["none"])
        for s in ["AAPL", "COINBASE:BTCUSD", "CL1!"] {
            _ = RustCore.call("optionsDo", ["desk": s, "op": "open", "symbol": s])
            _ = await RustData.reply("optionsLoad", ["desk": s])
            let v = FinPage(try XCTUnwrap(RustCore.call("optionsDo", ["desk": s])))
            XCTAssertFalse(v.bool("load"), s)
            XCTAssertEqual(v.string("table") == nil, s == "CL1!", "\(s): \(v.string("note") ?? "")")
        }
        let curve = await RustData.reply("curveView", ["symbol": "CL1!"])
        XCTAssertGreaterThan(curve?["count"] as? Int ?? 0, 6)
        // "HE1!", lean hogs: not built in, so Yahoo's chart is asked.
        for (q, symbol) in [("apple", "AAPL"), ("HE1!", "HE1!")] {
            let v = await RustData.reply("searchView", ["q": q, "online": true])
            XCTAssertTrue(v?.list("hits").contains { $0.text("symbol") == symbol } == true, q)
        }
    }

    /// Bitcoin's trades arrive through the app's websockets: several prices within seconds, and the size traded grows.
    @MainActor func testStream() async throws {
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
