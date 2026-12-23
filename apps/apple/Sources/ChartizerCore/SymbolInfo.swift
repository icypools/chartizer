import SwiftUI

/// A feed's delay (chartizer_data::index `delay_json`): the badge beside the ticker ("D", "EOD").
struct FeedDelay {
    let badge: String, tooltip: String, color: Color?
    /// nil in real time.
    init?(_ v: Any?) {
        guard let d = v as? [String: Any] else { return nil }
        badge = d.text("badge"); tooltip = d.text("tooltip"); color = (d["color"] as? String).map { Color(hex: $0) }
    }
}

/// What the core knows of a symbol (names.rs, feeds.rs, chartizer_data::index): its names, its delay badge and
/// whether its source can be picked. Kept until a quote may have brought a name or a pick changed.
struct SymbolInfo {
    let sourceMenu: Bool
    /// The line under the ticker in a list ("" for none), its name with exchange and contract month.
    let subtitle: String, legend: String
    /// The badge beside the ticker ("D", "EOD"), nil in real time.
    let delay: FeedDelay?

    private init(_ d: [String: Any]) {
        sourceMenu = d["sourceMenu"] as? Bool ?? false
        subtitle = d["subtitle"] as? String ?? ""
        legend = d["legend"] as? String ?? ""
        delay = FeedDelay(d["delay"])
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
    let delay: FeedDelay?
    init(symbol: String) { delay = SymbolInfo.of(symbol).delay }
    init(_ delay: FeedDelay?) { self.delay = delay }
    var body: some View {
        if let d = delay {
            Text(d.badge).foregroundStyle(d.color ?? .secondary)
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
    /// After a change of picks: the core has dropped the old source's bars; the charts load again.
    func feedsChanged() {
        feedVersion += 1
        Task { await reloadAll() }
    }

    /// Runs a source menu item (the core's feedPick): saves the pick and loads the charts again, or adds the row.
    fileprivate func runSourceMenu(_ id: String, symbol: String) {
        let r = RustCore.call("feedPick", ["prefs": LocalPrefs.shared.fileText(), "symbol": symbol, "id": id]) ?? [:]
        if let e = r["listEdit"] as? [String: Any] { applyListEdit(e) }
        guard let p = r["prefs"] as? [String: Any] else { return }
        noteUserChange()
        LocalPrefs.shared.take(p)
        feedsChanged()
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
            items = await RustData.reply("feedMenu", store.aboutLists(["symbol": symbol]))?["items"] as? [[String: Any]] ?? []
            perpLine = nil
            while !Task.isCancelled {
                guard let r = await RustData.reply("perpLine", ["symbol": symbol]), r["perp"] as? Bool == true else { break }
                perpLine = r["line"] as? String ?? perpLine
                try? await Task.sleep(for: .seconds((r["everyMs"] as? Double).map { $0 / 1000 } ?? RustCore.pause))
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

/// A row of a search (list_ui.rs `search_view`).
struct SearchHit: Identifiable {
    let symbol, display, name, exchange, kind: String
    /// "In your watchlists: Tech", empty when in none.
    let lists: String
    let delay: FeedDelay?
    var id: String { symbol }

    init(_ d: [String: Any]) {
        symbol = d.text("symbol"); display = d.text("display"); name = d.text("name")
        exchange = d.text("exchange"); kind = d.text("kind"); lists = d.text("lists")
        delay = FeedDelay(d["delay"])
    }
}

/// A search as it is typed, for every search field: the matches known at once, the online ones after a pause in typing,
/// and the row the arrow keys are on, which new results keep only when the keys moved it.
@MainActor @Observable
final class SymbolSearch {
    private(set) var hits: [SearchHit] = []
    private(set) var pick = 0
    /// The line under the results (the keys, "Searching…", no matches), and the list's name before typing in a panel.
    private(set) var status = ""
    private(set) var caption = ""
    /// The typed formula: what it charts, the hint and the button that charts it.
    private(set) var formula: (symbol: String, hint: String, label: String)?
    private var query = ""
    private var moved: String?

    /// Run from the field's `.task(id:)`: a newer text cancels it. `panel`: the shown watchlist before typing.
    func run(_ q: String, _ store: Store, panel: Bool = false) async {
        moved = nil
        func ask(online: Bool) -> [String: Any] {
            store.aboutLists(["q": q, "online": online, "panel": panel, "compare": store.searchForCompare, "platform": Platform.isMac ? "mac" : "ios", "moved": moved ?? NSNull()])
        }
        let local = RustCore.call("searchView", ask(online: false)) ?? [:]
        take(local, q)
        guard !q.isEmpty, (try? await Task.sleep(for: .milliseconds(local["pauseMs"] as? Int ?? 0))) != nil else { return }
        let r = await RustData.reply("searchView", ask(online: true))
        guard !Task.isCancelled, var r else { return }
        // The keys may have moved while it was asked.
        r["pick"] = RustCore.call("searchPick", ["moved": moved ?? NSNull(), "symbols": r.list("hits").map { $0.text("symbol") }])?["pick"]
        take(r, q)
    }

    private func take(_ v: [String: Any], _ q: String) {
        hits = v.list("hits").map(SearchHit.init)
        pick = v["pick"] as? Int ?? 0
        status = v.text("status"); caption = v.text("caption")
        formula = (v["formula"] as? [String: Any]).map { ($0.text("symbol"), $0.text("hint"), $0.text("label")) }
        query = q
    }

    func clear() { take([:], ""); moved = nil }

    func move(_ step: Int) {
        pick = min(max(pick + step, 0), max(hits.count - 1, 0))
        moved = hits.indices.contains(pick) ? hits[pick].symbol : nil
    }

    /// What Return takes for `q` (list_ui.rs `search_choice`); the picked row counts once the list caught up with the typing.
    func choice(_ q: String, _ store: Store) -> String? {
        let picked = query == q && hits.indices.contains(pick) ? hits[pick].symbol : nil
        return store.listCall("searchChoice", ["q": q, "picked": picked ?? NSNull()])["symbol"] as? String
    }
}

/// The single chart's source and why it couldn't load, bottom left (a grid's charts each show their own, GridCellView).
struct ChartSourcePill: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    var body: some View {
        let grid = (store.chartWindows.first { $0.id == windowID }?.cells.count ?? 1) > 1
        let symbol = grid ? nil : store.selectedSymbol.flatMap { SourceLabel.text($0) == nil ? nil : $0 }
        let error = store.bars.isEmpty ? nil : store.error
        if symbol != nil || error != nil {
            HStack(spacing: 6) {
                if let symbol { BrokerWarning(); SourceLabel(symbol: symbol).foregroundStyle(.secondary) }
                if let error { Text(error).foregroundStyle(.red).lineLimit(1) }
            }
            .sourceCapsule().accessibilityIdentifier("sourceLabel")
        }
    }
}
