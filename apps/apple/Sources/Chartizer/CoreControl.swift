import Foundation
import ChartizerFFI

/// The AI-control registry of the Rust core (core/chartizer-ffi/src/control.rs over `cz_control`): the tool list the
/// app serves (names, descriptions, parameters, which commands change something), the argument checks of the commands
/// the app runs itself (AppCommands: windows, tabs, panels, the options builder, brokers, feeds, sync), and the
/// commands the core runs: the data commands, the live chart's on its session (`runOnChart`), the files'
/// (`runOnFiles`) and the undo tools (`runOnHistory`).
enum CoreControl {
    /// One request, answered on this thread (the list and the checks: no network).
    static func call(_ req: [String: Any]) -> [String: Any] {
        guard let d = try? JSONSerialization.data(withJSONObject: req), let text = String(data: d, encoding: .utf8),
              let p = text.withCString({ cz_control(nil, $0) }) else { return ["ok": false, "error": W("badRequest")] }
        defer { cz_free(p) }
        let reply = Data(bytesNoCopy: p, count: strlen(p), deallocator: .none)
        return ((try? JSONSerialization.jsonObject(with: reply)) as? [String: Any]) ?? ["ok": false, "error": "Bad answer"]
    }

    /// The MCP tools: `{name, description, inputSchema, mutates}`.
    nonisolated(unsafe) static let tools: [[String: Any]] = (call(["command": "list"])["result"] as? [[String: Any]]) ?? []

    private static let changing: Set<String> = Set(tools.filter { ($0["mutates"] as? Bool) == true }.compactMap { $0["name"] as? String })

    /// Whether a command changes something (agent toast and undo snapshot).
    static func mutates(_ name: String) -> Bool { changing.contains(name) }

    /// Commands the core runs: market data, symbol facts and option math, read through the same chartizer-data feeds
    /// and caches the app uses. None of them changes anything.
    static let runByCore: Set<String> = [
        "describe_symbol", "list_contracts", "get_estimates", "get_events", "get_financials", "get_futures_curve", "get_greeks",
        "get_perp_stats", "list_crypto_feeds", "list_strategy_presets", "search",
        "list_screen_fields", "list_screens", "run_screen", "get_cache_status",
        "list_index_feeds", "list_data_sources", "get_option_expiries", "get_option_chain",
        "get_bars", "get_quotes", "get_net_volume", "get_portfolio_series", "get_volume_profile",
    ]

    /// The data commands that read bars and quotes as the charts get them: through the core's router with the
    /// Store's routing (RustRoute: brokers first, the feed picks, extended hours), so their answers match the charts.
    private static let routed: Set<String> = ["get_bars", "get_quotes", "get_net_volume", "get_portfolio_series", "get_volume_profile"]

    /// Commands the live chart's session runs (`CoreChart.live`, cz_control), with the app's state.
    static let runOnChart: Set<String> = Set<String>([
        "get_time_zone", "get_timeframes", "get_visual_order", "list_chart_types", "list_drawings", "list_indicator_types", "list_panes",
        "add_compare", "remove_compare", "set_chart_style", "set_chart_type", "set_magnet_mode", "set_toggles",
        "add_drawing", "add_indicator", "remove_drawing", "remove_indicator", "set_moving_averages", "set_symbol", "set_time_zone",
        "set_timeframe", "set_visibility", "set_visual_order", "update_indicator",
        "get_price_scale", "get_zoom", "move_indicator_pane", "move_pane", "pan_chart", "set_price_scale", "set_zoom",
        "get_state",
    ]).union(runOnFiles)

    /// The undo tools, on the core's edit history (AgentState.swift `EditHistory`): it hands back the snapshot to put back.
    static let runOnHistory: Set<String> = ["undo", "undo_edit", "redo_edit"]

    @MainActor static func runHistory(_ name: String, _ args: [String: Any], store: Store) throws -> Any {
        var st: [String: Any] = ["shellHistory": true]
        if name != "undo" { st["shellSnap"] = store.undoSnapshot() }
        let r: [String: Any] = call(["command": name, "args": args, "state": st])
        if let snap = (r["changes"] as? [String: Any])?["restore"] as? [String: Any] { store.restoreStep(snap, agent: name == "undo") }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        return r["result"] ?? NSNull()
    }

    /// Commands on the shell's files (control/lists.rs): they run on the live chart's session when there is one,
    /// else without a chart.
    static let runOnFiles: Set<String> = [
        "add_section", "collapse_section", "create_watchlist", "delete_watchlist", "list_watchlists", "move_watchlist",
        "remove_section", "rename_section", "rename_watchlist", "select_watchlist", "watchlist_add", "watchlist_move_symbol",
        "watchlist_remove", "watchlist_set_contract",
        "delete_layout", "list_layouts", "load_layout", "rename_layout", "save_layout",
        "create_theme", "delete_theme", "export_theme", "get_appearance", "get_theme", "import_theme", "list_themes",
        "set_appearance", "set_theme", "update_theme",
        "create_portfolio", "delete_portfolio", "list_portfolios", "update_portfolio",
        "get_settings", "set_preferences", "set_setting",
        "add_flag_color", "flag_symbol", "list_flags", "remove_flag_color", "unflag_all",
        "add_timeframe", "fold_timeframe_group", "get_timeframes", "remove_timeframe",
        "delete_screen", "rename_screen", "save_screen",
    ]

    /// Runs one of `runOnChart` on the live chart's session, after it took the Store's settings; a change comes back
    /// into the Store (the Store keeps the undo snapshots and edit history: `shellUndo`).
    @MainActor static func runOnChart(_ name: String, _ args: [String: Any], store: Store) async throws -> Any {
        // No chart on screen (its symbol has no bars: unknown, or offline): an empty one, so the symbol can be changed.
        let chart: CoreChart? = CoreChart.live ?? (runOnFiles.contains(name) ? nil : CoreChart(dark: false))
        chart?.mirrorState(store.chartState())
        var st: [String: Any] = state(store)
        // The Store's settings as they are now (the session takes them at the chart's next draw).
        let sym: String = store.selectedSymbol ?? ""
        let setting: String = store.chartTimeZone
        let exchange: TimeZone = ChartTimeZone.exchangeZone(sym)
        let zone: TimeZone = ChartTimeZone.zone(setting, symbol: sym)
        st["exchangeZone"] = exchange.identifier
        st["zone"] = zone.identifier
        st["cells"] = cells(store)
        st["macLayouts"] = layouts(store)
        st["macThemes"] = themes(store)
        st["macPortfolios"] = portfolios(store, args)
        st["macSettings"] = settings(store)
        if name == "get_state" { st["macShell"] = shell(store) }
        // The flag and timeframe tools edit prefs.json (`state` hands over the whole file as it is now, so the keys
        // they don't touch, the folded watchlist sections among them, come back unchanged); the Store takes theirs.
        let changing: Bool = mutates(name)
        if changing { st["shellUndo"] = true; st["withSnapshot"] = true }
        let req: [String: Any] = ["command": name, "args": args, "state": st]
        let r: [String: Any]
        if let chart {
            guard let d = try? JSONSerialization.data(withJSONObject: req), let text = String(data: d, encoding: .utf8),
                  let reply = chart.control(text),
                  let x = (try? JSONSerialization.jsonObject(with: Data(reply.utf8))) as? [String: Any] else { throw ControlError("Bad answer") }
            r = x
        } else {
            r = call(req)
        }
        if changing, let b = r["before"] as? [String: Any], let a = r["snapshot"] as? [String: Any] {
            store.take(b, a, changes: r["changes"] as? [String: Any] ?? [:])
        }
        if changing { takeFiles(r["changes"] as? [String: Any] ?? [:], into: store) }
        // A scroll (pan_chart, not an undo step): the live chart's view follows the session's.
        let ch: [String: Any] = r["changes"] as? [String: Any] ?? [:]
        if ch["viewLatest"] as? Bool == true {
            store.panRequest = PanRequest(bars: 0, latest: true)
        } else if let o = ch["viewOffset"] as? Double, o != store.panOffset {
            store.panRequest = PanRequest(bars: o - store.panOffset)
        }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        return r["result"] ?? NSNull()
    }

    /// The shell's files a command changed (with a chart or without): the watchlists and the shown one, the collapsed
    /// sections.
    @MainActor static func takeFiles(_ changes: [String: Any], into s: Store) {
        func decode<T: Decodable>(_ v: Any?, as _: T.Type) -> T? {
            guard let v, let d = try? JSONSerialization.data(withJSONObject: v, options: .fragmentsAllowed) else { return nil }
            return try? JSONDecoder().decode(T.self, from: d)
        }
        if let m = changes["macLayouts"] as? [String: Any], let l = decode(m["layouts"], as: [ChartLayout].self),
           let cur = (m["current"] as? String).flatMap(UUID.init(uuidString:)) {
            let inc: Bool = m["includeSymbol"] as? Bool ?? s.layoutIncludesSymbol
            if l != s.layouts { s.layouts = l }
            if cur != s.currentLayoutID { s.currentLayoutID = cur }
            if inc != s.layoutIncludesSymbol { s.layoutIncludesSymbol = inc }
            s.saveLayouts()
        }
        if let l = decode(changes["applyLayout"], as: ChartLayout.self) { s.applyLayout(l) }
        if let t = changes["macPortfolios"] as? String {
            let l: [Portfolio] = PortfoliosFile.decode(Data(t.utf8))
            if l != s.portfolios { s.portfolios = l }
        }
        if let sym = changes["selectSymbol"] as? String, s.selectedSymbol != sym { s.selectedSymbol = sym }
        if let t = changes["prefsFile"] as? String { s.takeFlagPrefs(t); s.takeTimeframePrefs(t); s.takeScreenPrefs(t) }
        if let m = changes["macSettings"] as? [String: Any] { takeSettings(m, into: s) }
        if let t = changes["macThemes"] as? [String: Any] {
            if let c = decode(t["custom"], as: [CustomTheme].self) {
                CustomThemes.shared.set(c)
                s.dropMissingCustomThemes()
            }
            if let m = (t["appearance"] as? String).flatMap(AppearanceMode.init(rawValue:)), m != s.appearance { s.appearance = m }
            if let l = t["light"] as? String, l != s.lightTheme { s.lightTheme = l }
            if let d = t["dark"] as? String, d != s.darkTheme { s.darkTheme = d }
            if t["resetColors"] as? Bool == true { s.resetColorsToTheme() }
        }
        if let text = changes["watchlists"] as? String, let l = LocalWatchlists.decode(Data(text.utf8)) {
            let before: [Watchlist] = s.watchlists
            if l.lists != s.watchlists { s.watchlists = l.lists }
            if l.selected != s.selectedListID { s.selectedListID = l.selected }
            if s.watchlists != before { Task { await s.refreshQuotes() } }
        }
        if let text = changes["prefsFile"] as? String, let d = text.data(using: .utf8),
           let m = (try? JSONSerialization.jsonObject(with: d)) as? [String: Any] {
            let collapsed = Set(m["watchlist.collapsed"] as? [String] ?? [])
            if collapsed != s.collapsedSections {
                s.collapsedSections = collapsed
                LocalPrefs.shared.set(Array(collapsed), forKey: "watchlist.collapsed")
            }
        }
    }

    /// A Codable value as JSON objects (for a request).
    static func object<T: Encodable>(_ v: T) -> Any {
        guard let t = RustCore.encoded(v), let o = try? JSONSerialization.jsonObject(with: Data(t.utf8), options: .fragmentsAllowed) else { return NSNull() }
        return o
    }

    /// The saved layouts as the Store keeps them, the built-in Default and the chart as a layout now
    /// (control/mac_layouts.rs).
    @MainActor static func layouts(_ s: Store) -> [String: Any] {
        var capture: ChartLayout = s.captureLayout(name: "", includeSymbol: true)
        capture.grid = s.multiGridSnapshot()
        let saved: Any = object(s.layouts), builtIn: Any = object(ChartLayout.builtInDefault), now: Any = object(capture)
        return ["layouts": saved, "current": s.currentLayoutID.uuidString, "includeSymbol": s.layoutIncludesSymbol,
                "builtIn": builtIn, "capture": now]
    }

    /// The custom themes and the theme picks (control/mac_themes.rs).
    @MainActor static func themes(_ s: Store) -> [String: Any] {
        let custom: Any = object(CustomThemes.shared.families)
        return ["custom": custom, "light": s.lightTheme, "dark": s.darkTheme, "appearance": s.appearance.rawValue,
                "systemDark": ThemeState.shared.systemDark, "systemIsDark": SystemAppearance.isDark]
    }

    /// The portfolios, the currencies the quotes gave their holdings (and the ones a command names) and each one's
    /// last FX rates (control/mac_portfolios.rs).
    @MainActor static func portfolios(_ s: Store, _ args: [String: Any]) -> [String: Any] {
        var syms: [String] = s.portfolios.flatMap { $0.holdings.map(\.symbol) }
        for h in args["holdings"] as? [[String: Any]] ?? [] { if let x = h["symbol"] as? String { syms.append(x) } }
        var cur: [String: String] = [:]
        for x in syms { if let c = SymbolNames.shared.currency(x) { cur[x.uppercased()] = c } }
        var fx: [String: [Double]] = [:]
        for p in s.portfolios { if let r = PortfolioBook.shared.result(p.id) { fx[p.id.uuidString] = r.fxRates } }
        return ["text": PortfoliosFile.text(s.portfolios) ?? "[]", "currencies": cur, "fx": fx]
    }

    /// What get_state reads from the app's windows (control/mac_state.rs): the live window's grid, the event card,
    /// the windows, the active chart's saved width and the Options panel.
    @MainActor static func shell(_ s: Store) -> [String: Any] {
        let zoom: Any = s.activeCellID.flatMap { s.zoom($0, s.interval) } as Any? ?? NSNull()
        let o = s.options
        let expiry: Any = o.chain.map { OptionDays.day($0.expiry) } ?? NSNull()
        let options: [String: Any] = ["symbol": o.strategy.symbol, "expiry": expiry, "strategy_legs": o.strategy.legs.count,
                                      "saved_strategies": o.saved.count, "payoff_range": OptionsCommands.payoffRange(s)]
        return ["grid": AppCommands.gridInfo(s, s.liveWindow), "event_card": s.eventCardShown ?? NSNull(),
                "windows": s.chartWindows.count, "zoom_bars": zoom, "options": options]
    }

    /// The settings get_settings lists and set_preferences answers, as the app reads them (control/mac_settings.rs).
    /// Of keys, sign-ins, the FRED key and the AI-control switch only whether they're set or on.
    @MainActor static func settings(_ s: Store) -> [String: Any] {
        let hub: BrokerHub = BrokerHub.shared
        let status: [String: String] = Dictionary(uniqueKeysWithValues: BrokerID.allCases.map { ($0.rawValue, hub.status($0).label) })
        let favorites: [String] = s.favoriteIntervals.map(\.rawValue)
        return ["flash_ticks": LocalPrefs.shared.bool("flashTicks"), "show_futures_names": s.showFuturesNames,
                "mode": s.appearance.rawValue, "light_theme": s.lightTheme, "dark_theme": s.darkTheme,
                "time_zone": s.chartTimeZone, "show_local_time": s.showLocalTime, "right_margin": s.rightMargin,
                "extended_price_line": s.extPriceLine, "event_bubbles": s.showEvents,
                "broker_order": hub.order.map(\.rawValue), "brokers_off": BrokerID.allCases.filter { !hub.isOn($0) }.map(\.rawValue).sorted(),
                "broker_status": status,
                "fred_key_set": FREDKey.isSet, "icloud_sync": CloudSync.shared.enabled,
                "ai_control": ControlServer.shared.isRunning, "favorite_timeframes": favorites,
                "extended_hours_color": s.extHoursColor, "extended_hours_opacity": s.extHoursOpacity,
                "overnight_opacity": s.overnightOpacity]
    }

    /// The settings set_setting / set_preferences changed, through the app's own setters.
    @MainActor static func takeSettings(_ m: [String: Any], into s: Store) {
        if let v = m["flash_ticks"] as? Bool { LocalPrefs.shared.set(v, forKey: "flashTicks") }
        if let v = m["show_futures_names"] as? Bool { s.showFuturesNames = v }
        if let v = m["drawing_tools_folded"] as? Bool { s.toolRailCollapsed = v }
        if let v = m["legend_folded"] as? Bool { s.legendFolded = v }
        if let v = m["extended_hours_color"] as? String { s.extHoursColor = v }
        if let v = m["extended_hours_opacity"] as? Double { s.extHoursOpacity = v }
        if let v = m["overnight_opacity"] as? Double { s.overnightOpacity = v }
        if let v = m["favorite_timeframes"] as? [String] {
            s.favoriteIntervals = Interval.ordered(v.compactMap(Interval.init(rawValue:)))
            LocalPrefs.shared.set(s.favoriteIntervals.map(\.rawValue), forKey: "tf.favorites")
        }
        if let v = (m["mode"] as? String).flatMap(AppearanceMode.init(rawValue:)) { s.appearance = v }
        if let v = m["light_theme"] as? String { s.lightTheme = v }
        if let v = m["dark_theme"] as? String { s.darkTheme = v }
        if let v = m["time_zone"] as? String { s.chartTimeZone = v; ChartTimeZone.noteRecent(v) }
        if let v = m["show_local_time"] as? Bool { s.showLocalTime = v }
        if let v = m["right_margin"] as? Int { s.rightMargin = v }
        if let v = m["extended_price_line"] as? Bool { s.extPriceLine = v }
        if let v = m["event_bubbles"] as? Bool { s.showEvents = v }
        if let v = m["broker_order"] as? [String] { BrokerHub.shared.order = v.compactMap(BrokerID.init(rawValue:)) }
        if let v = m["brokers_off"] as? [String] { BrokerHub.shared.disabled = Set(v.compactMap(BrokerID.init(rawValue:))) }
        if let v = m["icloud_sync"] as? Bool { CloudSync.shared.setEnabled(v) }
    }

    /// The grid's saved zoom and price scales with the live window's chart ids (control/cells.rs).
    @MainActor static func cells(_ s: Store) -> [String: Any] {
        var ids: [String] = [], active = 0
        if let w = s.windowIndex(s.liveWindow) {
            let g = s.chartWindows[w]
            ids = g.cellIDs.map(\.uuidString)
            active = g.active
        }
        return ["zoom": s.zoomBars, "ids": ids, "active": active]
    }

    /// The arguments of a command the app runs, checked by the core (parameters it doesn't take; for the window and
    /// tab commands also required ones, types, choices and their own rules, normalized).
    static func check(_ name: String, _ args: [String: Any]) throws -> [String: Any] {
        let r = call(["command": name, "args": args, "check": true])
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? "Bad arguments") }
        return r["args"] as? [String: Any] ?? args
    }

    /// What the core reads of the app for the commands it runs: the chart's symbol and timeframe, the watchlists and
    /// prefs.json (the crypto and index feed picks).
    @MainActor static func state(_ s: Store) -> [String: Any] {
        var st: [String: Any] = ["symbol": s.selectedSymbol ?? "", "interval": s.interval.rawValue, "localDir": Platform.supportDir.path]
        if let w = LocalWatchlists.text(s.watchlists, selected: s.selectedListID) { st["watchlists"] = w }
        if let p = LocalPrefs.shared.fileText() { st["prefsFile"] = p }
        return st
    }

    /// The chart's volume profile studies and bars, for get_volume_profile (the core fetches the finer bars).
    @MainActor static func profileState(_ s: Store) -> [String: Any] {
        let studies: [[String: Any]] = s.studies.map { (st: Study) -> [String: Any] in
            ["id": st.id.uuidString, "kind": st.kind.rawValue, "params": st.params, "period": st.period ?? NSNull()]
        }
        return ["studies": studies, "bars": RustCore.enc(s.bars), "symbol": s.barsSymbol ?? "", "interval": s.interval.rawValue]
    }

    /// Runs one of `runByCore` (blocking on the network, so off the main thread).
    @MainActor static func run(_ name: String, _ args: [String: Any], store: Store) async throws -> Any {
        try await runChanging(name, args, store: store).result
    }

    /// The same for a command that changes something the app keeps: its answer, and what it changed for the app to
    /// take (`changes.prefsFile`: prefs.json's text after it). `extra`: more of the app's state for the command.
    @MainActor static func runChanging(_ name: String, _ args: [String: Any], store: Store, extra: [String: Any] = [:]) async throws -> (result: Any, changes: [String: Any]) {
        var st: [String: Any] = state(store).merging(extra) { _, new in new }
        if routed.contains(name) {
            var route: [String: Any] = RustRoute.args(brokers: true)
            route["currencies"] = RustRoute.currencies(store.portfolios.map(\.symbol))
            st["route"] = route
            st["portfolios"] = PortfoliosFile.text(store.portfolios) ?? "[]"
        }
        if name == "get_volume_profile" { st["macProfile"] = profileState(store) }
        let req: [String: Any] = ["command": name, "args": args, "state": st]
        guard let d = try? JSONSerialization.data(withJSONObject: req), let text = String(data: d, encoding: .utf8),
              let reply = await RustData.control(text),
              let r = (try? JSONSerialization.jsonObject(with: Data(reply.utf8))) as? [String: Any] else { throw ControlError("Bad answer") }
        // What the router learnt (names, currencies, crypto sources, the brokers' state), noted as after a chart's fetch.
        if let n = (r["changes"] as? [String: Any])?["route"] as? [String: Any] { RustRoute.apply(n, brokers: true) }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        // Where this app's bars for a crypto symbol came from is the app's own record.
        if name == "describe_symbol", var d = r["result"] as? [String: Any], let sym = d["symbol"] as? String,
           d["crypto_market"] != nil, let i = CryptoSources.shared.info(sym) {
            d["bar_sources"] = i
            return (d, [:])
        }
        return (r["result"] ?? NSNull(), r["changes"] as? [String: Any] ?? [:])
    }
}
