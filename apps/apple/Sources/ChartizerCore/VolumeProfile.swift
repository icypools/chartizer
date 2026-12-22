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
    var openLines: Bool?
    /// Fixed period: each profile's volume and high–low range under it.
    var stats: Bool?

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
}
