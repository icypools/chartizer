import Foundation
import ChartizerFFI

/// The AI-control registry of the Rust core (core/chartizer-ffi/src/control.rs over `cz_control`): the tool list the
/// app serves (names, descriptions, parameters, which commands change something), the argument checks, and the commands
/// the core runs, by their kind there: "data" (`runData`), "session" on the live chart's session (`runOnChart`) and
/// "history" on the edit history (`runHistory`). The app runs the others itself (AppCommands: windows, tabs, panels, sync).
enum CoreControl {
    /// One request, answered on this thread (the list and the checks: no network).
    static func call(_ req: [String: Any]) -> [String: Any] {
        guard let d = try? JSONSerialization.data(withJSONObject: req), let text = String(data: d, encoding: .utf8),
              let p = text.withCString({ cz_control(nil, $0) }) else { return ["ok": false, "error": W("badRequest")] }
        defer { cz_free(p) }
        let reply = Data(bytesNoCopy: p, count: strlen(p), deallocator: .none)
        return ((try? JSONSerialization.jsonObject(with: reply)) as? [String: Any]) ?? ["ok": false, "error": W("badAnswer")]
    }

    /// The MCP tools: `{name, description, inputSchema, mutates}`.
    nonisolated(unsafe) static let tools: [[String: Any]] = (call(["command": "list"])["result"] as? [[String: Any]]) ?? []

    /// The undo tools, on the core's edit history (AgentState.swift `EditHistory`): it hands back the snapshot to put back.
    @MainActor static func runHistory(_ name: String, _ args: [String: Any], store: Store) throws -> Any {
        var st: [String: Any] = ["shellHistory": true]
        if name != "undo" { st["shellSnap"] = store.undoSnapshot() }
        let r: [String: Any] = call(["command": name, "args": args, "state": st])
        if let snap = (r["changes"] as? [String: Any])?["restore"] as? [String: Any] { store.restoreStep(snap, agent: name == "undo") }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        return r["result"] ?? NSNull()
    }

    /// Runs a command on the live chart's session, after it took the Store's settings (no chart on screen, its symbol
    /// unknown or offline: an empty one). What it changed comes back into the Store, which keeps the undo snapshots and
    /// edit history (`shellUndo`).
    @MainActor static func runOnChart(_ name: String, _ args: [String: Any], changing: Bool, store: Store) throws -> Any {
        let chart: CoreChart = CoreChart.live ?? store.scratchChart
        store.systemAppearanceChanged(SystemAppearance.isDark)
        // The brokers and the FRED key are the core's own, once it has them (get_settings).
        BrokerHub.shared.prepare()
        chart.mirrorState(store.chartState())
        var st: [String: Any] = state(store)
        st["cells"] = cells(store)
        st["layouts"] = store.layoutsFile
        st["layoutCapture"] = store.readWindow("capture", ["includeSymbol": true]) ?? NSNull()
        st["portfolios"] = store.portfolios
        if name == "get_state" {
            st["shell"] = ["grid": store.readWindow("info") ?? NSNull(), "event_card": store.eventCardShown ?? NSNull(), "windows": store.chartWindows.count] as [String: Any]
        }
        if changing { st["shellUndo"] = true; st["withSnapshot"] = true }
        guard let d = try? JSONSerialization.data(withJSONObject: ["command": name, "args": args, "state": st] as [String: Any]),
              let text = String(data: d, encoding: .utf8), let reply = chart.control(text),
              let r = (try? JSONSerialization.jsonObject(with: Data(reply.utf8))) as? [String: Any] else { throw ControlError(W("badAnswer")) }
        if changing {
            let changes = r["changes"] as? [String: Any] ?? [:]
            // The themes before the picks among them.
            if let t = changes["themes"] as? String, let l = try? JSONDecoder().decode([CustomTheme].self, from: Data(t.utf8)) { CustomThemes.shared.set(l) }
            if let b = r["before"] as? [String: Any], let a = r["snapshot"] as? [String: Any] { store.take(b, a, changes: changes) }
            takeFiles(changes, into: store)
        }
        if changing || name == "pan_chart" { store.chartMoved += 1 }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        return r["result"] ?? NSNull()
    }

    /// What a command changed of the app's files, saved and shown.
    @MainActor static func takeFiles(_ changes: [String: Any], into s: Store) {
        if let t = changes["layouts"] as? String { s.setLayouts(t) }
        if let l = changes["applyLayout"] as? [String: Any] { s.editWindow(["op": "layout", "layout": l]) }
        if let t = changes["portfolios"] as? String, t != s.portfolios { s.portfolios = t }
        if let t = changes["strategies"] as? String { StrategiesFile.save(t) }
        if let sym = changes["selectSymbol"] as? String, s.selectedSymbol != sym { s.selectedSymbol = sym }
        if let t = changes["prefsFile"] as? String {
            let feeds = { ["crypto.feeds", "index.feeds"].map(LocalPrefs.shared.stringMap) }
            let was = feeds()
            s.takePrefs(t)
            if feeds() != was { s.feedsChanged() }
        }
        BrokerHub.shared.apply(changes)
        if let on = (changes["sync"] as? [String: Any])?["enabled"] as? Bool { CloudSync.shared.setEnabled(on) }
        if let text = changes["watchlists"] as? String, let l = LocalWatchlists.decode(Data(text.utf8)) {
            let before: [Watchlist] = s.watchlists
            if l.lists != s.watchlists { s.watchlists = l.lists }
            if l.selected != s.selectedListID { s.selectedListID = l.selected }
            if s.watchlists != before { s.showLive() }
        }
        // The options builder's: an open Options window shows it, or one opens.
        if changes["options"] as? Bool == true { s.options.refresh() }
        if changes["panel"] as? String == "options" { AppCommands.showOptions(s) }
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

    /// A command's arguments checked by the core (parameters it doesn't take; for the window and tab commands also
    /// required ones, types, choices and their own rules, normalized), who runs it and whether it changes something.
    static func check(_ name: String, _ args: [String: Any]) throws -> (args: [String: Any], kind: String, mutates: Bool) {
        let r = call(["command": name, "args": args, "check": true])
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("badRequest")) }
        return (r["args"] as? [String: Any] ?? args, r["kind"] as? String ?? "", r["mutates"] as? Bool ?? false)
    }

    /// What the core reads of the app for the commands it runs: the chart's symbol and timeframe, the watchlists and
    /// prefs.json (the crypto and index feed picks).
    @MainActor static func state(_ s: Store) -> [String: Any] {
        var st: [String: Any] = ["symbol": s.selectedSymbol ?? "", "interval": s.interval.rawValue, "localDir": Platform.supportDir.path,
                                 "desk": s.options.id, "strategies": StrategiesFile.text, "prefsFile": LocalPrefs.shared.fileText()]
        if let w = LocalWatchlists.text(s.watchlists, selected: s.selectedListID) { st["watchlists"] = w }
        return st
    }

    /// Runs a data command (it may read the network, so off the main thread), with bars and quotes as the charts get
    /// them: through the core's router with the Store's routing (RustRoute: brokers first, the feed picks, extended hours).
    @MainActor static func runData(_ name: String, _ args: [String: Any], store: Store) async throws -> Any {
        var st: [String: Any] = state(store)
        st["route"] = RustRoute.args(brokers: true)
        st["portfolios"] = store.portfolios
        guard let d = try? JSONSerialization.data(withJSONObject: ["command": name, "args": args, "state": st] as [String: Any]),
              let text = String(data: d, encoding: .utf8), let reply = await RustData.control(text),
              let r = (try? JSONSerialization.jsonObject(with: Data(reply.utf8))) as? [String: Any] else { throw ControlError(W("badAnswer")) }
        let changes = r["changes"] as? [String: Any] ?? [:]
        // What the router learnt (names, currencies, crypto sources, the brokers' state), noted as after a chart's fetch.
        if let n = changes["route"] as? [String: Any] { RustRoute.apply(n, brokers: true) }
        guard r["ok"] as? Bool == true else { throw ControlError(r["error"] as? String ?? W("failed")) }
        takeFiles(changes, into: store)
        return r["result"] ?? NSNull()
    }
}
