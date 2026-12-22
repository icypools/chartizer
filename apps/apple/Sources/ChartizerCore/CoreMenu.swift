import SwiftUI

/// A menu the core defines (menus.rs): its items, order, labels, checks and when they show are the same on every
/// platform; this draws them as SwiftUI menu items and runs an item by its id.
struct CoreMenuItems: View {
    let items: [[String: Any]]
    /// The shell's own view for an item id (a list only it has, such as the iPhone's crypto Data Source).
    var custom: [String: AnyView] = [:]
    let run: (String) -> Void

    var body: some View {
        ForEach(Array(items.enumerated()), id: \.offset) { _, it in
            if it["separator"] as? Bool == true {
                Divider()
            } else if let v = custom[it["id"] as? String ?? ""] {
                v
            } else if let title = it["section"] as? String {
                Section(title) { CoreMenuItems(items: it["items"] as? [[String: Any]] ?? [], custom: custom, run: run) }
            } else if let sub = it["items"] as? [[String: Any]] {
                Menu { CoreMenuItems(items: sub, custom: custom, run: run) } label: { label(it) }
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
                    if let c = it["confirm"] as? [String: String] {
                        CoreMenuConfirm.shared.pending = .init(title: c["title"] ?? "", message: c["message"] ?? "",
                                                               button: c["button"] ?? "OK") { run(id) }
                    } else { run(id) }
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
        if name.hasPrefix("chartType:") { return ChartType(rawValue: String(name.dropFirst(10)))?.icon }
        #if os(macOS)
        guard name.hasPrefix("flag") else { return nil }
        #endif
        return ["chart": "chart.xyaxis.line", "compare": "plus.forwardslash.minus", "flag": "flag", "flag.slash": "flag.slash",
                "portfolio": "briefcase", "calendar": "calendar", "section": "arrow.right.square",
                "addSection": "rectangle.split.1x2", "removeSection": "rectangle.badge.minus", "rename": "pencil",
                "expand": "chevron.right", "collapse": "chevron.down", "newList": "plus.rectangle.on.rectangle",
                "trash": "trash", "layers": "square.3.layers.3d", "save": "square.and.arrow.down", "saveAs": "plus.square.on.square",
                "revert": "arrow.uturn.backward", "indicators": "function", "charts": "square.grid.2x2", "layouts": "rectangle.3.group",
                "dataSource": "antenna.radiowaves.left.and.right", "screener": "line.3.horizontal.decrease.circle",
                "options": "list.bullet.rectangle", "curve": "chart.line.uptrend.xyaxis", "financials": "doc.text.magnifyingglass"][name]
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
    struct Pending { let title, message, button: String; let run: () -> Void }
    var pending: Pending?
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
}

extension Store {
    /// The watchlists menu (menus.rs `watchlists`); `choices` lists the watchlists to pick from.
    func watchlistsMenu(choices: Bool) -> [[String: Any]] {
        let lists = watchlists.map { ["id": $0.id.uuidString, "name": $0.name] }
        return RustCore.call("watchlistsMenu", ["lists": lists, "current": currentList?.id.uuidString ?? "", "choices": choices])?["items"] as? [[String: Any]] ?? []
    }

    /// A watchlist tab's menu (menus.rs `list_tab`).
    func listTabMenu(_ id: UUID) -> [[String: Any]] {
        let lists = watchlists.map { ["id": $0.id.uuidString, "name": $0.name] }
        return RustCore.call("listTabMenu", ["lists": lists, "id": id.uuidString])?["items"] as? [[String: Any]] ?? []
    }

    /// The Layouts menu (menus.rs `layouts`).
    func layoutMenuItems() -> [[String: Any]] {
        let ls = allLayouts.map { ["id": $0.id.uuidString, "name": $0.name] }
        return RustCore.call("layoutMenu", ["layouts": ls, "current": currentLayout.id.uuidString, "modified": layoutModified,
                                            "includeSymbol": layoutIncludesSymbol])?["items"] as? [[String: Any]] ?? []
    }

    /// Runs a Layouts menu item; `ask(rename, name)` asks for a name (rename nil: Save As).
    func runLayoutMenu(_ id: String, ask: (UUID?, String) -> Void) {
        let cur = currentLayout, builtIn = cur.id == ChartLayout.defaultID
        switch id {
        case "save": saveCurrentLayout()
        case "saveAs": ask(nil, layoutMenuItems().last { $0["id"] as? String == "saveAs" }?["name"] as? String ?? "")
        case "rename": ask(cur.id, cur.name)
        case "revert": applyLayout(cur)
        case "delete": deleteLayout(cur.id)
        case "includeSymbol": layoutIncludesSymbol.toggle(); saveLayouts()
        default:
            if id.hasPrefix("layout:"), let l = allLayouts.first(where: { $0.id.uuidString == id.dropFirst(7) }) { applyLayout(l) }
        }
    }

    /// Runs a watchlists or tab menu's item on list `id`, except the ones that open the view's own prompts
    /// (`addSection`, `newList`, `renameList`); true when it did.
    @discardableResult func runListMenu(_ item: String, list id: UUID) -> Bool {
        switch item {
        case _ where item.hasPrefix("list:"): selectedListID = UUID(uuidString: String(item.dropFirst(5)))
        case "moveLeft": moveList(id, by: -1)
        case "moveRight": moveList(id, by: 1)
        case "deleteList": deleteList(id)
        default: return false
        }
        return true
    }

    /// The flag colors and flags as the core's menus read them (flags.rs `view`).
    var flagsView: [String: Any] { RustCore.call("flags", ["prefs": flagPrefsText]) ?? [:] }

    /// A watchlist row's menu (menus.rs `row`); `open` on the phone, where it also opens the chart.
    func rowMenu(_ sym: String, drag: Bool, open: Bool = false) -> [[String: Any]] {
        guard let l = currentList else { return [] }
        let r = RustCore.call("rowMenu", ["symbol": sym, "list": ["id": l.id.uuidString, "symbols": l.symbols],
                                          "drag": drag, "open": open, "flags": flagsView])
        return r?["items"] as? [[String: Any]] ?? []
    }

    /// A watchlist section header's menu (menus.rs `section_header`).
    func sectionMenu(_ name: String) -> [[String: Any]] {
        RustCore.call("sectionMenu", ["name": name, "collapsed": isCollapsed(name)])?["items"] as? [[String: Any]] ?? []
    }

    /// Runs a section menu's item, except `rename` and `addSection`, which open the view's own prompts; true when it did.
    @discardableResult func runSectionMenu(_ id: String, _ name: String) -> Bool {
        switch id {
        case "toggle": toggleCollapsed(name)
        case "removeSection": editCurrentList { $0.removeSection(name) }
        case "deleteSection": editCurrentList { $0.deleteSectionAndTickers(name) }
        default: return false
        }
        return true
    }

    /// Runs a row menu's item, except the ones that open the view's own prompts (`addSectionAbove`, `flagColors`,
    /// `open`, `editPortfolio`), which the caller handles; true when it did.
    @discardableResult func runRowMenu(_ id: String, _ sym: String) -> Bool {
        let (head, arg) = id.firstIndex(of: ":").map { (String(id[..<$0]), String(id[id.index(after: $0)...])) } ?? (id, "")
        switch head {
        case "compare": addCompare(sym)
        case "flag": setFlag(sym, arg)
        case "unflag": unflag(sym)
        case "unflagAll": unflagAll()
        case "contract": switchContract(row: sym, to: arg)
        case "section": editCurrentList { $0.move(sym, toSection: arg.isEmpty ? nil : arg) }
        case "moveUp", "moveDown":
            guard let l = currentList, let i = l.symbols.firstIndex(of: sym) else { return true }
            let rows = l.symbols.indices.filter { !l.symbols[$0].hasPrefix("###") }
            guard let k = rows.firstIndex(of: i) else { return true }
            let j = head == "moveUp" ? (k > 0 ? rows[k - 1] : nil) : (k + 1 < rows.count ? rows[k + 1] + 1 : nil)
            if let j { moveSymbols(from: IndexSet(integer: i), to: j) }
        case "remove": removeSymbol(sym)
        default: return false
        }
        return true
    }
}
