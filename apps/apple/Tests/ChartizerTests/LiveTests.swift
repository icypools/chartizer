import XCTest
@testable import Chartizer

/// The app's own networking (URLSession, its cookie jar, its websockets) under the core's feeds, with `CHARTIZER_LIVE=1`
/// and a data folder. How each feed is read and routed is tested in the core.
@MainActor final class LiveTests: XCTestCase {
    private var store: Store { Core.shared.front }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["CHARTIZER_LIVE"] == "1" && Platform.dataDir != nil, "CHARTIZER_LIVE=1")
    }

    private func until(_ what: String, _ seconds: Double = 20, _ ok: () -> Bool) async throws {
        for _ in 0..<Int(seconds * 5) where !ok() { try await Task.sleep(for: .milliseconds(200)) }
        XCTAssertTrue(ok(), what)
    }

    /// One symbol of every source, its bars and its price.
    func testSources() async throws {
        store.interval = "D"
        for s in ["AAPL", "FX:EURUSD", "CL1!", "US10Y", "FRED:DGS10", "DVOL", "CRYPTOCAP:TOTAL", "COINBASE:BTC-USD", "BINANCE:ETHUSDT",
                  "KRAKEN:ETHUSD", "OKX:BTCUSDT.P", "HYPERLIQUID:BTCUSD.P", "NAS100", "AAPL/SPY"] {
            store.symbol = s
            try await until("\(s): \(store.chart.failed)") { !store.chart.loading && store.here("probe").number("bars") > 100 }
            try await until("\(s): no price") { store.head.text != nil }
        }
        store.symbol = "NOPE_NOT_A_TICKER"
        try await until("no error") { store.chartAnswer(["cmd": "failedLoad"]).on("failed") }
    }

    /// Yahoo's crumb session through URLSession's jar, SEC filings, Deribit, a futures curve and the search.
    func testSessionFetches() async throws {
        func page(_ fn: String, _ args: [String: Any], _ ok: ([String: Any]) -> Bool) async throws {
            try await until("\(fn) \(args)", 40) { ok(store.here(fn, args)) }
        }
        try await page("finView", ["symbol": "AAPL", "tab": "overview", "w": 800.0, "h": 600.0]) { !$0.on("loading") && $0["error"] == nil }
        for s in ["AAPL", "COINBASE:BTCUSD"] {
            store.here("optionsDo", ["op": "open", "symbol": s])
            try await page("optionsDo", [:]) { !$0.on("load") && $0["table"] is String }
        }
        try await page("curveView", ["symbol": "CL1!"]) { $0.number("count") > 6 }
        // "HE1!", lean hogs: not built in, so Yahoo's chart is asked.
        for (q, symbol) in [("apple", "AAPL"), ("HE1!", "HE1!")] {
            try await page("searchView", ["q": q]) { $0.list("hits").contains { $0.symbol == symbol } }
        }
    }

    /// Bitcoin's trades arrive through the app's websockets.
    func testStream() async throws {
        store.symbol = "COINBASE:BTCUSD"
        let from = store.head.flash.seq
        try await until("trades") { store.head.flash.seq >= from + 3 }
    }

    /// A broker's request goes out and its refusal comes back.
    func testBrokerRequest() {
        func broker(_ act: String) -> String { store.here("brokerDo", ["broker": "tradier", "act": act, "values": ["token": "none"]]).text("message") }
        _ = broker("connect")
        let said = broker("test")
        XCTAssertTrue(said.contains("401"), said)
        _ = broker("disconnect")
    }
}
