import XCTest
@testable import Chartizer

final class IndicatorStyleTests: XCTestCase {
    private func bars(_ closes: [Double]) -> [Bar] {
        closes.enumerated().map { i, c in Bar(time: Date(timeIntervalSince1970: Double(i) * 86400), open: c - 1, high: c + 2, low: c - 2, close: c, volume: 100 + Double(i)) }
    }

    func testEveryAverageKindComputes() {
        let x: [Double] = (0..<120).map { (i: Int) -> Double in
            let d = Double(i)
            let wave: Double = sin(d / 5) * 10
            return 100 + wave + d * 0.1
        }
        for k in MovingAverage.Kind.allCases {
            let v = k.compute(x, 20, volume: Array(repeating: 1, count: x.count))
            XCTAssertEqual(v.count, x.count, "\(k)")
            XCTAssertFalse(v.last!.isNaN, "\(k) has a last value")
            XCTAssertEqual(v.last!, x.suffix(30).reduce(0, +) / 30, accuracy: 15, "\(k) stays near the prices")
        }
    }

    func testSMAOfConstantIsConstant() {
        let v = MovingAverage.Kind.sma.compute(Array(repeating: 5, count: 30), 10)
        XCTAssertEqual(v.last!, 5, accuracy: 1e-9)
        XCTAssertTrue(v[8].isNaN)
    }

    func testSourceAndOffset() {
        let b = bars((0..<40).map { Double($0) })
        var ma = MovingAverage(kind: .sma, length: 1, colorHex: "#000")
        ma.source = .high
        XCTAssertEqual(ma.values(b)[10], 12, accuracy: 1e-9)        // high = close + 2
        ma.source = nil; ma.offset = 3
        let v = ma.values(b)
        XCTAssertEqual(v[13], 10, accuracy: 1e-9)                    // shifted three bars right
        XCTAssertTrue(v[1].isNaN)
    }

    func testValidatedClampsInputs() {
        var st = Study(.rsi); st.params = [-3]
        XCTAssertEqual(st.validated.params[0], 1)
    }

    func testStyledHidesRecolorsAndSetsLevels() {
        var st = Study(.macd)
        st.style = StudyStyle(precision: 3, lines: ["Signal": LineStyle(color: "#123456", width: 2, dashed: true), "Histogram": LineStyle(hidden: true)],
                              levels: [1, -1], levelFill: true)
        let out = st.styled(st.compute(bars((0..<80).map { 50 + Double($0 % 7) }), intraday: false))
        let sig = out.lines.first { $0.name == "Signal" }!
        XCTAssertEqual(sig.colorHex, "#123456"); XCTAssertEqual(sig.width, 2); XCTAssertEqual(sig.style, .dashed)
        XCTAssertTrue(out.lines.first { $0.name == "Histogram" }!.hidden)
        XCTAssertEqual(out.levels, [-1, 1]); XCTAssertEqual(out.levelFill, true); XCTAssertEqual(out.precision, 3)
    }

    func testMATypeChangesBollingerBasis() {
        let b = bars((0..<60).map { 100 + Double($0 % 9) * 3 })
        var st = Study(.bb)
        let sma = st.compute(b, intraday: false).lines[0].values.last!
        st.style = StudyStyle(maType: .ema)
        let ema = st.compute(b, intraday: false).lines[0].values.last!
        XCTAssertNotEqual(sma, ema)
    }

    func testEmptyBarsComputeForEveryIndicator() {
        // The settings sheet reads line names from an empty computation.
        for k in StudyKind.allCases { _ = Study(k).compute([], intraday: false) }
    }
}
