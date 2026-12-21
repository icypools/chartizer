import XCTest
@testable import Chartizer

final class LayoutModifiedTests: XCTestCase {
    /// The built-in Default builds its moving averages afresh each time (new ids): it must still match itself.
    func testDefaultMatchesItself() {
        XCTAssertTrue(ChartLayout.builtInDefault.sameSetup(as: ChartLayout.builtInDefault))
    }

    func testChangedMovingAverageIsAChange() {
        var l = ChartLayout.withAverageSet
        l.movingAverages[0].length = 21
        XCTAssertFalse(l.sameSetup(as: ChartLayout.withAverageSet))
    }
}
