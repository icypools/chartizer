import SwiftUI

/// A menu the core defines (menus.rs): its items, order, labels, checks and when they show are the same on every
/// platform; this draws them as SwiftUI menu items and runs an item by its id.
struct CoreMenuItems: View {
    let items: [[String: Any]]
    let run: (String) -> Void

    var body: some View {
        ForEach(Array(items.enumerated()), id: \.offset) { _, it in
            if it["separator"] as? Bool == true {
                Divider()
            } else if let title = it["section"] as? String {
                Section(title) { CoreMenuItems(items: it["items"] as? [[String: Any]] ?? [], run: run) }
            } else if let sub = it["items"] as? [[String: Any]] {
                Menu { CoreMenuItems(items: sub, run: run) } label: { label(it) }
                    .disabled(it["enabled"] as? Bool == false)
            } else if let hex = it["swatch"] as? String {
                Button { run(it["id"] as? String ?? "") } label: {
                    Label { Text(it["label"] as? String ?? "") } icon: { FlagSwatch.image(hex, checked: it["checked"] as? Bool == true) }
                }
            } else if let on = it["checked"] as? Bool {
                MenuChoice(it["label"] as? String ?? "", icon: (it["icon"] as? String).flatMap(Self.symbol), selected: on) { run(it["id"] as? String ?? "") }
            } else {
                Button(role: it["destructive"] as? Bool == true ? .destructive : nil) {
                    let id = it["id"] as? String ?? ""
                    if let q = Question(it["confirm"], run: { run(id) }) { CoreMenuConfirm.shared.pending = q } else { run(id) }
                } label: { label(it) }
                .disabled(it["enabled"] as? Bool == false)
            }
        }
    }

    @ViewBuilder private func label(_ it: [String: Any]) -> some View {
        let t = it["label"] as? String ?? ""
        if let i = (it["icon"] as? String).flatMap(Self.symbol) { Label(t, systemImage: i) } else { Text(t) }
    }

    /// The core's icon names as SF Symbols. The Mac's menus show only the flag and chart type ones (its menus are
    /// text, as in Finder's); the iPhone's show them all.
    static func symbol(_ name: String) -> String? {
        #if os(macOS)
        guard name.hasPrefix("flag") || name.hasPrefix("chartType:") else { return nil }
        #endif
        return icon(name)
    }

    static func icon(_ name: String) -> String? {
        if name.hasPrefix("chartType:") { return ChartType(rawValue: String(name.dropFirst(10)))?.icon }
        return ["chart": "chart.xyaxis.line", "compare": "plus.forwardslash.minus", "flag": "flag", "flag.slash": "flag.slash",
                "portfolio": "briefcase", "calendar": "calendar", "section": "arrow.right.square",
                "addSection": "rectangle.split.1x2", "removeSection": "rectangle.badge.minus", "rename": "pencil",
                "expand": "chevron.right", "collapse": "chevron.down", "newList": "plus.rectangle.on.rectangle",
                "trash": "trash", "reload": "arrow.clockwise", "layers": "square.3.layers.3d", "save": "square.and.arrow.down", "saveAs": "plus.square.on.square",
                "revert": "arrow.uturn.backward", "indicators": "function", "charts": "square.grid.2x2", "layouts": "rectangle.3.group",
                "screener": "line.3.horizontal.decrease.circle",
                "options": "list.bullet.rectangle", "curve": "chart.line.uptrend.xyaxis", "financials": "chart.bar.doc.horizontal"][name]
    }

    /// The same items as the chart's AppKit-backed menu entries (StableMenu.swift), which stay put while the chart redraws.
    static func entries(_ items: [[String: Any]], run: @escaping (String) -> Void) -> [MenuEntry] {
        items.map { it in
            if it["separator"] as? Bool == true { return .divider }
            let label = it["label"] as? String ?? "", id = it["id"] as? String ?? ""
            if let sub = it["items"] as? [[String: Any]] { return .submenu(label, entries(sub, run: run)) }
            return .action(label, icon: (it["icon"] as? String).flatMap(symbol), enabled: it["enabled"] as? Bool != false,
                           destructive: it["destructive"] as? Bool == true) { run(id) }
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
    init?(_ q: Any?, run: @escaping () -> Void) {
        guard let q = q as? [String: Any] else { return nil }
        title = q.text("title"); message = q.text("message"); button = q.text("button"); self.run = run
    }
}

extension View {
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
    private static let keys: [String: [KeyboardShortcut]] = Dictionary(groups.flatMap { $0.list("items") }.map {
        ($0.text("id"), ($0["keys"] as? [String] ?? []).compactMap(shortcut))
    }, uniquingKeysWith: { a, _ in a })

    static func key(_ id: String) -> KeyboardShortcut? { keys[id]?.first }
    /// The combinations that work beside the one the menu shows.
    static func others(_ id: String) -> [KeyboardShortcut] { Array((keys[id] ?? []).dropFirst()) }
    /// Whether a key press is shortcut `id`, for the lists and fields that take their own keys.
    static func pressed(_ id: String, _ k: KeyPress) -> Bool { pressed(id, k.key, k.modifiers) }
    static func pressed(_ id: String, _ key: KeyEquivalent, _ held: EventModifiers) -> Bool {
        (keys[id] ?? []).contains { $0.key == key && $0.modifiers == held.intersection([.command, .shift, .option, .control]) }
    }

    private static let named: [String: KeyEquivalent] = ["return": .return, "escape": .escape, "backspace": .delete, "delete": .delete,
                                                         "up": .upArrow, "down": .downArrow]
    private static func shortcut(_ keys: String) -> KeyboardShortcut? {
        let parts = keys.split(separator: "+").map(String.init)
        guard let last = parts.last, let key = named[last] ?? last.first.map({ KeyEquivalent($0) }) else { return nil }
        var held: EventModifiers = []
        for (name, m) in [("mod", .command), ("shift", .shift), ("alt", .option)] as [(String, EventModifiers)] where parts.contains(name) { held.insert(m) }
        return KeyboardShortcut(key, modifiers: held)
    }
}
