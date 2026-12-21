import SwiftUI

extension Store {
    /// Picks where a crypto symbol's prices come from: a market symbol (KRAKEN:BTCUSD, HYPERLIQUID:BTCUSD.P), or nil
    /// for the default (the symbol's own exchange, with older daily history from the exchange that goes back furthest).
    /// Saved in prefs.json ("crypto.feeds"), so it syncs.
    func setCryptoFeed(_ feed: String?, for symbol: String) {
        CryptoDirectory.shared.setFeed(feed, for: symbol)
        BarCache.shared.remove(symbol: symbol)
        BarCache.shared.remove(symbol: symbol.uppercased())
        cryptoFeedVersion += 1
        updateCryptoSubscriptions()
        Task { await reloadAll() }
    }
}

/// The Feed menu's items for a crypto symbol: the default, then every exchange's spot market and perpetual.
struct CryptoFeedItems: View {
    @Environment(Store.self) private var store
    let symbol: String

    var body: some View {
        let _ = store.cryptoFeedVersion
        let current = CryptoDirectory.shared.feed(for: symbol)
        let def = CryptoDirectory.shared.resolve(symbol, override: false)
        MenuChoice("Default: \(def?.label ?? "first exchange that lists it"), longest history", selected: current == nil) { store.setCryptoFeed(nil, for: symbol) }
        let feeds = CryptoDirectory.shared.feeds(for: symbol)
        let spot = feeds.filter { !$0.perp }, perp = feeds.filter(\.perp)
        if !spot.isEmpty {
            Section("Spot") { ForEach(spot, id: \.self) { item($0, current) } }
        }
        if !perp.isEmpty {
            Section("Perpetual futures") { ForEach(perp, id: \.self) { item($0, current) } }
        }
        SourceRowsMenu(rows: (spot + perp).map { ($0.label, $0.symbol) })
    }

    private func item(_ p: CryptoPair, _ current: String?) -> some View {
        MenuChoice(p.label, selected: current == p.symbol) { store.setCryptoFeed(p.symbol, for: symbol) }
    }
}

/// "Add one source as its own watchlist row", in every source menu (a crypto symbol's exchanges, an index name's
/// markets): shown whenever the symbol has more than one source; each adds that source's own symbol to the open list.
struct SourceRowsMenu: View {
    @Environment(Store.self) private var store
    let rows: [(label: String, symbol: String)]

    var body: some View {
        if rows.count > 1 {
            Divider()
            Menu("Add one source as its own watchlist row") {
                ForEach(rows.indices, id: \.self) { i in
                    Button(rows[i].label) { store.addSymbol(rows[i].symbol) }
                        .disabled(store.currentList?.symbols.contains(rows[i].symbol) ?? true || store.currentList?.isPortfolios == true)
                }
            }
        }
    }
}

/// "Coinbase · BTC/USD · spot · live" (the core's source label, SourceLabel's rule), with a perpetual's funding and open
/// interest; a menu to pick the source.
struct CryptoFeedLabel: View {
    @Environment(Store.self) private var store
    let symbol: String
    @StateVar private var perpLine: String?

    var body: some View {
        let _ = store.cryptoFeedVersion
        let p = CryptoDirectory.shared.resolve(symbol)
        Menu {
            CryptoFeedItems(symbol: symbol)
        } label: {
            #if os(iOS)
            // The phone header is narrow: funding and open interest go on their own line, and nothing widens the header.
            VStack(alignment: .leading, spacing: 1) {
                Text(SourceLabel.text(symbol) ?? "").lineLimit(1)
                if let perpLine { Text(perpLine).lineLimit(1) }
            }
            .multilineTextAlignment(.leading)
            #else
            HStack(spacing: 4) {
                Text(SourceLabel.text(symbol) ?? "")
                if let perpLine { Text("· " + perpLine) }
            }
            #endif
        }
        .borderlessMenu()
        #if os(macOS)
        .fixedSize()
        #endif
        .help("Where the prices come from. Pick an exchange, spot or perpetual; Default joins older daily history from the exchange that goes back furthest.")
        .task(id: "\(p?.key ?? "")|\(store.cryptoFeedVersion)") {
            perpLine = nil
            guard let p, p.perp else { return }
            while !Task.isCancelled {
                if let st = await MultiCryptoProvider().perpStats(p) {
                    let f = (st["funding_rate"] as? Double ?? 0) * 100
                    let oi = st["open_interest_usd"] as? Double ?? 0
                    perpLine = String(format: "funding %.4f%%/%@ · OI $%@", f, st["funding_period"] as? String ?? "", Self.compact(oi))
                }
                try? await Task.sleep(for: .seconds(30))
            }
        }
    }

    static func compact(_ v: Double) -> String {
        v >= 1e9 ? String(format: "%.2fB", v / 1e9) : v >= 1e6 ? String(format: "%.1fM", v / 1e6) : String(format: "%.0f", v)
    }
}
