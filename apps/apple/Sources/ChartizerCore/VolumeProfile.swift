import Foundation

// Volume profiles: volume traded at each price over a stretch of time.
//
// Two indicators: Visible Range (one profile for the bars in view, redrawn as you scroll and zoom) and Fixed Period
// (one profile per day / week / month… on any chart timeframe: a daily profile on an hourly chart spans that day's
// hourly candles). Each bar's volume is spread evenly over its high–low range, split up / down by its candle. Profiles
// are built from finer bars than the chart when those can be loaded (Yahoo keeps 1 minute bars for a week, 5 and 15
// minute bars for 60 days, hourly bars for two years) and from the chart's own bars otherwise.

struct VPOptions: Codable, Hashable {
    /// Profile on the left of its range (else the right).
    var left = false
    /// Up and down volume in two colors.
    var split = true
    var poc = true
    /// Value area high / low lines.
    var valueArea = true
    /// Point of control lines extend right until price comes back to them.
    var extendPOC = false
    /// Outline around the profile's shape.
    var outline = false
    /// Price labels on the POC (and VAH / VAL) lines.
    var labels = true
    // Added later; optional so settings saved before them still load (nil = off).
    /// Fixed period: VAH / VAL lines extend right until price comes back to them.
    var extendVA: Bool?
    /// Fixed period: the previous period's high and low across each period, labelled on the price axis (pDH, pDL).
    var priorLevels: Bool?
    /// Fixed period: a dotted line where each period opens.
    var openLines: Bool?
    /// Fixed period: each profile's volume and high–low range under it.
    var stats: Bool?

    var extendsVA: Bool { extendVA ?? false }
    var showsPriorLevels: Bool { priorLevels ?? false }

    /// How the rows are drawn: filled bars, only the histogram's stepped outline, or both. nil: from `outline`
    /// (settings saved before the style existed).
    var style: VPStyle?
    /// Width of the outline, in points.
    var outlineWidth: Double?
    var drawStyle: VPStyle { style ?? (outline ? .both : .filled) }
    var lineWidth: Double { min(max(outlineWidth ?? 1, 0.5), 4) }
}

enum VPStyle: String, Codable, CaseIterable, Identifiable {
    case filled, outline, both
    var id: String { rawValue }
    var label: String {
        switch self { case .filled: "Filled"; case .outline: "Outline only"; case .both: "Outline and fill" }
    }
}

struct VPRow: Hashable { var up: Double; var down: Double; var total: Double { up + down } }

struct VPProfile: Hashable {
    let start: Date, end: Date          // [start, end)
    let lo: Double, step: Double        // row k covers lo + k·step ..< lo + (k+1)·step
    let rows: [VPRow]
    let poc: Int
    let vaLow: Int, vaHigh: Int         // value area row range (inclusive)
    var maxRow: Double { rows.map(\.total).max() ?? 0 }
    func price(row k: Double) -> Double { lo + k * step }
    var pocPrice: Double { price(row: Double(poc) + 0.5) }
    var vah: Double { price(row: Double(vaHigh + 1)) }
    var val: Double { price(row: Double(vaLow)) }
    var total: Double { rows.reduce(0) { $0 + $1.total } }
    /// The period's high and low (the profile spans exactly that range).
    var high: Double { lo + Double(rows.count) * step }
    var low: Double { lo }
}

enum VolumeProfile {
    /// "D", "W", "M", "Q", "H", "Y", or the timeframe ("4h"): pDH is the previous day's high.
    static func levelName(_ iv: Interval) -> String { RustCore.intervalTable[iv]?.levelName ?? iv.rawValue }

    /// One profile from the bars between `from` and `to` (nil: every bar).
    static func build(_ bars: ArraySlice<Bar>, rows n: Int, valueArea: Double, from: Date? = nil, to: Date? = nil) -> VPProfile? {
        RustCore.profile(bars, rows: n, valueArea: valueArea, from: from, to: to) ?? nil
    }

    /// The period a profile covers by default on a chart of `iv`: the next timeframe up.
    static func defaultPeriod(for iv: Interval) -> Interval {
        if let p = RustCore.intervalTable[iv]?.defaultPeriod { return p }
        // A timeframe the person added (volume_profile.rs default_period).
        return iv.isIntraday ? .d1 : iv.days != nil ? .w1 : iv.weeks != nil ? .mo1 : .mo12
    }

    /// Timeframes a fixed profile can use.
    static let periods: [Interval] = RustCore.profilePeriods

    /// Start of the period holding `t`. Days start at midnight New York time (00:00 UTC for 24-hour markets),
    /// weeks on Monday, quarters in Jan / Apr / Jul / Oct.
    static func periodStart(_ t: Date, _ p: Interval, utc: Bool) -> Date { RustCore.periodStart(t, p, utc: utc) ?? t }

    /// Approximate length of a timeframe, in minutes of trading (for picking a source resolution).
    static func span(_ p: Interval) -> Double {
        if let s = RustCore.intervalTable[p]?.span { return s }
        // A timeframe the person added (volume_profile.rs span).
        if let m = p.minutes { return Double(m) }
        if let d = p.days { return Double(d) * 390 }
        if let w = p.weeks { return Double(w) * 5 * 390 }
        return Double(p.months ?? 1) * 21 * 390
    }

    /// The resolution to load for profiles of `period` on a chart of `chart` (nil: the chart's bars are fine enough).
    /// Aims for about 25 bars per profile, finer than the chart.
    static func source(period: Interval, chart: Interval) -> Interval? { RustCore.profileSource(period: period, chart: chart) ?? nil }

    /// One profile per period across the chart's bars. `fine`: finer bars, used for every period they fully cover.
    /// A period shorter than the chart's timeframe gives one profile per chart bar.
    static func fixed(chart: [Bar], fine: [Bar]?, chartInterval: Interval, period: Interval, rows: Int, valueArea: Double,
                      utc: Bool) -> [VPProfile] {
        guard !chart.isEmpty else { return [] }
        return RustCore.profiles(chart: chart, fine: fine, chartInterval: chartInterval, period: period, rows: rows, valueArea: valueArea,
                                 utc: utc) ?? []
    }

    /// First index with time ≥ t.
    static func lowerBound(_ b: ArraySlice<Bar>, _ t: Date) -> Int {
        var lo = b.startIndex, hi = b.endIndex
        while lo < hi { let m = (lo + hi) / 2; if b[m].time < t { lo = m + 1 } else { hi = m } }
        return lo
    }
}
