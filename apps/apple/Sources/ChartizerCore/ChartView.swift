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
    /// Where the pointer is on the chart.
    var pointer: CGPoint?
    /// What the core was last told that covers the chart.
    var keepouts: [CGRect] = []
    /// The pointer's cursor over the chart ("resize", "hand"), as the core names it.
    var cursor: String?
    /// A finger resting on the chart, until it counts as holding it.
    var hold: Task<Void, Never>?
    /// The chart's words for a screen reader, due to be read again.
    var speaking: Task<Void, Never>?
    /// Where the legend's rows are (window coordinates): a long press there opens the row's menu.
    var legendRows: [String: CGRect] = [:]
    /// The legend line the open menu is of ("": the chart).
    var menuOf = ""
}

#if os(macOS)
@MainActor private var debugPreviewWindows: [NSWindow] = []
#endif

/// A chart of the core's: its draw list in one Canvas, the legend, the event card and the menus over it as views, and
/// the mouse, touch and keys handed on to it (windows/pointer.rs).
struct ChartView: View {
    let chart: CoreChart
    /// Its place in the window.
    let index: Int
    /// It is its window's active chart: the drawing tools, the keys and what an agent asks for are about it.
    let editable: Bool
    /// The chart in words (session.rs `spoken`).
    @StateVar private var spoken = ""
    @Environment(Store.self) private var store

    /// A pointer is over the chart (the Mac, an iPad's trackpad).
    @StateVar private var pointerIn = false
    /// A press on the chart, from its first moment to its end or the system's taking it away.
    @GestureState private var pressing = false
    @StateVar private var pressed = false
    @StateVar private var scrollMonitor: Any?
    @FocusState private var chartFocused: Bool
    @StateVar private var ref = ChartRef()
    @StateVar private var legendHover: String?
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
            let drawn = chart.drawn
            let parts = parts(geo.size)
            let plot = parts.plot
            let _ = registerCapture(geo.size)
            let shown = legendData(geo.size)
            ZStack(alignment: .topLeading) {
                chartCanvas(size: geo.size, drawn: drawn)
                    .contentShape(Rectangle())
                    // Here, not on the whole stack: a button inside a double-click area waits out a possible second
                    // click (0.35 s), which the legend's arrow did.
                    // With a drawing tool in hand two quick clicks are two of its points: neither waits for the other.
                    .gesture(SpatialTapGesture(count: 2).onEnded { pointer("double", $0.location) },
                             including: editable && store.chartAnswer(["cmd": "drawState"])["tool"] is String ? .subviews : .all)
                let inset = legendInset(top: plot.minY + 8, height: mainLegendHeight)
                legend(shown)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { mainLegendHeight = $0 }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mainLegendWidth = $0 }
                    // Clear of the price axis.
                    .frame(maxWidth: max(plot.maxX - inset - 12, 0), alignment: .leading)
                    .padding(8).padding(.leading, inset).offset(y: plot.minY)
                paneLegends(shown)
                if editable, store.view["card"] is [String: Any] { eventCard(plot: plot) }
                #if os(iOS)
                // The phone has no Delete key: the selected line gets a Remove button.
                if editable, case let sel = chart.command(["cmd": "selection"]), let k = sel["series"] as? String {
                    HStack(spacing: 10) {
                        Text(sel["title"] as? String ?? "").font(.callout.weight(.medium)).lineLimit(1)
                        Button(role: .destructive) { run("remove:\(k)") } label: {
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
                if case .active(let p) = phase {
                    (pointerIn, ref.pointer) = (true, p)
                    showCursor(pointer("move", p)["cursor"] as? String)
                } else {
                    (pointerIn, ref.pointer) = (false, nil)
                    pointer("leave", .zero)
                    showCursor(nil)
                }
            }
            .simultaneousGesture(MagnifyGesture()
                .onChanged { pointer("pinch", $0.startLocation, ["magnification": Double($0.magnification)]) }
                .onEnded { pointer("pinchEnd", $0.startLocation) })
            .onTapGesture { pointer("tap", $0) }
            // Outside the tap: a drag that starts at once would keep the tap from ever ending.
            .simultaneousGesture(DragGesture(minimumDistance: 0)
                .updating($pressing) { _, on, _ in on = true }
                .onChanged(press))
            .onChange(of: pressing) { _, on in if !on { released() } }
            .focusable()
            .focused($chartFocused)
            .focusEffectDisabled()
            #if os(macOS)
            .onDeleteCommand { if editable { run("deleteDrawing") } }
            #endif
            .onKeyPress(phases: .down) { k in
                guard Shortcut.pressed("stopDrawing", k) else { return .ignored }
                store.edit(["cmd": "escape"])
                return .handled
            }
            .stableContextMenu(chartMenu) { run($0, ref.menuOf) }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(spoken)
            .accessibilityIdentifier("chart")
        }
        .onAppear { appeared() }
    }

    private func observers<V: View>(_ v: V) -> some View {
        v
        .onChange(of: chart.drawn) { _, _ in speak() }
        .onDisappear { tearDown() }
    }

    // MARK: Interaction

    /// What the mouse or a finger did at `p`.
    @discardableResult private func pointer(_ phase: String, _ p: CGPoint, _ more: [String: Any] = [:]) -> [String: Any] {
        store.pointer(phase, more.merging(["cell": index, "x": Double(p.x), "y": Double(p.y), "touch": !Platform.isMac && !pointerIn]) { a, _ in a })
    }

    private func press(_ g: DragGesture.Value) {
        if pressed { return _ = pointer("move", g.location) }
        pressed = true
        let p = g.startLocation, hold = pointer("down", p)["hold"] as? Int
        // (A legend line's own long press is its menu.)
        let inWindow = CGPoint(x: p.x + globalOrigin.x, y: p.y + globalOrigin.y)
        guard let hold, !ref.legendRows.values.contains(where: { $0.contains(inWindow) }) else { return }
        ref.hold = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(hold))
            guard !Task.isCancelled, pointer("hold", p).on("held") else { return }
            #if os(iOS)
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            #endif
        }
    }
    /// (A click is the tap gesture's to tell.)
    private func released() {
        ref.hold?.cancel()
        pressed = false
        pointer("cancel", .zero)
    }

    private func installScrollMonitor() {
        #if os(macOS)
        if scrollMonitor != nil { return }
        scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
            // Only scrolls aimed at a chart window: the pointer's place can be stale while another window (Settings, a
            // sheet) lies over the chart, and the wheel over that window must scroll that window.
            guard let p = ref.pointer, WindowTracker.id(of: e.window) != nil else { return e }
            let how: [String: Any] = ["dx": Double(e.scrollingDeltaX), "dy": Double(e.scrollingDeltaY), "precise": e.hasPreciseScrollingDeltas]
            return pointer("wheel", p, how).on("moved") ? nil : e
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
        let top = parts(size).plot.minY + 8
        var keepouts = [CGRect(x: 8 + legendInset(top: top, height: mainLegendHeight), y: top, width: mainLegendWidth, height: mainLegendHeight)]
        if legendClearance != .zero { keepouts.append(legendClearance.offsetBy(dx: -globalOrigin.x, dy: -globalOrigin.y)) }
        if keepouts != ref.keepouts {
            ref.keepouts = keepouts
            chart.command(["cmd": "keepouts", "boxes": keepouts.map { [$0.minX, $0.minY, $0.width, $0.height] }])
        }
        chart.paint(ctx, size)
    }

    /// The row of the averages or an indicator (inside the main legend, or at the top of its pane), with its settings.
    private func settingsRow(_ row: [String: Any]) -> some View {
        let close = { store.lineSettings = nil }
        return legendRow(row)
            .popover(isPresented: Binding(get: { editable && store.lineSettings == row.key }, set: { if !$0 { close() } }), arrowEdge: .bottom) {
                StudySettings(key: row.key).environment(store).titledSheet(row.text("title"), done: close)
            }
    }

    /// Each indicator pane's row, at the top of its pane.
    private func paneLegends(_ v: [String: Any]) -> some View {
        ForEach(Array(v.list("panes").enumerated()), id: \.offset) { _, r in
            let top = CGFloat((r["y"] as? NSNumber)?.doubleValue ?? 0)
            settingsRow(r)
                .font(.system(size: 11).monospacedDigit())
                .padding(.leading, 8 + legendInset(top: top + 3, height: 18))
                .offset(y: top + 3)
        }
    }

    private func appeared() {
        debugHooks()
        speak(); installScrollMonitor()
    }

    /// Debug hooks for captures without clicks (docs/dev.md), once the chart has its data: CHARTIZER_POPOVER=ma opens the
    /// averages' settings, or an indicator's short name (RSI, MACD…) its own; CHARTIZER_HOVER=x,y puts the pointer there;
    /// CHARTIZER_SELECT=line|volume selects the front-most line, or the volume bars; CHARTIZER_CARD=earnings|dividend|upcoming
    /// opens the card of the latest bubble of that kind in view.
    private func debugHooks() {
        guard editable else { return }
        if let p = Platform.debug("HOVER")?.split(separator: ",").compactMap({ Double($0) }), p.count == 2 { pointer("move", CGPoint(x: p[0], y: p[1])) }
        guard ["POPOVER", "SELECT", "CARD"].contains(where: { Platform.debug($0) != nil }) else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            if let p = Platform.debug("POPOVER") {
                let study = (chart.command(any: ["cmd": "studies"]) as? [[String: Any]])?.first { $0.text("short").lowercased() == p.lowercased() }
                let key = study.map { "st:" + $0.id } ?? p
                #if os(macOS)
                // In a window of its own, which window captures can find (a popover of a hidden copy isn't drawn).
                let content: AnyView
                switch p {
                case "style": content = AnyView(ChartStyleSettings())
                case "timezone": content = AnyView(TimeZonePicker().frame(width: 340, height: 440))
                case "grid": content = AnyView(GridPanel())
                default: content = AnyView(ScrollView { StudySettings(key: key) }.frame(height: 620))
                }
                let w = NSWindow(contentViewController: NSHostingController(rootView: content.environment(store)))
                w.title = "Settings preview"; w.isReleasedWhenClosed = false; w.orderFront(nil)
                debugPreviewWindows.append(w)
                #else
                store.lineSettings = key
                #endif
            }
            if let what = Platform.debug("SELECT") {
                let keys = chart.command(["cmd": "layers"]).list("items").map(\.key)
                if let k = keys.first(where: { ($0 == "volume") == (what == "volume") }) { select(k); chartFocused = true }
            }
            if let kind = Platform.debug("CARD") {
                let spot = chart.command(["cmd": "eventSpots", "last": kind])
                if !spot.isEmpty { pointer("tap", CGPoint(x: spot.number("x"), y: spot.number("y"))) }
            }
        }
    }

    /// The chart itself, in one Canvas (timed with CHARTIZER_FRAME_BENCH). SwiftUI draws a canvas again only when what its
    /// closure holds is another value: `drawn` is that, and has to be used in it.
    private func chartCanvas(size: CGSize, drawn: Int) -> some View {
        Canvas(rendersAsynchronously: false) { (ctx: inout GraphicsContext, _: CGSize) in
            guard drawn >= 0 else { return }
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
        #if os(macOS)
        if let m = scrollMonitor { NSEvent.removeMonitor(m); scrollMonitor = nil }
        showCursor(nil)
        #endif
    }

    /// The card of the event bubble that is open: above the bubble, outlined in its color, with a tail pointing at it. It
    /// stays inside the price plot; near an edge the card shifts and the tail stays on the bubble. It follows the bubble as
    /// the chart moves and hides while that is out of view.
    @ViewBuilder private func eventCard(plot: CGRect) -> some View {
        let _ = Core.shared.turn("event")
        let card = store.here("eventCard"), at = card.numbers("at")
        if at.count == 2 {
            let w = cardSize.width, h = cardSize.height, tail: CGFloat = 7
            let x = min(max(at[0] - w / 2, plot.minX + 4), max(plot.maxX - w - 4, plot.minX + 4))
            let y = max(at[1] - 12 - tail - h, plot.minY + 4)
            let shape = EventCardShape(tailX: min(max(at[0] - x, 14), w - 14), tail: tail)
            EventCard(card: card)
                .fixedSize()
                .background(shape.fill(paper).shadow(color: .black.opacity(0.18), radius: 6, y: 2))
                .overlay(shape.stroke(Color(hex: card.text("color")), lineWidth: 1.5))
                .onGeometryChange(for: CGSize.self) { $0.size } action: { cardSize = $0 }
                .contentShape(Rectangle())
                .onTapGesture {}                    // clicks inside the card don't reach the chart
                .offset(x: x, y: y)
                .transition(.opacity)
        }
    }

    // MARK: Legend

    /// The legend as the core words it (legend_rows.rs): the first line, the rows with their values and buttons, the
    /// panes', the compared symbols and the events of the bar under the pointer.
    private func legendData(_ size: CGSize) -> [String: Any] { chart.command(["cmd": "legendRows", "size": [size.width, size.height]]) }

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
                        settingsRow(r)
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
                        Button { run(b.id, key) } label: { Image(systemName: Self.legendIcon(b["icon"] as? String)) }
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
        .stableContextMenu({ legendMenu(key) }) { run($0, key) }
        #if os(iOS)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { ref.legendRows[key] = $0 }
        .onDisappear { ref.legendRows[key] = nil }
        #endif
        #if os(macOS)
        // A click selects the line (Delete removes it); the buttons on the row still work.
        .simultaneousGesture(TapGesture().onEnded {
            select(key); chartFocused = true
        })
        #endif
        #if os(iOS)
        // No hover on the phone: a tap on a legend line opens its settings.
        .highPriorityGesture(TapGesture().onEnded { run("settings", key) },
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

    /// The chart's right-click menu for what's under the pointer; over a legend line that line's (the chart's menu catcher
    /// sits above the legend on the Mac). None for a finger: its long press is the crosshair, and these items are in the
    /// chart menu above the chart.
    private func chartMenu() -> [[String: Any]] {
        ref.menuOf = legendHover ?? ""
        if let k = legendHover { return legendMenu(k) }
        #if os(macOS)
        let p = ref.pointer ?? .zero
        return store.menu("chart", ["cell": index, "x": Double(p.x), "y": Double(p.y)])
        #else
        return pointerIn ? store.menu("chart", ["chart": chart.number]) : []
        #endif
    }
    private func legendMenu(_ key: String) -> [[String: Any]] { store.menu("legend", ["chart": chart.number, "key": key]) }

    /// Runs an item of the chart's menu, or of a legend line's (`key`), or a button of that line.
    private func run(_ id: String, _ key: String = "") { store.run(id, ["chart": chart.number, "key": key]) }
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
