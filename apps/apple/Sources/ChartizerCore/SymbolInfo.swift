import SwiftUI

/// What the core knows of a symbol (names.rs, feeds.rs, chartizer_data::index): its names, its delay badge, whether it
/// is a formula and whether its source can be picked. Kept until a quote may have brought a name or a pick changed.
struct SymbolInfo {
    let formula: Bool, sourceMenu: Bool
    /// The line under the ticker in a list ("" for none), its name alone and with exchange and contract month.
    let subtitle: String, name: String, legend: String
    /// What it is priced in, once a quote said.
    let currency: String?
    /// The badge beside the ticker ("D", "EOD"), nil in real time.
    let delay: (badge: String, late: Bool, tooltip: String)?

    private init(_ d: [String: Any]) {
        formula = d["formula"] as? Bool ?? false
        sourceMenu = d["sourceMenu"] as? Bool ?? false
        subtitle = d["subtitle"] as? String ?? ""
        name = d["name"] as? String ?? ""
        legend = d["legend"] as? String ?? ""
        currency = d["currency"] as? String
        delay = (d["delay"] as? [String: Any]).map {
            ($0["badge"] as? String ?? "", $0["kind"] as? String == "delayed", $0["tooltip"] as? String ?? "")
        }
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var memo: [String: SymbolInfo] = [:]

    static func of(_ symbol: String, futuresNames: Bool = true) -> SymbolInfo {
        let key = (futuresNames ? "+" : "-") + symbol
        if let i = lock.withLock({ memo[key] }) { return i }
        let i = SymbolInfo(RustCore.call("symbolInfo", ["symbol": symbol, "futuresNames": futuresNames, "full": !Platform.isMac]) ?? [:])
        lock.withLock { memo[key] = i }
        return i
    }

    static func forget() { lock.withLock { memo.removeAll(keepingCapacity: true) } }
}

/// Small orange superscript "D" (or grey "EOD") right of a symbol name.
struct DelayBadge: View {
    let symbol: String
    var body: some View {
        if let d = SymbolInfo.of(symbol).delay {
            Text(d.badge).foregroundStyle(d.late ? Color(hex: "#FF9800") : .secondary)
                .font(.system(size: 8, weight: .bold))
                .baselineOffset(6)
                .lineLimit(1).fixedSize()
                .help(d.tooltip)
        }
    }
}

// MARK: - Where a symbol's prices come from

/// The feed picks (prefs.json "crypto.feeds", "index.feeds"; they sync) and the exchanges' market lists.
enum Feeds {
    static let listsChanged = Notification.Name("CryptoListsChanged")
    static let keys = ["crypto.feeds", "index.feeds"]

    /// Hands the picks to the core: at start and whenever prefs.json changes.
    static func push(_ prefs: [String: Any]) {
        _ = RustCore.call("feedPicks", ["prefs": prefs.filter { keys.contains($0.key) }])
        SymbolInfo.forget()
        ChartTimeZone.forget()
    }

    /// Downloads the exchanges' market lists when there are none or they are a day old.
    static func refreshLists() {
        Task.detached(priority: .utility) {
            guard let r = try? await RustData.call("cryptoEnsure", ["wait": true]), r["changed"] as? Bool == true else { return }
            SymbolInfo.forget()
            await MainActor.run { NotificationCenter.default.post(name: listsChanged, object: nil) }
        }
    }
}

extension Store {
    /// Picks a symbol's source: an exchange's market ("crypto.feeds") or an index name's kind ("index.feeds"), nil for
    /// the default, and reloads everything showing it.
    func setFeed(_ feed: String?, key: String, for symbol: String) {
        var m = LocalPrefs.shared.stringMap(key)
        m[symbol.uppercased()] = feed
        LocalPrefs.shared.set(m.isEmpty ? nil : m, forKey: key)
        feedsChanged([symbol])
    }

    /// After a change of picks: what the charts keep of these symbols is loaded again.
    func feedsChanged(_ symbols: some Sequence<String>) {
        for s in symbols { BarCache.shared.remove(symbol: s); BarCache.shared.remove(symbol: s.uppercased()) }
        feedVersion += 1
        showLive()
        Task { await reloadAll() }
    }

    /// Runs a source menu item: "feed:<market>" (crypto), "indexFeed:<kind>", "addRow:<symbol>".
    fileprivate func runSourceMenu(_ id: String, symbol: String) {
        let parts = id.split(separator: ":", maxSplits: 1).map(String.init)
        let arg = parts.count > 1 ? parts[1] : ""
        switch parts.first {
        case "feed": setFeed(arg.isEmpty ? nil : arg, key: "crypto.feeds", for: symbol)
        case "indexFeed": setFeed(arg == "automatic" || arg.isEmpty ? nil : arg, key: "index.feeds", for: symbol)
        case "addRow": addSymbol(arg)
        default: break
        }
    }
}

/// The chart's source label, bottom left of the chart, always shown (chartizer_data::source): "Yahoo · pre-market",
/// "E*TRADE · after hours · Yahoo history". A crypto symbol's or an index name's is a menu to pick the source, with a
/// perpetual's funding and open interest.
struct SourceLabel: View {
    @Environment(Store.self) private var store
    let symbol: String
    @StateVar private var said: String?
    @StateVar private var perpLine: String?
    @StateVar private var items: [[String: Any]] = []

    /// The core's text for `symbol` (nil for a formula or a portfolio).
    static func text(_ symbol: String) -> String? { BrokerHub.shared.label(symbol) }

    var body: some View {
        let _ = store.feedVersion
        // Never an empty pill: before the first refresh (the state is filled on appear) the text is read here.
        let text = said ?? Self.text(symbol) ?? ""
        Group {
            if SymbolInfo.of(symbol).sourceMenu { menu(text) } else if !text.isEmpty { Text(text).lineLimit(1).truncationMode(.middle) }
        }
        .task(id: "\(symbol)|\(store.feedVersion)|\(store.currentList?.symbols.count ?? 0)") {
            said = Self.text(symbol)
            guard SymbolInfo.of(symbol).sourceMenu else { return }
            let a: [String: Any] = ["symbol": symbol, "inList": store.currentList?.symbols ?? [], "listId": store.currentList?.id.uuidString ?? ""]
            items = await RustData.reply("feedMenu", a)?["items"] as? [[String: Any]] ?? []
            perpLine = nil
            while !Task.isCancelled {
                guard let r = await RustData.reply("perpLine", ["symbol": symbol]), r["perp"] as? Bool == true else { break }
                perpLine = r["line"] as? String ?? perpLine
                try? await Task.sleep(for: .seconds(30))
            }
        }
        // What served it changes (BrokerHub.changed follows the core's served-by record, which every routed poll updates).
        .onReceive(NotificationCenter.default.publisher(for: BrokerHub.changed)) { _ in said = Self.text(symbol) }
    }

    private func menu(_ text: String) -> some View {
        Menu {
            CoreMenuItems(items: items) { store.runSourceMenu($0, symbol: symbol) }
        } label: {
            #if os(iOS)
            // The phone header is narrow: funding and open interest go on their own line, and nothing widens the header.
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
        .help(W("feedAbout"))
    }
}

// MARK: - Search

struct SearchHit: Identifiable, Hashable {
    let symbol: String; let name: String; let exchange: String; var kind: String = ""
    var id: String { symbol }

    /// The core's search (chartizer_data::search): what it knows without a request, or everything (`online`).
    static func find(_ q: String, in watchlist: [String] = []) -> [SearchHit] { hits(RustCore.call("search", args(q, watchlist, false))) }
    static func online(_ q: String, in watchlist: [String] = []) async -> [SearchHit] { hits(await RustData.reply("search", args(q, watchlist, true))) }

    private static func args(_ q: String, _ wl: [String], _ online: Bool) -> [String: Any] { ["q": q, "watchlist": wl, "online": online] }
    private static func hits(_ r: [String: Any]?) -> [SearchHit] {
        (r?["hits"] as? [[String: Any]] ?? []).map {
            SearchHit(symbol: $0["symbol"] as? String ?? "", name: $0["name"] as? String ?? "", exchange: $0["exchange"] as? String ?? "",
                      kind: $0["kind"] as? String ?? "")
        }
    }
}

/// A search as it is typed, for every search field: the matches known at once, the online ones after a pause in typing,
/// and the row the arrow keys are on, which new results keep only when the keys moved it.
@MainActor @Observable
final class SymbolSearch {
    private(set) var hits: [SearchHit] = []
    private(set) var pick = 0
    private var query = ""
    private var moved: String?

    /// Run from the field's `.task(id:)`: a newer text cancels it.
    func run(_ q: String, in watchlist: [String] = []) async {
        let local = SearchHit.find(q, in: watchlist)
        moved = nil
        if !local.isEmpty || q.isEmpty { hits = local; query = q; pick = 0 }
        guard !q.isEmpty, (try? await Task.sleep(for: .milliseconds(120))) != nil else { return }
        let r = await SearchHit.online(q, in: watchlist)
        guard !Task.isCancelled else { return }
        hits = r; query = q
        pick = RustCore.call("searchPick", ["moved": moved as Any, "symbols": r.map(\.symbol)])?["r"] as? Int ?? 0
    }

    func clear() { hits = []; query = ""; pick = 0; moved = nil }

    func move(_ step: Int) {
        pick = min(max(pick + step, 0), max(hits.count - 1, 0))
        moved = hits.indices.contains(pick) ? hits[pick].symbol : nil
    }

    /// What Return takes for `q`: the formula typed, the picked row, or (pressed before the list caught up with the
    /// typing) the text's own first match.
    func choice(_ q: String, in watchlist: [String] = []) -> String {
        if SymbolInfo.of(q).formula { return q }
        if query == q { return hits.indices.contains(pick) ? hits[pick].symbol : q }
        return SearchHit.find(q, in: watchlist).first?.symbol ?? q
    }
}
