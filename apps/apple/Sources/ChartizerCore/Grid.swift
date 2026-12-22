import SwiftUI

// Several charts per window, and several windows. Each window has a grid of cells; each cell is a full chart setup
// (symbol, timeframe, chart type, indicators, averages, compares, scale toggles), stored as a ChartLayout.
// One cell in the app is "live": it is driven by the Store's chart state, so the top bar, watchlist clicks, the
// drawing tools and AI control act on it. Clicking another cell (or focusing another window) makes that one live.
// The other cells draw from a CellFeed. Every chart loads through the core (ChartLoad.swift), so charts on the same
// symbol and timeframe share one bar array and one download, and crypto ticks come from the one shared websocket.
// Saved in windows.json with the other local settings. The default is one window with one chart.

struct GridPreset: Codable, Hashable {
    /// Cells per row, top to bottom; or per column, left to right, when `columns` is on.
    var groups: [Int]
    var columns = false
    var count: Int { groups.reduce(0, +) }
    static let single = GridPreset(groups: [1])
    var json: [String: Any] { ["groups": groups, "columns": columns] }

    /// Where each chart goes in `size` (layouts.rs `frames`); no shares: all even.
    func frames(_ size: CGSize, gap: CGFloat, outer: [Double] = [], inner: [[Double]] = []) -> [CGRect] {
        let r = RustCore.call("gridFrames", ["preset": json, "w": size.width, "h": size.height, "gap": gap, "outer": outer, "inner": inner])
        return (r?["r"] as? [[Double]] ?? []).map { CGRect(x: $0[0], y: $0[1], width: max($0[2], 0), height: max($0[3], 0)) }
    }
}

/// What the charts of one window follow from each other. Drawings belong to the symbol, so they show on every
/// chart of that symbol anyway.
struct GridSync: Codable, Equatable {
    var symbol = Defaults.gridSync.symbol
    var interval = Defaults.gridSync.interval
    var crosshair = Defaults.gridSync.crosshair
    var time = Defaults.gridSync.time
}

struct ChartWindowState: Codable, Identifiable, Equatable {
    var id: UUID
    var preset: GridPreset = .single
    var cellIDs: [UUID]
    var cells: [ChartLayout]
    var active = 0
    var outer: [Double] = [1]        // share of each row (or column)
    var inner: [[Double]] = [[1]]    // share of each cell within its row
    var sync = GridSync()
    var frame: [Double]? = nil       // x, y, width, height
    var showWatchlist = Defaults.showWatchlist
    /// The timeframe every chart follows unless it has its own (`ownInterval`: those charts, from 0).
    var sharedInterval: Interval? = nil
    var ownInterval: [Int]? = nil
    /// Windows that share a tab group id are tabs of one window (macOS window tabs); nil: a window of its own.
    var tabGroup: UUID? = nil
    /// Whether this tab is the one its window shows.
    var tabShown: Bool? = nil

    init(id: UUID, cell: ChartLayout) {
        self.id = id; cellIDs = [UUID()]; cells = [cell]
    }

    /// The window without its charts, as the core reads and answers it (window.rs `Window`).
    struct Shape: Codable {
        var preset: GridPreset
        var active: Int
        var outer: [Double]
        var inner: [[Double]]
        var sync: GridSync
        var sharedInterval: Interval?
        var ownInterval: [Int]?
        var showWatchlist: Bool
        var cellIDs: [UUID]
    }
    var shape: Shape {
        Shape(preset: preset, active: active, outer: outer, inner: inner, sync: sync, sharedInterval: sharedInterval,
              ownInterval: ownInterval, showWatchlist: showWatchlist, cellIDs: cellIDs)
    }
    /// Takes the core's answer (a chart's zoom and feed go by its id in `cellIDs`).
    mutating func take(_ s: Shape, _ c: [ChartLayout]) {
        cells = c; cellIDs = s.cellIDs
        preset = s.preset; active = min(s.active, c.count - 1); outer = s.outer; inner = s.inner; sync = s.sync
        sharedInterval = s.sharedInterval; showWatchlist = s.showWatchlist; ownInterval = s.ownInterval
    }

    /// Cell index of group g, position k.
    func index(_ g: Int, _ k: Int) -> Int { preset.groups.prefix(g).reduce(0, +) + k }
}

/// windows.json, as the core keeps it (saved_windows.rs): the open windows in the order they opened.
enum WindowsFile {
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("windows.json") }
    static func load() -> [ChartWindowState] {
        let text = UserFile.read(url).map { String(decoding: $0, as: UTF8.self) } ?? ""
        return (RustCore.call("savedWindows", ["file": text]) ?? [:]).list("windows").compactMap { w in
            (try? JSONSerialization.data(withJSONObject: w)).flatMap { try? JSONDecoder().decode(ChartWindowState.self, from: $0) }
        }
    }
    static func save(_ windows: [ChartWindowState]) {
        var text = ""
        for w in windows {
            guard let d = try? JSONEncoder().encode(w), let window = try? JSONSerialization.jsonObject(with: d) else { return }
            text = RustCore.call("savedWindows", ["op": "put", "file": text, "window": window])?["text"] as? String ?? text
        }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(text.utf8), to: url)
    }
}

// MARK: - Store: windows, cells, sync

extension Store {
    /// The first window's id when none are saved (the iPhone's only one).
    static let mainWindowID = UUID(uuidString: "00000000-0000-0000-0000-0000000000A1")!

    func windowIndex(_ id: UUID) -> Int? { chartWindows.firstIndex { $0.id == id } }

    /// The window state, created (with a copy of the live chart) if it doesn't exist yet.
    @discardableResult func ensureWindow(_ id: UUID) -> Int {
        if let i = windowIndex(id) { return i }
        chartWindows.append(ChartWindowState(id: id, cell: captureLayout(name: "", includeSymbol: true)))
        return chartWindows.count - 1
    }

    func isLive(_ window: UUID, _ cell: Int) -> Bool {
        window == liveWindow && chartWindows.first(where: { $0.id == window })?.active == cell
    }

    /// Writes the live chart's setup into its cell.
    func captureLiveCell() {
        guard let w = windowIndex(liveWindow), chartWindows[w].cells.indices.contains(chartWindows[w].active) else { return }
        var c = captureLayout(name: "", includeSymbol: true)
        c.id = chartWindows[w].cells[chartWindows[w].active].id
        chartWindows[w].cells[chartWindows[w].active] = c
    }

    /// Makes a cell the live chart: the current live chart is saved into its cell and the new one loaded.
    func activate(window: UUID, cell: Int) {
        guard let w = windowIndex(window), chartWindows[w].cells.indices.contains(cell) else { return }
        if isLive(window, cell) { return }
        captureLiveCell()
        chartWindows[w].active = cell
        liveWindow = window
        applyCell(chartWindows[w].cells[cell])
        scheduleGridSave()
    }

    /// Loads a cell's setup into the live chart state, without touching saved layouts or the other cells.
    func applyCell(_ c: ChartLayout) {
        applyingCell = true
        defer { applyingCell = false }
        chartStyle = c.chartStyle; studies = c.studies; movingAverages = c.movingAverages
        hiddenSeries = Set(c.hidden); layerOrder = c.layers ?? []; volumeOn = c.volume ?? Defaults.volume
        if let cs = c.compares, cs != compareSymbols {
            compareSymbols = cs; compareBars = [:]
        }
        logScale = c.logScale; percentScale = c.percentScale; percentFromCompare = c.percentFromCompare == true; inverted = c.inverted; autoScale = c.autoScale
        if let s = c.symbol, s != selectedSymbol {
            // Its own bars stay up while they are loaded again.
            if let w = windowIndex(liveWindow), let f = cellFeeds[chartWindows[w].cellIDs[chartWindows[w].active]], f.symbol == s, f.interval == c.interval {
                bars = f.bars; barsSymbol = s; barsInterval = c.interval; events = f.events; nextEarnings = f.nextEarnings; compareBars = f.compareBars
            }
            selectedSymbol = s
        }
        interval = c.interval
    }

    /// A window and its charts as the core takes them: the live one as it is now.
    private func windowRequest(_ st: ChartWindowState, _ q: [String: Any]) -> (cells: [ChartLayout], request: [String: Any]) {
        var cells = st.cells, r = q
        if st.id == liveWindow, cells.indices.contains(st.active) { cells[st.active] = captureLayout(name: "", includeSymbol: true) }
        r["cells"] = RustCore.encoded(cells)
        r["grid"] = RustCore.encoded(st.shape)
        r["window"] = (windowIndex(st.id) ?? 0) + 1
        return (cells, r)
    }

    /// What the core says about a window (window.rs: "info", "panel", "marks", "layoutMenu", "phoneMenu", "capture").
    func readWindow(_ op: String, _ args: [String: Any] = [:], in id: UUID? = nil) -> Any? {
        guard let st = chartWindows.first(where: { $0.id == id ?? liveWindow }) else { return nil }
        var q = args
        q["op"] = op
        return RustCore.call("window", windowRequest(st, q).request)?["result"]
    }

    /// An edit of a window in the core (window.rs `Window::run`), then what came of it: the charts loaded, the live one
    /// shown, layouts and preferences saved. Answers {"refused"}, a name to ask for ("ask") or a command's "result".
    @discardableResult func editWindow(_ op: [String: Any], in window: UUID? = nil) -> [String: Any] {
        let id = window ?? liveWindow, w = ensureWindow(id)
        let (was, q) = windowRequest(chartWindows[w], op)
        guard let r = RustCore.call("window", q) else { return [:] }
        func decode<T: Decodable>(_ v: Any?, _: T.Type) -> T? { (v as? String).flatMap { try? JSONDecoder().decode(T.self, from: Data($0.utf8)) } }
        guard let shape = decode(r["grid"], ChartWindowState.Shape.self), let cells = decode(r["cells"], [ChartLayout].self), !cells.isEmpty else { return r }
        let file = r["file"] as? String, prefs = r["prefs"] as? [String: Any]
        // A layout saved, renamed, deleted or applied is a change to undo.
        if file != nil || prefs != nil { noteUserChange() }
        let before = chartWindows[w]
        chartWindows[w].take(shape, cells)
        let st = chartWindows[w]
        if id == liveWindow, st.cells[st.active] != was[before.active] { applyCell(st.cells[st.active]) }
        for (k, v) in prefs ?? [:] {
            if k == "chart.eth" { if let on = v as? Bool { extendedHours = on } } else { LocalPrefs.shared.set(v is NSNull ? nil : v, forKey: k) }
        }
        if let file { setLayouts(file) }
        for k in r["load"] as? [Int] ?? [] where st.cells.indices.contains(k) && !isLive(id, k) { Task { await feed(st.cellIDs[k]).load(st.cells[k]) } }
        scheduleGridSave()
        showLive()
        return r
    }

    /// The live chart's symbol or timeframe changed: the charts that follow it change too.
    func followLive() {
        if !applyingCell { editWindow(["op": "follow"]) }
    }

    /// A divider dragged ("gridDrag") or double-clicked ("gridEven"): the charts' shares as the core moves them.
    func setShares(_ fn: String, window: UUID, divider: [String: Int], _ more: [String: Any] = [:]) {
        guard let w = windowIndex(window) else { return }
        let st = chartWindows[w]
        let a: [String: Any] = ["preset": st.preset.json, "outer": st.outer, "inner": st.inner, "divider": divider]
        guard let r = RustCore.call(fn, a.merging(more) { $1 }), let outer = r["outer"] as? [Double], let inner = r["inner"] as? [[Double]] else { return }
        chartWindows[w].outer = outer; chartWindows[w].inner = inner
        scheduleGridSave()
    }

    func feed(_ cellID: UUID) -> CellFeed {
        if let f = cellFeeds[cellID] { return f }
        let f = CellFeed(); cellFeeds[cellID] = f
        return f
    }

    /// Reloads the visible non-live charts when their data gets old (called from the quote timer).
    func refreshFeeds() {
        var keep = Set<UUID>()
        for st in chartWindows {
            for (k, cid) in st.cellIDs.enumerated() {
                keep.insert(cid)
                guard !isLive(st.id, k), !hiddenWindows.contains(st.id) else { continue }
                let c = st.cells[k]
                Task { await feed(cid).load(c) }
            }
        }
        for k in cellFeeds.keys where !keep.contains(k) { cellFeeds[k] = nil }
    }

    /// Whether a shown window has charts other than the live one (refreshFeeds reloads them each minute).
    var gridHasOtherCharts: Bool {
        chartWindows.contains { st in !hiddenWindows.contains(st.id) && st.cells.indices.contains { !isLive(st.id, $0) } }
    }

    /// Symbols on every chart in every window (quotes and crypto streams cover them all).
    var gridSymbols: Set<String> {
        Set(chartWindows.flatMap { $0.cells.flatMap { [$0.symbol].compactMap { $0 } + ($0.compares ?? []) } })
    }

    /// A new window, starting with a copy of the live chart. Returns its id for openWindow.
    func newWindowState() -> UUID {
        let id = UUID()
        ensureWindow(id)
        scheduleGridSave()
        return id
    }

    /// A new tab next to `parent` (default: the key window), its own workspace starting with a copy of the live chart.
    func newTabState(parent: UUID? = nil) -> UUID {
        let id = newWindowState()
        #if os(macOS)
        if let p = parent ?? WindowTracker.keyWindowID() { pendingTabParent[id] = p }
        #endif
        return id
    }

    /// A closed window is forgotten, unless it was the last one: that opens again.
    func windowClosed(_ id: UUID) {
        guard !terminating, chartWindows.count > 1, let w = windowIndex(id) else { return }
        chartWindows.remove(at: w)
        if liveWindow == id {
            liveWindow = chartWindows[0].id
            applyCell(chartWindows[0].cells[chartWindows[0].active])
        }
        scheduleGridSave()
    }

    func loadGrid() {
        chartWindows = WindowsFile.load().filter { $0.cells.indices.contains($0.active) && $0.cells.count == $0.cellIDs.count }
        if let first = chartWindows.first {
            // Its active chart was saved in its cell; settings.json holds whichever chart was live.
            liveWindow = first.id
            let c = first.cells[first.active]
            if c.symbol != nil { applyCell(c) }
        } else {
            ensureWindow(liveWindow)
        }
        // Debug: CHARTIZER_GRID=4x4 (rows x columns) fills the first window from the shown watchlist; CHARTIZER_GRID_SIZES
        // moves the dividers.
        let env = ProcessInfo.processInfo.environment
        if let g = env["CHARTIZER_GRID"] {
            editWindow(["op": "demo", "grid": g, "sizes": env["CHARTIZER_GRID_SIZES"] ?? NSNull(),
                        "symbols": (currentList?.symbols ?? []).filter { !Watchlist.isHeader($0) }])
        }
    }

    func scheduleGridSave() {
        gridSaveTask?.cancel()
        gridSaveTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
            self?.saveGridNow()
        }
    }

    func saveGridNow() {
        guard !chartWindows.isEmpty else { return }
        captureLiveCell()
        WindowsFile.save(chartWindows)
    }
}

// MARK: - Grid view

/// The charts of one window, with draggable dividers.
struct ChartGridView: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    @StateVar private var sync = GridLiveSync()

    var body: some View {
        if let st = store.chartWindows.first(where: { $0.id == windowID }) {
            GeometryReader { geo in
                let frames = st.preset.frames(geo.size, gap: Self.gap, outer: st.outer, inner: st.inner)
                // The charts with a timeframe of their own (window.rs `marks`).
                let marks = st.cells.count > 1 ? store.readWindow("marks", in: windowID) as? [Any] ?? [] : []
                ZStack(alignment: .topLeading) {
                    ForEach(Array(zip(st.cellIDs.indices, frames)), id: \.0) { i, f in
                        GridCellView(windowID: windowID, index: i, cellID: st.cellIDs[i], multi: st.cells.count > 1,
                                     syncFlags: st.sync, mark: marks[safe: i] as? [String: Any], live: sync)
                            .frame(width: f.width, height: f.height).offset(x: f.minX, y: f.minY)
                    }
                    ForEach(dividers(st, frames, geo.size)) { d in
                        GridDivider(vertical: d.line.width < d.line.height) { delta in
                            store.setShares("gridDrag", window: windowID, divider: d.divider,
                                            ["delta": delta, "w": geo.size.width, "h": geo.size.height, "gap": Self.gap])
                        } onEven: {
                            store.setShares("gridEven", window: windowID, divider: d.divider)
                        }
                        .frame(width: d.line.width, height: d.line.height).offset(x: d.line.minX, y: d.line.minY)
                    }
                }
            }
        }
    }

    private static let gap: CGFloat = 1

    /// The lines between the charts, each before the chart it is named by (layouts.rs `GridDivider`; group -1: between
    /// the rows or columns).
    private struct Line: Identifiable {
        let group: Int, index: Int, line: CGRect
        var id: [Int] { [group, index] }
        var divider: [String: Int] { ["group": group, "index": index] }
    }
    private func dividers(_ st: ChartWindowState, _ frames: [CGRect], _ size: CGSize) -> [Line] {
        guard frames.count == st.preset.count else { return [] }
        let gap = Self.gap
        return st.preset.groups.indices.flatMap { g in
            (0..<st.preset.groups[g]).flatMap { k -> [Line] in
                let f = frames[st.index(g, k)], columns = st.preset.columns
                let left = CGRect(x: f.minX - gap, y: f.minY, width: gap, height: f.height), above = CGRect(x: f.minX, y: f.minY - gap, width: f.width, height: gap)
                var out: [Line] = []
                if k > 0 { out.append(Line(group: g, index: k, line: columns ? above : left)) }
                if k == 0, g > 0 {
                    out.append(Line(group: -1, index: g, line: columns ? CGRect(x: left.minX, y: 0, width: gap, height: size.height)
                                                                        : CGRect(x: 0, y: above.minY, width: size.width, height: gap)))
                }
                return out
            }
        }
    }
}

/// Reads the live chart's bars with their newest bar's moves (Store.live), so only what it builds redraws on a tick.
private struct LiveBarsReader<Content: View>: View {
    let live: LiveBars?
    let bars: [Bar]
    @ViewBuilder let content: ([Bar]) -> Content
    var body: some View { content(live?.bars ?? bars) }
}

/// Crosshair and visible-range sharing between the charts of one window (not saved).
@MainActor @Observable final class GridLiveSync {
    var crossTime: Date?
    var crossSource: Int?
    var view: ChartViewSync?
}

struct ChartViewSync: Equatable {
    var start: Date
    var end: Date
    var source: Int
}

/// The line between two charts of a grid: dragged to resize them, double-clicked (or tapped twice) to make them even.
private struct GridDivider: View {
    let vertical: Bool
    let onDrag: (CGFloat) -> Void
    let onEven: () -> Void
    @StateVar private var last: CGFloat = 0
    var body: some View {
        Rectangle().fill(Color.secondary.opacity(0.3))
            .frame(width: vertical ? 1 : nil, height: vertical ? nil : 1)
            .padding(vertical ? .horizontal : .vertical, 3).contentShape(Rectangle())
            .hoverCursor(true, vertical: vertical)
            .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { g in
                    let t = vertical ? g.translation.width : g.translation.height
                    onDrag(t - last); last = t
                }
                .onEnded { _ in last = 0 })
            .onTapGesture(count: 2, perform: onEven)
            .padding(vertical ? .horizontal : .vertical, -3)
            .zIndex(1)
    }
}

/// One chart of the grid: the live chart when it's the active cell of the live window, else drawn from its feed.
/// Both are the same ChartView in the same place, so zoom and scroll survive switching.
struct GridCellView: View {
    @Environment(\.legendClearance) private var legendClearance
    @StateVar private var cellFrame: CGRect = .zero
    /// The corner tag (bottom left, about 30 pt tall) moves right only when it sits beside the drawing tools.
    private var cornerInset: CGFloat { inset(bottom: 0, height: 30) }

    /// How far right something at the cell's bottom left (`bottom` above the cell's bottom edge, `height` tall) moves to
    /// clear the drawing tools.
    private func inset(bottom: CGFloat, height: CGFloat) -> CGFloat {
        let r = legendClearance, lo = cellFrame.maxY - bottom
        guard r != .zero, lo - height < r.maxY + 2, lo > r.minY - 2 else { return 0 }
        return max(0, r.maxX - cellFrame.minX)
    }

    /// Each chart of a grid has its own source label (the core's rule for its symbol), where the single chart has it:
    /// bottom left, above the time axis and the lowest row of event bubbles (the 24 pt axis + events.rs
    /// LABEL_CLEARANCE), on the price chart above any indicator pane. The last chart (bottom right in every layout) has the window's scale switches on that row:
    /// its label stops short of them, as the single chart's does.
    @ViewBuilder private func sourceTag(_ sym: String, live: Bool, last: Bool, bottom: CGFloat?) -> some View {
        if multi, !sym.isEmpty {
            // On the cell's price chart: above its indicator panes and time axis (SourceLabelBottomKey).
            let b = bottom ?? Defaults.sourceLabelBottom
            CellSourceTag(symbol: sym, live: live)
            #if os(macOS)
            .padding(.leading, 10 + inset(bottom: b, height: 22)).padding(.trailing, last ? 240 : 10).padding(.bottom, b)
            #else
            .padding(.leading, 10).padding(.trailing, last ? 170 : 10).padding(.bottom, b)
            #endif
        }
    }

    @Environment(Store.self) private var store
    let windowID: UUID
    let index: Int
    let cellID: UUID
    let multi: Bool
    let syncFlags: GridSync
    /// The pin of a chart with its own timeframe: its label, tooltip and the way back.
    let mark: [String: Any]?
    let live: GridLiveSync

    var body: some View {
        let isLive = store.isLive(windowID, index)
        let st = store.chartWindows.first(where: { $0.id == windowID })
        let isActive = st?.active == index
        let cell = st?.cells[safe: index]
        let feed = store.feed(cellID)
        // What its bars are of; without bars, what it loads (the core draws why there is nothing yet).
        let empty = isLive ? store.bars.isEmpty : feed.bars.isEmpty
        let sym = (isLive ? (empty ? store.selectedSymbol : store.barsSymbol) : (empty ? cell?.symbol : feed.symbol)) ?? ""
        let iv = (isLive ? (empty ? nil : store.barsInterval) : (empty ? cell?.interval : feed.interval)) ?? store.interval
        let bars = isLive ? store.bars : RustCore.liveStep(last: feed.bars.last, symbol: sym, interval: iv, quote: store.cell(sym).quote, eth: store.extendedHours).on(feed.bars)
        // The same view live or not, so a menu opened on another chart still runs on it once it is the live one.
        LiveBarsReader(live: isLive ? store.live : nil, bars: bars) { b in chart(isLive: isLive, cell: cell, feed: feed, sym: sym, iv: iv, bars: b) }
            .id("\(cellID)-\(sym)-\(iv.rawValue)")
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cellFrame = $0 }
        .overlay(alignment: .bottomLeading) {
            // Name of the chart in the corner (the live one has the top bar), and a mark on charts with their own
            // timeframe: click or right-click it to go back to the window's shared timeframe.
            if multi && (!isLive || mark != nil) {
                HStack(spacing: 4) {
                    if !isLive { Text(SymbolMap.display(sym)).foregroundStyle(.secondary) }
                    if let mark {
                        let back: () -> Void = { _ = store.editWindow(["op": "interval", "cell": index], in: windowID) }
                        Button(action: back) {
                            HStack(spacing: 2) { Image(systemName: "pin.fill").imageScale(.small); Text(mark.text("label")) }
                        }
                        .buttonStyle(.plain).foregroundStyle(Color.accentColor)
                        .help(mark.text("tooltip"))
                        .contextMenu { Button(mark.text("item"), action: back) }
                    } else {
                        Text(iv.rawValue).foregroundStyle(.secondary)
                    }
                }
                .font(.caption2.weight(.semibold))
                .padding(.horizontal, 7).padding(.vertical, 2).glassCapsule()
                .padding(6)
                .padding(.leading, cornerInset)
            }
        }
        .overlayPreferenceValue(SourceLabelBottomKey.self, alignment: .bottomLeading) { b in
            sourceTag(sym, live: isLive, last: index == (st?.cells.count ?? 1) - 1, bottom: b)
        }
        .clipped()
        .overlay {
            if multi && isActive {
                Rectangle().strokeBorder(Color.accentColor.opacity(windowID == store.liveWindow ? 0.9 : 0.4), lineWidth: 1.5)
                    .allowsHitTesting(false)
            }
        }
        .simultaneousGesture(TapGesture().onEnded { store.activate(window: windowID, cell: index) })
        .task(id: "\(cellID)-\(cell?.symbol ?? "")-\((cell?.interval ?? store.interval).rawValue)-\(isLive)") {
            if !isLive, let c = cell { await feed.load(c) }
        }
    }

    private func chart(isLive: Bool, cell: ChartLayout?, feed: CellFeed, sym: String, iv: Interval, bars: [Bar]) -> ChartView {
        let compares = isLive ? store.compareSymbols : (cell?.compares ?? [])
        let cmpBars = isLive ? store.compareBars : feed.compareBars
        let sync = multi
        return ChartView(
            symbol: sym, bars: bars, loadError: isLive ? store.error : feed.error, interval: iv,
            averages: isLive ? store.movingAverages : (cell?.movingAverages ?? []),
            volume: isLive ? store.volumeOn : (cell?.volume ?? Defaults.volume),
            events: store.showEvents ? (isLive ? store.events : feed.events) : [],
            compares: compares.map { CompareSeries(symbol: $0, bars: cmpBars[$0] ?? []) },
            options: isLive
                ? ChartOptions(log: store.logScale, inverted: store.inverted, percent: store.percentScale, locked: store.locked, autoScale: store.autoScale)
                : ChartOptions(log: cell?.logScale ?? false, inverted: cell?.inverted ?? false, percent: cell?.percentScale ?? false,
                               locked: store.locked, autoScale: cell?.autoScale ?? Defaults.autoScale),
            drawings: store.drawings[sym] ?? [],
            activeTool: isLive ? store.activeTool : nil,
            onDrawing: isLive ? store.keepDrawing : { _ in },
            onToolFinished: { store.activeTool = nil },
            // Asked when they run: a menu's item makes its chart the live one first.
            onSetAutoScale: { v in if store.isLive(windowID, index) { store.autoScale = v } },
            hidden: isLive ? store.hiddenSeries : Set(cell?.hidden ?? []),
            studies: isLive ? store.studies : (cell?.studies ?? []),
            layers: isLive ? store.layerOrder : (cell?.layers ?? []),
            style: isLive ? store.chartStyle : (cell?.chartStyle ?? Defaults.chartStyle),
            paneEditable: isLive,
            onActivate: { store.activate(window: windowID, cell: index) },
            onPane: { id, h, k in if store.isLive(windowID, index) { store.setPane(id, height: h, scale: k) } },
            syncTime: sync && syncFlags.crosshair && live.crossSource != index ? live.crossTime : nil,
            onHoverTime: sync && syncFlags.crosshair ? { t in
                if t != nil || live.crossSource == index { live.crossTime = t; live.crossSource = t == nil ? nil : index }
            } : nil,
            syncView: sync && syncFlags.time && live.view?.source != index ? live.view : nil,
            onViewChange: sync && syncFlags.time ? { s, e in live.view = ChartViewSync(start: s, end: e, source: index) } : nil,
            chartID: cellID.uuidString,
            zooms: store.zoomBars,
            onZoomChange: { z in store.setZooms(z) },
            nextEarnings: isLive ? store.nextEarnings : feed.nextEarnings,
            // Only where the core can draw its extended-hours line: an intraday chart isn't redrawn on every quote.
            quote: iv.isIntraday ? nil : store.cell(sym).quote)
    }
}

// MARK: - Top-bar grid menu

struct GridMenuButton: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    @StateVar private var show = false

    var body: some View {
        let st = store.chartWindows.first { $0.id == windowID }
        Button { show.toggle() } label: {
            HStack(spacing: 3) {
                Image(systemName: (st?.cells.count ?? 1) > 1 ? "square.grid.2x2.fill" : "square.grid.2x2")
                if let n = st?.cells.count, n > 1 { Text("\(n)").font(.caption.monospacedDigit()) }
            }
        }
        .buttonStyle(.borderless).fixedSize()
        .help(W("chartsInWindow"))
        .popover(isPresented: $show, arrowEdge: .bottom) { GridPanel(windowID: windowID).environment(store) }
    }
}

/// The grid popover, as the core has it (window.rs `Window::panel`): the arrangements, rows and columns of one's own,
/// what the charts follow, the shared timeframe.
struct GridPanel: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    @StateVar private var rows: Int?
    @StateVar private var cols: Int?

    var body: some View {
        let m = store.readWindow("panel", ["timeframes": store.customIntervals.map(\.rawValue)], in: windowID) as? [String: Any] ?? [:]
        let custom = m["custom"] as? [String: Any] ?? [:], sync = m["sync"] as? [String: Any] ?? [:]
        let side = Swift.max(1, Int(custom.number("side"))), most = Int(custom.number("max"))
        let r = rows ?? Int(custom.number("rows")), c = cols ?? Int(custom.number("cols"))
        VStack(alignment: .leading, spacing: 10) {
            Text(m.text("title")).font(.headline)
            ForEach(Array(m.list("presets").enumerated()), id: \.offset) { _, group in
                HStack(spacing: 6) {
                    Text("\(group["count"] as? Int ?? 0)").font(.callout.monospacedDigit()).foregroundStyle(.secondary).frame(width: 20, alignment: .trailing)
                    ForEach(Array(group.list("presets").enumerated()), id: \.offset) { _, p in
                        Button { edit(["op": "preset", "preset": p["preset"] ?? NSNull()]) } label: {
                            GridIcon(preset: GridPreset(p["preset"]), selected: p["selected"] as? Bool == true).frame(width: 30, height: 22)
                        }
                        .buttonStyle(.plain).help(p.text("name"))
                    }
                }
            }
            HStack(spacing: 6) {
                Text(custom.text("label")).foregroundStyle(.secondary)
                Stepper("\(custom.text("rowsLabel")): \(r)", value: Binding(get: { r }, set: { rows = $0 }), in: 1...side).fixedSize()
                Stepper("\(custom.text("colsLabel")): \(c)", value: Binding(get: { c }, set: { cols = $0 }), in: 1...side).fixedSize()
                Button(custom.text("apply")) { edit(["op": "preset", "preset": ["groups": Array(repeating: c, count: r), "columns": false]]) }
                    .disabled(r * c > most)
            }
            .font(.callout)
            if r * c > most { Text(custom.text("tooMany")).font(.caption).foregroundStyle(.red) }
            Divider()
            Text(sync.text("title")).font(.subheadline.weight(.semibold))
            HStack(spacing: 14) {
                ForEach(Array(sync.list("items").enumerated()), id: \.offset) { _, it in
                    Toggle(it.text("label"), isOn: Binding(get: { it["checked"] as? Bool == true }, set: { on in
                        edit(["op": "sync", "sync": [String(it.text("id").dropFirst(5)): on]])
                    }))
                    .help(it.text("help"))
                }
            }
            .checkboxStyle()
            if let shared = m["shared"] as? [String: Any] {
                HStack(spacing: 8) {
                    Text(shared.text("label")).foregroundStyle(.secondary)
                    Picker("", selection: Binding(get: { shared.text("value") }, set: { edit(["op": "shared", "interval": $0]) })) {
                        ForEach(Array(shared.list("options").enumerated()), id: \.offset) { _, o in Text(o.text("label")).tag(o.text("id")) }
                    }
                    .labelsHidden().fixedSize()
                    if let clear = shared["clear"] as? String { Button(clear) { edit(["op": "clear"]) } }
                }
                .font(.callout)
            }
            Text(m.text("help")).font(.caption).foregroundStyle(.secondary).frame(width: 380, alignment: .leading)
            HStack {
                Spacer()
                Button(m.text("reset")) { edit(["op": "reset"]) }
            }
        }
        .padding(14)
    }

    private func edit(_ op: [String: Any]) { store.editWindow(op, in: windowID) }
}

/// Reading the core's JSON in a view.
extension Dictionary where Key == String, Value == Any {
    func text(_ k: String) -> String { self[k] as? String ?? "" }
    func number(_ k: String) -> Double { (self[k] as? NSNumber)?.doubleValue ?? 0 }
    /// A control's limits, a range also when the core gave none.
    func span(_ lowest: String, _ highest: String) -> ClosedRange<Double> { let a = number(lowest); return a...Swift.max(a, number(highest)) }
    func list(_ k: String) -> [[String: Any]] { self[k] as? [[String: Any]] ?? [] }
}

extension GridPreset {
    init(_ v: Any?) {
        let d = v as? [String: Any]
        self.init(groups: d?["groups"] as? [Int] ?? [1], columns: d?["columns"] as? Bool ?? false)
    }
}

/// Little picture of a grid preset.
struct GridIcon: View {
    let preset: GridPreset
    var selected = false
    var body: some View {
        GeometryReader { g in
            Path { p in p.addRects(preset.frames(CGSize(width: g.size.width - 2, height: g.size.height - 2), gap: 2)) }
            .offset(x: 1, y: 1)
            .stroke(selected ? Color.accentColor : Color.secondary, lineWidth: selected ? 1.6 : 1)
        }
        .padding(.horizontal, 6).padding(.vertical, 3)
        .selectedHighlight(selected)
        // The whole tile takes the click. Without it only the drawn lines did (a clear background isn't hit), so
        // a layout with few lines, like one chart, was nearly impossible to click while a 12-chart one was easy.
        .contentShape(Rectangle())
    }
}

// MARK: - Window tracking
#if os(macOS)

/// Ties a SwiftUI window to its saved state: restores and saves its frame, makes its active chart live when it
/// becomes the key window, pauses its background charts while it's hidden, and forgets it when it's closed.
struct WindowTracker: NSViewRepresentable {
    let windowID: UUID
    let store: Store

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        DispatchQueue.main.async { context.coordinator.attach(v.window, id: windowID, store: store) }
        return v
    }
    func updateNSView(_ nsView: NSView, context: Context) {}

    /// Open windows by id (weak), for tabs and agent commands.
    private final class Weak { weak var w: NSWindow?; init(_ w: NSWindow) { self.w = w } }
    @MainActor private static var registry: [UUID: Weak] = [:]
    @MainActor static func nsWindow(_ id: UUID) -> NSWindow? { registry[id]?.w }
    @MainActor static func id(of w: NSWindow?) -> UUID? { guard let w else { return nil }; return registry.first { $0.value.w === w }?.key }
    @MainActor static func keyWindowID() -> UUID? { id(of: NSApp.keyWindow) ?? id(of: NSApp.mainWindow) }
    @MainActor private static var attachedAny = false
    /// Whether a chart window is on screen and not minimised (and, with `occlusion`, not covered by other windows).
    /// True before the first window is attached (the launch's loads).
    @MainActor static func anyShowing(occlusion: Bool, visibility: Bool = true) -> Bool {
        guard attachedAny else { return true }
        return registry.values.contains { b in
            guard let w = b.w else { return false }
            return (!visibility || w.isVisible) && !w.isMiniaturized && (!occlusion || w.occlusionState.contains(.visible))
        }
    }

    /// Records which windows are tabs of one another (the user can drag tabs in and out), for windows.json.
    @MainActor static func syncTabGroups(_ store: Store) {
        // At launch, not before every window is back: until then the saved groups are what they join by.
        guard store.chartWindows.allSatisfy({ nsWindow($0.id) != nil }) else { return }
        var changed = false
        for (id, box) in registry {
            guard let w = box.w, let i = store.windowIndex(id) else { continue }
            let mates = (w.tabbedWindows ?? []).compactMap { Self.id(of: $0) }
            let group: UUID? = mates.count > 1 ? mates.min { $0.uuidString < $1.uuidString } : nil
            let shown: Bool? = group == nil ? nil : w.tabGroup?.selectedWindow === w
            if store.chartWindows[i].tabGroup != group || store.chartWindows[i].tabShown != shown {
                store.chartWindows[i].tabGroup = group; store.chartWindows[i].tabShown = shown
                changed = true
            }
        }
        if changed { store.scheduleGridSave() }
    }

    @MainActor final class Coordinator {
        private var tokens: [NSObjectProtocol] = []
        func attach(_ w: NSWindow?, id: UUID, store: Store) {
            guard let w, tokens.isEmpty else { return }
            // Window restoration can bring back a second window for an id that is already open: close the copy.
            if let other = WindowTracker.nsWindow(id), other !== w {
                DispatchQueue.main.async { w.close() }
                return
            }
            WindowTracker.registry[id] = Weak(w)
            WindowTracker.attachedAny = true
            store.showingChanged()
            // The app reopens its windows and tabs itself (windows.json); AppKit's own restoration would double them.
            w.isRestorable = false
            w.tabbingIdentifier = "ChartizerChart"
            // Join a tab group: a new tab (⌘T), or a window that was a tab at quit and whose group is already open.
            let saved = store.windowIndex(id).flatMap { store.chartWindows[$0].tabGroup }
            let parentID = store.pendingTabParent.removeValue(forKey: id)
                ?? saved.flatMap { g in store.chartWindows.first { $0.id != id && $0.tabGroup == g && WindowTracker.nsWindow($0.id) != nil }?.id }
            if let pid = parentID, let parent = WindowTracker.nsWindow(pid), parent !== w {
                parent.addTabbedWindow(w, ordered: .above)
                if store.pendingTabParent.isEmpty, saved == nil { w.makeKeyAndOrderFront(nil) }
                // The tab that was in front at quit is in front again.
                if saved != nil, let front = store.chartWindows.first(where: { $0.tabGroup == saved && $0.tabShown == true }).flatMap({ WindowTracker.nsWindow($0.id) }) {
                    parent.tabGroup?.selectedWindow = front
                }
                DispatchQueue.main.async { WindowTracker.syncTabGroups(store) }
            }
            if let i = store.windowIndex(id), let f = store.chartWindows[i].frame, f.count == 4 {
                w.setFrame(NSRect(x: f[0], y: f[1], width: f[2], height: f[3]), display: true)
            } else if id == Store.mainWindowID {
                w.setFrameUsingName("ChartizerMain")     // where earlier versions kept the main window
            }
            let nc = NotificationCenter.default
            let save: @Sendable (Notification) -> Void = { [weak w] _ in
                MainActor.assumeIsolated {
                    guard let w, let i = store.windowIndex(id) else { return }
                    let f = w.frame
                    store.chartWindows[i].frame = [f.minX, f.minY, f.width, f.height]
                    store.scheduleGridSave()
                }
            }
            tokens.append(nc.addObserver(forName: NSWindow.didMoveNotification, object: w, queue: .main, using: save))
            tokens.append(nc.addObserver(forName: NSWindow.didEndLiveResizeNotification, object: w, queue: .main, using: save))
            tokens.append(nc.addObserver(forName: NSWindow.didBecomeKeyNotification, object: w, queue: .main) { _ in
                MainActor.assumeIsolated {
                    WindowTracker.syncTabGroups(store)
                    guard let i = store.windowIndex(id) else { return }
                    store.activate(window: id, cell: store.chartWindows[i].active)
                }
            })
            tokens.append(nc.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: w, queue: .main) { [weak w] _ in
                MainActor.assumeIsolated {
                    guard let w else { return }
                    if w.occlusionState.contains(.visible) { store.hiddenWindows.remove(id) } else { store.hiddenWindows.insert(id) }
                    // A tab brought to the front becomes the live chart, so the bar above it shows its symbol.
                    if w.occlusionState.contains(.visible), (w.tabbedWindows?.count ?? 0) > 1, w.tabGroup?.selectedWindow === w,
                       store.liveWindow != id, let i = store.windowIndex(id) {
                        store.activate(window: id, cell: store.chartWindows[i].active)
                    }
                }
            })
            tokens.append(nc.addObserver(forName: NSWindow.willCloseNotification, object: w, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // Quitting closes windows too; give the app a moment so those stay saved.
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
                        store.windowClosed(id)
                        if !store.terminating { WindowTracker.registry[id] = nil; WindowTracker.syncTabGroups(store) }
                    }
                    self?.tokens.forEach(nc.removeObserver)
                    self?.tokens = []
                }
            })
        }
    }
}

struct NewWindowButton: View {
    let store: Store
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        Button(W("newWindow")) { openWindow(value: store.newWindowState()) }
            .keyboardShortcut(Shortcut.key("newWindow"))
        Button(W("newTab")) { openWindow(value: store.newTabState()) }
            .keyboardShortcut(Shortcut.key("newTab"))
    }
}
#endif

/// A grid chart's source label in its capsule, shown once the core has a label for the symbol (it has one after the
/// first routed request that served it). The live chart's crypto symbol or index name keeps SourceLabel's Feed menu;
/// every other chart shows the core's text: a lookup, no request of its own.
private struct CellSourceTag: View {
    let symbol: String
    let live: Bool
    @StateVar private var text: String?
    var body: some View {
        ZStack(alignment: .bottomLeading) {
            Color.clear.frame(width: 1, height: 1)
            if let text {
                Group {
                    if live, SymbolInfo.of(symbol).sourceMenu { SourceLabel(symbol: symbol) }
                    else { Text(text).lineLimit(1).truncationMode(.middle) }
                }
                .foregroundStyle(.secondary)
                #if os(macOS)
                .font(.caption).padding(.horizontal, 10).padding(.vertical, 4).glassCapsule()
                #else
                .font(.caption2).padding(.horizontal, 8).padding(.vertical, 3).glassCapsule()
                #endif
            }
        }
        // Until the core has one (the symbol's first load is under way), look again every 2 s; then every 5 s, as the
        // session the quote's source reports changes (pre-market, after hours). A lookup in the core, no request.
        .task(id: symbol) {
            while !Task.isCancelled {
                text = SourceLabel.text(symbol)
                try? await Task.sleep(for: .seconds(text == nil ? 2 : 5))
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in text = SourceLabel.text(symbol) }
    }
}
