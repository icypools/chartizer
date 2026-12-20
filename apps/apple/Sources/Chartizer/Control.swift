import SwiftUI
import Darwin

// AI control: every app feature as a named command. The registry (names, descriptions, parameters, which ones change
// something) and the argument checks are the Rust core's (core/chartizer-ffi/src/control.rs, CoreControl.swift), served
// to the `chartizer-mcp` bridge (MCP over stdio) through a Unix socket that only this user can open, and only while
// Settings > "Allow AI control (MCP)" is on (off by default). The core also runs the commands that need nothing of the
// app's own state (CoreControl.runByCore); the ones here act on the live windows, chart and panels. Each change an
// agent makes shows a toast with Undo.

// MARK: - Command registry

struct CommandArgs {
    let raw: [String: Any]
    func has(_ k: String) -> Bool { raw[k] != nil && !(raw[k] is NSNull) }
    func string(_ k: String) throws -> String {
        guard let v = optString(k) else { throw ControlError("Missing parameter \(k)") }
        return v
    }
    func optString(_ k: String) -> String? { (raw[k] as? String) ?? (raw[k] as? NSNumber).map { $0.stringValue } }
    func double(_ k: String) -> Double? { (raw[k] as? NSNumber)?.doubleValue ?? (raw[k] as? String).flatMap(Double.init) }
    func int(_ k: String) -> Int? { double(k).map { Int($0) } }
    func bool(_ k: String) -> Bool? { (raw[k] as? Bool) ?? (raw[k] as? NSNumber)?.boolValue }
    func array(_ k: String) -> [Any]? { raw[k] as? [Any] }
    func object(_ k: String) -> [String: Any]? { raw[k] as? [String: Any] }
}

struct ControlError: Error, CustomStringConvertible { let description: String; init(_ s: String) { description = s } }

/// A command the app runs itself; its parameters and description are the core's (CoreControl.tools).
struct AppCommand {
    let name: String
    let run: @MainActor (Store, CommandArgs) async throws -> Any
}

/// Timeframe from what an agent is likely to write: "5m", "1h", "D", "1D", "daily", "W", "1W", "M" (month).
func parseInterval(_ s: String) -> Interval? {
    if let i = Interval(rawValue: s) { return i }
    let aliases: [String: Interval] = ["1d": .d1, "d1": .d1, "daily": .d1, "day": .d1, "1w": .w1, "weekly": .w1, "week": .w1,
                                       "1mo": .mo1, "monthly": .mo1, "month": .mo1, "60m": .h1, "240m": .h4, "1min": .m1, "5min": .m5]
    if let i = aliases[s.lowercased()] { return i }
    return Interval.allCases.first { $0.rawValue.lowercased() == s.lowercased() }
}

@MainActor
enum AppCommands {
    static func find(_ name: String) -> AppCommand? { all.first { $0.name == name } }

    static func gridInfo(_ s: Store, _ id: UUID) -> Any {
        s.captureLiveCell()
        guard let w = s.chartWindows.first(where: { $0.id == id }), let wi = s.chartWindows.firstIndex(where: { $0.id == id }) else { return NSNull() }
        return ["window": wi + 1, "layout": w.preset.name, "rows_or_columns": w.preset.groups, "columns": w.preset.columns,
                "active_chart": w.active + 1,
                "shared_timeframe": w.shared.rawValue,
                "charts": w.cells.enumerated().map { k, c in ["chart": k + 1, "symbol": c.symbol ?? NSNull(), "timeframe": c.interval.rawValue,
                                                             "own_timeframe": w.hasOwnInterval(k),
                                                             "chart_type": c.chartStyle.type.rawValue, "indicators": c.studies.map(\.kind.short)] as [String: Any] },
                "sync": ["symbol": w.sync.symbol, "timeframe": w.sync.interval, "crosshair": w.sync.crosshair, "time": w.sync.time],
                "watchlist_shown": w.showWatchlist]
    }

    private static func window(_ s: Store, _ a: CommandArgs) throws -> UUID {
        guard let n = a.int("window") else { return s.liveWindow }
        guard s.chartWindows.indices.contains(n - 1) else { throw ControlError("No window \(n); there are \(s.chartWindows.count)") }
        return s.chartWindows[n - 1].id
    }

    static let all: [AppCommand] = {
        var c: [AppCommand] = []
        // Grid and windows
        c.append(AppCommand(name: "set_grid") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            let p: GridPreset
            if let g = a.array("groups") as? [NSNumber], !g.isEmpty { p = GridPreset(groups: g.map { max(1, $0.intValue) }, columns: a.bool("columns") ?? false) }
            else { p = .custom(rows: a.int("rows") ?? 1, cols: a.int("cols") ?? 1) }
            guard p.count <= GridPreset.maxCells else { throw ControlError("Up to \(GridPreset.maxCells) charts") }
            s.setPreset(p, window: id)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "select_chart") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard let n = a.int("chart"), let w = s.windowIndex(id), s.chartWindows[w].cells.indices.contains(n - 1) else { throw ControlError("No such chart") }
            s.activate(window: id, cell: n - 1)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "set_chart_sync") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            var y = s.chartWindows.first { $0.id == id }?.sync ?? GridSync()
            if let v = a.bool("symbol") { y.symbol = v }; if let v = a.bool("timeframe") { y.interval = v }
            if let v = a.bool("crosshair") { y.crosshair = v }; if let v = a.bool("time") { y.time = v }
            s.setSync(y, window: id)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "set_pane_symbol") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard let sym = a.optString("symbol"), !sym.isEmpty else { throw ControlError("symbol is required") }
            guard let n = a.int("chart"), let w = s.windowIndex(id), s.chartWindows[w].cells.indices.contains(n - 1) else { throw ControlError("No such chart") }
            s.setPaneSymbol(sym.trimmingCharacters(in: .whitespaces), window: id, cell: n - 1)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "set_pane_interval") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard let t = a.optString("timeframe"), let iv = parseInterval(t) else { throw ControlError("Unknown timeframe") }
            guard let n = a.int("chart"), let w = s.windowIndex(id), s.chartWindows[w].cells.indices.contains(n - 1) else { throw ControlError("No such chart") }
            s.setPaneInterval(iv, window: id, cell: n - 1)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "clear_pane_interval") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            if let n = a.int("chart") {
                guard let w = s.windowIndex(id), s.chartWindows[w].cells.indices.contains(n - 1) else { throw ControlError("No such chart") }
                s.setPaneInterval(nil, window: id, cell: n - 1)
            } else { s.clearPaneIntervals(window: id) }
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "set_shared_timeframe") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard let t = a.optString("timeframe"), let iv = parseInterval(t) else { throw ControlError("Unknown timeframe") }
            s.setSharedInterval(iv, window: id)
            return gridInfo(s, id)
        })
        c.append(AppCommand(name: "list_windows") { (s: Store, _: CommandArgs) async throws -> Any in
            s.chartWindows.map { gridInfo(s, $0.id) }
        })
        c.append(AppCommand(name: "new_window") { (s: Store, _: CommandArgs) async throws -> Any in
            guard let open = s.openWindowAction else { throw ControlError("No window to open from") }
            let id = s.newWindowState(); open(id)
            return ["window": s.chartWindows.count]
        })
        c.append(AppCommand(name: "sync_status") { (_: Store, _: CommandArgs) async throws -> Any in
            CloudSync.shared.status
        })
        c.append(AppCommand(name: "sync_now") { (_: Store, _: CommandArgs) async throws -> Any in
            guard CloudSync.shared.enabled else { throw ControlError("Sync is off (set_sync_enabled)") }
            let c = CloudSync.shared.syncNow()
            var st = CloudSync.shared.status; st["changed"] = c
            return st
        })
        c.append(AppCommand(name: "set_sync_enabled") { (_: Store, a: CommandArgs) async throws -> Any in
            CloudSync.shared.setEnabled(a.bool("enabled") ?? false)
            return CloudSync.shared.status
        })
        c.append(AppCommand(name: "export_settings") { (_: Store, a: CommandArgs) async throws -> Any in
            let u = URL(fileURLWithPath: (try a.string("path") as NSString).expandingTildeInPath)
            try CloudSync.shared.exportBundle().write(to: u, options: .atomic)
            return ["path": u.path]
        })
        c.append(AppCommand(name: "import_settings") { (_: Store, a: CommandArgs) async throws -> Any in
            let u = URL(fileURLWithPath: (try a.string("path") as NSString).expandingTildeInPath)
            return ["changed": try CloudSync.shared.importBundle(Data(contentsOf: u))]
        })
        c.append(AppCommand(name: "list_tabs") { (s: Store, _: CommandArgs) async throws -> Any in
            WindowTracker.syncTabGroups(s)
            var groups: [[String: Any]] = [], seen = Set<UUID>()
            for (n, w) in s.chartWindows.enumerated() where !seen.contains(w.id) {
                let mates = s.chartWindows.enumerated().filter { $0.element.id == w.id || (w.tabGroup != nil && $0.element.tabGroup == w.tabGroup) }
                mates.forEach { seen.insert($0.element.id) }
                let shown = mates.first { WindowTracker.nsWindow($0.element.id)?.tabGroup?.selectedWindow === WindowTracker.nsWindow($0.element.id) }
                groups.append(["tabs": mates.map { m -> [String: Any] in
                    let ns = WindowTracker.nsWindow(m.element.id)
                    return ["window": m.offset + 1, "title": ns?.title ?? "", "key": ns?.isKeyWindow ?? false] },
                               "showing": (shown ?? mates.first).map { $0.offset + 1 } ?? n + 1])
            }
            return groups
        })
        c.append(AppCommand(name: "new_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            guard let open = s.openWindowAction else { throw ControlError("No window to open from") }
            let parent = try window(s, a)
            let id = s.newTabState(parent: parent)
            if let sym = a.optString("symbol"), let i = s.windowIndex(id) {
                for k in s.chartWindows[i].cells.indices { s.chartWindows[i].cells[k].symbol = sym.uppercased() }
            }
            open(id)
            try? await Task.sleep(for: .milliseconds(400))
            if let i = s.windowIndex(id) { s.activate(window: id, cell: s.chartWindows[i].active) }
            return ["window": (s.windowIndex(id) ?? 0) + 1]
        })
        c.append(AppCommand(name: "select_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard let ns = WindowTracker.nsWindow(id) else { throw ControlError("That window isn't open") }
            ns.tabGroup?.selectedWindow = ns
            ns.makeKeyAndOrderFront(nil)
            if let i = s.windowIndex(id) { s.activate(window: id, cell: s.chartWindows[i].active) }
            return ["window": a.int("window") ?? 0]
        })
        c.append(AppCommand(name: "close_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard id != Store.mainWindowID else { throw ControlError("The main window stays open") }
            WindowTracker.nsWindow(id)?.close()
            s.windowClosed(id)
            return ["windows": s.chartWindows.count]
        })
        c.append(AppCommand(name: "close_window") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            guard id != Store.mainWindowID else { throw ControlError("The main window stays open") }
            (WindowTracker.nsWindow(id) ?? NSApp.windows.first { $0.isVisible && $0.identifier?.rawValue.contains(id.uuidString) == true })?.close()
            s.windowClosed(id)
            return ["windows": s.chartWindows.count]
        })
        c.append(AppCommand(name: "show_watchlist") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = try window(s, a)
            if let w = s.windowIndex(id) { s.chartWindows[w].showWatchlist = a.bool("shown") ?? true; s.scheduleGridSave() }
            return gridInfo(s, id)
        })
        // State and data
        c.append(AppCommand(name: "screenshot") { (_: Store, _: CommandArgs) async throws -> Any in
            guard let png = windowPNG() else { throw ControlError("No window to capture") }
            return ["image_png_base64": png.base64EncodedString()]
        })

        // Panels and settings
        c.append(AppCommand(name: "open_panel") { (s: Store, a: CommandArgs) async throws -> Any in
            let p = try a.string("panel")
            if let sym = a.optString("symbol")?.uppercased(), !sym.isEmpty, s.selectedSymbol != sym { s.selectedSymbol = sym }
            if p == "search", let q = a.optString("query") { s.searchText = q.uppercased() }
            if let t = a.optString("tab") { LocalPrefs.shared.set(t, forKey: "fin.tab") }
            if p == "search" { s.showSearch = true } else if p == "settings" { s.settingsOpenRequest += 1 }
            if p == "screener" { s.screenerRequest = a.optString("query") }
            // Options without a symbol: on the builder's strategy (an agent's build_strategy for another symbol with
            // open false), as the Linux and Windows windows open on it.
            if p == "options", a.optString("symbol") == nil { OptionsCommands.showOptions(s); return p }
            s.panelRequest = PanelRequest(name: p)
            return p
        })
        c.append(AppCommand(name: "show_event_card") { (s: Store, a: CommandArgs) async throws -> Any in
            if a.bool("hide") == true { s.eventCardRequest = EventCardRequest(hide: true); return "closed" }
            var args: [String: String] = [:]
            if let d = a.optString("date") {
                let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd"; f.timeZone = TimeZone(identifier: "UTC")
                guard f.date(from: d) != nil else { throw ControlError("Date as YYYY-MM-DD") }
                args["date"] = d
            } else if a.optString("type") != "next_earnings" { throw ControlError("Give a date (or type next_earnings)") }
            if let t = a.optString("type") { args["type"] = t }
            s.eventCardReply = nil
            s.eventCardRequest = EventCardRequest(args: args)
            // The live chart answers on its next update: what it opened, or why nothing (the bubbles in view).
            for _ in 0..<40 where s.eventCardReply == nil { try await Task.sleep(for: .milliseconds(50)) }
            if let shown = s.eventCardReply?["shown"] { return shown }
            throw ControlError(s.eventCardReply?["missing"] ?? "No chart to show the card on: open a chart with earnings or dividends")
        })
        c.append(AppCommand(name: "reset_to_defaults") { (s: Store, _: CommandArgs) async throws -> Any in
            s.resetToDefaults(); return "reset"
        })
        OptionsCommands.add(&c)
        SettingsCommands.add(&c)
        c.append(AppCommand(name: "list_data_sources") { (s: Store, a: CommandArgs) async throws -> Any in
            let hub = BrokerHub.shared, sym = a.optString("symbol") ?? s.selectedSymbol ?? ""
            let list: [[String: Any]] = hub.order.enumerated().map { i, b in
                ["broker": b.rawValue, "name": b.title, "position": i + 1, "on": hub.isOn(b), "status": hub.status(b).label,
                 "connected": hub.status(b).isConnected,
                 "sign_in": ["connected": "connected", "needsReconnect": "needs_reconnect"][hub.signIn(b)] ?? "never_connected", "offers": b.capabilities.map(\.title).sorted(), "tested_with_live_account": b.testedLive,
                 "symbol_here": BrokerHub.brokerSymbol(sym, b) ?? NSNull()]
            }
            let used = hub.sources(sym)
            return ["sources": list, "symbol": sym,
                    "served": Dictionary(uniqueKeysWithValues: BrokerCapability.allCases.map { ($0.title, used[$0] ?? "Yahoo") }),
                    "fallback": "Yahoo", "source_label": hub.label(sym) ?? NSNull()]
        })
        c.append(AppCommand(name: "set_data_sources") { (_: Store, a: CommandArgs) async throws -> Any in
            let hub = BrokerHub.shared
            func ids(_ k: String) throws -> [BrokerID] {
                try ((a.array(k) as? [String]) ?? []).map { n in
                    guard let b = BrokerID(rawValue: n.lowercased().replacingOccurrences(of: "*", with: "")) else { throw ControlError("Unknown broker \(n): use ibkr, schwab, etrade, tastytrade, tradier, alpaca, public, webull, tradestation or moomoo") }
                    return b
                }
            }
            let o = try ids("order")
            if !o.isEmpty { hub.order = o + BrokerID.allCases.filter { !o.contains($0) } }
            var d = hub.disabled
            // Only a connected broker can be switched on: connecting needs the person's keys or sign-in, in Settings.
            for b in try ids("on") {
                guard hub.isConnected(b) else { throw ControlError("\(b.title) isn't connected: connect it in Settings → Data Sources first") }
                d.remove(b)
            }
            for b in try ids("off") { d.insert(b) }
            if d != hub.disabled { hub.disabled = d }
            return ["order": hub.order.map(\.rawValue), "off": BrokerID.allCases.filter { !hub.isOn($0) }.map(\.rawValue).sorted()]
        })
        c.append(AppCommand(name: "disconnect_broker") { (_: Store, a: CommandArgs) async throws -> Any in
            guard let b = BrokerID(rawValue: try a.string("broker").lowercased().replacingOccurrences(of: "*", with: "")) else { throw ControlError("Unknown broker") }
            BrokerHub.shared.disconnect(b)
            return ["broker": b.rawValue, "status": BrokerHub.shared.status(b).label]
        })
        c.append(AppCommand(name: "set_crypto_feed") { (s: Store, a: CommandArgs) async throws -> Any in
            let sym = a.optString("symbol") ?? s.selectedSymbol ?? ""
            guard SymbolMap.cryptoProduct(sym) != nil else { throw ControlError("\(sym) isn't a crypto symbol") }
            let f = try a.string("feed")
            if f.lowercased() == "default" { s.setCryptoFeed(nil, for: sym); return ["symbol": sym, "feed": "default"] }
            await CryptoDirectory.shared.ensureLoaded()
            guard CryptoDirectory.shared.feeds(for: sym).contains(where: { $0.symbol == f.uppercased() }) else {
                throw ControlError("\(f) isn't one of \(sym)'s feeds; see list_crypto_feeds")
            }
            s.setCryptoFeed(f.uppercased(), for: sym)
            return ["symbol": sym, "feed": f.uppercased()]
        })
        c.append(AppCommand(name: "list_index_feeds") { (s: Store, a: CommandArgs) async throws -> Any in
            let sym = a.optString("symbol") ?? s.selectedSymbol ?? ""
            guard let f = IndexCFD.family(sym), let k = IndexCFD.kind(sym) else {
                throw ControlError("\(sym) isn't an index name with sources (\(IndexCFD.families.flatMap(\.aliases).joined(separator: ", ")))")
            }
            return ["symbol": sym, "index": f.name, "choice": IndexCFD.choice(sym)?.rawValue ?? "automatic",
                    "automatic": IndexCFD.automatic(f).rawValue, "in_use": k.rawValue, "in_use_symbol": f.symbol(k) ?? NSNull(),
                    "feeds": f.kinds.map { ["feed": $0.rawValue, "symbol": f.symbol($0) ?? "", "source": IndexCFD.sourceTitle(f, $0),
                                            "freshness": IndexCFD.freshness(f, $0)] }]
        })
        c.append(AppCommand(name: "set_index_feed") { (s: Store, a: CommandArgs) async throws -> Any in
            let sym = a.optString("symbol") ?? s.selectedSymbol ?? ""
            guard let f = IndexCFD.family(sym) else { throw ControlError("\(sym) isn't an index name with sources; see list_index_feeds") }
            let v = try a.string("feed").lowercased()
            if v == "automatic" || v == "default" { s.setIndexFeed(nil, for: sym); return ["symbol": sym, "feed": "automatic"] }
            guard let k = IndexCFD.Kind(rawValue: v), f.symbol(k) != nil else {
                throw ControlError("\(f.name) has \(f.kinds.map(\.rawValue).joined(separator: ", "))")
            }
            s.setIndexFeed(k, for: sym)
            return ["symbol": sym, "feed": k.rawValue, "shows": f.symbol(k) ?? ""]
        })
        return c
    }()

    /// Runs a command for an agent: the core checks the arguments (or runs it), then toast and undo snapshot for changes.
    static func run(_ name: String, _ args: [String: Any], store: Store) async throws -> Any {
        if CoreControl.runByCore.contains(name) { return try await CoreControl.run(name, args, store: store) }
        if CoreControl.runOnHistory.contains(name) { return try CoreControl.runHistory(name, args, store: store) }
        let checked = try CoreControl.check(name, args)
        let onChart: Bool = CoreControl.runOnChart.contains(name)
        let c: AppCommand? = find(name)
        guard onChart || c != nil else { throw ControlError("Unknown command \(name)") }
        let mutates = CoreControl.mutates(name)
        // (The undo tools returned above: `runOnHistory`.)
        let before: [String: Any]? = mutates ? store.snapshotForAgent() : nil
        let r: Any
        do {
            r = onChart ? try await CoreControl.runOnChart(name, checked, store: store) : try await c!.run(store, CommandArgs(raw: checked))
        } catch {
            // A refused call (a value out of range, an unknown name) leaves no undo step.
            if let before { store.dropAgentSnapshot(ifUnchangedSince: before) }
            throw error
        }
        if mutates { store.agentToast = AgentToast(text: "Changed by AI agent: " + name.replacingOccurrences(of: "_", with: " ")) }
        return r
    }
}

/// PNG of the main window's content.
@MainActor func windowPNG() -> Data? {
    guard let main = NSApp.windows.filter({ ($0.isVisible || $0.level.rawValue < 0) && $0.contentView != nil && $0.sheetParent == nil }).max(by: { $0.frame.width < $1.frame.width }) else { return nil }
    // An open panel (Financials, Options, curve) is what's on screen: capture it instead.
    // Otherwise the window's layer tree, which also holds the chart's canvas (cacheDisplay leaves it blank).
    // A sheet attached to the window, else another window of the app in front of it (the portfolio panel).
    let w = main.attachedSheet
        ?? NSApp.orderedWindows.first { $0 !== main && $0.contentView != nil && ($0.isSheet || ($0.frame.width > 600 && $0.frame.height > 400)) }
        ?? main
    // A sheet: render its layer tree (content and title bar), which keeps materials and layer-drawn text
    // that cacheDisplay drops; works while the screen is locked, unlike a window-server capture.
    guard let v = w.contentView?.superview ?? w.contentView, let layer = v.layer else { return nil }
    let scale = w.backingScaleFactor, size = v.bounds.size
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                     bytesPerRow: 0, bitsPerPixel: 0),
          let ctx = NSGraphicsContext(bitmapImageRep: rep)?.cgContext else { return nil }
    ctx.setFillColor(NSColor.windowBackgroundColor.cgColor); ctx.fill(CGRect(origin: .zero, size: CGSize(width: size.width * scale, height: size.height * scale)))
    ctx.scaleBy(x: scale, y: scale)
    layer.render(in: ctx)
    // The chart canvases don't show in the layer tree: drawn offscreen and painted where they sit (main window only).
    if w === main {
        for c in ChartCaptures.shared.images(scale: scale) {
            ctx.draw(c.image, in: CGRect(x: c.frame.minX, y: size.height - c.frame.maxY, width: c.frame.width, height: c.frame.height))
        }
    }
    return rep.representation(using: .png, properties: [:])
}

// MARK: - Local socket server

/// Newline-delimited JSON over a Unix socket in the app's settings folder (owner-only permissions):
/// {"command": "list"} -> {"ok": true, "result": [tools]}, {"command": "<name>", "args": {...}} -> {"ok": …, "result"|"error"}.
final class ControlServer: @unchecked Sendable {
    static let shared = ControlServer()
    static let socketPath: String = Platform.socketPath(env: ProcessInfo.processInfo.environment, bundleID: Bundle.main.bundleIdentifier)
    private var listenFD: Int32 = -1
    private let lock = NSLock()
    weak var store: Store?

    var isRunning: Bool { lock.lock(); defer { lock.unlock() }; return listenFD >= 0 }

    func setEnabled(_ on: Bool) { on ? start() : stop() }

    func start() {
        lock.lock(); defer { lock.unlock() }
        guard listenFD < 0 else { return }
        let path = Self.socketPath
        try? FileManager.default.createDirectory(atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        unlink(path)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return }
        var addr = sockaddr_un(); addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: addr.sun_path) else { close(fd); return }
        withUnsafeMutableBytes(of: &addr.sun_path) { p in for (i, b) in bytes.enumerated() { p[i] = b }; p[bytes.count] = 0 }
        let ok = withUnsafePointer(to: &addr) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        guard ok == 0 else { close(fd); return }
        chmod(path, 0o600)
        guard listen(fd, 4) == 0 else { close(fd); unlink(path); return }
        listenFD = fd
        Thread.detachNewThread { [weak self] in self?.acceptLoop(fd) }
    }

    func stop() {
        lock.lock(); defer { lock.unlock() }
        guard listenFD >= 0 else { return }
        close(listenFD); listenFD = -1
        unlink(Self.socketPath)
    }

    private func acceptLoop(_ fd: Int32) {
        while true {
            let c = accept(fd, nil, nil)
            if c < 0 { if isRunning { continue } else { return } }
            Thread.detachNewThread { [weak self] in self?.serve(c) }
        }
    }

    private func serve(_ c: Int32) {
        defer { close(c) }
        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 65536)
        while isRunning {
            let n = read(c, &chunk, chunk.count)
            if n <= 0 { return }
            buf.append(contentsOf: chunk[0..<n])
            while let nl = buf.firstIndex(of: 10) {
                let line = buf[buf.startIndex..<nl]
                buf.removeSubrange(buf.startIndex...nl)
                var out = respond(Data(line))
                out.append(10)
                out.withUnsafeBytes { p in
                    var off = 0
                    while off < out.count { let w = write(c, p.baseAddress! + off, out.count - off); if w <= 0 { return }; off += w }
                }
            }
        }
    }

    private func respond(_ line: Data) -> Data {
        func encode(_ o: [String: Any]) -> Data { (try? JSONSerialization.data(withJSONObject: o)) ?? Data("{\"ok\":false}".utf8) }
        guard let req = try? JSONSerialization.jsonObject(with: line) as? [String: Any], let cmd = req["command"] as? String else {
            return encode(["ok": false, "error": "Bad request"])
        }
        let args = req["args"] as? [String: Any] ?? [:]
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: [String: Any] = [:]
        Task { @MainActor in
            if cmd == "list" {
                result = ["ok": true, "result": CoreControl.tools]
            } else if let store = ControlServer.shared.store {
                do {
                    let r = try await AppCommands.run(cmd, args, store: store)
                    result = JSONSerialization.isValidJSONObject(["r": r]) ? ["ok": true, "result": r] : ["ok": true, "result": String(describing: r)]
                } catch { result = ["ok": false, "error": String(describing: error)] }
            } else { result = ["ok": false, "error": "App not ready"] }
            sem.signal()
        }
        if sem.wait(timeout: .now() + 60) == .timedOut { return encode(["ok": false, "error": "Timed out"]) }
        return encode(result)
    }
}
