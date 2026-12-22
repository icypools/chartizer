import XCTest
@testable import Chartizer

final class LayoutModifiedTests: XCTestCase {
    /// The built-in Default builds its moving averages afresh each time (new ids): it must still match itself.
    func testDefaultMatchesItself() {
        XCTAssertTrue(ChartLayout.builtInDefault.sameSetup(as: ChartLayout.builtInDefault))
    }

    func testChangedMovingAverageIsAChange() {
        var a = ChartLayout.builtInDefault, b = a
        a.movingAverages = [MovingAverage(kind: .sma, length: 50, colorHex: "#DD3333")]
        b.movingAverages = [MovingAverage(kind: .sma, length: 50, colorHex: "#DD3333")]
        XCTAssertTrue(a.sameSetup(as: b), "ids don't count")
        b.movingAverages[0].length = 21
        XCTAssertFalse(a.sameSetup(as: b))
    }
}
