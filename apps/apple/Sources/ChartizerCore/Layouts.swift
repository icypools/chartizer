import SwiftUI

/// "Layout" menu in the top bar: switch, save, save as, rename, delete.
struct LayoutMenu: View {
    @Environment(Store.self) private var store
    /// Icon only (narrow top bar).
    var compact = false

    var body: some View {
        // The current layout's name, and whether the chart was changed since.
        let _ = Core.shared.turn("layouts")
        let _ = store.touched
        let m = store.here("windowMenu", ["menu": "layouts"])
        Menu {
            CoreMenuItems(items: m.list("items")) { store.run($0) }
        } label: {
            HStack(spacing: 3) {
                Image(systemName: "rectangle.3.group")
                if !compact { Text(m.name).lineLimit(1) }
                if m.on("modified") { Circle().fill(Color.secondary).frame(width: 5, height: 5).tip(W("changedSinceSaved")) }
            }
        }
        .borderlessMenu().fixedSize()
        .tip(W("savedLayouts"))
        #if os(macOS)
        // ⌘S: the menu's Save Layout (the core's items carry no shortcuts).
        .background {
            Button(W("saveLayout")) { store.run("save") }
                .keyboardShortcut(Shortcut.key("saveLayout")).opacity(0).frame(width: 0, height: 0).accessibilityHidden(true)
        }
        #endif
    }
}
