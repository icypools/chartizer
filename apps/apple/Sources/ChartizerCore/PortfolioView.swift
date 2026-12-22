import SwiftUI

/// Portfolios: the saved ones in a list, the selected one's start, holdings and options, how its weights drifted,
/// and Open Chart (saves, then charts PF:NAME on the active chart).
struct PortfolioView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var selected: UUID?
    @StateVar private var draft = Portfolio(name: "")
    @StateVar private var confirmDelete = false
    @StateVar private var compareGeo = false
    @StateVar private var showNetVolume = false
    /// Bumped when quotes report holdings' currencies.
    @StateVar private var currencyVersion = 0

    private var saved: Portfolio? { store.portfolios.first { $0.id == selected } }
    private var dirty: Bool { saved.map { $0 != draft } ?? true }
    private var problems: [String] { PortfolioEditor.problems(draft, among: store.portfolios) }

    var body: some View {
        #if os(iOS)
        NavigationStack {
            form
                .navigationBarTitleDisplayMode(.inline)
                .keyboardDoneButton()
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { PanelCloseButton() }
                    ToolbarItem(placement: .principal) { portfolioMenu }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(W("openChart")) { openChart() }.disabled(!problems.isEmpty).fontWeight(.semibold)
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
                    Text(draft.name.isEmpty ? W("portfolio") : draft.name).font(.title3.weight(.semibold)).lineLimit(1)
                    if dirty { Text(saved == nil ? W("newDraft") : W("edited")).font(.caption).foregroundStyle(.secondary) }
                    Spacer()
                }
                .padding([.horizontal, .top], 14).padding(.bottom, 6)
                form
                Divider()
                HStack {
                    if saved != nil { Button(W("deleteMore"), role: .destructive) { confirmDelete = true } }
                    Spacer()
                    if saved != nil && dirty { Button(W("revert")) { if let s = saved { draft = s } } }
                    Button(saved == nil ? W("save") : W("saveChanges")) { save() }.disabled(!dirty || !problems.isEmpty)
                    Button(W("openChart")) { openChart() }.keyboardShortcut(.defaultAction).disabled(!problems.isEmpty)
                }
                .padding(12)
            }
        }
        .frame(width: 860, height: 660)
        .dismissOnOutsideClick()
        #endif
    }

    // MARK: Saved portfolios

    #if os(macOS)
    private var sidebar: some View {
        VStack(spacing: 0) {
            List {
                Section(W("portfolios")) {
                    ForEach(store.portfolios) { p in
                        HStack(spacing: 6) {
                            VStack(alignment: .leading, spacing: 1) {
                                HStack(spacing: 4) {
                                    Text(p.name).lineLimit(1)
                                    Spacer(minLength: 2)
                                    if let g = gain(p) {
                                        Text(String(format: "%@%.1f%%", g >= 0 ? "+" : "", g)).font(.caption.monospacedDigit())
                                            .foregroundStyle(g >= 0 ? Color(hex: Palette.up) : Color(hex: Palette.down))
                                    }
                                }
                                Text(p.holdings.prefix(4).map { SymbolMap.display($0.symbol) }.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                            Button { pick(p.id) } label: { Image(systemName: "pencil").frame(width: 22, height: 20).selectedHighlight(selected == p.id) }
                                .buttonStyle(.borderless).help("Edit \(p.name)")
                        }
                        // A click charts it (and closes the panel); the pencil opens it in the editor.
                        .contentShape(Rectangle())
                        .onTapGesture { chart(p) }
                        .help("Chart \(p.name)")
                        .listRowBackground(Capsule().fill(selected == p.id ? Color.accentColor.opacity(0.12) : .clear).padding(.horizontal, 6))
                        .contextMenu {
                            Button(W("chart")) { chart(p) }
                            Button(W("edit")) { pick(p.id) }
                            Button(W("duplicate")) { duplicate(p) }
                            Button(W("delete"), role: .destructive) { pick(p.id); confirmDelete = true }
                        }
                    }
                    if saved == nil {
                        Text("New: \(draft.name)").italic().foregroundStyle(.secondary)
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                Text("Click a portfolio to chart it; \(Image(systemName: "pencil")) edits it. \(Image(systemName: "list.bullet.rectangle")) starts one from a watchlist or a sector basket. Saved portfolios are also in the Portfolios watchlist.")
                    .font(.caption).foregroundStyle(.secondary).padding(10)
            }
            .listStyle(.sidebar)
            .task {
                // Each portfolio's return needs its series: compute the ones not charted yet.
                for p in store.portfolios where PortfolioBook.shared.result(p.id) == nil {
                    _ = try? await store.dataProvider.bars(symbol: p.symbol, interval: .d1)
                }
                currencyVersion += 1
            }
            Divider()
            HStack(spacing: 4) {
                Button { newPortfolio() } label: { Image(systemName: "plus").frame(width: 22, height: 20) }.help(W("newPortfolio"))
                Menu { fromWatchlistItems } label: { Image(systemName: "list.bullet.rectangle").frame(width: 22, height: 20) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help(W("newPortfolioHelp"))
                Button { if let s = saved { duplicate(s) } } label: { Image(systemName: "plus.square.on.square").frame(width: 22, height: 20) }
                    .help(W("duplicate")).disabled(saved == nil)
                Button { confirmDelete = true } label: { Image(systemName: "minus").frame(width: 22, height: 20) }.help(W("delete")).disabled(saved == nil)
                Spacer()
            }
            .buttonStyle(.borderless).padding(6)
        }
    }
    #endif

    /// The phone's title: the portfolio's name, a menu of the saved ones and New / Duplicate / Delete.
    private var portfolioMenu: some View {
        Menu {
            Button { newPortfolio() } label: { Label(W("newPortfolio"), systemImage: "plus") }
            Menu { fromWatchlistItems } label: { Label(W("newFromWatchlist"), systemImage: "list.bullet.rectangle") }
            if let s = saved {
                Button { duplicate(s) } label: { Label(W("duplicate"), systemImage: "plus.square.on.square") }
                Button(role: .destructive) { confirmDelete = true } label: { Label(W("delete"), systemImage: "trash") }
            }
        } label: {
            HStack(spacing: 4) {
                Text(draft.name.isEmpty ? W("portfolio") : draft.name).fontWeight(.semibold).lineLimit(1)
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
    }

    // MARK: Editor

    private var startTitle: String {
        #if os(iOS)
        saved == nil ? W("newPortfolio") : "Editing \(draft.name)"
        #else
        "Start"
        #endif
    }

    private var form: some View {
        Form {
            #if os(iOS)
            // As on the Mac: tap a saved portfolio to chart it, the pencil to edit it here.
            if !store.portfolios.isEmpty {
                Section {
                    ForEach(store.portfolios) { p in
                        HStack {
                            Button { chart(p) } label: {
                                VStack(alignment: .leading, spacing: 1) {
                                    HStack {
                                        Text(p.name).foregroundStyle(.primary)
                                        Spacer()
                                        if let g = gain(p) {
                                            Text(String(format: "%@%.1f%%", g >= 0 ? "+" : "", g)).font(.callout.monospacedDigit())
                                                .foregroundStyle(g >= 0 ? Color(hex: Palette.up) : Color(hex: Palette.down))
                                        }
                                    }
                                    Text(p.holdings.prefix(4).map { SymbolMap.display($0.symbol) }.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            Button { pick(p.id) } label: { Image(systemName: "pencil").frame(width: 34, height: 30).selectedHighlight(selected == p.id) }
                                .buttonStyle(.borderless)
                                .tip("Edit \(p.name)").accessibilityLabel("Edit \(p.name)")
                        }
                    }
                } header: { Text("Saved · tap to chart") }
            }
            #endif
            Section(startTitle) {
                TextField(W("name"), text: $draft.name)
                LabeledContent(W("startDate")) {
                    // A calendar day: shown as the day it names, saved as that day's midnight UTC (PortfolioEditor).
                    DateField(date: Binding(get: { PortfolioEditor.startDate(draft.start) },
                                            set: { draft.start = PortfolioEditor.start(picked: $0) }))
                }
                LabeledContent(W("startingValue")) {
                    TextField("", value: $draft.startValue, format: .number).multilineTextAlignment(.trailing)
                    #if os(iOS)
                        .keyboardType(.decimalPad)
                    #endif
                }
                Picker(W("baseCurrency"), selection: Binding(get: { draft.base.uppercased() }, set: { draft.base = $0 })) {
                    ForEach(Currencies.common + (Currencies.common.contains(draft.base.uppercased()) ? [] : [draft.base.uppercased()]), id: \.self) { c in
                        Text("\(c) · \(Currencies.name(c))").tag(c)
                    }
                }
                Picker(W("rebalance"), selection: $draft.rebalance) { ForEach(Rebalance.allCases) { Text($0.title).tag($0) } }
                Toggle("Dividends (Total Return)", isOn: $draft.dividends)
            }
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
                ForEach($draft.holdings) { $h in
                    HoldingRow(holding: $h, base: draft.base.uppercased(), detected: detected(h.symbol)) {
                        draft.holdings.removeAll { $0.id == h.id }
                    }
                }
                Button { draft.holdings.append(Holding(symbol: "", weight: PortfolioEditor.newHoldingWeight(draft))) } label: {
                    Label(W("addHolding"), systemImage: "plus.circle")
                }
            } header: {
                HStack {
                    Text(W("holdings"))
                    Spacer()
                    let summary = PortfolioEditor.weightSummary(draft)
                    Text(summary.text)
                        .monospacedDigit().textCase(nil)
                        .foregroundStyle(summary.overLong ? Color.orange : .secondary)
                }
            } footer: {
                Text("Weights are percent of the starting value; what's left is cash. A short's proceeds are held as cash. Holdings in other currencies are converted to the base currency at each bar's FX rate; each holding's currency comes from its quotes (change it in its menu).")
            }
            .task(id: draft.holdings.map(\.symbol).joined(separator: ",")) { await detectCurrencies() }
            if let r = saved.flatMap({ PortfolioBook.shared.result($0.id) }), !dirty, r.weights.last?.count == draft.holdings.count {
                composition(r)
            }
            if !problems.isEmpty {
                Section { ForEach(problems, id: \.self) { Label($0, systemImage: "exclamationmark.triangle").foregroundStyle(.orange) } }
            }
            Section {
                Toggle("Compare with Its Geometric-Mean Index", isOn: $compareGeo)
                Toggle("Show Net Dollar Volume", isOn: $showNetVolume)
                if let s = saved, !dirty, !(store.currentList?.symbols.contains(s.symbol) ?? true) {
                    Button { store.addSymbol(s.symbol) } label: { Label("Add \(s.symbol) to \(store.currentList?.name ?? "the watchlist")", systemImage: "plus") }
                }
                #if os(iOS)
                if saved != nil && dirty { Button(W("revertChanges")) { if let s = saved { draft = s } } }
                #endif
            } header: { Text(W("chart")) } footer: {
                Text("Open Chart saves the portfolio and shows it on the chart. Its value is buy-and-hold from the start: shares are fixed at the first bar's open and the weights drift (or reset when rebalancing). Candle highs and lows are bounds: every holding at its extreme at once.")
            }
        }
        .formStyle(.grouped)
        .onAppear {
            let cur = store.selectedSymbol.flatMap { store.portfolio($0) } ?? store.portfolios.first
            if let cur { pick(cur.id) } else { newPortfolio() }
        }
        .confirmationDialog("Delete \(draft.name)?", isPresented: $confirmDelete) {
            Button(W("delete"), role: .destructive) {
                store.portfolios.removeAll { $0.id == selected }
                if let f = store.portfolios.first { pick(f.id) } else { newPortfolio() }
            }
        } message: { Text("Charts and watchlists that show it lose it.") }
    }

    private func detected(_ symbol: String) -> String? {
        _ = currencyVersion
        let s = PortfolioEditor.lookupSymbol(symbol)
        return s.isEmpty ? nil : SymbolNames.shared.currency(s)
    }

    /// Asks for quotes of holdings whose currency isn't known yet (the quote says it).
    private func detectCurrencies() async {
        try? await Task.sleep(for: .milliseconds(500))   // typing
        let unknown = PortfolioEditor.symbols(draft).filter { SymbolNames.shared.currency($0) == nil }
        guard !unknown.isEmpty, !Task.isCancelled else { return }
        _ = try? await store.dataProvider.quotes(symbols: unknown)
        currencyVersion += 1
    }

    private func composition(_ r: PortfolioResult) -> some View {
        let rows = PortfolioEditor.rows(draft, weightsNow: r.weights.last ?? [], pnl: r.pnl)
        return Section {
            ForEach(Array(draft.holdings.enumerated()), id: \.element.id) { k, h in
                let row = rows[k]
                HStack {
                    Text(SymbolMap.display(h.symbol)).frame(maxWidth: .infinity, alignment: .leading)
                    Text(row.start).foregroundStyle(.secondary).frame(width: 70, alignment: .trailing)
                    Text(row.now).frame(width: 70, alignment: .trailing)
                    Text(row.pnl)
                        .foregroundStyle(row.up ? Color(hex: Palette.up) : Color(hex: Palette.down))
                        .frame(width: 90, alignment: .trailing)
                }
                .monospacedDigit()
            }
            if let v = r.bars.last?.close {
                HStack {
                    Text(W("portfolioValue")).frame(maxWidth: .infinity, alignment: .leading)
                    Text(PortfolioEditor.valueLine(v, start: draft.startValue)).monospacedDigit()
                }.font(.callout.weight(.semibold))
            }
        } header: {
            HStack {
                Text("Now"); Spacer()
                Text("Start").frame(width: 70, alignment: .trailing); Text("Now").frame(width: 70, alignment: .trailing)
                Text("P&L").frame(width: 90, alignment: .trailing)
            }
        } footer: {
            if let s = r.startedAt {
                Text("Started \(s.formatted(date: .abbreviated, time: .omitted))" + (r.rebalances.isEmpty ? "" : ", rebalanced \(r.rebalances.count)×") + " (as of the last chart of it).")
            }
        }
    }


    private func pick(_ id: UUID?) {
        selected = id
        if let p = store.portfolios.first(where: { $0.id == id }) {
            draft = p
            compareGeo = store.selectedSymbol == p.symbol && store.compareSymbols.contains(p.geoSymbol)
            showNetVolume = store.selectedSymbol == p.symbol && store.studies.contains { $0.kind == .netVolume }
        }
    }

    /// A new portfolio holding a watchlist's symbols, equally weighted (the core's equal_holdings); edited and saved
    /// like any new one.
    private func newPortfolio(from list: Watchlist) {
        let hs = ((RustCore.call("pfFromSymbols", ["symbols": list.symbols])?["holdings"] as? [[String: Any]]) ?? [])
            .compactMap { h in (h["symbol"] as? String).map { Holding(symbol: $0, weight: (h["weight"] as? NSNumber)?.doubleValue ?? 0) } }
        guard !hs.isEmpty else { return }
        selected = nil
        draft = Portfolio(name: store.newPortfolioName(list.name), holdings: hs)
    }

    /// A sector fund's members (the S&P 500's stocks of that sector), weighted by market cap from their quotes.
    private func newPortfolio(fromBasket id: String) {
        Task {
            guard let r: [String: Any] = try? await RustData.call("basketHoldings", ["basket": id]) else { return }
            let hs = ((r["holdings"] as? [[String: Any]]) ?? [])
                .compactMap { h in (h["symbol"] as? String).map { Holding(symbol: $0, weight: (h["weight"] as? NSNumber)?.doubleValue ?? 0) } }
            guard !hs.isEmpty else { return }
            selected = nil
            draft = Portfolio(name: store.newPortfolioName(r["name"] as? String ?? id.uppercased()), holdings: hs)
        }
    }

    /// "From watchlist": the lists that hold symbols (not the Portfolios list itself), then the sector baskets.
    @ViewBuilder private var fromWatchlistItems: some View {
        ForEach(store.watchlists.filter { l in l.symbols.contains { !$0.hasPrefix("PF:") && !$0.hasPrefix("PFGEO:") && !$0.hasPrefix("###") } }) { l in
            Button(l.name) { newPortfolio(from: l) }
        }
        Menu(W("sectorBaskets")) {
            ForEach(sectorBaskets, id: \.id) { b in Button(b.label) { newPortfolio(fromBasket: b.id) } }
        }
    }

    private var sectorBaskets: [(id: String, label: String)] {
        let v: [String: Any] = RustCore.call("baskets", [:]) ?? [:]
        return ((v["baskets"] as? [[String: Any]]) ?? []).filter { $0["sector"] as? Bool == true }.map { ($0["id"] as? String ?? "", $0["label"] as? String ?? "") }
    }

    private func newPortfolio() {
        selected = nil
        draft = Portfolio(name: store.newPortfolioName(), holdings: [Holding(symbol: "SPY", weight: 60), Holding(symbol: "TLT", weight: 40)])
    }

    /// Return since the start, in percent, from its last computed series.
    private func gain(_ p: Portfolio) -> Double? {
        _ = currencyVersion
        return PortfolioEditor.gain(PortfolioBook.shared.result(p.id)?.bars.last?.close, start: p.startValue)
    }

    /// Charts a saved portfolio as it is (without the draft's edits) and closes.
    private func chart(_ p: Portfolio) {
        if store.selectedSymbol != p.symbol { store.selectedSymbol = p.symbol }
        dismiss()
    }

    private func duplicate(_ p: Portfolio) {
        var c = p
        c.id = UUID()
        c.name = PortfoliosFile.name(p.name, copyOf: p.name, among: store.portfolios)
        store.portfolios.append(c)
        pick(c.id)
    }

    private func save() {
        draft = PortfolioEditor.normalized(draft)
        if let i = store.portfolios.firstIndex(where: { $0.id == draft.id }) { store.portfolios[i] = draft } else { store.portfolios.append(draft) }
        selected = draft.id
    }

    /// Saves, then charts the portfolio on the active chart with the chosen extras, and closes.
    private func openChart() {
        guard problems.isEmpty else { return }
        if dirty { save() }
        let p = draft
        if store.selectedSymbol != p.symbol { store.selectedSymbol = p.symbol }
        if compareGeo { store.addCompare(p.geoSymbol) } else { store.compareSymbols.removeAll { $0 == p.geoSymbol } }
        let hasNV = store.studies.contains { $0.kind == .netVolume }
        if showNetVolume && !hasNV { store.studies.append(store.newStudy(.netVolume)) }
        if !showNetVolume && hasNV { store.studies.removeAll { $0.kind == .netVolume } }
        dismiss()
    }
}

private struct HoldingRow: View {
    @Binding var holding: Holding
    let base: String
    let detected: String?
    let remove: () -> Void

    private var weight: some View {
        HStack(spacing: 3) {
            TextField("%", value: $holding.weight, format: .number).labelsHidden().multilineTextAlignment(.trailing).frame(width: 60)
                #if os(macOS)
                .textFieldStyle(.roundedBorder)
                #endif
                #if os(iOS)
                .keyboardType(.decimalPad).textFieldStyle(.roundedBorder)
                #endif
            Text("%").foregroundStyle(.secondary)
        }
    }
    private var side: some View {
        Picker("", selection: $holding.short) { Text(W("sideLong")).tag(false); Text(W("sideShort")).tag(true) }
            .labelsHidden().pickerStyle(.segmented)
    }
    /// What the holding is priced in: detected from its quotes unless set here. A tag with a menu.
    private var currency: some View {
        let shown = holding.currency ?? detected
        return Menu {
            Button { holding.currency = nil } label: {
                Text(W("automatic") + (detected.map { " (\($0))" } ?? ""))
                if holding.currency == nil { Image(systemName: "checkmark") }
            }
            Divider()
            ForEach(Currencies.common, id: \.self) { c in
                Button { holding.currency = c } label: {
                    Text("\(c) · \(Currencies.name(c))")
                    if holding.currency == c { Image(systemName: "checkmark") }
                }
            }
        } label: {
            HStack(spacing: 3) {
                Text(shown ?? "…").monospaced()
                if holding.currency != nil { Image(systemName: "pin.fill").font(.system(size: 8)) }
            }
            .font(.caption.weight(.medium))
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(Capsule().fill(shown.map { Currencies.major($0).0 } == base || shown == nil ? Color.secondary.opacity(0.15) : Color.accentColor.opacity(0.2)))
        }
        .menuIndicator(.hidden)
        .fixedSize()
        .help(holding.currency == nil ? "Priced in \(detected ?? "…") (from its quotes). Click to set it by hand." : "Set by hand. Choose Automatic to use what its quotes say.")
    }
    private var removeButton: some View {
        Button(role: .destructive, action: remove) { Image(systemName: "minus.circle.fill") }
            .buttonStyle(.borderless).foregroundStyle(.red).help(W("remove"))
    }

    var body: some View {
        #if os(iOS)
        // Two lines on the phone: symbol and weight, then side and currency.
        VStack(spacing: 8) {
            HStack(spacing: 8) { SymbolField(text: $holding.symbol); weight; removeButton }
            HStack(spacing: 8) { side.frame(maxWidth: 160); Spacer(); currency }
        }
        .padding(.vertical, 2)
        #else
        HStack(spacing: 8) {
            SymbolField(text: $holding.symbol).frame(maxWidth: .infinity, alignment: .leading)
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
    @StateVar private var hits: [SearchHit] = []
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
                .onSubmit { if let h = hits.first, h.symbol != text.uppercased() { choose(h) } }
                #if os(iOS)
                .textInputAutocapitalization(.characters).textFieldStyle(.roundedBorder)
                #endif
            if focused, !hits.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(hits.prefix(5)) { h in
                        Button { choose(h) } label: {
                            HStack(spacing: 6) {
                                Text(SymbolMap.display(h.symbol)).fontWeight(.medium)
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
            guard focused, q.count >= 1, q.uppercased() != picked else { hits = []; return }
            hits = searchSymbolsLocal(q)
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            let all = await searchSymbols(q)
            if !Task.isCancelled { hits = all }
        }
        .onChange(of: focused) { _, f in if !f { hits = [] } }
    }

    private func choose(_ h: SearchHit) {
        picked = h.symbol.uppercased()
        text = h.symbol
        hits = []
    }
}
