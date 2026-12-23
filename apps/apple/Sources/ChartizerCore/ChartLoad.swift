import Foundation

/// A chart's bars, compares, earnings and dividends from the core's loader (load.rs), part by part as it hands them out:
/// first a new symbol or timeframe itself, over the bars kept of it or none, then its own data as it comes.
struct ChartPart {
    /// What there is replaces the chart's own (load.rs `answer`). nil: this part has no bars (`error` when they failed).
    var bars: [Bar]?, error: String?
    var compares: [String: [Bar]] = [:]
    /// The dividends and earnings as the core's session takes them (JSON); nil: unchanged, as is the next earnings date then.
    var events: String?
    var nextEarnings: Date?
    /// The chart's own bars are still to come: `bars` are the kept ones.
    var loading = false
    /// The bars came or failed.
    var settled: Bool { !loading && (bars != nil || error != nil) }

    /// `new`: another symbol or timeframe than the chart shows, or none yet: its first part (what is kept of it, or
    /// nothing) is taken before this returns, so the chart changes in the same frame as its name. `newSymbol`: its events
    /// come too. `take` answers false when the chart has moved on, which ends the load.
    @MainActor static func load(_ symbol: String, _ interval: Interval, new: Bool = false, newSymbol: Bool = false, bars: Bool = true,
                                compares: [String], take: @escaping (ChartPart) -> Bool) -> Task<Void, Never> {
        func full(_ ask: [String: Any]) -> [String: Any] { ask.merging(RustRoute.args(brokers: true)) { x, _ in x } }
        let ask: [String: Any] = ["symbol": symbol, "interval": interval.rawValue, "new": new, "events": newSymbol, "bars": bars, "compares": compares]
        let first = new ? hand(RustCore.answer("chartLoad", full(ask)), take) : ask
        return Task {
            var next = first
            while let a = next { next = hand(await RustData.reply("chartLoad", full(a)), take) }
        }
    }

    /// Hands the chart a part of the core's; what to ask for the next one (nil: that was all).
    @MainActor private static func hand(_ r: [String: Any]?, _ take: (ChartPart) -> Bool) -> [String: Any]? {
        guard let r else { return nil }
        RustRoute.apply(r, brokers: true)
        var p = ChartPart()
        p.bars = RustCore.bars(r["bars"]); p.error = r["error"] as? String; p.loading = r["loading"] as? Bool == true
        for (s, b) in r["compares"] as? [String: Any] ?? [:] { p.compares[s] = RustCore.bars(b) ?? [] }
        if let e = r["events"] as? [Any] { p.events = RustCore.text(e) }
        p.nextEarnings = (r["nextEarnings"] as? Double).map { Date(timeIntervalSince1970: $0) }
        return take(p) ? (r["more"] as? Int).map { ["more": $0] } : nil
    }
}

/// Data for a chart that isn't the live one.
@MainActor @Observable final class CellFeed {
    var bars: [Bar] = []
    var events = "[]"
    var compareBars: [String: [Bar]] = [:]
    var symbol = ""
    /// The symbol whose `events` came.
    @ObservationIgnored var eventsSymbol: String?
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
        if k == key, !RustCore.barsDue(sym, iv, asked: askedAt).due { return }
        if k != key {
            key = k
            compareBars = compareBars.filter { compares.contains($0.key) }
        }
        askedAt = Date()
        await ChartPart.load(sym, iv, new: sym != symbol || iv != interval || bars.isEmpty, newSymbol: sym != eventsSymbol, compares: compares) { [self] p in
            guard key == k else { return false }
            if p.settled || p.loading { error = p.error; loading = p.loading }
            if let b = p.bars { bars = b; symbol = sym; interval = iv }
            if let e = p.events { events = e; nextEarnings = p.nextEarnings; eventsSymbol = p.loading ? nil : sym }
            compareBars.merge(p.compares) { $1 }
            return true
        }.value
    }

    /// The chart is reloaded at the next `load`, whatever its bars' age.
    func forget() { key = "" }
}
