import SwiftUI

/// CFD-style stock-index names (NAS100, US500, US30 …, as brokers like Capital.com, OANDA or Pepperstone name them)
/// and where their prices come from. Like a crypto coin, each one has several markets that are related but not the
/// same series (a perpetual carries funding, a future carries basis, the cash index has neither):
/// - a perpetual on Hyperliquid (trade.xyz's HIP-3 markets): free and live, around the clock, history from late 2025;
/// - the CME front-month future: live from a connected broker that carries it, otherwise Yahoo, 10 minutes late;
/// - the cash index: Yahoo, during US hours.
/// The pick is saved per symbol in prefs.json ("index.feeds", so it syncs). Without one: futures when a connected
/// broker carries them, else the perpetual, else the cash index (Nikkei 225 and KOSPI 200: the perpetual first, quoted
/// at its mark price). One source per chart: they're never spliced together.
/// Commodities (USOIL, GOLD, NATURALGAS, CL1!, GC1! …) have the same choice between their front-month future and
/// trade.xyz's perpetual; they stay on the future unless the perpetual is picked or the future doesn't answer.
/// The families, the pick's rules, the titles and the freshness line are the Rust core's (chartizer_core::feeds,
/// symbols.rs); Swift reads the saved pick and asks BrokerHub whether a connected broker carries the future.
enum IndexCFD {
    enum Kind: String, CaseIterable, Sendable {
        case perp, futures, cash
        var title: String {
            switch self { case .perp: "Perpetual"; case .futures: "Futures"; case .cash: "Cash index" }
        }
    }

    struct Family: Sendable {
        let name: String
        let aliases: [String]
        let cash: String
        let futures: String?
        let perp: String?          // HYPERLIQUID:<base>USD.P, a market listed in hip3Perps
        let cashRow: String?       // the cash index as a row of its own (TVC:SPX; the core's IndexFamily::row_symbol)

        func symbol(_ k: Kind) -> String? {
            // A commodity (USOIL, GOLD, CL1! …) has a future and a perpetual, no cash market.
            switch k { case .perp: perp; case .futures: futures; case .cash: cash.isEmpty ? nil : cash }
        }
        var kinds: [Kind] { Kind.allCases.filter { symbol($0) != nil } }
        /// What "Add one source as its own watchlist row" adds (the cash index pinned, so it isn't the index's row).
        func rowSymbol(_ k: Kind) -> String? { k == .cash ? cashRow : symbol(k) }
    }

    private static let table: (families: [Family], hip3: [(String, String)], markQuoted: Set<String>) = {
        let r = RustCore.call("indexFamilies", [:]) ?? [:]
        let fams: [Family] = ((r["families"] as? [[String: Any]]) ?? []).map { f in
            Family(name: f["name"] as? String ?? "", aliases: f["aliases"] as? [String] ?? [], cash: f["cash"] as? String ?? "",
                   futures: f["futures"] as? String, perp: f["perp"] as? String, cashRow: f["cashRow"] as? String)
        }
        let hip3: [(String, String)] = ((r["hip3"] as? [[String]]) ?? []).compactMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
        return (fams, hip3, Set((r["markQuoted"] as? [String]) ?? []))
    }()

    /// HIP-3 market → the base it's listed under in CryptoDirectory (HYPERLIQUID:<base>USD.P).
    static var hip3Perps: [(String, String)] { table.hip3 }
    static var families: [Family] { table.families }
    /// HIP-3 markets quoted at their mark price (they trade a few times an hour): polled, not streamed trade by trade.
    static var markQuoted: Set<String> { table.markQuoted }

    private static let memoLock = NSLock()
    nonisolated(unsafe) private static var memo: [String: Int] = [:]

    /// The family of an index name, with or without a broker prefix (CAPITALCOM:NAS100, OANDA:NAS100USD); memoized
    /// (asked for every symbol a chart, a quote or a badge shows).
    static func family(_ raw: String) -> Family? {
        memoLock.lock()
        let hit = memo[raw]
        memoLock.unlock()
        let i: Int
        if let hit { i = hit } else {
            let name = RustCore.call("indexFamily", ["raw": raw])?["r"] as? String
            i = name.flatMap { n in families.firstIndex { $0.name == n } } ?? -1
            memoLock.lock()
            if memo.count >= 4096 { memo.removeAll(keepingCapacity: true) }
            memo[raw] = i
            memoLock.unlock()
        }
        return i >= 0 ? families[i] : nil
    }

    /// The source picked for a symbol, nil = automatic.
    static func choice(_ raw: String) -> Kind? {
        LocalPrefs.shared.stringMap("index.feeds")[raw.uppercased()].flatMap(Kind.init(rawValue:))
    }

    static func setChoice(_ k: Kind?, for raw: String) {
        var m = LocalPrefs.shared.stringMap("index.feeds")
        m[raw.uppercased()] = k?.rawValue
        LocalPrefs.shared.set(m.isEmpty ? nil : m, forKey: "index.feeds")
    }

    /// The connected broker that carries a family's future (it then streams it live), if any.
    static func futuresBroker(_ f: Family) -> String? {
        guard let fut = f.futures else { return nil }
        return BrokerHub.shared.active(.bars).first(where: { BrokerHub.brokerSymbol(fut, $0.broker) != nil })?.broker.title
    }

    /// What automatic picks: futures when a connected broker carries them, else the perpetual, else the cash index.
    static func automatic(_ f: Family) -> Kind {
        let r = RustCore.call("indexAutomatic", ["family": f.name, "live": futuresBroker(f) != nil])?["r"] as? String
        return r.flatMap(Kind.init(rawValue:)) ?? (f.perp != nil ? .perp : .cash)
    }

    static func kind(_ raw: String) -> Kind? {
        guard let f = family(raw) else { return nil }
        let r = RustCore.call("indexKind", ["raw": raw, "choice": LocalPrefs.shared.stringMap("index.feeds")[raw.uppercased()] ?? NSNull(),
                                             "live": futuresBroker(f) != nil])?["r"] as? String
        return r.flatMap(Kind.init(rawValue:))
    }

    /// The symbol whose prices an index name shows (HYPERLIQUID:XYZ100USD.P, NQ1!, NDX), or nil for any other symbol.
    static func effective(_ raw: String) -> String? {
        guard let f = family(raw), let k = kind(raw) else { return nil }
        return f.symbol(k)
    }

    /// An index name showing its perpetual: it trades around the clock in UTC days, like crypto.
    static func perpBacked(_ raw: String) -> Bool { effective(raw).map { SymbolMap.cryptoProduct($0) != nil } ?? false }

    /// "Hyperliquid perp (trade.xyz XYZ100)", "CME NQ futures", "Nasdaq 100 cash index".
    static func sourceTitle(_ f: Family, _ k: Kind) -> String {
        RustCore.call("indexTitle", ["family": f.name, "kind": k.rawValue])?["r"] as? String ?? f.name
    }

    /// "live", "10-min delayed (Yahoo/CME)", or the broker serving it.
    static func freshness(_ f: Family, _ k: Kind) -> String {
        var a = RustCore.clock(Date())
        a["family"] = f.name
        a["kind"] = k.rawValue
        a["via"] = k == .futures ? (futuresBroker(f) ?? NSNull()) : NSNull()
        return RustCore.call("indexFreshness", a)?["r"] as? String ?? ""
    }
}

extension Store {
    /// Picks an index name's source (nil = automatic) and reloads everything showing it.
    func setIndexFeed(_ k: IndexCFD.Kind?, for symbol: String) {
        IndexCFD.setChoice(k, for: symbol)
        BarCache.shared.remove(symbol: symbol)
        BarCache.shared.remove(symbol: symbol.uppercased())
        quotes[symbol] = nil
        cryptoFeedVersion += 1
        updateCryptoSubscriptions()
        Task { await reloadAll(); await refreshQuotes() }
    }
}

/// "S&P 500 · Hyperliquid perp (trade.xyz SP500) · live": a menu to pick the source (bottom left of the chart, like
/// a crypto symbol's exchange).
struct IndexFeedLabel: View {
    @Environment(Store.self) private var store
    let symbol: String
    @StateVar private var perpLine: String?

    var body: some View {
        let _ = store.cryptoFeedVersion
        if let f = IndexCFD.family(symbol), let k = IndexCFD.kind(symbol) {
            // The core's source label (SourceLabel's rule): the market in use and how fresh it is.
            let text = SourceLabel.text(symbol) ?? "\(IndexCFD.sourceTitle(f, k)) · \(IndexCFD.freshness(f, k))"
            Menu {
                MenuChoice("Automatic: \(IndexCFD.sourceTitle(f, IndexCFD.automatic(f)))", selected: IndexCFD.choice(symbol) == nil) {
                    store.setIndexFeed(nil, for: symbol)
                }
                Divider()
                ForEach(f.kinds, id: \.self) { kind in
                    MenuChoice("\(IndexCFD.sourceTitle(f, kind)) · \(IndexCFD.freshness(f, kind))", selected: IndexCFD.choice(symbol) == kind) {
                        store.setIndexFeed(kind, for: symbol)
                    }
                }
                Divider()
                Menu("Add one source as its own watchlist row") {
                    ForEach(f.kinds, id: \.self) { kind in
                        if let s = f.rowSymbol(kind) {
                            Button("\(SymbolMap.display(s)) · \(IndexCFD.sourceTitle(f, kind))") { store.addSymbol(s) }
                                .disabled(store.currentList?.symbols.contains(s) ?? true || store.currentList?.isPortfolios == true)
                        }
                    }
                }
            } label: {
                #if os(iOS)
                VStack(alignment: .leading, spacing: 1) {
                    Text(text).lineLimit(1)
                    if let perpLine { Text(perpLine).lineLimit(1) }
                }
                .multilineTextAlignment(.leading)
                #else
                HStack(spacing: 4) {
                    Text(text)
                    if let perpLine { Text("· " + perpLine) }
                }
                #endif
            }
            .borderlessMenu()
            #if os(macOS)
            .fixedSize()
            #endif
            .help("\(f.name): pick where the prices come from. The perpetual, the future and the cash index are different series (funding, basis), so the chart shows one at a time.")
            .task(id: "\(symbol)|\(k.rawValue)|\(store.cryptoFeedVersion)") {
                perpLine = nil
                guard k == .perp, let s = f.perp else { return }
                await CryptoDirectory.shared.ensureLoaded()
                guard let p = CryptoDirectory.shared.resolve(s) else { return }
                while !Task.isCancelled {
                    if let st = await MultiCryptoProvider().perpStats(p) {
                        let fr = (st["funding_rate"] as? Double ?? 0) * 100
                        let oi = st["open_interest_usd"] as? Double ?? 0
                        perpLine = String(format: "funding %.4f%%/%@ · OI $%@", fr, st["funding_period"] as? String ?? "", CryptoFeedLabel.compact(oi))
                    }
                    try? await Task.sleep(for: .seconds(30))
                }
            }
        }
    }
}
