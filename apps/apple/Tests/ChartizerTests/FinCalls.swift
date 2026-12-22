import Foundation
@testable import Chartizer

// The financials' building blocks in the core (swift_fin.rs), called one by one for the tests with recorded answers;
// the app itself asks for whole pages ("finView").

/// Period label: "Q3 '26" or "FY 2025" ("FY'25" on a phone).
func periodLabel(_ end: Date, annual: Bool, phone: Bool = Platform.phoneIdiom) -> String {
    let a: [String: Any] = ["t": RustCore.hex(end.timeIntervalSince1970), "annual": annual, "phone": phone]
    return (RustCore.call("finPeriodLabel", a)?["r"] as? String) ?? ""
}

/// Bar groups for a list of periods: (reported, estimate) per period, oldest first, forecasts flagged (fin_view.rs).
func groups(_ periods: [FinPeriod], annual: Bool, phone: Bool = Platform.phoneIdiom, _ pick: (FinPeriod) -> (Double?, Double?)) -> [BarGroup] {
    let ps = periods.map { (p: FinPeriod) -> [String: Any] in
        let (r, e) = pick(p)
        return ["end": RustCore.hex(p.end.timeIntervalSince1970), "isEstimate": p.isEstimate,
                "r": r.map(RustCore.hex) ?? NSNull(), "e": e.map(RustCore.hex) ?? NSNull()]
    }
    return BarGroup.list(RustCore.call("finGroups", ["periods": ps, "annual": annual, "phone": phone])?["r"])
}

struct BarGroup: Identifiable {
    var id: String { label }
    let label: String
    let reported: Double?
    let estimate: Double?
    let forecast: Bool
    /// (reported − estimate) / |estimate| in percent.
    let surprise: Double?

    /// The core's groups (swift_fin.rs: numbers as bit patterns).
    static func list(_ v: Any?) -> [BarGroup] {
        ((v as? [[String: Any]]) ?? []).map { (g: [String: Any]) -> BarGroup in
            BarGroup(label: (g["label"] as? String) ?? "", reported: RustCore.num(g["reported"]), estimate: RustCore.num(g["estimate"]),
                     forecast: (g["forecast"] as? Bool) ?? false, surprise: RustCore.num(g["surprise"]))
        }
    }
}

/// "Nice" axis: ticks at 1/2/2.5/5 × 10ⁿ covering lo…hi.
struct AxisScale {
    let lo: Double, hi: Double, ticks: [Double]
    init(lo l: Double, hi h: Double, count: Int) {
        let a: [String: Any] = ["lo": RustCore.hex(l), "hi": RustCore.hex(h), "count": count]
        let r = RustCore.call("finAxis", a)
        lo = RustCore.num(r?["lo"]) ?? 0
        hi = RustCore.num(r?["hi"]) ?? 1
        ticks = RustCore.dec(r?["ticks"]) ?? []
    }
}

struct FanPoint: Identifiable {
    var id: String { label }
    let label: String
    let actual: Double?
    let est: Estimate?
}

enum FinCalls {
    /// Dividends summed by calendar quarter or year of the ex-date; the current year is labelled YTD (fin_view.rs).
    static func dividendGroups(_ divs: [ChartEvent], annual: Bool, now: Date = Date()) -> [BarGroup] {
        let a: [String: Any] = ["divs": encode(divs), "annual": annual, "t": RustCore.hex(now.timeIntervalSince1970)]
        return BarGroup.list(RustCore.call("finDivGroups", a)?["r"])
    }

    /// Undoes the split adjustment: each payment times the factors of the splits after it.
    static func asPaid(_ divs: [ChartEvent], splits: [(date: Date, factor: Double, ratio: String)]) -> [ChartEvent] {
        let sp = splits.flatMap { (s: (date: Date, factor: Double, ratio: String)) -> [Double] in [s.date.timeIntervalSince1970, s.factor] }
        let paid = RustCore.dec(RustCore.call("finAsPaid", ["divs": encode(divs), "splits": RustCore.enc(sp)])?["r"]) ?? []
        guard paid.count == divs.count else { return divs }
        return zip(divs, paid).map { (d: ChartEvent, v: Double) -> ChartEvent in
            ChartEvent(time: d.time, kind: d.kind, value: v, estimate: d.estimate)
        }
    }

    /// Payments more than twice the median of the eight around them: special dividends.
    static func specials(_ divs: [ChartEvent]) -> [ChartEvent] {
        let idx = (RustCore.call("finSpecials", ["divs": encode(divs)])?["r"] as? [Int]) ?? []
        return idx.filter { $0 >= 0 && $0 < divs.count }.map { divs[$0] }
    }

    private static func encode(_ divs: [ChartEvent]) -> String {
        RustCore.enc(divs.flatMap { (d: ChartEvent) -> [Double] in [d.time.timeIntervalSince1970, d.value ?? 0] })
    }

    static func sourceNote(_ f: Financials) -> String {
        (RustCore.call("finSourceNote", ["fromSEC": f.fromSEC])?["r"] as? String) ?? ""
    }

    private static func fan(_ f: Financials, revenue: Bool, annual: Bool, phone: Bool) -> [String: Any]? {
        RustCore.call("finFan", ["fin": RustFinancials.json(f), "revenue": revenue, "annual": annual, "phone": phone])
    }

    /// Every period with a published consensus, nothing extrapolated: the sources and the horizon they reach.
    static func footnote(_ f: Financials, revenue: Bool, annual: Bool) -> String {
        (fan(f, revenue: revenue, annual: annual, phone: false)?["footnote"] as? String) ?? ""
    }

    /// The last reported values (6 quarters or 4 years), then every forecast period with a consensus (fin_view.rs).
    static func points(_ f: Financials, revenue: Bool, annual: Bool, phone: Bool = Platform.phoneIdiom) -> [FanPoint] {
        let pts = (fan(f, revenue: revenue, annual: annual, phone: phone)?["points"] as? [[String: Any]]) ?? []
        return pts.map { (p: [String: Any]) -> FanPoint in
            var est: Estimate?
            if let e = p["est"] as? [String: Any] {
                est = Estimate(avg: RustCore.num(e["avg"]), high: RustCore.num(e["high"]), low: RustCore.num(e["low"]),
                               count: (e["count"] as? NSNumber)?.intValue)
            }
            return FanPoint(label: (p["label"] as? String) ?? "", actual: RustCore.num(p["actual"]), est: est)
        }
    }
}
