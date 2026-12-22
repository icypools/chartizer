import XCTest
@testable import Chartizer

final class DividendTests: XCTestCase {
    private func d(_ s: String, _ v: Double) -> ChartEvent {
        ChartEvent(time: ISO8601DateFormatter().date(from: s + "T00:00:00Z")!, kind: .dividend, value: v, estimate: nil)
    }

    func testQuarterlyFillsGapsAndYearlyMarksYTD() {
        let divs = [d("2025-02-07", 1), d("2025-08-01", 1), d("2025-10-31", 1), d("2026-01-30", 1.5), d("2026-03-01", 10)]
        let q = FinCalls.dividendGroups(divs, annual: false)
        XCTAssertEqual(q.map(\.label), ["Q1 '25", "Q2 '25", "Q3 '25", "Q4 '25", "Q1 '26"])
        XCTAssertEqual(q.map(\.reported), [1, 0, 1, 1, 11.5])
        let now = ISO8601DateFormatter().date(from: "2026-06-01T00:00:00Z")!
        let y = FinCalls.dividendGroups(divs, annual: true, now: now)
        XCTAssertEqual(y.map(\.label), ["2025", "2026 YTD"])
        XCTAssertEqual(y.map(\.reported), [3, 11.5])
    }

    func testSpecialsAreFlagged() {
        let divs = (0..<8).map { d("202\(4 + $0 / 4)-0\(1 + ($0 % 4) * 2)-01", 1.3) } + [d("2026-11-24", 30)]
        XCTAssertEqual(FinCalls.specials(divs).map(\.value), [30])
    }

    /// GE: 2017's $0.24 is stored as 1.150185 after the 1:8 reverse split and two spinoffs booked as splits.
    func testAsPaidUndoesLaterSplits() {
        let f = ISO8601DateFormatter()
        let splits: [(date: Date, factor: Double, ratio: String)] = [
            (f.date(from: "2019-02-25T00:00:00Z")!, 1.04, "104:100"), (f.date(from: "2021-08-02T00:00:00Z")!, 0.125, "1:8"),
            (f.date(from: "2023-01-04T00:00:00Z")!, 1.281, "1281:1000"), (f.date(from: "2024-04-02T00:00:00Z")!, 1.253, "1253:1000")]
        let paid = FinCalls.asPaid([d("2017-02-23", 1.150185), d("2021-03-04", 0.049841), d("2024-07-11", 0.28)], splits: splits)
        XCTAssertEqual(paid[0].value!, 0.24, accuracy: 0.0005)
        XCTAssertEqual(paid[1].value!, 0.01, accuracy: 0.0005)
        XCTAssertEqual(paid[2].value!, 0.28, accuracy: 0.0005)
    }
}
