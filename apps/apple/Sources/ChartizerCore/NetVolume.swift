import ChartizerFFI
import Foundation

// Net Dollar Volume: an indicator pane with the traded value behind a symbol or a portfolio. Volume is turned into
// dollars (volume × typical price, in the portfolio's base currency) so different assets add up. For a portfolio the
// default is signed by side: Σ long dollar volume − Σ short dollar volume; "gross" adds both sides, "by holding" draws a
// line per holding.
//
// Crypto trades on many venues, so a coin's volume can be summed across every exchange Chartizer reads (Coinbase,
// Kraken, Binance, OKX, Hyperliquid; perpetuals optional). Wash trading inflates a venue's volume without moving its
// price, so the filter drops a venue's bar when its volume per unit of price range is an outlier against the other
// venues at that time (more than 3 robust standard deviations above their median, on a log scale; needs at least three
// venues). Venues can also be left out by hand. The legend says which venues were counted and which were filtered.

struct NetVolumeOptions: Codable, Hashable, Sendable {
    enum Mode: String, Codable, CaseIterable, Identifiable, Sendable {
        case net, gross, holdings
        var id: String { rawValue }
        var title: String { switch self { case .net: "Net (long − short)"; case .gross: "Gross"; case .holdings: "By Holding" } }
    }
    var mode: Mode = .net
    /// Crypto: sum every venue's volume (off: the chart's own feed only).
    var allVenues = true
    var perps = false
    var dropOutliers = true
    var excluded: [String] = Defaults.excludedVenues
}

final class NetVolumeService: @unchecked Sendable {
    static let shared = NetVolumeService()
    static let ready = Notification.Name("NetVolumeReady")
    var provider: DataProvider = RoutedProvider()

    struct Key: Hashable, Sendable { let symbol: String; let interval: Interval; let options: NetVolumeOptions }
    struct VenueReport: Sendable, Equatable {
        var coin: String
        var counted: [String] = []
        var leftOut: [String] = []
        /// Venue → bars dropped by the outlier filter.
        var filtered: [String: Int] = [:]
    }
    struct Series: Sendable {
        var net: [Date: Double] = [:]
        var gross: [Date: Double] = [:]
        var holdings: [(name: String, values: [Date: Double])] = []
        var venues: [VenueReport] = []
    }

    private let lock = NSLock()
    private var cache: [Key: (Series, Date)] = [:]
    private var loading: Set<Key> = []

    /// What's cached for this key (stale or not); starts loading when there's nothing or it's old.
    func series(_ k: Key) -> Series? {
        let hit = lock.withLock { cache[k] }
        let maxAge: TimeInterval = k.interval.isIntraday ? 60 : 900
        if hit == nil || Date().timeIntervalSince(hit!.1) > maxAge { load(k) }
        return hit?.0
    }

    private func load(_ k: Key) {
        let go = lock.withLock { () -> Bool in
            guard !loading.contains(k) else { return false }
            loading.insert(k); return true
        }
        guard go else { return }
        let p = provider
        Task.detached(priority: .utility) {
            let s = await Self.compute(k, provider: p)
            self.lock.withLock { self.cache[k] = (s, Date()); self.loading.remove(k) }
            await MainActor.run { NotificationCenter.default.post(name: Self.ready, object: nil) }
        }
    }

    /// Loads and adds up the legs (awaited: MCP).
    func fetch(_ k: Key) async -> Series {
        let s = await Self.compute(k, provider: provider)
        lock.withLock { cache[k] = (s, Date()) }
        return s
    }

    /// A leg: a portfolio holding with its side and FX pair into the base currency, or the symbol itself.
    struct Leg: Sendable { let name: String; let symbol: String; let sign: Double; let fx: String? }

    static func legs(_ symbol: String, portfolio: Portfolio?) -> [Leg] {
        var a: [String: Any] = ["symbol": symbol]
        if let p = portfolio {
            let hs = p.holdings.map { (h: Holding) -> [Any] in [h.symbol, h.short, h.currency.map { $0 as Any } ?? NSNull()] }
            a["portfolio"] = ["base": p.base, "holdings": hs] as [String: Any]
        }
        let rows = (RustCore.call("nvLegs", a)?["r"] as? [[Any]]) ?? []
        return rows.map { (r: [Any]) -> Leg in
            Leg(name: r[0] as? String ?? "", symbol: r[1] as? String ?? "", sign: (r[2] as? NSNumber)?.doubleValue ?? 1, fx: r[3] as? String)
        }
    }

    static func compute(_ k: Key, provider: DataProvider) async -> Series {
        let legs = legs(k.symbol, portfolio: PortfolioBook.shared.portfolio(k.symbol))
        var out = Series()
        var perLeg: [[Date: Double]] = Array(repeating: [:], count: legs.count)
        await withTaskGroup(of: (Int, [Date: Double], VenueReport?).self) { g in
            for (i, leg) in legs.enumerated() {
                g.addTask {
                    var dv: [Date: Double] = [:]
                    var report: VenueReport?
                    if k.options.allVenues, let (_, base, _) = SymbolMap.cryptoParts(leg.symbol), !SymbolMap.isPerp(leg.symbol) {
                        (dv, report) = await venues(base: base, k: k, provider: provider)
                    }
                    if dv.isEmpty, let b = try? await provider.bars(symbol: leg.symbol, interval: k.interval) {
                        dv = ownDollars(b, interval: k.interval)
                    }
                    if let fx = leg.fx, let f = try? await provider.bars(symbol: fx, interval: k.interval.isIntraday ? k.interval : .d1) {
                        dv = convert(dv, fx: f, interval: k.interval)
                    }
                    return (i, dv, report)
                }
            }
            for await (i, dv, r) in g {
                perLeg[i] = dv
                if let r { out.venues.append(r) }
            }
        }
        out.venues.sort { $0.coin < $1.coin }
        let sums = assemble(perLeg, legs: legs)
        out.net = sums.net; out.gross = sums.gross; out.holdings = sums.holdings
        return out
    }

    static func dollars(_ b: Bar) -> Double { b.volume * (b.high + b.low + b.close) / 3 }

    // Series cross to the core as {"t", "v"} in time order.
    static func enc(_ m: [Date: Double]) -> [String: Any] {
        let e = m.sorted { $0.key < $1.key }
        return ["t": RustCore.enc(e.map { $0.key.timeIntervalSince1970 }), "v": RustCore.enc(e.map(\.value))]
    }

    static func dec(_ v: Any?) -> [Date: Double] {
        let o = v as? [String: Any]
        let t = RustCore.dec(o?["t"]) ?? [], x = RustCore.dec(o?["v"]) ?? []
        var m: [Date: Double] = [:]
        for (a, b) in zip(t, x) { m[Date(timeIntervalSince1970: a)] = b }
        return m
    }

    private static func clock(_ interval: Interval) -> [String: Any] { ["interval": interval.rawValue, "tz": RustCore.deviceZone] }

    /// A leg's own dollar volume per (bucketed) time.
    static func ownDollars(_ bars: [Bar], interval: Interval) -> [Date: Double] {
        var a = clock(interval)
        a["bars"] = RustCore.enc(bars)
        return dec(RustCore.call("nvOwn", a))
    }

    /// Net (signed by side), gross, and each holding signed by side.
    static func assemble(_ perLeg: [[Date: Double]], legs: [Leg]) -> (net: [Date: Double], gross: [Date: Double], holdings: [(name: String, values: [Date: Double])]) {
        let a: [String: Any] = ["legs": perLeg.map(enc), "signs": RustCore.enc(legs.map(\.sign)), "names": legs.map(\.name)]
        let r = RustCore.call("nvAssemble", a)
        let hs = (r?["holdings"] as? [Any]) ?? []
        let holdings = legs.indices.map { (i: Int) -> (name: String, values: [Date: Double]) in (legs[i].name, i < hs.count ? dec(hs[i]) : [:]) }
        return (dec(r?["net"]), dec(r?["gross"]), holdings)
    }

    static func combine(_ legs: [[Date: Double]], signs: [Double]) -> (net: [Date: Double], gross: [Date: Double]) {
        let names = legs.indices.map { (i: Int) -> String in "\(i)" }
        let r = RustCore.call("nvAssemble", ["legs": legs.map(enc), "signs": RustCore.enc(signs), "names": names])
        return (dec(r?["net"]), dec(r?["gross"]))
    }

    /// Sums the venues per time, leaving out a venue's bar whose log(dollar volume ÷ range) is more than 3 robust
    /// standard deviations (1.4826 × MAD, at least 0.25) above the venues' median then.
    static func filtered(_ data: [String: [Date: (dv: Double, range: Double)]], dropOutliers: Bool) -> ([Date: Double], [String: Int]) {
        var d: [String: Any] = [:]
        for (k, m) in data {
            let e = m.sorted { $0.key < $1.key }
            d[k] = ["t": RustCore.enc(e.map { $0.key.timeIntervalSince1970 }), "dv": RustCore.enc(e.map(\.value.dv)), "range": RustCore.enc(e.map(\.value.range))]
        }
        let r = RustCore.call("nvFiltered", ["data": d, "drop": dropOutliers])
        let dropped = ((r?["filtered"] as? [String: Any]) ?? [:]).mapValues { ($0 as? NSNumber)?.intValue ?? 0 }
        return (dec(r?["sum"]), dropped)
    }

    /// Multiplies by the FX rate of each time (the last one at or before it).
    static func convert(_ dv: [Date: Double], fx: [Bar], interval: Interval) -> [Date: Double] {
        var a = clock(interval)
        a["dv"] = enc(dv); a["fx"] = RustCore.enc(fx)
        guard let r = RustCore.call("nvConvert", a) else { return dv }
        return dec(r)
    }

    /// Which markets to read for a coin (USD and dollar-stablecoin markets, perpetuals if asked) and which venues
    /// were left out by hand.
    static func venuePlan(_ pairs: [CryptoPair], base: String, options: NetVolumeOptions) -> (fetch: [(name: String, symbol: String)], leftOut: [String]) {
        let ps = pairs.map { (p: CryptoPair) -> [Any] in [p.venue.rawValue, p.venue.title, p.base, p.quote, p.perp, p.symbol] }
        let r = RustCore.call("nvPlan", ["pairs": ps, "base": base, "options": optionsJSON(options)])
        let fetch = ((r?["fetch"] as? [[String]]) ?? []).map { (f: [String]) -> (name: String, symbol: String) in (f.first ?? "", f.last ?? "") }
        return (fetch, (r?["leftOut"] as? [String]) ?? [])
    }

    static func optionsJSON(_ o: NetVolumeOptions) -> [String: Any] {
        ["mode": o.mode.rawValue, "allVenues": o.allVenues, "perps": o.perps, "dropOutliers": o.dropOutliers, "excluded": o.excluded]
    }

    /// The venues' bars summed per time with the wash-trade filter: the sum, the venues counted, bars dropped per venue.
    static func venueSum(_ fetched: [(name: String, bars: [Bar]?)], interval: Interval, dropOutliers: Bool) -> (sum: [Date: Double], counted: [String], filtered: [String: Int]) {
        var a = clock(interval)
        a["fetched"] = fetched.map { (f: (name: String, bars: [Bar]?)) -> [Any] in [f.name, f.bars.map { RustCore.enc($0) as Any } ?? NSNull()] }
        a["drop"] = dropOutliers
        let r = RustCore.call("nvVenues", a)
        let filtered = ((r?["filtered"] as? [String: Any]) ?? [:]).mapValues { ($0 as? NSNumber)?.intValue ?? 0 }
        return (dec(r?["sum"]), (r?["counted"] as? [String]) ?? [], filtered)
    }

    /// A coin's dollar volume summed across venues (USD and dollar-stablecoin markets), with the wash-trade filter.
    static func venues(base: String, k: Key, provider: DataProvider) async -> ([Date: Double], VenueReport) {
        await CryptoDirectory.shared.ensureLoaded()
        var report = VenueReport(coin: base)
        let plan = venuePlan(CryptoDirectory.shared.search(base), base: base, options: k.options)
        report.leftOut = plan.leftOut
        var got: [Int: [Bar]?] = [:]
        await withTaskGroup(of: (Int, [Bar]?).self) { g in
            for (i, f) in plan.fetch.enumerated() {
                g.addTask { (i, try? await provider.bars(symbol: f.symbol, interval: k.interval)) }
            }
            for await (i, bars) in g { got[i] = bars }
        }
        let fetched = plan.fetch.indices.map { (i: Int) -> (name: String, bars: [Bar]?) in (plan.fetch[i].name, got[i] ?? nil) }
        let r = venueSum(fetched, interval: k.interval, dropOutliers: k.options.dropOutliers)
        report.counted = r.counted
        report.filtered = r.filtered
        return (r.sum, report)
    }

    static func median(_ a: [Double]) -> Double { RustCore.num(RustCore.call("nvMedian", ["a": RustCore.enc(a)])?["r"]) ?? 0 }

    /// The indicator's lines on the chart's bars.
    static func output(_ st: Study, symbol: String, interval: Interval, bars: [Bar]) -> StudyOutput {
        let k = Key(symbol: symbol, interval: interval, options: st.netVolumeOptions)
        return output(st, symbol: symbol, interval: interval, bars: bars, series: symbol.isEmpty ? nil : shared.series(k))
    }

    /// The lines for these bars from a loaded series (nil: not in yet, the chart's own dollar volume) and the venues'
    /// note. The core's (net_volume.rs: line_specs, note; the values per bar through `cz_nv_line`).
    static func output(_ st: Study, symbol: String, interval: Interval, bars: [Bar], series s: Series?) -> StudyOutput {
        var a: [String: Any] = ["options": optionsJSON(st.netVolumeOptions), "color": st.colorHex, "symbol": symbol]
        if let s {
            a["holdings"] = s.holdings.map(\.name)
            a["venues"] = s.venues.map { (r: VenueReport) -> [String: Any] in ["coin": r.coin, "counted": r.counted, "leftOut": r.leftOut, "filtered": r.filtered] }
        }
        var out = StudyOutput()
        out.levels = [0]
        guard let r = RustCore.call("nvLines", a) else { return out }
        let down = r["down"] as? String ?? Palette.down
        let specs = (r["lines"] as? [[Any]]) ?? []
        out.lines = specs.map { (l: [Any]) -> StudyLine in
            let color = l[1] as? String ?? st.colorHex
            let histogram = (l[2] as? Bool) ?? false
            let source = l[3] as? String ?? "own"
            let i = (l[4] as? NSNumber)?.intValue ?? 0
            var m: [Date: Double] = [:]
            switch source {
            case "net": m = s?.net ?? [:]
            case "gross": m = s?.gross ?? [:]
            case "holding": m = s.map { i < $0.holdings.count ? $0.holdings[i].values : [:] } ?? [:]
            default: break
            }
            let code: Int32 = source == "own" ? 1 : (source == "ownFirst" ? 2 : 0)
            let (values, neg) = lineValues(bars, interval: interval, source: code, series: m)
            let colors = histogram ? neg.map { (n: UInt8) -> String in n == 1 ? down : color } : nil
            return StudyLine(name: l[0] as? String ?? "", values: values, colorHex: color, style: histogram ? .histogram : .line, colors: colors)
        }
        out.note = r["note"] as? String
        out.noteDetail = r["detail"] as? String
        return out
    }

    /// A line's values on the bars (direct C call: the bars cross as they are), and which are below zero.
    private static func lineValues(_ bars: [Bar], interval: Interval, source: Int32, series: [Date: Double]) -> ([Double], [UInt8]) {
        var keys: [Double] = [], vals: [Double] = []
        keys.reserveCapacity(series.count); vals.reserveCapacity(series.count)
        for (t, v) in series { keys.append(t.timeIntervalSince1970); vals.append(v) }
        var out = [Double](repeating: .nan, count: bars.count)
        var neg = [UInt8](repeating: 0, count: bars.count)
        let rc = RustCore.withBars(bars) { (bp: UnsafePointer<Double>?) -> Int32 in
            keys.withUnsafeBufferPointer { (kp: UnsafeBufferPointer<Double>) -> Int32 in
                vals.withUnsafeBufferPointer { (vp: UnsafeBufferPointer<Double>) -> Int32 in
                    out.withUnsafeMutableBufferPointer { (op: inout UnsafeMutableBufferPointer<Double>) -> Int32 in
                        neg.withUnsafeMutableBufferPointer { (np: inout UnsafeMutableBufferPointer<UInt8>) -> Int32 in
                            cz_nv_line(bp, bars.count, RustCore.refOffset, interval.rawValue, RustCore.deviceZone, source, kp.baseAddress, vp.baseAddress, keys.count,
                                       op.baseAddress, np.baseAddress)
                        }
                    }
                }
            }
        }
        return rc == 1 ? (out, neg) : ([Double](repeating: .nan, count: bars.count), neg)
    }
}
