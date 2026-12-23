import SwiftUI

/// Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings, rules,
/// the weights check and what it's worth now. Its state and every rule are the core's.
struct PortfolioView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var desk = Desk("portfolioDo", "portfolios")
    @StateVar private var question = StepQuestion()

    private var page: [String: Any] { desk.page }
    private var ed: [String: Any] { page.object("editor") }
    /// What can be done with the open portfolio (menus.rs `open_item`).
    private var actions: [[String: Any]] { page.list("actions") }
    private func text(_ k: String) -> String { page.text(k) }

    var body: some View {
        content
            .opens(desk)
    }

    /// Charts a portfolio, and closes on it.
    private func chart(_ args: [String: Any] = [:]) { if desk.act("chart", args)["open"] is String { dismiss() } }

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
                        Button(W("openChart")) { chart() }.disabled(!page.on("canChart")).fontWeight(.semibold)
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
                    if page.on("running") { ProgressView().controlSize(.small) }
                    Spacer()
                }
                .padding([.horizontal, .top], 14).padding(.bottom, 6)
                form
                Divider()
                HStack {
                    CoreMenuButton(items: actions, id: "delete") { run($0) }
                    Spacer()
                    ForEach(["revert", "save"], id: \.self) { CoreMenuButton(items: actions, id: $0) { run($0) } }
                    Button(W("openChart")) { chart() }.keyboardShortcut(.defaultAction).disabled(!page.on("canChart"))
                }
                .padding(12)
            }
        }
        .frame(width: 860, height: 660)
        .dismissOnOutsideClick()
        #endif
    }

    // MARK: Saved portfolios

    private var saved: [[String: Any]] { page.list("portfolios") }

    /// Name and gain over the holdings.
    private func about(_ r: [String: Any]) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(spacing: 4) {
                Text(r.text("name")).lineLimit(1)
                Spacer(minLength: 2)
                if let g = r["gainText"] as? String {
                    Text(g).font(Platform.isMac ? .caption.monospacedDigit() : .callout.monospacedDigit())
                        .foregroundStyle(r.on("up") ? Color.up : Color.down)
                }
            }
            Text(r.text("summary")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .contentShape(Rectangle())
    }

    /// A menu's item, for the portfolio it is for or the open one; the core says what to ask first.
    private func run(_ item: String, _ id: String? = nil) {
        question = StepQuestion(desk.act("menu", ["item": item, "id": id ?? NSNull()])) { desk.act($0, $1) }
    }

    private func rowMenu(_ r: [String: Any]) -> some View {
        CoreMenuItems(items: r.list("menu")) { run($0, r.id) }
    }

    private func pencil(_ r: [String: Any], _ w: CGFloat, _ h: CGFloat) -> some View {
        Button { desk.act("edit", ["id": r.id]) } label: { Image(systemName: "pencil").frame(width: w, height: h).selectedHighlight(r.on("selected")) }
            .buttonStyle(.borderless).accessibilityLabel(r.text("editHelp"))
    }

    #if os(macOS)
    private var sidebar: some View {
        VStack(spacing: 0) {
            List {
                Section(W("portfolios")) {
                    ForEach(saved, id: \.id) { r in
                        HStack(spacing: 6) { about(r); pencil(r, 22, 20).help(r.text("editHelp")) }
                            .contentShape(Rectangle())
                            .onTapGesture { chart(["id": r.id]) }
                            .help(r.text("chartHelp"))
                            .listRowBackground(Capsule().fill(r.on("selected") ? Color.accentColor.opacity(0.12) : .clear).padding(.horizontal, 6))
                            .contextMenu { rowMenu(r) }
                    }
                    if let n = page["draftName"] as? String { Text(n).italic().foregroundStyle(.secondary) }
                }
            }
            .safeAreaInset(edge: .bottom) { Text(text("note")).font(.caption).foregroundStyle(.secondary).padding(10) }
            .listStyle(.sidebar)
            Divider()
            HStack(spacing: 4) {
                Button { desk.act("new") } label: { Image(systemName: "plus").frame(width: 22, height: 20) }.help(W("newPortfolio"))
                Menu { fromItems } label: { Image(systemName: "list.bullet.rectangle").frame(width: 22, height: 20) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help(W("newPortfolioHelp"))
                CoreMenuButton(items: actions, id: "duplicate", icon: "plus.square.on.square") { run($0) }
                CoreMenuButton(items: actions, id: "delete", icon: "minus") { run($0) }
                Spacer()
            }
            .buttonStyle(.borderless).padding(6)
        }
    }
    #endif

    /// The phone's title: the portfolio's name, a menu of what can be done with it and of new ones.
    private var portfolioMenu: some View {
        Menu {
            Button { desk.act("new") } label: { Label(W("newPortfolio"), systemImage: "plus") }
            Menu { fromItems } label: { Label(W("newFromWatchlist"), systemImage: "list.bullet.rectangle") }
            Section { CoreMenuItems(items: actions) { run($0) } }
        } label: {
            HStack(spacing: 4) {
                Text(text("title")).fontWeight(.semibold).lineLimit(1)
                if page.on("running") { ProgressView().controlSize(.small) }
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
    }

    /// New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
    private var fromItems: some View { CoreMenuItems(items: page.list("from")) { run($0) } }

    // MARK: Editor

    /// What is typed or chosen goes to the core, which keeps it as it is.
    private func bind(_ key: String, from: String? = nil) -> Binding<String> {
        Binding(get: { ed.text(from ?? key) }, set: { desk.act("set", [key: $0]) })
    }
    private func toggle(_ key: String) -> Binding<Bool> {
        Binding(get: { ed.on(key) }, set: { desk.act("set", [key: $0]) })
    }

    private var form: some View {
        Form {
            #if os(iOS)
            // As on the Mac: tap a saved portfolio to chart it, the pencil to edit it here.
            if !saved.isEmpty {
                Section {
                    ForEach(saved, id: \.id) { r in
                        HStack {
                            Button { chart(["id": r.id]) } label: { about(r) }.buttonStyle(.plain)
                            pencil(r, 34, 30).tip(r.text("editHelp"))
                        }
                        .contextMenu { rowMenu(r) }
                    }
                } header: { Text(W("savedPortfolios")) } footer: { Text(text("note")) }
            }
            #endif
            Section {
                TextField(W("name"), text: bind("name"))
                LabeledContent(ed.object("startDate").label) { DateField(row: ed.object("startDate")) { desk.act("set", ["start": $0]) } }
                LabeledContent(W("startingValue")) {
                    TextField("", text: bind("startValue", from: "startText")).multilineTextAlignment(.trailing)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                }
                Picker(W("baseCurrency"), selection: bind("base")) {
                    ForEach(ed.list("currencies"), id: \.id) { Text($0.label).tag($0.id) }
                }
                Picker(W("rebalance"), selection: bind("rebalance")) {
                    ForEach(ed.list("rebalanceOptions"), id: \.value) { Text($0.title).tag($0.value) }
                }
                Toggle(W("reinvest"), isOn: toggle("dividends"))
            } header: { Text(ed.text("title")) } footer: { Text(ed.text("chartsAs")) }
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
                    Text(ed.text("weightSummary"))
                        .monospacedDigit().textCase(nil)
                        .foregroundStyle(ed.on("overLong") ? Color.warn : .secondary)
                }
            } footer: { Text(W("holdingsNote")) }
            if let now = ed["now"] as? [String: Any] { composition(now) }
            let problems: [String] = ed.texts("problems")
            if !problems.isEmpty {
                Section { ForEach(problems, id: \.self) { Label($0, systemImage: "exclamationmark.triangle").foregroundStyle(Color.warn) } }
            }
            Section {
                Toggle(W("compareGeo"), isOn: toggle("geo"))
                Toggle(W("showNetVolume"), isOn: toggle("netVolume"))
                if let t = ed["addToList"] as? String {
                    Button { desk.act("addToList") } label: { Label(t, systemImage: "plus") }
                }
                #if os(iOS)
                if page.on("dirty") { ForEach(["save", "revert"], id: \.self) { CoreMenuButton(items: actions, id: $0) { run($0) } } }
                #endif
            } header: { Text(W("chart")) } footer: { Text(W("openChartNote")) }
        }
        .formStyle(.grouped)
        .stepQuestion($question)
    }

    /// The core's table: a row a holding (weight at the start, now, P&L), then the value line.
    private func composition(_ n: [String: Any]) -> some View {
        let c = n.texts("columns")
        return Section {
            ForEach(Array(n.list("rows").enumerated()), id: \.offset) { _, r in
                HStack {
                    Text(r.text("symbol")).frame(maxWidth: .infinity, alignment: .leading)
                    Text(r.text("start")).foregroundStyle(.secondary).frame(width: 70, alignment: .trailing)
                    Text(r.text("now")).frame(width: 70, alignment: .trailing)
                    Text(r.text("pnl")).foregroundStyle(r.on("up") ? Color.up : Color.down).frame(width: 90, alignment: .trailing)
                }
                .monospacedDigit()
            }
            HStack {
                Text(W("portfolioValue")).frame(maxWidth: .infinity, alignment: .leading)
                Text(n.text("valueLine")).monospacedDigit()
            }.font(.callout.weight(.semibold))
        } header: {
            HStack {
                Text(W("now")); Spacer()
                ForEach(Array(c.enumerated()), id: \.offset) { k, t in Text(t).frame(width: k == 2 ? 90 : 70, alignment: .trailing) }
            }
        } footer: { Text(n.text("note")) }
    }
}

private struct HoldingRow: View {
    let desk: Desk
    let i: Int
    let h: [String: Any]

    private func set(_ key: String, _ v: Any) { desk.act("holding", ["i": i, key: v]) }
    private var symbol: Binding<String> { Binding(get: { h.text("symbol") }, set: { set("symbol", $0) }) }

    private var weight: some View {
        HStack(spacing: 3) {
            TextField("%", text: Binding(get: { h.text("weightText") }, set: { set("weight", $0) }))
                .labelsHidden().multilineTextAlignment(.trailing).frame(width: 60).textFieldStyle(.roundedBorder)
                #if os(iOS)
                .keyboardType(.decimalPad)
                #endif
            Text("%").foregroundStyle(.secondary)
        }
    }
    private var side: some View {
        Picker("", selection: Binding(get: { h.on("short") }, set: { set("short", $0) })) { Text(W("sideLong")).tag(false); Text(W("sideShort")).tag(true) }
            .labelsHidden().pickerStyle(.segmented)
    }
    /// What the holding is priced in: from its quotes unless set here. A tag with a menu.
    private var currency: some View {
        Menu {
            item(nil, h.text("automatic"))
            Divider()
            ForEach(desk.page.object("editor").list("currencies"), id: \.id) { c in item(c.id, c.label) }
        } label: {
            HStack(spacing: 3) {
                Text(h.text("shown")).monospaced()
                if h.on("pinned") { Image(systemName: "pin.fill").font(.system(size: 8)) }
            }
            .font(.caption.weight(.medium))
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(Capsule().fill(h.on("foreign") ? Color.accentColor.opacity(0.2) : Color.secondary.opacity(0.15)))
        }
        .menuIndicator(.hidden)
        .fixedSize()
        .help(h.text("currencyHelp"))
    }
    private func item(_ code: String?, _ label: String) -> some View {
        Button { set("currency", code ?? NSNull()) } label: {
            Text(label)
            if h["currency"] as? String == code { Image(systemName: "checkmark") }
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
    @Binding var text: String
    var prompt = W("symbol")
    @StateVar private var search = SymbolSearch("form")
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
                .onSubmit { if let s = search.choice(text) { choose(s) } }
                #if os(iOS)
                .textInputAutocapitalization(.characters).textFieldStyle(.roundedBorder)
                #endif
            if focused, !search.query.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    if !search.note.isEmpty { Text(search.note).font(.caption).foregroundStyle(.secondary).padding(6) }
                    ForEach(search.hits, id: \.symbol) { h in
                        Button { choose(h.symbol) } label: {
                            HStack(spacing: 6) {
                                SearchHitName(hit: h)
                                Text(h.text("exchange")).font(.caption).foregroundStyle(.tertiary).lineLimit(1)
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
        .searches(search, focused && text != picked ? text : "")
    }

    private func choose(_ symbol: String) {
        picked = symbol
        text = symbol
    }
}
