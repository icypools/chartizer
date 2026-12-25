import SwiftUI

/// A menu the core defines (menus.rs): its items, order, labels, checks and when they show are the same on every
/// platform; this draws them as SwiftUI menu items and runs an item by its id.
struct CoreMenuItems: View {
    let items: [[String: Any]]
    let run: (String) -> Void

    var body: some View {
        ForEach(Array(items.enumerated()), id: \.offset) { _, it in
            let id = it.id, off = !it.on("enabled", absent: true)
            if it.on("separator") {
                Divider()
            } else if let title = it.textOrNil("section") {
                Section(title) { CoreMenuItems(items: it.list("items"), run: run) }
            } else if it.has("items") {
                Menu { CoreMenuItems(items: it.list("items"), run: run) } label: { label(it) }.disabled(off)
            } else if let hex = it.textOrNil("swatch") {
                Button { run(id) } label: {
                    Label { Text(it.text("label")) } icon: { FlagSwatch.image(hex, checked: it.on("checked")) }
                }
            } else if it.has("checked") {
                MenuChoice(it.text("label"), icon: Self.symbol(it), selected: it.on("checked")) { run(id) }
            } else {
                Button(role: it.on("destructive") ? .destructive : nil) {
                    if let q = Question(it.objectOrNil("confirm"), run: { run(id) }) { CoreMenuConfirm.shared.pending = q } else { run(id) }
                } label: { label(it) }
                .disabled(off)
            }
        }
    }

    @ViewBuilder private func label(_ it: [String: Any]) -> some View {
        if let i = Self.symbol(it) { Label(it.text("label"), systemImage: i) } else { Text(it.text("label")) }
    }

    /// An item's icon as SF Symbol. The Mac's menus show only the flag and chart type ones (its menus are text, as in
    /// Finder's); the iPhone's show them all.
    static func symbol(_ it: [String: Any]) -> String? {
        let name = it.text("icon")
        #if os(macOS)
        guard name.hasPrefix("flag") || name.hasPrefix("chartType:") else { return nil }
        #endif
        return icon(name)
    }

    static func icon(_ name: String) -> String? {
        if name.hasPrefix("chartType:") { return chartTypeIcon(String(name.dropFirst(10))) }
        return ["chart": "chart.xyaxis.line", "compare": "plus.forwardslash.minus", "flag": "flag", "flag.slash": "flag.slash",
                "portfolio": "briefcase", "calendar": "calendar", "section": "arrow.right.square",
                "addSection": "rectangle.split.1x2", "removeSection": "rectangle.badge.minus", "rename": "pencil",
                "expand": "chevron.right", "collapse": "chevron.down", "newList": "plus.rectangle.on.rectangle",
                "trash": "trash", "reload": "arrow.clockwise", "layers": "square.3.layers.3d", "save": "square.and.arrow.down", "saveAs": "plus.square.on.square",
                "revert": "arrow.uturn.backward", "undo": "arrow.uturn.backward", "redo": "arrow.uturn.forward", "duplicate": "plus.square.on.square",
                "reset": "arrow.counterclockwise", "indicators": "function", "charts": "square.grid.2x2", "layouts": "rectangle.3.group",
                "screener": "line.3.horizontal.decrease.circle",
                "options": "list.bullet.rectangle", "curve": "chart.line.uptrend.xyaxis", "financials": "chart.bar.doc.horizontal"][name]
    }
}

/// One item of a core menu as a button of its own, with its label or an icon; nothing where the menu hasn't got it.
struct CoreMenuButton: View {
    let items: [[String: Any]], id: String
    var icon: String?
    let run: (String) -> Void

    var body: some View {
        if let it = items.first(where: { $0.id == id }) {
            Button(role: it.on("destructive") ? .destructive : nil) { run(id) } label: {
                if let icon { Image(systemName: icon).frame(width: 22, height: 20) } else { Text(it.text("label")) }
            }
            .disabled(!it.on("enabled", absent: true))
            .help(icon == nil ? "" : it.text("label")).accessibilityLabel(it.text("label"))
        }
    }
}

/// An item the core marks "confirm" asks first: the view showing `coreMenuConfirmations()` puts up the question.
@Observable final class CoreMenuConfirm {
    static let shared = CoreMenuConfirm()
    var pending: Question?
}

/// A question from the core ({title, message, button}) and what a yes runs.
struct Question {
    let title, message, button: String
    let run: () -> Void
    /// nil: nothing to ask.
    init?(_ q: [String: Any]?, run: @escaping () -> Void) {
        guard let q else { return nil }
        title = q.text("title"); message = q.text("message"); button = q.text("button"); self.run = run
    }
}

extension View {
    /// The core's keys at a place (Shortcut.at): `run` gets what they are for.
    func keys(_ place: String, _ run: @escaping (String) -> Void) -> some View {
        onKeyPress(phases: [.down, .repeat]) { k in
            guard let id = Shortcut.at(place, k.key, k.modifiers) else { return .ignored }
            if k.phase == .down || Shortcut.at(place, k.key, k.modifiers, again: true) != nil { run(id) }
            return .handled
        }
    }

    /// Shows the question a core menu's "confirm" item asks before it runs.
    func coreMenuConfirmations() -> some View {
        let c = CoreMenuConfirm.shared
        return alert(c.pending?.title ?? "", isPresented: Binding(get: { c.pending != nil }, set: { if !$0 { c.pending = nil } }),
                     presenting: c.pending) { p in
            Button(p.button, role: .destructive) { p.run() }
            Button(W("cancel"), role: .cancel) {}
        } message: { p in Text(p.message) }
    }

    /// Asks the question set, from the view it is about.
    func question(_ q: Binding<Question?>) -> some View {
        confirmationDialog(q.wrappedValue?.title ?? "", isPresented: Binding(get: { q.wrappedValue != nil }, set: { if !$0 { q.wrappedValue = nil } }),
                           titleVisibility: .visible, presenting: q.wrappedValue) { p in
            Button(p.button, role: .destructive) { p.run() }
        } message: { p in if !p.message.isEmpty { Text(p.message) } }
    }
}

/// The core's keyboard shortcuts (shortcuts.rs) by id.
enum Shortcut {
    /// The table's groups, as Help → Keyboard Shortcuts lists them.
    static let groups = (RustCore.call("shortcuts", [:]) ?? [:]).list("groups")
    private static let keys: [String: [KeyboardShortcut]] = Dictionary(groups.flatMap { $0.list("items") }.filter { $0.text("at") == "window" }.map {
        ($0.text("id"), $0.texts("keys").compactMap(shortcut))
    }, uniquingKeysWith: { a, _ in a })

    static func key(_ id: String) -> KeyboardShortcut? { keys[id]?.first }
    /// The combinations that work beside the one the menu shows.
    static func others(_ id: String) -> [KeyboardShortcut] { Array((keys[id] ?? []).dropFirst()) }
    /// What a key press runs at a `place` that takes its own keys ("list", "chart", "search"). `again`: it is held down;
    /// `window`: whose chart it is, nothing when that has nothing selected and no tool.
    static func at(_ place: String, _ key: KeyEquivalent, _ held: EventModifiers, again: Bool = false, window: String? = nil) -> String? {
        let mods = [(EventModifiers.control, "ctrl"), (.command, "mod"), (.shift, "shift"), (.option, "alt")].filter { held.contains($0.0) }.map(\.1)
        let name = named.first { $0.value.contains(key) }?.key ?? String(key.character)
        return RustCore.answer("shortcut", ["at": place, "keys": (mods + [name]).joined(separator: "+"), "held": again, "window": window as Any? ?? NSNull()]).textOrNil("id")
    }

    /// (The Mac's Backspace arrives as U+007F, SwiftUI's `.delete` is U+0008.)
    private static let named: [String: [KeyEquivalent]] = ["return": [.return], "escape": [.escape], "backspace": [.delete, "\u{7F}"],
                                                           "delete": [.deleteForward], "up": [.upArrow], "down": [.downArrow]]
    private static func shortcut(_ keys: String) -> KeyboardShortcut? {
        let parts = keys.split(separator: "+").map(String.init)
        guard let last = parts.last, let key = named[last]?.first ?? last.first.map({ KeyEquivalent($0) }) else { return nil }
        var held: EventModifiers = []
        for (name, m) in [("mod", .command), ("shift", .shift), ("alt", .option)] as [(String, EventModifiers)] where parts.contains(name) { held.insert(m) }
        return KeyboardShortcut(key, modifiers: held)
    }
}
