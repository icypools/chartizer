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

    /// How much further than `base` something at `top..<top + height` of a chart at `x` starts, to clear the drawing tools
    /// (the core's legend.rs `inset`).
    func legendInset(tools r: CGRect, x: CGFloat, base: CGFloat, top: CGFloat, height: CGFloat) -> CGFloat {
        guard r != .zero else { return 0 }
        let a = command(["cmd": "legendInset", "tools": ["x": Double(r.minX), "y": Double(r.minY), "w": Double(r.width), "h": Double(r.height)],
                         "x": Double(x), "base": Double(base), "top": Double(top), "height": Double(height)])
        return (a["left"] as? Double).map { CGFloat($0) - base } ?? 0
    }

    /// One AI-control request run on this chart's session (cz_control): the reply.
    func control(_ req: [String: Any]) -> [String: Any]? {
        RustCore.text(req).flatMap { t in RustCore.object(RustCore.taken(t.withCString { cz_control(handle, $0) })) }
    }

    /// A session command (cz_chart_command, `Session::command`) and its answer.
    func command(_ args: [String: Any]) -> [String: Any] { command(any: args) as? [String: Any] ?? [:] }

    /// `command` for an answer that may be a list.
    func command(any args: [String: Any]) -> Any? {
        guard let req = RustCore.text(args), let t = RustCore.taken(req.withCString({ cz_chart_command(handle, $0) })) else { return nil }
        return try? JSONSerialization.jsonObject(with: Data(t.utf8))
    }

    /// The session's state after mirroring `state` (a Store's `chartState`), as `take` reads it.
    func sessionSnapshot(_ state: String) -> [String: Any] {
        mirrorState(state)
        return control(["command": "snapshot"])?["result"] as? [String: Any] ?? [:]
    }

    /// The chart's input, mirrored when it changed: bars, compare bars, and the rest as the Mac's JSON shapes.
    struct Input {
        var symbol: String
        var interval: Interval
        var bars: [Bar]
        var compares: [CompareSeries]
        var averages: [CoreRecord]
        var studies: [CoreRecord]
        var drawings: [CoreRecord]
        var options: ChartOptions
        var style: CoreRecord
        var layers: [String]
        var hidden: Set<String>
        /// The Volume indicator is on.
        var volume: Bool = true
        /// The core's own list of dividends and earnings (ChartPart.events).
        var events: String
        var nextEarnings: Date?
        /// Placing a drawing: the tool; magnet as it is now (the setting, or ⌘ held).
        var activeTool: DrawingTool?
        var magnetActive: Bool
        /// The symbol's live quote (the extended-hours price line on daily and longer charts).
        var quote: Quote? = nil
        /// The chart's own bars are still to come.
        var loading = false
        /// Why the bars didn't load: a chart without bars says it.
        var loadError: String? = nil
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
        var symbol: String, interval: Interval, compares: [String], averages: [CoreRecord], studies: [CoreRecord]
        var drawings: [CoreRecord], options: ChartOptions, style: CoreRecord, theme: ChartTheme, themeRevision: Int, layers: [String]
        var hidden: Set<String>, events: String, nextEarnings: Date?
        var activeTool: DrawingTool?, magnetActive: Bool, prefs: Int
        var quote: Quote?, loading: Bool, loadError: String?

        init(_ i: Input, prefs: Int) {
            symbol = i.symbol; interval = i.interval; compares = i.compares.map(\.symbol); averages = i.averages
            studies = i.studies; drawings = i.drawings; options = i.options; style = i.style
            theme = ThemeState.shared.current; themeRevision = ThemeState.shared.revision
            layers = i.layers; hidden = i.hidden; nextEarnings = i.nextEarnings
            events = i.events; activeTool = i.activeTool
            magnetActive = i.magnetActive; self.prefs = prefs
            quote = i.quote; loading = i.loading; loadError = i.loadError
        }
    }
    private var key: Key?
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
        for c in i.compares where compareKeys[c.symbol] != BarsKey(c.bars) {
            compareKeys[c.symbol] = BarsKey(c.bars)
            changed = true
            RustCore.withBars(c.bars) { (p: UnsafePointer<Double>?) -> Void in _ = c.symbol.withCString { (s: UnsafePointer<CChar>) -> Int32 in cz_mirror_bars(handle, p, c.bars.count, s) } }
        }
        guard changed else { return }
        // The session recomputes on a state call (new bars included): an empty state when only bars moved (live ticks).
        var text = "{}"
        if k != key {
            key = k; synced = nil
            if prefsText?.changes != pc { prefsText = (pc, LocalPrefs.shared.fileText()) }
            text = Self.stateText(i, prefs: prefsText?.text ?? "{}")
        }
        _ = text.withCString { (p: UnsafePointer<CChar>) -> Int32 in cz_mirror_state(handle, p) }
    }

    /// What `answer` mirrored last; the chart's own state goes in again after it (and it after the chart's).
    private var synced: String?

    /// A session command that only reads, on the Store's chart (`chartState`) as it is now.
    func answer(_ args: [String: Any], state: String) -> [String: Any] {
        if synced != state { mirrorState(state); synced = state }
        return command(args)
    }

    /// Mirrors state given as cz_mirror_state's JSON (only the keys present change).
    func mirrorState(_ text: String) {
        key = nil; synced = nil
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
        setup(symbol: i.symbol, interval: i.interval, prefs: prefs, studies: i.studies, averages: i.averages, drawings: i.drawings,
              compares: i.compares.map(\.symbol), options: i.options, volume: i.volume, style: i.style, layers: i.layers, hidden: i.hidden, [
                "events": i.events, "nextEarnings": i.nextEarnings.map { "\($0.timeIntervalSince1970)" } ?? "null", "clock12": "\(clock12)",
                "activeTool": i.activeTool.map { json($0.name) } ?? "null", "magnetActive": "\(i.magnetActive)", "accent": accent,
                "loading": "\(i.loading)", "loadError": i.loadError.map { json($0) } ?? "null", "quote": quoteJSON(i.quote)])
    }

    /// A chart as the core's session takes it (cz_mirror_state's JSON); `more`: keys with their JSON.
    static func setup(symbol: String, interval: Interval, prefs: String, studies: [CoreRecord], averages: [CoreRecord], drawings: [CoreRecord],
                      compares: [String], options o: ChartOptions, volume: Bool, style: CoreRecord, layers: [String], hidden: Set<String>,
                      _ more: KeyValuePairs<String, String>) -> String {
        let settings: KeyValuePairs<String, String> = [
            "studies": json(studies), "movingAverages": json(averages), "drawings": json(drawings), "compareSymbols": json(compares),
            "logScale": "\(o.log)", "percentScale": "\(o.percent)", "inverted": "\(o.inverted)", "autoScale": "\(o.autoScale)", "volume": "\(volume)"]
        let all: KeyValuePairs<String, String> = [
            "symbol": json(symbol), "interval": json(interval.rawValue), "prefs": prefs, "systemDark": "\(ThemeState.shared.systemDark)",
            "settings": object(settings), "style": json(style), "layers": json(layers), "hidden": json(hidden.sorted()), "locked": "\(o.locked)"]
        return object(Array(all) + Array(more))
    }
    private static func object(_ pairs: some Sequence<(key: String, value: String)>) -> String {
        "{" + pairs.map { "\"\($0.key)\":\($0.value)" }.joined(separator: ",") + "}"
    }

    /// What the next render draws at: size, crosshair, another chart's crosshair time, and the boxes drawing labels keep
    /// clear of (legend, tools over the chart).
    func view(size: CGSize, hover: CGPoint?, sync: Date?, keepouts: [CGRect]) {
        var p = [Double(size.width), Double(size.height), hover.map { Double($0.x) } ?? .nan, hover.map { Double($0.y) } ?? .nan,
                 sync?.timeIntervalSince1970 ?? .nan]
        for r in keepouts { p += [Double(r.minX), Double(r.minY), Double(r.width), Double(r.height)] }
        _ = cz_mirror_view(handle, p, p.count)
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
    /// The context being painted, which measures the core's labels while it renders.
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
