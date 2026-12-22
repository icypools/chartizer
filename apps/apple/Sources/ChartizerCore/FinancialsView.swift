import SwiftUI

// Financials sheet: Overview · Earnings · Estimates · Dividends · Statements. The core fetches the data, words it and
// draws the charts (fin_view.rs, the "finView" call every app makes); this file lays it out.

/// A reply of the core's, passed between tasks and views.
struct FinPage: @unchecked Sendable {
    let v: [String: Any]
    init(_ v: [String: Any]) { self.v = v }

    func string(_ k: String) -> String? { v[k] as? String }
    func bool(_ k: String) -> Bool { (v[k] as? Bool) ?? false }
    func int(_ k: String) -> Int? { (v[k] as? NSNumber)?.intValue }
    func double(_ k: String) -> Double? { (v[k] as? NSNumber)?.doubleValue }
    func list(_ k: String) -> [FinPage] { ((v[k] as? [[String: Any]]) ?? []).map(FinPage.init) }
    func strings(_ k: String) -> [String] { (v[k] as? [String]) ?? [] }
    /// Rows of values: stats ([title, value]), legends ([title, color, dashed]), tooltips ([text, tone]).
    func rows(_ k: String) -> [[Any]] { (v[k] as? [[Any]]) ?? [] }
}

/// What a card asks the core for; a change asks again.
private struct FinQuery: Equatable {
    var tab: String
    var annual = false
    var basis = 0
    var shift = 0
    var revenue = false
    var chart = 0
    var hover: Int?
    var width = 0.0
    var dark = false
    var cached = false

    func load(_ symbol: String) async -> FinPage? {
        var a: [String: Any] = ["symbol": symbol, "phone": Platform.phoneIdiom, "tab": tab, "annual": annual, "basis": basis, "shift": shift,
                                "metric": revenue ? "revenue" : "eps", "chart": chart, "w": width, "dark": dark, "cached": cached]
        if let hover { a["hover"] = hover }
        return (try? await RustData.call("finView", a)).map(FinPage.init)
    }
}

private func tone(_ t: String?) -> Color {
    switch t {
    case "up": Color.up
    case "down": Color.down
    case "secondary": .secondary
    default: .primary
    }
}

struct FinancialsView: View {
    let symbol: String
    @Environment(\.colorScheme) private var scheme
    @StateVar private var data: FinPage?
    /// No financials: the core's heading and the reason.
    @StateVar private var none: (heading: String, reason: String)?
    /// The cached copy is showing while a fresh one loads (a small spinner by the title).
    @StateVar private var refreshing = false
    /// The kept copy is showing (the core's "stale"): every tab asks for it.
    @StateVar private var cached = false
    @StateVar private var tab = Self.word("tab")

    /// The window's words, its tabs and the one to open on, from the core (fin_view.rs `words`).
    static let words = FinPage(RustCore.call("finWords", ["phone": Platform.phoneIdiom]) ?? [:])
    static func w(_ k: String) -> String { words.string(k) ?? k }
    private static func word(_ k: String) -> String {
        let saved = ProcessInfo.processInfo.environment["CHARTIZER_FIN_TAB"] ?? LocalPrefs.shared.string("fin.tab")
        return RustCore.call("finWords", ["tab": saved])?[k] as? String ?? ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                PanelCloseButton()
                PanelSymbolSwitcher(symbol: symbol) {
                    TickerLogo(symbol: symbol)
                    Text(data?.string("name") ?? SymbolMap.display(symbol)).font(.title3.weight(.semibold)).lineLimit(1)
                    Text(SymbolMap.display(symbol)).foregroundStyle(.secondary)
                }
                if refreshing { ProgressView().controlSize(.small).help(Self.w("refreshing")) }
                Spacer()
            }
            if let data {
                let tabs = Self.words.rows("tabs").compactMap { $0 as? [String] }
                Picker("", selection: $tab) { ForEach(tabs, id: \.[0]) { Text($0[1]).tag($0[0]) } }
                    .onChange(of: tab) { _, t in LocalPrefs.shared.set(t, forKey: "fin.tab") }
                    .pickerStyle(.segmented).labelsHidden()
                    .fixedSize(horizontal: Platform.isMac, vertical: true)
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        switch tab {
                        case "overview": OverviewTab(symbol: symbol, page: data, cached: cached)
                        case "estimates": EstimatesTab(symbol: symbol, cached: cached)
                        case "dividends": DividendsTab(symbol: symbol, cached: cached)
                        case "statements": StatementsTab(symbol: symbol, cached: cached)
                        default:
                            MetricCard(symbol: symbol, tab: "eps", cached: cached)
                            MetricCard(symbol: symbol, tab: "revenue", cached: cached)
                        }
                        if tabs.first(where: { $0[0] == tab })?.last == "source" { FinNote(data.string("source")) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.trailing, 4)
                }
            } else if let none {
                VStack(spacing: 8) {
                    Image(systemName: "chart.bar.doc.horizontal").font(.system(size: 30)).foregroundStyle(.secondary)
                    Text(none.heading).font(.headline)
                    Text(none.reason).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(16)
        // Fixed size: a flexible frame here made the sheet re-layout forever on empty content.
        .sheetSize(width: data == nil ? 520 : 920, height: data == nil ? 260 : 780)
        .task(id: symbol) {
            // The copy kept from the last time shows at once.
            let q = FinQuery(tab: "overview", width: 400, dark: scheme == .dark)
            var old = q
            old.cached = true
            if let c = await old.load(symbol), !c.bool("uncached") { data = c; cached = true; refreshing = true }
            let fresh = await q.load(symbol)
            guard !Task.isCancelled else { return }
            refreshing = false
            if let fresh, fresh.string("none") == nil {
                data = fresh
                cached = fresh.bool("stale")
            } else {
                none = (fresh?.string("heading") ?? "", fresh?.string("none") ?? "")
            }
        }
    }
}

// MARK: - Shared parts

/// A titled rounded card.
private struct FinCard<C: View>: View {
    var title: String?
    @ViewBuilder let content: C

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let title { Text(title).font(.headline) }
            content
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.05)))
    }
}

private struct FinNote: View {
    let text: String?
    init(_ t: String?) { text = t }
    var body: some View { if let text { Text(text).font(.caption).foregroundStyle(.secondary) } }
}

private struct FinEmpty: View {
    let text: String
    var body: some View { Text(text).foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 120) }
}

private struct FinStat: View {
    let s: [Any]
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(s.first as? String ?? "").font(.caption).foregroundStyle(.secondary).lineLimit(1)
            Text(s.last as? String ?? "").font(.system(size: 15, weight: .semibold)).monospacedDigit().lineLimit(1).minimumScaleFactor(0.75)
        }
    }
}

private struct PeriodPicker: View {
    @Binding var annual: Bool
    var body: some View {
        Picker("", selection: $annual) { Text(FinancialsView.w("quarterly")).tag(false); Text(FinancialsView.w("annual")).tag(true) }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
    }
}

/// The core's chart, as wide as it's given; the pointer shades a column and shows its numbers in a bubble. `items`: the
/// columns (a card's groups, the estimates' points), each with its "tip".
private struct FinChart: View {
    let ops: String
    let items: [FinPage]
    let height: Double
    let axisWidth: Double
    @Binding var width: Double
    @Binding var hover: Int?

    var body: some View {
        GeometryReader { geo in
            let plot = max(10, geo.size.width - axisWidth), slot = plot / Double(max(items.count, 1))
            ZStack(alignment: .topLeading) {
                Canvas { ctx, _ in DrawListPainter.paint(ctx, ops: ops) }
                if let h = hover, h < items.count {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(Array(items[h].rows("tip").enumerated()), id: \.offset) { _, l in
                            Text(l.first as? String ?? "").fontWeight(l.last as? String == "title" ? .semibold : .regular).foregroundStyle(tone(l.last as? String))
                        }
                    }
                    .font(.caption.monospacedDigit())
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                    .fixedSize()
                    .offset(x: min(max(0, slot * (Double(h) + 0.5) + 8), max(0, plot - 130)), y: 20)
                    .allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                if case .active(let p) = phase { hover = column(p.x, plot) } else { hover = nil }
            }
            #if os(iOS)
            // A tap or a sideways drag shows a column's numbers; up and down scrolls the page.
            .onTapGesture { hover = column($0.x, plot) }
            .simultaneousGesture(DragGesture(minimumDistance: 10).onChanged { g in
                if abs(g.translation.width) > abs(g.translation.height) { hover = column(g.location.x, plot) }
            })
            #endif
            .onAppear { width = geo.size.width }
            .onChange(of: geo.size.width) { _, w in width = w }
        }
        .frame(height: height)
    }

    private func column(_ x: Double, _ plot: Double) -> Int? {
        x >= 0 && x < plot && !items.isEmpty ? min(items.count - 1, Int(x / plot * Double(items.count))) : nil
    }
}

/// The core's rows under a chart, each value under its column; the row titles in the axis gutter.
private struct FinTable: View {
    let page: FinPage
    let width: Double

    var body: some View {
        let axis = page.double("axisWidth") ?? 0
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(page.list("rows").enumerated()), id: \.offset) { _, r in
                let cells = r.list("cells")
                HStack(spacing: 0) {
                    ForEach(Array(cells.enumerated()), id: \.offset) { _, c in
                        Text(c.string("text") ?? "—").foregroundStyle(tone(c.string("tone")))
                            .lineLimit(1).minimumScaleFactor(0.75).frame(width: max(1, (width - axis) / Double(max(cells.count, 1))))
                    }
                    Text(r.string("title") ?? "").foregroundStyle(.secondary).padding(.leading, 6).lineLimit(1).minimumScaleFactor(0.75)
                    Spacer(minLength: 0)
                }
            }
        }
        .font(.system(size: 11).monospacedDigit())
    }
}

// MARK: - Overview

private struct OverviewTab: View {
    let symbol: String
    let page: FinPage
    let cached: Bool

    var body: some View {
        // Three across on a phone, where four cut "EPS TTM (GAAP)" and the next report's date short.
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .leading), count: Platform.phoneIdiom ? 3 : 4), alignment: .leading, spacing: 12) {
            ForEach(Array(page.rows("stats").enumerated()), id: \.offset) { _, s in FinStat(s: s) }
        }
        // Side by side, or one above the other on a phone.
        let layout = Platform.phoneIdiom ? AnyLayout(VStackLayout(spacing: 16)) : AnyLayout(HStackLayout(alignment: .top, spacing: 16))
        layout {
            ForEach(Array(page.list("charts").enumerated()), id: \.offset) { i, c in OverviewChart(symbol: symbol, index: i, first: c, cached: cached) }
        }
        if let n = (page.v["next"] as? [String: Any]).map(FinPage.init) {
            FinCard(title: n.string("title")) {
                VStack(alignment: .leading, spacing: 4) { ForEach(n.strings("lines"), id: \.self) { Text($0) } }.font(.callout)
            }
        }
    }
}

private struct OverviewChart: View {
    let symbol: String
    let index: Int
    let first: FinPage
    let cached: Bool
    @Environment(\.colorScheme) private var scheme
    @StateVar private var drawn: FinPage?
    @StateVar private var width = 0.0
    @StateVar private var hover: Int?

    var body: some View {
        let q = FinQuery(tab: "overview", chart: index, hover: hover, width: width, dark: scheme == .dark, cached: cached)
        FinCard(title: first.string("title")) {
            if let e = first.string("empty") {
                Text(e).font(.callout).foregroundStyle(.secondary)
            } else {
                FinChart(ops: drawn?.string("ops") ?? "", items: first.list("groups"), height: first.double("height") ?? 0,
                         axisWidth: first.double("axisWidth") ?? 0, width: $width, hover: $hover)
            }
        }
        .task(id: q) {
            guard width > 0, let p = await q.load(symbol), !Task.isCancelled else { return }
            let charts = p.list("charts")
            if index < charts.count { drawn = charts[index] }
        }
    }
}

// MARK: - Metric card: chart, rows and note, with the period window and toggles

private struct MetricCard: View {
    let symbol: String
    let tab: String
    let cached: Bool
    @Environment(\.colorScheme) private var scheme
    @StateVar private var page: FinPage?
    @StateVar private var annual = ProcessInfo.processInfo.environment["CHARTIZER_FIN_ANNUAL"] == "1"
    @StateVar private var basis = 0
    @StateVar private var shift = 0           // periods scrolled back from the latest
    @StateVar private var width = 0.0
    @StateVar private var hover: Int?

    @ViewBuilder private var titleAndBasis: some View {
        Text(page?.string("title") ?? "").font(.headline)
        if let bases = page?.strings("bases"), !bases.isEmpty {
            // The core answers another basis when the chosen one has no reported values (annual adjusted EPS).
            Picker("", selection: Binding(get: { page?.int("basis") ?? basis }, set: { basis = $0; shift = 0 })) {
                ForEach(bases.indices, id: \.self) { Text(bases[$0]).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
        }
    }

    private func arrow(_ key: String, _ icon: String) -> some View {
        Button { if let s = page?.int(key) { shift = s } } label: { Image(systemName: icon) }
            .disabled(page?.int(key) == nil).help(FinancialsView.w(key)).accessibilityLabel(FinancialsView.w(key))
    }

    @ViewBuilder private var periodControls: some View {
        arrow("earlier", "chevron.left")
        arrow("later", "chevron.right")
        PeriodPicker(annual: $annual)
    }

    var body: some View {
        let q = FinQuery(tab: tab, annual: annual, basis: basis, shift: shift, hover: hover, width: width, dark: scheme == .dark, cached: cached)
        FinCard {
            // One row when it fits (Mac, iPad); on a phone the title and basis go above the period controls.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) { titleAndBasis; Spacer(); periodControls }
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 10) { titleAndBasis; Spacer() }
                    HStack(spacing: 10) { Spacer(); periodControls }
                }
            }
            .buttonStyle(.borderless)
            if let e = page?.string("empty") {
                Text(e).font(.callout).foregroundStyle(.secondary)
            } else {
                let legend = page?.rows("legend") ?? []
                if !legend.isEmpty {
                    HStack(spacing: 14) {
                        ForEach(Array(legend.enumerated()), id: \.offset) { _, l in
                            HStack(spacing: 4) {
                                RoundedRectangle(cornerRadius: 2).fill(Color(hex: l.last as? String ?? "")).frame(width: 10, height: 10)
                                Text(l.first as? String ?? "")
                            }
                        }
                    }
                    .font(.caption).foregroundStyle(.secondary)
                }
                FinChart(ops: page?.string("ops") ?? "", items: page?.list("groups") ?? [], height: page?.double("height") ?? 210,
                         axisWidth: page?.double("axisWidth") ?? 58, width: $width, hover: $hover)
                if let page { FinTable(page: page, width: width) }
                FinNote(page?.string("note"))
            }
        }
        .onChange(of: annual) { _, _ in shift = 0 }
        .task(id: q) {
            guard width > 0, let p = await q.load(symbol), !Task.isCancelled else { return }
            page = p
        }
    }
}

// MARK: - Estimates: actual line, then the consensus fan (average, high/low band)

private struct EstimatesTab: View {
    let symbol: String
    let cached: Bool
    @Environment(\.colorScheme) private var scheme
    @StateVar private var page: FinPage?
    @StateVar private var revenue = false
    @StateVar private var annual = ProcessInfo.processInfo.environment["CHARTIZER_FIN_ANNUAL"] == "1"
    @StateVar private var width = 0.0
    @StateVar private var hover: Int?

    var body: some View {
        let q = FinQuery(tab: "estimates", annual: annual, revenue: revenue, hover: hover, width: width, dark: scheme == .dark, cached: cached)
        FinCard {
            HStack {
                Picker("", selection: $revenue) { Text(FinancialsView.w("eps")).tag(false); Text(FinancialsView.w("revenue")).tag(true) }
                    .pickerStyle(.segmented).labelsHidden().fixedSize()
                Spacer()
                PeriodPicker(annual: $annual)
            }
            if let e = page?.string("empty") {
                FinEmpty(text: e)
            } else {
                HStack(spacing: 14) {
                    ForEach(Array((page?.rows("legend") ?? []).enumerated()), id: \.offset) { _, l in
                        HStack(spacing: 4) {
                            Path { p in p.move(to: CGPoint(x: 0, y: 5)); p.addLine(to: CGPoint(x: 14, y: 5)) }
                                .stroke(Color(hex: l[1] as? String ?? ""), style: StrokeStyle(lineWidth: 2, dash: l[2] as? Bool == true ? [3, 2] : []))
                                .frame(width: 14, height: 10)
                            Text(l[0] as? String ?? "")
                        }
                    }
                }
                .font(.caption).foregroundStyle(.secondary)
                FinChart(ops: page?.string("ops") ?? "", items: page?.list("points") ?? [], height: page?.double("height") ?? 260,
                         axisWidth: page?.double("axisWidth") ?? 58, width: $width, hover: $hover)
                if let page { FinTable(page: page, width: width) }
                FinNote(page?.string("footnote"))
            }
        }
        .task(id: q) {
            guard width > 0, let p = await q.load(symbol), !Task.isCancelled else { return }
            page = p
        }
    }
}

// MARK: - Dividends

private struct DividendsTab: View {
    let symbol: String
    let cached: Bool
    @StateVar private var page: FinPage?

    var body: some View {
        Group {
            if let page {
                if let e = page.string("empty") { FinEmpty(text: e) } else { content(page) }
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .task(id: cached) {
            if let p = await FinQuery(tab: "dividends", width: 600, cached: cached).load(symbol), !Task.isCancelled { page = p }
        }
    }

    @ViewBuilder private func content(_ page: FinPage) -> some View {
        let stats = Array(page.rows("stats").enumerated())
        // A row on the Mac; on a phone or iPad a grid by the window's width (five in a row wrapped "Ex-Dividend Date" over three lines).
        if !Platform.isMac {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 108), spacing: 14, alignment: .leading)], alignment: .leading, spacing: 10) {
                ForEach(stats, id: \.offset) { FinStat(s: $1) }
            }
        } else {
            HStack(spacing: 28) { ForEach(stats, id: \.offset) { FinStat(s: $1) } }
        }
        MetricCard(symbol: symbol, tab: "dividends", cached: cached)
        FinCard(title: FinancialsView.w("recent")) {
            Grid(alignment: .leading, horizontalSpacing: 24, verticalSpacing: 4) {
                GridRow {
                    Text(FinancialsView.w("exDate")).foregroundStyle(.secondary)
                    Text(FinancialsView.w("amount")).foregroundStyle(.secondary)
                    Text("")
                }
                ForEach(Array(page.list("recent").enumerated()), id: \.offset) { _, d in
                    GridRow {
                        Text(d.string("date") ?? "")
                        Text(d.string("amount") ?? "").monospacedDigit()
                        if d.bool("special") {
                            Text(FinancialsView.w("special")).font(.caption2.weight(.semibold)).foregroundStyle(Color.mark)
                                .padding(.horizontal, 5).padding(.vertical, 1).background(Capsule().fill(Color.mark.opacity(0.15)))
                        } else { Text("") }
                    }
                }
            }
            .font(.callout)
        }
    }
}

// MARK: - Statements (income statement from SEC filings)

/// The statement on a phone: the titles stay put and the periods scroll sideways, starting at the latest.
private struct PhoneStatement: View {
    let page: FinPage
    private let rowHeight: CGFloat = 26

    var body: some View {
        let rows = page.list("rows")
        HStack(alignment: .top, spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                Color.clear.frame(height: rowHeight)
                Divider()
                ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                    let strong = r.bool("strong")
                    Text(r.string("title") ?? "").fontWeight(strong ? .medium : .regular).foregroundStyle(strong ? .primary : .secondary)
                        .lineLimit(1).frame(height: rowHeight)
                }
            }
            .frame(width: 124, alignment: .leading)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 0) {
                    ForEach(Array(page.strings("columns").enumerated()), id: \.offset) { c, name in
                        VStack(alignment: .trailing, spacing: 0) {
                            Text(name).fontWeight(.semibold).foregroundStyle(.secondary).frame(height: rowHeight)
                            Divider()
                            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                                let cell = r.list("cells")[c]
                                Text(cell.string("text") ?? "—").foregroundStyle(tone(cell.string("tone"))).lineLimit(1).frame(height: rowHeight)
                            }
                        }
                        .frame(width: 66, alignment: .trailing)
                    }
                }
            }
            .defaultScrollAnchor(.trailing)
        }
        .font(.system(size: 12).monospacedDigit())
    }
}

private struct StatementsTab: View {
    let symbol: String
    let cached: Bool
    @StateVar private var page: FinPage?
    @StateVar private var annual = false

    var body: some View {
        let q = FinQuery(tab: "statements", annual: annual, cached: cached)
        FinCard {
            HStack {
                Text(page?.string("title") ?? "").font(.headline)
                Spacer()
                PeriodPicker(annual: $annual)
            }
            if let e = page?.string("empty") {
                FinEmpty(text: e)
            } else if let page {
                if Platform.phoneIdiom { PhoneStatement(page: page) } else {
                Grid(alignment: .trailing, horizontalSpacing: 0, verticalSpacing: 6) {
                    GridRow {
                        Text("").frame(width: 130, alignment: .leading)
                        ForEach(page.strings("columns"), id: \.self) { Text($0).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .trailing) }
                    }
                    .font(.caption.weight(.semibold))
                    Divider().gridCellUnsizedAxes(.horizontal)
                    ForEach(Array(page.list("rows").enumerated()), id: \.offset) { _, r in
                        let strong = r.bool("strong")
                        GridRow {
                            Text(r.string("title") ?? "").fontWeight(strong ? .medium : .regular).foregroundStyle(strong ? .primary : .secondary)
                                .frame(width: 130, alignment: .leading)
                            ForEach(Array(r.list("cells").enumerated()), id: \.offset) { _, c in
                                Text(c.string("text") ?? "—").foregroundStyle(tone(c.string("tone")))
                            }
                        }
                    }
                }
                .font(.system(size: 12).monospacedDigit())
                }
                FinNote(page.string("footnote"))
            }
        }
        .task(id: q) { if let p = await q.load(symbol), !Task.isCancelled { page = p } }
    }
}
