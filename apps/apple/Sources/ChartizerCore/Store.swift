import SwiftUI
import Foundation
import Observation
import Security

enum ProviderKind: String, Codable, CaseIterable, Identifiable {
    case yahoo = "Yahoo Finance (free, unofficial)"
    case tradier = "Tradier (real-time, needs token)"
    var id: String { rawValue }
}

private struct Settings: Codable {
    var watchlists: [Watchlist]
    var selectedListID: UUID?
    var selectedSymbol: String?
    var interval: Interval
    var movingAverages: [MovingAverage]
    var provider: ProviderKind
}

/// The live chart's bars with the newest bar's every move (Store.bars changes only with their shape). Only the live
/// chart reads it (LiveBarsReader), so a price tick redraws the chart alone.
@MainActor @Observable final class LiveBars {
    var bars: [Bar] = []

    /// Moves the newest bar; nothing is written (no redraw) when it is the same. Returns whether it moved.
    @discardableResult func moveNewest(_ b: Bar) -> Bool {
        guard let last = bars.last, last != b else { return false }
        bars[bars.count - 1] = b
        return true
    }
}

@MainActor @Observable
final class Store {
    var watchlists: [Watchlist] = [] { willSet { noteUserChange() } didSet { save() } }
    var selectedListID: UUID? { didSet { save(); Task { await refreshQuotes() } } }
    var selectedSymbol: String? {
        didSet {
            guard oldValue != selectedSymbol, loaded else { return }
            scheduleUISave(); Task { await loadBars() }
            if let s = selectedSymbol { syncSymbolToGrid(s) }
        }
    }
    var interval: Interval = Defaults.interval {
        didSet {
            guard oldValue != interval, loaded else { return }
            scheduleUISave(); Task { await loadBars() }
            syncIntervalToGrid(interval)
        }
    }
    /// Windows and their chart grids (Grid.swift); the live chart is the active cell of `liveWindow`.
    var chartWindows: [ChartWindowState] = []
    var liveWindow: UUID = Store.mainWindowID
    @ObservationIgnored var applyingCell = false
    @ObservationIgnored var cellFeeds: [UUID: CellFeed] = [:]
    @ObservationIgnored var hiddenWindows: Set<UUID> = []
    @ObservationIgnored var gridSaveTask: Task<Void, Never>?
    @ObservationIgnored var terminating = false
    @ObservationIgnored var openWindowAction: ((UUID) -> Void)?
    /// Windows being opened as a tab of another (new id → the window it joins). macOS only.
    @ObservationIgnored var pendingTabParent: [UUID: UUID] = [:]
    var eventCardRequest: EventCardRequest?
    var panRequest: PanRequest?
    /// Bars hidden past the live chart's right edge (negative: empty space after the last bar), as last drawn.
    var panOffset: Double = 0
    /// Bumped when a crypto symbol's data source changes (the Feed menu redraws).
    var cryptoFeedVersion = 0
    /// Bumped to open the Mac's Settings window (agent commands).
    var settingsOpenRequest = 0
    /// Options chain and strategy builder (Options.swift).
    @ObservationIgnored let options = OptionsState()
    /// Drawing tools folded to a single button (Mac).
    var extHoursColor = LocalPrefs.shared.string("chart.extHoursColor") {
        didSet { LocalPrefs.shared.set(extHoursColor, forKey: "chart.extHoursColor") }
    }
    var extHoursOpacity = LocalPrefs.shared.double("chart.extHoursOpacity") {
        didSet { LocalPrefs.shared.set(extHoursOpacity, forKey: "chart.extHoursOpacity") }
    }
    /// The overnight session's shading, in the extended-hours color (0: none).
    var overnightOpacity = LocalPrefs.shared.double("chart.overnightOpacity") {
        didSet { LocalPrefs.shared.set(overnightOpacity, forKey: "chart.overnightOpacity") }
    }
    /// The extended-hours price line on daily and longer charts (the core draws it from prefs.json).
    /// The earnings and dividend bubbles on every chart ("chart.events"): switched like an indicator (the indicator
    /// picker's "Earnings & Dividends", Settings → Chart).
    var showEvents = LocalPrefs.shared.bool("chart.events") {
        didSet { if oldValue != showEvents { LocalPrefs.shared.set(showEvents, forKey: "chart.events") } }
    }
    var extPriceLine = LocalPrefs.shared.bool("chart.extPriceLine") {
        didSet { if oldValue != extPriceLine { LocalPrefs.shared.set(extPriceLine, forKey: "chart.extPriceLine") } }
    }
    /// The chart legend's indicator rows folded to a count (the chevron under the legend's first line).
    var legendFolded = LocalPrefs.shared.bool("chart.legendFolded") {
        didSet { LocalPrefs.shared.set(legendFolded, forKey: "chart.legendFolded") }
    }
    var toolRailCollapsed = LocalPrefs.shared.bool("draw.railCollapsed") {
        didSet { LocalPrefs.shared.set(toolRailCollapsed, forKey: "draw.railCollapsed") }
    }
    /// The section the Settings window shows (Mac tabs, iPhone list); the last one is remembered on this device.
    var settingsSection = SettingsSection(rawValue: LocalPrefs.shared.string("settings.section")) ?? SettingsSection(rawValue: Defaults.settingsSection)! {
        didSet { LocalPrefs.shared.set(settingsSection.rawValue, forKey: "settings.section") }
    }
    var showFuturesNames = LocalPrefs.shared.bool("watchlist.futuresNames") {
        didSet { LocalPrefs.shared.set(showFuturesNames, forKey: "watchlist.futuresNames") }
    }
    /// The event card open on the live chart ("dividend 2026-11-12"; get_state's event_card).
    @ObservationIgnored var eventCardShown: String?
    /// The live chart's answer to the last show_event_card: ["shown": what it opened] or ["missing": why nothing].
    @ObservationIgnored var eventCardReply: [String: String]?
    var movingAverages: [MovingAverage] = [] { willSet { noteUserChange() } didSet { save() } }
    /// The Volume indicator is on the live chart (saved in settings.json as `"volume": false` when removed).
    var volumeOn: Bool = Defaults.volume { willSet { if newValue != volumeOn { noteUserChange() } } didSet { if oldValue != volumeOn { scheduleUISave() } } }

    /// The same average twice (an earlier sync merged two devices' default sets) is kept once.
    /// The list without averages equal to an earlier one but for the id (ui_state.rs `deduped_averages`).
    nonisolated static func dedupedAverages(_ list: [MovingAverage]) -> [MovingAverage] {
        guard let t = RustCore.encoded(list), let keep = RustCore.call("uiDedupe", ["averages": t])?["keep"] as? [Int] else { return list }
        return keep.filter { $0 < list.count }.map { list[$0] }
    }
    var provider: ProviderKind = .yahoo { didSet { if loaded { save(); Task { await reloadAll() } } } }

    /// Latest quotes. Not observed as a whole: each symbol's row observes only its own `QuoteCell`, so a tick on
    /// BTC redraws one row instead of re-laying out the whole watchlist (that cost 10–17% CPU while streaming).
    @ObservationIgnored var quotes: [String: Quote] = [:] {
        didSet {
            for (k, v) in quotes where oldValue[k] != v {   // (also observed by the grid's background charts)
                let c = cell(k)
                if let old = oldValue[k]?.price, old != v.price { c.tick(up: v.price > old) }
                c.quote = v
            }
        }
    }
    @ObservationIgnored private var quoteCells: [String: QuoteCell] = [:]
    func cell(_ symbol: String) -> QuoteCell {
        if let c = quoteCells[symbol] { return c }
        let c = QuoteCell(); c.symbol = symbol; c.quote = quotes[symbol]; quoteCells[symbol] = c
        return c
    }
    /// Live crypto over websocket; REST polling only refreshes the daily-change baseline for those symbols.
    @ObservationIgnored private let cryptoStream = CryptoStream()
    @ObservationIgnored private var cryptoBaselineAt = Date.distantPast
    /// The live chart's bars. Read through `bars`, they change for views only when their shape does (a load, a new
    /// candle); the newest bar's moves with each price (`setNewest`) go to `live` alone, which only the live chart
    /// reads, so a tick redraws the chart without re-rendering the views around it.
    var bars: [Bar] {
        get { _ = barsShape; return barStore }
        set { barStore = newValue; barsShape &+= 1; live.bars = newValue }
    }
    @ObservationIgnored private var barStore: [Bar] = []
    private var barsShape = 0
    let live = LiveBars()
    var events: [ChartEvent] = []
    var barsSymbol: String?
    /// The timeframe of `bars` (the chart keeps showing the previous one while a new timeframe loads).
    var barsInterval: Interval?
    /// The next earnings date known when the shown symbol opened (FirstPaint): the chart opens with room for it.
    var nextEarnings: Date?
    var error: String?
    /// The error came from a quote refresh, not the chart's bars: the next good refresh clears only such an error.
    @ObservationIgnored private var errorFromQuotes = false
    var loading = false
    /// When quotes last came (the Reload button's tooltip, ReloadButton: the only view that reads it).
    var lastUpdate: Date?

    @ObservationIgnored private var loaded = false
    // Undo / redo of the person's and agents' changes (AgentState.swift): the steps and their snapshots are the core's
    // edit history; what it said last about undo and redo.
    @ObservationIgnored var undoState = (canUndo: false, canRedo: false)
    @ObservationIgnored var restoringUndo = false
    var undoVersion = 0
    var loadedForUndo: Bool { loaded && uiLoadedForUndo }
    @ObservationIgnored private var timer: Task<Void, Never>?
    /// The refresh loop's current sleep (cancelled to wake it: `wakeRefresh`).
    @ObservationIgnored private var refreshSleep: Task<Void, Never>?
    /// Whether a chart can be seen (Platform.chartsShowing), as last checked; nothing is fetched or streamed while not.
    @ObservationIgnored private(set) var chartsShowing = true
    @ObservationIgnored private var lastActive = true
    @ObservationIgnored private var lastFullBarLoad = Date.distantPast

    var currentList: Watchlist? { watchlists.first { $0.id == selectedListID } ?? watchlists.first }

    init() {
        watchlists = LocalWatchlists.defaults
        selectedListID = watchlists[0].id
        selectedSymbol = Defaults.symbol
        interval = Defaults.interval
        movingAverages = Defaults.movingAverages
        // Earlier versions kept these in the app's preferences; settings.json (read below) wins when present.
        if let data = Platform.defaults.data(forKey: "settings.v3"),
           let s = try? JSONDecoder().decode(Settings.self, from: data) {
            watchlists = s.watchlists
            selectedListID = s.selectedListID
            selectedSymbol = s.selectedSymbol
            interval = s.interval
            movingAverages = s.movingAverages
            provider = s.provider
        }
        // Watchlists come from the local config file when present (they never live in the source tree).
        if let local = LocalWatchlists.load() {
            watchlists = local.lists
            if let id = local.selected, local.lists.contains(where: { $0.id == id }) { selectedListID = id }
        }
        syncPortfoliosList()
        loadUIState()
        loadLayouts()
        loadGrid()
        NotificationCenter.default.addObserver(forName: Platform.willTerminate, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.terminating = true; self?.saveGridNow(); self?.saveUIStateNow() }
        }
        // Debug hooks for window captures of a separate test copy: pick symbol / list / timeframe.
        let env = ProcessInfo.processInfo.environment
        if let v = env["CHARTIZER_SYMBOL"] { selectedSymbol = v }
        if let v = env["CHARTIZER_LIST"], let l = watchlists.first(where: { $0.name == v }) { selectedListID = l.id }
        if let v = env["CHARTIZER_INTERVAL"], let i = Interval(rawValue: v) { interval = i }
        // CHARTIZER_SEARCH=text opens symbol search with that query.
        if let q = env["CHARTIZER_SEARCH"] {
            Task { @MainActor [weak self] in try? await Task.sleep(for: .seconds(2)); self?.searchText = q; self?.showSearch = true }
        }
        // CHARTIZER_DO=a,b,c sets up states a tap would reach (Simulator checks without touch input):
        // lists (sample Futures / Crypto / Macro lists), collapse:SECTION, type:<chart type>, log, pct, invert, noauto,
        // zoom:<bars>, layout:<name>, strategy:<preset>, undo (a change so undo shows; runs after load), redo (a change
        // undone, so redo shows), reset (Reset to defaults), magnet (magnet mode on), tool:<drawing tool prefix>,
        // cell:<k> (grid cell k live), tf:<interval> (the live chart's timeframe: its own in a grid), sync (sync on and
        // one pass, CHARTIZER_SYNC_DIR). Applied 3 s after launch, in order.
        if let actions = env["CHARTIZER_DO"]?.split(separator: ",").map(String.init) {
            Task { @MainActor [weak self] in
                try? await Task.sleep(for: .seconds(3))
                guard let self else { return }
                // Select the list first so collapse acts on its sections.
                @MainActor func pickList() { if let v = env["CHARTIZER_LIST"], let l = self.watchlists.first(where: { $0.name == v }) { self.selectedListID = l.id } }
                for act in actions {
                    let parts = act.split(separator: ":", maxSplits: 1).map(String.init)
                    let arg = parts.count > 1 ? parts[1] : ""
                    switch parts[0] {
                    case "lists":
                        for (n, syms) in [("Futures", ["###ENERGY", "CL1!", "NG1!", "###METALS", "GC1!", "SI1!", "###EQUITY", "ES1!", "NQ1!"]),
                                          ("Crypto", ["COINBASE:BTCUSD", "COINBASE:ETHUSD", "COINBASE:SOLUSD", "HYPERLIQUID:HYPEUSD.P"]),
                                          ("Macro", ["US10Y", "US02Y", "DXY", "SPY/QQQ", "NAS100"])] where !self.watchlists.contains(where: { $0.name == n }) {
                            self.watchlists.append(Watchlist(name: n, symbols: syms))
                        }
                        pickList()
                    case "collapse": pickList(); if !self.isCollapsed(arg) { self.toggleCollapsed(arg) }
                    case "type": if let t = ChartType.allCases.first(where: { $0.rawValue.lowercased().hasPrefix(arg.lowercased()) }) { self.chartStyle.type = t }
                    case "log": self.logScale = true
                    case "pct": self.percentScale = true
                    case "invert": self.inverted = true
                    case "noauto": self.autoScale = false
                    case "zoom": if let z = Double(arg), let sym = self.selectedSymbol { self.zoomBars[sym] = z; self.priceScaleVersion += 1 }
                    case "undo": self.autoScale.toggle(); try? await Task.sleep(for: .seconds(1.2)); self.autoScale.toggle()
                    case "layout": self.saveLayoutAs(arg)
                    case "magnet": MagnetState.shared.mode = true
                    case "tool": self.activeTool = DrawingTool.allCases.first { $0.rawValue.lowercased().hasPrefix(arg.lowercased()) }
                    case "cell": if let k = Int(arg) { self.activate(window: Store.mainWindowID, cell: k) }
                    case "tf": if let i = Interval(rawValue: arg) { self.interval = i }
                    case "redo": self.autoScale.toggle(); try? await Task.sleep(for: .seconds(1.2)); self.undoUserChange()
                    case "reset": try? await Task.sleep(for: .seconds(1)); self.resetToDefaults()
                    case "sync": LocalPrefs.shared.set(true, forKey: "sync.enabled"); CloudSync.shared.syncNow()
                    case "strategy":
                        // After the options sheet loaded its chain (CHARTIZER_SHEET=options).
                        try? await Task.sleep(for: .seconds(2))
                        for _ in 0..<60 where self.options.chain == nil && self.options.spot <= 0 { try? await Task.sleep(for: .milliseconds(500)) }
                        if let p = StrategyPreset.allCases.first(where: { $0.rawValue.lowercased() == arg.replacingOccurrences(of: "_", with: " ").lowercased() }) { await self.applyPreset(p) }
                    default: break
                    }
                }
                pickList()
            }
        }
        // CHARTIZER_SYMBOL_SEQ=A,B,C switches symbol every 5s (captures of symbol switching).
        if let seq = env["CHARTIZER_SYMBOL_SEQ"]?.split(separator: ",").map(String.init), !seq.isEmpty {
            Task { @MainActor [weak self] in
                for s in seq { self?.selectedSymbol = s; try? await Task.sleep(for: .seconds(5)) }
            }
        }
        loaded = true
        save()
        cryptoStream.onTicks = { [weak self] ticks in self?.applyCryptoTicks(ticks) }
        // When the exchanges' market lists arrive (first run / daily), crypto symbols may move to another exchange.
        NotificationCenter.default.addObserver(forName: CryptoDirectory.changed, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.cryptoBaselineAt = .distantPast
                if let s = self.selectedSymbol, SymbolMap.cryptoProduct(s) != nil || IndexCFD.perpBacked(s) { await self.loadBars() }
                await self.refreshQuotes()
            }
        }
        // A broker connected, disconnected or reordered (Settings → Data sources): load prices again from the new order.
        NotificationCenter.default.addObserver(forName: BrokerHub.configChanged, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in await self?.reloadAll() }
        }
        startTimer()
        Task { await reloadAll() }
    }

    private func save() {
        guard loaded else { return }
        LocalWatchlists.save(watchlists, selected: selectedListID)
        scheduleUISave()
    }

    // MARK: Data

    var dataProvider: DataProvider {
        // Every symbol goes through the core's router: crypto venues, "AAPL/COST"-style expressions, and stocks,
        // ETFs and indices from connected brokers first (Settings → Data sources), Yahoo for the rest.
        RoutedProvider()
    }

    // MARK: Chart UI state used by App/ChartView (missing from the v2 Store.swift)
    var searchText = ""
    var showSearch = false
    /// AI control (Control.swift): the "Changed by AI agent" toast and panel open requests (undo: AgentState.swift).
    var agentToast: AgentToast?
    var panelRequest: PanelRequest?
    var searchForCompare = false
    var activeTool: DrawingTool?
    var locked = false { didSet { scheduleUISave() } }
    var logScale = false { didSet { scheduleUISave() } }
    var percentScale = false { didSet { scheduleUISave(); percentFromCompare = false } }
    /// True while % scale is on only because a compare turned it on.
    @ObservationIgnored var percentFromCompare = false
    var inverted = false { didSet { scheduleUISave() } }
    var autoScale = true { willSet { if newValue != autoScale { noteUserChange() } } didSet { scheduleUISave() } }
    /// Extended trading hours (pre/post-market) on intraday stock charts.
    var extendedHours: Bool = LocalPrefs.shared.bool("chart.eth") {
        didSet {
            guard oldValue != extendedHours else { return }
            LocalPrefs.shared.set(extendedHours, forKey: "chart.eth")
            if interval.isIntraday { Task { await loadBars() } }
        }
    }
    /// Starred timeframes shown in the top bar, saved in prefs.json "tf.favorites".
    var favoriteIntervals: [Interval] = {
        LocalPrefs.shared.strings("tf.favorites").compactMap(Interval.init(rawValue:))
    }()
    func toggleFavorite(_ iv: Interval) {
        var set = Set(favoriteIntervals)
        if set.contains(iv) { set.remove(iv) } else { set.insert(iv) }
        favoriteIntervals = Interval.ordered(Array(set))
        LocalPrefs.shared.set(favoriteIntervals.map(\.rawValue), forKey: "tf.favorites")
    }
    /// Timeframes the person added to the picker (Timeframes.swift), saved in prefs.json "tf.custom".
    var customIntervals: [Interval] = Interval.ordered(LocalPrefs.shared.strings("tf.custom").compactMap(Interval.init(rawValue:)).filter(\.isCustom)) {
        didSet { if oldValue != customIntervals { LocalPrefs.shared.set(customIntervals.isEmpty ? nil : customIntervals.map(\.rawValue), forKey: "tf.custom") } }
    }
    /// The picker groups folded shut ("Minutes", "Hours" …), saved in prefs.json "tf.collapsed".
    var collapsedTimeframeGroups: Set<String> = Set(LocalPrefs.shared.strings("tf.collapsed")) {
        didSet {
            if oldValue != collapsedTimeframeGroups {
                LocalPrefs.shared.set(collapsedTimeframeGroups.isEmpty ? nil : Array(collapsedTimeframeGroups).sorted(), forKey: "tf.collapsed")
            }
        }
    }
    var drawings: [String: [Drawing]] = [:] { willSet { noteUserChange() } didSet { scheduleUISave() } }   // by symbol
    /// Saved layouts (layouts.json) and which one is in use.
    var layouts: [ChartLayout] = []
    var currentLayoutID: UUID = ChartLayout.defaultID
    var layoutIncludesSymbol = false
    /// Chart type and candle colors.
    @ObservationIgnored private var suspectTicks: [String: [Double]] = [:]
    @ObservationIgnored private var lastHealReload = Date.distantPast
    var chartStyle: ChartStyle = Defaults.chartStyle { willSet { noteUserChange() } didSet { scheduleUISave() } }
    /// The chart theme showing now (Theme.swift): the light or the dark one, by `appearance`. Set through
    /// `pickTheme`, `appearance`, `lightTheme` and `darkTheme`.
    private(set) var chartTheme: String = Defaults.chartTheme {
        didSet { ThemeState.shared.id = chartTheme; if oldValue != chartTheme { scheduleUISave() } }
    }
    /// Match system, always light or always dark; synced.
    var appearance: AppearanceMode = Defaults.appearance {
        willSet { if newValue != appearance { noteUserChange() } }
        didSet {
            ThemeState.shared.followsSystem = appearance == .system
            if appearance == .system { ThemeState.shared.systemDark = SystemAppearance.isDark }
            updateTheme(); if oldValue != appearance { scheduleUISave() }
        }
    }
    /// The theme for light mode and the one for dark mode; synced.
    var lightTheme: String = Defaults.lightTheme {
        willSet { if newValue != lightTheme { noteUserChange() } }
        didSet { updateTheme(); if oldValue != lightTheme { scheduleUISave() } }
    }
    var darkTheme: String = Defaults.darkTheme {
        willSet { if newValue != darkTheme { noteUserChange() } }
        didSet { updateTheme(); if oldValue != darkTheme { scheduleUISave() } }
    }
    /// Light or dark now: the system's under Match system.
    var showsDark: Bool {
        switch appearance {
        case .system: ThemeState.shared.systemDark
        case .light: false
        case .dark: true
        }
    }
    private func updateTheme() {
        let id = showsDark ? darkTheme : lightTheme
        if chartTheme != id { chartTheme = id }
    }
    /// A custom theme was deleted (here, by sync or undo): its variants fall back to Paper's.
    func dropMissingCustomThemes() {
        if ChartTheme.named(lightTheme) == nil { lightTheme = ChartTheme.paper.id }
        if ChartTheme.named(darkTheme) == nil { darkTheme = ChartTheme.paperDark.id }
    }
    /// New custom theme from a family (default: the current one), picked at once: its id.
    @discardableResult func createCustomTheme(name: String = CustomTheme.word("defaultName"), from base: String? = nil) -> String? {
        let t = CustomThemes.shared.create(name: name, from: base ?? ChartTheme.family(chartTheme)?.id ?? "paper")
        if let t { pickFamily(t.id) }
        return t?.id
    }
    func duplicateCustomTheme(_ id: String) -> String? {
        let t = CustomThemes.shared.duplicate(id)
        if let t { pickFamily(t.id) }
        return t?.id
    }
    func deleteCustomTheme(_ id: String) {
        CustomThemes.shared.delete(id)
        dropMissingCustomThemes()
    }
    /// A theme family: its light and its dark variant.
    func pickFamily(_ id: String) {
        guard let f = ChartTheme.family(id) else { return }
        lightTheme = f.light.id; darkTheme = f.dark.id
    }
    /// A theme picked from the list becomes the light or the dark theme, by its kind. Under Always light / dark, a
    /// theme of the other kind switches to that mode, so the pick shows.
    func pickTheme(_ id: String) {
        guard let t = ChartTheme.named(id) else { return }
        if t.dark { darkTheme = t.id } else { lightTheme = t.id }
        if appearance == .light, t.dark { appearance = .dark }
        if appearance == .dark, !t.dark { appearance = .light }
    }
    /// The system switched between light and dark.
    func systemAppearanceChanged(_ dark: Bool) {
        guard ThemeState.shared.systemDark != dark else { return }
        ThemeState.shared.systemDark = dark
        updateTheme()
    }
    /// Light and dark themes from settings.json, or from the single theme saved before there were two.
    private func applyAppearance(_ u: UIState) {
        let r = Self.resolvedAppearance(u, families: LocalPrefs.shared.bool("themes.families"))
        if !LocalPrefs.shared.bool("themes.families") { LocalPrefs.shared.set(true, forKey: "themes.families") }
        if lightTheme != r.light { lightTheme = r.light }
        if darkTheme != r.dark { darkTheme = r.dark }
        if appearance != r.mode { appearance = r.mode }
        updateTheme()
    }
    /// The light and dark themes and the mode a settings.json gives; `families`: prefs "themes.families" is set.
    /// ui_state.rs `resolved_appearance`; the old single theme's family is looked up here (custom themes included).
    static func resolvedAppearance(_ u: UIState, families: Bool) -> (light: String, dark: String, mode: AppearanceMode) {
        // Before light and dark themes there was one: both variants of its family.
        let old = u.theme.flatMap(ChartTheme.family)
        var req: [String: Any] = ["families": families]
        req["lightTheme"] = u.lightTheme; req["darkTheme"] = u.darkTheme; req["appearance"] = u.appearance?.rawValue
        req["oldLight"] = old?.light.id; req["oldDark"] = old?.dark.id
        let r = RustCore.call("uiAppearance", req)
        let l = r?["light"] as? String ?? Defaults.lightTheme
        let d = r?["dark"] as? String ?? Defaults.darkTheme
        let m = (r?["mode"] as? String).flatMap(AppearanceMode.init(rawValue:)) ?? Defaults.appearance
        return (l, d, m)
    }
    /// Back to the theme's colors: candle colors, moving averages and indicators lose the colors picked by hand.
    func resetColorsToTheme() {
        let d = ChartStyle()
        chartStyle.upBody = d.upBody; chartStyle.downBody = d.downBody; chartStyle.upBorder = d.upBorder
        chartStyle.downBorder = d.downBorder; chartStyle.upWick = d.upWick; chartStyle.downWick = d.downWick
        chartStyle.lineColor = d.lineColor; chartStyle.upColor = d.upColor; chartStyle.downColor = d.downColor
        for i in movingAverages.indices { movingAverages[i].colorHex = Palette.movingAverages[i % Palette.movingAverages.count] }
        for i in studies.indices { studies[i].colorHex = studies[i].kind.defaultColor }
    }
    /// Indicators from the library (Bollinger Bands, RSI, MACD…), in the order added.
    var studies: [Study] = [] { willSet { noteUserChange() } didSet { scheduleUISave() } }

    /// Chart zoom as the number of bars across the chart, anchored to the latest bar: per chart and timeframe
    /// ("<chart id>|<timeframe>"), plus the last zoom used on each timeframe ("*|<timeframe>") for charts that
    /// have none of their own yet. Saved in settings.json; none means the shipped default.
    var zoomBars: [String: Double] = [:] { didSet { scheduleUISave() } }
    /// Bumped when the price scale is set from outside (agent, undo), so the live chart drops its dragged range.
    var priceScaleVersion = 0
    func zoom(_ cell: UUID, _ iv: Interval) -> Double? { zoomBars["\(cell)|\(iv.rawValue)"] ?? zoomBars["*|\(iv.rawValue)"] }
    /// Zoom as candle width in points per bar ("<chart id>|w"), the same on every timeframe, plus the last width
    /// used ("*|w") for charts that have none of their own yet. The per-timeframe bar counts above are older saves,
    /// used once and then replaced by a width.
    /// Fixed price scale (auto off) as stretch and shift, per chart ("<chart id>|ps", "|pc").
    func priceScale(_ cell: UUID) -> PriceScale? {
        zoomBars["\(cell)|ps"].map { PriceScale(stretch: $0, shift: zoomBars["\(cell)|pc"] ?? 0) }
    }
    func setPriceScale(_ p: PriceScale?, cell: UUID) {
        let v = Self.clampedPriceScale(p)
        guard zoomBars["\(cell)|ps"] != v.stretch || zoomBars["\(cell)|pc"] != v.shift else { return }
        noteUserChange()
        zoomBars["\(cell)|ps"] = v.stretch
        zoomBars["\(cell)|pc"] = v.shift == 0 ? nil : v.shift
    }
    /// A fixed price scale as saved: stretch 0.05–20 and shift ±20, to three decimals.
    /// ui_state.rs `price_scale` (the doubles cross as bit patterns, so NaN and infinities do too).
    nonisolated static func clampedPriceScale(_ p: PriceScale?) -> (stretch: Double?, shift: Double?) {
        guard let p, let r = RustCore.call("uiPriceScale", ["stretch": p.stretch.bitPattern, "shift": p.shift.bitPattern]),
              let s = (r["stretch"] as? NSNumber)?.uint64Value, let c = (r["shift"] as? NSNumber)?.uint64Value else { return (nil, nil) }
        return (Double(bitPattern: s), Double(bitPattern: c))
    }
    func zoomWidth(_ cell: UUID) -> Double? { zoomBars["\(cell)|w"] ?? zoomBars["*|w"] }
    func setZoomWidth(_ w: Double, cell: UUID) {
        guard let v = RustCore.call("uiZoomWidth", ["width": w])?["width"] as? Double else { return }
        guard zoomBars["\(cell)|w"] != v || zoomBars["*|w"] != v else { return }
        zoomBars["\(cell)|w"] = v
        zoomBars["*|w"] = v
    }
    /// The active chart of the live window, which the top bar and agents act on.
    var activeCellID: UUID? {
        guard let w = windowIndex(liveWindow) else { return nil }
        let st = chartWindows[w]
        return st.cellIDs.indices.contains(st.active) ? st.cellIDs[st.active] : nil
    }
    func addStudy(_ k: StudyKind) { studies.append(newStudy(k)) }

    /// A VWAP that starts at this bar.
    func addAnchoredVWAP(at t: Date) {
        var st = newStudy(.vwap)
        st.vw?.anchor = VWAPAnchor.date(t).raw
        studies.append(st)
    }

    /// A new indicator; a second VWAP (or more) takes the next color of the theme's series palette.
    func newStudy(_ k: StudyKind) -> Study {
        // The person's saved default for this indicator, if they saved one ("Save as My Default").
        if var t = IndicatorDefaults.template(k) { t.id = UUID(); return t.validated }
        var st = Study(k)
        if k == .vwap {
            let used = Set(studies.filter { $0.kind == .vwap }.map { $0.colorHex.uppercased() })
            let order = [Palette.magenta, Palette.blue, Palette.orange, Palette.teal, Palette.purple, Palette.green, Palette.pink, Palette.brown]
            st.colorHex = order.first { !used.contains($0.uppercased()) } ?? Palette.magenta
        }
        return st
    }
    /// Moves a pane indicator above (-1) or below (+1) the neighbouring pane.
    /// The pane stack top to bottom: indicator ids, with nil for the price chart.
    static func paneStack(_ studies: [Study]) -> [UUID?] {
        let panes = studies.filter { !$0.kind.overlay }
        return panes.filter { $0.abovePrice == true }.map(\.id) + [nil] + panes.filter { $0.abovePrice != true }.map(\.id)
    }
    /// Move a pane (an indicator id, or nil for the price chart) up (-1) or down (+1) in the stack.
    func movePane(_ id: UUID?, by d: Int) {
        var stack = Self.paneStack(studies)
        guard let k = stack.firstIndex(of: id), stack.indices.contains(k + d) else { return }
        stack.swapAt(k, k + d)
        setPaneStack(stack)
    }
    /// Put the panes in this order (nil = the price chart); overlays keep their places.
    func setPaneStack(_ stack: [UUID?]) {
        let price = stack.firstIndex(of: nil) ?? 0
        var byID = Dictionary(uniqueKeysWithValues: studies.map { ($0.id, $0) })
        for (k, id) in stack.enumerated() { if let id { byID[id]?.abovePrice = k < price ? true : nil } }
        let ordered = stack.compactMap { $0 }.compactMap { byID[$0] }
        var it = ordered.makeIterator()
        let new = studies.map { $0.kind.overlay ? $0 : (it.next() ?? $0) }
        if new != studies { studies = new }
    }
    func setPaneHeight(_ id: UUID, _ h: Double) {
        if let i = studies.firstIndex(where: { $0.id == id }) { studies[i].paneHeight = h }
    }
    func removeStudy(_ id: UUID) { studies.removeAll { $0.id == id }; hiddenSeries.remove("st:\(id)") }

    /// The built-in indicators ("ma": the moving-average set, "volume"), on the chart or not; added and removed like
    /// any indicator (session.rs `set_builtin`): the averages come back as your saved set, else the shipped one, and
    /// removing one forgets that it was hidden.
    func hasBuiltin(_ key: String) -> Bool { key == "ma" ? !movingAverages.isEmpty : key == "events" ? showEvents : volumeOn }
    func addBuiltin(_ key: String) {
        guard !hasBuiltin(key) else { return }
        if key == "ma" {
            let set = IndicatorDefaults.startingAverages
            movingAverages = set.isEmpty ? Defaults.averageSet : set
        } else if key == "events" { showEvents = true } else { volumeOn = true }
    }
    func removeBuiltin(_ key: String) {
        guard hasBuiltin(key) else { return }
        if key == "events" { showEvents = false; return }
        let keys = key == "ma" ? ["ma"] + movingAverages.map { "ma:\($0.id)" } : [key]
        if key == "ma" { movingAverages = [] } else { volumeOn = false }
        if keys.contains(where: hiddenSeries.contains) {
            hiddenSeries.subtract(keys)
            LocalPrefs.shared.set(Array(hiddenSeries), forKey: "chart.hidden")
        }
    }
    var compareSymbols: [String] = [] {
        willSet { noteUserChange() }
        didSet {
            guard oldValue != compareSymbols else { return }
            scheduleUISave()
            // Back to the $ axis once the last compare is removed (comparing switched it to %).
            // Only undoes the switch the compare made: if the user had chosen %, it stays.
            if compareSymbols.isEmpty, !oldValue.isEmpty, percentFromCompare { percentScale = false }
            Task { await loadCompares() }
        }
    }
    var compareBars: [String: [Bar]] = [:]

    func addCompare(_ raw: String) {
        let s = raw.trimmingCharacters(in: .whitespaces).uppercased().replacingOccurrences(of: " ", with: "")
        guard !s.isEmpty, s != selectedSymbol, !compareSymbols.contains(s) else { return }
        compareSymbols.append(s)
        if !percentScale { percentScale = true; percentFromCompare = true }   // comparing switches to % scale
    }

    func loadCompares() async {
        let syms = compareSymbols, iv = interval, dp = dataProvider
        var out: [String: [Bar]] = [:]
        for s in syms { out[s] = (try? await BarCache.shared.bars(s, iv, maxAge: 15, provider: dp)) ?? [] }
        guard syms == compareSymbols, iv == interval else { return }
        compareBars = out
    }

    func addDrawing(_ d: Drawing) {
        guard let s = selectedSymbol else { return }
        drawings[s, default: []].append(d)
    }

    func updateDrawing(_ d: Drawing) {
        guard let s = selectedSymbol, let i = drawings[s]?.firstIndex(where: { $0.id == d.id }) else { return }
        drawings[s]![i] = d
    }

    func removeDrawing(_ id: UUID) {
        guard let s = selectedSymbol else { return }
        drawings[s]?.removeAll { $0.id == id }
    }

    func reloadAll() async {
        BarCache.shared.trustedFrom = Date()
        async let prices = refreshQuotes()
        await loadBars()
        _ = await prices
    }

    /// The symbol to name around the chart: while another loads, still the one the chart shows, so they change together.
    var topSymbol: String? { loading ? barsSymbol ?? selectedSymbol : selectedSymbol }

    func loadBars() async {
        guard let sym = selectedSymbol else { if !bars.isEmpty { bars = [] }; return }
        let iv = interval, dp = dataProvider
        let newSymbol = sym != barsSymbol
        let newView = newSymbol || iv != barsInterval || bars.isEmpty
        // The spinner is for a chart without bars yet; a refresh of the same chart changes nothing on screen.
        if newView, !loading { loading = true }
        defer { if loading { loading = false } }
        // A new symbol or timeframe paints once, from the final data (FirstPaint): the previous chart stays up while
        // the bars load, and the live price, when it comes soon after them, goes in the same paint. The events and the
        // next earnings date don't move the view: known ones are in it, the others follow.
        let evTask: Task<[ChartEvent]?, Never>? = newSymbol ? Task { try? await dp.events(symbol: sym) } : nil
        let quoteTask: Task<Quote?, Never>? = newView && quotes[sym] == nil ? Task { (try? await dp.quotes(symbols: [sym]))?[sym] } : nil
        // Bars slower than holdLimit: an older copy in memory (another chart's, or this one's) shows meanwhile.
        let early: Task<Void, Never>? = newView ? Task { [weak self] in
            try? await Task.sleep(for: FirstPaint.holdLimit)
            guard !Task.isCancelled, let cached = BarCache.shared.peek(sym, iv) else { return }
            let known = await FinancialsProvider.shared.knownNextEarnings(sym)
            guard !Task.isCancelled, let self, sym == self.selectedSymbol, iv == self.interval,
                  sym != self.barsSymbol || iv != self.barsInterval else { return }
            self.show(cached, sym, iv, nextEarnings: known, events: newSymbol ? BarCache.shared.knownEvents(sym) ?? [] : nil)
        } : nil
        do {
            let b = try await BarCache.shared.bars(sym, iv, maxAge: 15, provider: dp)
            early?.cancel()
            guard sym == selectedSymbol, iv == interval else { return }   // user moved on
            var ne = nextEarnings
            var ev: [ChartEvent]? = nil
            if sym != barsSymbol || iv != barsInterval {
                let by = ContinuousClock.now + FirstPaint.extrasLimit
                if let quoteTask, let q = await FirstPaint.value(of: quoteTask, by: by), acceptPrice(sym, q.price) { quotes[sym] = q }
                ne = await FinancialsProvider.shared.knownNextEarnings(sym)
                if newSymbol { ev = BarCache.shared.knownEvents(sym) }
                guard sym == selectedSymbol, iv == interval else { return }
            }
            show(b, sym, iv, nextEarnings: ne, events: ev ?? (newSymbol ? [] : nil))
            // Debug: CHARTIZER_DRAW_RANGES=n draws n overlapping date & price ranges on the latest bars (label placement).
            if let n = ProcessInfo.processInfo.environment["CHARTIZER_DRAW_RANGES"].flatMap(Int.init), drawings[sym]?.isEmpty ?? true, b.count > 60 {
                for k in 0..<n {
                    let i0 = b.count - 50 + k * 4, i1 = min(b.count - 1, i0 + 30)
                    addDrawing(Drawing(tool: .priceRange, a: ChartPoint(time: b[i0].time, price: b[i0].close * (1 - 0.01 * Double(k))),
                                       b: ChartPoint(time: b[i1].time, price: b[i1].close * (1.05 + 0.005 * Double(k)))))
                }
            }
            // Events that weren't back in time come with their markers when they are (they don't move the view).
            if let evTask {
                Task { [weak self] in
                    guard let e = await evTask.value else { return }
                    BarCache.shared.note(events: e, sym)
                    if let self, sym == self.barsSymbol, self.events != e { self.events = e }
                }
            }
            error = nil
            errorFromQuotes = false
            lastFullBarLoad = Date()
            if !compareSymbols.isEmpty { Task { await loadCompares() } }
        } catch {
            early?.cancel()
            guard sym == selectedSymbol, iv == interval else { return }   // user moved on: not this chart's error
            // The last symbol's bars don't stay up under the new one's name.
            if newSymbol { show([], sym, iv, nextEarnings: nil, events: []) }
            self.error = error.localizedDescription
            errorFromQuotes = false
        }
    }

    /// Puts a symbol's bars on the chart, the live price merged into the newest (one rule: patchLastBar's), in one
    /// change so the chart draws them once.
    private func show(_ b: [Bar], _ sym: String, _ iv: Interval, nextEarnings ne: Date?, events ev: [ChartEvent]?) {
        let p = livePatched(b, sym, iv)
        // A refresh that brought nothing new changes nothing (no redraw).
        if p != barStore || sym != barsSymbol || iv != barsInterval { bars = p }
        if barsSymbol != sym { barsSymbol = sym }
        if barsInterval != iv { barsInterval = iv }
        if nextEarnings != ne { nextEarnings = ne }
        if let ev, ev != events { events = ev }
    }

    /// Moves the newest bar (each price): to `live` only, the views around the chart don't change.
    private func setNewest(_ b: Bar) {
        guard !barStore.isEmpty, live.moveNewest(b) else { return }
        barStore[barStore.count - 1] = b
    }

    /// The bars with the live price on them (RustCore.liveStep, the core's rule): the newest bar moved while its
    /// period runs, the next bar started when the price is from a later one, nothing for a price older than the bars.
    private func livePatched(_ b: [Bar], _ sym: String, _ iv: Interval) -> [Bar] {
        guard let q = quotes[sym], let last = b.last else { return b }
        switch RustCore.liveStep(last: last, symbol: sym, interval: iv, quote: q, eth: extendedHours) {
        case .none: return b
        case .move(let n): var out = b; out[out.count - 1] = n; return out
        case .add(let n): return b + [n]
        }
    }

    /// Fetches the quotes of the shown list, the charts and their compares (streamed crypto pairs only for their daily
    /// baseline). `paced`: only those the core's pace says are due (pace.rs: as often as before while a symbol's market
    /// is open, at its next session while closed); returns the seconds until the next is due.
    @discardableResult func refreshQuotes(paced: Bool = false) async -> Double {
        var syms = openListSymbols
        if let s = selectedSymbol, !syms.contains(s) { syms.append(s) }
        for s in gridSymbols.sorted() where !syms.contains(s) && Expr.parse(s) == nil { syms.append(s) }
        updateCryptoSubscriptions()
        // Streamed crypto pairs don't need polling, except every 5 min to refresh the 00:00 UTC baseline.
        let refreshBaseline = Date().timeIntervalSince(cryptoBaselineAt) > 300
        if refreshBaseline { cryptoBaselineAt = Date() } else {
            syms.removeAll { s in
                guard let p = CryptoDirectory.shared.resolveLive(s), let t = cryptoStream.lastTickAt[p.key] else { return false }
                return Date().timeIntervalSince(t) < 60 && quotes[s] != nil
            }
        }
        var next = Double.infinity
        if paced {
            // The charts' symbols come round faster than the rows (the core's cadence, pace.rs).
            var charts = Array(gridSymbols)
            if let s = selectedSymbol { charts.append(s) }
            (syms, next) = RustCore.paceDue(syms, charts: charts, active: Platform.appActive)
            if cryptoStream.streaming { next = min(next, 300 - Date().timeIntervalSince(cryptoBaselineAt)) }
        }
        guard !syms.isEmpty else { return next }
        do {
            let q = try await dataProvider.quotes(symbols: syms).filter { acceptPrice($0.key, $0.value.price) }
            if q.contains(where: { quotes[$0.key] != $0.value }) { quotes.merge(q) { _, new in new } }
            lastUpdate = Date()
            patchLastBar()
            // Only an error the quotes set: a chart whose bars failed keeps saying why ("Couldn't load data").
            if errorFromQuotes { error = nil; errorFromQuotes = false }
        } catch {
            if self.error == nil || errorFromQuotes {
                if self.error != error.localizedDescription { self.error = error.localizedDescription }
                errorFromQuotes = true
            }
        }
        return next
    }

    /// The shown list's rows outside collapsed sections: only these are quoted and streamed (a collapsed section
    /// fetches when it is expanded).
    var openListSymbols: [String] {
        shownRows.filter { $0.section == nil }.map(\.symbol)
    }

    /// The shown list's rows with collapsed sections' tickers left out, the core's (watchlist.rs `shown_rows`); kept
    /// while the list and the collapsed sections stay the same.
    var shownRows: [ShownRow] {
        guard let l = currentList else { return [] }
        if let c = shownRowsCache, c.list == l.id, c.symbols == l.symbols, c.collapsed == collapsedSections { return c.rows }
        let r = RustCore.call("watchRows", ["symbols": l.symbols, "list": l.id.uuidString, "collapsed": Array(collapsedSections)])
        let rows: [ShownRow] = ((r?["rows"] as? [[String: Any]]) ?? []).map {
            ShownRow(index: $0["index"] as? Int ?? 0, symbol: $0["symbol"] as? String ?? "", section: $0["section"] as? String, collapsed: $0["collapsed"] as? Bool ?? false)
        }
        shownRowsCache = (l.id, l.symbols, collapsedSections, rows)
        return rows
    }
    struct ShownRow { let index: Int; let symbol: String; let section: String?; let collapsed: Bool }
    @ObservationIgnored private var shownRowsCache: (list: UUID, symbols: [String], collapsed: Set<String>, rows: [ShownRow])?

    /// The crypto pairs that show: the shown list's open rows, the charts and their compares (not every pair of
    /// every watchlist).
    func updateCryptoSubscriptions() {
        guard chartsShowing else { cryptoStream.setPairs([]); return }
        var all = Set(openListSymbols).union(gridSymbols)
        if let s = selectedSymbol { all.insert(s) }
        all.formUnion(compareSymbols)
        cryptoStream.setPairs(Set(all.compactMap { CryptoDirectory.shared.resolveLive($0) }))
    }

    /// Websocket ticks (coalesced, ≤4/s): update quotes and the chart's last candle, rolling to a new candle
    /// when a tick falls past the current one's end.
    private func applyCryptoTicks(_ ticks: [String: CryptoStream.Tick]) {
        let symbols = Set(openListSymbols + [selectedSymbol].compactMap { $0 } + compareSymbols).union(gridSymbols)
        for s in symbols {
            guard let p = CryptoDirectory.shared.resolveLive(s), let t = ticks[p.key], acceptPrice(s, t.price) else { continue }
            let prev = quotes[s]?.previousClose ?? t.price
            let nq = Quote(price: t.price, previousClose: prev)
            if quotes[s] != nq { quotes[s] = nq }
            guard s == selectedSymbol, s == barsSymbol, barsInterval == interval, Expr.parse(s) == nil, let last = bars.last else { continue }
            let trade = Quote(price: t.price, previousClose: prev, time: t.time.timeIntervalSince1970)
            switch RustCore.liveStep(last: last, symbol: s, interval: interval, quote: trade, eth: extendedHours, volume: t.size) {
            case .none: break
            case .move(let n): setNewest(n)
            case .add(let n): bars.append(n)
            }
        }
    }

    /// Bad-tick guard for every live price (quotes and websocket trades): a price more than 20 % (crypto) or 12 %
    /// (everything else) away from the chart's last close, or the last accepted price, is held back until three in a
    /// row agree with each other; the chart's bars are reloaded meanwhile, so a real move shows from the exchange's
    /// own candles. Rejections are logged (CHARTIZER_TICKLOG=1 or Console).
    func acceptPrice(_ s: String, _ p: Double) -> Bool {
        let ref = (s == barsSymbol ? bars.last?.close : nil) ?? quotes[s]?.price
        let crypto = CryptoDirectory.shared.resolve(s) != nil || SymbolMap.cryptoProduct(s) != nil
        // The rule is chartizer-data's (stream.rs tick_guard); the held-back prices and the reload stay here.
        guard let g = RustCore.tickGuard(p, reference: ref, crypto: crypto, held: suspectTicks[s] ?? []) else { return p.isFinite && p > 0 }
        suspectTicks[s] = g.held.isEmpty ? nil : g.held
        if g.outOfLine {
            FileHandle.standardError.write("[ticks] \(s): held back \(p) (reference \(ref ?? 0), \(g.ok ? 3 : g.held.count) in a row)\n".data(using: .utf8)!)
            if s == barsSymbol, Date().timeIntervalSince(lastHealReload) > 60 {
                lastHealReload = Date()
                Task { await loadBars() }
            }
        }
        return g.ok
    }

    /// Moves the newest bar with the latest quote, or starts the next one, so the chart ticks between full reloads
    /// (the core's rule, live.rs, through RustCore.liveStep).
    private func patchLastBar() {
        guard let sym = barsSymbol, sym == selectedSymbol, let iv = barsInterval, let q = quotes[sym], let last = barStore.last else { return }
        switch RustCore.liveStep(last: last, symbol: sym, interval: iv, quote: q, eth: extendedHours) {
        case .none: break
        case .move(let n): setNewest(n)
        case .add(let n): bars.append(n)
        }
    }

    /// The refresh loop: it sleeps until the next quote is due (the core's pace), the intraday chart's next minute
    /// while its market is open, or a change wakes it (`wakeRefresh`: the symbols, the app's focus, a window shown or
    /// hidden). While no chart can be seen it fetches and streams nothing.
    private func startTimer() {
        for n in Platform.showingChanged {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.showingChanged() }
            }
        }
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            while !Task.isCancelled {
                guard let self else { return }
                let wait = await self.refreshTick()
                let t = Task<Void, Never> { try? await Task.sleep(for: .seconds(wait)) }
                self.refreshSleep = t
                await t.value
            }
        }
    }

    /// One pass of the refresh loop; returns the seconds until the next.
    private func refreshTick() async -> Double {
        guard chartsShowing else { return 3600 }
        updateCryptoSubscriptions()
        var next = await refreshQuotes(paced: true)
        refreshFeeds()
        if gridHasOtherCharts { next = min(next, 60) }
        // Intraday bars: a full refresh each minute so new candles appear, while the symbol's market is open.
        if let s = selectedSymbol, let due = RustCore.barsDue(s, interval, age: Date().timeIntervalSince(lastFullBarLoad)) {
            if due <= 0 { await loadBars(); next = min(next, 60) } else { next = min(next, due + 0.5) }
        }
        return min(max(next, 0.25), 3600)
    }

    /// Wakes the refresh loop for a pass now.
    func wakeRefresh() { refreshSleep?.cancel() }

    /// A window was shown, hidden, minimised or covered, or the app's focus changed.
    func showingChanged() {
        let now = Platform.chartsShowing, active = Platform.appActive
        guard now != chartsShowing || active != lastActive else { return }
        let back = now && !chartsShowing
        chartsShowing = now; lastActive = active
        if !now { cryptoStream.setPairs([]) }
        if back { cryptoBaselineAt = .distantPast }
        wakeRefresh()
    }

    // MARK: Watchlist editing

    func addSymbol(_ raw: String) {
        guard let s = applyListEdit(["op": "addSymbol", "raw": raw]) else { return }
        selectedSymbol = s
        Task { await refreshQuotes() }
    }

    func removeSymbol(_ s: String) { applyListEdit(["op": "remove", "symbol": s]) }

    // MARK: View state saved across launches (~/Library/Application Support/Chartizer/settings.json)

    struct UIState: Codable {
        var locked = false, logScale = false, percentScale = false, inverted = false, autoScale = true
        var compareSymbols: [String] = []
        var drawings: [String: [Drawing]] = [:]
        var watchlistWidth: Double?
        var studies: [Study]?
        var symbol: String?
        var interval: Interval?
        var movingAverages: [MovingAverage]?
        var provider: ProviderKind?
        var chartStyle: ChartStyle?
        /// The theme showing when saved (before light and dark themes, the only one).
        var theme: String?
        var appearance: AppearanceMode?
        var lightTheme: String?
        var darkTheme: String?
        var zoom: [String: Double]?
        /// The Volume indicator: nil (on) or false (removed); files from before it could be removed have none.
        var volume: Bool?
    }
    @ObservationIgnored private var uiLoaded = false
    var uiLoadedForUndo: Bool { uiLoaded }
    @ObservationIgnored private var uiSaveTask: Task<Void, Never>?

    static var settingsURL: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("settings.json") }

    private func loadUIState() {
        // Missing or unreadable file: keep the defaults.
        if let d = UserFile.read(Self.settingsURL), let u = Self.decodeUIState(d) {
            locked = u.locked; logScale = u.logScale; inverted = u.inverted; autoScale = u.autoScale
            drawings = u.drawings
            compareSymbols = u.compareSymbols
            percentScale = u.percentScale
            studies = u.studies ?? Defaults.studies
            volumeOn = u.volume ?? true
            if let v = u.symbol { selectedSymbol = v }
            if let v = u.interval { interval = v }
            if let v = u.movingAverages { movingAverages = Self.dedupedAverages(v) }
            if let v = u.provider { provider = v }
            chartStyle = u.chartStyle ?? Defaults.chartStyle
            applyAppearance(u)
            zoomBars = u.zoom ?? [:]
            if let w = Self.savedWidth(u.watchlistWidth) { savedWatchlistWidth = CGFloat(w); watchlistWidth = CGFloat(w) }
            if !compareSymbols.isEmpty { Task { await loadCompares() } }
        }
        uiLoaded = true
    }

    /// settings.json without what is per device (symbol, timeframe, compares, panel width), after a sync.
    func reloadSharedUIState() {
        MagnetState.shared.reload()
        guard let d = UserFile.read(Self.settingsURL), let u = Self.decodeUIState(d) else { return }
        if locked != u.locked { locked = u.locked }
        if logScale != u.logScale { logScale = u.logScale }
        if inverted != u.inverted { inverted = u.inverted }
        if autoScale != u.autoScale { autoScale = u.autoScale }
        if percentScale != u.percentScale { percentScale = u.percentScale }
        if drawings != u.drawings { drawings = u.drawings }
        if let v = u.studies, studies != v { studies = v }
        if volumeOn != (u.volume ?? true) { volumeOn = u.volume ?? true }
        if let v = u.movingAverages.map(Self.dedupedAverages), movingAverages != v { movingAverages = v }
        if let v = u.chartStyle, chartStyle != v { chartStyle = v }
        applyAppearance(u)
        if let v = u.zoom, zoomBars != v { zoomBars = v }
    }

    /// A saved watchlist width that can be used (a number, at least 150).
    nonisolated static func savedWidth(_ w: Double?) -> Double? {
        guard let w else { return nil }
        let r = RustCore.call("uiSavedWidth", ["width": w.bitPattern])
        return (r?["width"] as? NSNumber).map { Double(bitPattern: $0.uint64Value) }
    }

    /// settings.json read as before (ui_state.rs `settings_load`: Swift's decoder's rules); the typed state is built from
    /// the core's normalized text, nil when the file can't be read.
    nonisolated static func decodeUIState(_ d: Data) -> UIState? {
        guard let t = RustCore.call("uiLoad", ["text": String(decoding: d, as: UTF8.self)])?["state"] as? String else { return nil }
        return try? JSONDecoder().decode(UIState.self, from: Data(t.utf8))
    }

    /// settings.json's text (ui_state.rs `settings_text`: Swift's encoder, pretty printed with sorted keys).
    nonisolated static func settingsText(_ u: UIState) -> String? {
        RustCore.encoded(u).flatMap { RustCore.call("uiText", ["state": $0])?["text"] as? String }
    }

    private func scheduleUISave() {
        guard uiLoaded else { return }
        uiSaveTask?.cancel()
        uiSaveTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
            self?.saveUIStateNow()
            // The live chart's cell too: on launch it is read back from windows.json, so a change saved only to
            // settings.json was lost if the app didn't quit normally.
            self?.saveGridNow()
        }
    }

    /// Everything back to the shipped defaults (Defaults.swift). Watchlists, drawings and layouts are kept.
    func resetToDefaults() {
        legendFolded = Defaults.legendFolded
        // The chart's options, indicators, moving averages, timeframe and preferences: the core resets a session that
        // holds the Store's chart (control.rs reset_to_defaults), and what it changed comes back through `take`.
        let c = CoreChart(dark: false)
        c.mirrorState(chartState())
        let req: String = "{\"command\":\"reset_to_defaults\",\"args\":{},\"state\":{\"withSnapshot\":true,\"shellUndo\":true}}"
        if let t = c.control(req), let r = (try? JSONSerialization.jsonObject(with: Data(t.utf8))) as? [String: Any],
           let b = r["before"] as? [String: Any], let a = r["snapshot"] as? [String: Any] {
            take(b, a, changes: r["changes"] as? [String: Any] ?? [:])
        }
        locked = Defaults.locked
        IndicatorDefaults.clearAll()
        appearance = Defaults.appearance; lightTheme = Defaults.lightTheme; darkTheme = Defaults.darkTheme
        extHoursColor = Defaults.extHoursColor; extHoursOpacity = Defaults.extHoursOpacity; overnightOpacity = Defaults.overnightOpacity
        extPriceLine = Defaults.extPriceLine
        showEvents = Defaults.chartEvents
        zoomBars = [:]
        compareBars = [:]
        if let w = windowIndex(liveWindow) {
            chartWindows[w].sync = GridSync(); chartWindows[w].showWatchlist = Defaults.showWatchlist
        }
        setPreset(.single)
        // AI control stays as the person set it: only they turn it on or off (Settings → AI Control, which also
        // turns it off with its own Reset). An agent's reset_to_defaults leaves the server it talks through running,
        // and the switch must keep saying so.
        let aiControl = LocalPrefs.shared.bool("aiControl")
        LocalPrefs.shared.reset()
        if aiControl != Defaults.aiControl { LocalPrefs.shared.set(aiControl, forKey: "aiControl") }
        // Every broker off (the shipped state; connections are kept, and a connected one is switched on again by hand).
        BrokerHub.shared.resetSwitches()
        MagnetState.shared.mode = Defaults.magnetMode
        CloudSync.shared.setEnabled(Defaults.iCloudSync)
        collapsedSections = []; layerOrder = Defaults.layerOrder
        LocalPrefs.shared.set(nil, forKey: "chart.timeZoneRecents")
        favoriteIntervals = Defaults.favoriteIntervals
        customIntervals = []
        collapsedTimeframeGroups = []
        savedWatchlistWidth = nil
        colWidths = Store.defaultColWidths
        saveUIStateNow()
    }

    func saveUIStateNow() {
        guard uiLoaded else { return }
        let u = UIState(locked: locked, logScale: logScale, percentScale: percentScale, inverted: inverted, autoScale: autoScale,
                        compareSymbols: compareSymbols, drawings: drawings, watchlistWidth: savedWatchlistWidth.map(Double.init),
                        studies: studies, symbol: selectedSymbol, interval: interval, movingAverages: movingAverages,
                        provider: provider, chartStyle: chartStyle, theme: chartTheme,
                        appearance: appearance, lightTheme: lightTheme, darkTheme: darkTheme, zoom: zoomBars.isEmpty ? nil : zoomBars,
                        volume: volumeOn ? nil : false)
        guard let t = Self.settingsText(u) else { return }
        try? FileManager.default.createDirectory(at: Self.settingsURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: Self.settingsURL)
        LocalWatchlists.save(watchlists, selected: selectedListID)
    }

    // MARK: Watchlist UI state (saved in UserDefaults)

    /// Time zone of chart times (ChartTimeZone): exchange, utc, local or a zone id; saved in prefs "chart.timeZone".
    /// Portfolios charted as "PF:NAME" (Portfolio.swift), saved in portfolios.json.
    var portfolios: [Portfolio] = PortfoliosFile.load() {
        willSet { if newValue != portfolios { noteUserChange() } }
        didSet { if oldValue != portfolios { PortfoliosFile.save(portfolios); portfoliosChanged(from: oldValue) } }
    }

    /// Empty bars past the last candle (0–50).
    var rightMargin: Int = LocalPrefs.shared.int("chart.rightMargin") {
        willSet { if newValue != rightMargin { noteUserChange() } }
        didSet {
            if rightMargin != min(max(rightMargin, 0), 50) { rightMargin = min(max(rightMargin, 0), 50) }
            if oldValue != rightMargin { LocalPrefs.shared.set(rightMargin, forKey: "chart.rightMargin") }
        }
    }
    /// The margin a scroll left (ChartView.keepMargin): no edit of its own, so no undo step.
    func keepMargin(_ bars: Int) {
        restoringUndo = true
        defer { restoringUndo = false }
        rightMargin = bars
    }
    var showLocalTime: Bool = LocalPrefs.shared.bool("chart.showLocalTime") {
        willSet { if newValue != showLocalTime { noteUserChange() } }
        didSet { if oldValue != showLocalTime { LocalPrefs.shared.set(showLocalTime, forKey: "chart.showLocalTime") } }
    }
    var chartTimeZone: String = LocalPrefs.shared.string("chart.timeZone") {
        willSet { if newValue != chartTimeZone { noteUserChange() } }
        didSet { if oldValue != chartTimeZone { LocalPrefs.shared.set(chartTimeZone, forKey: "chart.timeZone") } }
    }

    /// Visual order on the price chart, back to front (Layers.swift), saved in prefs "chart.layers". Empty: shipped order.
    var layerOrder: [String] = LocalPrefs.shared.strings("chart.layers") {
        willSet { if newValue != layerOrder { noteUserChange() } }
        didSet { if oldValue != layerOrder { LocalPrefs.shared.set(layerOrder, forKey: "chart.layers") } }
    }
    /// The live chart's layer keys in shipped order.
    var presentLayers: [String] { Layers.present(studies: studies, hasAverages: !movingAverages.isEmpty, hasVolume: volumeOn, compares: compareSymbols) }
    /// The live chart's layers back to front.
    var resolvedLayers: [String] { Layers.resolve(layerOrder, present: presentLayers, studies: studies) }
    /// Moves a layer of the live chart; false when it can't move that way.
    @discardableResult func moveLayer(_ key: String, _ move: LayerMove) -> Bool {
        guard let o = Layers.moved(layerOrder, key: key, move, present: presentLayers, studies: studies) else { return false }
        layerOrder = o == presentLayers ? [] : o
        return true
    }

    /// Hidden chart legend items (averages, volume, compares), saved in UserDefaults "chart.hidden".
    var hiddenSeries: Set<String> = Set(LocalPrefs.shared.strings("chart.hidden"))
    func toggleHidden(_ key: String) {
        noteUserChange()
        if hiddenSeries.contains(key) { hiddenSeries.remove(key) } else { hiddenSeries.insert(key) }
        LocalPrefs.shared.set(Array(hiddenSeries), forKey: "chart.hidden")
    }

    /// Symbol flags (SymbolFlags.swift): symbol → a built-in color's id or an added "#RRGGBB"; the added colors.
    var flags: [String: String] = LocalPrefs.shared.stringMap("watchlist.flags") {
        didSet { if oldValue != flags { LocalPrefs.shared.set(flags.isEmpty ? nil : flags, forKey: "watchlist.flags") } }
    }
    var flagColors: [String] = LocalPrefs.shared.strings("watchlist.flagColors") {
        didSet { if oldValue != flagColors { LocalPrefs.shared.set(flagColors.isEmpty ? nil : flagColors, forKey: "watchlist.flagColors") } }
    }
    /// The stock screener's saved screens (Screener.swift): one JSON text per screen.
    var screens: [String] = LocalPrefs.shared.strings("screener.screens") {
        didSet { if oldValue != screens { LocalPrefs.shared.set(screens.isEmpty ? nil : screens, forKey: "screener.screens") } }
    }
    /// The screen an agent asked the Screener panel to open on (open_panel's query).
    @ObservationIgnored var screenerRequest: String?
    /// The flag colors sheet.
    var flagColorsShown = false
    @ObservationIgnored var lastFlagColor = "red"
    @ObservationIgnored var flagCache: (flags: [String: String], colors: [String], palette: [FlagColor], hex: [String: String])?

    /// Collapsed sections, keyed "<list id>|<section name>".
    var collapsedSections: Set<String> = Set(LocalPrefs.shared.strings("watchlist.collapsed"))
    func isCollapsed(_ section: String) -> Bool { shownRows.contains { $0.section == section && $0.collapsed } }
    func toggleCollapsed(_ section: String) {
        guard let next = RustCore.call("toggleSection", ["list": currentList?.id.uuidString ?? "", "name": section, "collapsed": Array(collapsedSections)])?["collapsed"] as? [String] else { return }
        collapsedSections = Set(next)
        LocalPrefs.shared.set(Array(collapsedSections), forKey: "watchlist.collapsed")
        // An expanded section's rows are asked for now.
        wakeRefresh()
    }

    /// Symbol / Last / Chg% column widths.
    nonisolated static var defaultColWidths: [CGFloat] { Defaults.colWidths.map { CGFloat($0) } }
    var colWidths: [CGFloat] = LocalPrefs.shared.doubles("watchlist.colWidths").map { CGFloat($0) }
    /// Watchlist panel width (measured by the view); the columns are fitted to it.
    var watchlistWidth: CGFloat = 280
    /// Saved divider position, or nil on first run (then the watchlist gets ~24% of the window).
    private(set) var savedWatchlistWidth: CGFloat? { didSet { scheduleUISave() } }
    func setWatchlistWidth(_ w: CGFloat) { savedWatchlistWidth = w }
    /// Column widths fitted to the panel: Last and Chg% keep their saved widths (shrinking to fit when the panel is
    /// narrow), and Symbol takes whatever is left.
    var fittedColWidths: [CGFloat] {
        let avail = max(150, watchlistWidth - 2 * watchInset - 12)      // 12: list scroller gutter
        var w1 = colWidths[1], w2 = colWidths[2]
        let minSymbol: CGFloat = 78
        if avail - w1 - w2 < minSymbol {
            let k = max(0.6, (avail - minSymbol) / (w1 + w2))
            w1 = max(56, (w1 * k).rounded()); w2 = max(50, (w2 * k).rounded())
        }
        return [max(40, avail - w1 - w2), w1, w2]
    }
    func setColWidth(_ i: Int, _ w: CGFloat?) {
        colWidths[i] = max(36, w ?? Store.defaultColWidths[i])
        LocalPrefs.shared.set(colWidths.map(Double.init), forKey: "watchlist.colWidths")
    }

    func moveSymbols(from: IndexSet, to: Int) { applyListEdit(["op": "moveRows", "from": Array(from), "to": to]) }

    func addList(_ name: String) { applyListEdit(["op": "addList", "name": name, "id": UUID().uuidString]) }

    /// Reorders the list strip; the order is saved with the lists.
    func moveList(_ id: UUID, by delta: Int) { applyListEdit(["op": "moveList", "id": id.uuidString, "by": delta]) }

    func renameList(_ id: UUID, to name: String) { applyListEdit(["op": "renameList", "id": id.uuidString, "name": name]) }

    func deleteList(_ id: UUID) { applyListEdit(["op": "deleteList", "id": id.uuidString]) }
}

enum Keychain {
    /// A test copy with CHARTIZER_DATA_DIR keeps its secrets in <dir>/keychain.json: it never reads, replaces or
    /// deletes the installed app's keychain items.
    private static var testFile: URL? { Platform.dataDir?.appendingPathComponent("keychain.json") }
    private static func testItems(_ f: URL) -> [String: String] {
        guard let d = try? Data(contentsOf: f), let o = try? JSONSerialization.jsonObject(with: d) as? [String: String] else { return [:] }
        return o
    }

    static func read(_ key: String, remaking: Bool = true) -> String? {
        if let f = testFile { return testItems(f)[key] }
        let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Chartizer",
                                kSecAttrAccount as String: key, kSecReturnData as String: true]
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data,
              let value = String(data: d, encoding: .utf8) else { return nil }
        if remaking { remake(key, value) }
        return value
    }

    /// An item trusts the signature of the build that saved it. Saved again by the first build with a new signature
    /// (apps/apple/build.sh: an Apple Development certificate, whose Team ID every build keeps, else a self-signed one),
    /// it trusts that one: once per item and signature (docs/build.md).
    private static func remake(_ key: String, _ value: String) {
        #if os(macOS)
        guard let req = ownRequirement, req.contains("certificate leaf") else { return }
        var done = Platform.defaults.dictionary(forKey: "keychain.remade") as? [String: String] ?? [:]
        guard done[key] != req else { return }
        write(key, value)
        if read(key, remaking: false) == value {
            done[key] = req
            Platform.defaults.set(done, forKey: "keychain.remade")
        }
        #endif
    }

    #if os(macOS)
    /// The running app's designated requirement, as codesign prints it.
    private static let ownRequirement: String? = {
        var code: SecCode?
        var staticCode: SecStaticCode?
        var req: SecRequirement?
        var text: CFString?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode,
              SecCodeCopyDesignatedRequirement(staticCode, [], &req) == errSecSuccess, let req,
              SecRequirementCopyString(req, [], &text) == errSecSuccess else { return nil }
        return text as String?
    }()
    #endif

    static func write(_ key: String, _ value: String) {
        if let f = testFile {
            var items: [String: String] = testItems(f)
            items[key] = value.isEmpty ? nil : value
            try? FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let d = try? JSONSerialization.data(withJSONObject: items) { try? d.write(to: f, options: .atomic) }
            return
        }
        let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Chartizer",
                                kSecAttrAccount as String: key]
        SecItemDelete(q as CFDictionary)
        guard !value.isEmpty else { return }
        var add = q
        add[kSecValueData as String] = Data(value.utf8)
        SecItemAdd(add as CFDictionary, nil)
    }
}

/// Ticker search for the type-anywhere box: built-in instruments and the user's watchlists first, then
/// continuous futures (CL1!), then Yahoo search (stocks, ETFs, futures, indices, FX, crypto).
struct SearchHit: Identifiable, Hashable {
    let symbol: String; let name: String; let exchange: String; var kind: String = ""
    var id: String { symbol }
}

/// Where a symbol trades, as a short name with a country flag ("🇯🇵 Tokyo", "🇺🇸 NASDAQ").
/// `code` is Yahoo's exchange code when known; otherwise it's worked out from the symbol (search.rs).
enum ExchangeName {
    static func of(_ symbol: String, code: String? = nil, display: String? = nil, now: Date = Date()) -> String {
        var a = RustCore.clock(now)
        a["symbol"] = symbol
        if let code { a["code"] = code }
        if let display { a["display"] = display }
        return RustCore.string("exchangeName", a) ?? ""
    }
}

/// Name of a built-in instrument (search table, search.rs), e.g. US10Y → "US 10-Year Yield".
func builtInName(_ s: String) -> String? { RustCore.builtInName(s) }

/// The kind of instrument a bare symbol is ("crypto", "bond", "futures", "FX", "index", "econ" or "").
func instrumentKind(_ s: String, now: Date = Date()) -> String {
    var a = RustCore.clock(now)
    a["s"] = s
    return RustCore.string("instrumentKind", a) ?? ""
}

/// The name a watchlist symbol shows in search: what the app knows of it (names cache, legend), else nothing.
func watchlistHitName(_ s: String) -> String {
    CapSeries.of(s)?.name ?? SymbolNames.shared.describe(s)?.name ?? SymbolNames.shared.legendLabel(s) ?? ""
}

/// What a query matches with no network (search.rs `matches`): built-ins, the watchlist symbols (named here, from
/// the app's caches) and the continuous future to look up. Nil when the core gives no answer.
private struct SearchMatches {
    var builtin: [[String: Any]]
    var watchlist: [[String: Any]]
    var continuous: String?

    init?(_ q: String, watchlist wl: [String], name: (String) -> String, now: Date) {
        var a = RustCore.clock(now)
        a["q"] = q
        a["watchlist"] = wl
        guard let r = RustCore.call("searchMatches", a), let b = r["builtin"] as? [[String: Any]],
              let w = r["watchlist"] as? [[String: Any]] else { return nil }
        builtin = b
        watchlist = w.map { (h: [String: Any]) -> [String: Any] in
            var named = h
            named["name"] = name((h["symbol"] as? String) ?? "")
            return named
        }
        continuous = r["continuous"] as? String
    }
}

private func searchHits(_ v: Any?) -> [SearchHit] {
    guard let a = v as? [[String: Any]] else { return [] }
    return a.map { (h: [String: Any]) -> SearchHit in
        SearchHit(symbol: (h["symbol"] as? String) ?? "", name: (h["name"] as? String) ?? "",
                  exchange: (h["exchange"] as? String) ?? "", kind: (h["kind"] as? String) ?? "")
    }
}

/// The instant part of a search: built-in instruments and the watchlists, with no network.
/// Shown as soon as a key is typed; `searchSymbols` adds the online results after.
func searchSymbolsLocal(_ q: String, watchlistSymbols: [String] = [], name: (String) -> String = watchlistHitName, now: Date = Date()) -> [SearchHit] {
    guard let m = SearchMatches(q, watchlist: watchlistSymbols, name: name, now: now) else { return [] }
    return searchHits(RustCore.r("searchLocal", ["builtin": m.builtin, "watchlist": m.watchlist]))
}

/// A continuous future typed as root + 1!/2! (CL1!, 6E1!, BTC1!) that no built-in matches: Yahoo's chart for it is
/// fetched and handed to `searchAssemble`.
func searchContinuousCandidate(_ q: String, now: Date = Date()) -> String? {
    SearchMatches(q, watchlist: [], name: { _ in "" }, now: now)?.continuous
}

/// A search's results from what was fetched: `continuous` Yahoo's chart answer for `searchContinuousCandidate`
/// (nil: none or it failed), `crypto` the crypto directory's pairs, `yahoo` Yahoo's search answer (nil: not asked or failed),
/// `fred` FRED's own series search's hits (only with a FRED key; the curated FRED series are among the built-ins).
func searchAssemble(_ q: String, watchlistSymbols: [String], name: (String) -> String = watchlistHitName,
                    continuous: Data?, crypto: [CryptoPair], yahoo: Data?, fred: [[String: Any]] = [], now: Date = Date()) -> [SearchHit] {
    guard let m = SearchMatches(q, watchlist: watchlistSymbols, name: name, now: now) else { return [] }
    var a = RustCore.clock(now)
    a["q"] = q
    a["builtin"] = m.builtin
    a["watchlist"] = m.watchlist
    if let c = m.continuous, let d = continuous { a["continuous"] = ["symbol": c, "body": d.base64EncodedString()] }
    a["crypto"] = crypto.map { (p: CryptoPair) -> [String: Any] in
        ["symbol": p.symbol, "base": p.base, "quote": p.quote, "perp": p.perp, "title": p.venue.title]
    }
    if let yahoo { a["yahoo"] = yahoo.base64EncodedString() }
    if !fred.isEmpty { a["fred"] = fred }
    return searchHits(RustCore.r("searchAssemble", a))
}

func searchSymbols(_ q: String, watchlistSymbols: [String] = []) async -> [SearchHit] {
    let raw = q.trimmingCharacters(in: .whitespaces)
    guard !raw.isEmpty else { return [] }
    // Both requests made by chartizer-data (search_fetch); the watchlist's and the crypto directory's hits without them.
    var ask: [String: Any] = ["q": raw]
    if let c = searchContinuousCandidate(raw) { ask["continuous"] = c }
    let r = (try? await RustData.call("searchFetch", ask)) ?? [:]
    let data: (String) -> Data? = { k in (r[k] as? String).flatMap { Data(base64Encoded: $0) } }
    return searchAssemble(raw, watchlistSymbols: watchlistSymbols, continuous: data("continuous"),
                          crypto: CryptoDirectory.shared.search(raw), yahoo: data("yahoo"),
                          fred: (r["fred"] as? [[String: Any]]) ?? [])
}

/// One symbol's live quote, observed individually by the views that show it.
@MainActor @Observable
final class QuoteCell {
    @ObservationIgnored var symbol = ""
    var quote: Quote?
    /// Bumped on each price change (at most 4×/s) so views can flash green/red.
    private(set) var flash = TickFlash()
    @ObservationIgnored private var lastFlash = Date.distantPast

    func tick(up: Bool) {
        guard TickFlash.enabled, Date().timeIntervalSince(lastFlash) >= 0.25 else { return }
        lastFlash = Date()
        flash = TickFlash(seq: flash.seq &+ 1, up: up)
    }
}

struct TickFlash: Equatable {
    var seq = 0
    var up = true
    static var enabled: Bool { LocalPrefs.shared.bool("flashTicks") }
    var color: Color { up ? Color.up : Color.down }
}

/// Background flash on a price tick: full, half, gone over ~0.36s. Three discrete steps instead of a per-frame
/// animation: a smooth fade re-rendered every display frame and cost ~10% CPU with a busy crypto list.
struct FlashBackground: ViewModifier {
    let flash: TickFlash
    var strength = 0.35
    /// A capsule (inside the toolbar's glass capsule), else a rounded rectangle like the selection highlight.
    var pill = false
    @StateVar private var level = 0.0
    func body(content: Content) -> some View {
        content
            .background {
                if pill {
                    Capsule().fill(flash.color.opacity(strength * level)).padding(.horizontal, -7).padding(.vertical, -3)
                } else {
                    RoundedRectangle(cornerRadius: 6, style: .continuous).fill(flash.color.opacity(strength * level))
                        .padding(.horizontal, -4).padding(.vertical, -2)
                }
            }
            .task(id: flash.seq) {
                guard flash.seq > 0 else { return }
                level = 1
                try? await Task.sleep(for: .milliseconds(180)); if Task.isCancelled { return }
                level = 0.45
                try? await Task.sleep(for: .milliseconds(180)); if Task.isCancelled { return }
                level = 0
            }
    }
}

extension View {
    func tickFlash(_ f: TickFlash, strength: Double = 0.35, pill: Bool = false) -> some View {
        modifier(FlashBackground(flash: f, strength: strength, pill: pill))
    }
}
