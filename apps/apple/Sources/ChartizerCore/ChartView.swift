import SwiftUI

extension Color {
    init(hex: String) {
        var s = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        if s.count == 3 { s = s.map { "\($0)\($0)" }.joined() }
        let v = UInt64(s, radix: 16) ?? 0x888888
        self.init(red: Double((v >> 16) & 0xFF) / 255, green: Double((v >> 8) & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }
}

// Every color comes from the chart theme: the chrome's from its tokens, a row's from the core's answer.
private var T: ChartTheme { ThemeState.shared.current }
private var paper: Color { T.bg }

/// What a chart keeps between redraws beside its view state; it outlives any single view value.
private final class ChartRef {
    /// A context menu is open: the chart keeps what it showed when it opened, so the menu isn't rebuilt under the
    /// pointer (live ticks and pointer moves used to change its items and close the submenu).
    var menuOpen = false
    var menuObservers: [NSObjectProtocol] = []
    /// Where the pointer (or a finger held still) is on the chart.
    var hover: CGPoint?
    /// What the core was last told that covers the chart.
    var keepouts: [CGRect] = []
    /// The pointer's cursor over the chart ("resize", "hand"), as the core names it.
    var cursor: String?
    /// A touch on the chart: held still it shows the crosshair (`hold` waits for that), which then follows the finger
    /// (`crossing`). `crossed`: this touch showed it, so its end is no tap.
    var touching = false, crossing = false, crossed = false
    var hold: Task<Void, Never>?
    /// The chart's words for a screen reader, due to be read again.
    var speaking: Task<Void, Never>?
    /// Where the legend's rows are (window coordinates): a long press there opens the row's menu.
    var legendRows: [String: CGRect] = [:]
}

#if os(macOS)
@MainActor private var debugPreviewWindows: [NSWindow] = []
#endif

/// A chart of the core's: its draw list in one Canvas, the legend, the event card and the menus over it as views, and
/// the pointer, touch and keys handed on to it (pointer.rs).
struct ChartView: View {
    let chart: CoreChart
    /// Its place in the window.
    let index: Int
    /// It is its window's active chart: the drawing tools, the keys and what an agent asks for are about it.
    let editable: Bool
    @StateVar private var studySettings: String?
    /// The chart in words (session.rs `spoken`).
    @StateVar private var spoken = ""
    @Environment(Store.self) private var store

    /// A pointer is over the chart (the Mac, an iPad's trackpad).
    @StateVar private var pointerIn = false
    @GestureState private var touching = false
    @StateVar private var pressed = false
    @StateVar private var scrollMonitor: Any?
    @FocusState private var chartFocused: Bool
    @StateVar private var ref = ChartRef()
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
        chart.legendInset(tools: legendClearance, x: globalOrigin.x, base: 8, top: globalOrigin.y + top, height: height)
    }

    var body: some View {
        observers(chartContent)
    }

    // The body is split in pieces so older compilers (Xcode 26) type-check it in time.
    private var chartContent: some View {
        GeometryReader { geo in
            // (The theme's colors too: the core tells no redraw for the system's own light and dark.)
            let _ = (chart.drawn, ThemeState.shared.revision)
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
                    }, including: tool == nil ? .all : .subviews)
                let inset = legendInset(top: plot.minY + 8, height: mainLegendHeight)
                legend(shown)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { mainLegendHeight = $0 }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mainLegendWidth = $0 }
                    // Clear of the price axis.
                    .frame(maxWidth: max(plot.maxX - inset - 12, 0), alignment: .leading)
                    .padding(8).padding(.leading, inset).offset(y: plot.minY)
                paneLegends(shown)
                if let p = eventPopover { eventCard(p, plot: plot) }
                #if os(iOS)
                // The phone has no Delete key: the selected line gets a Remove button.
                if editable, case let sel = chart.command(["cmd": "selection"]), let k = sel["series"] as? String {
                    HStack(spacing: 10) {
                        Text(sel["title"] as? String ?? "").font(.callout.weight(.medium)).lineLimit(1)
                        Button(role: .destructive) { runMenu("remove:\(k)") } label: {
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
                TimeZoneCornerButton(color: T.textColor.opacity(0.8), texts: parts.corner)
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
                if case .active(let p) = phase { pointerIn = true; setHover(p) } else { pointerIn = false; setHover(nil) }
                showCursor(ref.hover.flatMap { chart.command(["cmd": "cursorAt", "x": Double($0.x), "y": Double($0.y)])["cursor"] as? String })
            }
            .gesture(DragGesture(minimumDistance: 3)
                .onChanged { g in
                    guard !ref.crossing else { return }
                    if !pressed {
                        pressed = true
                        eventPopover = nil
                        gesture(["cmd": "pointerDown", "x": Double(g.startLocation.x), "y": Double(g.startLocation.y), "touch": !Platform.isMac])
                    }
                    gesture(["cmd": "pointerMove", "x": Double(g.location.x), "y": Double(g.location.y)])
                }
                .onEnded { _ in
                    guard pressed else { return }
                    pressed = false
                    gesture(["cmd": "pointerUp"])
                    store.touch()
                })
            .simultaneousGesture(MagnifyGesture()
                .onChanged { g in
                    ref.hold?.cancel()
                    gesture(["cmd": "pinch", "x": Double(g.startLocation.x), "y": Double(g.startLocation.y), "magnification": Double(g.magnification)])
                }
                .onEnded { _ in gesture(["cmd": "pinchEnd"]) })
            .onTapGesture { p in
                guard !ref.crossed else { return }
                gesture(["cmd": "click", "x": Double(p.x), "y": Double(p.y), "touch": !Platform.isMac, "editable": editable,
                         "card": eventPopover?.spot as Any? ?? NSNull()])
                // On a touch screen the crosshair stays until a tap.
                if !pointerIn, ref.hover != nil { setHover(nil) }
                store.touch()
            }
            #if os(iOS)
            // Outside the tap: a drag that starts at once would keep the tap from ever ending.
            .simultaneousGesture(DragGesture(minimumDistance: 0)
                .updating($touching) { _, on, _ in on = true }
                .onChanged { touch($0) })
            .onChange(of: touching) { _, on in if !on { touchEnded() } }
            #endif
            .focusable()
            .focused($chartFocused)
            .focusEffectDisabled()
            #if os(macOS)
            .onDeleteCommand { if editable { runMenu("deleteDrawing") } }
            #endif
            .onKeyPress(phases: .down) { k in
                guard Shortcut.pressed("stopDrawing", k) else { return .ignored }
                eventPopover = nil
                store.edit(["cmd": "escape"])
                return .handled
            }
            .stableContextMenu { chartMenu() }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(spoken)
            .accessibilityIdentifier("chart")
        }
        .onAppear { appeared() }
    }

    private func observers<V: View>(_ v: V) -> some View {
        v
        .onChange(of: store.chartMenuRequest) { _, r in if editable, let r { runMenu(r.item) } }
        // Another chart is the active one now.
        .onChange(of: editable) { _, on in if !on { eventPopover = nil; select(nil) } }
        // What was open is of what it showed.
        .onChange(of: chart.symbol) { _, _ in eventPopover = nil; studySettings = nil; showMASettings = false }
        // An agent opened or closed an event's card (show_event_card; the core picked the bubble).
        .onChange(of: store.cardRequest) { _, r in if editable, let r { eventPopover = r.spot.map(EventPop.init) } }
        // The card open now (get_state's event_card).
        .onChange(of: eventPopover) { old, now in
            if let old { store.place(["cardClosed": old.spot]) }
            if let now { store.place(["card": now.spot]) }
        }
        .onChange(of: chart.drawn) { _, _ in speak() }
        .onDisappear { tearDown() }
    }

    // MARK: Interaction

    /// The drawing tool in hand.
    private var tool: String? { editable ? store.chartAnswer(["cmd": "drawState"])["tool"] as? String : nil }

    /// Puts the crosshair at `p` (nil: takes it away), and on the charts that follow this one.
    private func setHover(_ p: CGPoint?) {
        ref.hover = p
        chart.hover(p)
        store.redraw(moved: chart)
    }

    #if os(iOS)
    /// A finger held still shows the crosshair, and moves it from then on; one that moves first pans.
    private func touch(_ g: DragGesture.Value) {
        if ref.crossing { return setHover(g.location) }
        if ref.touching {
            if hypot(g.translation.width, g.translation.height) > 3 { ref.hold?.cancel() }
            return
        }
        ref.touching = true; ref.crossed = false
        let p = g.startLocation, inWindow = CGPoint(x: p.x + globalOrigin.x, y: p.y + globalOrigin.y)
        // With a drawing tool in hand touches place its points; a pointer has its crosshair already.
        guard tool == nil, !pointerIn, !ref.legendRows.values.contains(where: { $0.contains(inWindow) }) else { return }
        ref.hold = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled else { return }
            ref.crossing = true; ref.crossed = true
            setHover(p)
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        }
    }

    private func touchEnded() {
        ref.hold?.cancel()
        ref.touching = false
        if ref.crossing { ref.crossing = false; store.touch() }
    }
    #endif

    /// A gesture's command (pointer.rs) and what it opens or closes here.
    private func gesture(_ command: [String: Any]) {
        let r = chart.command(command)
        if r.on("closeCard") { eventPopover = nil }
        if let spot = r["event"] as? [String: Any] { eventPopover = EventPop(spot: spot) }
        store.redraw(moved: chart)
    }

    private func installScrollMonitor() {
        #if os(macOS)
        if scrollMonitor != nil { return }
        scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
            // Only scrolls aimed at a chart window: the hover point can be stale while another window (Settings, a
            // sheet) lies over the chart, and the wheel over that window must scroll that window.
            guard ref.hover != nil, WindowTracker.id(of: e.window) != nil,
                  chart.command(["cmd": "wheel", "dx": Double(e.scrollingDeltaX), "dy": Double(e.scrollingDeltaY), "precise": e.hasPreciseScrollingDeltas]).on("moved")
            else { return e }
            store.redraw(moved: chart)
            return nil
        }
        #endif
    }

    /// Selects an indicator, moving average or compare by its legend key (nil: none).
    private func select(_ key: String?) {
        store.edit(["cmd": "selectSeries", "key": key as Any? ?? NSNull()], on: chart)
    }

    private func showCursor(_ kind: String?) {
        #if os(macOS)
        guard kind != ref.cursor else { return }
        if ref.cursor != nil { NSCursor.pop() }
        ref.cursor = kind
        if let kind { (kind == "resize" ? NSCursor.resizeUpDown : NSCursor.pointingHand).push() }
        #endif
    }

    /// Reads the chart's words again, at most once a second.
    private func speak() {
        guard ref.speaking == nil else { return }
        ref.speaking = Task { @MainActor in
            try? await Task.sleep(for: .seconds(1))
            ref.speaking = nil
            let text = chart.command(["cmd": "spoken"]).text("text")
            if !Task.isCancelled, text != spoken { spoken = text }
        }
    }

    // MARK: Drawing

    /// The chart's parts at this size, as the session lays them out ("parts").
    private struct Parts { var plot: CGRect, axis: CGFloat, timeAxis: CGFloat, labelBottom: CGFloat, corner: [String: Any] }
    private func parts(_ size: CGSize) -> Parts {
        let r = chart.command(["cmd": "parts", "w": Double(size.width), "h": Double(size.height)])
        let p = r["plot"] as? [Double] ?? [0, 0, 0, 0]
        return Parts(plot: CGRect(x: p[0], y: p[1], width: p[2], height: p[3]), axis: r.number("axis"), timeAxis: r.number("timeAxis"),
                     labelBottom: r.number("sourceLabelBottom"), corner: r.object("corner"))
    }

    private func draw(_ ctx: GraphicsContext, size: CGSize) {
        // What drawing labels keep clear of: the legend, and the Mac's floating drawing tools, in this chart's coordinates.
        let top = CGFloat(chart.command(["cmd": "plotRect"]).number("y")) + 8
        var keepouts = [CGRect(x: 8 + legendInset(top: top, height: mainLegendHeight), y: top, width: mainLegendWidth, height: mainLegendHeight)]
        if legendClearance != .zero { keepouts.append(legendClearance.offsetBy(dx: -globalOrigin.x, dy: -globalOrigin.y)) }
        if keepouts != ref.keepouts {
            ref.keepouts = keepouts
            chart.command(["cmd": "keepouts", "boxes": keepouts.map { [$0.minX, $0.minY, $0.width, $0.height] }])
        }
        chart.paint(ctx, size)
    }

    /// An indicator's legend row (inside the main legend, or at the top of its pane), with its settings popover.
    private func studyLegendRow(_ row: [String: Any]) -> some View {
        let id = String((row["key"] as? String ?? "").dropFirst(3))
        return legendRow(row)
            .popover(isPresented: Binding(get: { studySettings == id }, set: { if !$0 { studySettings = nil } }), arrowEdge: .bottom) {
                StudySettings(id: id).environment(store).titledSheet(row.text("title")) { studySettings = nil }
            }
    }

    /// Each indicator pane's row, at the top of its pane.
    private func paneLegends(_ v: [String: Any]) -> some View {
        ForEach(Array(v.list("panes").enumerated()), id: \.offset) { _, r in
            let top = CGFloat((r["y"] as? NSNumber)?.doubleValue ?? 0)
            studyLegendRow(r)
                .font(.system(size: 11).monospacedDigit())
                .padding(.leading, 8 + legendInset(top: top + 3, height: 18))
                .offset(y: top + 3)
        }
    }

    private static let markerR: CGFloat = 8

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
                case "timezone": content = AnyView(TimeZonePicker().frame(width: 340, height: 440))
                case "grid": content = AnyView(GridPanel())
                case "ma": content = AnyView(ScrollView { MovingAverageEditor() }.frame(height: 620))
                default:
                    if let id = studyNamed(p) {
                        content = AnyView(StudySettings(id: id))
                    } else {
                        content = AnyView(Text(p))
                    }
                }
                let w = NSWindow(contentViewController: NSHostingController(rootView: content.environment(store)))
                w.title = "Settings preview"; w.isReleasedWhenClosed = false; w.orderFront(nil)
                debugPreviewWindows.append(w)
                #else
                if p == "ma" { showMASettings = true } else { studySettings = studyNamed(p) }
                #endif
            }
        }
        // Debug hook for chart captures: CHARTIZER_HOVER=x,y puts the crosshair at that point of the chart.
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_HOVER"]?.split(separator: ",").compactMap({ Double($0) }), p.count == 2 {
            setHover(CGPoint(x: p[0], y: p[1]))
        }
        debugSelectHooks()
        speak(); installScrollMonitor(); watchMenus()
    }

    /// The chart's first indicator with this short name (RSI, MACD…).
    private func studyNamed(_ short: String) -> String? {
        (chart.command(any: ["cmd": "studies"]) as? [[String: Any]])?.first { $0.text("short").lowercased() == short.lowercased() }?.text("id")
    }

    /// Debug hooks for captures without clicks, 5 s after the chart appears (it has its data then):
    /// CHARTIZER_SELECT=line|volume selects the front-most line, or the volume bars, as Linux's CHARTIZER_CHART_MENU=line and Android's select_series do;
    /// CHARTIZER_CARD=earnings|dividend|upcoming opens the card of the latest bubble of that kind in view.
    private func debugSelectHooks() {
        let env = ProcessInfo.processInfo.environment
        guard editable, env["CHARTIZER_SELECT"] != nil || env["CHARTIZER_CARD"] != nil else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            if let what = env["CHARTIZER_SELECT"] {
                let keys = chart.command(["cmd": "layers"]).list("items").map(\.key)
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
            if !chart.loading, chart.failed.isEmpty { ChartCaptures.shared.notePaint() }
        }
    }

    /// Lets window captures draw this chart's canvas offscreen (ChartCaptures): the same `draw`, at the view's size.
    private func registerCapture(_ size: CGSize) {
        let view = self
        ChartCaptures.shared.set(ref, chart: chart.cell) { (scale: CGFloat) -> (image: CGImage, frame: CGRect)? in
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
        ref.speaking?.cancel()
        ChartCaptures.shared.remove(ref)
        ref.menuObservers.forEach { NotificationCenter.default.removeObserver($0) }; ref.menuObservers = []
        #if os(macOS)
        if let m = scrollMonitor { NSEvent.removeMonitor(m); scrollMonitor = nil }
        showCursor(nil)
        #endif
    }

    /// Every E / D bubble on screen, as the core draws them.
    private func markerSpots() -> [EventPop] {
        (chart.command(any: ["cmd": "eventSpots"]) as? [[String: Any]] ?? []).map(EventPop.init(spot:))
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
        EventDetailView(spot: p.spot, symbol: chart.symbol)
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

    /// The legend as the core words it (legend_rows.rs): the first line, the rows with their values and buttons, the
    /// panes', the compared symbols and the events of the bar under the pointer.
    private func legendData(_ size: CGSize) -> [String: Any] {
        chart.command(["cmd": "legendRows", "size": [size.width, size.height], "editable": editable])
    }

    /// Texts beside each other: [text, color or null, dimmed].
    private func runs(_ v: Any?) -> some View {
        ForEach(Array((v as? [[Any]] ?? []).enumerated()), id: \.offset) { _, r in
            Text(r.first as? String ?? "")
                .foregroundStyle((r.count > 1 ? r[1] as? String : nil).map { AnyShapeStyle(Color(hex: $0)) }
                    ?? (r.last as? Bool == true ? AnyShapeStyle(.secondary) : AnyShapeStyle(T.textColor)))
        }
    }

    @ViewBuilder private func legend(_ v: [String: Any]) -> some View {
        if let head = v["head"] as? [String: Any] {
            let rows = v.list("rows"), fold = v.object("fold")
            // The indicator rows fold to a count (the chevron under them), as one setting for every chart.
            let folded = fold.on("folded")
            VStack(alignment: .leading, spacing: 3) {
                // What the chart is is shortened first when the chart is narrow.
                HStack(spacing: 6) { runs(head["runs"]) }.lineLimit(1).truncationMode(.middle).minimumScaleFactor(0.8).allowsHitTesting(false)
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
                    let tip = fold.text(folded ? "show" : "hide")
                    Button { withAnimation(.snappy(duration: 0.15)) { Core.shared.setPrefs(["chart.legendFolded": !folded]); store.redraw() } } label: {
                        HStack(spacing: 4) {
                            Image(systemName: folded ? "chevron.down" : "chevron.up").font(.system(size: 9, weight: .semibold))
                            if folded { Text(fold.text("count")).font(.system(size: 11)) }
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
                ForEach(Array(v.list("compares").enumerated()), id: \.offset) { _, r in legendRow(r) }
                ForEach(v["events"] as? [String] ?? [], id: \.self) { Text($0) }
            }
            .font(.system(size: 12).monospacedDigit())
            .foregroundColor(T.textColor)
        }
    }

    private func averagesLegendRow(_ r: [String: Any]) -> some View {
        legendRow(r)
            .popover(isPresented: $showMASettings, arrowEdge: .bottom) {
                let editor = MovingAverageEditor().environment(store)
                #if os(iOS)
                editor.titledSheet(W("movingAverages")) { showMASettings = false }
                #else
                ScrollView { editor }.frame(maxHeight: 620)
                #endif
            }
    }

    /// A legend line: its title and values, and its buttons (hide, move, settings, remove) on hover. Hidden items stay,
    /// greyed out.
    private func legendRow(_ r: [String: Any]) -> some View {
        let key = r["key"] as? String ?? "", isHidden = r["hidden"] as? Bool == true
        let buttons = r.list("buttons"), dot = r["dot"] as? String
        return HStack(spacing: 6) {
            HStack(spacing: 6) {
                if let dot { Circle().fill(Color(hex: dot)).frame(width: 8, height: 8) }
                Text(r["title"] as? String ?? "").fontWeight(dot == nil ? .regular : .medium)
                    .foregroundStyle(dot == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(T.textColor))
                ForEach(Array(r.list("values").enumerated()), id: \.offset) { _, x in
                    Text(x["text"] as? String ?? "").foregroundColor((x["color"] as? String).map { Color(hex: $0) } ?? T.textColor)
                        .opacity(x["dim"] as? Bool == true ? 0.35 : 1)
                        .help(x["name"] as? String ?? r["noteDetail"] as? String ?? "")
                }
                if let note = r["note"] as? String { Text(note).foregroundStyle(.secondary) }
            }
            // Why a compare or an indicator has no values.
            .help(r["noteDetail"] as? String ?? "")
            .opacity(isHidden ? 0.4 : 1)
            if legendHover == key || isHidden {
                HStack(spacing: 4) {
                    ForEach(Array(buttons.enumerated()), id: \.offset) { _, b in
                        let tip = b["tip"] as? String ?? ""
                        Button { runMenu(b["id"] as? String ?? "", key) } label: { Image(systemName: Self.legendIcon(b["icon"] as? String)) }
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
        #if os(iOS)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { ref.legendRows[key] = $0 }
        .onDisappear { ref.legendRows[key] = nil }
        #endif
        #if os(macOS)
        // A click selects the line (Delete removes it); the buttons on the row still work.
        .simultaneousGesture(TapGesture().onEnded {
            guard editable, !key.isEmpty else { return }
            select(key); chartFocused = true
        })
        #endif
        #if os(iOS)
        // No hover on the phone: a tap on a legend line opens its settings.
        .highPriorityGesture(TapGesture().onEnded { runMenu("settings", key) },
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

    private func menuItems(_ request: [String: Any]) -> [[String: Any]] { chart.command(request).list("items") }

    /// Makes it the window's active chart: a menu is about the chart it opened on.
    private func activate() { if !editable { store.does("activate", ["cell": index]) } }

    /// A legend line's right-click (long-press) menu (menus.rs `legend`).
    private func legendMenu(_ key: String) -> [MenuEntry] {
        #if os(macOS)
        activate()
        #endif
        return CoreMenuItems.entries(menuItems(["cmd": "legendMenu", "key": key])) { runMenu($0, key) }
    }

    /// The chart's right-click menu (menus.rs `chart`, from the session: what's under the pointer), built when it
    /// opens. Over a legend line, that line's menu (the chart's menu catcher sits above the legend on the Mac). None
    /// for a finger: its long press is the crosshair, and these items are in the chart menu above the chart.
    private func chartMenu() -> [MenuEntry] {
        #if os(macOS)
        activate()
        #else
        guard pointerIn else { return [] }
        #endif
        if let k = legendHover { let lm = legendMenu(k); if !lm.isEmpty { return lm } }
        var req: [String: Any] = ["cmd": "chartMenu"]
        if let h = ref.hover { req["x"] = Double(h.x); req["y"] = Double(h.y) }
        return CoreMenuItems.entries(menuItems(req)) { runMenu($0) }
    }

    /// Runs an item of the chart's menu, a legend line's (`key`, its buttons too) or Delete by its id, on this chart's
    /// core chart. What it removes may have a field being edited, or its settings open: those end first.
    private func runMenu(_ id: String, _ key: String = "") {
        activate()
        let removes = id.hasPrefix("remove:") || id == "deleteDrawing"
        let run = {
            let r = withAnimation(id.hasPrefix("pane") || id.hasPrefix("price") ? .easeInOut(duration: 0.2) : nil) { store.runMenu(id, key, on: chart) }
            if let page = r["open"] as? String { if page == "ma" { showMASettings = true } else { studySettings = String(page.dropFirst(3)) } }
        }
        guard removes else { return run() }
        if id == "remove:ma" { showMASettings = false }
        if id == "remove:st:\(studySettings ?? "")" { studySettings = nil }
        removeAfterEditing(run)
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
