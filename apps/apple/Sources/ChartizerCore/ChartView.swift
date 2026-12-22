import SwiftUI

extension Color {
    init(hex: String) {
        var s = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        if s.count == 3 { s = s.map { "\($0)\($0)" }.joined() }
        let v = UInt64(s, radix: 16) ?? 0x888888
        self.init(red: Double((v >> 16) & 0xFF) / 255, green: Double((v >> 8) & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }
}

// Every color comes from the chart theme (Theme.swift): chrome from its tokens, data colors through `tc`, which maps
// Paper's palette to the theme's and leaves the user's own colors alone.
private var T: ChartTheme { ThemeState.shared.current }
private func tc(_ hex: String) -> Color { T.color(hex) }
/// Legend change text (+1.2% / −0.8%).
private var upColor: Color { Color(hex: T.changeUp) }
private var downColor: Color { tc(T.changeDown) }
private var paper: Color { T.bg }
let compareColors = [Palette.orange, Palette.violet, Palette.cyan, Palette.rose, Palette.aqua, Palette.brown]

struct CompareSeries: Equatable {
    let symbol: String
    let bars: [Bar]
    let colorHex: String
    static func == (a: Self, b: Self) -> Bool {
        a.symbol == b.symbol && a.bars.count == b.bars.count && a.bars.last?.close == b.bars.last?.close
    }
}

struct ChartOptions: Equatable {
    var log = false
    var inverted = false
    var percent = false
    var locked = false
    var autoScale = true
}

/// What a chart keeps between redraws beside its view state; it outlives any single view value.
private final class ChartRef {
    /// A context menu is open: the chart keeps what it showed when it opened, so the menu isn't rebuilt under the
    /// pointer (live ticks and pointer moves used to change its items and close the submenu).
    var menuOpen = false
    var menuObservers: [NSObjectProtocol] = []
    /// The chart mirrored into a core session, whose draw list it paints (ChartDrawList.swift).
    var core: CoreChart?
    /// The finer bars and venue sums being loaded for the session's indicators.
    var extras: Task<Void, Never>?
    /// What a finished gesture has yet to save: the zoom and price scale, and the margin a scroll left.
    var unsaved = (zoom: false, margin: false)
    var saving: Task<Void, Never>?
    /// The saved zooms as this chart last read or wrote them.
    var zooms: [String: Double] = [:]
    /// The pointer's cursor over the chart ("resize", "hand"), as the core names it.
    var cursor: String?
}

#if os(macOS)
@MainActor private var debugPreviewWindows: [NSWindow] = []
#endif

/// Candlestick chart with moving averages, volume, compare lines and drawings, all drawn in one Canvas.
struct ChartView: View {
    var symbol: String = ""
    let bars: [Bar]
    let interval: Interval
    let averages: [MovingAverage]
    /// The Volume indicator is on (removed, the price takes its band).
    var volume: Bool = true
    var events: [ChartEvent] = []
    var compares: [CompareSeries] = []
    var options = ChartOptions()
    var drawings: [Drawing] = []
    var activeTool: DrawingTool?
    var onAddDrawing: (Drawing) -> Void = { _ in }
    var onUpdateDrawing: (Drawing) -> Void = { _ in }
    var onDeleteDrawing: (UUID) -> Void = { _ in }
    var onToolFinished: () -> Void = {}
    var onSetAutoScale: (Bool) -> Void = { _ in }
    /// Hidden legend items: "ma" (all averages), "ma:<id>", "volume", "cmp:<symbol>".
    var hidden: Set<String> = []
    var onToggleHidden: (String) -> Void = { _ in }
    var onRemoveCompare: (String) -> Void = { _ in }
    var onRemoveAllCompares: () -> Void = {}
    var studies: [Study] = []
    /// Visual order on the price chart, back to front (Layers.swift); empty: the shipped order.
    var layers: [String] = []
    var style = Defaults.chartStyle
    var onRemoveStudy: (UUID) -> Void = { _ in }
    /// Pane order and heights can be changed (only on the live chart of a grid).
    var paneEditable = true
    /// An indicator pane got another height or price stretch (nil: fitted).
    var onPane: (UUID, Double?, Double?) -> Void = { _, _, _ in }
    /// Chart grid sync (Grid.swift): another chart's crosshair time, and the visible time range.
    var syncTime: Date? = nil
    var onHoverTime: ((Date?) -> Void)? = nil
    var syncView: ChartViewSync? = nil
    var onViewChange: ((Date, Date) -> Void)? = nil
    /// The saved zooms and hand-set price scales of every chart (Store.zoomBars) and this chart's key in them; what the
    /// session makes of them after a zoom goes back whole, once the gesture has settled.
    var chartID = ""
    var zooms: [String: Double] = [:]
    var onZoomChange: ([String: Double]) -> Void = { _ in }
    /// The next earnings date known when the chart opened (Store.nextEarnings, CellFeed.nextEarnings): its marker is
    /// placed from the first paint, past the last candle. The default view doesn't make room for it (the owner's rule:
    /// a future bubble shows when the chart is panned or zoomed out to it).
    var openingEarnings: Date? = nil
    /// The symbol's live quote: the core draws its extended-hours price as a dotted line on daily and longer charts.
    var quote: Quote? = nil
    /// Bumped when the session moved, or took newly loaded finer bars or venue sums: the chart draws again.
    @StateVar private var redraw = 0
    @StateVar private var studySettings: UUID?
    @Environment(Store.self) private var store

    @StateVar private var hover: CGPoint?
    @StateVar private var pressed = false
    @StateVar private var scrollMonitor: Any?
    @FocusState private var chartFocused: Bool
    @StateVar private var ref = ChartRef()
    @StateVar private var fin: Financials?
    @StateVar private var legendHover: String?
    @StateVar private var showMASettings = false
    @StateVar private var eventPopover: EventPop?

    /// An E / D bubble on screen, as the core placed it (events.rs Spot::to_json).
    struct EventPop: Equatable {
        let spot: [String: Any]
        var kind: String { spot["kind"] as? String ?? "" }
        var date: Date { Date(timeIntervalSince1970: (spot["time"] as? NSNumber)?.doubleValue ?? 0) }
        var anchor: CGPoint { CGPoint(x: (spot["x"] as? NSNumber)?.doubleValue ?? 0, y: (spot["y"] as? NSNumber)?.doubleValue ?? 0) }
        var color: Color { Color(hex: spot["color"] as? String ?? "#787B86") }
        static func == (a: EventPop, b: EventPop) -> Bool { a.kind == b.kind && a.date == b.date && a.anchor == b.anchor }
    }
    @StateVar private var cardSize = CGSize(width: 294, height: 160)

    /// Floating tools over the chart's left edge end at this window x (Mac): legends start past them.
    @Environment(\.legendClearance) private var legendClearance
    @StateVar private var globalOrigin: CGPoint = .zero
    @StateVar private var mainLegendHeight: CGFloat = 40
    @StateVar private var mainLegendWidth: CGFloat = 260
    /// How far a legend spanning `top..<top+height` (chart coordinates) moves right: only when it sits beside the
    /// floating drawing tools.
    private func legendInset(top: CGFloat, height: CGFloat) -> CGFloat {
        let r = legendClearance
        guard r != .zero else { return 0 }
        let a = core.command(["cmd": "legendInset", "tools": ["x": Double(r.minX), "y": Double(r.minY), "w": Double(r.width), "h": Double(r.height)],
                              "x": Double(globalOrigin.x), "base": 8, "top": Double(globalOrigin.y + top), "height": Double(height)])
        return CGFloat(a["left"] as? Double ?? 8) - 8
    }

    /// This device's zone, when it's shown under the chart's own (see ChartTimeZone.second).
    private var secondZone: TimeZone? {
        let s: Store = store
        let zone: String = s.chartTimeZone
        let local: Bool = s.showLocalTime
        let intraday: Bool = interval.isIntraday
        let sym: String = symbol
        return ChartTimeZone.second(zone, symbol: sym, showLocal: local, intraday: intraday)
    }

    var body: some View {
        // The placing preview redraws when magnet mode turns on or off (⌘ pressed without moving the mouse).
        let _ = activeTool != nil ? MagnetState.shared.active : false
        let _ = ThemeState.shared.id
        let _ = ThemeState.shared.revision
        observersD(observersC(observersB(observersA(chartContent))))
    }

    // The body is split in pieces so older compilers (Xcode 26) type-check it in time.
    private var chartContent: some View {
        GeometryReader { geo in
            let _ = redraw
            let parts = parts(geo.size)
            let plot = parts.plot
            let _ = registerCapture(geo.size)
            let shown = legendData(geo.size)
            ZStack(alignment: .topLeading) {
                chartCanvas(size: geo.size)
                    .contentShape(Rectangle())
                    // Here, not on the whole stack: a button inside a double-click area waits out a possible second
                    // click (0.35 s), which the legend's arrow did.
                    // While a drawing tool is picked, two quick taps are two points, not "reset view".
                    .gesture(SpatialTapGesture(count: 2).onEnded { v in
                        gesture(["cmd": "doubleClick", "x": Double(v.location.x), "y": Double(v.location.y)])
                    }, including: activeTool == nil ? .all : .subviews)
                legend(shown)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { mainLegendHeight = $0 }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mainLegendWidth = $0 }
                    .padding(8).padding(.leading, legendInset(top: plot.minY + 8, height: mainLegendHeight)).offset(y: plot.minY)
                paneLegends(shown)
                if let p = eventPopover { eventCard(p, plot: plot) }
                #if os(iOS)
                // The phone has no Delete key: the selected line gets a Remove button.
                if paneEditable, case let sel = core.command(["cmd": "selection"]), let k = sel["series"] as? String {
                    HStack(spacing: 10) {
                        Text(sel["title"] as? String ?? "").font(.callout.weight(.medium)).lineLimit(1)
                        Button(role: .destructive) { select(nil); removeSeries(k) } label: {
                            Label(W("remove"), systemImage: "trash")
                        }
                        Button { select(nil) } label: { Image(systemName: "xmark") }.accessibilityLabel(W("deselect"))
                    }
                    .padding(.horizontal, 14).padding(.vertical, 8)
                    .glassCapsule(interactive: true)
                    .frame(width: plot.width)
                    // Above the volume bars, so a selected volume stays in view.
                    .offset(y: plot.maxY - plot.height * 0.18 - 50)
                }
                #endif
                // The time zone, in the corner under the price axis.
                TimeZoneCornerButton(symbol: symbol, color: T.textColor.opacity(0.8), second: secondZone)
                    .frame(width: parts.axis - 4, height: parts.timeAxis - 4)
                    .offset(x: plot.maxX + 2, y: geo.size.height - parts.timeAxis + 2)
            }
            .background(paper)
            // Where the floating source label (and the scale switches) sit: on the price chart, above indicator panes
            // and the time axis (the core's Chart::source_label_bottom).
            .preference(key: SourceLabelBottomKey.self, value: parts.labelBottom)
            .onGeometryChange(for: CGPoint.self) { $0.frame(in: .global).origin } action: { globalOrigin = $0 }
            .environment(\.colorScheme, T.dark ? .dark : .light)
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                guard !ref.menuOpen else { return }
                if case .active(let p) = phase { hover = p } else { hover = nil }
                if let report = onHoverTime {
                    let at: [String: Any] = ["cmd": "hoverTime", "x": hover.map { Double($0.x) } as Any? ?? NSNull(), "y": hover.map { Double($0.y) } as Any? ?? NSNull()]
                    report((core.command(at)["time"] as? Double).map(Date.init(timeIntervalSince1970:)))
                }
                showCursor(hover.flatMap { core.command(["cmd": "cursorAt", "x": Double($0.x), "y": Double($0.y)])["cursor"] as? String })
            }
            .gesture(DragGesture(minimumDistance: 3)
                .onChanged { g in
                    if !pressed {
                        pressed = true
                        eventPopover = nil
                        gesture(["cmd": "pointerDown", "x": Double(g.startLocation.x), "y": Double(g.startLocation.y), "touch": !Platform.isMac])
                    }
                    gesture(["cmd": "pointerMove", "x": Double(g.location.x), "y": Double(g.location.y)])
                }
                .onEnded { _ in pressed = false; gesture(["cmd": "pointerUp"]) })
            .simultaneousGesture(MagnifyGesture()
                .onChanged { g in
                    gesture(["cmd": "pinch", "x": Double(g.startLocation.x), "y": Double(g.startLocation.y), "magnification": Double(g.magnification)])
                }
                .onEnded { _ in gesture(["cmd": "pinchEnd"]) })
            .onTapGesture { p in
                // The point is placed where the preview showed it.
                view(geo.size)
                gesture(["cmd": "click", "x": Double(p.x), "y": Double(p.y), "touch": !Platform.isMac, "editable": paneEditable,
                         "card": eventPopover?.spot as Any? ?? NSNull()])
            }
            .focusable()
            .focused($chartFocused)
            .focusEffectDisabled()
            #if os(macOS)
            .onDeleteCommand { deleteSelection() }
            #endif
            .onKeyPress(.escape) {
                eventPopover = nil
                _ = core.command(["cmd": "setTool"])
                select(nil)
                onToolFinished()
                return .handled
            }
            .stableContextMenu { chartMenu() }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("chart")
        }
        .onAppear { appeared() }
    }

    private func observersA<V: View>(_ v: V) -> some View {
        v
        .onChange(of: syncView) { _, v in applyView(v) }
        // An agent moved the live chart's session (pan_chart, set_zoom).
        .onChange(of: store.chartMoved) { _, _ in if paneEditable { moved() } }
        // Turning auto off keeps the prices the chart shows; that is saved like a hand-set scale.
        .onChange(of: options.autoScale) { _, _ in recompute(); settle(zoom: true) }
        // Another kind of scale fits itself again (the session's rule).
        .onChange(of: [options.log, options.percent]) { _, _ in
            recompute()
            takeAuto(core.command(["cmd": "scale"])["autoScale"])
        }
    }

    private func observersB<V: View>(_ v: V) -> some View {
        v
        // Event cards opened or closed by an AI agent (show_event_card), on the live chart.
        .onChange(of: store.eventCardRequest) { _, r in
            guard paneEditable, let r else { return }
            if r.hide { eventPopover = nil; return }
            // The core picks the bubble (control::event_card, as on Linux and Windows): of the type asked, the nearest
            // to the date within 4 days; next_earnings without a date: that bubble wherever it is in view.
            let pick = RustCore.call("eventCard", ["spots": markerSpots().map(\.spot), "args": r.args])
            if let spot = pick?["spot"] as? [String: Any] {
                eventPopover = EventPop(spot: spot)
                store.eventCardReply = ["shown": pick?["shown"] as? String ?? ""]
            } else {
                store.eventCardReply = ["missing": pick?["missing"] as? String ?? ""]
            }
        }
        // The card open now (get_state's event_card): closed by a click or Esc too.
        .onChange(of: eventPopover) { _, p in
            guard paneEditable else { return }
            store.eventCardShown = p?.spot["shown"] as? String
        }
    }

    private func observersC<V: View>(_ v: V) -> some View {
        v
        .onDisappear { tearDown() }
        .task(id: symbol) { await loadFinancials() }
        .onChange(of: events.count) { _, _ in Task { await loadFinancials() } }
        .onChange(of: bars.count) { _, _ in recompute() }
        .onChange(of: bars.last?.close) { _, _ in recompute() }
        .onChange(of: averages) { _, _ in recompute() }
        .onChange(of: studies) { _, _ in recompute() }
    }

    private func observersD<V: View>(_ v: V) -> some View {
        v
        // Outputs carry theme colors (volume profile value-area lines).
        .onChange(of: ThemeState.shared.id) { _, _ in recompute() }
        .onChange(of: events.count) { _, _ in recompute() }
        .onChange(of: compares) { _, _ in recompute() }
    }

    // MARK: Interaction

    /// Time sync: tell the grid which time range is visible, and follow the range another chart reports.
    private func reportView() {
        guard let report = onViewChange, !bars.isEmpty else { return }
        let r = core.command(["cmd": "viewTimes"])
        if let a = r["start"] as? Double, let b = r["end"] as? Double {
            report(Date(timeIntervalSince1970: a), Date(timeIntervalSince1970: b))
        }
    }

    private func applyView(_ v: ChartViewSync?) {
        guard let v, bars.count > 1 else { return }
        let r = core.command(["cmd": "showTimes", "start": v.start.timeIntervalSince1970, "end": v.end.timeIntervalSince1970])
        if r["moved"] as? Bool == true { redraw += 1; settle(zoom: true) }
    }

    /// This chart's saved candle width and price scale: the first time, and when set from outside (an agent, undo, sync).
    private func restoreZoom() {
        guard zooms != ref.zooms, !ref.unsaved.zoom else { return }
        ref.zooms = zooms
        _ = core.command(["cmd": "setCandleWidth", "chart": chartID, "zoom": zooms])
    }

    /// The session's view moved: the chart draws again, and a synced grid follows.
    private func moved() { redraw += 1; reportView() }

    /// A gesture's command (pointer.rs) and what it changed that the Store keeps.
    private func gesture(_ command: [String: Any]) {
        core.mirror(coreInput)
        let r = core.command(command)
        if r["closeCard"] as? Bool == true { eventPopover = nil }
        if let spot = r["event"] as? [String: Any] { eventPopover = EventPop(spot: spot) }
        if let v = r["drawing"] as? [String: Any], let d = (try? JSONSerialization.data(withJSONObject: v)).flatMap({ try? JSONDecoder().decode(Drawing.self, from: $0) }) {
            if r["placed"] as? Bool == true { onAddDrawing(d) } else { onUpdateDrawing(d) }
        }
        if r["placed"] as? Bool == true { onToolFinished() }
        if let p = r["pane"] as? [String: Any], let id = (p["id"] as? String).flatMap(UUID.init(uuidString:)) {
            onPane(id, p["height"] as? Double, p["scale"] as? Double)
        }
        takeAuto(r["auto"])
        settle(zoom: r["zoom"] as? Bool == true, margin: r["margin"] as? Bool == true)
        moved()
    }

    private func takeAuto(_ v: Any?) {
        if let auto = v as? Bool, auto != options.autoScale { onSetAutoScale(auto) }
    }

    /// Saves the zoom, the price scale and the margin a scroll left once the gestures pause.
    private func settle(zoom: Bool = false, margin: Bool = false) {
        guard zoom || margin else { return }
        ref.unsaved = (ref.unsaved.zoom || zoom, ref.unsaved.margin || margin)
        ref.saving?.cancel()
        ref.saving = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { save() }
        }
    }

    private func save() {
        let what = ref.unsaved
        ref.unsaved = (false, false)
        if what.zoom, let z = core.command(["cmd": "candleWidth", "chart": chartID, "zoom": store.zoomBars])["zoom"] as? [String: Double] {
            ref.zooms = z
            onZoomChange(z)
        }
        // The empty bars left past the newest candle are the right margin of every chart, a stored setting.
        if what.margin, paneEditable, let p = core.command(["cmd": "keepMargin"])["prefs"] as? [String: Any], let m = p["chart.rightMargin"] as? Int {
            store.keepMargin(m)
        }
    }

    private func installScrollMonitor() {
        #if os(macOS)
        if scrollMonitor != nil { return }
        scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
            // Only scrolls aimed at a chart window: the hover point can be stale while another window (Settings, a
            // sheet) lies over the chart, and the wheel over that window must scroll that window.
            guard hover != nil, WindowTracker.id(of: e.window) != nil else { return e }
            let r = core.command(["cmd": "wheel", "dx": Double(e.scrollingDeltaX), "dy": Double(e.scrollingDeltaY), "precise": e.hasPreciseScrollingDeltas])
            settle(zoom: r["zoom"] as? Bool == true, margin: r["margin"] as? Bool == true)
            if r["moved"] as? Bool == true { moved() }
            return r["moved"] as? Bool == true ? nil : e
        }
        #endif
    }

    /// Selects an indicator, moving average or compare by its legend key (nil: none).
    private func select(_ key: String?) {
        _ = core.command(["cmd": "selectSeries", "key": key as Any? ?? NSNull()])
        redraw += 1
    }

    private func showCursor(_ kind: String?) {
        #if os(macOS)
        guard kind != ref.cursor else { return }
        if ref.cursor != nil { NSCursor.pop() }
        ref.cursor = kind
        if let kind { (kind == "resize" ? NSCursor.resizeUpDown : NSCursor.pointingHand).push() }
        #endif
    }

    /// Closes the indicator's settings if they're open and ends any edit, then removes it.
    private func removeStudySafely(_ id: UUID) {
        if studySettings == id { studySettings = nil }
        removeAfterEditing { onRemoveStudy(id) }
    }

    /// Delete / Backspace: the selected drawing, or the selected indicator, moving average or compare.
    private func deleteSelection() {
        let sel = core.command(["cmd": "selection"])
        if let d = (sel["drawing"] as? String).flatMap(UUID.init(uuidString:)) { onDeleteDrawing(d); redraw += 1; return }
        guard paneEditable, let k = sel["series"] as? String else { return }
        select(nil)
        removeSeries(k)
    }

    private func removeSeries(_ k: String) {
        if k.hasPrefix("st:"), let id = UUID(uuidString: String(k.dropFirst(3))) { removeStudySafely(id) }
        else if k.hasPrefix("ma:"), let id = UUID(uuidString: String(k.dropFirst(3))) { store.movingAverages.removeAll { $0.id == id } }
        else if k.hasPrefix("cmp:") { onRemoveCompare(String(k.dropFirst(4))) }
        else if k == "volume" || k == "ma" { if k == "ma" { showMASettings = false }; removeAfterEditing { store.removeBuiltin(k) } }
    }

    /// Hands the session what changed (it recomputes what is drawn, hit and named); timed into the frame bench.
    private func recompute() {
        ChartCaptures.shared.timedData { core.mirror(coreInput) }
        loadExtras()
    }

    /// Loads what the session's volume profiles and net dollar volume need beside the bars, when it lacks it or has it
    /// from a while ago (`Session::extras_request`), then draws with it.
    private func loadExtras() {
        guard ref.extras == nil else { return }
        let request = core.command(["cmd": "extrasRequest"])
        guard let sym = request["symbol"] as? String else { return }
        ref.extras = Task { @MainActor in
            let ticket = await RustRoute.extras(request, symbol: sym)
            ref.extras = nil
            guard let ticket, !Task.isCancelled else { return }
            if core.command(["cmd": "takeExtras", "ticket": ticket])["ok"] as? Bool == true { redraw += 1 }
            // The chart may have moved on to another symbol or timeframe meanwhile.
            loadExtras()
        }
    }

    // MARK: Drawing

    /// The chart's parts at this size, as the session lays them out ("parts").
    private struct Parts { var plot: CGRect, axis: CGFloat, timeAxis: CGFloat, labelBottom: CGFloat }
    private func parts(_ size: CGSize) -> Parts {
        core.mirror(coreInput)
        restoreZoom()
        let r = core.command(["cmd": "parts", "w": Double(size.width), "h": Double(size.height)])
        let p = r["plot"] as? [Double] ?? [0, 0, 0, 0]
        func n(_ k: String) -> CGFloat { CGFloat(r[k] as? Double ?? 0) }
        return Parts(plot: CGRect(x: p[0], y: p[1], width: p[2], height: p[3]), axis: n("axis"), timeAxis: n("timeAxis"), labelBottom: n("sourceLabelBottom"))
    }

    /// The chart's core session (made on first use).
    private var core: CoreChart {
        if let c = ref.core { return c }
        let c = CoreChart(dark: T.dark)
        ref.core = c
        return c
    }

    /// What the session is told the chart shows (it recomputes only when this or the bars change).
    private var coreInput: CoreChart.Input {
        CoreChart.Input(symbol: symbol, interval: interval, bars: bars, compares: compares, averages: averages, studies: studies,
                        drawings: drawings, options: options, style: style, theme: T, layers: layers, hidden: hidden, volume: volume,
                        events: events, nextEarnings: nextEarnings, quarterly: fin?.quarterly ?? [],
                        zone: chartCalendar.timeZone, secondZone: secondZone, activeTool: activeTool,
                        magnetActive: MagnetState.shared.active, quote: liveQuote)
    }

    /// The quote handed to the core. Debug hook: CHARTIZER_FAKE_EXT=<percent> stands in an after-hours quote that
    /// far above the last close (captures of the extended-hours price line).
    private var liveQuote: Quote? {
        guard let pct = Self.fakeExt, let last = bars.last else { return quote }
        let t = last.time.timeIntervalSince1970
        return Quote(price: last.close, previousClose: last.open, ext: (last.close * (1 + pct / 100) * 100).rounded() / 100, extLabel: "post",
                     time: t, extTime: t + 3600, session: "post")
    }
    private static let fakeExt: Double? = ProcessInfo.processInfo.environment["CHARTIZER_FAKE_EXT"].flatMap(Double.init)

    /// The chart: the core session's draw list, painted with this platform's text and paths (ChartDrawList.swift).
    private func draw(_ ctx: GraphicsContext, size: CGSize) {
        core.mirror(coreInput)
        if paneEditable { CoreChart.live = core }
        view(size)
        core.paint(ctx)
    }

    /// Hands the session the view it draws next: its size, the crosshair, and what drawing labels keep clear of (the
    /// legend, and the Mac's floating drawing tools, in this chart's coordinates).
    private func view(_ size: CGSize) {
        let top = CGFloat((core.command(["cmd": "plotRect"])["y"] as? Double) ?? 0) + 8
        var keepouts = [CGRect(x: 8 + legendInset(top: top, height: mainLegendHeight), y: top, width: mainLegendWidth, height: mainLegendHeight)]
        if legendClearance != .zero { keepouts.append(legendClearance.offsetBy(dx: -globalOrigin.x, dy: -globalOrigin.y)) }
        core.view(size: size, hover: hover, sync: hover == nil ? syncTime : nil, keepouts: keepouts)
    }

    /// An indicator's legend row (inside the main legend, or at the top of its pane), with its settings popover.
    @ViewBuilder private func studyLegendRow(_ row: [String: Any]) -> some View {
        if let st = studies.first(where: { "st:\($0.id)" == row["key"] as? String }) {
            legendRow(row)
                .popover(isPresented: Binding(get: { studySettings == st.id }, set: { if !$0 { studySettings = nil } }), arrowEdge: .bottom) {
                    #if os(iOS)
                    NavigationStack {
                        StudySettings(id: st.id).environment(store)
                            .navigationTitle(st.kind.rawValue).navigationBarTitleDisplayMode(.inline)
                            .toolbar { Button(W("done")) { studySettings = nil } }
                    }
                    #else
                    StudySettings(id: st.id).environment(store)
                    #endif
                }
        }
    }

    /// Each indicator pane's row, at the top of its pane.
    private func paneLegends(_ v: [String: Any]) -> some View {
        ForEach(Array(Self.rows(v["panes"]).enumerated()), id: \.offset) { _, r in
            let top = CGFloat((r["y"] as? NSNumber)?.doubleValue ?? 0)
            studyLegendRow(r)
                .font(.system(size: 11).monospacedDigit())
                .padding(.leading, 8 + legendInset(top: top + 3, height: 18))
                .offset(y: top + 3)
        }
    }

    /// Calendar for chart times: the chosen zone intraday; daily and longer bars in exchange time, so each keeps
    /// its session's date.
    private var chartCalendar: Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = interval.isIntraday ? ChartTimeZone.zone(store.chartTimeZone, symbol: symbol) : ChartTimeZone.exchangeZone(symbol)
        return c
    }

    private static let markerR: CGFloat = 8

    /// Earnings data for marker colors and the upcoming-earnings marker. Only for symbols that have E/D events
    /// (stocks); FinancialsProvider caches per symbol.
    private func appeared() {
        // Debug hook for window captures: CHARTIZER_POPOVER=ma opens the moving-average settings, or an indicator's
        // short name (RSI, MACD…) opens its settings, a few seconds after launch.
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_POPOVER"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 6) {
                #if os(macOS)
                // In a window of its own, which window captures can find (a popover of a hidden copy isn't drawn).
                let content: AnyView
                switch p {
                case "style": content = AnyView(ChartStyleSettings())
                case "timezone": content = AnyView(TimeZonePicker(symbol: symbol).frame(width: 340, height: 440))
                case "grid": content = AnyView(GridPanel(windowID: store.liveWindow))
                case "ma": content = AnyView(ScrollView { MovingAverageEditor() }.frame(height: 620))
                default:
                    if let st = studies.first(where: { $0.kind.short.lowercased() == p.lowercased() }) {
                        content = AnyView(StudySettings(id: st.id))
                    } else {
                        content = AnyView(Text("No \(p)"))
                    }
                }
                let w = NSWindow(contentViewController: NSHostingController(rootView: content.environment(store)))
                w.title = "Settings preview"; w.isReleasedWhenClosed = false; w.orderFront(nil)
                debugPreviewWindows.append(w)
                #else
                if p == "ma" { showMASettings = true } else { studySettings = studies.first { $0.kind.short.lowercased() == p.lowercased() }?.id }
                #endif
            }
        }
        // Debug hook for chart captures: CHARTIZER_HOVER=x,y puts the crosshair at that point of the chart.
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_HOVER"]?.split(separator: ",").compactMap({ Double($0) }), p.count == 2 {
            hover = CGPoint(x: p[0], y: p[1])
        }
        debugSelectHooks()
        recompute(); installScrollMonitor(); watchMenus()
    }

    /// Debug hooks for captures without clicks, 5 s after the chart appears (it has its data then):
    /// CHARTIZER_SELECT=line|volume selects the front-most line, or the volume bars, as Linux's CHARTIZER_CHART_MENU=line and Android's select_series do;
    /// CHARTIZER_CARD=earnings|dividend|upcoming opens the card of the latest bubble of that kind in view.
    private func debugSelectHooks() {
        let env = ProcessInfo.processInfo.environment
        guard paneEditable, env["CHARTIZER_SELECT"] != nil || env["CHARTIZER_CARD"] != nil else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            if let what = env["CHARTIZER_SELECT"] {
                let keys = Self.rows(core.command(["cmd": "layers"])["items"]).compactMap { $0["key"] as? String }
                if let k = keys.first(where: { ($0 == "volume") == (what == "volume") }) { select(k); chartFocused = true }
            }
            if let kind = env["CHARTIZER_CARD"] {
                eventPopover = markerSpots().filter { $0.kind == kind }.max { $0.date < $1.date }
            }
        }
    }

    /// The chart itself, in one Canvas (timed with CHARTIZER_FRAME_BENCH).
    private func chartCanvas(size: CGSize) -> some View {
        Canvas(rendersAsynchronously: false) { (ctx: inout GraphicsContext, _: CGSize) in
            ChartCaptures.shared.timed { draw(ctx, size: size) }
            if !bars.isEmpty { ChartCaptures.shared.notePaint() }
        }
    }

    /// Lets window captures draw this chart's canvas offscreen (ChartCaptures): the same `draw`, at the view's size.
    private func registerCapture(_ size: CGSize) {
        let view = self
        ChartCaptures.shared.set(ref) { (scale: CGFloat) -> (image: CGImage, frame: CGRect)? in
            let canvas = Canvas(rendersAsynchronously: false) { ctx, _ in ChartCaptures.shared.timed { view.draw(ctx, size: size) } }
                .frame(width: size.width, height: size.height)
                .background(paper)
                .environment(\.colorScheme, T.dark ? .dark : .light)
            let r = ImageRenderer(content: canvas)
            r.scale = scale
            guard let img = r.cgImage else { return nil }
            return (img, CGRect(origin: view.globalOrigin, size: size))
        }
    }

    private func tearDown() {
        ref.saving?.cancel()
        save()
        ChartCaptures.shared.remove(ref)
        ref.menuObservers.forEach { NotificationCenter.default.removeObserver($0) }; ref.menuObservers = []
        #if os(macOS)
        if let m = scrollMonitor { NSEvent.removeMonitor(m); scrollMonitor = nil }
        showCursor(nil)
        #endif
    }

    private func loadFinancials() async {
        guard fin == nil, !symbol.isEmpty, !events.isEmpty else { return }
        fin = try? await FinancialsProvider.shared.load(symbol)
    }

    /// The next earnings date: the financials' once loaded, else the one the chart opened with.
    private var nextEarnings: Date? { store.showEvents ? fin.map(\.nextEarnings) ?? openingEarnings : nil }

    /// Every E / D bubble on screen, as the core draws them.
    private func markerSpots() -> [EventPop] {
        core.mirror(coreInput)
        return (core.command(any: ["cmd": "eventSpots"]) as? [[String: Any]] ?? []).map(EventPop.init(spot:))
    }

    /// The event's card: above its bubble, outlined in the bubble's color, with a tail pointing at it. It stays
    /// inside the price plot; near an edge the card shifts and the tail stays on the bubble.
    @ViewBuilder private func eventCard(_ open: EventPop, plot: CGRect) -> some View {
        // Where the bubble is now: the card follows it as the chart pans or zooms, and hides while it is out of view.
        if let p = markerSpots().first(where: { $0.kind == open.kind && $0.date == open.date }) {
            eventCardBody(p, plot: plot)
        }
    }

    @ViewBuilder private func eventCardBody(_ p: EventPop, plot: CGRect) -> some View {
        let w = cardSize.width, h = cardSize.height, tail: CGFloat = 7
        let x = min(max(p.anchor.x - w / 2, plot.minX + 4), max(plot.maxX - w - 4, plot.minX + 4))
        let y = max(p.anchor.y - Self.markerR - 4 - tail - h, plot.minY + 4)
        let tailX = min(max(p.anchor.x - x, 14), w - 14)
        EventDetailView(spot: p.spot, symbol: symbol)
            .fixedSize()
            .background(EventCardShape(tailX: tailX, tail: tail).fill(paper).shadow(color: .black.opacity(0.18), radius: 6, y: 2))
            .overlay(EventCardShape(tailX: tailX, tail: tail).stroke(p.color, lineWidth: 1.5))
            .onGeometryChange(for: CGSize.self) { $0.size } action: { cardSize = $0 }
            .contentShape(Rectangle())
            .onTapGesture {}                    // clicks inside the card don't reach the chart
            .offset(x: x, y: y)
            .transition(.opacity)
    }

    // MARK: Legend

    static func rows(_ v: Any?) -> [[String: Any]] { v as? [[String: Any]] ?? [] }

    /// The legend as the core words it (legend_rows.rs): the first line, the rows with their values and buttons, the
    /// panes', the compared symbols and the events of the bar under the pointer.
    private func legendData(_ size: CGSize) -> [String: Any] {
        guard !bars.isEmpty else { return [:] }
        core.mirror(coreInput)
        var req: [String: Any] = ["cmd": "legendRows", "size": [Double(size.width), Double(size.height)], "editable": paneEditable]
        if let h = hover { req["hover"] = [Double(h.x), Double(h.y)] }
        return core.command(req)
    }

    /// Texts beside each other: [text, color or null, dimmed].
    private func runs(_ v: Any?) -> some View {
        ForEach(Array((v as? [[Any]] ?? []).enumerated()), id: \.offset) { _, r in
            Text(r.first as? String ?? "")
                .foregroundStyle((r.count > 1 ? r[1] as? String : nil).map { AnyShapeStyle(tc($0)) }
                    ?? (r.last as? Bool == true ? AnyShapeStyle(.secondary) : AnyShapeStyle(T.textColor)))
        }
    }

    @ViewBuilder private func legend(_ v: [String: Any]) -> some View {
        if let head = v["head"] as? [String: Any] {
            let rows = Self.rows(v["rows"]), fold = v["fold"] as? [String: String] ?? [:]
            // The indicator rows fold to a count (the chevron under them), as one setting for every chart.
            let folded = store.legendFolded && !rows.isEmpty
            VStack(alignment: .leading, spacing: 3) {
                // What the chart is is shortened first when the chart is narrow.
                HStack(spacing: 6) { runs(head["runs"]) }.lineLimit(1).truncationMode(.middle).allowsHitTesting(false)
                if !folded {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                        switch r["key"] as? String ?? "" {
                        case "ma": averagesLegendRow(r)
                        case "volume": legendRow(r)
                        default: studyLegendRow(r)
                        }
                    }
                }
                if !rows.isEmpty {
                    let tip = fold[folded ? "show" : "hide"] ?? ""
                    Button { withAnimation(.snappy(duration: 0.15)) { store.legendFolded.toggle() } } label: {
                        HStack(spacing: 4) {
                            Image(systemName: folded ? "chevron.down" : "chevron.up").font(.system(size: 9, weight: .semibold))
                            if folded { Text(fold["count"] ?? "").font(.system(size: 11)) }
                        }
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6).padding(.vertical, 3)
                        .background(RoundedRectangle(cornerRadius: 4).fill(Color(hex: T.hover).opacity(folded ? 1 : 0.6)))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip(tip)
                    .accessibilityLabel(tip)
                }
                ForEach(Array(Self.rows(v["compares"]).enumerated()), id: \.offset) { _, r in legendRow(r) }
                ForEach(v["events"] as? [String] ?? [], id: \.self) { Text($0) }
            }
            .font(.system(size: 12).monospacedDigit())
            .foregroundColor(T.textColor)
        }
    }

    private func averagesLegendRow(_ r: [String: Any]) -> some View {
        legendRow(r)
            .popover(isPresented: $showMASettings, arrowEdge: .bottom) {
                let editor = MovingAverageEditor(isHidden: { hidden.contains("ma:\($0)") }, toggleHidden: { onToggleHidden("ma:\($0)") })
                    .environment(store)
                #if os(iOS)
                NavigationStack {
                    editor.navigationTitle(W("movingAverages")).navigationBarTitleDisplayMode(.inline)
                        .toolbar { Button(W("done")) { showMASettings = false } }
                }
                #else
                ScrollView { editor }.frame(maxHeight: 620)
                #endif
            }
    }

    /// A legend line: its title and values, and its buttons (hide, move, settings, remove) on hover. Hidden items stay,
    /// greyed out.
    private func legendRow(_ r: [String: Any]) -> some View {
        let key = r["key"] as? String ?? "", isHidden = r["hidden"] as? Bool == true
        let buttons = Self.rows(r["buttons"]), dot = r["dot"] as? String
        return HStack(spacing: 6) {
            HStack(spacing: 6) {
                if let dot { Circle().fill(tc(dot)).frame(width: 8, height: 8) }
                Text(r["title"] as? String ?? "").fontWeight(dot == nil ? .regular : .medium)
                    .foregroundStyle(dot == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(T.textColor))
                ForEach(Array(Self.rows(r["values"]).enumerated()), id: \.offset) { _, x in
                    Text(x["text"] as? String ?? "").foregroundColor((x["color"] as? String).map { tc($0) } ?? T.textColor)
                        .opacity(x["dim"] as? Bool == true ? 0.35 : 1)
                        .help(x["name"] as? String ?? "")
                }
                if let note = r["note"] as? String { Text(note).foregroundStyle(.secondary).help(r["noteDetail"] as? String ?? "") }
            }
            .opacity(isHidden ? 0.4 : 1)
            if legendHover == key || isHidden {
                HStack(spacing: 4) {
                    ForEach(Array(buttons.enumerated()), id: \.offset) { _, b in
                        let tip = b["tip"] as? String ?? ""
                        Button { runLegendMenu(key, b["id"] as? String ?? "") } label: { Image(systemName: Self.legendIcon(b["icon"] as? String)) }
                            .help(tip).accessibilityLabel(tip)
                    }
                }
                .buttonStyle(.borderless).foregroundStyle(T.textColor)
                .padding(.horizontal, 6).padding(.vertical, 2)
                .glassCapsule(interactive: true)
            }
        }
        .padding(.vertical, 1).padding(.trailing, 4)
        .background(RoundedRectangle(cornerRadius: 4).fill(legendHover == key ? Color(hex: T.hover) : .clear))
        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color.accentColor.opacity(r["selected"] as? Bool == true ? 0.8 : 0), lineWidth: 1.5))
        .contentShape(Rectangle())
        .onHover { legendHover = $0 ? key : (legendHover == key ? nil : legendHover) }
        .stableContextMenu { legendMenu(key) }
        #if os(macOS)
        // A click selects the line (Delete removes it); the buttons on the row still work.
        .simultaneousGesture(TapGesture().onEnded {
            guard paneEditable, key.hasPrefix("st:") || key.hasPrefix("cmp:") || key == "volume" else { return }
            select(key); chartFocused = true
        })
        #endif
        #if os(iOS)
        // No hover on the phone: a tap on a legend line opens its settings.
        .highPriorityGesture(TapGesture().onEnded { runLegendMenu(key, "settings") },
                             including: buttons.contains { $0["id"] as? String == "settings" } ? .all : .subviews)
        #endif
    }

    /// This system's symbol for one of the core's row buttons (menus.rs `legend_buttons`).
    private static func legendIcon(_ name: String?) -> String {
        switch name {
        case "eye": "eye"
        case "eye.slash": "eye.slash"
        case "up": "chevron.up"
        case "down": "chevron.down"
        case "gear": "gearshape"
        default: "xmark"
        }
    }

    /// A menu's items from the core, told first what the chart shows now: the iPhone builds a row's menu with the row,
    /// before the frame that would tell it (a compare just hidden still offered "Hide"). Costs nothing when nothing changed.
    private func menuItems(_ request: [String: Any]) -> [[String: Any]] {
        core.mirror(coreInput)
        return core.command(request)["items"] as? [[String: Any]] ?? []
    }

    /// A legend line's right-click (long-press) menu (menus.rs `legend`).
    private func legendMenu(_ key: String) -> [MenuEntry] {
        CoreMenuItems.entries(menuItems(["cmd": "legendMenu", "key": key, "editable": paneEditable])) { runLegendMenu(key, $0) }
    }

    /// Runs a legend menu's item, or a row's button, by its id.
    private func runLegendMenu(_ key: String, _ id: String) {
        let st = studies.first { "st:\($0.id)" == key }
        switch id {
        case "paneUp", "paneDown":
            if let st { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(st.id, by: id == "paneUp" ? -1 : 1) } }
        case "settings": if let st { studySettings = st.id } else { showMASettings = true }
        case "toggleHidden": onToggleHidden(key.hasPrefix("ma:") ? "ma" : key)
        default: runChartMenu(id)
        }
    }

    /// The chart's right-click menu (menus.rs `chart`, from the session: what's under the pointer), built when it
    /// opens. Over a legend line, that line's menu (the chart's menu catcher sits above the legend on the Mac).
    private func chartMenu() -> [MenuEntry] {
        if let k = legendHover { let lm = legendMenu(k); if !lm.isEmpty { return lm } }
        var req: [String: Any] = ["cmd": "chartMenu", "editable": paneEditable]
        if let h = hover { req["x"] = Double(h.x); req["y"] = Double(h.y) }
        return CoreMenuItems.entries(menuItems(req)) { runChartMenu($0) }
    }

    /// Runs a chart-menu item by its id ("layer:<move>:<key>", "remove:<key>", "anchorVwap:<time>" carry their argument).
    private func runChartMenu(_ id: String) {
        let parts = id.split(separator: ":", maxSplits: 1).map(String.init)
        let arg = parts.count > 1 ? parts[1] : ""
        switch parts[0] {
        case "deleteDrawing": deleteSelection()
        case "layer":
            let mk = arg.split(separator: ":", maxSplits: 1).map(String.init)
            if mk.count == 2, let mv = LayerMove(rawValue: mk[0]) { store.moveLayer(mk[1], mv) }
        case "layerReset": store.layerOrder = []
        case "remove": removeSeries(arg)
        case "resetView": gesture(["cmd": "resetView"])
        case "anchorVwap": if let t = Double(arg) { store.addAnchoredVWAP(at: Date(timeIntervalSince1970: t)) }
        case "priceUp": withAnimation(.easeInOut(duration: 0.2)) { store.movePane(nil, by: -1) }
        case "priceDown": withAnimation(.easeInOut(duration: 0.2)) { store.movePane(nil, by: 1) }
        case "clearCompares": onRemoveAllCompares()
        default: break
        }
    }

    /// Mac: notes when a menu opens and closes (see ChartRef.menuOpen).
    private func watchMenus() {
        #if os(macOS)
        guard ref.menuObservers.isEmpty else { return }
        let r = ref
        ref.menuObservers = [
            NotificationCenter.default.addObserver(forName: NSMenu.didBeginTrackingNotification, object: nil, queue: .main) { _ in r.menuOpen = true },
            NotificationCenter.default.addObserver(forName: NSMenu.didEndTrackingNotification, object: nil, queue: .main) { _ in r.menuOpen = false },
        ]
        #endif
    }

}

func fmt(_ v: Double) -> String {
    // Below 1, keep about 4 significant digits (0.02384, 0.00001234), like a typical tick size.
    let a = abs(v)
    // Market caps and other huge values: 1.726T, 312.4B.
    if a >= 1e9, a.isFinite {
        let (div, unit) = a >= 1e12 ? (1e12, "T") : (1e9, "B")
        return (v < 0 ? "-" : "") + String(format: a / div >= 100 ? "%.1f%@" : "%.3f%@", a / div, unit)
    }
    let d = a >= 1 || a == 0 || !a.isFinite ? 2 : min(10, max(4, 3 - Int(floor(log10(a)))))
    return v.formatted(.number.precision(.fractionLength(d)))
}

func pct(_ v: Double) -> String { String(format: "%+.2f%%", v) }

func compact(_ v: Double) -> String {
    let a = abs(v), sign = v < 0 ? "-" : ""
    switch a {
    case 1e12...: return sign + String(format: "%.2fT", a / 1e12)
    case 1e9...: return sign + String(format: "%.2fB", a / 1e9)
    case 1e6...: return sign + String(format: "%.2fM", a / 1e6)
    case 1e3...: return sign + String(format: "%.1fK", a / 1e3)
    default: return String(format: "%.0f", v)
    }
}

/// The Command Line Tools toolchain on this Mac lacks the SwiftUI @State macro plugin; this alias avoids it.
typealias StateVar<Value> = SwiftUI.State<Value>

/// Card with a tail at the bottom (`tailX` from the left) pointing down at an event bubble.
struct EventCardShape: Shape {
    var tailX: CGFloat
    var tail: CGFloat
    func path(in r: CGRect) -> Path {
        let body = CGRect(x: r.minX, y: r.minY, width: r.width, height: r.height)
        var p = Path(roundedRect: body, cornerRadius: 8)
        var t = Path()
        t.move(to: CGPoint(x: r.minX + tailX - tail, y: body.maxY - 0.5))
        t.addLine(to: CGPoint(x: r.minX + tailX, y: body.maxY + tail))
        t.addLine(to: CGPoint(x: r.minX + tailX + tail, y: body.maxY - 0.5))
        p.addPath(t)
        return p.normalized()
    }
}

/// How far above a chart's bottom edge the floating source label's bottom sits (the core's
/// Chart::source_label_bottom). In a grid the last chart's value wins (the bottom-right one, whose row has the window's
/// scale switches).
struct SourceLabelBottomKey: PreferenceKey {
    static let defaultValue: CGFloat? = nil
    static func reduce(value: inout CGFloat?, nextValue: () -> CGFloat?) { value = nextValue() ?? value }
}
