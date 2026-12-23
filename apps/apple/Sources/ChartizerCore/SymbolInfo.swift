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
/// open interest. On the active chart, the broker to sign in to again goes before it.
struct SourceLabel: View {
    @Environment(Store.self) private var store
    let chart: CoreChart

    /// "label" (null for a formula or a portfolio), "line", "menu", "warning".
    @MainActor static func text(_ chart: CoreChart) -> [String: Any] {
        _ = chart.drawn
        return RustCore.answer("chartSource", ["chart": chart.number])
    }

    var body: some View {
        let r = Self.text(chart), text = r.text("label")
        HStack(spacing: 6) {
            BrokerWarning(text: r["warning"] as? String)
            if r.on("menu") { SourceMenu(chart: chart, text: text, line: r["line"] as? String) }
            else if !text.isEmpty { Text(text).lineLimit(1).truncationMode(.middle) }
        }
    }
}

private struct SourceMenu: View {
    @Environment(Store.self) private var store
    let chart: CoreChart, text: String, line: String?
    /// The markets come from the exchanges (the first time over the network).
    @StateVar private var items: [[String: Any]] = []

    var body: some View {
        Menu {
            CoreMenuItems(items: items) { id in
                store.here("feedPick", ["chart": chart.number, "id": id])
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
                if let line { Text(verbatim: "·"); Text(line) }
            }
            #endif
        }
        .borderlessMenu()
        #if os(macOS)
        .fixedSize()
        #endif
        .help(W("feedAbout"))
        .task(id: [chart.symbol] + ["prefs", "watchlists"].map { String(Core.shared.turn($0)) }) {
            items = await RustCore.later("feedMenu", ["chart": chart.number]).list("items")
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
                if label { SourceLabel(chart: store.chart).foregroundStyle(.secondary) }
                if !failed.isEmpty { Text(failed).foregroundStyle(.red).lineLimit(1) }
            }
            .sourceCapsule().accessibilityIdentifier("sourceLabel")
        }
    }
}

// MARK: - Search

/// What a search field shows as it is typed (pages.rs `searchView`): what the core knows at once and what it finds online
/// when it comes.
@MainActor @Observable
final class SymbolSearch {
    /// "panel": a panel's field, which lists the shown watchlist before anything is typed; "form": a form's; nil: the chart's.
    private let field: String?
    fileprivate let desk = UUID().uuidString
    /// "hits" (symbol, display, name, exchange, kind, lists, delay, …), "pick", "note", "formula".
    private(set) var view: [String: Any] = [:]
    private(set) var query = ""
    @ObservationIgnored private var compare = false

    init(_ field: String? = nil) { self.field = field }

    var hits: [[String: Any]] { view.list("hits") }
    /// The row Return takes.
    var pick: Int { view.int("pick") }
    /// The line with the results: the keys, "Searching…", what a formula is, the list's name before typing in a panel.
    var note: String { view.text("note") }

    fileprivate func show(_ q: String, compare: Bool) {
        (query, self.compare) = (q, compare)
        ask()
    }
    private func ask(_ more: [String: Any] = [:]) {
        view = RustCore.answer("searchView", more.merging(["desk": desk, "q": query, "field": field ?? NSNull(), "compare": compare]) { a, _ in a })
    }
    /// The arrow keys.
    func move(_ step: Int) { ask(["step": step]) }
    /// What Return takes for `q`.
    func choice(_ q: String) -> String? { RustCore.answer("searchChoice", ["desk": desk, "q": q])["symbol"] as? String }
}

extension View {
    /// Shows in `search` what is typed, and again when the core has found more.
    func searches(_ search: SymbolSearch, _ text: String, compare: Bool = false) -> some View {
        onChange(of: text, initial: true) { search.show(text, compare: compare) }
            .onChange(of: compare) { search.show(text, compare: compare) }
            .onChange(of: Core.shared.turn("search/" + search.desk)) { search.show(text, compare: compare) }
            .onDisappear { search.show("", compare: compare) }
    }
}

/// A result in a narrow list: its symbol and name.
struct SearchHitName: View {
    let hit: [String: Any]
    var body: some View {
        HStack(spacing: 4) { Text(hit.text("display")).fontWeight(.semibold); DelayBadge(FeedDelay(hit["delay"])) }.lineLimit(1)
        Text(hit.name).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
        Spacer(minLength: 4)
    }
}
