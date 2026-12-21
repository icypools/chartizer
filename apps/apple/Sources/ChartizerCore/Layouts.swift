import SwiftUI

// Saved chart layouts: timeframe, chart type and style, indicators (with pane order and heights), moving averages,
// what's hidden, the scale toggles, and optionally the symbol and compares. Kept in layouts.json next to the
// other local settings; "Default" is built in (the shipped defaults) and can't be overwritten.

struct ChartLayout: Codable, Identifiable, Equatable {
    var id = UUID()
    var name: String
    var interval: Interval
    var chartStyle: ChartStyle
    var studies: [Study]
    var movingAverages: [MovingAverage]
    var hidden: [String]
    var logScale: Bool, percentScale: Bool, inverted: Bool, autoScale: Bool, extendedHours: Bool
    /// Saved only when "Include Symbol" is on.
    var symbol: String?
    var compares: [String]?
    /// The window's whole chart grid, when it had more than one chart (Grid.swift).
    var grid: GridSnapshot?
    /// Visual order on the price chart, back to front (Layers.swift); nil or empty: the shipped order.
    var layers: [String]? = nil
    /// The Volume indicator: nil (on; layouts from before it could be removed) or false (removed).
    var volume: Bool? = nil

    static let defaultID = UUID(uuidString: "00000000-0000-0000-0000-000000000001")!
    static var builtInDefault: ChartLayout {
        ChartLayout(id: defaultID, name: "Default", interval: Defaults.interval, chartStyle: Defaults.chartStyle,
                    studies: Defaults.studies, movingAverages: Defaults.movingAverages, hidden: [],
                    logScale: Defaults.logScale, percentScale: Defaults.percentScale, inverted: Defaults.inverted,
                    autoScale: Defaults.autoScale, extendedHours: Defaults.extendedHours)
    }

    /// Same chart setup, ignoring id and name (for the "modified" dot): layouts.rs `swift_same_setup`. Compared
    /// without ids: the built-in Default makes its moving averages afresh (new ids) each time it's read.
    func sameSetup(as o: ChartLayout) -> Bool {
        guard let a = RustCore.encoded(self), let b = RustCore.encoded(o) else { return false }
        return RustCore.call("sameSetup", ["a": a, "b": b])?["r"] as? Bool ?? false
    }
}

enum LayoutFile {
    struct Contents: Codable { var layouts: [ChartLayout]; var current: UUID?; var includeSymbol: Bool? }
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("layouts.json") }
    static func load() -> Contents? { UserFile.read(url).flatMap { try? JSONDecoder().decode(Contents.self, from: $0) } }
    /// The file's text (layouts.rs `swift_layouts_text`).
    static func text(_ c: Contents) -> String? {
        RustCore.encoded(c).flatMap { RustCore.call("layoutsText", ["contents": $0])?["text"] as? String }
    }
    static func save(_ c: Contents) {
        guard let t = text(c) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: url)
    }
}

extension Store {
    var allLayouts: [ChartLayout] { [ChartLayout.builtInDefault] + layouts }
    var currentLayout: ChartLayout { allLayouts.first { $0.id == currentLayoutID } ?? .builtInDefault }
    var layoutModified: Bool { !captureLayout(name: "", includeSymbol: false).sameSetup(as: currentLayout) }

    func captureLayout(name: String, includeSymbol: Bool) -> ChartLayout {
        ChartLayout(name: name, interval: interval, chartStyle: chartStyle, studies: studies, movingAverages: movingAverages,
                    hidden: Array(hiddenSeries).sorted(), logScale: logScale, percentScale: percentScale, inverted: inverted,
                    autoScale: autoScale, extendedHours: extendedHours,
                    symbol: includeSymbol ? selectedSymbol : nil, compares: includeSymbol ? compareSymbols : nil,
                    layers: layerOrder.isEmpty ? nil : layerOrder, volume: volumeOn ? nil : false)
    }

    func applyLayout(_ l: ChartLayout) {
        if let g = l.grid {
            applyGrid(g, keepSymbols: l.symbol == nil)
        } else if let w = windowIndex(liveWindow), chartWindows[w].cells.count > 1 {
            // A one-chart layout on a grid: back to one chart, the active one.
            setPreset(.single)
        }
        chartStyle = l.chartStyle; studies = l.studies; movingAverages = l.movingAverages; volumeOn = l.volume ?? true
        hiddenSeries = Set(l.hidden); LocalPrefs.shared.set(l.hidden, forKey: "chart.hidden")
        layerOrder = l.layers ?? []
        logScale = l.logScale; percentScale = l.percentScale; inverted = l.inverted; autoScale = l.autoScale
        extendedHours = l.extendedHours
        if let s = l.symbol { selectedSymbol = s }
        if let c = l.compares { compareSymbols = c; compareBars = [:]; Task { await loadCompares() } }
        interval = l.interval
        applyLayoutEdit(["op": "select", "id": l.id.uuidString])
        saveLayouts()
    }

    /// One of the layout edits in layouts.rs (`swift_layouts_apply`) on the saved layouts and the current id.
    func applyLayoutEdit(_ op: [String: Any]) {
        guard let text = RustCore.encoded(layouts),
              let r = RustCore.call("layoutsApply", ["layouts": text, "current": currentLayoutID.uuidString, "op": op]),
              let lt = r["layouts"] as? String, let l = try? JSONDecoder().decode([ChartLayout].self, from: Data(lt.utf8)),
              let cur = (r["current"] as? String).flatMap(UUID.init(uuidString:)) else { return }
        if l != layouts { layouts = l }
        if cur != currentLayoutID { currentLayoutID = cur }
    }

    /// Overwrites the current layout (not the built-in default).
    func saveCurrentLayout() {
        guard let old = layouts.first(where: { $0.id == currentLayoutID }) else { return }
        var l = captureLayout(name: old.name, includeSymbol: old.symbol != nil || layoutIncludesSymbol)
        l.grid = multiGridSnapshot()
        guard let lt = RustCore.encoded(l) else { return }
        applyLayoutEdit(["op": "save", "layout": lt])
        saveLayouts()
    }

    func saveLayoutAs(_ name: String) {
        var l = captureLayout(name: name, includeSymbol: layoutIncludesSymbol)
        l.grid = multiGridSnapshot()
        guard let lt = RustCore.encoded(l) else { return }
        applyLayoutEdit(["op": "saveAs", "layout": lt])
        saveLayouts()
    }

    func renameLayout(_ id: UUID, to name: String) {
        if layouts.contains(where: { $0.id == id }) { applyLayoutEdit(["op": "rename", "id": id.uuidString, "name": name]); saveLayouts() }
    }

    func deleteLayout(_ id: UUID) {
        applyLayoutEdit(["op": "delete", "id": id.uuidString])
        saveLayouts()
    }

    /// The live window's grid, if it has more than one chart.
    func multiGridSnapshot() -> GridSnapshot? {
        guard let g = gridSnapshot(), g.cells.count > 1 else { return nil }
        return g
    }

    func saveLayouts() {
        LayoutFile.save(.init(layouts: layouts, current: currentLayoutID, includeSymbol: layoutIncludesSymbol))
    }

    func loadLayouts() {
        guard let c = LayoutFile.load() else { return }
        layouts = c.layouts
        currentLayoutID = c.current ?? ChartLayout.defaultID
        layoutIncludesSymbol = c.includeSymbol ?? false
    }
}

/// "Layout" menu in the top bar: switch, save, save as, rename, delete.
struct LayoutMenu: View {
    @Environment(Store.self) private var store
    /// Icon only (narrow top bar).
    var compact = false
    @StateVar private var nameEdit: NameEdit?
    struct NameEdit: Identifiable { let id = UUID(); let rename: UUID?; let name: String }

    var body: some View {
        let cur = store.currentLayout
        let builtIn = cur.id == ChartLayout.defaultID
        Menu {
            ForEach(store.allLayouts) { l in
                MenuChoice(l.name, selected: l.id == cur.id) { store.applyLayout(l) }
            }
            Divider()
            Button("Save Layout") { builtIn ? (nameEdit = NameEdit(rename: nil, name: "")) : store.saveCurrentLayout() }
                .keyboardShortcut("s", modifiers: [.command])
            Button("Save As…") { nameEdit = NameEdit(rename: nil, name: builtIn ? "" : cur.name + " copy") }
            Button("Rename…") { nameEdit = NameEdit(rename: cur.id, name: cur.name) }.disabled(builtIn)
            Button("Revert Changes") { store.applyLayout(cur) }.disabled(!store.layoutModified)
            Button("Delete \"\(cur.name)\"", role: .destructive) { store.deleteLayout(cur.id) }.disabled(builtIn)
            Divider()
            Toggle("Include Symbol and Compares", isOn: Binding(get: { store.layoutIncludesSymbol },
                                                                 set: { store.layoutIncludesSymbol = $0; store.saveLayouts() }))
        } label: {
            HStack(spacing: 3) {
                Image(systemName: "rectangle.3.group")
                if !compact { Text(cur.name).lineLimit(1) }
                if store.layoutModified { Circle().fill(Color.secondary).frame(width: 5, height: 5).tip("Changed since saved") }
            }
        }
        .borderlessMenu().fixedSize()
        .tip("Chart layouts: indicators, chart type, timeframe and options")
        .sheet(item: $nameEdit) { e in
            SectionNameSheet(title: e.rename == nil ? "Save layout as" : "Rename layout", name: e.name, placeholder: "Layout name") { n in
                if let id = e.rename { store.renameLayout(id, to: n) } else { store.saveLayoutAs(n) }
            }
        }
    }
}
