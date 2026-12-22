import XCTest
import Observation
@testable import Chartizer

/// A price that didn't move writes nothing a view observes (nothing redraws while nothing changes), and the toolbar's
/// measuring copies of the quote change only with its text's shape.
@MainActor final class IdleWritesTests: XCTestCase {
    private func bar(_ close: Double) -> Bar {
        Bar(time: Date(timeIntervalSince1970: 1_797_206_400), open: 100, high: max(100, close), low: min(100, close), close: close, volume: 10)
    }

    /// Whether `change` fires the observers of `live.bars`.
    private func observed(_ live: LiveBars, _ change: () -> Void) -> Bool {
        var fired = false
        withObservationTracking { _ = live.bars } onChange: { fired = true }
        change()
        return fired
    }

    func testAnUnchangedQuoteWritesNoBars() {
        let live = LiveBars()
        live.bars = [bar(99), bar(101)]
        XCTAssertFalse(observed(live) { XCTAssertFalse(live.moveNewest(bar(101))) })
        XCTAssertTrue(observed(live) { XCTAssertTrue(live.moveNewest(bar(102))) })
        XCTAssertEqual(live.bars.last?.close, 102)
        XCTAssertFalse(observed(live) { _ = LiveBars().moveNewest(bar(1)) })
    }

    func testMeasuringCopiesFollowTheShapeOnly() {
        let a = Quote(price: 332.67, previousClose: 338.65), b = Quote(price: 333.21, previousClose: 338.65)
        XCTAssertEqual(TopQuoteMeasure.shape(QuoteTextCache.shared.text(a, "SPY")), TopQuoteMeasure.shape(QuoteTextCache.shared.text(b, "SPY")))
        XCTAssertNotEqual(TopQuoteMeasure.shape(QuoteTextCache.shared.text(a, "SPY")), TopQuoteMeasure.shape(QuoteTextCache.shared.text(Quote(price: 1332.67, previousClose: 338.65), "SPY")))
        XCTAssertNotEqual(TopQuoteMeasure.shape(QuoteTextCache.shared.text(a, "SPY")), TopQuoteMeasure.shape(QuoteTextCache.shared.text(Quote(price: 340.5, previousClose: 338.65), "SPY")))
    }
}
