import SwiftUI

/// A panel's title (Financials, Options, futures curve) as a button: click it to search for another symbol and switch
/// the panel to it in place, without going back to the chart. The chart follows, so closing the panel shows the
/// same symbol.
struct PanelSymbolSwitcher<Label: View>: View {
    @Environment(Store.self) private var store
    let symbol: String
    @ViewBuilder let label: () -> Label
    @StateVar private var open = false

    var body: some View {
        Button { open.toggle() } label: {
            HStack(spacing: 6) {
                label()
                Image(systemName: "chevron.down").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(W("switchSymbol"))
        .popover(isPresented: $open, arrowEdge: .bottom) {
            PanelSymbolSearch(current: symbol) { s in
                open = false
                if store.selectedSymbol != s { store.selectedSymbol = s }
            }
            .environment(store)
        }
    }
}

/// Search field and results for PanelSymbolSwitcher: local matches at once, online ones after a pause in typing.
struct PanelSymbolSearch: View {
    @Environment(Store.self) private var store
    let current: String
    let pick: (String) -> Void
    @StateVar private var text = ""
    @StateVar private var hits: [SearchHit] = []
    @StateVar private var sel = 0
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField(W("switchPrompt"), text: Binding(get: { text }, set: { text = $0.uppercased() }))
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.characters)
                #endif
                .focused($focused)
                .onSubmit { if rows.indices.contains(sel) { pick(rows[sel].symbol) } else if !text.isEmpty { pick(text) } }
                .onKeyPress(.downArrow) { sel = min(sel + 1, max(rows.count - 1, 0)); return .handled }
                .onKeyPress(.upArrow) { sel = max(sel - 1, 0); return .handled }
            if text.isEmpty {
                // Before typing: the current watchlist, for one-click hops between its companies.
                Text(store.currentList?.name ?? W("watchlist")).font(.caption).foregroundStyle(.secondary)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(rows.enumerated()), id: \.element.id) { k, h in
                        Button { pick(h.symbol) } label: {
                            HStack(spacing: 8) {
                                TickerLogo(symbol: h.symbol)
                                Text(SymbolMap.display(h.symbol)).fontWeight(.semibold).lineLimit(1)
                                Text(h.name).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
                                Spacer(minLength: 4)
                                if h.symbol == current { Image(systemName: "checkmark").foregroundStyle(.secondary) }
                            }
                            .padding(.horizontal, 8).padding(.vertical, 5)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(Capsule().fill(k == sel ? Color.accentColor.opacity(0.22) : .clear))
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(height: 300)
        }
        .padding(12)
        .frame(width: 380)
        .onAppear { focused = true }
        .task(id: text) {
            let q = text
            let wl = store.watchlists.flatMap(\.symbols)
            let local = searchSymbolsLocal(q, watchlistSymbols: wl)
            if !local.isEmpty || q.isEmpty { hits = local; sel = 0 }
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled, !q.isEmpty else { return }
            let r = await searchSymbols(q, watchlistSymbols: wl)
            if !Task.isCancelled, q == text { hits = r; sel = 0 }
        }
    }

    private var rows: [SearchHit] {
        guard text.isEmpty else { return hits }
        return (store.currentList?.symbols ?? []).filter { !Watchlist.isHeader($0) }.map { s in
            SearchHit(symbol: s, name: SymbolNames.shared.describe(s)?.name ?? "", exchange: "", kind: "")
        }
    }
}
