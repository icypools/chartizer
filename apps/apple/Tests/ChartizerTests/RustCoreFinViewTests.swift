import XCTest
@testable import Chartizer

/// The financials sheet's logic (fin_view.rs): bar groups and period labels, surprises, the estimates fan's points and
/// footnote, the source note, dividends by quarter / year, as paid and specials, and the "nice" axis, against the Swift
/// answers recorded before the Swift copy went (fixtures/rust-core/testFinView.json).
extension RustCoreTests {
    /// Periods made up here: ends from 1990 to 2040 (duplicates and unsorted too), any mix of values and estimates.
    static func finViewPeriods(_ g: inout FinGen, _ n: Int) -> [FinPeriod] {
        func est(_ g: inout FinGen) -> Estimate? {
            if g.chance(0.3) { return nil }
            let a: Double? = g.chance(0.85) ? (g.unit() - 0.2) * 10 : nil
            let h: Double? = g.chance(0.7) ? (a ?? 1) + g.unit() : nil
            let l: Double? = g.chance(0.7) ? (a ?? 1) - g.unit() : nil
            let c: Int? = g.chance(0.6) ? g.int(40) : nil
            return Estimate(avg: a, high: h, low: l, count: c)
        }
        var out: [FinPeriod] = []
        var t = 631_152_000 + Double(g.int(1_000_000_000))
        for _ in 0..<n {
            t += g.chance(0.1) ? 0 : (g.chance(0.1) ? -86400 * Double(g.int(400)) : 86400 * Double(80 + g.int(20)))
            var p = FinPeriod(key: "", end: Date(timeIntervalSince1970: t.rounded()), isEstimate: g.chance(0.3))
            p.epsActual = g.chance(0.5) ? (g.unit() - 0.3) * 8 : nil
            p.epsGAAP = g.chance(0.6) ? (g.unit() - 0.3) * 8 : nil
            p.epsEst = est(&g)
            p.revenue = g.chance(0.6) ? g.unit() * 1e11 : nil
            p.revEst = est(&g)
            if g.chance(0.05) { p.epsEst = Estimate(avg: 0, high: nil, low: nil, count: nil); p.epsActual = 1 }
            out.append(p)
        }
        return out
    }

    static func finViewDividends(_ g: inout FinGen) -> ([ChartEvent], [(date: Date, factor: Double, ratio: String)]) {
        var t = -2_208_988_800 + Double(g.int(4_000_000_000))
        var divs: [ChartEvent] = []
        let base = g.unit() * 3
        for _ in 0..<g.int(50) {
            t += g.chance(0.1) ? 86400 * Double(g.int(800)) : 86400 * Double(85 + g.int(10)) + Double(g.int(86400))
            let v: Double?
            switch g.int(30) {
            case 0: v = nil
            case 1: v = 0
            case 2: v = base * Double(3 + g.int(20))
            case 3: v = -base
            default: v = base * (1 + g.unit() * 0.1)
            }
            divs.append(ChartEvent(time: Date(timeIntervalSince1970: t), kind: .dividend, value: v, estimate: nil))
        }
        if g.chance(0.1) { divs = divs.enumerated().sorted { ($0.offset * 7919) % 13 < ($1.offset * 7919) % 13 }.map(\.element) }
        var splits: [(date: Date, factor: Double, ratio: String)] = []
        var s = -2_208_988_800 + Double(g.int(4_000_000_000))
        for _ in 0..<g.int(5) {
            s += 86400 * Double(g.int(5000))
            splits.append((Date(timeIntervalSince1970: s), g.pick([2, 3, 0.125, 1.04, 1.253, 4, 0.5, 1]), "x"))
        }
        return (divs, splits)
    }

    func testFinView() {
        var g = FinGen(s: 0x51ED_2701_F00D_CAFE)
        var fins: [Financials] = Self.finCases().compactMap {
            FinancialsProvider.assemble(timeseries: $0.timeseries, summary: $0.summary,
                                        sec: $0.sec.flatMap { SECFacts.parse($0, now: Date(timeIntervalSince1970: 1_760_000_000)) } ?? [:],
                                        nasdaq: $0.nasdaq)
        }
        for i in 0..<120 {
            var f = Financials()
            f.quarterly = Self.finViewPeriods(&g, g.int(i < 5 ? 3 : 30))
            f.annual = Self.finViewPeriods(&g, g.int(12))
            f.fromSEC = g.chance(0.5)
            if g.chance(0.5) { f.estimateSources = g.pick([["Yahoo"], ["Yahoo", "Nasdaq"], ["Nasdaq"], []]) }
            fins.append(f)
        }
        func groupPrint(_ gs: [BarGroup]) -> [String] {
            gs.map { (b: BarGroup) -> String in
                Self.fingerprint([b.label, b.reported as Any, b.estimate as Any, b.forecast, b.surprise as Any] as [Any])
            }
        }
        func fanPrint(_ ps: [FanPoint]) -> [String] {
            ps.map { (p: FanPoint) -> String in
                let e: [Any] = [p.est?.avg as Any, p.est?.high as Any, p.est?.low as Any, p.est?.count as Any, p.est == nil]
                return Self.fingerprint([p.label, p.actual as Any] + e)
            }
        }
        typealias Pick = (FinPeriod) -> (Double?, Double?)
        let picks: [Pick] = [{ ($0.revenue, $0.revEst?.avg) }, { ($0.epsActual, $0.epsEst?.avg) }, { ($0.epsGAAP, $0.epsEst?.avg) }]
        for (i, f) in fins.enumerated() {
            check("fin.sourceNote", "\(i)", rust: { FinCalls.sourceNote(f) })
            for annual in [false, true] {
                let ps = annual ? f.annual : f.quarterly
                for phone in [false, true] {
                    for (k, pick) in picks.enumerated() {
                        check("fin.groups", "\(i)|\(annual)|\(phone)|\(k)", rust: { groupPrint(groups(ps, annual: annual, phone: phone, pick)) })
                    }
                    for revenue in [false, true] {
                        check("fin.fanPoints", "\(i)|\(annual)|\(phone)|\(revenue)", rust: {
                            fanPrint(FinCalls.points(f, revenue: revenue, annual: annual, phone: phone))
                        })
                    }
                }
                for revenue in [false, true] {
                    check("fin.footnote", "\(i)|\(annual)|\(revenue)", rust: { FinCalls.footnote(f, revenue: revenue, annual: annual) })
                }
                for p in ps {
                    for phone in [false, true] {
                        check("fin.periodLabel", "\(i)|\(annual)|\(phone)|\(p.end.timeIntervalSince1970)", rust: {
                            periodLabel(p.end, annual: annual, phone: phone)
                        })
                    }
                }
            }
        }
        let nows: [Double] = [1_760_000_000, 0, 4_102_444_800, 1_735_689_599, 1_735_689_600]
        for i in 0..<400 {
            let (divs, splits) = Self.finViewDividends(&g)
            let now = Date(timeIntervalSince1970: g.pick(nows))
            for annual in [false, true] {
                check("fin.divGroups", "\(i)|\(annual)", rust: { groupPrint(FinCalls.dividendGroups(divs, annual: annual, now: now)) })
            }
            check("fin.asPaid", "\(i)", rust: { FinCalls.asPaid(divs, splits: splits).map { (e: ChartEvent) -> String in
                Self.fingerprint([e.time, e.value as Any, e.estimate as Any, e.kind == .dividend] as [Any])
            } })
            check("fin.specials", "\(i)", rust: { FinCalls.specials(divs).map { (e: ChartEvent) -> String in
                Self.fingerprint([e.time, e.value as Any] as [Any])
            } })
        }
        let edges: [Double] = [0, -0.0, 1, -1, 1e-300, -1e-300, 5e-324, 1e300, -1e300, .greatestFiniteMagnitude, -.greatestFiniteMagnitude,
                               .infinity, -.infinity, .nan, 0.1, 0.3, 123.456, 99.99, 1e9, 2.5e10, -7.25]
        for (a, lo) in edges.enumerated() {
            for (b, hi) in edges.enumerated() {
                for count in [-3, 0, 1, 4, 5, 20] {
                    check("fin.axis", "\(a)|\(b)|\(count)", rust: { () -> String in
                        let s = AxisScale(lo: lo, hi: hi, count: count)
                        return Self.fingerprint([s.lo, s.hi, s.ticks] as [Any])
                    })
                }
            }
        }
        for i in 0..<3000 {
            let lo = (g.unit() - 0.5) * pow(10, Double(g.int(24)) - 12)
            let hi = lo + g.unit() * pow(10, Double(g.int(24)) - 12)
            let count = 1 + g.int(8)
            check("fin.axis", "r\(i)", rust: { () -> String in
                let s = AxisScale(lo: lo, hi: hi, count: count)
                return Self.fingerprint([s.lo, s.hi, s.ticks] as [Any])
            })
        }
        // The quarter an earnings release reports, the next report's consensus.
        for (i, f0) in fins.enumerated() {
            var f = f0
            if g.chance(0.3) { f.nextEarnings = nil } else if g.chance(0.5), !f.quarterly.isEmpty {
                f.nextEarnings = f.quarterly[g.int(f.quarterly.count)].end.addingTimeInterval(Double(g.int(130 * 86400)) - 10 * 86400)
            }
            check("fin.upcoming", "\(i)", rust: { () -> String in Self.fingerprint(f.upcomingQuarter().map { [$0.key, $0.end] as [Any] } as Any) })
            for p in f.quarterly.prefix(12) {
                for dt in [-1.0, 0, 1, 30, 99.5, 100, 100.0001, 150] {
                    let t = p.end.addingTimeInterval(dt * 86400)
                    check("fin.quarterOf", "\(i)|\(t.timeIntervalSince1970)", rust: { () -> String in
                        Self.fingerprint(f.quarter(reportedOn: t).map { [$0.key, $0.end, $0.eps as Any] as [Any] } as Any)
                    })
                }
            }
        }
        // Marker rows and colors, and the bubble under a point.
        let kinds: [EventDetailView.Kind] = [.earnings, .dividend, .upcoming]
        for i in 0..<1500 {
            let qs = Self.finViewPeriods(&g, g.int(16))
            var items: [EventMarkers.Item] = []
            var x = Double(g.int(50)) - 20
            let step = g.pick([1.0, 3, 8, 17, 40])
            for _ in 0..<g.int(30) {
                if !g.chance(0.3) { x += step * Double(g.int(3)) + (g.chance(0.2) ? g.unit() : 0) }
                let t: Date = qs.isEmpty || g.chance(0.2) ? Date(timeIntervalSince1970: Double(g.int(2_000_000_000)))
                    : qs[g.int(qs.count)].end.addingTimeInterval(Double(g.int(120 * 86400)) - 5 * 86400)
                let v: Double? = g.chance(0.5) ? (g.unit() - 0.3) * 4 : nil
                let e: Double? = g.chance(0.5) ? (g.unit() - 0.3) * 4 : (g.chance(0.1) ? v : nil)
                items.append(EventMarkers.Item(x: x, kind: g.pick(kinds), value: v, estimate: e, time: t))
            }
            let maxY = Double(100 + g.int(600)) + (g.chance(0.3) ? 0.5 : 0)
            let r = g.pick([8.0, 9.2, 6])
            let spots = EventMarkers.layout(items, quarterly: qs, plotMaxY: maxY, r: r)
            check("ev.layout", "\(i)", rust: { spots.map { (s: EventMarkers.Spot) -> String in
                Self.fingerprint([s.index, s.y, s.tone.rawValue] as [Any])
            } })
            let pts = spots.map { (s: EventMarkers.Spot) -> (x: Double, y: Double) in (items[s.index].x, s.y) }
            for k in 0..<6 {
                let base = pts.isEmpty ? (x: 0.0, y: maxY) : pts[g.int(pts.count)]
                let p = (x: base.x + (g.unit() - 0.5) * 30, y: base.y + (g.unit() - 0.5) * 30)
                let reach = g.pick([10.0, 22, 0, 9.2])
                check("ev.hit", "\(i)|\(k)", rust: { () -> Int?? in .some(EventMarkers.hit(pts, p, reach: reach)) })
            }
        }
        report()
    }
}
