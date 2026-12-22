import SwiftUI
import ChartizerFFI

// Agent-facing state shared by every platform: panel/card requests, the change toast and the undo snapshots.
// The commands and the socket server that use them are macOS-only (Sources/Chartizer/Control.swift).

struct PanelRequest: Equatable { let name: String; let id = UUID() }
/// An agent's request to open (or close) the card of an event bubble on the live chart.
/// `args`: show_event_card's own (date YYYY-MM-DD, type), for the core to pick the bubble (control::event_card).
struct EventCardRequest: Equatable { var args: [String: String] = [:]; var hide = false; let id = UUID() }
struct AgentToast: Equatable { let text: String; let id = UUID() }

/// What an undo snapshot holds beside the chart (the chart goes back through `take`, as an AI command's change does).
/// The core's edit history keeps the snapshots (`EditHistory`), as JSON.
struct ShellSnapshot: Codable {
    var drawings: [String: [CoreRecord]]
    var watchlists: [Watchlist]
    var selectedList: UUID?
    var windows: [ChartWindowState]
    /// The Options window's strategy (`OptionsDesk.state`), strategies.json and the chain's settings.
    var strategy: String
    var strategies: String
    var optionPrefs: String
    var zoomBars: [String: Double]
    var cryptoFeeds: [String: String]
    var indexFeeds: [String: String]
    var customThemes: [CustomTheme]
    /// Settings → Data Sources: the brokers' order and the ones turned off.
    var brokerOrder: [String]
    var brokersOff: [String]
    var appearance: AppearanceMode
    var lightTheme: String
    var darkTheme: String
    var extHoursColor: String
    var extHoursOpacity: Double
    /// The overnight shading (optional: snapshots from before it decode).
    var overnightOpacity: Double?
    /// portfolios.json.
    var portfolios: String
    /// layouts.json.
    var layouts: String
    /// Settings → General and Sync: flash prices, futures names, iCloud sync.
    var flash: Bool
    var futuresNames: Bool
    var sync: Bool
    /// Symbol flags and the added flag colors.
    var flags: [String: String] = [:]
    var flagColors: [String] = []
    /// The timeframes the person added and the picker groups folded shut.
    var customIntervals: [String] = []
    var foldedTimeframeGroups: [String] = []
    /// The screener's saved screens.
    var screens: [String] = []
}

/// The core's edit history (core/chartizer-ffi/src/control/more.rs, `history`): it keeps the snapshots (the chart as
/// the core's session takes it, `chartState`, and the rest as `ShellSnapshot`), decides the steps (a burst of changes
/// within a second is one), what undo and redo put back, and how many are kept (50 of the person's changes, 30 of an
/// agent's). The undo tools run there too (`undo`, `undo_edit`, `redo_edit`, CoreControl.runOnHistory).
enum EditHistory {
    @discardableResult
    static func call(_ args: [String: Any]) -> [String: Any] {
        let req: [String: Any] = ["command": "history", "args": args]
        guard let d = try? JSONSerialization.data(withJSONObject: req), let text = String(data: d, encoding: .utf8),
              let p = text.withCString({ cz_control(nil, $0) }) else { return [:] }
        defer { cz_free(p) }
        let reply = (try? JSONSerialization.jsonObject(with: Data(bytesNoCopy: p, count: strlen(p), deallocator: .none))) as? [String: Any]
        return reply?["result"] as? [String: Any] ?? [:]
    }
}

extension Store {
    /// The chart as the core's session takes it (cz_mirror_state): what an AI command runs on and an undo puts back.
    func chartState() -> String {
        let sym: String = selectedSymbol ?? ""
        var t: String = "{\"symbol\":\(CoreChart.json(sym)),\"interval\":\(CoreChart.json(interval.rawValue)),"
        t += "\"prefs\":\(LocalPrefs.shared.fileText()),"
        t += "\"settings\":{\"studies\":\(CoreChart.json(studies)),\"movingAverages\":\(CoreChart.json(movingAverages)),"
        t += "\"drawings\":\(CoreChart.json(drawings[sym] ?? [])),\"compareSymbols\":\(CoreChart.json(compareSymbols)),"
        let magnet: Bool = MagnetState.shared.mode, log: Bool = logScale, pct: Bool = percentScale
        t += "\"magnet\":\(magnet),\"logScale\":\(log),\"percentScale\":\(pct),"
        let inv: Bool = inverted, auto: Bool = autoScale
        let vol: Bool = volumeOn
        t += "\"inverted\":\(inv),\"autoScale\":\(auto),\"volume\":\(vol)},"
        t += "\"style\":\(CoreChart.json(chartStyle)),\"layers\":\(CoreChart.json(layerOrder)),\"theme\":\(CoreChart.json(ThemeState.shared.current)),"
        let hidden: String = CoreChart.json(hiddenSeries.sorted())
        let lock: Bool = locked, fromCompare: Bool = percentFromCompare
        t += "\"hidden\":\(hidden),\"locked\":\(lock),\"percentFromCompare\":\(fromCompare)}"
        return t
    }

    /// What the live chart's session answers about the chart as it is now (its settings' pages, the indicator picker).
    func chartAnswer(_ cmd: [String: Any]) -> [String: Any] {
        // The saved preferences aren't observed: the Store's copies are, so a view that asks draws again with them.
        _ = (extendedHours, showEvents, extHoursColor, extHoursOpacity, overnightOpacity)
        return (CoreChart.live ?? scratchChart).answer(cmd, state: chartState())
    }

    /// Runs one of the session's commands on the chart (`chart`: the one it was chosen on, else the live one) as a
    /// change of the person's: an undo step, and what it changed goes through the Store's setters. The command's answer.
    @discardableResult func edit(_ cmd: [String: Any], on chart: CoreChart? = nil) -> [String: Any] {
        let c = chart ?? CoreChart.live ?? scratchChart
        let before = c.sessionSnapshot(chartState())
        let r = c.command(cmd)
        let after = c.sessionSnapshot("{}")
        if !NSDictionary(dictionary: before).isEqual(to: after) {
            noteUserChange()
            take(before, after, changes: [:])
        }
        // Preferences it writes (null: back to the shipped one), such as the person's own indicator defaults.
        for (k, v) in r["prefs"] as? [String: Any] ?? [:] { LocalPrefs.shared.set(v is NSNull ? nil : v, forKey: k) }
        if let d = r["defaults"] as? [String: String] { LocalPrefs.shared.set(d.isEmpty ? nil : d, forKey: "indicator.defaults") }
        return r
    }

    /// Runs an item of the chart's menu, a legend line's (`key`) or the indicator picker by its id (the core's
    /// menu_run.rs). "open" in the answer: the settings it asks for ("ma", "st:<id>").
    @discardableResult func runMenu(_ id: String, _ key: String = "", on chart: CoreChart? = nil) -> [String: Any] {
        edit(["cmd": "runMenu", "id": id, "key": key], on: chart)
    }

    /// Takes what changed on a core session (`before` → `after`, its snapshots) into the Store's setters: an AI
    /// command's change, an undo, a reset.
    func take(_ before: [String: Any], _ after: [String: Any], changes: [String: Any]) {
        func at(_ v: [String: Any], _ path: [String]) -> Any? {
            var x: Any? = v
            for k in path { x = (x as? [String: Any])?[k] }
            return x
        }
        func changed(_ path: String...) -> Any? {
            guard let b = at(after, path) else { return nil }
            if let a = at(before, path), NSDictionary(dictionary: ["v": a]).isEqual(to: ["v": b]) { return nil }
            return b
        }
        func decode<T: Decodable>(_ v: Any, as _: T.Type) -> T? {
            guard let d = try? JSONSerialization.data(withJSONObject: v, options: .fragmentsAllowed) else { return nil }
            return try? JSONDecoder().decode(T.self, from: d)
        }
        // prefs.json as the core wrote it, then what the session holds of it.
        if let t = changes["prefsFile"] as? String { takePrefs(t) }
        if let v = changed("symbol") as? String { selectedSymbol = v }
        if let v = changed("interval") as? String, let i = Interval(rawValue: v) { interval = i }
        if let v = changed("settings", "studies"), let x = decode(v, as: [CoreRecord].self) { studies = x }
        if let v = changed("settings", "movingAverages"), let x = decode(v, as: [CoreRecord].self) { movingAverages = x }
        if let v = changed("settings", "volume") as? Bool { volumeOn = v }
        if let v = changed("settings", "compareSymbols") as? [String] { compareSymbols = v }
        if let v = changed("settings", "drawings") as? [String: Any], let sym = selectedSymbol {
            let x: [CoreRecord] = decode(v[sym] ?? [Any](), as: [CoreRecord].self) ?? []
            drawings[sym] = x.isEmpty ? nil : x
        }
        if let v = changed("settings", "magnet") as? Bool { MagnetState.shared.mode = v }
        if let v = changed("settings", "logScale") as? Bool { logScale = v }
        if let v = changed("settings", "percentScale") as? Bool { percentScale = v }
        if let v = changed("settings", "inverted") as? Bool { inverted = v }
        if let v = changed("settings", "autoScale") as? Bool { autoScale = v }
        if let v = changed("style"), let x = decode(v, as: CoreRecord.self) { chartStyle = x }
        if let v = changed("options", "locked") as? Bool { locked = v }
        if let v = changed("prefs", "chart.eth") as? Bool { extendedHours = v }
        if let v = changed("prefs", "chart.hidden") as? [String] { hiddenSeries = Set(v) }
        if let v = changed("prefs", "chart.layers") as? [String] { layerOrder = v }
        if let v = changed("prefs", "chart.timeZoneRecents") as? [String] { LocalPrefs.shared.set(v, forKey: "chart.timeZoneRecents") }
        if let v = changed("prefs", "chart.timeZone") as? String { chartTimeZone = v }
        if let v = changed("prefs", "chart.showLocalTime") as? Bool { showLocalTime = v }
        if let v = changed("prefs", "chart.rightMargin") as? Int { rightMargin = v }
        if let v = changed("prefs", "chart.extPriceLine") as? Bool { extPriceLine = v }
        if let v = changed("prefs", "chart.events") as? Bool { showEvents = v }
        // The grid's saved zoom and price scales.
        if let z = changes["zoomBars"] as? [String: Double], z != zoomBars { zoomBars = z }
        // Last: setting the % scale clears the Store's "comparing switched it" flag.
        if let v = at(after, ["options", "fromCompare"]) as? Bool { percentFromCompare = v }
    }

    /// The Store's state for the edit history: the chart (`chartState`) and the rest.
    func undoSnapshot() -> [String: Any] {
        captureLiveCell()
        let shell = ShellSnapshot(drawings: drawings, watchlists: watchlists, selectedList: selectedListID, windows: chartWindows,
                                  strategy: options.state, strategies: StrategiesFile.text,
                                  optionPrefs: OptionsDesk.prefs, zoomBars: zoomBars,
                                  cryptoFeeds: LocalPrefs.shared.stringMap("crypto.feeds"), indexFeeds: LocalPrefs.shared.stringMap("index.feeds"),
                                  customThemes: CustomThemes.shared.families,
                                  brokerOrder: BrokerHub.shared.order, brokersOff: BrokerHub.shared.off,
                                  appearance: appearance, lightTheme: lightTheme, darkTheme: darkTheme,
                                  extHoursColor: extHoursColor, extHoursOpacity: extHoursOpacity, overnightOpacity: overnightOpacity, portfolios: portfolios,
                                  layouts: layoutsFile,
                                  flash: LocalPrefs.shared.bool("flashTicks"), futuresNames: showFuturesNames, sync: CloudSync.shared.enabled,
                                  flags: flags, flagColors: flagColors,
                                  customIntervals: customIntervals.map(\.rawValue), foldedTimeframeGroups: Array(collapsedTimeframeGroups).sorted(),
                                  screens: screens)
        let obj: Any = (try? JSONEncoder().encode(shell)).flatMap { try? JSONSerialization.jsonObject(with: $0) } ?? NSNull()
        return ["chart": chartState(), "shell": obj]
    }

    private func noteHistory(_ r: [String: Any]) {
        undoState = (r["can_undo"] as? Bool ?? false, r["can_redo"] as? Bool ?? false)
    }

    /// Before an agent's change: keeps the state as it is now for `undo`, and hands that snapshot back.
    @discardableResult func snapshotForAgent() -> [String: Any] {
        let snap: [String: Any] = undoSnapshot()
        noteHistory(EditHistory.call(["op": "agent", "snap": snap]))
        return snap
    }

    /// After an agent's command failed: when nothing changed since `snap` (a refused call), the step kept for it is
    /// dropped, so the next `undo` puts back the change before it instead of answering "undone" and changing nothing.
    func dropAgentSnapshot(ifUnchangedSince snap: [String: Any]) {
        guard NSDictionary(dictionary: undoSnapshot()).isEqual(to: snap) else { return }
        noteHistory(EditHistory.call(["op": "agent_undo"]))
    }

    @discardableResult func undoAgentChange() -> Bool {
        let r = EditHistory.call(["op": "agent_undo"])
        noteHistory(r)
        guard let s = r["restore"] as? [String: Any] else { return false }
        restoreStep(s, agent: true)
        return true
    }

    // MARK: Undo / redo of the person's own changes (watchlists, indicators, drawings, compares, style)

    /// Before a change: keep the state as it was, once per burst (a drag or a typed value is one step).
    func noteUserChange() {
        // (Another chart of the grid coming to the front is no edit: its setup only replaces the live one.)
        guard loadedForUndo, !restoringUndo, !applyingCell else { return }
        let r = EditHistory.call(["op": "note"])
        // The snapshot is taken only when the core starts a new step.
        if r["pushed"] as? Bool == true {
            EditHistory.call(["op": "keep", "snap": undoSnapshot()])
            undoVersion += 1
        }
        noteHistory(r)
    }

    var canUndo: Bool { _ = undoVersion; return undoState.canUndo }
    var canRedo: Bool { _ = undoVersion; return undoState.canRedo }

    func undoUserChange() { userStep("undo") }
    func redoUserChange() { userStep("redo") }

    private func userStep(_ op: String) {
        guard op == "undo" ? undoState.canUndo : undoState.canRedo else { return }
        let r = EditHistory.call(["op": op, "snap": undoSnapshot()])
        noteHistory(r)
        if let s = r["restore"] as? [String: Any] { restoreStep(s, agent: false) }
    }

    /// Puts back a snapshot the core's history handed back (an undo or redo, the toast's Undo, the undo tools).
    func restoreStep(_ s: [String: Any], agent: Bool) {
        restoringUndo = true
        restore(s)
        restoringUndo = false
        if agent { agentToast = nil }
        noteHistory(EditHistory.call(["op": "state"]))
        undoVersion += 1
    }

    /// The chart through `take` (a core session holding the state now and one holding the snapshot's), the rest
    /// through the Store's setters.
    private func restore(_ snap: [String: Any]) {
        guard let text = snap["chart"] as? String, let o = snap["shell"],
              let d = try? JSONSerialization.data(withJSONObject: o), let s = try? JSONDecoder().decode(ShellSnapshot.self, from: d) else { return }
        // Grids first (window frames stay where they are now), then the live chart's own setup.
        for w in s.windows {
            guard let i = windowIndex(w.id) else { continue }
            var restored = w; restored.frame = chartWindows[i].frame
            chartWindows[i] = restored
        }
        if let w = windowIndex(liveWindow), !chartWindows[w].cells.indices.contains(chartWindows[w].active) { chartWindows[w].active = 0 }
        // A session each: prefs.json keys missing from one state (never set, so at their default) mustn't keep the
        // other's value.
        let before: [String: Any] = CoreChart(dark: false).sessionSnapshot(chartState())
        let after: [String: Any] = CoreChart(dark: false).sessionSnapshot(text)
        take(before, after, changes: [:])
        scheduleGridSave()
        if drawings != s.drawings { drawings = s.drawings }
        if watchlists != s.watchlists { watchlists = s.watchlists }
        selectedListID = s.selectedList
        options.state = s.strategy
        if zoomBars != s.zoomBars { zoomBars = s.zoomBars }
        if s.customThemes != CustomThemes.shared.families {
            CustomThemes.shared.set(s.customThemes)
            dropMissingCustomThemes()
        }
        for (key, picks) in [("index.feeds", s.indexFeeds), ("crypto.feeds", s.cryptoFeeds)] {
            let was = LocalPrefs.shared.stringMap(key)
            guard picks != was else { continue }
            LocalPrefs.shared.set(picks.isEmpty ? nil : picks, forKey: key)
            feedsChanged()
        }
        BrokerHub.shared.set(order: s.brokerOrder, off: s.brokersOff)
        if LocalPrefs.shared.bool("flashTicks") != s.flash { LocalPrefs.shared.set(s.flash, forKey: "flashTicks") }
        if showFuturesNames != s.futuresNames { showFuturesNames = s.futuresNames }
        if flagColors != s.flagColors { flagColors = s.flagColors }
        if flags != s.flags { flags = s.flags }
        if screens != s.screens { screens = s.screens }
        let own: [Interval] = s.customIntervals.compactMap(Interval.init(rawValue:))
        if customIntervals != own {
            customIntervals = own
            // A star on a timeframe that is gone again goes with it.
            let stars: [Interval] = favoriteIntervals.filter { !$0.isCustom || own.contains($0) }
            if stars != favoriteIntervals { favoriteIntervals = stars }
        }
        if collapsedTimeframeGroups != Set(s.foldedTimeframeGroups) { collapsedTimeframeGroups = Set(s.foldedTimeframeGroups) }
        if CloudSync.shared.enabled != s.sync { CloudSync.shared.setEnabled(s.sync) }
        if portfolios != s.portfolios { portfolios = s.portfolios }
        if layoutsFile != s.layouts { setLayouts(s.layouts) }
        if lightTheme != s.lightTheme { lightTheme = s.lightTheme }
        if darkTheme != s.darkTheme { darkTheme = s.darkTheme }
        if appearance != s.appearance { appearance = s.appearance }
        if s.extHoursColor != extHoursColor || s.extHoursOpacity != extHoursOpacity { extHoursColor = s.extHoursColor; extHoursOpacity = s.extHoursOpacity }
        if let o = s.overnightOpacity, o != overnightOpacity { overnightOpacity = o }
        OptionsDesk.prefs = s.optionPrefs
        if StrategiesFile.text != s.strategies { StrategiesFile.save(s.strategies.isEmpty ? "[]" : s.strategies) }
        options.refresh()
    }
}

/// Toast at the bottom of the window after an agent's change, with Undo.
struct AgentToastView: View {
    @Environment(Store.self) private var store
    var body: some View {
        if let t = store.agentToast {
            HStack(spacing: 10) {
                Image(systemName: "sparkles")
                Text(t.text).lineLimit(1)
                Button("Undo") { store.undoAgentChange() }.buttonStyle(.borderless)
            }
            .font(.callout)
            .padding(.horizontal, 12).padding(.vertical, 7)
            .background(Capsule().fill(.regularMaterial))
            .overlay(Capsule().stroke(Color.secondary.opacity(0.25)))
            .padding(.bottom, 34)
            .transition(.opacity)
            .task(id: t.id) {
                try? await Task.sleep(for: .seconds(4))
                if store.agentToast?.id == t.id { withAnimation { store.agentToast = nil } }
            }
        }
    }
}
