import SwiftUI

// Several charts per window, and several windows. Each window has a grid of cells; each cell is a full chart setup
// (symbol, timeframe, chart type, indicators, averages, compares, scale toggles), stored as a ChartLayout.
// One cell in the app is "live": it is driven by the Store's chart state, so the top bar, watchlist clicks, the
// drawing tools and AI control act on it. Clicking another cell (or focusing another window) makes that one live.
// The other cells draw from a CellFeed. Every chart reads bars through one shared BarCache, so charts on the same
// symbol and timeframe share one bar array and one download, and crypto ticks come from the one shared websocket.
// Saved in windows.json with the other local settings. The default is one window with one chart.

struct GridPreset: Codable, Hashable {
    /// Cells per row, top to bottom; or per column, left to right, when `columns` is on.
    var groups: [Int]
    var columns = false
    var count: Int { groups.reduce(0, +) }
    /// "2 × 2", "1 / 2", "1 | 3" (layouts.rs).
    var name: String { RustCore.call("gridName", ["preset": ["groups": groups, "columns": columns]])?["r"] as? String ?? "" }
    static let single = GridPreset(groups: [1])
    static func custom(rows: Int, cols: Int) -> GridPreset {
        GridPreset(groups: Array(repeating: max(1, cols), count: max(1, rows)))
    }
    static let maxCells = 32
    /// The presets offered, by number of charts (layouts.rs `GridPreset::presets`).
    static let presets: [(Int, [GridPreset])] = ((RustCore.call("gridPresets", [:])?["r"] as? [[Any]]) ?? []).compactMap { e in
        guard e.count == 2, let n = e[0] as? Int, let ps = e[1] as? [[String: Any]] else { return nil }
        return (n, ps.compactMap { p in (p["groups"] as? [Int]).map { GridPreset(groups: $0, columns: p["columns"] as? Bool ?? false) } })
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

/// A window's grid, as saved in windows.json and in saved layouts.
struct GridSnapshot: Codable, Equatable {
    var preset: GridPreset
    var cells: [ChartLayout]
    var active: Int
    var outer: [Double]
    var inner: [[Double]]
    var sync: GridSync
    var sharedInterval: Interval? = nil
    var ownInterval: [Int]? = nil      // charts with their own timeframe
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
    /// The timeframe every chart follows unless it has its own (`ownInterval`, by cell id).
    var sharedInterval: Interval? = nil
    var ownInterval: Set<UUID>? = nil
    /// Windows that share a tab group id are tabs of one window (macOS window tabs); nil: a window of its own.
    var tabGroup: UUID? = nil

    var shared: Interval { sharedInterval ?? cells.first?.interval ?? Defaults.interval }
    func hasOwnInterval(_ k: Int) -> Bool { cellIDs.indices.contains(k) && (ownInterval?.contains(cellIDs[k]) ?? false) }

    init(id: UUID, cell: ChartLayout) {
        self.id = id; cellIDs = [UUID()]; cells = [cell]
    }

    static func equalShares(_ p: GridPreset) -> (outer: [Double], inner: [[Double]]) {
        guard let r = RustCore.call("gridEqual", ["groups": p.groups]), let o = (r["outer"] as? [Any])?.compactMap(RustCore.num),
              let i = (r["inner"] as? [[Any]])?.map({ $0.compactMap(RustCore.num) }) else { return ([1], [[1]]) }
        return (o, i)
    }

    /// Cell index of group g, position k.
    func index(_ g: Int, _ k: Int) -> Int { preset.groups.prefix(g).reduce(0, +) + k }
}

enum WindowsFile {
    struct Contents: Codable { var windows: [ChartWindowState] }
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("windows.json") }
    static func load() -> [ChartWindowState]? {
        UserFile.read(url).flatMap { try? JSONDecoder().decode(Contents.self, from: $0) }?.windows
    }
    static func save(_ w: [ChartWindowState]) {
        let enc = JSONEncoder(); enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let d = try? enc.encode(Contents(windows: w)) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(d, to: url)
    }
}

// MARK: - Shared bar cache

/// One download per symbol and timeframe, shared by every chart in every window.
@MainActor final class BarCache {
    static let shared = BarCache()
    private struct Entry { var bars: [Bar]; var at: Date; var used: Date }
    private var entries: [String: Entry] = [:]
    private var inflight: [String: Task<[Bar], Error>] = [:]
    private var eventCache: [String: [ChartEvent]] = [:]
    private var eventsInflight: [String: Task<[ChartEvent], Never>] = [:]
    private let limit = 80
    /// Reload, or another data source: bars loaded before then aren't final whatever the market.
    var trustedFrom = Date.distantPast

    private func key(_ s: String, _ iv: Interval) -> String {
        let eth = iv.isIntraday && LocalPrefs.shared.bool("chart.eth")
        return "\(s)|\(iv.rawValue)|\(eth)"
    }

    func peek(_ s: String, _ iv: Interval) -> [Bar]? { entries[key(s, iv)]?.bars }

    /// Forget every timeframe of a symbol (its data source changed).
    func remove(symbol s: String) { entries = entries.filter { !$0.key.hasPrefix("\(s)|") } }

    func put(_ s: String, _ iv: Interval, _ bars: [Bar]) {
        entries[key(s, iv)] = Entry(bars: bars, at: Date(), used: Date())
        trim()
    }

    /// Cached bars if younger than `maxAge`, else one fetch shared by everyone asking at the same time.
    func bars(_ s: String, _ iv: Interval, maxAge: TimeInterval, provider: DataProvider) async throws -> [Bar] {
        let k = key(s, iv)
        if let e = entries[k], case let age = Date().timeIntervalSince(e.at),
           age <= maxAge || maxAge > 0 && e.at > trustedFrom && RustCore.barsFinal(s, age: age) { entries[k]?.used = Date(); return e.bars }
        if let t = inflight[k] { return try await t.value }
        let t = Task { try await provider.bars(symbol: s, interval: iv) }
        inflight[k] = t
        defer { inflight[k] = nil }
        let b = try await t.value
        entries[k] = Entry(bars: b, at: Date(), used: Date())
        trim()
        return b
    }

    func knownEvents(_ s: String) -> [ChartEvent]? { eventCache[s] }
    func note(events: [ChartEvent], _ s: String) { eventCache[s] = events }

    func events(_ s: String, provider: DataProvider) async -> [ChartEvent] {
        if let e = eventCache[s] { return e }
        if let t = eventsInflight[s] { return await t.value }
        let t = Task { (try? await provider.events(symbol: s)) ?? [] }
        eventsInflight[s] = t
        let e = await t.value
        eventsInflight[s] = nil
        eventCache[s] = e
        return e
    }

    private func trim() {
        guard entries.count > limit else { return }
        for (k, _) in entries.sorted(by: { $0.value.used < $1.value.used }).prefix(entries.count - limit) { entries[k] = nil }
    }
}

/// Data for a chart that isn't the live one.
@MainActor @Observable final class CellFeed {
    var bars: [Bar] = []
    var events: [ChartEvent] = []
    var compareBars: [String: [Bar]] = [:]
    var symbol = ""
    /// The timeframe of `bars`, and the next earnings date known when the symbol opened (FirstPaint).
    var interval: Interval?
    var nextEarnings: Date?
    var error: String?
    var loading = false
    @ObservationIgnored var key = ""
    @ObservationIgnored var loadedAt = Date.distantPast

    func load(_ c: ChartLayout, provider: DataProvider, force: Bool = false) async {
        guard let sym = c.symbol, !sym.isEmpty else { bars = []; return }
        let iv = c.interval
        let k = "\(sym)|\(iv.rawValue)|\((c.compares ?? []).joined(separator: ","))"
        let fresh = Date().timeIntervalSince(loadedAt) < (iv.isIntraday ? 55 : 600)
        if k == key && fresh && !force { return }
        let newSymbol = sym != symbol
        let newView = newSymbol || iv != interval || bars.isEmpty
        if k != key {
            key = k
            if bars.isEmpty { loading = true }
            compareBars = compareBars.filter { (c.compares ?? []).contains($0.key) }
        }
        loadedAt = Date()
        defer { loading = false }
        var ev: [ChartEvent]? = nil
        // One paint for a new symbol or timeframe, as the live chart (FirstPaint).
        let evTask: Task<[ChartEvent]?, Never>? = newSymbol ? Task { await BarCache.shared.events(sym, provider: provider) } : nil
        let early: Task<Void, Never>? = newView ? Task { [weak self] in
            try? await Task.sleep(for: FirstPaint.holdLimit)
            guard !Task.isCancelled, let cached = BarCache.shared.peek(sym, iv) else { return }
            let known = await FinancialsProvider.shared.knownNextEarnings(sym)
            guard !Task.isCancelled, let self, self.key == k, sym != self.symbol || iv != self.interval else { return }
            self.show(cached, sym, iv, nextEarnings: known, events: newSymbol ? BarCache.shared.knownEvents(sym) ?? [] : nil)
        } : nil
        do {
            let b = try await BarCache.shared.bars(sym, iv, maxAge: force ? 0 : 50, provider: provider)
            early?.cancel()
            guard key == k else { return }
            var ne = nextEarnings
            if sym != symbol || iv != interval {
                ne = await FinancialsProvider.shared.knownNextEarnings(sym)
                if newSymbol { ev = BarCache.shared.knownEvents(sym) }
                guard key == k else { return }
            }
            show(b, sym, iv, nextEarnings: ne, events: ev ?? (newSymbol ? [] : nil))
            error = nil
        } catch {
            early?.cancel()
            if key == k { self.error = error.localizedDescription }
        }
        if let evTask, ev == nil {
            let e = await evTask.value ?? []
            if key == k, symbol == sym { events = e }
        }
        for s in c.compares ?? [] {
            let b = (try? await BarCache.shared.bars(s, iv, maxAge: 50, provider: provider)) ?? []
            if key == k { compareBars[s] = b }
        }
    }

    /// The cell's bars, symbol and opening extras in one change, so the chart draws them once.
    private func show(_ b: [Bar], _ sym: String, _ iv: Interval, nextEarnings ne: Date?, events ev: [ChartEvent]?) {
        bars = b; symbol = sym; interval = iv; nextEarnings = ne
        if let ev { events = ev }
    }
}

// MARK: - Store: windows, cells, sync

extension Store {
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
        chartStyle = c.chartStyle; studies = c.studies; movingAverages = Store.dedupedAverages(c.movingAverages)
        hiddenSeries = Set(c.hidden); layerOrder = c.layers ?? []; volumeOn = c.volume ?? true
        if let cs = c.compares, cs != compareSymbols { compareSymbols = cs; compareBars = [:] }
        logScale = c.logScale; percentScale = c.percentScale; inverted = c.inverted; autoScale = c.autoScale
        if let s = c.symbol, s != selectedSymbol {
            if let b = BarCache.shared.peek(s, c.interval) { bars = b; barsSymbol = s; barsInterval = c.interval; events = []; nextEarnings = cellFeeds[c.id]?.nextEarnings }
            selectedSymbol = s
        }
        interval = c.interval
    }

    /// Changes the live window's grid (or another window's). New cells copy the active chart.
    func setPreset(_ p: GridPreset, window: UUID? = nil) {
        let id = window ?? liveWindow
        let w = ensureWindow(id)
        guard p.count >= 1, p.count <= GridPreset.maxCells else { return }
        if id == liveWindow { captureLiveCell() }
        var st = chartWindows[w]
        let model = st.cells[min(st.active, st.cells.count - 1)]
        if st.sharedInterval == nil { st.sharedInterval = st.hasOwnInterval(st.active) ? st.shared : model.interval }
        while st.cells.count < p.count {
            var c = model; c.id = UUID(); c.interval = st.shared
            st.cells.append(c); st.cellIDs.append(UUID())
        }
        if st.cells.count > p.count { st.cells.removeLast(st.cells.count - p.count); st.cellIDs.removeLast(st.cellIDs.count - p.count) }
        if let own = st.ownInterval { let left = own.intersection(st.cellIDs); st.ownInterval = left.isEmpty ? nil : left }
        let oldActive = st.active
        st.active = min(st.active, p.count - 1)
        st.preset = p
        (st.outer, st.inner) = ChartWindowState.equalShares(p)
        chartWindows[w] = st
        if id == liveWindow, st.active != oldActive { applyCell(st.cells[st.active]) }
        for (k, cid) in st.cellIDs.enumerated() where !isLive(id, k) { Task { await feed(cid).load(st.cells[k], provider: dataProvider) } }
        scheduleGridSave()
        Task { await refreshQuotes() }
    }

    func setSync(_ s: GridSync, window: UUID? = nil) {
        let w = ensureWindow(window ?? liveWindow)
        chartWindows[w].sync = s
        if s.symbol, let sym = selectedSymbol, window ?? liveWindow == liveWindow { syncSymbolToGrid(sym) }
        if s.interval {
            if window ?? liveWindow == liveWindow { syncIntervalToGrid(interval) }
            else { planIntervals(w, ["op": "clear"]) }
        }
        scheduleGridSave()
    }

    func setShares(window: UUID, outer: [Double]? = nil, inner: (Int, [Double])? = nil) {
        guard let w = windowIndex(window) else { return }
        if let o = outer { chartWindows[w].outer = o }
        if let (g, v) = inner, chartWindows[w].inner.indices.contains(g) { chartWindows[w].inner[g] = v }
        scheduleGridSave()
    }

    /// Symbol sync: the live chart's new symbol goes to every chart of its window.
    func syncSymbolToGrid(_ s: String) {
        guard !applyingCell, let w = windowIndex(liveWindow), chartWindows[w].sync.symbol, chartWindows[w].cells.count > 1 else { return }
        for k in chartWindows[w].cells.indices where k != chartWindows[w].active && chartWindows[w].cells[k].symbol != s {
            chartWindows[w].cells[k].symbol = s
            let c = chartWindows[w].cells[k], cid = chartWindows[w].cellIDs[k]
            Task { await feed(cid).load(c, provider: dataProvider) }
        }
        scheduleGridSave()
    }

    /// The live chart's timeframe changed. One chart: it is the shared timeframe. Several: the active chart gets its
    /// own timeframe (back to shared when it matches), unless "Same Timeframe" sync is on, which changes them all.
    func syncIntervalToGrid(_ iv: Interval) {
        guard !applyingCell, let w = windowIndex(liveWindow) else { return }
        planIntervals(w, ["op": "active", "interval": iv.rawValue])
    }

    /// Runs one of the core's grid timeframe rules (control/more.rs `pane_intervals`: "set", "clear", "shared",
    /// "active") on a window, keeps the shared timeframe and the charts with their own, and reloads what changed.
    private func planIntervals(_ w: Int, _ op: [String: Any]) {
        let st = chartWindows[w]
        let now = st.cells.indices.map { isLive(st.id, $0) ? interval : st.cells[$0].interval }
        var q = op
        q["intervals"] = now.map(\.rawValue)
        q["shared"] = st.shared.rawValue
        q["own"] = st.cells.indices.filter { st.hasOwnInterval($0) }
        q["active"] = st.active
        q["sync"] = st.sync.interval
        guard let r = RustCore.call("controlPaneIntervals", q), let next = r["intervals"] as? [String], next.count == now.count else { return }
        chartWindows[w].sharedInterval = (r["shared"] as? String).flatMap(Interval.init(rawValue:))
        let own = Set((r["own"] as? [Int] ?? []).filter { st.cellIDs.indices.contains($0) }.map { st.cellIDs[$0] })
        chartWindows[w].ownInterval = own.isEmpty ? nil : own
        for k in now.indices {
            guard let iv = Interval(rawValue: next[k]) else { continue }
            if iv != now[k] { setCellInterval(w, k, iv) } else { chartWindows[w].cells[k].interval = iv }
        }
        scheduleGridSave()
    }

    /// Sets one chart's timeframe and reloads it (the live chart through `interval`, without touching overrides).
    private func setCellInterval(_ w: Int, _ k: Int, _ iv: Interval) {
        guard chartWindows[w].cells[k].interval != iv || isLive(chartWindows[w].id, k) else { return }
        chartWindows[w].cells[k].interval = iv
        if isLive(chartWindows[w].id, k) {
            applyingCell = true; interval = iv; applyingCell = false
        } else {
            let c = chartWindows[w].cells[k], cid = chartWindows[w].cellIDs[k]
            Task { await feed(cid).load(c, provider: dataProvider) }
        }
    }

    /// The window's shared timeframe: every chart without its own timeframe follows.
    func setSharedInterval(_ iv: Interval, window: UUID? = nil) {
        planIntervals(ensureWindow(window ?? liveWindow), ["op": "shared", "interval": iv.rawValue])
    }

    /// Gives one chart its own timeframe (nil: back to the shared one).
    func setPaneInterval(_ iv: Interval?, window: UUID? = nil, cell: Int) {
        let w = ensureWindow(window ?? liveWindow)
        guard chartWindows[w].cells.indices.contains(cell) else { return }
        planIntervals(w, iv.map { ["op": "set", "cell": cell, "interval": $0.rawValue] } ?? ["op": "clear", "cell": cell])
    }

    /// Puts a symbol on one chart (the live one through `selectedSymbol`).
    func setPaneSymbol(_ sym: String, window: UUID? = nil, cell: Int) {
        let w = ensureWindow(window ?? liveWindow)
        guard chartWindows[w].cells.indices.contains(cell) else { return }
        if isLive(chartWindows[w].id, cell) { selectedSymbol = sym; return }
        chartWindows[w].cells[cell].symbol = sym
        let c = chartWindows[w].cells[cell], cid = chartWindows[w].cellIDs[cell]
        Task { await feed(cid).load(c, provider: dataProvider) }
        Task { await refreshQuotes() }
        scheduleGridSave()
    }

    /// Every chart of a window back on the shared timeframe.
    func clearPaneIntervals(window: UUID? = nil) {
        planIntervals(ensureWindow(window ?? liveWindow), ["op": "clear"])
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
                Task { await feed(cid).load(c, provider: dataProvider) }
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

    func windowClosed(_ id: UUID) {
        guard id != Store.mainWindowID, !terminating, let w = windowIndex(id) else { return }
        if liveWindow == id, let m = windowIndex(Store.mainWindowID) {
            liveWindow = Store.mainWindowID
            applyCell(chartWindows[m].cells[chartWindows[m].active])
        }
        if let w2 = windowIndex(id) { chartWindows.remove(at: w2) } else { _ = w }
        scheduleGridSave()
    }

    func gridSnapshot(window: UUID? = nil) -> GridSnapshot? {
        let id = window ?? liveWindow
        if id == liveWindow { captureLiveCell() }
        guard let st = chartWindows.first(where: { $0.id == id }) else { return nil }
        return GridSnapshot(preset: st.preset, cells: st.cells, active: st.active, outer: st.outer, inner: st.inner, sync: st.sync,
                            sharedInterval: st.sharedInterval, ownInterval: st.cells.indices.filter { st.hasOwnInterval($0) })
    }

    /// Puts a saved grid in the live window. With `keepSymbols`, cells that exist keep their symbol and compares.
    func applyGrid(_ g: GridSnapshot, keepSymbols: Bool) {
        let w = ensureWindow(liveWindow)
        var st = chartWindows[w]
        var cells = g.cells
        if keepSymbols {
            for k in cells.indices where st.cells.indices.contains(k) {
                cells[k].symbol = st.cells[k].symbol; cells[k].compares = st.cells[k].compares
            }
        }
        while st.cellIDs.count < cells.count { st.cellIDs.append(UUID()) }
        st.cellIDs = Array(st.cellIDs.prefix(cells.count))
        st.cells = cells; st.preset = g.preset; st.active = min(g.active, cells.count - 1)
        st.outer = g.outer; st.inner = g.inner; st.sync = g.sync
        st.sharedInterval = g.sharedInterval
        let own = Set((g.ownInterval ?? []).filter { st.cellIDs.indices.contains($0) }.map { st.cellIDs[$0] })
        st.ownInterval = own.isEmpty ? nil : own
        chartWindows[w] = st
        for (k, cid) in st.cellIDs.enumerated() where k != st.active { Task { await feed(cid).load(st.cells[k], provider: dataProvider) } }
        scheduleGridSave()
    }

    func loadGrid() {
        chartWindows = WindowsFile.load() ?? []
        chartWindows.removeAll { $0.cells.isEmpty || $0.cells.count != $0.cellIDs.count }
        if let m = windowIndex(Store.mainWindowID) {
            // The main window's active chart was saved in its cell; settings.json holds whichever chart was live.
            let c = chartWindows[m].cells[min(chartWindows[m].active, chartWindows[m].cells.count - 1)]
            if c.symbol != nil { applyCell(c) }
        } else {
            chartWindows.insert(ChartWindowState(id: Store.mainWindowID, cell: captureLayout(name: "", includeSymbol: true)), at: 0)
        }
        liveWindow = Store.mainWindowID
        // Debug: CHARTIZER_GRID=4x4 (rows x columns) fills the main window from the shown watchlist (load tests).
        if let g = ProcessInfo.processInfo.environment["CHARTIZER_GRID"] {
            let p = g.split(separator: "x").compactMap { Int($0) }
            if p.count == 2 {
                let preset = GridPreset.custom(rows: p[0], cols: p[1])
                var st = chartWindows[0]
                let syms = (currentList?.symbols ?? []).filter { !Watchlist.isHeader($0) }
                st.preset = preset; (st.outer, st.inner) = ChartWindowState.equalShares(preset); st.active = 0
                st.cells = (0..<preset.count).map { k in
                    var c = captureLayout(name: "", includeSymbol: true)
                    if !syms.isEmpty { c.symbol = syms[k % syms.count] }
                    return c
                }
                st.cellIDs = st.cells.map { _ in UUID() }
                chartWindows[0] = st
                applyCell(st.cells[0])
            }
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
                let outerLen = st.preset.columns ? geo.size.width : geo.size.height
                let o = normalized(st.outer, st.preset.groups.count)
                stack(st.preset.columns) {
                    ForEach(st.preset.groups.indices, id: \.self) { g in
                        let inner = normalized(st.inner.indices.contains(g) ? st.inner[g] : [], st.preset.groups[g])
                        let len = max(outerLen * o[g] - (g > 0 ? 1 : 0), 20)
                        if g > 0 {
                            GridDivider(vertical: st.preset.columns) { d in
                                store.setShares(window: windowID, outer: moved(o, at: g, by: d / max(outerLen, 1)))
                            }
                        }
                        GeometryReader { gg in
                            let innerLen = st.preset.columns ? gg.size.height : gg.size.width
                            stack(!st.preset.columns) {
                                ForEach(0..<st.preset.groups[g], id: \.self) { k in
                                    let i = st.index(g, k)
                                    if k > 0 {
                                        GridDivider(vertical: !st.preset.columns) { d in
                                            store.setShares(window: windowID, inner: (g, moved(inner, at: k, by: d / max(innerLen, 1))))
                                        }
                                    }
                                    GridCellView(windowID: windowID, index: i, cellID: st.cellIDs[i], multi: st.cells.count > 1,
                                                 syncFlags: st.sync, live: sync)
                                        .frame(width: st.preset.columns ? nil : max(innerLen * inner[k] - (k > 0 ? 1 : 0), 20),
                                               height: st.preset.columns ? max(innerLen * inner[k] - (k > 0 ? 1 : 0), 20) : nil)
                                }
                            }
                        }
                        .frame(width: st.preset.columns ? len : nil, height: st.preset.columns ? nil : len)
                    }
                }
            }
        }
    }

    @ViewBuilder private func stack<C: View>(_ horizontal: Bool, @ViewBuilder _ c: () -> C) -> some View {
        if horizontal { HStack(spacing: 0, content: c) } else { VStack(spacing: 0, content: c) }
    }

    /// Shares that fit `n` items and sum to 1; even when missing or mismatched (layouts.rs `swift_normalized`).
    static func normalized(_ v: [Double], _ n: Int) -> [Double] {
        (RustCore.call("gridNormalized", ["v": v.map(RustCore.hex), "n": n])?["r"] as? [Any])?.compactMap(RustCore.num)
            ?? Array(repeating: 1 / Double(n), count: n)
    }

    /// Moves the divider before item `k` by `d` (a share of the whole), keeping both sides at least 8% (layouts.rs).
    static func moved(_ v: [Double], at k: Int, by d: Double) -> [Double] {
        (RustCore.call("gridMoved", ["v": v.map(RustCore.hex), "k": k, "d": RustCore.hex(d)])?["r"] as? [Any])?.compactMap(RustCore.num) ?? v
    }
    private func normalized(_ v: [Double], _ n: Int) -> [Double] { Self.normalized(v, n) }
    private func moved(_ v: [Double], at k: Int, by d: Double) -> [Double] { Self.moved(v, at: k, by: d) }
}

/// Reads the live chart's bars with their newest bar's moves (Store.live), so only what it builds redraws on a tick.
private struct LiveBarsReader<Content: View>: View {
    let live: LiveBars
    @ViewBuilder let content: ([Bar]) -> Content
    var body: some View { content(live.bars) }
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

private struct GridDivider: View {
    let vertical: Bool
    let onDrag: (CGFloat) -> Void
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
            let b = bottom ?? 46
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
    let live: GridLiveSync

    var body: some View {
        let isLive = store.isLive(windowID, index)
        let st = store.chartWindows.first(where: { $0.id == windowID })
        let isActive = st?.active == index
        let own = st?.hasOwnInterval(index) ?? false
        let cell = store.chartWindows.first(where: { $0.id == windowID }).flatMap { $0.cells.indices.contains(index) ? $0.cells[index] : nil }
        let feed = store.feed(cellID)
        let sym = isLive ? (store.barsSymbol ?? "") : feed.symbol
        let iv = isLive ? (store.barsInterval ?? store.interval) : (feed.interval ?? cell?.interval ?? store.interval)
        let bars = isLive ? store.bars : patched(feed.bars, sym, iv)
        ZStack(alignment: .topLeading) {
            if bars.isEmpty {
                let err = isLive ? store.error : feed.error, busy = isLive ? store.loading : feed.loading
                Group {
                    if let e = err { ContentUnavailableView(W("couldntLoad"), systemImage: "wifi.exclamationmark", description: Text(e)) }
                    else if busy { ProgressView() }
                    else { ContentUnavailableView(W("typeASymbol"), systemImage: "chart.xyaxis.line") }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Group {
                    if isLive {
                        LiveBarsReader(live: store.live) { b in chart(isLive: true, cell: cell, feed: feed, sym: sym, iv: iv, bars: b) }
                    } else {
                        chart(isLive: false, cell: cell, feed: feed, sym: sym, iv: iv, bars: bars)
                    }
                }
                .id("\(cellID)-\(sym)-\(iv.rawValue)")
            }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cellFrame = $0 }
        .overlay(alignment: .bottomLeading) {
            // Name of the chart in the corner (the live one has the top bar), and a mark on charts with their own
            // timeframe: click or right-click it to go back to the window's shared timeframe.
            if multi && (!isLive || own) {
                HStack(spacing: 4) {
                    if !isLive { Text(SymbolMap.display(sym)).foregroundStyle(.secondary) }
                    if own {
                        Button { store.setPaneInterval(nil, window: windowID, cell: index) } label: {
                            HStack(spacing: 2) { Image(systemName: "pin.fill").imageScale(.small); Text(iv.rawValue) }
                        }
                        .buttonStyle(.plain).foregroundStyle(Color.accentColor)
                        .help("This chart has its own timeframe. Click to use the shared timeframe (\(st?.shared.rawValue ?? "")).")
                        .contextMenu {
                            Button("Use Shared Timeframe (\(st?.shared.rawValue ?? ""))") { store.setPaneInterval(nil, window: windowID, cell: index) }
                        }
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
            if !isLive, let c = cell { await feed.load(c, provider: store.dataProvider) }
        }
    }

    /// The live price on the cell's bars by the live chart's rule (RustCore.liveStep).
    private func patched(_ b: [Bar], _ sym: String, _ iv: Interval) -> [Bar] {
        guard let q = store.cell(sym).quote, let last = b.last, Expr.parse(sym) == nil else { return b }
        switch RustCore.liveStep(last: last, symbol: sym, interval: iv, quote: q, eth: store.extendedHours) {
        case .none: return b
        case .move(let n): var out = b; out[out.count - 1] = n; return out
        case .add(let n): return b + [n]
        }
    }

    private func chart(isLive: Bool, cell: ChartLayout?, feed: CellFeed, sym: String, iv: Interval, bars: [Bar]) -> ChartView {
        let compares = isLive ? store.compareSymbols : (cell?.compares ?? [])
        let cmpBars = isLive ? store.compareBars : feed.compareBars
        let sync = multi
        return ChartView(
            symbol: sym, bars: bars, interval: iv,
            averages: isLive ? store.movingAverages : (cell?.movingAverages ?? []),
            volume: isLive ? store.volumeOn : (cell?.volume ?? true),
            events: store.showEvents ? (isLive ? store.events : feed.events) : [],
            compares: compares.enumerated().map { k, s in
                CompareSeries(symbol: s, bars: cmpBars[s] ?? [], colorHex: compareColors[k % compareColors.count])
            },
            options: isLive
                ? ChartOptions(log: store.logScale, inverted: store.inverted, percent: store.percentScale, locked: store.locked, autoScale: store.autoScale)
                : ChartOptions(log: cell?.logScale ?? false, inverted: cell?.inverted ?? false, percent: cell?.percentScale ?? false,
                               locked: store.locked, autoScale: cell?.autoScale ?? true),
            drawings: store.drawings[sym] ?? [],
            activeTool: isLive ? store.activeTool : nil,
            onAddDrawing: isLive ? store.addDrawing : { _ in },
            onUpdateDrawing: isLive ? store.updateDrawing : { _ in },
            onDeleteDrawing: isLive ? store.removeDrawing : { _ in },
            onToolFinished: { store.activeTool = nil },
            onSetAutoScale: { v in if isLive { store.autoScale = v } },
            hidden: isLive ? store.hiddenSeries : Set(cell?.hidden ?? []),
            onToggleHidden: { k in if isLive { store.toggleHidden(k) } },
            onRemoveCompare: { s in if isLive { store.compareSymbols.removeAll { $0 == s }; store.compareBars[s] = nil } },
            onRemoveAllCompares: { if isLive { store.compareSymbols = []; store.compareBars = [:] } },
            studies: isLive ? store.studies : (cell?.studies ?? []),
            layers: isLive ? store.layerOrder : (cell?.layers ?? []),
            style: isLive ? store.chartStyle : (cell?.chartStyle ?? Defaults.chartStyle),
            onRemoveStudy: { id in if isLive { store.removeStudy(id) } },
            paneEditable: isLive,
            syncTime: sync && syncFlags.crosshair && live.crossSource != index ? live.crossTime : nil,
            onHoverTime: sync && syncFlags.crosshair ? { t in
                if t != nil || live.crossSource == index { live.crossTime = t; live.crossSource = t == nil ? nil : index }
            } : nil,
            syncView: sync && syncFlags.time && live.view?.source != index ? live.view : nil,
            onViewChange: sync && syncFlags.time ? { s, e in live.view = ChartViewSync(start: s, end: e, source: index) } : nil,
            savedZoom: store.zoomWidth(cellID),
            legacyBars: store.zoom(cellID, iv),
            openingEarnings: isLive ? store.nextEarnings : feed.nextEarnings,
            onZoomChange: { w in store.setZoomWidth(w, cell: cellID) },
            savedPriceScale: store.priceScale(cellID),
            // Only where the core can draw its extended-hours line: an intraday chart isn't redrawn on every quote.
            quote: iv.isIntraday ? nil : store.cell(sym).quote,
            onPriceScaleChange: { p in store.setPriceScale(p, cell: cellID) },
            onPaneScale: { id, k in if isLive, let i = store.studies.firstIndex(where: { $0.id == id }) { store.studies[i].paneScale = k } })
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
        .help("Chart grid: several charts in this window")
        .popover(isPresented: $show, arrowEdge: .bottom) { GridPanel(windowID: windowID).environment(store) }
    }
}

/// The grid popover: layouts, custom rows and columns, sync. Reads the window's state itself, so it always shows
/// (and changes) what the window has now.
struct GridPanel: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    @StateVar private var rows = 2
    @StateVar private var cols = 2

    var body: some View {
        let st = store.chartWindows.first { $0.id == windowID }
        VStack(alignment: .leading, spacing: 10) {
            Text(W("chartsInWindow")).font(.headline)
            ForEach(GridPreset.presets, id: \.0) { n, ps in
                HStack(spacing: 6) {
                    Text("\(n)").font(.callout.monospacedDigit()).foregroundStyle(.secondary).frame(width: 20, alignment: .trailing)
                    ForEach(ps, id: \.self) { p in
                        Button { store.setPreset(p, window: windowID) } label: {
                            GridIcon(preset: p, selected: st?.preset == p).frame(width: 30, height: 22)
                        }
                        .buttonStyle(.plain).help(p.name)
                    }
                }
            }
            HStack(spacing: 6) {
                Text("Custom").foregroundStyle(.secondary)
                Stepper("\(rows) rows", value: $rows, in: 1...8).fixedSize()
                Stepper("\(cols) columns", value: $cols, in: 1...8).fixedSize()
                Button("Apply") { store.setPreset(.custom(rows: rows, cols: cols), window: windowID) }
                    .disabled(rows * cols > GridPreset.maxCells)
            }
            .font(.callout)
            if rows * cols > GridPreset.maxCells { Text("Up to \(GridPreset.maxCells) charts").font(.caption).foregroundStyle(.red) }
            Divider()
            // What the charts follow, the core's toggles (menus.rs `grid_sync`).
            let s = st?.sync ?? GridSync()
            let sync = RustCore.call("gridSyncItems", ["sync": ["symbol": s.symbol, "interval": s.interval, "crosshair": s.crosshair, "time": s.time]])
            Text(sync?["title"] as? String ?? "").font(.subheadline.weight(.semibold))
            HStack(spacing: 14) {
                ForEach(Array((sync?["items"] as? [[String: Any]] ?? []).enumerated()), id: \.offset) { _, it in
                    let key = String((it["id"] as? String ?? "").dropFirst(5))
                    Toggle(it["label"] as? String ?? "", isOn: Binding(get: { it["checked"] as? Bool == true }, set: { on in
                        var n = s
                        switch key { case "symbol": n.symbol = on; case "interval": n.interval = on; case "crosshair": n.crosshair = on; default: n.time = on }
                        store.setSync(n, window: windowID)
                    }))
                    .help(it["help"] as? String ?? "")
                }
            }
            .checkboxStyle()
            if let st, st.cells.count > 1 {
                HStack(spacing: 8) {
                    Text("Shared Timeframe").foregroundStyle(.secondary)
                    Picker("", selection: Binding(get: { st.shared }, set: { store.setSharedInterval($0, window: windowID) })) {
                        ForEach(Interval.ordered(Interval.allCases + store.customIntervals)) { Text($0.longName).tag($0) }
                    }
                    .labelsHidden().fixedSize()
                    let n = st.ownInterval?.count ?? 0
                    if n > 0 {
                        Button("Use It on All Charts (\(n) have their own)") { store.clearPaneIntervals(window: windowID) }
                    }
                }
                .font(.callout)
            }
            Text("Click a chart to make it the one the top bar and watchlist change; picking a timeframe then changes only that chart (marked with a pin) unless Same timeframe is on. Drawings belong to the symbol, so they show on every chart of it. ⌘N opens another window.")
                .font(.caption).foregroundStyle(.secondary).frame(width: 380, alignment: .leading)
            HStack {
                Spacer()
                Button(W("resetToDefaults")) {
                    store.clearPaneIntervals(window: windowID)
                    store.setPreset(.single, window: windowID); store.setSync(GridSync(), window: windowID)
                }
            }
        }
        .padding(14)
        .onAppear {
            if let p = st?.preset, p.columns == false, Set(p.groups).count == 1 { rows = p.groups.count; cols = p.groups[0] }
        }
    }
}

/// Little picture of a grid preset.
struct GridIcon: View {
    let preset: GridPreset
    var selected = false
    var body: some View {
        GeometryReader { g in
            let groups = preset.groups
            Path { p in
                let w = g.size.width, h = g.size.height
                for (gi, n) in groups.enumerated() {
                    for k in 0..<n {
                        let r: CGRect
                        if preset.columns {
                            let cw = w / CGFloat(groups.count), ch = h / CGFloat(n)
                            r = CGRect(x: CGFloat(gi) * cw, y: CGFloat(k) * ch, width: cw, height: ch)
                        } else {
                            let rh = h / CGFloat(groups.count), cw = w / CGFloat(n)
                            r = CGRect(x: CGFloat(k) * cw, y: CGFloat(gi) * rh, width: cw, height: rh)
                        }
                        p.addRect(r.insetBy(dx: 1, dy: 1))
                    }
                }
            }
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
        var changed = false
        for (id, box) in registry {
            guard let w = box.w, let i = store.windowIndex(id) else { continue }
            let mates = (w.tabbedWindows ?? []).compactMap { Self.id(of: $0) }
            let group: UUID? = mates.count > 1 ? mates.min { $0.uuidString < $1.uuidString } : nil
            if store.chartWindows[i].tabGroup != group { store.chartWindows[i].tabGroup = group; changed = true }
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
                DispatchQueue.main.async { WindowTracker.syncTabGroups(store) }
            }
            if let i = store.windowIndex(id), let f = store.chartWindows[i].frame, f.count == 4 {
                w.setFrame(NSRect(x: f[0], y: f[1], width: f[2], height: f[3]), display: true)
            } else if id == Store.mainWindowID {
                w.setFrameUsingName("ChartizerMain")     // where earlier versions kept the main window
            }
            let nc = NotificationCenter.default
            let save: (Notification) -> Void = { [weak w] _ in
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

#endif

struct NewWindowButton: View {
    let store: Store
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        Button(W("newWindow")) { openWindow(value: store.newWindowState()) }
            .keyboardShortcut("n")
        #if os(macOS)
        Button(W("newTab")) { openWindow(value: store.newTabState()) }
            .keyboardShortcut("t")
        #endif
    }
}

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
                    if live, SymbolMap.cryptoProduct(symbol) != nil || IndexCFD.family(symbol) != nil { SourceLabel(symbol: symbol) }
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
