import SwiftUI

extension Store {
    /// The shown list as the core gives it (list_ui.rs `view`): its "rows" that show (a ticker's, or a section's header with
    /// "section"), the "lists" for the tabs, what its + does ("add"); asked again when it or what is folded changes.
    var listPanel: [String: Any] {
        Core.shared.turn("watchlists"); Core.shared.turn("prefs")
        return RustCore.answer("listView")
    }

    /// A watchlist menu's items (list_ui.rs `menu`), the same on every platform.
    func listMenu(_ menu: String, _ about: [String: Any] = [:]) -> [[String: Any]] {
        Core.shared.turn("watchlists"); Core.shared.turn("prefs")
        return here("listMenu", about.merging(["menu": menu]) { a, _ in a }).list("items")
    }

    /// Does what a watchlist's menu item, key or drag means for the `about` row ("symbol"), "section" or "list" (list_ui.rs
    /// `run`), after the name it asks for. `openChart`: it leaves the page it came from for the chart. True: done, so the
    /// search it came from closes.
    @discardableResult func runList(_ item: String, _ about: [String: Any] = [:], openChart: @escaping () -> Void = {}) -> Bool {
        let r = here("listRun", about.merging(["id": item]) { a, _ in a })
        if let q = r["ask"] as? [String: Any] {
            nameAsk = NameAsk(q) { [weak self] n in self?.runList(item, about.merging(["name": n]) { $1 }, openChart: openChart) }
        }
        if let p = r["problem"] as? String { Core.shared.notices.problem = p } else if r.on("close") { openChart() }
        switch r["panel"] as? String {
        case "flagColors": flagColorsShown = true
        case let p?: open(p)
        default: break
        }
        return r.on("done")
    }

    /// Rows dragged in the shown list, by their places in it.
    func moveRows(_ from: IndexSet, to: Int) { runList("moveRows", ["from": Array(from), "to": to]) }
}

extension [String: Any] {
    /// What an empty watchlist shows in its place.
    @ViewBuilder @MainActor var emptyList: some View {
        if int("count") == 0 { ContentUnavailableView(text("emptyTitle"), systemImage: "list.bullet", description: Text(text("emptyText"))) }
    }
}

/// A name the core asks for before it does something (an empty one does nothing).
struct NameAsk: Identifiable {
    let id = UUID()
    let title: String, message: String, name: String, placeholder: String
    let save: (String) -> Void
    init(_ d: [String: Any], save: @escaping (String) -> Void) {
        title = d.text("title"); message = d.text("message"); name = d.text("name"); placeholder = d.text("placeholder"); self.save = save
    }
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
                Button(W("save")) { a.save(text) }
                Button(W("cancel"), role: .cancel) {}
            } message: { a in Text(a.message) }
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
            if !ask.message.isEmpty { Text(ask.message).font(.callout).foregroundStyle(.secondary).frame(width: 260, alignment: .leading) }
            TextField(ask.placeholder, text: $name).textFieldStyle(.roundedBorder).frame(width: 260)
                .onSubmit { save() }
            HStack {
                Spacer()
                Button(W("cancel")) { dismiss() }.keyboardShortcut(.cancelAction).glassButton()
                Button(W("save")) { save() }.keyboardShortcut(.defaultAction).glassProminentButton()
            }
        }
        .padding(16)
        .dismissOnOutsideClick()
    }

    private func save() { ask.save(name); dismiss() }
}
#endif

/// A search result's buttons: + (add to the current watchlist, into a section, or to another list; a check when it's
/// already in the list) and compare (the toolbar's compare icon).
struct SearchHitButtons: View {
    @Environment(Store.self) private var store
    let hit: [String: Any]
    var onDone: () -> Void = {}
    /// Beside `onDone`, once it is compared: the phone goes to the chart.
    var openChart: () -> Void = {}

    private func run(_ item: String) { if store.runList(item, ["symbol": hit.symbol], openChart: openChart) { onDone() } }

    var body: some View {
        HStack(spacing: 2) {
            let tip = hit.text("addTip")
            if hit.on("inList") {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.secondary).frame(width: 26, height: 22)
                    .contentShape(Rectangle())
                    .tip(tip).accessibilityLabel(tip)
            } else {
                // Places in the shown list, then the other lists.
                Menu { CoreMenuItems(items: store.listMenu("add", ["symbol": hit.symbol]), run: run) } label: {
                    Image(systemName: "plus").frame(width: 26, height: 22).contentShape(Rectangle())
                }
                .borderlessMenu()
                .menuIndicator(.hidden)
                #if os(macOS)
                .fixedSize()
                #endif
                .tip(tip).accessibilityLabel(tip)
            }
            Button { run("compare") } label: {
                Image(systemName: "plus.circle").frame(width: 26, height: 22).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .tip(W("compareWithChart")).accessibilityLabel(W("compareWithChart"))
        }
    }
}
