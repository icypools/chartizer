import SwiftUI

extension Store {
    /// The Layouts menu: "items", the current layout's "name", whether the chart was "modified" since.
    var layoutMenu: [String: Any] {
        Core.shared.turn("layouts")
        return reads("layoutMenu") as? [String: Any] ?? [:]
    }

    /// Runs a grid, sync or layout item of a core menu; one that needs a name asks for it, and runs again with it.
    @discardableResult func runWindowMenu(_ id: String, name: String? = nil) -> NameAsk? {
        let r = does("menu", ["id": id, "name": name ?? NSNull()])
        Core.shared.changed(["layouts"])
        return (r["ask"] as? [String: Any]).map { a in NameAsk(a) { [weak self] n in self?.runWindowMenu(a.id, name: n) } }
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
                if m.on("modified") { Circle().fill(Color.secondary).frame(width: 5, height: 5).tip(W("changedSinceSaved")) }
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
