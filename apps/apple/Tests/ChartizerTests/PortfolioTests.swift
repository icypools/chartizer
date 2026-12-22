import XCTest
@testable import Chartizer

/// Portfolio value against a hand-computed example: three assets, one short, one monthly rebalance.
final class PortfolioTests: XCTestCase {
    let d1 = ISO8601DateFormatter().date(from: "2025-01-30T12:00:00Z")!
    let d2 = ISO8601DateFormatter().date(from: "2025-01-31T12:00:00Z")!
    let d3 = ISO8601DateFormatter().date(from: "2025-02-03T12:00:00Z")!

    func bars(_ oc: [(Double, Double)], volume: Double = 0) -> [Bar] {
        zip([d1, d2, d3], oc).map { t, p in Bar(time: t, open: p.0, high: max(p.0, p.1), low: min(p.0, p.1), close: p.1, volume: volume) }
    }

    var input: PortfolioEngine.Input {
        .init(bars: [bars([(10, 11), (11, 12), (12, 12)]), bars([(20, 20), (20, 18), (18, 19)]), bars([(50, 55), (55, 50), (50, 45)])],
              fx: [nil, nil, nil], dividends: [[], [], []])
    }

    func portfolio(_ r: Rebalance) -> Portfolio {
        Portfolio(name: "T", holdings: [Holding(symbol: "A", weight: 60), Holding(symbol: "B", weight: 40), Holding(symbol: "C", weight: 50, short: true)],
                  start: d1.addingTimeInterval(-3600), startValue: 1000, rebalance: r)
    }

    func testBuyAndHold() {
        // Shares at the first open: A 60, B 20, C 10 short; cash 1000 − 600 − 400 + 500 = 500.
        let r = PortfolioEngine.build(portfolio(.never), input, interval: .d1)
        XCTAssertEqual(r.bars.map(\.open).first!, 1000, accuracy: 1e-9)
        XCTAssertEqual(r.bars.map(\.close), [1010, 1080, 1150])   // 500+660+400−550, 500+720+360−500, 500+720+380−450
        XCTAssertEqual(r.cash, 500, accuracy: 1e-9)
        XCTAssertTrue(r.rebalances.isEmpty)
    }

    func testMonthlyRebalance() {
        // Feb 3 open: value 1080 → A 54, B 24, C 10.8 short, cash 540; close 540 + 648 + 456 − 486 = 1158.
        let r = PortfolioEngine.build(portfolio(.monthly), input, interval: .d1)
        XCTAssertEqual(r.bars.count, 3)
        XCTAssertEqual(r.bars[2].open, 1080, accuracy: 1e-9)
        XCTAssertEqual(r.bars[2].close, 1158, accuracy: 1e-9)
        XCTAssertEqual(r.rebalances.count, 1)
        XCTAssertEqual(r.shares[0], 54, accuracy: 1e-9)
        XCTAssertEqual(r.shares[2], 10.8, accuracy: 1e-9)
        XCTAssertEqual(r.weights[2][0], 648 / 1158, accuracy: 1e-9)
        XCTAssertEqual(r.weights[2][2], -486 / 1158, accuracy: 1e-9)
    }

    func testGeometricIndex() {
        // Day 1 close: 1000 × 1.1^0.6 × 1^0.4 × 1.1^−0.5.
        let r = PortfolioEngine.build(portfolio(.never), input, interval: .d1)
        XCTAssertEqual(r.geometric[0].close, 1000 * pow(1.1, 0.6) * pow(1.1, -0.5), accuracy: 1e-9)
    }

    func testForwardFillAcrossCalendars() {
        // B has no bar on day 2 (a holiday): it keeps its day-1 close.
        var i = input
        i.bars[1].remove(at: 1)
        let r = PortfolioEngine.build(portfolio(.never), i, interval: .d1)
        let want: Double = 500 + 720 + 400 - 500   // 20 × 20 = 400
        XCTAssertEqual(r.bars[1].close, want, accuracy: 1e-9)
    }

    func testDividendsPaidIntoCash() {
        var p = portfolio(.never); p.dividends = true
        var i = input
        i.dividends[0] = [ChartEvent(time: d2, kind: .dividend, value: 1, estimate: nil)]
        let r = PortfolioEngine.build(p, i, interval: .d1)
        XCTAssertEqual(r.bars[1].close, 1080 + 60, accuracy: 1e-9)   // 60 shares × $1
    }

    func testProblems() {
        XCTAssertFalse(Portfolio(name: "Over", holdings: [Holding(symbol: "A", weight: 120)]).problems.isEmpty)
        XCTAssertEqual(Portfolio.symbolName("My basket-1"), "MY_BASKET_1")
        XCTAssertNil(Expr.parse(Portfolio(name: "My basket-1").symbol))
    }

    func testIntradayContinuesTheDailySeries() {
        // Daily: three days as above. Intraday: two hourly bars on day 3 only; it starts from day 2's holdings.
        let daily = PortfolioEngine.build(portfolio(.never), input, interval: .d1)
        let h1 = d3, h2 = d3.addingTimeInterval(3600)
        func two(_ a: (Double, Double), _ b: (Double, Double)) -> [Bar] {
            [Bar(time: h1, open: a.0, high: max(a.0, a.1), low: min(a.0, a.1), close: a.1, volume: 0),
             Bar(time: h2, open: b.0, high: max(b.0, b.1), low: min(b.0, b.1), close: b.1, volume: 0)]
        }
        let intra = PortfolioEngine.Input(bars: [two((12, 12), (12, 12)), two((18, 18.5), (18.5, 19)), two((50, 47), (47, 45))],
                                          fx: [nil, nil, nil], dividends: [[], [], []])
        let r = PortfolioEngine.build(portfolio(.never), intra, interval: .h1, daily: daily)
        XCTAssertEqual(r.bars.last!.close, daily.bars.last!.close, accuracy: 1e-9)   // 1150 either way
    }
}
