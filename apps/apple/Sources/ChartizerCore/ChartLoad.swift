import Foundation

/// A chart's bars, compares, earnings and dividends from the core's loader (load.rs), part by part as it hands them out:
/// a new symbol or timeframe paints once, an older copy stands in for a slow source, and events never hold the bars back.
struct ChartPart {
    /// nil: this part has no bars (`error` when they failed).
    var bars: [Bar]?, error: String?
    var compares: [String: [Bar]] = [:]
    /// nil: not known yet (a new symbol's), or unchanged.
    var events: [ChartEvent]?
    var nextEarnings: Date?

    /// `new`: another symbol or timeframe than the chart shows, or none yet. `newSymbol`: its events come too. `take`
    /// answers false when the chart has moved on, which ends the load.
    @MainActor static func load(_ symbol: String, _ interval: Interval, new: Bool = false, newSymbol: Bool = false, bars: Bool = true,
                                compares: [String], take: (ChartPart) -> Bool) async {
        var ask: [String: Any] = ["symbol": symbol, "interval": interval.rawValue, "new": new, "events": newSymbol, "bars": bars, "compares": compares]
        while true {
            let a = ask.merging(RustRoute.args(brokers: true)) { x, _ in x }
            guard let r = await RustData.reply("chartLoad", a) else { return }
            RustRoute.apply(r, brokers: true)
            var p = ChartPart()
            p.bars = RustCore.bars(r["bars"]); p.error = r["error"] as? String
            for (s, b) in r["compares"] as? [String: Any] ?? [:] { p.compares[s] = RustCore.bars(b) ?? [] }
            if r["events"] is [Any] { p.events = ChartEvent.list(r) }
            p.nextEarnings = (r["nextEarnings"] as? Double).map { Date(timeIntervalSince1970: $0) }
            guard take(p), let more = r["more"] as? Int else { return }
            ask = ["more": more]
        }
    }
}

/// Data for a chart that isn't the live one.
@MainActor @Observable final class CellFeed {
    var bars: [Bar] = []
    var events: [ChartEvent] = []
    var compareBars: [String: [Bar]] = [:]
    var symbol = ""
    /// The timeframe of `bars`, and the next earnings date.
    var interval: Interval?
    var nextEarnings: Date?
    var error: String?
    var loading = false
    @ObservationIgnored private var key = ""
    @ObservationIgnored private var askedAt = Date.distantPast

    /// Loads the chart when what it shows changed, or when its bars are due again.
    func load(_ c: ChartLayout) async {
        guard let sym = c.symbol, !sym.isEmpty else { bars = []; return }
        let iv = c.interval, compares = c.compares ?? []
        let k = "\(sym)|\(iv.rawValue)|\(compares.joined(separator: ","))"
        if k == key, RustCore.barsDue(sym, iv, age: Date().timeIntervalSince(askedAt)) != 0 { return }
        if k != key {
            key = k
            if bars.isEmpty { loading = true }
            compareBars = compareBars.filter { compares.contains($0.key) }
        }
        askedAt = Date()
        await ChartPart.load(sym, iv, new: sym != symbol || iv != interval || bars.isEmpty, newSymbol: sym != symbol, compares: compares) { p in
            guard key == k else { return false }
            if p.bars != nil || p.error != nil {
                let moved = sym != symbol
                error = p.error
                // The last symbol's bars don't stay up under the new one's name.
                if let b = p.bars ?? (moved ? [] : nil) { bars = b; symbol = sym; interval = iv }
                if moved { events = []; nextEarnings = p.nextEarnings }
                loading = false
            }
            if let e = p.events { events = e; nextEarnings = p.nextEarnings }
            compareBars.merge(p.compares) { $1 }
            return true
        }
    }

    /// The chart is reloaded at the next `load`, whatever its bars' age.
    func forget() { key = "" }
}
