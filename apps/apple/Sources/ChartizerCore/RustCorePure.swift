import Foundation
import ChartizerFFI

/// The small pure functions the app keeps no Swift copy of (symbols and instruments, time zones, futures names, option
/// days, indicator metadata, moving averages, formulas, option strategies, magnet). Those called per bar or per frame
/// are direct C calls (swift_fast.rs); the rest JSON (swift_pure.rs), with the tables read once.
extension RustCore {
    // MARK: Per bar, per frame

    static func usSession(_ t: Date) -> Int32 { cz_us_session(t.timeIntervalSince1970) }
    /// The price for the chart's newest bar between reloads (symbols.rs `live_close`): the quote's extended-hours
    /// price on the intraday bar its trade falls in (after the regular trade), else its regular price; from the
    /// quote's own trade times. `barMinutes`: the bar's length (nil on daily and longer charts).
    static func liveClose(barTime: Date, barMinutes: Int?, quote q: Quote) -> Double {
        var a: [String: Any] = ["time": hex(barTime.timeIntervalSince1970), "barSecs": hex(Double((barMinutes ?? 0) * 60)), "price": hex(q.price)]
        if let e = q.ext { a["ext"] = hex(e) }
        if let t = q.time { a["priceTime"] = hex(t) }
        if let t = q.extTime { a["extTime"] = hex(t) }
        return num(call("liveClose", a)?["r"]) ?? q.price
    }

    /// What a live quote does to a chart's newest bar (the core's live.rs, one rule on every platform): nothing, the
    /// bar moved, or the next bar started. A price never goes into a bar that has ended.
    enum LiveStep { case none, move(Bar), add(Bar) }
    static func liveStep(last: Bar, symbol: String, interval: Interval, quote q: Quote, eth: Bool, volume: Double = 0) -> LiveStep {
        var quote: [String: Any] = ["price": q.price]
        if let e = q.ext { quote["ext"] = e }
        if let t = q.time { quote["time"] = t }
        if let t = q.extTime { quote["extTime"] = t }
        if let s = q.session { quote["session"] = s }
        let a: [String: Any] = ["bar": enc([last]), "symbol": symbol, "interval": interval.rawValue, "eth": eth, "quote": quote, "volume": volume]
        guard let r = call("liveStep", a) else { return .none }
        if let b = bars(r["move"])?.first { return .move(b) }
        if let b = bars(r["add"])?.first { return .add(b) }
        return .none
    }

    static func periodStart(_ t: Date, _ p: Interval, utc: Bool) -> Date? {
        var out = 0.0
        let rc = p.rawValue.withCString { cz_period_start(t.timeIntervalSince1970, $0, utc ? 1 : 0, &out) }
        return rc == 1 ? Date(timeIntervalSince1970: out) : nil
    }

    static func bucket(_ t: Date, _ iv: Interval, timeZone: TimeZone) -> Date? {
        var out = 0.0
        let rc = iv.rawValue.withCString { i in timeZone.identifier.withCString { cz_bucket(t.timeIntervalSince1970, i, $0, &out) } }
        return rc == 1 ? Date(timeIntervalSince1970: out) : nil
    }

    static func elapsed(_ seconds: Double, intraday: Bool) -> String? {
        guard let p = cz_elapsed(seconds, intraday ? 1 : 0) else { return nil }
        defer { cz_free(p) }
        return String(cString: p)
    }

    static func magnetIndex(fIndex: Double, count: Int) -> Int { Int(cz_magnet_index(fIndex, Int64(count))) }

    static func magnetSnap(_ b: Bar, ys: [Double], pointerY: Double) -> Double? {
        let prices = [b.high, b.low, b.open, b.close]
        var out = 0.0
        let rc = prices.withUnsafeBufferPointer { p in ys.withUnsafeBufferPointer { y in cz_magnet_snap(p.baseAddress, y.baseAddress, pointerY, &out) } }
        return rc == 1 ? out : nil
    }

    static func clickLocation(_ click: CGPoint, hover: CGPoint?) -> CGPoint? {
        let xy = [Double(click.x), Double(click.y)] + (hover.map { [Double($0.x), Double($0.y)] } ?? [])
        var out = [0.0, 0.0]
        let rc = xy.withUnsafeBufferPointer { p in out.withUnsafeMutableBufferPointer { cz_click_location(p.baseAddress, hover == nil ? 0 : 1, $0.baseAddress) } }
        return rc == 1 ? CGPoint(x: out[0], y: out[1]) : nil
    }

    /// A direct call that fills one value per bar.
    private static func perBar(_ b: [Bar], _ f: (UnsafePointer<Double>?, Int, Double, UnsafeMutablePointer<Double>?) -> Int32) -> [Double]? {
        guard rawBars else { return nil }
        var rc: Int32 = -1
        let out = [Double](unsafeUninitializedCapacity: b.count) { buf, count in
            rc = withBars(b) { f($0, b.count, refOffset, buf.baseAddress) }
            count = rc == 1 ? b.count : 0
        }
        return rc == 1 ? out : nil
    }

    static func sourceValues(_ s: PriceSource, _ b: [Bar]) -> [Double]? {
        s.rawValue.withCString { k in perBar(b) { cz_source_values(k, $0, $1, $2, $3) } }
    }

    static func maValues(kind: MovingAverage.Kind, source: PriceSource, length: Int, offset: Int, _ b: [Bar]) -> [Double]? {
        kind.rawValue.withCString { k in source.rawValue.withCString { s in perBar(b) { cz_ma_values(k, s, Int64(length), Int64(offset), $0, $1, $2, $3) } } }
    }

    /// Exchange, base and quote of a crypto symbol; `.some(nil)` when it isn't one.
    static func cryptoParts(_ raw: String) -> (String, String, String)?? {
        guard let r = optString("cryptoParts", raw) else { return nil }
        guard let s = r else { return .some(nil) }
        let p = s.split(separator: "\u{1f}", omittingEmptySubsequences: false).map(String.init)
        return p.count == 3 ? .some((p[0], p[1], p[2])) : nil
    }

    /// A visible-range VWAP from bar `from` (the cz_studies batch with one spec).
    static func visibleVWAP(_ s: Study, _ b: [Bar], from: Int, utc: Bool) -> StudyOutput? {
        studies([s], b, intraday: true, utc: utc, visibleStart: from)?.first
    }

    // MARK: Chart viewport (ChartViewport.swift; core viewport.rs)

    /// The chart's frame (cz_chart_frame), once or more a frame: the numbers cross in stack tuples, the bars and a
    /// single compare line as their own storage (several compare lines go over as one buffer).
    static func viewportFit(bars: [Bar], compares: [[Double]], offset: Double, count: Double, plot: CGRect, options: ChartOptions,
                            showVolume: Bool, manual: ChartViewport.Range?, scale: PriceScale?) -> ChartViewport.Fit?? {
        guard rawBars else { return nil }
        var flags: Int32 = 0
        if options.log { flags |= 1 }
        if options.percent { flags |= 2 }
        if options.inverted { flags |= 4 }
        if options.autoScale { flags |= 8 }
        if showVolume { flags |= 16 }
        if manual != nil { flags |= 32 }
        if scale != nil { flags |= 64 }
        var view = (offset, count, Double(plot.minX), Double(plot.minY), Double(plot.width), Double(plot.height))
        var range = (manual?.lo ?? 0, manual?.hi ?? 0, scale?.stretch ?? 0, scale?.shift ?? 0)
        var out = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        let n = bars.count
        let rc: Int32 = withBars(bars) { (b: UnsafePointer<Double>?) -> Int32 in
            withUnsafePointer(to: &view) { (v: UnsafePointer<(Double, Double, Double, Double, Double, Double)>) -> Int32 in
                withUnsafePointer(to: &range) { (r: UnsafePointer<(Double, Double, Double, Double)>) -> Int32 in
                    withUnsafeMutablePointer(to: &out) { (o: UnsafeMutablePointer<(Double, Double, Double, Double, Double, Double, Double, Double, Double)>) -> Int32 in
                        let vp = UnsafeRawPointer(v).assumingMemoryBound(to: Double.self)
                        let rp = UnsafeRawPointer(r).assumingMemoryBound(to: Double.self)
                        let op = UnsafeMutableRawPointer(o).assumingMemoryBound(to: Double.self)
                        let lines = compares.filter { (l: [Double]) -> Bool in l.count == n }
                        if lines.count <= 1 {
                            let one: [Double] = lines.first ?? []
                            return one.withUnsafeBufferPointer { (c: UnsafeBufferPointer<Double>) -> Int32 in
                                cz_chart_frame(b, n, c.baseAddress, lines.count, vp, flags, rp, op)
                            }
                        }
                        let all: [Double] = lines.flatMap { $0 }
                        return all.withUnsafeBufferPointer { (c: UnsafeBufferPointer<Double>) -> Int32 in
                            cz_chart_frame(b, n, c.baseAddress, lines.count, vp, flags, rp, op)
                        }
                    }
                }
            }
        }
        if rc == 0 { return .some(nil) }
        guard rc == 1 else { return nil }
        return .some(ChartViewport.Fit(start: Int(out.0), end: Int(out.1), lastIndexF: out.2, perBar: CGFloat(out.3), lo: out.4, hi: out.5,
                                       base: out.6, auto: (out.7, out.8)))
    }

    /// cz_viewport: one gesture or clamp by `op` (swift_fast.rs lists them), up to five numbers in, two out;
    /// `.some(nil)` for "no change".
    static func viewport2(_ op: Int32, _ a0: Double, _ a1: Double, _ a2: Double, _ a3: Double = 0, _ a4: Double = 0, count na: Int) -> (Double, Double)?? {
        var a = (a0, a1, a2, a3, a4)
        var out = (0.0, 0.0)
        let rc: Int32 = withUnsafePointer(to: &a) { (p: UnsafePointer<(Double, Double, Double, Double, Double)>) -> Int32 in
            withUnsafeMutablePointer(to: &out) { (o: UnsafeMutablePointer<(Double, Double)>) -> Int32 in
                cz_viewport(op, UnsafeRawPointer(p).assumingMemoryBound(to: Double.self), na, UnsafeMutableRawPointer(o).assumingMemoryBound(to: Double.self))
            }
        }
        if rc == 0 { return .some(nil) }
        return rc == 1 ? .some(out) : nil
    }

    /// The same with the numbers in an array (tests).
    static func viewport(_ op: Int32, _ a: [Double]) -> [Double]?? {
        guard a.count <= 5 else { return nil }
        let p = a + [Double](repeating: 0, count: 5 - a.count)
        guard let r = viewport2(op, p[0], p[1], p[2], p[3], p[4], count: a.count) else { return nil }
        return .some(r.map { [$0.0, $0.1] })
    }

    // MARK: Visual order (Layers.swift)

    static func layerArgs(_ op: String, _ studies: [Study]) -> [String: Any] {
        ["op": op, "studies": studies.map { [$0.id.uuidString, $0.kind.rawValue] }]
    }

    static func layersPresent(studies: [Study], hasAverages: Bool, hasVolume: Bool = true, compares: [String]) -> [String]? {
        var a = layerArgs("present", studies)
        a["averages"] = hasAverages; a["compares"] = compares
        if !hasVolume { a["volume"] = false }
        return r("layers", a) as? [String]
    }

    static func layersResolve(_ order: [String], present: [String], studies: [Study]) -> [String]? {
        var a = layerArgs("resolve", studies)
        a["order"] = order; a["present"] = present
        return r("layers", a) as? [String]
    }

    /// `.some(nil)`: it can't move that way.
    static func layersMoved(_ order: [String], key: String, _ move: String, present: [String], studies: [Study]) -> [String]?? {
        var a = layerArgs("moved", studies)
        a["order"] = order; a["present"] = present; a["key"] = key; a["move"] = move
        guard let reply = call("layers", a) else { return nil }
        if reply["r"] == nil || reply["r"] is NSNull { return .some(nil) }
        return (reply["r"] as? [String]).map { .some($0) }
    }

    static func layerTitle(_ key: String, studies: [Study]) -> String? {
        var a = layerArgs("title", studies)
        a["key"] = key
        return string("layers", a)
    }

    // MARK: JSON helpers

    static func r(_ fn: String, _ args: [String: Any] = [:]) -> Any? {
        guard let reply = call(fn, args) else { return nil }
        return reply["r"]
    }

    static func string(_ fn: String, _ args: [String: Any]) -> String? { r(fn, args) as? String }

    /// `.some(nil)` for an answer of none.
    static func optString(_ fn: String, _ args: [String: Any]) -> String?? {
        guard let reply = call(fn, args) else { return nil }
        if reply["r"] == nil || reply["r"] is NSNull { return .some(nil) }
        return (reply["r"] as? String).map { .some($0) }
    }

    static func clock(_ now: Date) -> [String: Any] { ["t": hex(now.timeIntervalSince1970), "tz": deviceZone] }

    // MARK: Intervals

    static func intervalBase(_ iv: Interval, _ supported: [Int]) -> Int? {
        (r("intervalBase", ["interval": iv.rawValue, "supported": supported]) as? NSNumber)?.intValue
    }

    struct IntervalInfo { let levelName: String; let defaultPeriod: Interval; let span: Double }

    /// Per timeframe: the volume profile's level name, default period and span (read once).
    static let intervalTable: [Interval: IntervalInfo] = {
        guard let reply = call("intervalTable", [:]), let m = reply["r"] as? [String: [String: Any]] else { return [:] }
        var out: [Interval: IntervalInfo] = [:]
        for (k, v) in m {
            guard let iv = Interval(rawValue: k), let l = v["levelName"] as? String,
                  let d = (v["defaultPeriod"] as? String).flatMap(Interval.init(rawValue:)), let s = num(v["span"]) else { continue }
            out[iv] = IntervalInfo(levelName: l, defaultPeriod: d, span: s)
        }
        return out
    }()

    static let profilePeriods: [Interval] = {
        ((call("intervalTable", [:])?["periods"] as? [String]) ?? []).compactMap(Interval.init(rawValue:))
    }()

    /// `.some(nil)`: the chart's bars are fine enough.
    static func profileSource(period: Interval, chart: Interval) -> Interval?? {
        guard let reply = call("vpSource", ["period": period.rawValue, "chart": chart.rawValue]) else { return nil }
        guard let s = reply["r"] as? String else { return .some(nil) }
        return Interval(rawValue: s).map { .some($0) }
    }

    // MARK: Time zones

    static func zoneID(_ setting: String, symbol: String, perp: [String], now: Date = Date()) -> String? {
        var a = clock(now)
        a["setting"] = setting; a["symbol"] = symbol; a["perp"] = perp
        return string("tzZone", a)
    }

    static func zoneValid(_ setting: String) -> Bool? { r("tzValid", ["setting": setting]) as? Bool }
    static func offsetLabel(seconds: Int) -> String? { string("tzOffset", ["secs": seconds]) }
    static func zoneAbbr(_ id: String, at d: Date) -> String? { string("tzAbbr", ["id": id, "t": hex(d.timeIntervalSince1970)]) }
    static func zoneSearch(_ query: String) -> [String] { r("tzSearch", ["query": query]) as? [String] ?? [] }
    static func city(_ id: String) -> String? { string("tzCity", ["id": id]) }
    static func zoneTitle(_ setting: String, zone: String, seconds: Int) -> String? {
        string("tzTitle", ["setting": setting, "zone": zone, "secs": seconds])
    }
    static func noteRecent(_ recents: [String], _ id: String) -> [String]? { r("tzRecent", ["recents": recents, "id": id]) as? [String] }

    // MARK: Instruments

    static func json(_ i: Instrument) -> [String: Any] {
        var m: [String: Any] = ["assetClass": i.assetClass.rawValue, "root": i.root, "perp": i.perp]
        if let v = i.venue { m["venue"] = v }
        if let v = i.currency { m["currency"] = v }
        if let v = i.continuous { m["continuous"] = v }
        if let v = i.contractMonth { m["contractMonth"] = v }
        if let v = i.contractYear { m["contractYear"] = v }
        if let v = i.expiry { m["expiry"] = v }
        if let v = i.right { m["right"] = v.rawValue }
        if let v = i.strike { m["strike"] = hex(v) }
        return m
    }

    static func instrument(_ v: Any?) -> Instrument?? {
        if v == nil || v is NSNull { return .some(nil) }
        guard let d = v as? [String: Any], let c = (d["assetClass"] as? String).flatMap(AssetClass.init(rawValue:)), let root = d["root"] as? String else { return nil }
        var i = Instrument(assetClass: c, root: root, venue: d["venue"] as? String, currency: d["currency"] as? String)
        i.continuous = (d["continuous"] as? NSNumber)?.intValue
        i.contractMonth = (d["contractMonth"] as? NSNumber)?.intValue
        i.contractYear = (d["contractYear"] as? NSNumber)?.intValue
        i.expiry = d["expiry"] as? String
        i.right = (d["right"] as? String).flatMap(OptionRight.init(rawValue:))
        i.strike = d["strike"] == nil ? nil : num(d["strike"])
        i.perp = d["perp"] as? Bool ?? false
        return .some(i)
    }

    static func instrumentParse(_ raw: String, now: Date = Date()) -> Instrument?? {
        var a = clock(now); a["raw"] = raw
        guard let reply = call("instrumentParse", a) else { return nil }
        return instrument(reply["r"])
    }

    static func instrumentSymbol(_ i: Instrument) -> String? { string("instrumentSymbol", ["i": json(i)]) }

    static func occParse(_ s: String) -> Instrument?? {
        guard let reply = call("occParse", ["s": s]) else { return nil }
        return instrument(reply["r"])
    }

    static func occSymbol(_ i: Instrument, padded: Bool) -> String?? { optString("occSymbol", ["i": json(i), "padded": padded]) }

    static func translate(_ provider: String, _ op: String, instrument i: Instrument? = nil, symbol s: String? = nil, now: Date = Date()) -> Any? {
        var a = clock(now)
        a["provider"] = provider; a["op"] = op
        if let i { a["i"] = json(i) }
        if let s { a["s"] = s }
        guard let reply = call("translator", a) else { return nil }
        return reply["r"] ?? NSNull()
    }

    // MARK: Futures

    // MARK: Search

    private static let builtInLock = NSLock()
    nonisolated(unsafe) private static var builtInMemo: [String: String?] = [:]

    /// A built-in instrument's name (search.rs); kept per symbol, as SymbolNames.describe asks on every redraw.
    static func builtInName(_ s: String) -> String? {
        builtInLock.lock()
        let hit = builtInMemo[s]
        builtInLock.unlock()
        if let hit { return hit }
        guard let r = optString("builtInName", ["s": s]) else { return nil }
        builtInLock.lock()
        if builtInMemo.count >= 4096 { builtInMemo.removeAll(keepingCapacity: true) }
        builtInMemo[s] = r
        builtInLock.unlock()
        return r
    }

    private static let futuresLock = NSLock()
    nonisolated(unsafe) private static var futuresMemo: [String: FuturesInfo?] = [:]
    nonisolated(unsafe) private static var futuresYear = 0

    /// `.some(nil)`: not a futures symbol. Kept per symbol (the watchlists ask on every redraw); the answers only
    /// depend on the year, so they're dropped when it changes.
    static func futuresInfo(_ raw: String, now: Date = Date()) -> FuturesInfo?? {
        let year = Calendar.current.component(.year, from: now)
        futuresLock.lock()
        if year != futuresYear { futuresMemo.removeAll(); futuresYear = year }
        let hit = futuresMemo[raw]
        futuresLock.unlock()
        if let hit { return .some(hit) }
        var a = clock(now); a["raw"] = raw
        guard let reply = call("futuresInfo", a) else { return nil }
        let info: FuturesInfo?
        if reply["r"] == nil || reply["r"] is NSNull { info = nil } else {
            guard let d = reply["r"] as? [String: Any], let root = d["root"] as? String, let name = d["name"] as? String,
                  let ex = d["exchange"] as? String, let label = d["label"] as? String else { return nil }
            let c = (d["contract"] as? [NSNumber]).flatMap { $0.count == 2 ? (month: $0[0].intValue, year: $0[1].intValue) : nil }
            info = FuturesInfo(root: root, name: name, exchange: ex, month: d["month"] as? String, nth: (d["nth"] as? NSNumber)?.intValue,
                               contract: c, label: label)
        }
        futuresLock.lock()
        if futuresMemo.count >= 4096 { futuresMemo.removeAll(keepingCapacity: true) }
        futuresMemo[raw] = info
        futuresLock.unlock()
        return .some(info)
    }

    /// A futures root's name and exchange.
    static func futuresRoot(_ root: String) -> (String, String)?? {
        guard let reply = call("futuresRoot", ["root": root]) else { return nil }
        guard let p = reply["r"] as? [String] else { return .some(nil) }
        return p.count == 2 ? .some((p[0], p[1])) : nil
    }

    // MARK: Options

    static func optionDays(_ op: String, _ d: Date, now: Date = Date()) -> Any? {
        r("optionDays", ["op": op, "t": hex(d.timeIntervalSince1970), "now": hex(now.timeIntervalSince1970)])
    }

    static func strategyJSON(_ st: OptionStrategy) -> [String: Any] {
        let legs: [[String: Any]] = st.legs.map {
            ["kind": $0.kind.rawValue, "q": $0.quantity, "k": hex($0.strike), "e": hex($0.expiry.timeIntervalSince1970), "p": hex($0.price), "iv": hex($0.iv)]
        }
        return ["legs": legs, "multiplier": hex(st.multiplier), "model": st.model.rawValue, "rate": hex(st.rate), "yield": hex(st.yield)]
    }

    static func strategyEval(_ st: OptionStrategy, _ op: String, s: Double = 0, date: Date = Date(), shift: Double = 0) -> Any? {
        r("strategyEval", ["strategy": strategyJSON(st), "op": op, "s": hex(s), "date": hex(date.timeIntervalSince1970), "shift": hex(shift)])
    }

    // MARK: Small conversions

    static func currencyMajor(_ raw: String) -> (String, Double)? {
        guard let p = r("currencyMajor", ["raw": raw]) as? [Any], p.count == 2, let c = p[0] as? String, let k = num(p[1]) else { return nil }
        return (c, k)
    }

    static func normalizedHex(_ s: String) -> String?? { optString("normalizedHex", ["s": s]) }

    /// `.some(nil)`: a ticker without a value, or a division by zero.
    static func eval(_ e: Expr, _ values: [String: Double?]) -> Double?? {
        let vals: [String: Any] = values.mapValues { v -> Any in if let x = v { return hex(x) } else { return NSNull() } }
        guard let reply = call("exprEval", ["tree": tree(e), "values": vals]) else { return nil }
        if reply["r"] == nil || reply["r"] is NSNull { return .some(nil) }
        return num(reply["r"]).map { .some($0) }
    }

    // MARK: Indicators

    struct KindInfo {
        let short: String, keywords: String, overlay: Bool, params: [(String, Double)], color: String
        let source: PriceSource?, ma: MovingAverage.Kind?, offset: Bool, integer: [Bool]
    }

    /// Every indicator kind's metadata, and the names of price sources and moving averages (read once).
    static let kindTable: (kinds: [String: KindInfo], sources: [String: String], mas: [String: String]) = {
        guard let reply = call("studyKinds", [:]), let list = reply["r"] as? [[String: Any]] else { return ([:], [:], [:]) }
        var kinds: [String: KindInfo] = [:]
        for k in list {
            guard let name = k["name"] as? String, let short = k["short"] as? String, let kw = k["keywords"] as? String,
                  let overlay = k["overlay"] as? Bool, let ps = k["params"] as? [[Any]], let color = k["color"] as? String,
                  let offset = k["offset"] as? Bool, let integer = k["integer"] as? [Bool] else { continue }
            let params = ps.compactMap { p -> (String, Double)? in
                guard p.count == 2, let n = p[0] as? String, let v = num(p[1]) else { return nil }
                return (n, v)
            }
            kinds[name] = KindInfo(short: short, keywords: kw, overlay: overlay, params: params, color: color,
                                   source: (k["source"] as? String).flatMap(PriceSource.init(rawValue:)),
                                   ma: (k["ma"] as? String).flatMap(MovingAverage.Kind.init(rawValue:)), offset: offset, integer: integer)
        }
        return (kinds, reply["sources"] as? [String: String] ?? [:], reply["mas"] as? [String: String] ?? [:])
    }()

    static func maTitle(_ kinds: [MovingAverage.Kind], narrow: Bool) -> String? {
        string("maTitle", ["kinds": kinds.map(\.rawValue), "narrow": narrow])
    }

    static func styleJSON(_ s: StudyStyle) -> [String: Any] {
        var m: [String: Any] = [:]
        if let v = s.source { m["source"] = v.rawValue }
        if let v = s.maType { m["maType"] = v.rawValue }
        if let v = s.offset { m["offset"] = v }
        if let v = s.precision { m["precision"] = v }
        if let ls = s.lines {
            m["lines"] = ls.mapValues { l -> [String: Any] in
                var o: [String: Any] = [:]
                if let c = l.color { o["color"] = c }
                if let w = l.width { o["width"] = hex(w) }
                if let d = l.dashed { o["dashed"] = d }
                if let h = l.hidden { o["hidden"] = h }
                return o
            }
        }
        if let v = s.levels { m["levels"] = enc(v) }
        if let v = s.showLevels { m["showLevels"] = v }
        if let v = s.levelFill { m["levelFill"] = v }
        return m
    }

    static func outputJSON(_ o: StudyOutput) -> [String: Any] {
        func style(_ s: StudyLine.Style) -> String {
            switch s { case .line: "line"; case .histogram: "histogram"; case .dots: "dots"; case .dashed: "dashed"; case .stepped: "stepped" }
        }
        return [
            "lines": o.lines.map { l -> [String: Any] in
                var m: [String: Any] = ["name": l.name, "values": enc(l.values), "color": l.colorHex, "style": style(l.style),
                                        "width": hex(Double(l.width)), "hidden": l.hidden]
                if let c = l.colors { m["colors"] = c }
                return m
            },
            "levels": enc(o.levels),
            "range": o.range.map { [hex($0.0), hex($0.1)] } ?? NSNull(),
            "fills": o.fills.map { [$0.0, $0.1, $0.2] as [Any] },
        ]
    }

    static func output(_ v: [String: Any]) -> StudyOutput? {
        var o = StudyOutput()
        for l in v["lines"] as? [[String: Any]] ?? [] {
            guard let name = l["name"] as? String, let values = dec(l["values"]), let color = l["color"] as? String, let width = num(l["width"]) else { return nil }
            let style: StudyLine.Style
            switch l["style"] as? String {
            case "histogram": style = .histogram
            case "dots": style = .dots
            case "dashed": style = .dashed
            case "stepped": style = .stepped
            case "line": style = .line
            default: return nil
            }
            var line = StudyLine(name: name, values: values, colorHex: color, style: style, width: CGFloat(width))
            line.colors = l["colors"] as? [String]
            line.hidden = l["hidden"] as? Bool ?? false
            o.lines.append(line)
        }
        guard let levels = dec(v["levels"]) else { return nil }
        o.levels = levels
        if let rg = v["range"] as? [Any], rg.count == 2, let a = num(rg[0]), let b = num(rg[1]) { o.range = (a, b) }
        for f in v["fills"] as? [[Any]] ?? [] {
            guard f.count == 3, let a = (f[0] as? NSNumber)?.intValue, let b = (f[1] as? NSNumber)?.intValue, let c = f[2] as? String else { return nil }
            o.fills.append((a, b, c))
        }
        return o
    }

    /// Study.styled: nil when the Rust side couldn't answer.
    static func styled(_ style: StudyStyle?, _ out: StudyOutput) -> StudyOutput? {
        guard let reply = call("styled", ["style": style.map(styleJSON) ?? [:], "output": outputJSON(out)]) else { return nil }
        guard reply["styled"] as? Bool == true else { return out }
        guard var o = output(reply) else { return nil }
        o.levelFill = (reply["levelFill"] as? Bool) ?? out.levelFill
        o.precision = (reply["precision"] as? NSNumber)?.intValue
        o.note = out.note
        o.noteDetail = out.noteDetail
        return o
    }
}

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
func W(_ key: String) -> String { SharedWords.table[key] ?? "" }
/// A text with a name in it.
func W(_ key: String, _ name: String) -> String { W(key).replacingOccurrences(of: "{name}", with: name) }

private enum SharedWords {
    static let table = RustCore.call("words", ["platform": Platform.isMac ? "mac" : "ios"]) as? [String: String] ?? [:]
}
