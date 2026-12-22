import SwiftUI

// A chart's setup as it is saved, and the Layouts menu. The saved layouts themselves (layouts.json) are the core's
// (window.rs, layouts.rs); the Store keeps the file's text.

struct ChartLayout: Codable, Identifiable, Equatable {
    var id = UUID()
    var name: String
    var interval: Interval
    var chartStyle: CoreRecord
    var studies: [CoreRecord]
    var movingAverages: [CoreRecord]
    var hidden: [String]
    var logScale: Bool, percentScale: Bool, inverted: Bool, autoScale: Bool, extendedHours: Bool
    /// Saved only when "Include Symbol" is on.
    var symbol: String?
    var compares: [String]?
    /// Visual order on the price chart, back to front; nil or empty: the shipped order.
    var layers: [String]? = nil
    /// The Volume indicator: nil (on; layouts from before it could be removed) or false (removed).
    var volume: Bool? = nil
    /// true: a compare turned % on, and removing the last one turns it off.
    var percentFromCompare: Bool? = nil
}

extension Store {
    func captureLayout(name: String, includeSymbol: Bool) -> ChartLayout {
        ChartLayout(name: name, interval: interval, chartStyle: chartStyle, studies: studies, movingAverages: movingAverages,
                    hidden: Array(hiddenSeries).sorted(), logScale: logScale, percentScale: percentScale, inverted: inverted,
                    autoScale: autoScale, extendedHours: extendedHours,
                    symbol: includeSymbol ? selectedSymbol : nil, compares: includeSymbol ? compareSymbols : nil,
                    layers: layerOrder.isEmpty ? nil : layerOrder, volume: volumeOn ? nil : false,
                    percentFromCompare: percentFromCompare ? true : nil)
    }

    private static var layoutsURL: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("layouts.json") }

    func loadLayouts() { layoutsFile = UserFile.read(Self.layoutsURL).map { String(decoding: $0, as: UTF8.self) } ?? "" }

    func setLayouts(_ text: String) {
        layoutsFile = text
        try? FileManager.default.createDirectory(at: Self.layoutsURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(text.utf8), to: Self.layoutsURL)
    }

    /// The Layouts menu: "items", the current layout's "name", whether the chart was "modified" since.
    var layoutMenu: [String: Any] { readWindow("layoutMenu", ["file": layoutsFile]) as? [String: Any] ?? [:] }

    /// Runs a grid, sync or layout item of a core menu; one that needs a name asks for it, and runs again with it.
    @discardableResult func runWindowMenu(_ id: String, name: String? = nil) -> NameAsk? {
        let r = editWindow(["op": "menu", "id": id, "name": name ?? NSNull(), "file": layoutsFile])
        return (r["ask"] as? [String: Any]).map { a in NameAsk(a) { [weak self] n in self?.runWindowMenu(a.text("id"), name: n) } }
    }
}

/// "Layout" menu in the top bar: switch, save, save as, rename, delete.
struct LayoutMenu: View {
    @Environment(Store.self) private var store
    /// Icon only (narrow top bar).
    var compact = false
    @StateVar private var ask: NameAsk?

    var body: some View {
        let m = store.layoutMenu
        Menu {
            CoreMenuItems(items: m.list("items")) { ask = store.runWindowMenu($0) }
        } label: {
            HStack(spacing: 3) {
                Image(systemName: "rectangle.3.group")
                if !compact { Text(m.text("name")).lineLimit(1) }
                if m["modified"] as? Bool == true { Circle().fill(Color.secondary).frame(width: 5, height: 5).tip(W("changedSinceSaved")) }
            }
        }
        .borderlessMenu().fixedSize()
        .tip(W("savedLayouts"))
        #if os(macOS)
        // ⌘S: the menu's Save Layout (the core's items carry no shortcuts).
        .background {
            Button(W("saveLayout")) { ask = store.runWindowMenu("save") }
            .keyboardShortcut(Shortcut.key("saveLayout")).opacity(0).frame(width: 0, height: 0).accessibilityHidden(true)
        }
        #endif
        .namePrompt($ask)
    }
}
