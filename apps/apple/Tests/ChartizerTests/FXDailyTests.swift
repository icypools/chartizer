import XCTest
@testable import Chartizer

final class FXDailyTests: XCTestCase {
    /// Yahoo's daily FX close is the day's open; each day should close where the next opens, the last at the live price
    /// (chartizer-data's Yahoo parse).
    func testClosesComeFromNextOpen() throws {
        let body = #"{"chart":{"result":[{"meta":{"currency":"USD","regularMarketPrice":1.0791},"timestamp":[1796000000,1796086400],"#
            + #""indicators":{"quote":[{"open":[1.0890,1.0767],"high":[1.0891,1.0848],"low":[1.0782,1.0765],"close":[1.0892,1.0762],"volume":[0,0]}]}}],"error":null}}"#
        let fixed = try XCTUnwrap(RustCore.yahooBars(Data(body.utf8), symbol: "EURUSD=X", fxFix: true)).get().bars
        XCTAssertEqual(fixed.count, 2)
        XCTAssertEqual(fixed[0].close, 1.0767, accuracy: 1e-9)
        XCTAssertEqual(fixed[1].close, 1.0791, accuracy: 1e-9)
        XCTAssertEqual(fixed[0].low, 1.0767, accuracy: 1e-9)
        XCTAssertEqual(fixed[1].high, 1.0848, accuracy: 1e-9)
    }
}

final class InstrumentAliasTests: XCTestCase {
    func testAliasesAreWhatTheyChart() {
        XCTAssertEqual(Instrument.parse("SILVER")?.assetClass, .future)
        XCTAssertEqual(Instrument.parse("SILVER")?.root, "SI")
        // A name that is also a listed ticker is the ticker (GOLD: Gold.com; CORN: Teucrium's ETF).
        XCTAssertEqual(Instrument.parse("GOLD")?.assetClass, .equity)
        XCTAssertEqual(Instrument.parse("CORN")?.assetClass, .equity)
        XCTAssertEqual(Instrument.parse("USOIL")?.root, "CL")
        XCTAssertEqual(Instrument.parse("CRYPTOCAP:TOTAL")?.assetClass, .index)
        XCTAssertEqual(Instrument.parse("AAPL")?.assetClass, .equity)
        XCTAssertEqual(Instrument.parse("SPX")?.assetClass, .index)
    }
}
