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

extension Store {
    /// The open list's symbols and id: the source menus' "Add One Source as Its Own Watchlist Row".
    var sourceRowsContext: [String: Any] {
        ["inList": currentList?.symbols ?? [], "listId": currentList?.id.uuidString ?? ""]
    }

    /// Runs a source menu item: "feed:<market>" (crypto), "indexFeed:<kind>", "addRow:<symbol>".
    func runSourceMenu(_ id: String, symbol: String) {
        let arg = id.split(separator: ":", maxSplits: 1).count > 1 ? String(id.split(separator: ":", maxSplits: 1)[1]) : ""
        if id.hasPrefix("feed:") { setCryptoFeed(arg.isEmpty ? nil : arg, for: symbol) }
        else if id.hasPrefix("indexFeed:") { setIndexFeed(IndexCFD.Kind(rawValue: arg), for: symbol) }
        else if id.hasPrefix("addRow:") { addSymbol(arg) }
    }
}

/// The Data Source menu's items for a crypto symbol (the core's, menus.rs `crypto_feed`): the default, then every
/// exchange's spot market and perpetual, then a source as its own watchlist row.
struct CryptoFeedItems: View {
    @Environment(Store.self) private var store
    let symbol: String

    var body: some View {
        let _ = store.cryptoFeedVersion
        let feeds = CryptoDirectory.shared.feeds(for: symbol)
        let pair = { (p: CryptoPair) in ["symbol": p.symbol, "label": p.label] }
        var v = store.sourceRowsContext
        v["menu"] = [
            "current": CryptoDirectory.shared.feed(for: symbol) as Any,
            "default": CryptoDirectory.shared.resolve(symbol, override: false)?.label as Any,
            "spot": feeds.filter { !$0.perp }.map(pair), "perp": feeds.filter(\.perp).map(pair),
        ]
        return CoreMenuItems(items: RustCore.call("cryptoFeedMenu", v)?["items"] as? [[String: Any]] ?? []) { store.runSourceMenu($0, symbol: symbol) }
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
