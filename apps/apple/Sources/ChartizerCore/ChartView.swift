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
private var toolBlue: Color { tc(Palette.blue) }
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

/// Values the AppKit scroll monitor reads; it outlives any single view value.
/// Another symbol or timeframe (or a scale set by an agent / undo): the fixed range is rebuilt from the saved
/// stretch, not kept in old prices.
private struct DropRange: ViewModifier {
    let keys: [String]
    let drop: () -> Void
    func body(content: Content) -> some View { content.onChange(of: keys) { _, _ in drop() } }
}

/// A fixed price range as a stretch and shift of the auto-fitted one (see ChartView.savedPriceScale).
struct PriceScale: Codable, Equatable {
    var stretch: Double
    var shift: Double = 0
    func apply(_ a: (lo: Double, hi: Double)) -> (lo: Double, hi: Double) { ChartViewport.apply(self, to: a) }
}

private final class ChartRef {
    var plotWidth: CGFloat = 1
    var plot: CGRect = .zero
    var locked = false
    var lastRange: (lo: Double, hi: Double)?   // most recent auto-fitted price range
    var autoRange: (lo: Double, hi: Double)?   // the auto-fitted range, whether or not auto is on
    var paneHs: [CGFloat] = []
    /// Visible-range volume profiles, rebuilt only when the bars in view or the settings change.
    var visibleProfiles: [UUID: (key: String, profile: VPProfile?)] = [:]
    /// Visible-range VWAPs, from the first bar in view.
    var visibleVWAP: [UUID: (key: String, out: StudyOutput)] = [:]
    /// A context menu is open: the chart keeps what it showed when it opened, so the menu isn't rebuilt under the
    /// pointer (live ticks and pointer moves used to change its items and close the submenu).
    var menuOpen = false
    var menuObservers: [NSObjectProtocol] = []
    /// The chart mirrored into a core session, whose draw list it paints (ChartDrawList.swift).
    var core: CoreChart?
}

private struct CaptureSize: Equatable { var size: CGSize; var plot: CGRect; var panes: [CGFloat] }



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
    /// Chart grid sync (Grid.swift): another chart's crosshair time, and the visible time range.
    var syncTime: Date? = nil
    var onHoverTime: ((Date?) -> Void)? = nil
    var syncView: ChartViewSync? = nil
    var onViewChange: ((Date, Date) -> Void)? = nil
    /// Saved zoom as candle width (points per bar) for this chart, the same on every timeframe; reported back,
    /// debounced, when the user zooms. `legacyBars`: a zoom saved the old way (bars across, per timeframe), used
    /// until the first width is saved.
    var savedZoom: Double? = nil
    var legacyBars: Double? = nil
    /// The next earnings date known when the chart opened (Store.nextEarnings, CellFeed.nextEarnings): its marker is
    /// placed from the first paint, past the last candle. The default view doesn't make room for it (the owner's rule:
    /// a future bubble shows when the chart is panned or zoomed out to it).
    var openingEarnings: Date? = nil
    var onZoomChange: ((Double) -> Void)? = nil
    /// Price scale with auto off, saved per chart: the range's height and middle relative to the auto-fitted range
    /// (stretch 2 = twice the price span, shift 0.1 = middle raised by a tenth of it). Rebuilt from these after a
    /// change of symbol or timeframe; reported when a drag or pinch on the price axis ends.
    var savedPriceScale: PriceScale? = nil
    /// The symbol's live quote: the core draws its extended-hours price as a dotted line on daily and longer charts.
    var quote: Quote? = nil
    var onPriceScaleChange: (PriceScale?) -> Void = { _ in }
    /// Indicator panes stretched on their axis (Study.paneScale); `onPaneScale` saves a pane's.
    var onPaneScale: (UUID, Double?) -> Void = { _, _ in }
    @StateVar private var paneStretch: (id: UUID, k: Double)?
    @StateVar private var paneDragStart: (id: UUID, k: Double)?
    @StateVar private var pricePinchStart: (lo: Double, hi: Double)?
    @StateVar private var studyOut: [UUID: StudyOutput] = [:]
    /// Volume profiles: finer bars than the chart's (by timeframe), and each fixed-period study's profiles.
    @StateVar private var fineBars: [Interval: [Bar]] = [:]
    @StateVar private var fixedProfiles: [UUID: [VPProfile]] = [:]
    @StateVar private var studySettings: UUID?
    @Environment(Store.self) private var store

    /// Indicator panes top to bottom: those above the price chart, then those below it.
    private var paneStudies: [Study] {
        let p = studies.filter { !$0.kind.overlay }
        return p.filter { $0.abovePrice == true } + p.filter { $0.abovePrice != true }
    }
    private var panesAbove: Int { studies.filter { !$0.kind.overlay && $0.abovePrice == true }.count }
    private func studyVisible(_ s: Study) -> Bool { !hidden.contains("st:\(s.id)") }
    @StateVar private var paneDrag: (id: UUID, start: CGFloat, height: CGFloat)?
    /// The price chart and the oscillator panes in a chart this size (ChartPanes: resized panes keep their height, all
    /// shrink together if they'd leave the price chart under 120 pt).
    private func paneLayout(_ size: CGSize) -> ChartPanes.Layout {
        let sizes = paneStudies.map { (st: Study) -> Double? in
            if let p = paneDrag, p.id == st.id { return Double(p.height) }
            return st.paneHeight
        }
        return ChartPanes.layout(size: size, timeAxis: timeAxisHeight, axisWidth: axisWidth, sizes: sizes, above: panesAbove)
    }

    @StateVar private var visibleCount: Double = 150
    @StateVar private var zoomSave: Task<Void, Never>?
    @StateVar private var restoringZoom = false
    // Bars hidden past the right edge; negative leaves empty room after the last candle. Starts at the right margin.
    @StateVar private var rightOffset: Double = -Double(LocalPrefs.shared.int("chart.rightMargin"))
    @StateVar private var manualRange: (lo: Double, hi: Double)?   // fixed price range when auto is off
    @StateVar private var hover: CGPoint?
    @StateVar private var dragStart: (offset: Double, range: (lo: Double, hi: Double), axis: Bool)?
    @StateVar private var dragHandle: (id: UUID, which: Int, original: Drawing, startPoint: ChartPoint)?
    @StateVar private var zoomStart: Double?
    @StateVar private var scrollMonitor: Any?
    @StateVar private var maLines: [[Double]] = []
    @StateVar private var compareLines: [[Double]] = []
    @StateVar private var eventIdx: [Int: [ChartEvent]] = [:]
    @StateVar private var pending: [ChartPoint] = []
    @StateVar private var selected: UUID?
    /// A selected indicator, moving average or compare (legend key: "st:<id>", "ma:<id>", "cmp:<symbol>"):
    /// drawn thicker, its legend line highlighted; Delete removes it.
    @StateVar private var selectedSeries: String?
    @FocusState private var chartFocused: Bool
    @StateVar private var ref = ChartRef()
    @StateVar private var fin: Financials?
    @StateVar private var legendHover: String?
    @StateVar private var showMASettings = false
    private var showVolume: Bool { volume && !hidden.contains("volume") }
    private func maVisible(_ ma: MovingAverage) -> Bool { !hidden.contains("ma") && !hidden.contains("ma:\(ma.id)") }
    private func compareVisible(_ s: String) -> Bool { !hidden.contains("cmp:\(s)") }
    /// True when most bars have no range (open = high = low = close): the source only publishes closes.
    private var closeOnly: Bool { isCloseOnly(bars, symbol: symbol) }
    @StateVar private var eventPopover: EventPop?
    @StateVar private var pointer = false

    struct EventPop: Equatable {
        let kind: EventDetailView.Kind
        let date: Date
        let amount: Double?
        let anchor: CGPoint
        var color: Color = .gray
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
        let a = globalOrigin.y + top, b = a + height
        guard b > r.minY - 2, a < r.maxY + 2 else { return 0 }
        return max(0, r.maxX + 6 - globalOrigin.x - 8)
    }

    private let axisWidth: CGFloat = 76
    /// Taller with a second row of times in this device's zone.
    private var timeAxisHeight: CGFloat { secondZone == nil ? 24 : 36 }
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
            let layout = paneLayout(geo.size)
            let paneHs = layout.heights, plot = layout.plot
            let _ = { ref.plotWidth = plot.width; ref.plot = plot; ref.locked = options.locked; ref.paneHs = paneHs }()
            let _ = registerCapture(CaptureSize(size: geo.size, plot: plot, panes: paneHs))
            ZStack(alignment: .topLeading) {
                chartCanvas(plot: plot, panes: paneHs)
                legend(plot: plot)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { mainLegendHeight = $0 }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { mainLegendWidth = $0 }
                    .padding(8).padding(.leading, legendInset(top: plot.minY + 8, height: mainLegendHeight)).offset(y: plot.minY)
                paneLegends(plot: plot, panes: paneHs)
                paneDividers(plot: plot, panes: paneHs, width: geo.size.width)
                if let p = eventPopover { eventCard(p, plot: plot) }
                #if os(iOS)
                // The phone has no Delete key: the selected line gets a Remove button.
                if let k = selectedSeries, paneEditable {
                    HStack(spacing: 10) {
                        Text(seriesName(k)).font(.callout.weight(.medium)).lineLimit(1)
                        Button(role: .destructive) { selectedSeries = nil; removeSeries(k) } label: {
                            Label("Remove", systemImage: "trash")
                        }
                        Button { selectedSeries = nil } label: { Image(systemName: "xmark") }.accessibilityLabel("Deselect")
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
                    .frame(width: axisWidth - 4, height: timeAxisHeight - 4)
                    .offset(x: plot.maxX + 2, y: geo.size.height - timeAxisHeight + 2)
            }
            .background(paper)
            // Where the floating source label (and the scale switches) sit: on the price chart, above indicator panes
            // and the time axis (the core's Chart::source_label_bottom).
            .preference(key: SourceLabelBottomKey.self, value: geo.size.height - plot.maxY + SourceLabelBottomKey.clearance)
            .onGeometryChange(for: CGPoint.self) { $0.frame(in: .global).origin } action: { globalOrigin = $0 }
            .environment(\.colorScheme, T.dark ? .dark : .light)
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                guard !ref.menuOpen else { return }
                if case .active(let p) = phase { hover = p } else { hover = nil }
                if let report = onHoverTime {
                    report(hover.flatMap { h in frame(plot).map { f in bars[min(max(f.index(atX: h.x), 0), bars.count - 1)].time } })
                }
                // Pointing-hand cursor over E / D markers.
                let over = hover.flatMap { h in frame(plot).flatMap { marker(at: h, $0, plot) } } != nil
                if over != pointer {
                    pointer = over
                    #if os(macOS)
                    if over { NSCursor.pointingHand.push() } else { NSCursor.pop() }
                    #endif
                }
            }
            .gesture(DragGesture(minimumDistance: 3)
                .onChanged { g in eventPopover = nil; drag(g, plot: plot) }
                .onEnded { _ in
                    let moved = dragStart != nil && !options.autoScale
                    dragStart = nil; dragHandle = nil; core.viewOp(4, 1); _ = core.priceOp(3, 1)
                    if moved { reportPriceScale() }
                    endPaneStretch()
                })
            .simultaneousGesture(MagnifyGesture()
                .onChanged { g in pinch(g, plot: plot) }
                .onEnded { _ in
                    if pricePinchStart != nil { pricePinchStart = nil; _ = core.priceOp(3, 0); reportPriceScale() }
                    zoomStart = nil; core.viewOp(4, 0); endPaneStretch()
                })
            // While a drawing tool is picked, two quick taps are two points, not "reset view".
            // On the price axis (the chart's or a pane's) it puts that scale back on auto.
            .gesture(SpatialTapGesture(count: 2).onEnded { v in
                if v.location.x > plot.maxX { resetPriceScale(at: v.location.y, plot) } else { resetView() }
            }, including: activeTool == nil ? .all : .subviews)
            .onTapGesture { loc in tap(at: loc, plot: plot) }
            .focusable()
            .focused($chartFocused)
            .focusEffectDisabled()
            #if os(macOS)
            .onDeleteCommand { deleteSelection() }
            #endif
            .onKeyPress(.escape) { eventPopover = nil; pending = []; selected = nil; selectedSeries = nil; onToolFinished(); return .handled }
            .stableContextMenu { chartMenu() }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("chart")
        }
        .onAppear { appeared() }
    }

    private func observersA<V: View>(_ v: V) -> some View {
        v
        .task {
            // Phones without a saved zoom: start at about 5 points per bar rather than the Mac's 150 bars.
            guard !Platform.isMac, savedZoom == nil, legacyBars == nil else { return }
            try? await Task.sleep(for: .milliseconds(60))
            if ref.plotWidth > 0, ref.plotWidth < 700 { applyZoom(defaultCount) }
        }
        // Zoom set from outside (an agent's set_zoom, undo).
        .onChange(of: savedZoom) { _, z in
            if let z, ref.plotWidth > 1, abs(clampCount(Double(ref.plotWidth) / z) - visibleCount) > 0.5 { applyZoom(Double(ref.plotWidth) / z) }
        }
        // Another timeframe: same candle width.
        .onChange(of: interval) { _, _ in restoreZoom() }
        .onChange(of: visibleCount) { _, v in
            reportView()
            // Save the user's zoom once they stop pinching or scrolling (not restores of a saved one).
            if restoringZoom { restoringZoom = false; return }
            zoomSave?.cancel()
            zoomSave = Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(400))
                if !Task.isCancelled, ref.plotWidth > 1 { onZoomChange?(Double(ref.plotWidth) / v) }
            }
        }
    }

    private func observersB<V: View>(_ v: V) -> some View {
        v
        .onChange(of: rightOffset) { _, _ in reportView() }
        .onChange(of: syncView) { _, v in applyView(v) }
        .onChange(of: store.panRequest) { _, r in
            guard paneEditable, let r else { return }
            setView(offset: r.latest ? homeOffset : clampOffset(rightOffset + r.bars))
        }
        .onChange(of: rightOffset) { _, o in if paneEditable { store.panOffset = o } }
        // A chart sitting at the latest bar follows a new right margin.
        .onChange(of: store.rightMargin) { old, new in if abs(rightOffset + Double(old)) < 0.5 { setView(offset: -Double(new)) } }
        // Event cards opened or closed by an AI agent (show_event_card), on the live chart.
        .onChange(of: store.eventCardRequest) { _, r in
            guard paneEditable, let r else { return }
            if r.hide { eventPopover = nil; return }
            guard let f = frame(ref.plot) else { store.eventCardReply = ["missing": "The chart isn't drawn yet: try again"]; return }
            // The core picks the bubble (control::event_card, as on Linux and Windows): of the type asked, the nearest
            // to the date within 4 days; next_earnings without a date: that bubble wherever it is in view.
            let spots = markerSpots(f, ref.plot)
            let items: [[String: Any]] = spots.enumerated().map { k, p in
                ["kind": p.kind == .dividend ? "dividend" : p.kind == .upcoming ? "upcoming" : "earnings", "time": p.date.timeIntervalSince1970, "i": k]
            }
            let pick = RustCore.call("eventCard", ["spots": items, "args": r.args])
            if let k = (pick?["spot"] as? [String: Any])?["i"] as? Int, spots.indices.contains(k) {
                eventPopover = spots[k]
                store.eventCardReply = ["shown": pick?["shown"] as? String ?? ""]
            } else {
                store.eventCardReply = ["missing": pick?["missing"] as? String ?? "No earnings or dividend bubble in view"]
            }
        }
        // The card open now (get_state's event_card): closed by a click or Esc too.
        .onChange(of: eventPopover) { _, p in
            guard paneEditable else { return }
            store.eventCardShown = p.map { "\($0.kind == .dividend ? "dividend" : $0.kind == .upcoming ? "next earnings" : "earnings") \($0.date.formatted(.iso8601.year().month().day()))" }
        }
    }

    private func observersC<V: View>(_ v: V) -> some View {
        v
        .onDisappear { tearDown() }
        .task(id: symbol) { await loadFinancials() }
        .task(id: profileSourceKey) { await loadProfileSources() }
        .onChange(of: events.count) { _, _ in Task { await loadFinancials() } }
        .onChange(of: bars.count) { _, _ in recompute() }
        .onChange(of: bars.last?.close) { _, _ in recompute() }
        .onChange(of: averages) { _, _ in recompute() }
        .onChange(of: studies) { _, _ in recompute() }
        .onReceive(NotificationCenter.default.publisher(for: NetVolumeService.ready)) { _ in netVolumeReady() }
    }

    private func observersD<V: View>(_ v: V) -> some View {
        v
        // Outputs carry theme colors (volume profile value-area lines).
        .onChange(of: ThemeState.shared.id) { _, _ in recompute() }
        .onChange(of: events.count) { _, _ in recompute() }
        .onChange(of: compares) { _, _ in recompute() }
        .onChange(of: options.log) { _, _ in setRange(nil); onSetAutoScale(true) }
        .onChange(of: options.percent) { _, _ in setRange(nil); onSetAutoScale(true) }
        .onChange(of: options.autoScale) { _, auto in autoScaleChanged(auto) }
        .onChange(of: activeTool) { _, _ in pending = [] }
        .modifier(DropRange(keys: [symbol, interval.rawValue, paneEditable ? String(store.priceScaleVersion) : ""], drop: { setRange(nil) }))
    }

    /// Pinch: time zoom, or over the price axis a stretch of prices (that pane's, or the chart's).
    private func pinch(_ g: MagnifyGesture.Value, plot: CGRect) {
                    guard !options.locked else { return }
                    // A pinch that starts over the price axis stretches prices (that pane's, or the chart's), not time.
                    if zoomStart == nil, g.startLocation.x > plot.maxX {
                        if let id = paneAt(g.startLocation.y, plot) {
                            if paneDragStart == nil { paneDragStart = (id, paneScale(id)) }
                            stretchPane(id, pinch: true, Double(g.magnification))
                            return
                        }
                        guard let f = frame(plot) else { return }
                        if pricePinchStart == nil { pricePinchStart = (f.lo, f.hi) }
                        manualRange = core.priceOp(1, Double(g.magnification), pricePinchStart!.lo, pricePinchStart!.hi)
                        if options.autoScale { onSetAutoScale(false) }
                        return
                    }
                    if zoomStart == nil { zoomStart = visibleCount }
                    adopt(core.viewOp(2, Double(g.magnification), .nan, 0, Double(ref.plotWidth)))
    }

    // MARK: Price axis stretch

    private func paneScale(_ id: UUID) -> Double { studies.first { $0.id == id }?.paneScale ?? 1 }

    /// The indicator pane at a y, if any.
    private func paneAt(_ y: CGFloat, _ plot: CGRect) -> UUID? {
        let ps = paneStudies
        guard let k = ChartPanes.pane(atY: y, plot: plot, heights: ref.paneHs, above: panesAbove), k < ps.count else { return nil }
        return ps[k].id
    }

    /// The session stretches the pane from the stretch it began with (`paneDragStart`); ChartView's copy follows.
    private func stretchPane(_ id: UUID, pinch: Bool, _ amount: Double) {
        guard let k = paneStudies.firstIndex(where: { (s: Study) -> Bool in s.id == id }), let start = paneDragStart?.k else { return }
        paneStretch = (id, core.paneOp(pinch ? 0 : 1, k, amount, start))
    }

    private func endPaneStretch() {
        core.paneOp(2)
        guard let p = paneStretch else { paneDragStart = nil; return }
        onPaneScale(p.id, abs(p.k - 1) < 0.02 ? nil : p.k)
        paneStretch = nil; paneDragStart = nil
    }

    private func resetPriceScale(at y: CGFloat, _ plot: CGRect) {
        if let id = paneAt(y, plot) { onPaneScale(id, nil); return }
        setRange(nil)
        onSetAutoScale(true)
        onPriceScaleChange(nil)
    }

    /// Saves the fixed range as a stretch and shift of the auto-fitted one.
    private func reportPriceScale() {
        guard let m = manualRange, let a = ref.autoRange, let ps = ChartViewport.priceScale(manual: m, auto: a) else { return }
        onPriceScaleChange(ps)
    }

    // MARK: Interaction

    /// Bars across the plot: the zoom level, but no wider than the data, so short histories (quarterly, yearly)
    /// fill the chart instead of sitting at the right edge.
    /// Bars across the plot. Not capped at the history: zooming out past it shrinks the candles and leaves room on
    /// the left, so a short history can still be zoomed both ways.
    private var viewCount: Double { visibleCount }
    /// Time sync: tell the grid which time range is visible, and follow the range another chart reports.
    private func reportView() {
        guard let report = onViewChange, !bars.isEmpty else { return }
        let last = Double(bars.count - 1) - rightOffset
        let a = min(max(Int((last - viewCount).rounded()), 0), bars.count - 1), b = min(max(Int(last.rounded()), 0), bars.count - 1)
        report(bars[a].time, bars[b].time)
    }

    private func applyView(_ v: ChartViewSync?) {
        guard let v, bars.count > 1 else { return }
        let a = bars.lastIndex { $0.time <= v.start } ?? 0, b = bars.lastIndex { $0.time <= v.end } ?? 0
        let count = clampCount(Double(max(b - a, 10))), off = Double(bars.count - 1 - b)
        let c: Double = abs(count - visibleCount) > 0.5 ? count : visibleCount
        let o: Double = abs(off - rightOffset) > 0.5 ? ChartViewport.clampOffset(off, count: c, n: bars.count) : rightOffset
        setView(count: c, offset: o)
    }

    /// Sets the zoom without saving it again (it's already the saved one).
    /// The saved candle width (or an old-style saved bar count) as the bars across this chart.
    private func restoreZoom() {
        if let w = savedZoom, w > 0 {
            if ref.plotWidth > 1 { applyZoom(Double(ref.plotWidth) / w) }
        } else if let b = legacyBars {
            applyZoom(b)
            // Save it as a width, so it holds on every timeframe from now on.
            if ref.plotWidth > 1 { onZoomChange?(Double(ref.plotWidth) / clampCount(b)) }
        }
    }

    private func applyZoom(_ z: Double) {
        // Room left past the last bar (for the next earnings date) shrinks with the zoom, so the candles stay in view.
        let v: CoreChart.ViewState = core.viewOp(5, z, .nan, 0, Double(ref.plotWidth))
        guard v.moved else { return }
        restoringZoom = true
        adopt(v)
    }

    /// The shipped zoom: 150 bars on a Mac, about 5 points per bar on a phone.
    private var defaultCount: Double {
        Platform.isMac || ref.plotWidth >= 700 || ref.plotWidth <= 1 ? 150 : clampCount(max(40, ref.plotWidth / 5))
    }
    private func resetView() { setView(count: defaultCount, offset: homeOffset); setRange(nil); onSetAutoScale(true) }
    /// Fixes the session's price range (nil: auto-fitted); ChartView's copy follows.
    private func setRange(_ r: (lo: Double, hi: Double)?) { manualRange = core.priceOp(0, r?.lo ?? .nan, r?.hi ?? .nan) }
    /// The session's view after it moved: ChartView's copies follow (they redraw the chart and run the observers).
    private func adopt(_ v: CoreChart.ViewState) {
        if v.count != visibleCount { visibleCount = v.count }
        if v.offset != rightOffset { rightOffset = v.offset }
    }
    /// Moves the session's view (NaN keeps that number).
    private func setView(count: Double = .nan, offset: Double = .nan) { adopt(core.viewOp(0, count, offset)) }
    /// Where the chart sits at the latest bar: the right margin's empty bars after the last candle.
    private var homeOffset: Double { -Double(store.rightMargin) }
    /// Candles between about 60 px wide (zoomed in) and 1 px (zoomed out), whatever the length of the history.
    private func clampCount(_ c: Double) -> Double { ChartViewport.clampCount(c, plotWidth: ref.plotWidth, n: bars.count) }
    private func clampOffset(_ o: Double) -> Double { ChartViewport.clampOffset(o, count: visibleCount, n: bars.count) }

    /// Trackpad / mouse wheel: scroll down zooms in, scroll up zooms out; sideways scroll pans.

    private func installScrollMonitor() {
        #if os(macOS)
        if scrollMonitor != nil { return }
        scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
            // Only scrolls aimed at a chart window: the hover point can be stale while another window (Settings, a
            // sheet) lies over the chart, and the wheel over that window must scroll that window.
            guard hover != nil, !ref.locked, WindowTracker.id(of: e.window) != nil else { return e }
            let dx = e.scrollingDeltaX, dy = e.scrollingDeltaY
            // Sideways pans; dy > 0 zooms in, dy < 0 zooms out.
            adopt(core.viewOp(1, Double(dx), Double(dy), e.hasPreciseScrollingDeltas ? 1 : 0, Double(ref.plotWidth)))
            return nil
        }
        #endif
    }

    private func chartPoint(_ loc: CGPoint, _ f: Frame) -> ChartPoint {
        // Magnet mode (or ⌘ held) snaps to the nearest wick end or body end (high, low, open, close) of the bar under
        // the cursor, so measured percentages are exact. One function for the preview, clicks and handle drags.
        if MagnetState.shared.active, !bars.isEmpty {
            let b = bars[Magnet.barIndex(fIndex: f.fIndex(atX: loc.x), count: bars.count)]
            return ChartPoint(time: b.time, price: Magnet.snapPrice(b, pointerY: loc.y, y: { f.y($0) }))
        }
        return ChartPoint(time: time(atIndex: f.fIndex(atX: loc.x)), price: f.price(atY: loc.y))
    }

    private func drag(_ g: DragGesture.Value, plot: CGRect) {
        guard !options.locked, activeTool == nil, let f = frame(plot) else { return }
        // Dragging a handle of the selected drawing moves that point (or the whole drawing from its body).
        if dragHandle == nil, dragStart == nil, let id = selected, let d = drawings.first(where: { $0.id == id }) {
            if let k = ChartDrawings.handle(at: g.startLocation, in: handles(d, f), reach: Platform.isMac ? 9 : 24) {
                dragHandle = (id, k, d, chartPoint(g.startLocation, f))
            } else if hitTest(d, g.startLocation, f) {
                dragHandle = (id, -1, d, chartPoint(g.startLocation, f))
            }
        }
        if let h = dragHandle {
            // A handle moves its point; the body moves the whole drawing by the drag delta (in bars and price).
            onUpdateDrawing(ChartDrawings.dragged(h.original, handle: h.which, from: h.startPoint, to: chartPoint(g.location, f), bars: bars))
            return
        }
        // Dragging an indicator pane's axis stretches that pane only.
        if dragStart == nil, g.startLocation.x > plot.maxX, let id = paneDragStart?.id ?? paneAt(g.startLocation.y, plot) {
            if paneDragStart == nil { paneDragStart = (id, paneScale(id)) }
            stretchPane(id, pinch: false, Double(g.translation.height))
            return
        }
        if dragStart == nil { dragStart = (rightOffset, (f.lo, f.hi), g.startLocation.x > plot.maxX) }
        let s = dragStart!
        // Fixes the price scale (the session moves it from the range the drag began with) and turns "auto" off:
        // `how` 2 on the price axis, else 0 or 1 (inverted) over the plot.
        func setManual(_ how: Double) {
            manualRange = core.priceOp(2, Double(g.translation.height), s.range.lo, s.range.hi, Double(plot.height), how)
            if options.autoScale { onSetAutoScale(false) }
        }
        if s.axis {
            // Dragging the price axis stretches (up) or squeezes (down) the scale around its middle.
            setManual(2)
            return
        }
        adopt(core.viewOp(3, Double(g.translation.width), Double(f.perBar)))
        // While auto is on, small vertical wobble during a sideways pan doesn't unfix the scale.
        guard !options.autoScale || abs(g.translation.height) > 12 else { return }
        setManual(options.inverted ? 1 : 0)
    }

    private func tap(at loc: CGPoint, plot: CGRect) {
        // A click in an indicator pane selects its indicator.
        if activeTool == nil, let k = ChartPanes.pane(at: loc, plot: plot, heights: ref.paneHs, above: panesAbove), k < paneStudies.count {
            selected = nil
            selectedSeries = paneEditable ? "st:\(paneStudies[k].id)" : nil
            return
        }
        guard plot.contains(loc), let f = frame(plot) else { return }
        if activeTool == nil, let m = marker(at: loc, f, plot) {
            // A second click on the same bubble closes its card.
            eventPopover = eventPopover.map { $0.date == m.date && $0.kind == m.kind } == true ? nil : m
            return
        }
        if eventPopover != nil { eventPopover = nil; return }   // a click elsewhere closes the card
        if let tool = activeTool, !options.locked {
            pending.append(chartPoint(Magnet.clickLocation(loc, hover: hover), f))
            guard pending.count >= tool.clicks else { return }
            var d = Drawing(tool: tool, a: pending[0], b: pending.count > 1 ? pending[1] : pending[0])
            if tool == .parallelChannel { d.c = pending[2] }
            if tool == .longPosition || tool == .shortPosition {
                // Second click sets the target; the stop starts at half the distance on the other side (2R).
                d.c = ChartPoint(time: d.b.time, price: d.a.price - (d.b.price - d.a.price) / 2)
            }
            onAddDrawing(d)
            selected = d.id
            pending = []
            onToolFinished()
            return
        }
        selected = drawings.first { hitTest($0, loc, f) }?.id
        selectedSeries = selected == nil && paneEditable ? seriesHit(loc, f) : nil
    }

    /// The front-most line (moving average, overlay indicator, compare) within a few points of a click.
    private func seriesHit(_ loc: CGPoint, _ f: Frame) -> String? {
        let i = f.index(atX: loc.x)
        guard i >= 0, i < bars.count else { return nil }
        let tol: CGFloat = 6
        // Distance from the click to a line's segment around bar i.
        func near(_ v: [Double], base: Double? = nil, y: ((Double) -> CGFloat)? = nil) -> Bool {
            let yf = y ?? { f.y($0, base: base) }
            for j in max(i - 1, 0)...min(i + 1, v.count - 1) where j < v.count && !v[j].isNaN {
                if abs(yf(v[j]) - loc.y) <= tol, abs(f.x(j) - loc.x) <= max(f.perBar, tol) { return true }
                if j + 1 < v.count, !v[j + 1].isNaN, loc.x >= f.x(j), loc.x <= f.x(j + 1) {
                    let t = (loc.x - f.x(j)) / max(f.x(j + 1) - f.x(j), 0.001)
                    let yy = yf(v[j]) + (yf(v[j + 1]) - yf(v[j])) * t
                    if abs(yy - loc.y) <= tol { return true }
                }
            }
            return false
        }
        for key in layerKeys.reversed() {
            if key == "volume", showVolume {
                // A volume bar (bottom 18% of the plot), or just above its top.
                var maxVol = 0.0
                for j in f.start..<f.end { maxVol = max(maxVol, bars[j].volume) }
                let vh = ref.plot.height * 0.18
                if maxVol > 0, loc.y >= ref.plot.maxY - vh, loc.y >= ref.plot.maxY - CGFloat(bars[i].volume / maxVol) * vh - 4 { return key }
            } else if key == "ma" {
                for (k, ma) in averages.enumerated().reversed() where k < maLines.count && maVisible(ma) && near(maLines[k]) { return "ma:\(ma.id)" }
            } else if key.hasPrefix("cmp:"), let k = compares.firstIndex(where: { "cmp:\($0.symbol)" == key }), k < compareLines.count,
                      compareVisible(compares[k].symbol) {
                let line = compareLines[k]
                let cb = ChartSeries.scaling(line, view: f.axesView).base
                if near(line, base: options.percent ? cb : nil) { return key }
            } else if let st = studies.first(where: { "st:\($0.id)" == key }), studyVisible(st), st.kind == .vpFixed || st.kind == .vpVisible {
                if onProfile(st, loc, f, ref.plot) { return key }
            } else if let st = studies.first(where: { "st:\($0.id)" == key }), studyVisible(st), let out = overlayOutput(st, f) {
                if out.lines.contains(where: { !$0.hidden && $0.style != .histogram && near($0.values, y: { f.y($0) }) }) { return key }
            }
        }
        return nil
    }

    /// Delete / Backspace: the selected drawing, or the selected indicator, moving average or compare.
    /// Closes the indicator's settings if they're open and ends any edit, then removes it.
    private func removeStudySafely(_ id: UUID) {
        if studySettings == id { studySettings = nil }
        removeAfterEditing { onRemoveStudy(id) }
    }

    private func deleteSelection() {
        if let s = selected { onDeleteDrawing(s); selected = nil; return }
        guard paneEditable, let k = selectedSeries else { return }
        selectedSeries = nil
        removeSeries(k)
    }

    private func seriesName(_ k: String) -> String {
        if k.hasPrefix("ma:"), let ma = averages.first(where: { "ma:\($0.id)" == k }) { return ma.label }
        if k.hasPrefix("cmp:") { return SymbolMap.display(String(k.dropFirst(4))) }
        if k == "volume" { return "Volume" }
        if let st = studies.first(where: { "st:\($0.id)" == k }) { return st.kind.rawValue }
        return k
    }

    private func removeSeries(_ k: String) {
        if k.hasPrefix("st:"), let id = UUID(uuidString: String(k.dropFirst(3))) { removeStudySafely(id) }
        else if k.hasPrefix("ma:"), let id = UUID(uuidString: String(k.dropFirst(3))) { store.movingAverages.removeAll { $0.id == id } }
        else if k.hasPrefix("cmp:") { onRemoveCompare(String(k.dropFirst(4))) }
        else if k == "volume" || k == "ma" { if k == "ma" { showMASettings = false }; removeAfterEditing { store.removeBuiltin(k) } }
    }

    /// What the legend, hit tests and menus read (the core session recomputes what is drawn); timed into the frame bench.
    private func recompute() { ChartCaptures.shared.timedData { recomputeData() } }

    private func recomputeData() {
        var so: [UUID: StudyOutput] = [:]
        // The studies as the core session computed them for its draw list (once a tick); those it didn't (hidden ones)
        // here. Volume profiles have no lines (ChartView builds them: recomputeProfiles).
        let computed: [Study] = studies.filter { $0.kind != .netVolume && $0.kind != .vpVisible && $0.kind != .vpFixed }
        for s in studies where s.kind == .vpVisible || s.kind == .vpFixed { so[s.id] = s.styled(StudyOutput()) }
        let c: CoreChart = core
        c.mirror(coreInput)
        // The averages' values as the session computed them (each still computed here if it has none).
        maLines = averages.map { (m: MovingAverage) -> [Double] in c.maValues(m.id) ?? m.values(bars) }
        let fromCore: [StudyOutput?] = c.studies(ids: computed.map(\.id)) ?? Array(repeating: nil, count: computed.count)
        let missing: [Study] = zip(computed, fromCore).filter { $0.1 == nil }.map(\.0)
        let own: [StudyOutput] = missing.isEmpty ? [] : Study.computeAll(missing, bars, intraday: interval.isIntraday, utcSessions: utcSessions)
        for (s, o) in zip(missing, own) { so[s.id] = s.styled(o) }
        for (s, o) in zip(computed, fromCore) { if let o { so[s.id] = s.styled(o) } }
        for s in studies where s.kind == .netVolume {
            so[s.id] = s.styled(NetVolumeService.output(s, symbol: symbol, interval: interval, bars: bars))
        }
        studyOut = so
        recomputeProfiles()
        // Each compare series lined up with the main bars, and the bar each event marks (the core's rules).
        let intraday = interval.isIntraday
        let cc: CoreChart = core
        compareLines = compares.map { (c: CompareSeries) -> [Double] in cc.compareValues(c.symbol) ?? ChartSeries.align(c.bars, to: bars, intraday: intraday) }
        eventIdx = cc.eventIndex(events)
    }

    // MARK: Time <-> index

    private func time(atIndex x: Double) -> Date { ChartDrawings.time(atIndex: x, bars: bars) }

    /// The fractional bar index of a time (past either end by the bar spacing).
    private func index(of t: Date) -> Double { ChartDrawings.index(of: t, bars: bars) }

    // MARK: Geometry

    private struct Frame {
        let start: Int, end: Int          // visible bar indices [start, end)
        let lastIndexF: Double            // fractional index at the right edge
        let perBar: CGFloat
        let lo: Double, hi: Double        // in scale units
        let plot: CGRect
        let opts: ChartOptions
        let base: Double                  // percent-mode reference price (main series)

        func x(_ i: Double) -> CGFloat { plot.maxX - CGFloat(lastIndexF - i + 0.5) * perBar }
        func x(_ i: Int) -> CGFloat { x(Double(i)) }
        func fIndex(atX x: CGFloat) -> Double { lastIndexF + 0.5 - Double((plot.maxX - x) / perBar) }
        /// Bars are centred on their index, so the bar under x is the nearest index.
        func index(atX x: CGFloat) -> Int { safeInt(fIndex(atX: x).rounded()) }

        /// price -> scale units (log and/or percent aware)
        func v(_ p: Double, base b: Double? = nil) -> Double {
            let b = b ?? base
            if opts.percent { return opts.log ? log(max(p / b, 1e-9)) : (p / b - 1) * 100 }
            return opts.log ? log(max(p, 1e-9)) : p
        }
        func price(fromV u: Double) -> Double {
            if opts.percent { return opts.log ? exp(u) * base : (u / 100 + 1) * base }
            return opts.log ? exp(u) : u
        }
        /// scale units -> axis label value (price, or percent in percent mode)
        func label(fromV u: Double) -> Double {
            if opts.percent { return opts.log ? (exp(u) - 1) * 100 : u }
            return opts.log ? exp(u) : u
        }
        func yV(_ u: Double) -> CGFloat {
            let t = CGFloat((u - lo) / (hi - lo))
            return opts.inverted ? plot.minY + t * plot.height : plot.maxY - t * plot.height
        }
        func y(_ p: Double, base b: Double? = nil) -> CGFloat { yV(v(p, base: b)) }
        var axesView: ChartAxes.View {
            ChartAxes.View(start: start, end: end, lastIndexF: lastIndexF, perBar: perBar, lo: lo, hi: hi, plot: plot, base: base,
                           log: opts.log, percent: opts.percent, inverted: opts.inverted)
        }
        func price(atY y: CGFloat) -> Double {
            var t = Double((plot.maxY - y) / plot.height)
            if opts.inverted { t = 1 - t }
            return price(fromV: lo + t * (hi - lo))
        }
    }

    private func frame(_ plot: CGRect) -> Frame? {
        // The compare lines shown (hidden ones don't widen the range).
        var lines: [[Double]] = []
        for (k, line) in compareLines.enumerated() where line.count == bars.count && (k >= compares.count || compareVisible(compares[k].symbol)) {
            lines.append(line)
        }
        guard let fit = ChartViewport.fit(bars: bars, compares: lines, offset: rightOffset, count: viewCount, plot: plot, options: options,
                                          showVolume: showVolume, manual: manualRange, scale: savedPriceScale) else { return nil }
        ref.autoRange = fit.auto
        if options.autoScale { ref.lastRange = fit.auto }
        return Frame(start: fit.start, end: fit.end, lastIndexF: fit.lastIndexF, perBar: fit.perBar,
                     lo: fit.lo, hi: fit.hi, plot: plot, opts: options, base: fit.base)
    }

    // MARK: Drawing

    /// The chart: the core session's draw list (ChartDrawList.swift), painted with this platform's text and paths.
    private func draw(_ ctx: GraphicsContext, plot: CGRect, panes: [CGFloat] = []) {
        drawCore(ctx, plot: plot, panes: panes)
    }

    /// The core session's draw list for this chart (ChartDrawList.swift).
    /// The chart's core session (made on first use).
    private var core: CoreChart {
        if let c = ref.core { return c }
        let c = CoreChart(dark: T.dark)
        c.viewOp(0, visibleCount, rightOffset)
        _ = c.priceOp(0, manualRange?.lo ?? .nan, manualRange?.hi ?? .nan)
        ref.core = c
        return c
    }

    /// What the session is told the chart shows (it recomputes only when this or the bars change).
    private var coreInput: CoreChart.Input {
        CoreChart.Input(symbol: symbol, interval: interval, bars: bars, compares: compares, averages: averages, studies: studies,
                        drawings: drawings, options: options, style: style, theme: T, layers: layers, hidden: hidden, volume: volume,
                        events: events, nextEarnings: nextEarnings, quarterly: fin?.quarterly ?? [], fine: fineBars,
                        priceScale: savedPriceScale, selectedSeries: selectedSeries, selectedDrawing: selected,
                        zone: chartCalendar.timeZone, secondZone: secondZone, activeTool: activeTool, pending: pending,
                        magnetActive: MagnetState.shared.active, utcSessions: utcSessions, quote: liveQuote)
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

    private func drawCore(_ ctx: GraphicsContext, plot: CGRect, panes: [CGFloat]) {
        let core: CoreChart = core
        core.mirror(coreInput)
        if paneEditable { CoreChart.live = core }
        let size = CGSize(width: plot.maxX + axisWidth, height: plot.height + panes.reduce(0, +) + timeAxisHeight)
        // What drawing labels keep clear of: the legend, and the floating drawing tools (Mac) in this chart's coordinates.
        let inset: CGFloat = legendInset(top: plot.minY + 8, height: mainLegendHeight)
        var keepouts: [CGRect] = [CGRect(x: plot.minX + 8 + inset, y: plot.minY + 8, width: mainLegendWidth, height: mainLegendHeight)]
        if legendClearance != .zero { keepouts.append(legendClearance.offsetBy(dx: -globalOrigin.x, dy: -globalOrigin.y)) }
        core.view(size: size, hover: hover, sync: hover == nil ? syncTime : nil, keepouts: keepouts)
        core.paint(ctx)
    }

    /// Oscillator panes under the price chart, each with its own scale, guide levels and last-value tag.
    private func paneTop(_ plot: CGRect, _ panes: [CGFloat], _ k: Int) -> CGFloat {
        ChartPanes.top(k, plot: plot, heights: panes, above: panesAbove)
    }

    /// The price chart's layers back to front.
    private var layerKeys: [String] {
        Layers.resolve(layers, present: Layers.present(studies: studies, hasAverages: !averages.isEmpty, hasVolume: volume, compares: compares.map(\.symbol)),
                       studies: studies)
    }


    private func paneLabel(_ v: Double, _ precision: Int? = nil) -> String {
        if let p = precision { return String(format: "%.\(p)f", v) }
        let a = abs(v)
        if a == 0 { return "0" }
        if a >= 1e5 { return (v < 0 ? "-" : "") + compact(a) }
        if a >= 100 { return String(format: "%.0f", v) }
        if a >= 1 { return String(format: "%.2f", v) }
        return String(format: "%.4f", v)
    }

    /// Legend rows for overlays (inside the main legend) and one per pane.
    private func studyLegendRow(_ st: Study, index i: Int, onUp: (() -> Void)? = nil, onDown: (() -> Void)? = nil) -> some View {
        legendRow("st:\(st.id)", hidden: !studyVisible(st), onGear: { studySettings = st.id }, onRemove: { removeStudySafely(st.id) },
                  onUp: onUp, onDown: onDown) {
            Text(st.title).foregroundStyle(.secondary)
            if let out = ref.visibleVWAP[st.id]?.out ?? studyOut[st.id] {
                // A VWAP's legend shows the VWAP only, not each band.
                ForEach(Array((st.kind == .vwap ? Array(out.lines.prefix(1)) : out.lines.filter { !$0.hidden }).enumerated()), id: \.offset) { _, l in
                    let v = i < l.values.count ? l.values[i] : .nan
                    Text(v.isNaN ? "–" : out.precision.map { String(format: "%.\($0)f", v) } ?? (st.kind.overlay ? fmt(v) : paneLabel(v))).foregroundColor(tc(l.colorHex))
                }
                if let note = out.note { Text(note).foregroundStyle(.secondary).help(out.noteDetail ?? "") }
            }
        }
        .popover(isPresented: Binding(get: { studySettings == st.id }, set: { if !$0 { studySettings = nil } }), arrowEdge: .bottom) {
            #if os(iOS)
            NavigationStack {
                StudySettings(id: st.id).environment(store)
                    .navigationTitle(st.kind.rawValue).navigationBarTitleDisplayMode(.inline)
                    .toolbar { Button("Done") { studySettings = nil } }
            }
            #else
            StudySettings(id: st.id).environment(store)
            #endif
        }
    }

    /// Drag the line above a pane to resize it.
    @ViewBuilder private func paneDividers(plot: CGRect, panes: [CGFloat], width: CGFloat) -> some View {
        ForEach(Array(paneStudies.enumerated()), id: \.element.id) { k, st in
            if k < panes.count {
                Color.clear
                    .frame(width: width, height: 7)
                    .contentShape(Rectangle())
                    .hoverCursor(true)
                    .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .local)
                        .onChanged { v in
                            let start = paneDrag?.id == st.id ? paneDrag!.start : panes[k]
                            // Above the price chart the handle is the pane's bottom edge, below it its top edge.
                            let dh = k < panesAbove ? v.translation.height : -v.translation.height
                            paneDrag = (st.id, start, CGFloat(core.paneOp(3, k, Double(dh), Double(start))))
                        }
                        .onEnded { _ in
                            if let p = paneDrag, paneEditable { store.setPaneHeight(p.id, Double(p.height)) }
                            paneDrag = nil; core.paneOp(4)
                        })
                    .offset(y: paneTop(plot, panes, k) + (k < panesAbove ? panes[k] : 0) - 3)
                    .help("Drag to resize")
            }
        }
    }

    @ViewBuilder private func paneLegends(plot: CGRect, panes: [CGFloat]) -> some View {
        if !panes.isEmpty, let f = frame(plot), let lg = ChartAxes.legend(bars: bars, view: f.axesView, hover: hover, needY: false, compares: []) {
            let i = lg.index
            // Positions in the whole stack, the price chart included: any pane can move past it.
            let n = paneStudies.count + 1
            ForEach(Array(paneStudies.enumerated()), id: \.element.id) { k, st in
                let pos = k < panesAbove ? k : k + 1
                studyLegendRow(st, index: i,
                               onUp: pos > 0 && paneEditable ? { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(st.id, by: -1) } } : nil,
                               onDown: pos < n - 1 && paneEditable ? { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(st.id, by: 1) } } : nil)
                    .font(.system(size: 11).monospacedDigit())
                    .padding(.leading, 8 + legendInset(top: paneTop(plot, panes, k) + 3, height: 18))
                    .offset(y: paneTop(plot, panes, k) + 3)
            }
        }
    }

    /// Date labels along the bottom, years, months, days or times depending on zoom.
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
        restoreZoom()
        // The plot's width is known after the first layout.
        DispatchQueue.main.async { restoreZoom() }
    }

    /// Debug hooks for captures without clicks, 5 s after the chart appears (it has its data then):
    /// CHARTIZER_SELECT=line|volume selects what a click would (the front-most line found scanning down at a recent
    /// bar, or the volume bars), as Linux's CHARTIZER_CHART_MENU=line and Android's select_series do;
    /// CHARTIZER_CARD=earnings|dividend|upcoming opens the card of the latest bubble of that kind in view.
    private func debugSelectHooks() {
        let env = ProcessInfo.processInfo.environment
        guard paneEditable, env["CHARTIZER_SELECT"] != nil || env["CHARTIZER_CARD"] != nil else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
            guard let f = frame(ref.plot), !bars.isEmpty else { return }
            let plot = ref.plot
            if let what = env["CHARTIZER_SELECT"] {
                let x = f.x(max(f.end - 6, f.start))
                let ys = stride(from: plot.minY + 4, to: plot.maxY - 2, by: 2)
                let hit = what == "volume" ? seriesHit(CGPoint(x: x, y: plot.maxY - 2), f)
                    : ys.lazy.compactMap { seriesHit(CGPoint(x: x, y: $0), f) }.first { $0 != "volume" }
                if let hit { selected = nil; selectedSeries = hit; chartFocused = true }
            }
            if let kind = env["CHARTIZER_CARD"] {
                eventPopover = markerSpots(f, plot).filter { "\($0.kind)" == kind }.max { $0.date < $1.date }
            }
        }
    }

    private func netVolumeReady() {
        if studies.contains(where: { $0.kind == .netVolume }) { recompute() }
    }

    private func autoScaleChanged(_ auto: Bool) {
        if auto {
            setRange(nil)
            if savedPriceScale != nil { onPriceScaleChange(nil) }
            return
        }
        let noRange: Bool = manualRange == nil
        let noSaved: Bool = savedPriceScale == nil
        if noRange && noSaved { setRange(ref.lastRange) }
    }

    /// The chart itself, in one Canvas (timed with CHARTIZER_FRAME_BENCH).
    private func chartCanvas(plot: CGRect, panes: [CGFloat]) -> some View {
        Canvas(rendersAsynchronously: false) { (ctx: inout GraphicsContext, _: CGSize) in
            ChartCaptures.shared.timed { draw(ctx, plot: plot, panes: panes) }
            if !bars.isEmpty { ChartCaptures.shared.notePaint() }
        }
    }

    /// Lets window captures draw this chart's canvas offscreen (ChartCaptures): the same `draw`, at the view's size.
    private func registerCapture(_ c: CaptureSize) {
        let view = self
        ChartCaptures.shared.set(ref) { (scale: CGFloat) -> (image: CGImage, frame: CGRect)? in
            let canvas = Canvas(rendersAsynchronously: false) { ctx, _ in ChartCaptures.shared.timed { view.draw(ctx, plot: c.plot, panes: c.panes) } }
                .frame(width: c.size.width, height: c.size.height)
                .background(paper)
                .environment(\.colorScheme, T.dark ? .dark : .light)
            let r = ImageRenderer(content: canvas)
            r.scale = scale
            guard let img = r.cgImage else { return nil }
            return (img, CGRect(origin: view.globalOrigin, size: c.size))
        }
    }

    private func tearDown() {
        ChartCaptures.shared.remove(ref)
        ref.menuObservers.forEach { NotificationCenter.default.removeObserver($0) }; ref.menuObservers = []
        #if os(macOS)
        if let m = scrollMonitor { NSEvent.removeMonitor(m); scrollMonitor = nil }
        if pointer { NSCursor.pop(); pointer = false }
        #endif
    }

    private func loadFinancials() async {
        guard fin == nil, !symbol.isEmpty, !events.isEmpty else { return }
        fin = try? await FinancialsProvider.shared.load(symbol)
    }

    /// The next earnings date: the financials' once loaded, else the one the chart opened with.
    private var nextEarnings: Date? { store.showEvents ? fin.map(\.nextEarnings) ?? openingEarnings : nil }

    /// Screen positions of every E / D marker (past events stacked above the time axis, plus the next earnings date).
    /// E / D bubbles along the bottom of the plot. Bubbles that would overlap (same bar, or bars a few pixels apart
    /// at this zoom) stack upwards, each still centered on its own bar, so every one stays fully visible and clickable.
    private func markerSpots(_ f: Frame, _ plot: CGRect) -> [EventPop] {
        var items: [EventMarkers.Item] = []
        for (i, evs) in eventIdx where i >= f.start && i < f.end {
            for e in evs {
                let kind: EventDetailView.Kind = e.kind == .dividend ? .dividend : .earnings
                items.append(EventMarkers.Item(x: Double(f.x(i)), kind: kind, value: e.value, estimate: e.estimate, time: e.time))
            }
        }
        if let next = nextEarnings, let last = bars.last, next > last.time {
            let x = f.x(index(of: next))
            if x > plot.minX, x < plot.maxX {
                items.append(EventMarkers.Item(x: Double(x), kind: .upcoming, value: nil, estimate: nil, time: next))
            }
        }
        let spots = EventMarkers.layout(items, quarterly: fin?.quarterly ?? [], plotMaxY: Double(plot.maxY), r: Double(Self.markerR))
        return spots.map { (s: EventMarkers.Spot) -> EventPop in
            let e = items[s.index]
            return EventPop(kind: e.kind, date: e.time, amount: e.value, anchor: CGPoint(x: e.x, y: s.y), color: markerColor(s.tone))
        }
    }

    private func markerColor(_ t: EventMarkers.Tone) -> Color {
        switch t {
        case .blue: return toolBlue
        case .up: return tc(Palette.up)
        case .down: return tc(Palette.down)
        case .gray: return tc(Palette.gray)
        case .guide: return Color(hex: T.guide)
        }
    }

    /// The event's card: above its bubble, outlined in the bubble's color, with a tail pointing at it. It stays
    /// inside the price plot; near an edge the card shifts and the tail stays on the bubble.
    @ViewBuilder private func eventCard(_ open: EventPop, plot: CGRect) -> some View {
        // Where the bubble is now: the card follows it as the chart pans or zooms, and hides while it is out of view.
        if let p = frame(plot).flatMap({ markerSpots($0, plot).first { $0.kind == open.kind && $0.date == open.date } }) {
            eventCardBody(p, plot: plot)
        }
    }

    @ViewBuilder private func eventCardBody(_ p: EventPop, plot: CGRect) -> some View {
        let w = cardSize.width, h = cardSize.height, tail: CGFloat = 7
        let x = min(max(p.anchor.x - w / 2, plot.minX + 4), max(plot.maxX - w - 4, plot.minX + 4))
        let y = max(p.anchor.y - Self.markerR - 4 - tail - h, plot.minY + 4)
        let tailX = min(max(p.anchor.x - x, 14), w - 14)
        EventDetailView(kind: p.kind, date: p.date, symbol: symbol, amount: p.amount, accent: p.color)
            .fixedSize()
            .background(EventCardShape(tailX: tailX, tail: tail).fill(paper).shadow(color: .black.opacity(0.18), radius: 6, y: 2))
            .overlay(EventCardShape(tailX: tailX, tail: tail).stroke(p.color, lineWidth: 1.5))
            .onGeometryChange(for: CGSize.self) { $0.size } action: { cardSize = $0 }
            .contentShape(Rectangle())
            .onTapGesture {}                    // clicks inside the card don't reach the chart
            .offset(x: x, y: y)
            .transition(.opacity)
    }

    /// The bubble nearest the point (not the one drawn on top), within reach: the bubble, or a finger's width on a phone.
    private func marker(at p: CGPoint, _ f: Frame, _ plot: CGRect) -> EventPop? {
        let reach: CGFloat = Platform.isPhone ? 22 : Self.markerR + 2
        let spots = markerSpots(f, plot)
        let pts = spots.map { (m: EventPop) -> (x: Double, y: Double) in (Double(m.anchor.x), Double(m.anchor.y)) }
        return EventMarkers.hit(pts, (Double(p.x), Double(p.y)), reach: Double(reach)).map { spots[$0] }
    }

    // MARK: User drawings

    private func point(_ p: ChartPoint, _ f: Frame) -> CGPoint { CGPoint(x: f.x(index(of: p.time)), y: f.y(p.price)) }

    private func handles(_ d: Drawing, _ f: Frame) -> [CGPoint] {
        var pts = [point(d.a, f), point(d.b, f)]
        if let c = d.c { pts.append(point(c, f)) }
        return pts
    }

    private func hitTest(_ d: Drawing, _ pt: CGPoint, _ f: Frame) -> Bool {
        ChartDrawings.hit(d.tool, a: point(d.a, f), b: point(d.b, f), c: d.c.map { point($0, f) }, plot: f.plot, at: pt,
                          width: Platform.isMac ? 10 : 28)
    }

    // MARK: Legend

    @ViewBuilder private func legend(plot: CGRect) -> some View {
        if let f = frame(plot), let lg = ChartAxes.legend(bars: bars, view: f.axesView, hover: hover, needY: true,
                                                          compares: compares.indices.map { (k: Int) -> [Double] in k < compareLines.count ? compareLines[k] : [] }) {
            let i = lg.index
            let b = bars[i]
            let vc = b.close >= b.open ? upColor : downColor
            let chg = lg.change, chgPct = lg.changePct
            let narrow = plot.width < 520
            VStack(alignment: .leading, spacing: 3) {
                if narrow {
                    HStack(spacing: 6) {
                        Text("O").foregroundStyle(.secondary) + Text(fmt(b.open))
                        Text("H").foregroundStyle(.secondary) + Text(fmt(b.high))
                        Text("L").foregroundStyle(.secondary) + Text(fmt(b.low))
                        Text("C").foregroundStyle(.secondary) + Text(fmt(b.close))
                    }
                    .lineLimit(1).allowsHitTesting(false)
                } else {
                HStack(spacing: 8) {
                    // "ZC1! · Corn Futures · CBOT · W": what the chart is, shortened first when the chart is narrow.
                    Text(([SymbolMap.display(symbol), SymbolNames.shared.legendLabel(symbol)].compactMap { $0 } + [interval.rawValue]).joined(separator: " · "))
                        .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).layoutPriority(-1)
                    Text("O").foregroundStyle(.secondary) + Text(fmt(b.open))
                    Text("H").foregroundStyle(.secondary) + Text(fmt(b.high))
                    Text("L").foregroundStyle(.secondary) + Text(fmt(b.low))
                    Text("C").foregroundStyle(.secondary) + Text(fmt(b.close))
                    Text(fmtChange(chg, price: b.close) + String(format: " (%+.2f%%)", chgPct)).foregroundColor(chg >= 0 ? upColor : downColor)
                    if closeOnly { Text("close only").font(.system(size: 10)).foregroundStyle(.secondary) }
                }
                .allowsHitTesting(false)
                }
                // The indicator rows fold to a count (the chevron under them), as one setting for every chart.
                let showsVolume = volume && bars.contains(where: { $0.volume > 0 })
                let rowCount = (averages.isEmpty ? 0 : 1) + studies.filter(\.kind.overlay).count + (showsVolume ? 1 : 0)
                let folded = store.legendFolded && rowCount > 0
                if !averages.isEmpty, !folded {
                    legendRow("ma", hidden: hidden.contains("ma"), onGear: { showMASettings = true },
                              onRemove: paneEditable ? { removeSeries("ma") } : nil) {
                        Text(MovingAverage.title(averages, narrow: narrow)).foregroundStyle(.secondary)
                        // Narrow charts: as many values as fit (about 55 points each).
                        ForEach(Array(averages.enumerated().prefix(narrow ? max(Int((plot.width - 110) / 55), 0) : averages.count)), id: \.element.id) { k, ma in
                            let v = k < maLines.count && i < maLines[k].count ? maLines[k][i] : .nan
                            Text(v.isNaN ? "–" : fmt(v)).foregroundColor(tc(ma.colorHex))
                                .opacity(maVisible(ma) ? 1 : 0.35)
                                .help(ma.label)
                        }
                    }
                    .popover(isPresented: $showMASettings, arrowEdge: .bottom) {
                        let editor = MovingAverageEditor(isHidden: { hidden.contains("ma:\($0)") }, toggleHidden: { onToggleHidden("ma:\($0)") })
                            .environment(store)
                        #if os(iOS)
                        NavigationStack {
                            editor.navigationTitle("Moving Averages").navigationBarTitleDisplayMode(.inline)
                                .toolbar { Button("Done") { showMASettings = false } }
                        }
                        #else
                        ScrollView { editor }.frame(maxHeight: 620)
                        #endif
                    }
                }
                if !folded { ForEach(studies.filter(\.kind.overlay)) { st in studyLegendRow(st, index: i) } }
                if showsVolume, !folded {
                    legendRow("volume", hidden: hidden.contains("volume"), onRemove: paneEditable ? { removeSeries("volume") } : nil) {
                        Text(SymbolMap.yahoo(symbol).hasSuffix("=F") ? "Vol (front-month futures) " : "Vol ").foregroundStyle(.secondary) + Text(b.volume > 0 ? compact(b.volume) : "—").foregroundColor(vc)
                    }
                }
                if rowCount > 0 {
                    Button { withAnimation(.snappy(duration: 0.15)) { store.legendFolded.toggle() } } label: {
                        HStack(spacing: 4) {
                            Image(systemName: folded ? "chevron.down" : "chevron.up").font(.system(size: 9, weight: .semibold))
                            if folded { Text(rowCount == 1 ? "1 indicator" : "\(rowCount) indicators").font(.system(size: 11)) }
                        }
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6).padding(.vertical, 3)
                        .background(RoundedRectangle(cornerRadius: 4).fill(Color(hex: T.hover).opacity(folded ? 1 : 0.6)))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip(folded ? "Show the indicator rows" : "Hide the indicator rows")
                    .accessibilityLabel(folded ? "Show the indicator rows" : "Hide the indicator rows")
                }
                ForEach(Array(compares.enumerated()), id: \.element.symbol) { k, c in
                    let v = k < lg.compares.count ? lg.compares[k] : .nan
                    legendRow("cmp:\(c.symbol)", hidden: !compareVisible(c.symbol), onRemove: { onRemoveCompare(c.symbol) }) {
                        Circle().fill(tc(c.colorHex)).frame(width: 8, height: 8)
                        Text(SymbolMap.display(c.symbol)).fontWeight(.medium)
                        Text(v.isNaN ? "–" : (options.percent ? pct(v) : fmt(v)))
                            .foregroundColor(tc(c.colorHex))
                    }
                }
                ForEach(Array((eventIdx[i] ?? []).enumerated()), id: \.offset) { _, e in
                    switch e.kind {
                    case .dividend:
                        Text("Dividend \(e.time.formatted(date: .abbreviated, time: .omitted))  \(e.value.map { String(format: "%.4g", $0) } ?? "")")
                    case .earnings:
                        Text("Earnings report \(e.time.formatted(date: .abbreviated, time: .omitted))")
                    }
                }
            }
            .font(.system(size: 12).monospacedDigit())
            .foregroundColor(T.textColor)
        }
    }

    /// A legend line that shows eye / gear / × buttons on hover. Hidden items stay, greyed out.
    private func legendRow<Content: View>(_ key: String, hidden isHidden: Bool, onGear: (() -> Void)? = nil,
                                          onRemove: (() -> Void)? = nil, onUp: (() -> Void)? = nil, onDown: (() -> Void)? = nil,
                                          @ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 6) {
            HStack(spacing: 6) { content() }.opacity(isHidden ? 0.4 : 1)
            if legendHover == key || isHidden {
                HStack(spacing: 4) {
                    Button { onToggleHidden(key) } label: { Image(systemName: isHidden ? "eye.slash" : "eye") }
                        .help(isHidden ? "Show" : "Hide")
                    if let onUp { Button(action: onUp) { Image(systemName: "chevron.up") }.help("Move pane up") }
                    if let onDown { Button(action: onDown) { Image(systemName: "chevron.down") }.help("Move pane down") }
                    if let onGear { Button(action: onGear) { Image(systemName: "gearshape") }.help("Settings") }
                    if let onRemove { Button(action: onRemove) { Image(systemName: "xmark") }.help("Remove") }
                }
                .buttonStyle(.borderless).foregroundStyle(T.textColor)
                .padding(.horizontal, 6).padding(.vertical, 2)
                .glassCapsule(interactive: true)
            }
        }
        .padding(.vertical, 1).padding(.trailing, 4)
        .background(RoundedRectangle(cornerRadius: 4).fill(legendHover == key ? Color(hex: T.hover) : .clear))
        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color.accentColor.opacity(legendSelected(key) ? 0.8 : 0), lineWidth: 1.5))
        .contentShape(Rectangle())
        .onHover { legendHover = $0 ? key : (legendHover == key ? nil : legendHover) }
        .stableContextMenu { legendMenu(key) }
        #if os(macOS)
        // A click selects the line (Delete removes it); the buttons on the row still work.
        .simultaneousGesture(TapGesture().onEnded {
            guard paneEditable, key.hasPrefix("st:") || key.hasPrefix("cmp:") || key == "volume" else { return }
            selected = nil; selectedSeries = key; chartFocused = true
        })
        #endif
        #if os(iOS)
        // No hover on the phone: a tap on a legend line opens its settings.
        .highPriorityGesture(TapGesture().onEnded { onGear?() }, including: onGear == nil ? .subviews : .all)
        #endif
    }

    /// The legend line of the selection ("ma" for one of the averages).
    private func legendSelected(_ key: String) -> Bool {
        guard let s = selectedSeries else { return false }
        return s == key || (key == "ma" && s.hasPrefix("ma:"))
    }

    /// "Visual order" submenu: bring a price-chart layer forward or send it back.
    /// A legend line's right-click (long-press) menu.
    private func legendMenu(_ key: String) -> [MenuEntry] {
        var m: [MenuEntry] = []
        if key.hasPrefix("st:"), let st = studies.first(where: { "st:\($0.id)" == key }) {
            if !st.kind.overlay, paneEditable, let k = paneStudies.firstIndex(where: { $0.id == st.id }) {
                let pos = k < panesAbove ? k : k + 1, n = paneStudies.count + 1
                m += [.action("Move pane up", enabled: pos > 0) { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(st.id, by: -1) } },
                      .action("Move pane down", enabled: pos < n - 1) { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(st.id, by: 1) } },
                      .divider]
            }
            m += [.action("Settings…") { studySettings = st.id },
                  .action(studyVisible(st) ? "Hide" : "Show") { onToggleHidden(key) }]
            if paneEditable, layerKeys.contains(key) { m += [visualOrderEntry(key), arrangeEntry(marking: key)] }
            m.append(.action("Remove \(st.kind.short)", icon: "trash", destructive: true) { removeStudySafely(st.id) })
            return m
        }
        // Right-click (long-press on the phone): visual order, for what's drawn on the price chart.
        if paneEditable, layerKeys.contains(key) { m += [visualOrderEntry(key), arrangeEntry(marking: key)] }
        if key == "ma" {
            m += [.action("Settings…") { showMASettings = true },
                  .action(hidden.contains("ma") ? "Show" : "Hide") { onToggleHidden("ma") }]
        } else if key == "volume" {
            m.append(.action(hidden.contains("volume") ? "Show" : "Hide") { onToggleHidden("volume") })
        }
        if paneEditable, key.hasPrefix("cmp:") || key == "volume" || key == "ma" {
            m.append(.action(key == "ma" ? "Remove moving averages" : key == "volume" ? "Remove volume" : "Remove", icon: "trash", destructive: true) { removeSeries(key) })
        }
        return m
    }

    /// The chart's right-click menu, built when it opens (where the pointer is then). Over a legend line, that
    /// line's menu (the chart's menu catcher sits above the legend on the Mac).
    private func chartMenu() -> [MenuEntry] {
        if let k = legendHover { let lm = legendMenu(k); if !lm.isEmpty { return lm } }
        var m: [MenuEntry] = []
        if let s = selected { m.append(.action("Delete Drawing") { onDeleteDrawing(s); selected = nil }) }
        let inPlot = hover.map { ref.plot.contains($0) } ?? true
        if paneEditable, inPlot || selected != nil {
            // What's under the pointer (the same hit test as a click), else the price.
            var target = "price"
            if selected != nil { target = "drawings" }
            else if let h = hover, let f = frame(ref.plot), let k = seriesHit(h, f) { target = k.hasPrefix("ma:") ? "ma" : k }
            m.append(visualOrderEntry(target))
            m.append(arrangeEntry(marking: target))
        }
        m.append(.action("Reset Chart View") { resetView() })
        if paneEditable, let h = hover, let f = frame(ref.plot), ref.plot.contains(h), !bars.isEmpty {
            let t = bars[min(max(f.index(atX: h.x), 0), bars.count - 1)].time
            m.append(.action("Anchor VWAP here (\(t.formatted(date: .abbreviated, time: interval.isIntraday ? .shortened : .omitted)))") {
                store.addAnchoredVWAP(at: t)
            })
        }
        if paneEditable, !paneStudies.isEmpty {
            m.append(.action("Move Price Chart Up", enabled: panesAbove > 0) { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(nil, by: -1) } })
            m.append(.action("Move Price Chart Down", enabled: panesAbove < paneStudies.count) { withAnimation(.easeInOut(duration: 0.2)) { store.movePane(nil, by: 1) } })
        }
        if !compares.isEmpty { m.append(.action("Remove All Compares") { onRemoveAllCompares() }) }
        return m
    }

    /// Everything on the price chart, front to back, grouped like the legend (the averages as one row, each indicator
    /// its own row), each with its moves; the item that was right-clicked is marked.
    private func arrangeEntry(marking target: String) -> MenuEntry {
        let order = Array(store.resolvedLayers.reversed())
        var rows: [MenuEntry] = order.map { key in
            let title = (key == target ? "✓ " : "") + layerTitle(key)
            return .submenu(title, moves(key))
        }
        if !store.layerOrder.isEmpty { rows += [.divider, .action("Reset Order") { store.layerOrder = [] }] }
        return .submenu(Platform.isMac ? "Arrange All (Front to Back)" : "Arrange All, Front to Back", rows)
    }

    /// A layer's name as the legend shows it: "8 MAs", "VWAP Session", "Compare MSFT".
    private func layerTitle(_ key: String) -> String {
        if key == "ma" { return "\(averages.count) MAs" }
        if key.hasPrefix("st:"), let st = studies.first(where: { "st:\($0.id)" == key }) { return st.title }
        return Layers.title(key, studies: store.studies)
    }

    private func moves(_ key: String) -> [MenuEntry] {
        LayerMove.allCases.map { mv in
            .action(mv.title, icon: mv.icon, enabled: Layers.canMove(store.layerOrder, key: key, mv, present: store.presentLayers, studies: store.studies)) {
                store.moveLayer(key, mv)
            }
        }
    }

    /// "Visual order: <item>" with the four moves (and Reset order).
    private func visualOrderEntry(_ key: String) -> MenuEntry {
        var items: [MenuEntry] = LayerMove.allCases.map { mv in
            .action(mv.title, icon: mv.icon, enabled: Layers.canMove(store.layerOrder, key: key, mv, present: store.presentLayers, studies: store.studies)) {
                store.moveLayer(key, mv)
            }
        }
        if !store.layerOrder.isEmpty { items += [.divider, .action("Reset Order") { store.layerOrder = [] }] }
        return .submenu("Visual order: \(layerTitle(key))", items)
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

/// Signed change, compact (−423.1M) when the price itself is in the billions.
func fmtChange(_ c: Double, price: Double) -> String {
    let s = c >= 0 ? "+" : "-"
    return abs(price) >= 1e9 ? s + compact(abs(c)) : String(format: "%+.2f", c)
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

/// Int(Double) traps on NaN/±∞ or out-of-range values; chart math can produce those (empty ranges, log of ≤0).
@inline(__always) func safeInt<T: BinaryFloatingPoint>(_ d: T) -> Int {
    guard d.isFinite else { return 0 }
    return Int(Swift.max(Swift.min(Double(d), 1e12), -1e12))
}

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

// MARK: - Volume profiles

extension ChartView {
    private var profileStudies: [Study] { studies.filter { $0.kind == .vpVisible || $0.kind == .vpFixed } }
    private var utcSessions: Bool { SymbolMap.cryptoProduct(symbol) != nil || CapSeries.of(symbol) != nil || IndexCFD.perpBacked(symbol) }

    /// The finer timeframe each profile study wants (nil: the chart's own bars).
    private func profileSource(_ st: Study) -> Interval? {
        if st.kind == .vpFixed { return VolumeProfile.source(period: st.profilePeriod(chart: interval), chart: interval) }
        // Visible range: about what's in view at the default zoom.
        let mins = VolumeProfile.span(interval) * 150
        let p = VolumeProfile.periods.last { VolumeProfile.span($0) <= mins } ?? .d1
        return VolumeProfile.source(period: p, chart: interval)
    }

    private var profileSourceKey: String {
        "\(symbol)|\(interval.rawValue)|" + Set(profileStudies.compactMap { profileSource($0)?.rawValue }).sorted().joined(separator: ",")
    }

    /// Loads the finer bars the profiles need (shared cache, so other charts and timeframes reuse them).
    private func loadProfileSources() async {
        let need = Set(profileStudies.compactMap(profileSource))
        guard !need.isEmpty, !symbol.isEmpty else { if !fineBars.isEmpty { fineBars = [:] }; return }
        var got: [Interval: [Bar]] = [:]
        for iv in need {
            if let b = try? await BarCache.shared.bars(symbol, iv, maxAge: iv.isIntraday ? 120 : 3600, provider: store.dataProvider), !b.isEmpty {
                got[iv] = b
            }
        }
        guard !Task.isCancelled else { return }
        fineBars = got
        ref.visibleProfiles = [:]
        recomputeProfiles()
    }

    /// Fixed-period profiles, and their POC / VAH / VAL per bar for the legend.
    private func recomputeProfiles() {
        var fx: [UUID: [VPProfile]] = [:]
        for st in profileStudies where st.kind == .vpFixed {
            let fine = profileSource(st).flatMap { fineBars[$0] }
            let ps = VolumeProfile.fixed(chart: bars, fine: fine, chartInterval: interval, period: st.profilePeriod(chart: interval),
                                         rows: st.n(0), valueArea: st.p(1), utc: utcSessions)
            fx[st.id] = ps
            var poc = [Double](repeating: .nan, count: bars.count), vah = poc, val = poc
            var k = 0
            for i in bars.indices {
                while k < ps.count && ps[k].end <= bars[i].time { k += 1 }
                if k < ps.count, ps[k].start <= bars[i].time { poc[i] = ps[k].pocPrice; vah[i] = ps[k].vah; val[i] = ps[k].val }
            }
            studyOut[st.id] = StudyOutput(lines: [StudyLine(name: "POC", values: poc, colorHex: T.poc),
                                                  StudyLine(name: "VAH", values: vah, colorHex: T.valueArea),
                                                  StudyLine(name: "VAL", values: val, colorHex: T.valueArea)])
        }
        fixedProfiles = fx
        ref.visibleProfiles = ref.visibleProfiles.filter { id, _ in profileStudies.contains { $0.id == id } }
    }

    /// An overlay's lines; a visible-range VWAP is computed again from the first bar in view.
    private func overlayOutput(_ st: Study, _ f: Frame) -> StudyOutput? {
        guard st.kind == .vwap, VWAPAnchor(st.vwapOptions.anchor, intraday: interval.isIntraday) == .visible, !bars.isEmpty else {
            return studyOut[st.id]
        }
        let a = max(0, min(f.start, bars.count - 1))
        let key = "\(a)-\(bars.count)-\(bars[bars.count - 1].close)-\(st.params)-\(st.vwapOptions.bands)-\(st.vwapOptions.fill)-\(st.colorHex)-\(st.style.map { "\($0)" } ?? "")"
        if let c = ref.visibleVWAP[st.id], c.key == key { return c.out }
        let out = st.styled(RustCore.visibleVWAP(st, bars, from: a, utc: false) ?? StudyOutput())
        ref.visibleVWAP[st.id] = (key, out)
        return out
    }

    private func barIndex(atOrAfter t: Date) -> Int {
        var lo = 0, hi = bars.count
        while lo < hi { let m = (lo + hi) / 2; if bars[m].time < t { lo = m + 1 } else { hi = m } }
        return lo
    }

    private func visibleProfile(_ st: Study, _ f: Frame) -> VPProfile? {
        let a = max(0, f.start), z = min(bars.count, f.end)
        guard a < z else { return nil }
        let fine = profileSource(st).flatMap { fineBars[$0] }
        let key = "\(a)-\(z)-\(bars.count)-\(bars[z - 1].close)-\(st.params)-\(fine?.count ?? 0)"
        if let c = ref.visibleProfiles[st.id], c.key == key { return c.profile }
        var p: VPProfile?
        if let fb = fine, let first = fb.first, first.time <= bars[a].time {
            let s = ArraySlice(fb)
            p = VolumeProfile.build(s[VolumeProfile.lowerBound(s, bars[a].time)...], rows: st.n(0), valueArea: st.p(1))
        }
        if p == nil { p = VolumeProfile.build(bars[a..<z], rows: st.n(0), valueArea: st.p(1)) }
        ref.visibleProfiles[st.id] = (key, p)
        return p
    }

    /// Each profile on screen: profile, left and right x, and the longest row's length.
    private func profileItems(_ st: Study, _ f: Frame, _ plot: CGRect) -> [(VPProfile, CGFloat, CGFloat, CGFloat)] {
        let widthPct = CGFloat(min(max(st.p(2), 2), 100)) / 100
        var items: [(VPProfile, CGFloat, CGFloat, CGFloat)] = []      // profile, x0, x1, max length
        if st.kind == .vpVisible {
            if let p = visibleProfile(st, f) { items.append((p, plot.minX, plot.maxX, plot.width * widthPct)) }
        } else {
            for p in fixedProfiles[st.id] ?? [] {
                let i0 = barIndex(atOrAfter: p.start), i1 = barIndex(atOrAfter: p.end) - 1
                guard i0 <= i1, i1 >= f.start - 1, i0 <= f.end else { continue }
                let x0 = f.x(i0) - f.perBar / 2, x1 = f.x(i1) + f.perBar / 2
                items.append((p, x0, x1, (x1 - x0) * widthPct))
            }
        }
        return items
    }

    /// Whether a point is on one of a volume profile's rows.
    private func onProfile(_ st: Study, _ loc: CGPoint, _ f: Frame, _ plot: CGRect) -> Bool {
        let o = st.vpOptions
        for (p, x0, x1, W) in profileItems(st, f, plot) where p.maxRow > 0 {
            for (k, r) in p.rows.enumerated() where r.total > 0 {
                let top = f.y(p.price(row: Double(k + 1))), bot = f.y(p.price(row: Double(k)))
                guard loc.y >= min(top, bot) - 1, loc.y <= max(top, bot) + 1 else { continue }
                let len = CGFloat(r.total / p.maxRow) * W
                let inX = o.left ? (loc.x >= x0 && loc.x <= x0 + len + 3) : (loc.x <= x1 && loc.x >= x1 - len - 3)
                if inX { return true }
            }
        }
        return false
    }

}

/// How far above a chart's bottom edge the floating source label's bottom sits: the price chart's bottom (above any
/// indicator pane and the time axis, one or two rows) plus the core's events.rs LABEL_CLEARANCE (the lowest row of
/// event bubbles stays uncovered), as Chart::source_label_bottom gives the other shells. In a grid the last chart's
/// value wins (the bottom-right one, whose row has the window's scale switches).
struct SourceLabelBottomKey: PreferenceKey {
    /// events.rs LABEL_CLEARANCE: 3 + 2 × MARKER_R (8) + 3.
    static let clearance: CGFloat = 22
    static let defaultValue: CGFloat? = nil
    static func reduce(value: inout CGFloat?, nextValue: () -> CGFloat?) { value = nextValue() ?? value }
}
