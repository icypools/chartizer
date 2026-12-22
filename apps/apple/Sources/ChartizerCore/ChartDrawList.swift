import Foundation
import SwiftUI
import ChartizerFFI

/// The chart on a core session: ChartView mirrors what it shows into a Rust `Session`
/// (core/chartizer-core/src/session_mirror.rs) and paints that session's draw list with `DrawListPainter`.
/// This is how the Mac and iOS draw the chart, as Linux, Windows and Android do.
final class CoreChart {
    private let h: OpaquePointer?
    /// What was last mirrored, to mirror only what changed.
    private var barsKey: BarsKey?
    private var compareKeys: [String: BarsKey] = [:]

    private struct BarsKey: Equatable {
        let count: Int, first: Double, last: Double, close: Double, high: Double, low: Double, volume: Double
        init(_ b: [Bar]) {
            count = b.count
            first = b.first?.time.timeIntervalSinceReferenceDate ?? 0
            last = b.last?.time.timeIntervalSinceReferenceDate ?? 0
            close = b.last?.close ?? 0; high = b.last?.high ?? 0; low = b.last?.low ?? 0; volume = b.last?.volume ?? 0
        }
    }

    init(dark: Bool) {
        h = cz_chart_new(dark ? 1 : 0)
        _ = DrawListPainter.registered
    }
    deinit { cz_chart_free(h) }

    private var handle: OpaquePointer? { h }

    /// The live chart's session (the one an agent's chart commands act on): the editable chart that drew last.
    nonisolated(unsafe) static weak var live: CoreChart?

    /// One AI-control request run on this chart's session (cz_control): the reply's text.
    func control(_ request: String) -> String? {
        guard let p = request.withCString({ (r: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? in cz_control(handle, r) }) else { return nil }
        defer { cz_free(p) }
        return String(cString: p)
    }

    /// A session command (cz_chart_command, `Session::command`) and its answer.
    func command(_ args: [String: Any]) -> [String: Any] {
        guard let d = try? JSONSerialization.data(withJSONObject: args), let req = String(data: d, encoding: .utf8),
              let p = req.withCString({ (r: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? in cz_chart_command(handle, r) }) else { return [:] }
        defer { cz_free(p) }
        return (try? JSONSerialization.jsonObject(with: Data(String(cString: p).utf8))) as? [String: Any] ?? [:]
    }

    /// The session's state after mirroring `state` (a Store's `chartState`), as `take` reads it.
    func sessionSnapshot(_ state: String) -> [String: Any] {
        mirrorState(state)
        guard let t = control("{\"command\":\"snapshot\"}"), let r = (try? JSONSerialization.jsonObject(with: Data(t.utf8))) as? [String: Any]
        else { return [:] }
        return r["result"] as? [String: Any] ?? [:]
    }

    /// The chart's input, mirrored when it changed: bars, compare bars, and the rest as the Mac's JSON shapes.
    struct Input {
        var symbol: String
        var interval: Interval
        var bars: [Bar]
        var compares: [CompareSeries]
        var averages: [MovingAverage]
        var studies: [Study]
        var drawings: [Drawing]
        var options: ChartOptions
        var style: ChartStyle
        var theme: ChartTheme
        var layers: [String]
        var hidden: Set<String>
        /// The Volume indicator is on.
        var volume: Bool = true
        var events: [ChartEvent]
        var nextEarnings: Date?
        var quarterly: [FinPeriod]
        /// Finer bars for the volume profiles, by interval.
        var fine: [Interval: [Bar]]
        var priceScale: PriceScale?
        /// The selected series' legend key and the selected drawing.
        var selectedSeries: String?
        var selectedDrawing: UUID?
        /// The zone the chart labels its times in, and this device's when shown in a second row.
        var zone: TimeZone
        var secondZone: TimeZone?
        /// Placing a drawing: the tool and the points placed so far; magnet as it is now (the setting, or ⌘ held).
        var activeTool: DrawingTool?
        var pending: [ChartPoint]
        var magnetActive: Bool
        /// 24-hour markets start VWAP sessions at 00:00 UTC (crypto, market caps, perpetual-backed index names).
        var utcSessions: Bool
        /// The symbol's live quote (the extended-hours price line on daily and longer charts).
        var quote: Quote? = nil
    }

    /// The accent color (dots on points placed by touch), as the painter resolves it.
    static let accent: String = {
        let c = Color.accentColor.resolve(in: EnvironmentValues())
        return "[\(c.red),\(c.green),\(c.blue),\(c.opacity)]"
    }()

    /// Whether this locale writes hours on a 12-hour clock (Date.FormatStyle's hour then omits am / pm).
    static let clock12: Bool = (DateFormatter.dateFormat(fromTemplate: "j", options: 0, locale: Locale.current) ?? "").contains("a")

    /// What the state text is made of, compared each frame instead of building the text (arrays compare by buffer
    /// first, so an unchanged input is cheap); prefs by LocalPrefs' change count.
    private struct Key: Equatable {
        struct Event: Equatable { let t: Double, dividend: Bool, value: Double?, estimate: Double? }
        struct Quarter: Equatable { let end: Double, estimate: Bool, eps: Double?, consensus: Double? }
        var symbol: String, interval: Interval, compares: [String], averages: [MovingAverage], studies: [Study]
        var drawings: [Drawing], options: ChartOptions, style: ChartStyle, theme: ChartTheme, layers: [String]
        var hidden: Set<String>, events: [Event], nextEarnings: Date?, quarterly: [Quarter], fine: Set<Interval>
        var priceScale: PriceScale?, selectedSeries: String?, selectedDrawing: UUID?, zone: TimeZone, secondZone: TimeZone?
        var activeTool: DrawingTool?, pending: [ChartPoint], magnetActive: Bool, utcSessions: Bool, prefs: Int
        var quote: Quote?

        init(_ i: Input, prefs: Int) {
            symbol = i.symbol; interval = i.interval; compares = i.compares.map(\.symbol); averages = i.averages
            studies = i.studies; drawings = i.drawings; options = i.options; style = i.style; theme = i.theme
            layers = i.layers; hidden = i.hidden; nextEarnings = i.nextEarnings
            events = i.events.map { (e: ChartEvent) -> Event in Event(t: e.time.timeIntervalSince1970, dividend: e.kind == .dividend, value: e.value, estimate: e.estimate) }
            quarterly = i.quarterly.map { (p: FinPeriod) -> Quarter in
                Quarter(end: p.end.timeIntervalSince1970, estimate: p.isEstimate, eps: p.eps, consensus: p.epsEst?.avg)
            }
            fine = Set(i.fine.keys); priceScale = i.priceScale; selectedSeries = i.selectedSeries
            selectedDrawing = i.selectedDrawing; zone = i.zone; secondZone = i.secondZone; activeTool = i.activeTool
            pending = i.pending; magnetActive = i.magnetActive; utcSessions = i.utcSessions; self.prefs = prefs
            quote = i.quote
        }
    }
    private var key: Key?
    private var fineKeys: [Interval: BarsKey] = [:]
    private var prefsText: (changes: Int, text: String)?

    func mirror(_ i: Input) {
        let pc = LocalPrefs.shared.changes
        let k = Key(i, prefs: pc)
        var changed = k != key
        let bk = BarsKey(i.bars)
        if bk != barsKey {
            barsKey = bk
            changed = true
            RustCore.withBars(i.bars) { (p: UnsafePointer<Double>?) -> Void in _ = cz_mirror_bars(handle, p, i.bars.count, nil) }
        }
        // Forget what the chart no longer has (the session drops it too), so it is sent again when it comes back.
        if compareKeys.count != i.compares.count || compareKeys.keys.contains(where: { (s: String) -> Bool in !i.compares.contains { $0.symbol == s } }) {
            compareKeys = compareKeys.filter { (e: (key: String, value: BarsKey)) -> Bool in i.compares.contains { $0.symbol == e.key } }
        }
        if fineKeys.count != i.fine.count { fineKeys = fineKeys.filter { (e: (key: Interval, value: BarsKey)) -> Bool in i.fine[e.key] != nil } }
        for c in i.compares where compareKeys[c.symbol] != BarsKey(c.bars) {
            compareKeys[c.symbol] = BarsKey(c.bars)
            changed = true
            RustCore.withBars(c.bars) { (p: UnsafePointer<Double>?) -> Void in _ = c.symbol.withCString { (s: UnsafePointer<CChar>) -> Int32 in cz_mirror_bars(handle, p, c.bars.count, s) } }
        }
        for (iv, b) in i.fine where fineKeys[iv] != BarsKey(b) {
            fineKeys[iv] = BarsKey(b)
            changed = true
            let name = "fine:" + iv.rawValue
            RustCore.withBars(b) { (p: UnsafePointer<Double>?) -> Void in _ = name.withCString { (s: UnsafePointer<CChar>) -> Int32 in cz_mirror_bars(handle, p, b.count, s) } }
        }
        guard changed else { return }
        // The session recomputes on a state call (new bars included): an empty state when only bars moved (live ticks).
        var text = "{}"
        if k != key {
            key = k
            if prefsText?.changes != pc { prefsText = (pc, LocalPrefs.shared.fileText() ?? "{}") }
            text = Self.stateText(i, prefs: prefsText?.text ?? "{}")
        }
        _ = text.withCString { (p: UnsafePointer<CChar>) -> Int32 in cz_mirror_state(handle, p) }
    }

    /// The studies the session computed for the state last mirrored (before styling), in the order of `ids`: nil for
    /// one it didn't compute (hidden, net volume); nil in all when the call fails.
    func studies(ids: [UUID]) -> [StudyOutput?]? {
        let text = "[" + ids.map { (id: UUID) -> String in "\"" + id.uuidString + "\"" }.joined(separator: ",") + "]"
        guard let h = text.withCString({ (p: UnsafePointer<CChar>) -> OpaquePointer? in cz_mirror_studies(handle, p) }) else { return nil }
        defer { cz_studies_free(h) }
        return RustCore.studyOutputs(h, count: ids.count)
    }

    /// From the state last mirrored: an average's values (by id), a compare line lined up with the bars (by symbol);
    /// nil when the session has none.
    func maValues(_ id: UUID) -> [Double]? { series(0, id.uuidString) }
    func compareValues(_ symbol: String) -> [Double]? { series(1, symbol) }

    /// The event markers: each bar with a marker and the events (of those mirrored) it shows.
    func eventIndex(_ events: [ChartEvent]) -> [Int: [ChartEvent]] {
        guard let flat = series(2, "") else { return [:] }
        var idx: [Int: [ChartEvent]] = [:]
        for p in stride(from: 0, to: flat.count - 1, by: 2) where Int(flat[p + 1]) < events.count {
            idx[Int(flat[p]), default: []].append(events[Int(flat[p + 1])])
        }
        return idx
    }

    private func series(_ kind: Int32, _ key: String) -> [Double]? {
        var n = 0
        guard let p = key.withCString({ (k: UnsafePointer<CChar>) -> UnsafePointer<Double>? in cz_mirror_series(handle, kind, k, &n) }) else { return nil }
        return Array(UnsafeBufferPointer(start: p, count: n))
    }

    /// Mirrors state given as cz_mirror_state's JSON (only the keys present change).
    func mirrorState(_ text: String) {
        _ = text.withCString { (p: UnsafePointer<CChar>) -> Int32 in cz_mirror_state(handle, p) }
    }

    static func json<T: Encodable>(_ v: T) -> String {
        (try? JSONEncoder().encode(v)).map { String(decoding: $0, as: UTF8.self) } ?? "null"
    }

    /// The quote as the session's mirror takes it (`{price, time, ext, extTime, session}`), or null.
    private static func quoteJSON(_ q: Quote?) -> String {
        guard let q, q.price.isFinite else { return "null" }
        func n(_ x: Double?) -> String { x.flatMap { $0.isFinite ? "\($0)" : nil } ?? "null" }
        return "{\"price\":\(q.price),\"time\":\(n(q.time)),\"ext\":\(n(q.ext)),\"extTime\":\(n(q.extTime)),\"session\":\(q.session.map { json($0) } ?? "null")}"
    }

    private static func stateText(_ i: Input, prefs: String) -> String {
        let o = i.options
        let events = i.events.map { (e: ChartEvent) -> String in
            "[\"\(e.kind == .dividend ? "dividend" : "earnings")\",\(e.time.timeIntervalSince1970),\(e.value.map { "\($0)" } ?? "null"),\(e.estimate.map { "\($0)" } ?? "null")]"
        }
        let settings = "{\"studies\":\(json(i.studies)),\"movingAverages\":\(json(i.averages)),\"drawings\":\(json(i.drawings)),"
            + "\"compareSymbols\":\(json(i.compares.map(\.symbol))),\"logScale\":\(o.log),\"percentScale\":\(o.percent),"
            + "\"inverted\":\(o.inverted),\"autoScale\":\(o.autoScale),\"volume\":\(i.volume)}"
        var s = "{\"symbol\":\(json(i.symbol)),\"interval\":\(json(i.interval.rawValue)),\"prefs\":\(prefs),"
        s += "\"settings\":\(settings),\"theme\":\(json(i.theme)),\"style\":\(json(i.style)),\"layers\":\(json(i.layers)),"
        s += "\"hidden\":\(json(i.hidden.sorted())),\"events\":[\(events.joined(separator: ","))],"
        s += "\"nextEarnings\":\(i.nextEarnings.map { "\($0.timeIntervalSince1970)" } ?? "null"),"
        let quarters = i.quarterly.map { (p: FinPeriod) -> String in
            "[\(p.end.timeIntervalSince1970),\(p.isEstimate),\(p.eps.map { "\($0)" } ?? "null"),\(p.epsEst?.avg.map { "\($0)" } ?? "null")]"
        }
        s += "\"quarterly\":[\(quarters.joined(separator: ","))],"
        s += "\"fine\":\(json(i.fine.keys.map(\.rawValue).sorted())),\"priceScale\":\(i.priceScale.map { json($0) } ?? "null"),"
        s += "\"selectedSeries\":\(i.selectedSeries.map { json($0) } ?? "null"),"
        s += "\"selectedDrawing\":\(i.selectedDrawing.map { json($0.uuidString) } ?? "null"),"
        s += "\"zone\":\(json(i.zone.identifier)),\"secondZone\":\(i.secondZone.map { json($0.identifier) } ?? "null"),\"clock12\":\(clock12),"
        s += "\"activeTool\":\(i.activeTool.map { json($0.rawValue) } ?? "null"),\"pending\":\(json(i.pending)),"
        s += "\"magnetActive\":\(i.magnetActive),\"utcSessions\":\(i.utcSessions),\"accent\":\(accent),"
        s += "\"quote\":\(quoteJSON(i.quote))}"
        return s
    }

    /// The session's view (bars across, bars scrolled off the right) after `op` moved it (cz_view: 0 set, NaN keeps;
    /// 1 scroll; 2 pinch; 3 drag; 4 end of a pinch or drag; 5 a zoom from outside); `moved` false when nothing did.
    struct ViewState { var count: Double; var offset: Double; var moved: Bool }
    @discardableResult
    func viewOp(_ op: Int32, _ a: Double = .nan, _ b: Double = .nan, _ c: Double = 0, _ d: Double = 0) -> ViewState {
        var out: (Double, Double) = (.nan, .nan)
        let rc: Int32 = withUnsafeMutablePointer(to: &out) { (p: UnsafeMutablePointer<(Double, Double)>) -> Int32 in
            p.withMemoryRebound(to: Double.self, capacity: 2) { (o: UnsafeMutablePointer<Double>) -> Int32 in cz_view(handle, op, a, b, c, d, o) }
        }
        return ViewState(count: out.0, offset: out.1, moved: rc == 1)
    }

    /// The session's hand-set price range (nil: auto-fitted) after `op` moved it (cz_price: 0 set, 1 price pinch,
    /// 2 drag, 3 end of a pinch or drag).
    func priceOp(_ op: Int32, _ a: Double = .nan, _ b: Double = .nan, _ c: Double = .nan, _ d: Double = 0, _ e: Double = 0) -> (lo: Double, hi: Double)? {
        var out: (Double, Double) = (.nan, .nan)
        _ = withUnsafeMutablePointer(to: &out) { (p: UnsafeMutablePointer<(Double, Double)>) -> Int32 in
            p.withMemoryRebound(to: Double.self, capacity: 2) { (o: UnsafeMutablePointer<Double>) -> Int32 in cz_price(handle, op, a, b, c, d, e, o) }
        }
        return out.0.isNaN || out.1.isNaN ? nil : (out.0, out.1)
    }

    /// An indicator pane gesture on pane `k` (cz_pane: 0 axis pinch, 1 axis drag, 2 end of the stretch, 3 resize,
    /// 4 end of the resize): the pane's stretch or height as the session has it now.
    @discardableResult
    func paneOp(_ op: Int32, _ k: Int = 0, _ a: Double = 0, _ b: Double = 0) -> Double { cz_pane(handle, op, k, a, b) }

    /// The view for the next render (the bars in view and the hand-set range are the session's own, `viewOp`,
    /// `priceOp`): size, crosshair, synced time, and the boxes drawing labels keep clear of (legend, tools over the chart).
    func view(size: CGSize, hover: CGPoint?, sync: Date?,
              keepouts: [CGRect]) {
        let n = 13 + 4 * keepouts.count
        withUnsafeTemporaryAllocation(of: Double.self, capacity: n) { (b: UnsafeMutableBufferPointer<Double>) -> Void in
            let p = b.baseAddress!
            p[0] = Double(size.width); p[1] = Double(size.height); p[2] = .nan; p[3] = .nan
            p[4] = .nan; p[5] = .nan
            p[6] = hover.map { Double($0.x) } ?? .nan; p[7] = hover.map { Double($0.y) } ?? .nan
            p[8] = sync?.timeIntervalSince1970 ?? .nan
            p[9] = .nan; p[10] = .nan; p[11] = .nan; p[12] = .nan
            for (k, r) in keepouts.enumerated() {
                p[13 + 4 * k] = Double(r.minX); p[14 + 4 * k] = Double(r.minY)
                p[15 + 4 * k] = Double(r.width); p[16 + 4 * k] = Double(r.height)
            }
            _ = cz_mirror_view(handle, p, n)
        }
    }

    /// Paints the session's draw list.
    func paint(_ ctx: GraphicsContext) {
        DrawListPainter.measuring = ctx
        defer { DrawListPainter.measuring = nil }
        guard let d = cz_mirror_render(handle) else { return }
        DrawListPainter.paint(ctx, d)
    }
}

/// Paints a core draw list (swift_chart.rs `encode`) with the primitives ChartView used.
enum DrawListPainter {
    /// The context being painted, which measures the core's labels while it renders (as ChartView did).
    nonisolated(unsafe) static var measuring: GraphicsContext?

    /// The core measures text through `measure` (once).
    static let registered: Bool = {
        cz_set_text_measure(measureCallback)
        return true
    }()

    static func font(size: Double, weight: Int, face: Int) -> Font {
        let w: Font.Weight
        switch weight {
        case 1: w = .medium
        case 2: w = .semibold
        case 3: w = .bold
        default: w = .regular
        }
        switch face {
        case 2: return .system(size: size, weight: w, design: .monospaced)
        case 1: return .system(size: size, weight: w).monospacedDigit()
        default: return .system(size: size, weight: w)
        }
    }

    /// A text's size, resolved in the context being painted (as ChartView measured its labels).
    static func measure(_ s: String, size: Double, weight: Int, face: Int) -> CGSize {
        let f = font(size: size, weight: weight, face: face)
        if let ctx = measuring {
            return ctx.resolve(Text(s).font(f)).measure(in: CGSize(width: 1000, height: 40))
        }
        // Only rendered while painting; the core's estimate otherwise.
        return CGSize(width: Double(s.count) * size * 0.6, height: (size * 1.2).rounded(.up))
    }

    /// Paints a draw list and frees it.
    static func paint(_ ctx: GraphicsContext, _ d: OpaquePointer) {
        defer { cz_drawlist_free(d) }
        var nn = 0, nt = 0
        guard let nums = cz_drawlist_nums(d, &nn) else { return }
        let text = cz_drawlist_text(d, &nt)
        paint(ctx, UnsafeBufferPointer(start: nums, count: nn), UnsafeBufferPointer(start: text, count: nt))
    }

    /// Paints the chart a window's core call answered ("ops").
    static func paint(_ ctx: GraphicsContext, ops: String) {
        guard let d = ops.withCString({ cz_drawlist_from_ops($0) }) else { return }
        paint(ctx, d)
    }

    static func paint(_ base: GraphicsContext, _ n: UnsafeBufferPointer<Double>, _ text: UnsafeBufferPointer<UInt8>) {
        var stack: [GraphicsContext] = [base]
        var i = 0
        func next() -> Double { let v = n[i]; i += 1; return v }
        func color() -> Color {
            let r = next(), g = next(), b = next(), a = next()
            return Color(red: r, green: g, blue: b).opacity(a)
        }
        func path() -> Path {
            var p = Path()
            let count = Int(next())
            for _ in 0..<count {
                switch Int(next()) {
                case 1: p.move(to: CGPoint(x: next(), y: next()))
                case 2: p.addLine(to: CGPoint(x: next(), y: next()))
                case 3: p.addRect(CGRect(x: next(), y: next(), width: next(), height: next()))
                case 4: p.addEllipse(in: CGRect(x: next(), y: next(), width: next(), height: next()))
                case 6:
                    let r = CGRect(x: next(), y: next(), width: next(), height: next()), k = next()
                    p.addRoundedRect(in: r, cornerSize: CGSize(width: k, height: k))
                default: p.closeSubpath()
                }
            }
            return p
        }
        while i < n.count {
            let ctx = stack[stack.count - 1]
            switch Int(next()) {
            case 1:
                let c = color()
                ctx.fill(path(), with: .color(c))
            case 2:
                let c = color(), w = next(), nd = Int(next())
                var dash: [CGFloat] = []
                for _ in 0..<nd { dash.append(CGFloat(next())) }
                ctx.stroke(path(), with: .color(c), style: StrokeStyle(lineWidth: w, dash: dash))
            case 3:
                let top = color(), bottom = color(), y0 = next(), y1 = next()
                ctx.fill(path(), with: .linearGradient(Gradient(colors: [top, bottom]), startPoint: CGPoint(x: 0, y: y0), endPoint: CGPoint(x: 0, y: y1)))
            case 4:
                let c = color(), x = next(), y = next(), ax = next(), ay = next(), size = next()
                let weight = Int(next()), face = Int(next())
                let start = Int(next()), len = Int(next())
                let s = String(decoding: UnsafeBufferPointer(rebasing: text[start..<start + len]), as: UTF8.self)
                let f = font(size: size, weight: weight, face: face)
                ctx.draw(Text(s).font(f).foregroundColor(c), at: CGPoint(x: x, y: y), anchor: UnitPoint(x: ax, y: ay))
            case 5:
                var c = ctx
                c.clip(to: Path(CGRect(x: next(), y: next(), width: next(), height: next())))
                stack.append(c)
            case 6:
                if stack.count > 1 { stack.removeLast() }
            default:
                return
            }
        }
    }
}

/// The measure the core calls (cz_set_text_measure): writes width and height.
private let measureCallback: @convention(c) (UnsafePointer<UInt8>?, Int, Double, Int32, Int32, UnsafeMutablePointer<Double>?) -> Void = { p, n, size, weight, face, out in
    guard let p, let out else { return }
    let s = String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
    let sz = DrawListPainter.measure(s, size: size, weight: Int(weight), face: Int(face))
    out[0] = Double(sz.width)
    out[1] = Double(sz.height)
}
