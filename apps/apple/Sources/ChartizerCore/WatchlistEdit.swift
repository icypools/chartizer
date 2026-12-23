import SwiftUI

/// The shown watchlist as the core gives it (list_ui.rs `view`).
struct ListPanel {
    /// A row that shows: a ticker (`title`: its short name; `flag`: its color), or a section's header (`section`, with its `title`).
    struct Row: Identifiable {
        let index: Int, symbol: String, section: String?, title: String, collapsed: Bool, flag: String?
        var id: String { symbol }
    }
    let rows: [Row]
    /// The Portfolios list: its rows don't move.
    let readOnly: Bool
    let count: Int
    private let emptyTitle: String, emptyText: String
    /// What an empty list shows in its place.
    @ViewBuilder @MainActor var emptyView: some View {
        if count == 0 { ContentUnavailableView(emptyTitle, systemImage: "list.bullet", description: Text(emptyText)) }
    }
    /// What the list's + does: a list menu's item.
    let add: (id: String, label: String)

    let id: String, name: String
    /// Every list, for the tabs.
    let lists: [[String: Any]]

    fileprivate init(_ v: [String: Any]) {
        rows = v.list("rows").map {
            Row(index: $0["index"] as? Int ?? 0, symbol: $0.text("symbol"), section: $0["section"] as? String,
                title: $0["section"] is String ? $0.text("title") : $0.text("display"), collapsed: $0.on("collapsed"), flag: $0["flag"] as? String)
        }
        (id, name, lists) = (v.id, v.text("name"), v.list("lists"))
        readOnly = v.on("readOnly")
        count = v["count"] as? Int ?? 0
        emptyTitle = v.text("emptyTitle"); emptyText = v.text("emptyText")
        add = (v.object("add").id, v.object("add").text("label"))
    }
}

extension Store {
    /// The shown list; asked again when it or what is folded changes.
    var listPanel: ListPanel {
        Core.shared.turn("watchlists"); Core.shared.turn("prefs")
        return ListPanel(RustCore.answer("listView", ["platform": Platform.name]))
    }

    /// A watchlist menu's items (list_ui.rs `menu`), the same on every platform.
    func listMenu(_ menu: String, _ about: [String: Any] = [:]) -> [[String: Any]] { menuAbout(menu, about).list("items") }
    fileprivate func menuAbout(_ menu: String, _ about: [String: Any]) -> [String: Any] {
        Core.shared.turn("watchlists"); Core.shared.turn("prefs")
        return here("listMenu", about.merging(["menu": menu]) { a, _ in a })
    }

    /// Runs a watchlist menu's item for the `about` row ("symbol"), "section" or "list": the core does it (list_ui.rs
    /// `run`, effects.rs), after the name it asks for. `openChart` goes to the chart (the phone's tab). True: the search it
    /// came from closes.
    @discardableResult func runListItem(_ item: String, _ about: [String: Any] = [:], openChart: @escaping () -> Void = {}) -> Bool {
        let r = here("listRun", about.merging(["id": item]) { a, _ in a })
        if let q = r["ask"] as? [String: Any] {
            listAsk = NameAsk(q) { [weak self] n in self?.runListItem(item, about.merging(["name": n]) { $1 }, openChart: openChart) }
            return false
        }
        listsChanged()
        let panel = r["panel"] as? String
        if let p = r["problem"] as? String {
            Core.shared.notices.problem = p
        } else if r.on("close") || panel == "portfolio" { openChart() }
        switch panel {
        case "search": searchForCompare = false; searchText = ""; showSearch = true
        case "portfolio": openPanel("portfolio")
        case "flagColors": flagColorsShown = true
        default: break
        }
        return r.on("done")
    }

    /// One of the list edits in watchlist.rs (`WatchlistFile::apply`).
    func editList(_ op: String, _ args: [String: Any] = [:]) {
        RustCore.answer("listApply", ["op": args.merging(["op": op]) { a, _ in a }])
        listsChanged()
    }
    private func listsChanged() {
        Core.shared.changed(["watchlists", "prefs"])
        again()
    }
    /// Folds a section, or opens it.
    func toggleSection(_ name: String) { runListItem("toggle", ["section": name]) }

    /// Rows dragged in the shown list, where a folded section's are left out: their places in the whole list.
    func moveShownRows(_ from: IndexSet, to: Int) {
        let p = listPanel
        editList("move", ["from": from.map { p.rows[$0].index }, "to": to < p.rows.count ? p.rows[to].index : p.count])
    }
}

/// A name the core asks for before it runs a menu item (window.rs `Done::ask`, list_ui.rs `run`).
struct NameAsk: Identifiable {
    let id = UUID()
    let title: String, name: String, placeholder: String
    let save: (String) -> Void
    init(_ d: [String: Any], save: @escaping (String) -> Void) {
        title = d.text("title"); name = d.text("name"); placeholder = d.text("placeholder"); self.save = save
    }
    /// A typed name; nil for an empty one.
    static func typed(_ s: String) -> String? { let n = s.trimmingCharacters(in: .whitespaces); return n.isEmpty ? nil : n }
}

extension View {
    /// Asks for the name in `ask`: a sheet on the Mac, an alert on the phone.
    func namePrompt(_ ask: Binding<NameAsk?>) -> some View { modifier(NamePrompt(ask: ask)) }
}

/// The question a desk's answer asks before a step ("ask" for a name, "confirm" for a yes; screener_desk.rs,
/// portfolio_desk.rs), and then that step.
struct StepQuestion {
    var name: NameAsk?
    var confirm: Question?

    init() {}
    @MainActor init(_ r: [String: Any], act: @escaping @MainActor (_ op: String, _ args: [String: Any]) -> Void) {
        if let q = r["ask"] as? [String: Any] { name = NameAsk(q) { act(q.text("op"), ["name": $0]) } }
        if let c = r["confirm"] as? [String: Any] { confirm = Question(c) { act(c.text("op"), [:]) } }
    }
}

extension View {
    func stepQuestion(_ q: Binding<StepQuestion>) -> some View { namePrompt(q.name).question(q.confirm) }
}

private struct NamePrompt: ViewModifier {
    @Binding var ask: NameAsk?
    #if os(macOS)
    func body(content: Content) -> some View { content.sheet(item: $ask) { NameSheet(ask: $0, name: $0.name) } }
    #else
    @StateVar private var text = ""
    func body(content: Content) -> some View {
        content
            .onChange(of: ask?.id) { if let ask { text = ask.name } }
            .alert(ask?.title ?? "", isPresented: Binding(get: { ask != nil }, set: { if !$0 { ask = nil } }), presenting: ask) { a in
                TextField(a.placeholder, text: $text)
                Button(W("save")) {
                    if let n = NameAsk.typed(text) { a.save(n) }
                }
                Button(W("cancel"), role: .cancel) {}
            }
    }
    #endif
}

#if os(macOS)
private struct NameSheet: View {
    let ask: NameAsk
    @StateVar var name: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(ask.title).font(.headline)
            TextField(ask.placeholder, text: $name).textFieldStyle(.roundedBorder).frame(width: 260)
                .onSubmit { save() }
            HStack {
                Spacer()
                Button(W("cancel")) { dismiss() }.keyboardShortcut(.cancelAction).glassButton()
                Button(W("save")) { save() }.keyboardShortcut(.defaultAction).glassProminentButton()
                    .disabled(NameAsk.typed(name) == nil)
            }
        }
        .padding(16)
        .dismissOnOutsideClick()
    }

    private func save() {
        guard let n = NameAsk.typed(name) else { return }
        ask.save(n); dismiss()
    }
}
#endif

/// A search result's buttons: + (add to the current watchlist, into a section, or to another list; a check when it's
/// already in the list) and compare (the toolbar's compare icon).
struct SearchHitButtons: View {
    @Environment(Store.self) private var store
    let symbol: String
    var onDone: () -> Void = {}
    /// Replaces the default compare (add it and call onDone), e.g. to show the chart afterwards on iPhone.
    var onCompare: ((String) -> Void)? = nil

    var body: some View {
        HStack(spacing: 2) {
            // The core's "add" menu (list_ui.rs `add_menu`): places in the shown list, then the other lists.
            let m = store.menuAbout("add", ["symbol": symbol])
            if m.on("inList") {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.secondary).frame(width: 26, height: 22)
                    .contentShape(Rectangle())
                    .tip(m.text("tip"))
                    .accessibilityLabel(m.text("tip"))
            } else {
                Menu {
                    CoreMenuItems(items: m.list("items")) { if store.runListItem($0, ["symbol": symbol]) { onDone() } }
                } label: {
                    Image(systemName: "plus").frame(width: 26, height: 22).contentShape(Rectangle())
                }
                .borderlessMenu()
                .menuIndicator(.hidden)
                #if os(macOS)
                .fixedSize()
                #endif
                .tip(m.text("tip"))
                .accessibilityLabel(m.text("tip"))
            }
            Button { if let onCompare { onCompare(symbol) } else if store.addCompare(symbol) { onDone() } } label: {
                Image(systemName: "plus.circle").frame(width: 26, height: 22).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .tip(W("compareWithChart"))
            .accessibilityLabel(W("compareWithChart"))
        }
    }
}
