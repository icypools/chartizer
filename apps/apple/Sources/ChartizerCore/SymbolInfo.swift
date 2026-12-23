import SwiftUI

/// A feed's delay (chartizer_data::index `delay_json`): the badge beside the ticker ("D", "EOD").
struct FeedDelay: Equatable {
    let badge: String, tooltip: String, color: Color?
    /// nil in real time.
    init?(_ v: Any?) {
        guard let d = v as? [String: Any] else { return nil }
        badge = d.text("badge"); tooltip = d.text("tooltip"); color = (d["color"] as? String).map { Color(hex: $0) }
    }
}

/// Small orange superscript "D" (or grey "EOD") right of a symbol name.
struct DelayBadge: View {
    let delay: FeedDelay?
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

/// A chart's source label, bottom left of it, always shown (pages.rs `chartSource`): "Yahoo · pre-market", "E*TRADE · after
/// hours · Yahoo history". A crypto symbol's or an index name's is a menu to pick the source, with a perpetual's funding and
/// open interest.
struct SourceLabel: View {
    @Environment(Store.self) private var store
    let chart: CoreChart

    /// "label" (null for a formula or a portfolio), "line", "menu".
    @MainActor static func text(_ chart: CoreChart) -> [String: Any] {
        _ = chart.drawn
        return RustCore.answer("chartSource", ["chart": chart.number])
    }

    var body: some View {
        let r = Self.text(chart), text = r.text("label")
        if r.on("menu") { SourceMenu(symbol: chart.symbol, text: text, line: r["line"] as? String) }
        else if !text.isEmpty { Text(text).lineLimit(1).truncationMode(.middle) }
    }
}

private struct SourceMenu: View {
    @Environment(Store.self) private var store
    let symbol: String, text: String, line: String?
    /// The markets come from the exchanges (the first time over the network).
    @StateVar private var items: [[String: Any]] = []

    var body: some View {
        Menu {
            CoreMenuItems(items: items) { id in
                store.here("feedPick", ["symbol": symbol, "id": id])
                Core.shared.changed(["prefs", "watchlists"])
            }
        } label: {
            #if os(iOS)
            // The phone header is narrow: funding and open interest go on their own line, and nothing widens the header.
            VStack(alignment: .leading, spacing: 1) {
                Text(text).lineLimit(1)
                if let line { Text(line).lineLimit(1) }
            }
            .multilineTextAlignment(.leading)
            #else
            HStack(spacing: 4) {
                Text(text)
                if let line { Text("· " + line) }
            }
            #endif
        }
        .borderlessMenu()
        #if os(macOS)
        .fixedSize()
        #endif
        .help(W("feedAbout"))
        .task(id: [symbol] + ["prefs", "watchlists"].map { String(Core.shared.turn($0)) }) {
            items = await RustCore.later("feedMenu", ["symbol": symbol]).list("items")
        }
    }
}

/// The single chart's source and why it couldn't load, bottom left (a grid's charts each show their own, GridCellView).
struct ChartSourcePill: View {
    @Environment(Store.self) private var store
    var body: some View {
        let label = store.charts.count == 1 && !SourceLabel.text(store.chart).text("label").isEmpty
        // (Without bars the chart itself says why.)
        let failed = store.chartAnswer(["cmd": "failedLoad"]).text("text")
        if label || !failed.isEmpty {
            HStack(spacing: 6) {
                if label { BrokerWarning(); SourceLabel(chart: store.chart).foregroundStyle(.secondary) }
                if !failed.isEmpty { Text(failed).foregroundStyle(.red).lineLimit(1) }
            }
            .sourceCapsule().accessibilityIdentifier("sourceLabel")
        }
    }
}

// MARK: - Search

/// A symbol search as it is typed, for every search field: the core (pages.rs `searchView`) shows what it knows at once and
/// what it finds online when it comes; the row the arrow keys are on stays only when the keys moved it.
@MainActor @Observable
final class SymbolSearch {
    /// A panel's field, which lists the shown watchlist before anything is typed.
    private let panel: Bool
    /// "hits" (symbol, display, name, exchange, kind, lists, delay), "pick", "status", "caption", "formula".
    private(set) var view: [String: Any] = [:]
    private var moved: String?
    @ObservationIgnored private weak var store: Store?
    private var query = ""

    init(panel: Bool = false) { self.panel = panel }

    var hits: [Hit] { view.list("hits").map(Hit.init) }
    var pick: Int { view["pick"] as? Int ?? 0 }
    /// The line under the results (the keys, "Searching…", no matches), and the list's name before typing in a panel.
    var status: String { view.text("status") }
    var caption: String { view.text("caption") }
    /// The typed formula: what it charts, the hint and the button that charts it.
    var formula: (symbol: String, hint: String, label: String)? {
        (view["formula"] as? [String: Any]).map { ($0.text("symbol"), $0.text("hint"), $0.text("label")) }
    }

    struct Hit {
        let symbol, display, name, exchange, kind: String
        /// "In your watchlists: Tech", empty when in none.
        let lists: String
        let delay: FeedDelay?
        init(_ d: [String: Any]) {
            symbol = d.text("symbol"); display = d.text("display"); name = d.text("name")
            exchange = d.text("exchange"); kind = d.text("kind"); lists = d.text("lists")
            delay = FeedDelay(d["delay"])
        }
    }

    fileprivate static func desk(_ s: Store, _ panel: Bool) -> String { panel ? s.id + "/panel" : s.id }
    fileprivate func show(_ q: String, _ s: Store) {
        if q != query { moved = nil }
        (query, store) = (q, s)
        view = RustCore.answer("searchView", ["desk": Self.desk(s, panel), "q": q, "panel": panel, "compare": s.searchForCompare, "platform": Platform.name, "moved": moved ?? NSNull()])
    }
    fileprivate func page(_ s: Store) -> Int { Core.shared.turn("search/" + Self.desk(s, panel)) }

    func move(_ step: Int) {
        let h = hits
        guard let store, !h.isEmpty else { return }
        moved = h[min(max(pick + step, 0), h.count - 1)].symbol
        show(query, store)
    }

    /// What Return takes for `q` (list_ui.rs `search_choice`): the row the keys are on, else the best match (of the shown
    /// watchlist before anything is typed: its first).
    func choice(_ q: String, _ s: Store) -> String? {
        let picked = query == q ? moved ?? (q.isEmpty ? hits.first?.symbol : nil) : nil
        return RustCore.answer("searchChoice", ["desk": Self.desk(s, panel), "q": q, "picked": picked ?? NSNull()])["symbol"] as? String
    }
}

extension View {
    /// Shows in `search` what is typed, and again when the core has found more.
    func searches(_ search: SymbolSearch, _ text: String) -> some View { modifier(Searches(search: search, text: text)) }
}

private struct Searches: ViewModifier {
    @Environment(Store.self) private var store
    let search: SymbolSearch, text: String
    func body(content: Content) -> some View {
        content.onChange(of: [text, "\(search.page(store))", "\(store.searchForCompare)"], initial: true) { search.show(text, store) }
    }
}
