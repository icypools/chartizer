import SwiftUI

/// The Portfolios window's desk in the core (portfolio_desk.rs): its last answer, and the steps on it.
@MainActor @Observable
final class PortfolioDesk {
    private(set) var page = FinPage([:])
    @ObservationIgnored private let id = UUID().uuidString
    @ObservationIgnored private weak var store: Store?
    @ObservationIgnored private var close: () -> Void = {}

    var editor: FinPage { FinPage(page.v["editor"] as? [String: Any] ?? [:]) }
    var from: FinPage { FinPage(page.v["from"] as? [String: Any] ?? [:]) }

    /// Opened on a portfolio's chart: that one.
    func open(_ store: Store, close: @escaping () -> Void) {
        (self.store, self.close) = (store, close)
        act("open", store.chartAnswer(["cmd": "portfolio"])["now"] as? [String: Any] ?? [:])
    }

    func closed() {
        store = nil
        _ = RustCore.call("portfolioDo", ["desk": id, "op": "close"])
    }

    /// A step (`act`) and its answer; what it needs from the network follows in the background.
    func act(_ op: String, _ args: [String: Any] = [:]) {
        guard let store else { return }
        let typing = op == "set" || op == "holding"
        var a: [String: Any] = ["desk": id, "op": op]
        if !typing {
            a["file"] = store.portfolios
            a["lists"] = store.watchlists.map { ["id": $0.id.uuidString, "name": $0.name, "symbols": $0.symbols] as [String: Any] }
            a["list"] = store.currentList?.id.uuidString ?? ""
        }
        a.merge(args) { _, new in new }
        guard let r = RustCore.call("portfolioDo", a) else { return }
        if let t = r["file"] as? String { store.portfolios = t }
        if let e = r["listEdit"] as? [String: Any] { store.applyListEdit(e); store.refreshQuotes(); return act("") }
        if let c = r["chart"] as? [String: Any] { store.chartPortfolio(c); return close() }
        page = FinPage(r)
        guard page.bool("load") else { return }
        let ask: [String: Any] = ["desk": id, "typing": typing].merging(RustRoute.args(brokers: true)) { x, _ in x }
        Task {
            if let r = await RustData.reply("portfolioRun", ask) { RustRoute.apply(r, brokers: true) }
            act("")
        }
    }
}

/// Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings, rules,
/// the weights check and what it's worth now. Its state and every rule are the core's.
struct PortfolioView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var desk = PortfolioDesk()
    @StateVar private var confirmDelete = false

    private var page: FinPage { desk.page }
    private var ed: FinPage { desk.editor }
    private func text(_ k: String) -> String { page.string(k) ?? "" }

    var body: some View {
        content
            .onAppear { desk.open(store) { dismiss() } }
            .onDisappear { desk.closed() }
    }

    @ViewBuilder private var content: some View {
        #if os(iOS)
        NavigationStack {
            form
                .navigationBarTitleDisplayMode(.inline)
                .keyboardDoneButton()
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { PanelCloseButton() }
                    ToolbarItem(placement: .principal) { portfolioMenu }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(W("openChart")) { desk.act("chart") }.disabled(!page.bool("canChart")).fontWeight(.semibold)
                    }
                }
        }
        #else
        HStack(spacing: 0) {
            sidebar.frame(width: 200)
            Divider()
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    PanelCloseButton()
                    Text(text("title")).font(.title3.weight(.semibold)).lineLimit(1)
                    Text(text("badge")).font(.caption).foregroundStyle(.secondary)
                    if page.bool("running") { ProgressView().controlSize(.small) }
                    Spacer()
                }
                .padding([.horizontal, .top], 14).padding(.bottom, 6)
                form
                Divider()
                HStack {
                    if page.bool("saved") { Button(W("deleteMore"), role: .destructive) { confirmDelete = true } }
                    Spacer()
                    if page.bool("saved") && page.bool("dirty") { Button(W("revert")) { desk.act("revert") } }
                    Button(text("saveLabel")) { desk.act("save") }.disabled(!page.bool("canSave"))
                    Button(W("openChart")) { desk.act("chart") }.keyboardShortcut(.defaultAction).disabled(!page.bool("canChart"))
                }
                .padding(12)
            }
        }
        .frame(width: 860, height: 660)
        .dismissOnOutsideClick()
        #endif
    }

    // MARK: Saved portfolios

    private var saved: [Row] { page.list("portfolios").map(Row.init) }
    private struct Row: Identifiable {
        let p: FinPage
        var id: String { p.string("id") ?? "" }
        func text(_ k: String) -> String { p.string(k) ?? "" }
    }

    /// Name and gain over the holdings.
    private func about(_ r: Row) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 4) {
                Text(r.text("name")).lineLimit(1)
                Spacer(minLength: 2)
                if let g = r.p.string("gainText") {
                    Text(g).font(Platform.isMac ? .caption.monospacedDigit() : .callout.monospacedDigit())
                        .foregroundStyle(r.p.bool("up") ? Color.up : Color.down)
                }
            }
            Text(r.text("summary")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .contentShape(Rectangle())
    }

    /// A saved portfolio's menu: "chart", "edit", "duplicate" and "delete", which asks about the open one.
    private func rowMenu(_ r: Row) -> some View {
        CoreMenuItems(items: r.p.v.list("menu")) { id in
            if id == "delete" { desk.act("edit", ["id": r.id]); confirmDelete = true } else { desk.act(id, ["id": r.id]) }
        }
    }

    private func pencil(_ r: Row, _ w: CGFloat, _ h: CGFloat) -> some View {
        Button { desk.act("edit", ["id": r.id]) } label: { Image(systemName: "pencil").frame(width: w, height: h).selectedHighlight(r.p.bool("selected")) }
            .buttonStyle(.borderless).accessibilityLabel(r.text("editHelp"))
    }

    #if os(macOS)
    private var sidebar: some View {
        VStack(spacing: 0) {
            List {
                Section(W("portfolios")) {
                    ForEach(saved) { r in
                        HStack(spacing: 6) { about(r); pencil(r, 22, 20).help(r.text("editHelp")) }
                            .contentShape(Rectangle())
                            .onTapGesture { desk.act("chart", ["id": r.id]) }
                            .help(r.text("chartHelp"))
                            .listRowBackground(Capsule().fill(r.p.bool("selected") ? Color.accentColor.opacity(0.12) : .clear).padding(.horizontal, 6))
                            .contextMenu { rowMenu(r) }
                    }
                    if let n = page.string("draftName") { Text(n).italic().foregroundStyle(.secondary) }
                }
            }
            .safeAreaInset(edge: .bottom) { Text(text("note")).font(.caption).foregroundStyle(.secondary).padding(10) }
            .listStyle(.sidebar)
            Divider()
            HStack(spacing: 4) {
                Button { desk.act("new") } label: { Image(systemName: "plus").frame(width: 22, height: 20) }.help(W("newPortfolio"))
                Menu { fromItems } label: { Image(systemName: "list.bullet.rectangle").frame(width: 22, height: 20) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help(W("newPortfolioHelp"))
                Button { desk.act("duplicate") } label: { Image(systemName: "plus.square.on.square").frame(width: 22, height: 20) }
                    .help(W("duplicate")).disabled(!page.bool("saved"))
                Button { confirmDelete = true } label: { Image(systemName: "minus").frame(width: 22, height: 20) }.help(W("delete")).disabled(!page.bool("saved"))
                Spacer()
            }
            .buttonStyle(.borderless).padding(6)
        }
    }
    #endif

    /// The phone's title: the portfolio's name, a menu of New / Duplicate / Delete.
    private var portfolioMenu: some View {
        Menu {
            Button { desk.act("new") } label: { Label(W("newPortfolio"), systemImage: "plus") }
            Menu { fromItems } label: { Label(W("newFromWatchlist"), systemImage: "list.bullet.rectangle") }
            if page.bool("saved") {
                Button { desk.act("duplicate") } label: { Label(W("duplicate"), systemImage: "plus.square.on.square") }
                Button(role: .destructive) { confirmDelete = true } label: { Label(W("delete"), systemImage: "trash") }
            }
        } label: {
            HStack(spacing: 4) {
                Text(text("title")).fontWeight(.semibold).lineLimit(1)
                if page.bool("running") { ProgressView().controlSize(.small) }
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
    }

    /// New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
    @ViewBuilder private var fromItems: some View {
        ForEach(desk.from.list("lists").map(Row.init)) { l in Button(l.text("label")) { desk.act("newFrom", ["list": l.id]) } }
        Menu(W("sectorBaskets")) {
            ForEach(desk.from.list("baskets").map(Row.init)) { b in Button(b.text("label")) { desk.act("newBasket", ["id": b.id]) } }
        }
    }

    // MARK: Editor

    /// What is typed or chosen goes to the core, which keeps it as it is.
    private func bind(_ key: String, from: String? = nil) -> Binding<String> {
        Binding(get: { ed.string(from ?? key) ?? "" }, set: { desk.act("set", [key: $0]) })
    }
    private func toggle(_ key: String) -> Binding<Bool> {
        Binding(get: { ed.bool(key) }, set: { desk.act("set", [key: $0]) })
    }

    private static func day(_ d: Date) -> String {
        let c = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: d)
        return String(format: "%04d-%02d-%02d", c.year ?? 1970, c.month ?? 1, c.day ?? 1)
    }
    /// The start is a calendar day (the core's startDay), shown at this device's midnight.
    private var start: Binding<Date> {
        Binding(get: {
            let p = (ed.string("startDay") ?? "").split(separator: "-").compactMap { Int($0) }
            guard p.count == 3 else { return Date() }
            return Calendar(identifier: .gregorian).date(from: DateComponents(year: p[0], month: p[1], day: p[2])) ?? Date()
        }, set: { desk.act("set", ["start": Self.day($0)]) })
    }

    private var form: some View {
        Form {
            #if os(iOS)
            // As on the Mac: tap a saved portfolio to chart it, the pencil to edit it here.
            if !saved.isEmpty {
                Section {
                    ForEach(saved) { r in
                        HStack {
                            Button { desk.act("chart", ["id": r.id]) } label: { about(r) }.buttonStyle(.plain)
                            pencil(r, 34, 30).tip(r.text("editHelp"))
                        }
                        .contextMenu { rowMenu(r) }
                    }
                } header: { Text(W("savedPortfolios")) } footer: { Text(text("note")) }
            }
            #endif
            Section {
                TextField(W("name"), text: bind("name"))
                LabeledContent(W("startDate")) { DateField(date: start) }
                LabeledContent(W("startingValue")) {
                    TextField("", text: bind("startValue", from: "startText")).multilineTextAlignment(.trailing)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                }
                Picker(W("baseCurrency"), selection: bind("base")) {
                    ForEach(ed.list("currencies").map(Row.init)) { Text($0.text("label")).tag($0.id) }
                }
                Picker(W("rebalance"), selection: bind("rebalance")) {
                    ForEach(ed.list("rebalanceOptions").map { ($0.string("value") ?? "", $0.string("title") ?? "") }, id: \.0) { Text($0.1).tag($0.0) }
                }
                Toggle(W("reinvest"), isOn: toggle("dividends"))
            } header: { Text(ed.string("title") ?? "") } footer: { Text(ed.string("chartsAs") ?? "") }
            Section {
                #if os(macOS)
                HStack(spacing: 8) {
                    Text(W("symbol")).frame(maxWidth: .infinity, alignment: .leading)
                    Text(W("weight")).frame(width: 84, alignment: .trailing)
                    Text(W("side")).frame(width: 120)
                    Text(W("currency")).frame(width: 92)
                    Color.clear.frame(width: 18, height: 1)
                }
                .font(.caption).foregroundStyle(.secondary)
                #endif
                ForEach(Array(ed.list("holdings").enumerated()), id: \.element.id) { i, h in HoldingRow(desk: desk, i: i, h: h) }
                Button { desk.act("addHolding") } label: { Label(W("addHolding"), systemImage: "plus.circle") }
            } header: {
                HStack {
                    Text(W("holdings"))
                    Spacer()
                    Text(ed.string("weightSummary") ?? "")
                        .monospacedDigit().textCase(nil)
                        .foregroundStyle(ed.bool("overLong") ? Color.warn : .secondary)
                }
            } footer: { Text(W("holdingsNote")) }
            if let now = ed.v["now"] as? [String: Any] { composition(FinPage(now)) }
            let problems: [String] = ed.strings("problems")
            if !problems.isEmpty {
                Section { ForEach(problems, id: \.self) { Label($0, systemImage: "exclamationmark.triangle").foregroundStyle(Color.warn) } }
            }
            Section {
                Toggle(W("compareGeo"), isOn: toggle("geo"))
                Toggle(W("showNetVolume"), isOn: toggle("netVolume"))
                if let t = ed.string("addToList") {
                    Button { desk.act("addToList") } label: { Label(t, systemImage: "plus") }
                }
                #if os(iOS)
                if page.bool("dirty") { Button(text("saveLabel")) { desk.act("save") }.disabled(!page.bool("canSave")) }
                if page.bool("saved") && page.bool("dirty") { Button(W("revertChanges")) { desk.act("revert") } }
                #endif
            } header: { Text(W("chart")) } footer: { Text(W("openChartNote")) }
        }
        .formStyle(.grouped)
        .confirmationDialog(text("deleteTitle"), isPresented: $confirmDelete) {
            Button(W("delete"), role: .destructive) { desk.act("delete") }
        } message: { Text(text("deleteText")) }
    }

    /// The core's table: a row a holding (weight at the start, now, P&L), then the value line.
    private func composition(_ n: FinPage) -> some View {
        let c = n.strings("columns")
        return Section {
            ForEach(Array(n.list("rows").enumerated()), id: \.offset) { _, r in
                HStack {
                    Text(r.string("symbol") ?? "").frame(maxWidth: .infinity, alignment: .leading)
                    Text(r.string("start") ?? "").foregroundStyle(.secondary).frame(width: 70, alignment: .trailing)
                    Text(r.string("now") ?? "").frame(width: 70, alignment: .trailing)
                    Text(r.string("pnl") ?? "").foregroundStyle(r.bool("up") ? Color.up : Color.down).frame(width: 90, alignment: .trailing)
                }
                .monospacedDigit()
            }
            HStack {
                Text(W("portfolioValue")).frame(maxWidth: .infinity, alignment: .leading)
                Text(n.string("valueLine") ?? "").monospacedDigit()
            }.font(.callout.weight(.semibold))
        } header: {
            HStack {
                Text(W("now")); Spacer()
                ForEach(Array(c.enumerated()), id: \.offset) { k, t in Text(t).frame(width: k == 2 ? 90 : 70, alignment: .trailing) }
            }
        } footer: { Text(n.string("note") ?? "") }
    }
}

private extension FinPage {
    var id: String { string("id") ?? "" }
}

private struct HoldingRow: View {
    let desk: PortfolioDesk
    let i: Int
    let h: FinPage

    private func set(_ key: String, _ v: Any) { desk.act("holding", ["i": i, key: v]) }
    private var symbol: Binding<String> { Binding(get: { h.string("symbol") ?? "" }, set: { set("symbol", $0) }) }

    private var weight: some View {
        HStack(spacing: 3) {
            TextField("%", text: Binding(get: { h.string("weightText") ?? "" }, set: { set("weight", $0) }))
                .labelsHidden().multilineTextAlignment(.trailing).frame(width: 60).textFieldStyle(.roundedBorder)
                #if os(iOS)
                .keyboardType(.decimalPad)
                #endif
            Text("%").foregroundStyle(.secondary)
        }
    }
    private var side: some View {
        Picker("", selection: Binding(get: { h.bool("short") }, set: { set("short", $0) })) { Text(W("sideLong")).tag(false); Text(W("sideShort")).tag(true) }
            .labelsHidden().pickerStyle(.segmented)
    }
    /// What the holding is priced in: from its quotes unless set here. A tag with a menu.
    private var currency: some View {
        Menu {
            item(nil, h.string("automatic") ?? "")
            Divider()
            ForEach(desk.editor.list("currencies"), id: \.id) { c in item(c.id, c.string("label") ?? "") }
        } label: {
            HStack(spacing: 3) {
                Text(h.string("shown") ?? "…").monospaced()
                if h.bool("pinned") { Image(systemName: "pin.fill").font(.system(size: 8)) }
            }
            .font(.caption.weight(.medium))
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(Capsule().fill(h.bool("foreign") ? Color.accentColor.opacity(0.2) : Color.secondary.opacity(0.15)))
        }
        .menuIndicator(.hidden)
        .fixedSize()
        .help(h.string("currencyHelp") ?? "")
    }
    private func item(_ code: String?, _ label: String) -> some View {
        Button { set("currency", code ?? NSNull()) } label: {
            Text(label)
            if h.string("currency") == code { Image(systemName: "checkmark") }
        }
    }
    private var removeButton: some View {
        Button(role: .destructive) { desk.act("removeHolding", ["i": i]) } label: { Image(systemName: "minus.circle.fill") }
            .buttonStyle(.borderless).foregroundStyle(.red).help(W("removeHolding"))
    }

    var body: some View {
        #if os(iOS)
        // Two lines on the phone: symbol and weight, then side and currency.
        VStack(spacing: 8) {
            HStack(spacing: 8) { SymbolField(text: symbol); weight; removeButton }
            HStack(spacing: 8) { side.frame(maxWidth: 160); Spacer(); currency }
        }
        .padding(.vertical, 2)
        #else
        HStack(spacing: 8) {
            SymbolField(text: symbol).frame(maxWidth: .infinity, alignment: .leading)
            weight.frame(width: 84, alignment: .trailing)
            side.frame(width: 120)
            currency.frame(width: 92)
            removeButton.frame(width: 18)
        }
        #endif
    }
}

/// A symbol text field with the app's search as you type: matches drop down under it; pick one or keep typing.
struct SymbolField: View {
    @Environment(Store.self) private var store
    @Binding var text: String
    var prompt = W("symbol")
    @StateVar private var search = SymbolSearch()
    @StateVar private var picked = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            TextField(prompt, text: $text, prompt: Text(prompt))
                .labelsHidden()
                .autocorrectionDisabled()
                #if os(macOS)
                .textFieldStyle(.roundedBorder)
                #endif
                .focused($focused)
                .onSubmit { if let s = search.choice(text, store) { choose(s) } }
                #if os(iOS)
                .textInputAutocapitalization(.characters).textFieldStyle(.roundedBorder)
                #endif
            if focused, !search.hits.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(search.hits) { h in
                        Button { choose(h.symbol) } label: {
                            HStack(spacing: 6) {
                                Text(h.display).fontWeight(.medium)
                                DelayBadge(h.delay)
                                Text(h.name).foregroundStyle(.secondary).lineLimit(1)
                                Spacer(minLength: 4)
                                Text(h.exchange).font(.caption).foregroundStyle(.tertiary).lineLimit(1)
                            }
                            .padding(.vertical, 4).padding(.horizontal, 6)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .font(.callout)
                .background(RoundedRectangle(cornerRadius: 8).fill(.background.secondary))
            }
        }
        .task(id: text) {
            let q = text.trimmingCharacters(in: .whitespaces)
            guard focused, q.count >= 1, q.uppercased() != picked else { search.clear(); return }
            await search.run(q, store)
        }
        .onChange(of: focused) { _, f in if !f { search.clear() } }
    }

    private func choose(_ symbol: String) {
        picked = symbol.uppercased()
        text = symbol
        search.clear()
    }
}
