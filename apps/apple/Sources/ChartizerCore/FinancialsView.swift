import SwiftUI

// Financials sheet: Overview · Earnings · Estimates · Dividends · Statements. The core has the data, the words, what is
// picked and the charts (fin_desk.rs, the "finView" and "finCard" calls every app makes); this file lays it out.

private func tone(_ t: String) -> Color {
    switch t {
    case "up": Color.up
    case "down": Color.down
    case "secondary": .secondary
    default: .primary
    }
}

struct FinancialsView: View {
    let symbol: String
    @Environment(Store.self) private var store

    private func ask(_ more: [String: Any] = [:]) -> [String: Any] {
        RustCore.answer("finView", more.merging(["symbol": symbol, "phone": Platform.isPhone]) { a, _ in a })
    }

    var body: some View {
        let _ = (Core.shared.turn("financials"), Core.shared.turn("prefs"))
        let page = ask(), none = page["error"] as? String, shown = none == nil && !page.on("loading")
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                PanelCloseButton()
                PanelSymbolSwitcher(symbol: symbol) {
                    TickerLogo(symbol: symbol)
                    Text(page.name).font(.title3.weight(.semibold)).lineLimit(1)
                    Text(SymbolMap.display(symbol)).foregroundStyle(.secondary)
                }
                if page.on("refreshing") { ProgressView().controlSize(.small).help(W("fin.refreshing")) }
                Spacer()
            }
            if shown {
                // (The core remembers the tab.)
                Picker("", selection: Binding(get: { page.text("tab") }, set: { _ = ask(["tab": $0]); Core.shared.turned("prefs") })) {
                    ForEach(page.pairs("tabs"), id: \.0) { Text($0.1).tag($0.0) }
                }
                .pickerStyle(.segmented).labelsHidden()
                .fixedSize(horizontal: Platform.isMac, vertical: true)
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) { content(page) }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.trailing, 4)
                }
            } else if let none {
                VStack(spacing: 8) {
                    Image(systemName: "chart.bar.doc.horizontal").font(.system(size: 30)).foregroundStyle(.secondary)
                    Text(page.text("heading")).font(.headline)
                    Text(none).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(16)
        // Fixed size: a flexible frame here made the sheet re-layout forever on empty content.
        .sheetSize(width: shown ? 920 : 520, height: shown ? 780 : 260)
        .onDisappear { store.here("finClose") }
    }

    @ViewBuilder private func content(_ page: [String: Any]) -> some View {
        if page.on("waiting") { ProgressView().frame(maxWidth: .infinity, minHeight: 120) }
        if let e = page["empty"] as? String { FinEmpty(text: e) }
        let stats = page.rows("stats"), cards = page.texts("cards")
        if !stats.isEmpty { FinStats(stats: stats) }
        // The overview's two side by side, or one above the other on a phone.
        let pair = page.text("tab") == "overview" && !Platform.isPhone
        let layout = pair ? AnyLayout(HStackLayout(alignment: .top, spacing: 16)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 18))
        layout { ForEach(cards, id: \.self) { FinCard(symbol: symbol, id: $0) } }
        if let n = page["next"] as? [String: Any] {
            FinBox(title: n.title) {
                VStack(alignment: .leading, spacing: 4) { ForEach(n.texts("lines"), id: \.self) { Text($0) } }.font(.callout)
            }
        }
        if let r = page["recent"] as? [String: Any] { FinBox(title: r.title) { RecentDividends(columns: r.texts("columns"), rows: r.rows("rows")) } }
        FinNote(text: page.text("source"))
    }
}

// MARK: - Shared parts

/// A titled rounded card.
private struct FinBox<C: View>: View {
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
    let text: String
    var body: some View { if !text.isEmpty { Text(text).font(.caption).foregroundStyle(.secondary) } }
}

private struct FinEmpty: View {
    let text: String
    var body: some View { Text(text).foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 120) }
}

/// [title, value] pairs: four across on the Mac (a short list in one row), as many as fit well elsewhere.
private struct FinStats: View {
    let stats: [[Any]]
    var body: some View {
        let columns = Platform.isMac ? Array(repeating: GridItem(.flexible(), alignment: .leading), count: stats.count > 5 ? 4 : stats.count)
            : Platform.isPhone && stats.count > 5 ? Array(repeating: GridItem(.flexible(), alignment: .leading), count: 3)
            : [GridItem(.adaptive(minimum: 108), spacing: 14, alignment: .leading)]
        LazyVGrid(columns: columns, alignment: .leading, spacing: 12) {
            ForEach(stats.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 2) {
                    Text(stats[i].said(0)).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    Text(stats[i].said(1)).font(.system(size: 15, weight: .semibold)).monospacedDigit().lineLimit(1).minimumScaleFactor(0.75)
                }
            }
        }
    }
}

private struct RecentDividends: View {
    let columns: [String], rows: [[Any]]
    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 24, verticalSpacing: 4) {
            GridRow { ForEach(columns, id: \.self) { Text($0).foregroundStyle(.secondary) } }
            ForEach(rows.indices, id: \.self) { i in
                GridRow {
                    Text(rows[i].said(0))
                    Text(rows[i].said(1)).monospacedDigit()
                    if let mark = rows[i][safe: 2] as? String {
                        Text(mark).font(.caption2.weight(.semibold)).foregroundStyle(Color.mark)
                            .padding(.horizontal, 5).padding(.vertical, 1).background(Capsule().fill(Color.mark.opacity(0.15)))
                    }
                }
            }
        }
        .font(.callout)
    }
}

// MARK: - A card: chart, rows and note, with what can be picked on it

private struct FinCard: View {
    let symbol: String, id: String
    @Environment(Store.self) private var store
    @StateVar private var width = 400.0
    /// Moves when something was picked: the core keeps what.
    @StateVar private var turn = 0

    @discardableResult private func ask(_ more: [String: Any] = [:]) -> [String: Any] {
        store.here("finCard", more.merging(["symbol": symbol, "card": id, "w": width, "phone": Platform.isPhone]) { a, _ in a })
    }
    private func pick(_ what: [String: Any]) { ask(what); turn += 1 }

    var body: some View {
        let _ = (turn, Core.shared.turn("financials"))
        let card = ask()
        FinBox {
            header(card)
            if let e = card["empty"] as? String {
                Text(e).font(.callout).foregroundStyle(.secondary)
            } else if card["columns"] != nil {
                Statement(card: card)
            } else {
                legend(card.rows("legend"))
                chart(card)
                table(card)
            }
            FinNote(text: card.text("note"))
        }
    }

    // One row when it fits (Mac, iPad); on a phone the title and choice go above the period controls.
    private func header(_ card: [String: Any]) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) { titleAndChoice(card); Spacer(); periods(card) }
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 10) { titleAndChoice(card); Spacer() }
                HStack(spacing: 10) { Spacer(); periods(card) }
            }
        }
        .buttonStyle(.borderless)
    }

    @ViewBuilder private func titleAndChoice(_ card: [String: Any]) -> some View {
        Text(card.title).font(.headline)
        choice(card["choice"], "choice")
    }

    @ViewBuilder private func periods(_ card: [String: Any]) -> some View {
        if let s = card["steps"] as? [String: Any] {
            step("earlier", W("fin.earlier"), "chevron.left", s)
            step("later", W("fin.later"), "chevron.right", s)
        }
        choice(card["periods"], "period")
    }

    private func step(_ way: String, _ title: String, _ icon: String, _ steps: [String: Any]) -> some View {
        Button { pick(["step": way]) } label: { Image(systemName: icon) }
            .disabled(!steps.on(way)).help(title).accessibilityLabel(title)
    }

    @ViewBuilder private func choice(_ c: Any?, _ op: String) -> some View {
        if let c = c as? [String: Any] {
            let names = c.texts("names")
            Picker("", selection: Binding(get: { c.int("picked") }, set: { pick([op: $0]) })) {
                ForEach(names.indices, id: \.self) { Text(names[$0]).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
        }
    }

    @ViewBuilder private func legend(_ lines: [[Any]]) -> some View {
        if !lines.isEmpty {
            HStack(spacing: 14) {
                ForEach(lines.indices, id: \.self) { i in
                    let color = lines[i].color(1) ?? .secondary
                    HStack(spacing: 4) {
                        if lines[i].said(2) == "square" {
                            RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 10, height: 10)
                        } else {
                            Path { p in p.move(to: CGPoint(x: 0, y: 5)); p.addLine(to: CGPoint(x: 14, y: 5)) }
                                .stroke(color, style: StrokeStyle(lineWidth: 2, dash: lines[i].said(2) == "dashed" ? [3, 2] : []))
                                .frame(width: 14, height: 10)
                        }
                        Text(lines[i].said(0))
                    }
                }
            }
            .font(.caption).foregroundStyle(.secondary)
        }
    }

    /// The core's chart, as wide as it's given; the column under the pointer shows its numbers in a bubble.
    private func chart(_ card: [String: Any]) -> some View {
        ZStack(alignment: .topLeading) {
            Canvas { ctx, _ in DrawListPainter.paint(ctx, ops: card.text("ops")) }
            let tip = card.rows("tip")
            if !tip.isEmpty {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(tip.indices, id: \.self) { i in
                        Text(tip[i].said(0)).fontWeight(tip[i].said(1) == "title" ? .semibold : .regular).foregroundStyle(tone(tip[i].said(1)))
                    }
                }
                .font(.caption.monospacedDigit())
                .padding(6)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                .fixedSize()
                .offset(x: card.number("tipX"), y: 20)
                .allowsHitTesting(false)
            }
        }
        .contentShape(Rectangle())
        .onContinuousHover { phase in
            if case .active(let p) = phase { pick(["x": p.x]) } else { pick(["x": NSNull()]) }
        }
        #if os(iOS)
        // A tap or a sideways drag shows a column's numbers; up and down scrolls the page.
        .onTapGesture { pick(["x": $0.x]) }
        .simultaneousGesture(DragGesture(minimumDistance: 10).onChanged { g in
            if abs(g.translation.width) > abs(g.translation.height) { pick(["x": g.location.x]) }
        })
        #endif
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .frame(height: card.number("height"))
    }

    /// The core's rows under a chart, each value under its column; the row titles in the axis gutter.
    private func table(_ card: [String: Any]) -> some View {
        let rows = card.list("rows"), plot = max(1, width - card.number("axisWidth"))
        return VStack(alignment: .leading, spacing: 4) {
            ForEach(rows.indices, id: \.self) { i in
                let cells = rows[i].list("cells")
                HStack(spacing: 0) {
                    ForEach(cells.indices, id: \.self) { k in
                        FinCell(cell: cells[k]).minimumScaleFactor(0.75).frame(width: plot / Double(cells.count))
                    }
                    Text(rows[i].title).foregroundStyle(.secondary).padding(.leading, 6).lineLimit(1).minimumScaleFactor(0.75)
                    Spacer(minLength: 0)
                }
            }
        }
        .font(.system(size: 11).monospacedDigit())
    }
}

private struct FinCell: View {
    let cell: [String: Any]
    var body: some View { Text(cell.text("text")).foregroundStyle(tone(cell.text("tone"))).lineLimit(1) }
}

// MARK: - Statements (income statement from SEC filings)

private struct Statement: View {
    let card: [String: Any]
    private let rowHeight: CGFloat = 26

    private func title(_ r: [String: Any]) -> some View {
        Text(r.title).fontWeight(r.on("strong") ? .medium : .regular).foregroundStyle(r.on("strong") ? .primary : .secondary).lineLimit(1)
    }

    var body: some View {
        Group { if Platform.isPhone { scrolling } else { table } }.font(.system(size: 12).monospacedDigit())
    }

    private var table: some View {
        let rows = card.list("rows")
        return Grid(alignment: .trailing, horizontalSpacing: 0, verticalSpacing: 6) {
            GridRow {
                Text("").frame(width: 130, alignment: .leading)
                ForEach(card.texts("columns"), id: \.self) { Text($0).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .trailing) }
            }
            .font(.caption.weight(.semibold))
            Divider().gridCellUnsizedAxes(.horizontal)
            ForEach(rows.indices, id: \.self) { i in
                let cells = rows[i].list("cells")
                GridRow {
                    title(rows[i]).frame(width: 130, alignment: .leading)
                    ForEach(cells.indices, id: \.self) { FinCell(cell: cells[$0]) }
                }
            }
        }
    }

    /// On a phone the titles stay put and the periods scroll sideways, starting at the latest.
    private var scrolling: some View {
        let rows = card.list("rows"), columns = card.texts("columns")
        return HStack(alignment: .top, spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                Color.clear.frame(height: rowHeight)
                Divider()
                ForEach(rows.indices, id: \.self) { title(rows[$0]).frame(height: rowHeight) }
            }
            .frame(width: 124, alignment: .leading)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 0) {
                    ForEach(columns.indices, id: \.self) { c in
                        VStack(alignment: .trailing, spacing: 0) {
                            Text(columns[c]).fontWeight(.semibold).foregroundStyle(.secondary).frame(height: rowHeight)
                            Divider()
                            ForEach(rows.indices, id: \.self) { i in FinCell(cell: rows[i].list("cells")[safe: c] ?? [:]).frame(height: rowHeight) }
                        }
                        .frame(width: 66, alignment: .trailing)
                    }
                }
            }
            .defaultScrollAnchor(.trailing)
        }
    }
}
