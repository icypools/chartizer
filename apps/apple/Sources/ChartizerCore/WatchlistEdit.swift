import SwiftUI

/// The shown watchlist as the core gives it (list_ui.rs `view`).
struct ListPanel {
    /// A row that shows: a ticker, or a section's header (`section`, with its `title` as a rename starts from).
    struct Row: Identifiable {
        let index: Int, symbol: String, section: String?, title: String, collapsed: Bool
        var id: String { symbol }
    }
    let rows: [Row]
    /// The Portfolios list: its rows don't move.
    let readOnly: Bool
    let count: Int, emptyTitle: String, emptyText: String
    /// What the list's + does: a list menu's item.
    let add: (id: String, label: String)

    fileprivate init(_ v: [String: Any]) {
        rows = v.list("rows").map {
            Row(index: $0["index"] as? Int ?? 0, symbol: $0.text("symbol"), section: $0["section"] as? String, title: $0.text("title"), collapsed: $0["collapsed"] as? Bool ?? false)
        }
        readOnly = v["readOnly"] as? Bool ?? false
        count = v["count"] as? Int ?? 0
        emptyTitle = v.text("emptyTitle"); emptyText = v.text("emptyText")
        let a = v["add"] as? [String: Any] ?? [:]
        add = (a.text("id"), a.text("label"))
    }
}

extension Store {
    /// A watchlist or search question to the core (list_ui.rs) about the saved lists.
    func listCall(_ fn: String, _ args: [String: Any]) -> [String: Any] { RustCore.call(fn, aboutLists(args)) ?? [:] }
    func aboutLists(_ args: [String: Any]) -> [String: Any] { args.merging(RustCore.listsJSON(watchlists, selectedListID)) { a, _ in a } }

    /// The shown list; asked again when it or the collapsed sections change.
    var listPanel: ListPanel {
        let l = currentList
        if let c = listPanelCache, c.list == l, c.collapsed == collapsedSections { return c.panel }
        let p = ListPanel(listCall("listView", ["collapsed": Array(collapsedSections), "platform": Platform.isMac ? "mac" : "ios"]))
        listPanelCache = (l, collapsedSections, p)
        return p
    }

    /// A watchlist menu's items (list_ui.rs `menu`), the same on every platform.
    func listMenu(_ menu: String, _ about: [String: Any] = [:]) -> [[String: Any]] {
        var a = about; a["menu"] = menu
        if menu == "row" { a["prefs"] = LocalPrefs.shared.fileText() }
        if menu == "section" { a["collapsed"] = Array(collapsedSections) }
        return listCall("listMenu", a).list("items")
    }

    /// Runs a watchlist menu's item for the `about` row ("symbol"), "section" or "list": what it does is the core's
    /// answer (list_ui.rs `run`). `openChart` goes to the chart (the phone's tab). True: the search it came from closes.
    @discardableResult func runListItem(_ id: String, _ about: [String: Any] = [:], openChart: () -> Void = {}) -> Bool {
        var a = about; a["id"] = id; a["charted"] = selectedSymbol ?? ""
        let r = listCall("listRun", a)
        if let p = r["problem"] as? String { notices.problem = p }
        if let e = r["edit"] as? [String: Any] {
            if let q = r["ask"] as? [String: Any] {
                listAsk = NameAsk(q) { [weak self] n in self?.applyListEdit(e.merging(["name": n]) { $1 }) }
            } else { applyListEdit(e) }
        }
        if let f = r["flag"] as? [String: Any] { editFlags(f) }
        if let s = r["toggle"] as? String { toggleCollapsed(s) }
        if let s = r["compare"] as? String, addCompare(s), r["close"] as? Bool == true { openChart() }
        let panel = r["panel"] as? String
        if let s = (r["open"] ?? r["show"]) as? String {
            selectedSymbol = s
            if r["open"] != nil || panel != nil { openChart() }
        }
        switch panel {
        case "search": searchForCompare = false; searchText = ""; showSearch = true
        case "portfolio": openPanel("portfolio")
        case "flagColors": flagColorsShown = true
        default: break
        }
        return r["done"] as? Bool ?? false
    }

    /// One of the list edits in watchlist.rs (`Lists::apply`) on the watchlists and the selection.
    func applyListEdit(_ op: [String: Any]) {
        guard let r = RustCore.call("wlApply", aboutLists(["op": op])).flatMap(RustCore.lists) else { return }
        if r.lists != watchlists { watchlists = r.lists; showLive() }
        if r.selected != selectedListID { selectedListID = r.selected }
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
    var confirm: CoreMenuConfirm.Pending?

    init() {}
    @MainActor init(_ r: [String: Any], act: @escaping @MainActor (_ op: String, _ args: [String: Any]) -> Void) {
        if let q = r["ask"] as? [String: Any] { name = NameAsk(q) { act(q.text("op"), ["name": $0]) } }
        if let c = r["confirm"] as? [String: Any] {
            confirm = .init(title: c.text("title"), message: c.text("message"), button: c.text("button")) { act(c.text("op"), [:]) }
        }
    }
}

extension View {
    func stepQuestion(_ q: Binding<StepQuestion>) -> some View {
        namePrompt(q.name)
            .confirmationDialog(q.wrappedValue.confirm?.title ?? "", isPresented: Binding(get: { q.wrappedValue.confirm != nil }, set: { if !$0 { q.wrappedValue.confirm = nil } }),
                                titleVisibility: .visible, presenting: q.wrappedValue.confirm) { c in
                Button(c.button, role: .destructive) { c.run() }
            } message: { c in if !c.message.isEmpty { Text(c.message) } }
    }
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
            let m = store.listCall("listMenu", ["menu": "add", "symbol": symbol])
            if m["inList"] as? Bool == true {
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
