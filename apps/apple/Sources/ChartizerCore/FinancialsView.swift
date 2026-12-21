import SwiftUI

// Financials sheet: Overview · Earnings · Estimates · Dividends · Statements.
// Data: Yahoo quoteSummary (estimates, adjusted EPS, valuation), SEC EDGAR filings (reported history), Yahoo dividends.

private let blue = Color(hex: "#2962FF"), grey = Color(hex: "#B2B5BE"), orange = Color(hex: "#FF9800"),
            green = Color(hex: "#089981"), red = Color(hex: "#F23645")

struct FinancialsView: View {
    let symbol: String
    @Environment(\.dismiss) private var dismiss
    @StateVar private var data: Financials?
    @StateVar private var error: String?
    /// The cached copy is showing while a fresh one loads (a small spinner by the title).
    @StateVar private var refreshing = false
    @StateVar private var tab: Tab = Tab(rawValue: ProcessInfo.processInfo.environment["CHARTIZER_FIN_TAB"] ?? LocalPrefs.shared.string("fin.tab")) ?? .earnings
    @StateVar private var dividends: [ChartEvent] = []
    @StateVar private var splits: [(date: Date, factor: Double, ratio: String)] = []

    enum Tab: String, CaseIterable { case overview = "Overview", earnings = "Earnings", estimates = "Estimates",
                                       dividends = "Dividends", statements = "Statements"
        var phoneTitle: String {
            switch self { case .overview: "Overview"; case .earnings: "EPS"; case .estimates: "Estimates"; case .dividends: "Dividends"; case .statements: "Income" }
        }
    }


    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                PanelCloseButton()
                PanelSymbolSwitcher(symbol: symbol) {
                    TickerLogo(symbol: symbol)
                    Text(data?.name ?? SymbolMap.display(symbol)).font(.title3.weight(.semibold)).lineLimit(1)
                    Text(SymbolMap.display(symbol)).foregroundStyle(.secondary)
                }
                if refreshing { ProgressView().controlSize(.small).help("Refreshing…") }
                Spacer()
            }
            if let data {
                #if os(macOS)
                Picker("", selection: $tab) { ForEach(Tab.allCases, id: \.self) { Text($0.rawValue).tag($0) } }
                    .onChange(of: tab) { _, t in LocalPrefs.shared.set(t.rawValue, forKey: "fin.tab") }
                    .pickerStyle(.segmented).labelsHidden().fixedSize()
                #else
                // All five fit the phone's width with short names (a scrolling strip hid Statements).
                Picker("", selection: $tab) { ForEach(Tab.allCases, id: \.self) { Text($0.phoneTitle).tag($0) } }
                    .onChange(of: tab) { _, t in LocalPrefs.shared.set(t.rawValue, forKey: "fin.tab") }
                    .pickerStyle(.segmented).labelsHidden()
                #endif
                ScrollView {
                    Group {
                        switch tab {
                        case .overview: overview(data)
                        case .earnings: earnings(data)
                        case .estimates: EstimatesTab(f: data)
                        case .dividends: dividendsTab(data)
                        case .statements: StatementsTab(f: data)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.trailing, 4)
                }
            } else if let error {
                VStack(spacing: 8) {
                    Image(systemName: "chart.bar.doc.horizontal").font(.system(size: 30)).foregroundStyle(.secondary)
                    Text("No financials available for \(SymbolMap.display(symbol))").font(.headline)
                    Text(error).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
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
            async let divs = (try? YahooProvider().events(symbol: symbol)) ?? []
            async let sp = (try? YahooProvider().splits(symbol: symbol)) ?? []
            // The copy kept from the last time shows at once; a failed refresh keeps it.
            if let c = await FinancialsProvider.shared.cached(symbol) { data = c; refreshing = true }
            do { data = try await FinancialsProvider.shared.load(symbol) } catch { if !refreshing { self.error = error.localizedDescription } }
            refreshing = false
            dividends = await divs.filter { $0.kind == .dividend && ($0.value ?? 0) > 0 }.sorted { $0.time < $1.time }
            splits = await sp
        }
    }

    // MARK: Overview

    private func overview(_ f: Financials) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            statsGrid(f)
            HStack(alignment: .top, spacing: 16) {
                card("Revenue (quarterly)") {
                    let g = Array(groups(f.quarterly, annual: false) { ($0.revenue, $0.revEst?.avg) }.suffix(8))
                    if g.contains(where: { $0.reported != nil || $0.estimate != nil }) {
                        GroupedBarChart(groups: g, format: compact, compactLabels: true).frame(height: 170)
                    } else { noData("revenue") }
                }
                card("EPS, adjusted (quarterly)") {
                    let g = Array(groups(f.quarterly, annual: false) { ($0.epsActual, $0.epsEst?.avg) }.suffix(8))
                    if g.contains(where: { $0.reported != nil || $0.estimate != nil }) {
                        GroupedBarChart(groups: g, format: eps, compactLabels: true).frame(height: 170)
                    } else { noData("EPS") }
                }
            }
            if let up = f.upcomingQuarter() {
                card("Next report\(f.nextEarnings.map { " · " + $0.formatted(date: .abbreviated, time: .omitted) } ?? "")") {
                    VStack(alignment: .leading, spacing: 4) {
                        if let e = up.epsEst?.avg {
                            Text("EPS consensus \(eps(e))") + Text(rangeText(up.epsEst, eps)).foregroundColor(.secondary)
                        }
                        if let r = up.revEst?.avg {
                            Text("Revenue consensus \(compact(r))") + Text(rangeText(up.revEst, compact)).foregroundColor(.secondary)
                        }
                    }
                    .font(.callout)
                }
            }
            Text(sourceNote(f)).font(.caption).foregroundStyle(.secondary)
        }
    }

    private func statsGrid(_ f: Financials) -> some View {
        let items: [(String, String?)] = [
            ("Market cap", f.marketCap.map(compact)),
            ("P/E (TTM)", f.trailingPE.map { String(format: "%.2f", $0) }),
            ("Forward P/E", f.forwardPE.map { String(format: "%.2f", $0) }),
            ("EPS TTM (GAAP)", f.trailingEPS.map(eps)),
            ("Forward EPS (adj.)", f.forwardEPS.map(eps)),
            ("Next earnings", f.nextEarnings.map { $0.formatted(date: .abbreviated, time: .omitted) + (f.nextEarningsIsEstimate ? " (est.)" : "") }),
            ("Dividend yield", f.dividendYield.flatMap { $0 > 0 ? String(format: "%.2f%%", $0 * 100) : nil }),
        ]
        return LazyVGrid(columns: Array(repeating: GridItem(.flexible(), alignment: .leading), count: 4), alignment: .leading, spacing: 12) {
            ForEach(items, id: \.0) { item in
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.0).font(.caption).foregroundStyle(.secondary)
                    Text(item.1 ?? "—").font(.system(size: 15, weight: .semibold)).monospacedDigit()
                }
            }
        }
    }

    // MARK: Earnings

    private func earnings(_ f: Financials) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            MetricCard(title: "EPS", bases: hasAdjusted(f) ? ["Adjusted", "GAAP"] : ["GAAP"], format: eps) { annual, basis in
                let adjusted = hasAdjusted(f) && basis == 0
                return groups(annual ? f.annual : f.quarterly, annual: annual) {
                    (adjusted ? $0.epsActual : $0.epsGAAP, $0.epsEst?.avg)
                }
            } note: { _, basis in
                hasAdjusted(f) && basis == 0
                    ? "Adjusted (non-GAAP) EPS as reported to analysts; Yahoo's free data has the last 4 quarters. Switch to GAAP for 10 years of filings."
                    : "GAAP diluted EPS from SEC filings. Estimates are analysts' adjusted EPS, so surprises vs GAAP aren't shown."
            } surprise: { _, basis in hasAdjusted(f) && basis == 0 }
            MetricCard(title: "Revenue", bases: [], format: compact) { annual, _ in
                groups(annual ? f.annual : f.quarterly, annual: annual) { ($0.revenue, $0.revEst?.avg) }
            } note: { _, _ in
                f.fromSEC ? "Reported revenue from SEC 10-Q/10-K filings (Q4 = fiscal year minus Q1–Q3). Estimates: Yahoo consensus." : nil
            } surprise: { _, _ in true }
            Text(sourceNote(f)).font(.caption).foregroundStyle(.secondary)
        }
    }

    private func hasAdjusted(_ f: Financials) -> Bool { f.quarterly.contains { $0.epsActual != nil } }

    // MARK: Dividends

    private func dividendsTab(_ f: Financials) -> some View {
        VStack(alignment: .leading, spacing: 18) {
            if dividends.isEmpty && f.dividendRate == nil {
                Text("\(f.name ?? SymbolMap.display(symbol)) doesn't pay a dividend.").foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 120)
            } else {
                let items: [(String, String?)] = [
                    ("Dividend yield", f.dividendYield.map { String(format: "%.2f%%", $0 * 100) }),
                    ("Annual dividend", f.dividendRate.map { String(format: "%.2f", $0) }),
                    ("Payout ratio", f.payoutRatio.map { String(format: "%.0f%%", $0 * 100) }),
                    ("Ex-Dividend Date", f.exDividendDate.map(utcDay)),
                    ("Payment Date", f.dividendPayDate.map(utcDay)),
                ]
                // A row on the Mac and iPad; on a phone a grid (five in a row wrapped "Ex-Dividend Date" over three lines).
                let cell = { (item: (String, String?)) in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.0).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        Text(item.1 ?? "—").font(.system(size: 15, weight: .semibold)).monospacedDigit().lineLimit(1)
                    }
                }
                if Platform.isPhone {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 108), spacing: 14, alignment: .leading)], alignment: .leading, spacing: 10) {
                        ForEach(items, id: \.0) { cell($0) }
                    }
                } else {
                    HStack(spacing: 28) { ForEach(items, id: \.0) { cell($0) } }
                }
                // By quarter (of the ex-date) or by year, the current year marked YTD; the arrows go back in time.
                // Adjusted: per today's share. As paid: the amount per share on the day, before later splits
                // (and spinoffs the data books as splits) are applied.
                let relevant = splits.filter { s in dividends.contains { $0.time < s.date } }
                MetricCard(title: "Dividends per Share", bases: relevant.isEmpty ? [] : ["Adjusted", "As paid"],
                           format: { String(format: "%.2f", $0) },
                           groups: { annual, basis in Self.dividendGroups(basis == 1 ? Self.asPaid(dividends, splits: splits) : dividends, annual: annual) },
                           note: { _, basis in
                               var n = "By ex-dividend date. "
                               if relevant.isEmpty { n += "No splits since the first payment." }
                               else if basis == 1 { n += "As paid: the amount per share at the time, before later splits." }
                               else {
                                   let older = relevant.count - 4
                                   n += "Adjusted to today's shares for " + relevant.suffix(4).map { s in
                                       let kind = s.factor < 1 ? "reverse split" : (s.factor.rounded() == s.factor || (1 / s.factor).rounded() == 1 / s.factor ? "split" : "spinoff or distribution booked as a split")
                                       return "\(s.ratio) \(kind) (\(s.date.formatted(.dateTime.month(.abbreviated).year())))"
                                   }.joined(separator: ", ") + (older > 0 ? ", and \(older) earlier split\(older == 1 ? "" : "s")." : ".")
                               }
                               let sp = Self.specials(dividends)
                               if !sp.isEmpty {
                                   n += " Includes special dividends: " + sp.suffix(3).map { "\(utcDay($0.time)) \(String(format: "%.2f", $0.value ?? 0))" }.joined(separator: ", ") + "."
                               }
                               return n
                           },
                           surprise: { _, _ in false })
                card("Recent dividends") {
                    Grid(alignment: .leading, horizontalSpacing: 24, verticalSpacing: 4) {
                        GridRow { Text("Ex-Date").foregroundStyle(.secondary); Text("Amount").foregroundStyle(.secondary); Text("") }
                        let sp = Set(Self.specials(dividends).map(\.time))
                        ForEach(Array(dividends.suffix(8).reversed().enumerated()), id: \.offset) { _, d in
                            GridRow {
                                Text(utcDay(d.time))
                                Text(String(format: "%.4f", d.value ?? 0)).monospacedDigit()
                                if sp.contains(d.time) {
                                    Text("Special").font(.caption2.weight(.semibold)).foregroundStyle(.orange)
                                        .padding(.horizontal, 5).padding(.vertical, 1).background(Capsule().fill(Color.orange.opacity(0.15)))
                                } else { Text("") }
                            }
                        }
                    }
                    .font(.callout)
                }
            }
        }
    }

    // MARK: helpers

    /// Dividends summed by calendar quarter or year of the ex-date; the current year is labelled YTD (fin_view.rs).
    static func dividendGroups(_ divs: [ChartEvent], annual: Bool, now: Date = Date()) -> [BarGroup] {
        let a: [String: Any] = ["divs": encode(divs), "annual": annual, "t": RustCore.hex(now.timeIntervalSince1970)]
        return BarGroup.list(RustCore.call("finDivGroups", a)?["r"])
    }

    /// Undoes the split adjustment: each payment times the factors of the splits after it.
    static func asPaid(_ divs: [ChartEvent], splits: [(date: Date, factor: Double, ratio: String)]) -> [ChartEvent] {
        let sp = splits.flatMap { (s: (date: Date, factor: Double, ratio: String)) -> [Double] in [s.date.timeIntervalSince1970, s.factor] }
        let paid = RustCore.dec(RustCore.call("finAsPaid", ["divs": encode(divs), "splits": RustCore.enc(sp)])?["r"]) ?? []
        guard paid.count == divs.count else { return divs }
        return zip(divs, paid).map { (d: ChartEvent, v: Double) -> ChartEvent in
            ChartEvent(time: d.time, kind: d.kind, value: v, estimate: d.estimate)
        }
    }

    /// Payments more than twice the median of the eight around them: special dividends.
    static func specials(_ divs: [ChartEvent]) -> [ChartEvent] {
        let idx = (RustCore.call("finSpecials", ["divs": encode(divs)])?["r"] as? [Int]) ?? []
        return idx.filter { $0 >= 0 && $0 < divs.count }.map { divs[$0] }
    }

    private static func encode(_ divs: [ChartEvent]) -> String {
        RustCore.enc(divs.flatMap { (d: ChartEvent) -> [Double] in [d.time.timeIntervalSince1970, d.value ?? 0] })
    }

    private func sourceNote(_ f: Financials) -> String { Self.sourceNote(f) }
    static func sourceNote(_ f: Financials) -> String {
        (RustCore.call("finSourceNote", ["fromSEC": f.fromSEC])?["r"] as? String) ?? ""
    }
    private func noData(_ what: String) -> some View {
        Text("No \(what) data").font(.callout).foregroundStyle(.secondary)
    }
    private func rangeText(_ e: Estimate?, _ fmt: (Double) -> String) -> String {
        guard let e else { return "" }
        var parts: [String] = []
        if let l = e.low, let h = e.high { parts.append("\(fmt(l))–\(fmt(h))") }
        if let n = e.count { parts.append("\(n) analysts") }
        return parts.isEmpty ? "" : "  (" + parts.joined(separator: ", ") + ")"
    }
}

/// A titled rounded card.
func card<C: View>(_ title: String, @ViewBuilder _ content: () -> C) -> some View {
    VStack(alignment: .leading, spacing: 8) {
        Text(title).font(.headline)
        content()
    }
    .padding(12)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.05)))
}

/// Date-only values (ex-dividend, payment dates) arrive as UTC midnight; show that calendar day, not the local one.
func utcDay(_ d: Date) -> String {
    var s = Date.FormatStyle(date: .abbreviated, time: .omitted)
    s.timeZone = TimeZone(identifier: "UTC")!
    return d.formatted(s)
}

func eps(_ v: Double) -> String { String(format: abs(v) < 10 ? "%.2f" : "%.1f", v) }

/// Period label: "Q3 '26" or "FY 2025" ("FY'25" on a phone).
func periodLabel(_ end: Date, annual: Bool, phone: Bool = Platform.phoneIdiom) -> String {
    let a: [String: Any] = ["t": RustCore.hex(end.timeIntervalSince1970), "annual": annual, "phone": phone]
    return (RustCore.call("finPeriodLabel", a)?["r"] as? String) ?? ""
}

/// Bar groups for a list of periods: (reported, estimate) per period, oldest first, forecasts flagged (fin_view.rs).
func groups(_ periods: [FinPeriod], annual: Bool, phone: Bool = Platform.phoneIdiom, _ pick: (FinPeriod) -> (Double?, Double?)) -> [BarGroup] {
    let ps = periods.map { (p: FinPeriod) -> [String: Any] in
        let (r, e) = pick(p)
        return ["end": RustCore.hex(p.end.timeIntervalSince1970), "isEstimate": p.isEstimate,
                "r": r.map(RustCore.hex) ?? NSNull(), "e": e.map(RustCore.hex) ?? NSNull()]
    }
    return BarGroup.list(RustCore.call("finGroups", ["periods": ps, "annual": annual, "phone": phone])?["r"])
}

// MARK: - Metric card: chart + Reported / Estimate / Surprise table, with period window and toggles

struct BarGroup: Identifiable {
    var id: String { label }
    let label: String
    let reported: Double?
    let estimate: Double?
    let forecast: Bool
    /// (reported − estimate) / |estimate| in percent.
    let surprise: Double?

    /// The core's groups (swift_fin.rs: numbers as bit patterns).
    static func list(_ v: Any?) -> [BarGroup] {
        ((v as? [[String: Any]]) ?? []).map { (g: [String: Any]) -> BarGroup in
            BarGroup(label: (g["label"] as? String) ?? "", reported: RustCore.num(g["reported"]), estimate: RustCore.num(g["estimate"]),
                     forecast: (g["forecast"] as? Bool) ?? false, surprise: RustCore.num(g["surprise"]))
        }
    }
}

struct MetricCard: View {
    let title: String
    let bases: [String]
    let format: (Double) -> String
    let groups: (_ annual: Bool, _ basis: Int) -> [BarGroup]
    var note: (_ annual: Bool, _ basis: Int) -> String? = { _, _ in nil }
    var surprise: (_ annual: Bool, _ basis: Int) -> Bool = { _, _ in true }
    @StateVar private var annual = ProcessInfo.processInfo.environment["CHARTIZER_FIN_ANNUAL"] == "1"
    @StateVar private var basis = 0
    @StateVar private var shift = 0           // periods scrolled back from the latest

    @ViewBuilder private var titleAndBasis: some View {
        Text(title).font(.headline)
        if bases.count > 1 {
            Picker("", selection: $basis) { ForEach(bases.indices, id: \.self) { Text(bases[$0]).tag($0) } }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
        }
    }

    @ViewBuilder private func periodControls(s: Int, maxShift: Int, window: Int) -> some View {
        Button { shift = min(maxShift, s + window / 2) } label: { Image(systemName: "chevron.left") }
            .disabled(s >= maxShift).help("Earlier periods")
        Button { shift = max(0, s - window / 2) } label: { Image(systemName: "chevron.right") }
            .disabled(s == 0).help("Later periods")
        Picker("", selection: $annual) { Text("Quarterly").tag(false); Text("Annual").tag(true) }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
    }

    var body: some View {
        let all = groups(annual, basis)
        // A phone fits fewer bars before the period labels overlap.
        let window = Platform.isMac ? (annual ? 7 : 10) : (annual ? 5 : 6)
        let maxShift = max(0, all.count - window)
        let s = min(shift, maxShift)
        let visible = Array(all.dropLast(s).suffix(window))
        VStack(alignment: .leading, spacing: 8) {
            // One row when it fits (Mac, iPad); on a phone the title and basis go above the period controls.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 10) { titleAndBasis; Spacer(); periodControls(s: s, maxShift: maxShift, window: window) }
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 10) { titleAndBasis; Spacer() }
                    HStack(spacing: 10) { Spacer(); periodControls(s: s, maxShift: maxShift, window: window) }
                }
            }
            .buttonStyle(.borderless)
            if visible.isEmpty {
                Text("No \(title.lowercased()) data").font(.callout).foregroundStyle(.secondary)
            } else {
                // Series without estimates (dividends) skip the legend and the Estimate row.
                let hasEst = all.contains { $0.estimate != nil }
                if hasEst { legend }
                GroupedBarChart(groups: visible, format: format, compactLabels: false).frame(height: 210)
                SurpriseTable(groups: visible, format: format, showSurprise: surprise(annual, basis), showEstimate: hasEst)
                    .frame(height: hasEst ? (surprise(annual, basis) ? 60 : 42) : 20)
                if let n = note(annual, basis) { Text(n).font(.caption).foregroundStyle(.secondary) }
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.05)))
        .onChange(of: annual) { _, a in shift = 0; pickBasis(a) }
        .onAppear { pickBasis(annual) }
        .onChange(of: basis) { _, _ in shift = 0 }
    }

    /// e.g. annual adjusted EPS isn't in the free data: fall back to a basis that has reported values.
    private func pickBasis(_ a: Bool) {
        if !groups(a, basis).contains(where: { $0.reported != nil }),
           let b = bases.indices.first(where: { groups(a, $0).contains { $0.reported != nil } }) { basis = b }
    }

    private var legend: some View {
        HStack(spacing: 14) {
            HStack(spacing: 4) { RoundedRectangle(cornerRadius: 2).fill(blue).frame(width: 10, height: 10); Text("Reported") }
            HStack(spacing: 4) { RoundedRectangle(cornerRadius: 2).fill(grey).frame(width: 10, height: 10); Text("Estimate") }
        }
        .font(.caption).foregroundStyle(.secondary)
    }
}

/// Values sit under their bar groups (same slot widths as GroupedBarChart); row titles go in the axis gutter.
struct SurpriseTable: View {
    let groups: [BarGroup]
    let format: (Double) -> String
    var showSurprise = true
    var showEstimate = true

    var body: some View {
        GeometryReader { geo in
            let axisW: CGFloat = 58
            let slot = max(1, (geo.size.width - axisW) / CGFloat(max(groups.count, 1)))
            VStack(alignment: .leading, spacing: 4) {
                row("Reported") { g in Text(g.reported.map(format) ?? "—").foregroundStyle(g.reported == nil ? .secondary : .primary) }
                if showEstimate { row("Estimate") { g in Text(g.estimate.map(format) ?? "—").foregroundStyle(.secondary) } }
                if showSurprise {
                    row("Surprise") { g in
                        if let s = g.surprise { Text(String(format: "%+.1f%%", s)).foregroundStyle(s >= 0 ? green : red) }
                        else { Text("—").foregroundStyle(.secondary) }
                    }
                }
            }
            .font(.system(size: 11).monospacedDigit())
            .frame(width: geo.size.width, alignment: .leading)
            .environment(\.slotWidth, slot)
        }
    }

    private func row<V: View>(_ title: String, @ViewBuilder _ cell: @escaping (BarGroup) -> V) -> some View {
        SlotRow(groups: groups, title: title, cell: cell)
    }
}

private struct SlotWidthKey: EnvironmentKey { static let defaultValue: CGFloat = 60 }
extension EnvironmentValues {
    var slotWidth: CGFloat { get { self[SlotWidthKey.self] } set { self[SlotWidthKey.self] = newValue } }
}

private struct SlotRow<V: View>: View {
    let groups: [BarGroup]
    let title: String
    let cell: (BarGroup) -> V
    @Environment(\.slotWidth) private var slot
    var body: some View {
        HStack(spacing: 0) {
            ForEach(groups) { g in cell(g).lineLimit(1).minimumScaleFactor(0.75).frame(width: slot) }
            Text(title).foregroundStyle(.secondary).padding(.leading, 6).lineLimit(1)
            Spacer(minLength: 0)
        }
    }
}

// MARK: - Grouped bar chart (reported vs estimate), right value axis, hatched forecast zone, hover tooltip

struct GroupedBarChart: View {
    let groups: [BarGroup]
    let format: (Double) -> String
    var compactLabels = false
    @StateVar private var hover: Int?

    var body: some View {
        GeometryReader { geo in
            let axisW: CGFloat = 58, top: CGFloat = 16, bottom: CGFloat = 18
            let plot = CGRect(x: 0, y: top, width: max(10, geo.size.width - axisW), height: max(10, geo.size.height - top - bottom))
            let vals = groups.flatMap { [$0.reported, $0.estimate].compactMap { $0 } }
            // Headroom above the tallest bar for its value label and the FORECAST tag.
            let scale = AxisScale(lo: min(0, (vals.min() ?? 0) * 1.15), hi: max(0, (vals.max() ?? 1) * 1.18), count: 4)
            let n = max(groups.count, 1)
            let slot = plot.width / CGFloat(n)
            ZStack(alignment: .topLeading) {
                Canvas { ctx, _ in
                    func y(_ v: Double) -> CGFloat { plot.maxY - CGFloat((v - scale.lo) / (scale.hi - scale.lo)) * plot.height }
                    if let f = groups.firstIndex(where: \.forecast) {
                        let r = CGRect(x: plot.minX + slot * CGFloat(f), y: 0, width: slot * CGFloat(n - f), height: plot.maxY)
                        ctx.fill(Path(r), with: .color(Color.secondary.opacity(0.05)))
                        var hatch = Path()
                        var x = r.minX - r.height
                        while x < r.maxX { hatch.move(to: CGPoint(x: x, y: r.maxY)); hatch.addLine(to: CGPoint(x: x + r.height, y: r.minY)); x += 7 }
                        var c = ctx
                        c.clip(to: Path(r))
                        c.stroke(hatch, with: .color(Color.secondary.opacity(0.10)), lineWidth: 1)
                        ctx.draw(Text("FORECAST").font(.system(size: 9, weight: .semibold)).foregroundColor(orange.opacity(0.9)),
                                 at: CGPoint(x: r.midX, y: 7))
                    }
                    if let h = hover, h < n {
                        ctx.fill(Path(CGRect(x: plot.minX + slot * CGFloat(h), y: top, width: slot, height: plot.height)),
                                 with: .color(Color.secondary.opacity(0.08)))
                    }
                    for t in scale.ticks {
                        let yy = y(t)
                        var p = Path(); p.move(to: CGPoint(x: plot.minX, y: yy)); p.addLine(to: CGPoint(x: plot.maxX, y: yy))
                        ctx.stroke(p, with: .color(Color.secondary.opacity(t == 0 ? 0.45 : 0.12)), lineWidth: 1)
                        ctx.draw(Text(format(t)).font(.system(size: 10).monospacedDigit()).foregroundColor(.secondary),
                                 at: CGPoint(x: plot.maxX + 6, y: yy), anchor: .leading)
                    }
                    let bw = max(3, min(26, slot * 0.32))
                    for (i, g) in groups.enumerated() {
                        let cx = plot.minX + slot * (CGFloat(i) + 0.5)
                        func bar(_ v: Double, _ x: CGFloat, _ color: Color, dashed: Bool) {
                            let y0 = y(0), y1 = y(v)
                            let r = CGRect(x: x, y: min(y0, y1), width: bw, height: max(1.5, abs(y1 - y0)))
                            let path = Path(roundedRect: r, cornerRadius: 2)
                            if dashed {
                                ctx.fill(path, with: .color(color.opacity(0.18)))
                                ctx.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: 1.2, dash: [3, 2]))
                            } else { ctx.fill(path, with: .color(color)) }
                            if !compactLabels && slot >= 58 {
                                ctx.draw(Text(format(v)).font(.system(size: 9).monospacedDigit()).foregroundColor(.secondary),
                                         at: CGPoint(x: x + bw / 2, y: v >= 0 ? y1 - 7 : y1 + 7))
                            }
                        }
                        let both = g.reported != nil && g.estimate != nil
                        if let r = g.reported { bar(r, both ? cx - bw - 1 : cx - bw / 2, blue, dashed: false) }
                        if let e = g.estimate { bar(e, both ? cx + 1 : cx - bw / 2, g.forecast ? orange : grey, dashed: g.forecast) }
                        ctx.draw(Text(g.label).font(.system(size: 10)).foregroundColor(g.forecast ? orange : .secondary),
                                 at: CGPoint(x: cx, y: plot.maxY + 10))
                    }
                }
                if let h = hover, h < groups.count {
                    let g = groups[h]
                    VStack(alignment: .leading, spacing: 2) {
                        Text(g.label + (g.forecast ? " (forecast)" : "")).font(.caption.weight(.semibold))
                        if let r = g.reported { Text("Reported  \(format(r))") }
                        if let e = g.estimate { Text("Estimate  \(format(e))") }
                        if let s = g.surprise { Text(String(format: "Surprise  %+.1f%%", s)).foregroundStyle(s >= 0 ? green : red) }
                    }
                    .font(.caption.monospacedDigit())
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                    .fixedSize()
                    .offset(x: min(max(0, plot.minX + slot * CGFloat(h) + slot / 2 - 60), plot.maxX - 130), y: top + 4)
                    .allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let p):
                    let i = Int((p.x - plot.minX) / slot)
                    hover = (0..<groups.count).contains(i) && p.x <= plot.maxX ? i : nil
                case .ended: hover = nil
                }
            }
        }
    }
}

/// "Nice" axis: ticks at 1/2/2.5/5 × 10ⁿ covering lo…hi.
struct AxisScale {
    let lo: Double, hi: Double, ticks: [Double]
    init(lo l: Double, hi h: Double, count: Int) {
        let a: [String: Any] = ["lo": RustCore.hex(l), "hi": RustCore.hex(h), "count": count]
        let r = RustCore.call("finAxis", a)
        lo = RustCore.num(r?["lo"]) ?? 0
        hi = RustCore.num(r?["hi"]) ?? 1
        ticks = RustCore.dec(r?["ticks"]) ?? []
    }
}

// MARK: - Estimates: actual line, then the consensus fan (average, high/low band)

struct FanPoint: Identifiable {
    var id: String { label }
    let label: String
    let actual: Double?
    let est: Estimate?
}

struct EstimatesTab: View {
    let f: Financials
    @StateVar private var metric = 0          // 0 EPS, 1 Revenue
    @StateVar private var annual = ProcessInfo.processInfo.environment["CHARTIZER_FIN_ANNUAL"] == "1"

    var body: some View {
        let pts = points()
        let fmt: (Double) -> String = metric == 0 ? eps : compact
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Picker("", selection: $metric) { Text("EPS").tag(0); Text("Revenue").tag(1) }.pickerStyle(.segmented).labelsHidden().fixedSize()
                Spacer()
                Picker("", selection: $annual) { Text("Quarterly").tag(false); Text("Annual").tag(true) }.pickerStyle(.segmented).labelsHidden().fixedSize()
            }
            if pts.allSatisfy({ $0.actual == nil && $0.est?.avg == nil }) {
                Text("No estimates available").foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 120)
            } else {
                HStack(spacing: 14) {
                    legendSwatch(blue, "Actual"); legendSwatch(orange, "Average estimate", dashed: true)
                    legendSwatch(green, "High"); legendSwatch(red, "Low")
                }
                .font(.caption).foregroundStyle(.secondary)
                FanChart(points: pts, format: fmt).frame(height: 260)
                // Same slot widths as the chart above, so each column sits under its point.
                GeometryReader { geo in
                    let slot = max(1, (geo.size.width - 58) / CGFloat(max(pts.count, 1)))
                    VStack(alignment: .leading, spacing: 4) {
                        slotRow(pts, slot, "Actual") { $0.actual.map(fmt) }
                        slotRow(pts, slot, "Average") { $0.est?.avg.map(fmt) }
                        slotRow(pts, slot, "High") { $0.est?.high.map(fmt) }
                        slotRow(pts, slot, "Low") { $0.est?.low.map(fmt) }
                        slotRow(pts, slot, "# est.") { $0.est?.count.map(String.init) }
                    }
                    .font(.system(size: 11).monospacedDigit())
                }
                .frame(height: 96)
                Text(footnote).font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.05)))
    }

    private var footnote: String { Self.footnote(f, revenue: metric == 1, annual: annual) }

    private func points() -> [FanPoint] { Self.points(f, revenue: metric == 1, annual: annual) }

    private static func fan(_ f: Financials, revenue: Bool, annual: Bool, phone: Bool) -> [String: Any]? {
        RustCore.call("finFan", ["fin": RustFinancials.json(f), "revenue": revenue, "annual": annual, "phone": phone])
    }

    /// Every period with a published consensus, nothing extrapolated: the sources and the horizon they reach.
    static func footnote(_ f: Financials, revenue: Bool, annual: Bool) -> String {
        (fan(f, revenue: revenue, annual: annual, phone: false)?["footnote"] as? String) ?? ""
    }

    /// The last reported values (6 quarters or 4 years), then every forecast period with a consensus (fin_view.rs).
    static func points(_ f: Financials, revenue: Bool, annual: Bool, phone: Bool = Platform.phoneIdiom) -> [FanPoint] {
        let pts = (fan(f, revenue: revenue, annual: annual, phone: phone)?["points"] as? [[String: Any]]) ?? []
        return pts.map { (p: [String: Any]) -> FanPoint in
            var est: Estimate?
            if let e = p["est"] as? [String: Any] {
                est = Estimate(avg: RustCore.num(e["avg"]), high: RustCore.num(e["high"]), low: RustCore.num(e["low"]),
                               count: (e["count"] as? NSNumber)?.intValue)
            }
            return FanPoint(label: (p["label"] as? String) ?? "", actual: RustCore.num(p["actual"]), est: est)
        }
    }

    private func slotRow(_ pts: [FanPoint], _ slot: CGFloat, _ t: String, _ v: @escaping (FanPoint) -> String?) -> some View {
        HStack(spacing: 0) {
            ForEach(pts) { p in
                Text(v(p) ?? "—").foregroundStyle(v(p) == nil ? .secondary : .primary)
                    .lineLimit(1).minimumScaleFactor(0.75).frame(width: slot)
            }
            Text(t).foregroundStyle(.secondary).padding(.leading, 6).lineLimit(1)
            Spacer(minLength: 0)
        }
    }

    private func legendSwatch(_ c: Color, _ t: String, dashed: Bool = false) -> some View {
        HStack(spacing: 4) {
            Path { p in p.move(to: CGPoint(x: 0, y: 5)); p.addLine(to: CGPoint(x: 14, y: 5)) }
                .stroke(c, style: StrokeStyle(lineWidth: 2, dash: dashed ? [3, 2] : []))
                .frame(width: 14, height: 10)
            Text(t)
        }
    }
}

struct FanChart: View {
    let points: [FanPoint]
    let format: (Double) -> String
    @StateVar private var hover: Int?

    var body: some View {
        GeometryReader { geo in
            let axisW: CGFloat = 58, top: CGFloat = 12, bottom: CGFloat = 18
            let plot = CGRect(x: 0, y: top, width: max(10, geo.size.width - axisW), height: max(10, geo.size.height - top - bottom))
            let vals = points.flatMap { [$0.actual, $0.est?.avg, $0.est?.high, $0.est?.low].compactMap { $0 } }
            let pad = ((vals.max() ?? 1) - (vals.min() ?? 0)) * 0.1
            let scale = AxisScale(lo: (vals.min() ?? 0) - pad, hi: (vals.max() ?? 1) + pad, count: 4)
            let n = max(points.count, 1)
            let slot = plot.width / CGFloat(n)
            ZStack(alignment: .topLeading) {
                Canvas { ctx, _ in
                    func y(_ v: Double) -> CGFloat { plot.maxY - CGFloat((v - scale.lo) / (scale.hi - scale.lo)) * plot.height }
                    func x(_ i: Int) -> CGFloat { plot.minX + slot * (CGFloat(i) + 0.5) }
                    for t in scale.ticks {
                        let yy = y(t)
                        var p = Path(); p.move(to: CGPoint(x: plot.minX, y: yy)); p.addLine(to: CGPoint(x: plot.maxX, y: yy))
                        ctx.stroke(p, with: .color(Color.secondary.opacity(0.12)), lineWidth: 1)
                        ctx.draw(Text(format(t)).font(.system(size: 10).monospacedDigit()).foregroundColor(.secondary),
                                 at: CGPoint(x: plot.maxX + 6, y: yy), anchor: .leading)
                    }
                    let lastActual = points.lastIndex { $0.actual != nil }
                    if let f = points.firstIndex(where: { $0.actual == nil }) {
                        let r = CGRect(x: plot.minX + slot * CGFloat(f), y: top, width: slot * CGFloat(n - f), height: plot.height)
                        ctx.fill(Path(r), with: .color(Color.secondary.opacity(0.05)))
                    }
                    // Fan: starts at the last actual value, opens to the high/low of each forecast period.
                    let fc = points.indices.filter { points[$0].est?.avg != nil && points[$0].actual == nil }
                    if !fc.isEmpty {
                        var hiPts: [CGPoint] = [], loPts: [CGPoint] = [], avgPts: [CGPoint] = []
                        if let a = lastActual, let v = points[a].actual {
                            let p = CGPoint(x: x(a), y: y(v)); hiPts.append(p); loPts.append(p); avgPts.append(p)
                        }
                        for i in fc {
                            let e = points[i].est!
                            hiPts.append(CGPoint(x: x(i), y: y(e.high ?? e.avg!)))
                            loPts.append(CGPoint(x: x(i), y: y(e.low ?? e.avg!)))
                            avgPts.append(CGPoint(x: x(i), y: y(e.avg!)))
                        }
                        var band = Path()
                        band.addLines(hiPts); band.addLines(loPts.reversed()); band.closeSubpath()
                        ctx.fill(band, with: .color(orange.opacity(0.10)))
                        var hp = Path(); hp.addLines(hiPts)
                        var lp = Path(); lp.addLines(loPts)
                        var ap = Path(); ap.addLines(avgPts)
                        ctx.stroke(hp, with: .color(green.opacity(0.8)), style: StrokeStyle(lineWidth: 1.2, dash: [2, 2]))
                        ctx.stroke(lp, with: .color(red.opacity(0.8)), style: StrokeStyle(lineWidth: 1.2, dash: [2, 2]))
                        ctx.stroke(ap, with: .color(orange), style: StrokeStyle(lineWidth: 2, dash: [5, 3]))
                        for i in fc { let e = points[i].est!; ctx.fill(Path(ellipseIn: CGRect(x: x(i) - 3.5, y: y(e.avg!) - 3.5, width: 7, height: 7)), with: .color(orange)) }
                    }
                    let act = points.indices.filter { points[$0].actual != nil }
                    if !act.isEmpty {
                        var line = Path()
                        line.addLines(act.map { CGPoint(x: x($0), y: y(points[$0].actual!)) })
                        ctx.stroke(line, with: .color(blue), lineWidth: 2)
                        for i in act { ctx.fill(Path(ellipseIn: CGRect(x: x(i) - 3.5, y: y(points[i].actual!) - 3.5, width: 7, height: 7)), with: .color(blue)) }
                    }
                    if let h = hover, h < n {
                        var p = Path(); p.move(to: CGPoint(x: x(h), y: top)); p.addLine(to: CGPoint(x: x(h), y: plot.maxY))
                        ctx.stroke(p, with: .color(Color.secondary.opacity(0.4)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                    }
                    for (i, pt) in points.enumerated() {
                        ctx.draw(Text(pt.label).font(.system(size: 10)).foregroundColor(pt.actual == nil ? orange : .secondary),
                                 at: CGPoint(x: x(i), y: plot.maxY + 10))
                    }
                }
                if let h = hover, h < points.count {
                    let p = points[h]
                    VStack(alignment: .leading, spacing: 2) {
                        Text(p.label).font(.caption.weight(.semibold))
                        if let a = p.actual { Text("Actual  \(format(a))") }
                        if let e = p.est {
                            if let v = e.avg { Text("Average  \(format(v))") }
                            if let v = e.high { Text("High  \(format(v))").foregroundStyle(green) }
                            if let v = e.low { Text("Low  \(format(v))").foregroundStyle(red) }
                            if let c = e.count { Text("\(c) analysts").foregroundStyle(.secondary) }
                        }
                    }
                    .font(.caption.monospacedDigit())
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                    .fixedSize()
                    .offset(x: min(max(0, plot.minX + slot * (CGFloat(h) + 0.5) + 8), plot.maxX - 130), y: top + 4)
                    .allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let p):
                    let i = Int((p.x - plot.minX) / slot)
                    hover = (0..<points.count).contains(i) && p.x <= plot.maxX ? i : nil
                case .ended: hover = nil
                }
            }
        }
    }
}

// MARK: - Statements (income statement from SEC filings)

struct StatementsTab: View {
    let f: Financials
    @StateVar private var annual = false

    var body: some View {
        let prefix = annual ? "annual" : "quarterly"
        func series(_ k: String) -> [String: Double] {
            Dictionary((f.statements[prefix + k] ?? []).map { (FinancialsProvider.key($0.date), $0.value) }) { a, _ in a }
        }
        let rev = series("TotalRevenue"), gp = series("GrossProfit"), op = series("OperatingIncome"),
            ni = series("NetIncome"), ep = series("DilutedEPS")
        let dates = Dictionary((f.statements[prefix + "TotalRevenue"] ?? f.statements[prefix + "NetIncome"] ?? []).map {
            (FinancialsProvider.key($0.date), $0.date) }) { a, _ in a }
        let keys = Array(dates.keys.sorted().suffix(annual ? 8 : 10))
        func margin(_ m: [String: Double], _ k: String) -> String? {
            guard let a = m[k], let r = rev[k], r != 0 else { return nil }
            return String(format: "%.1f%%", a / r * 100)
        }
        let rows: [(String, (String) -> String?, Bool)] = [
            ("Revenue", { rev[$0].map(compact) }, true),
            ("Gross profit", { gp[$0].map(compact) }, true),
            ("Gross margin", { margin(gp, $0) }, false),
            ("Operating income", { op[$0].map(compact) }, true),
            ("Operating margin", { margin(op, $0) }, false),
            ("Net income", { ni[$0].map(compact) }, true),
            ("Net margin", { margin(ni, $0) }, false),
            ("EPS diluted (GAAP)", { ep[$0].map(eps) }, true),
        ]
        return VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Income Statement").font(.headline)
                Spacer()
                Picker("", selection: $annual) { Text("Quarterly").tag(false); Text("Annual").tag(true) }.pickerStyle(.segmented).labelsHidden().fixedSize()
            }
            if keys.isEmpty {
                Text("No statement data (SEC filings are only available for US-listed filers).")
                    .foregroundStyle(.secondary).frame(maxWidth: .infinity, minHeight: 120)
            } else {
                Grid(alignment: .trailing, horizontalSpacing: 0, verticalSpacing: 6) {
                    GridRow {
                        Text("").frame(width: 130, alignment: .leading)
                        ForEach(keys, id: \.self) { k in
                            Text(periodLabel(dates[k]!, annual: annual)).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .trailing)
                        }
                    }
                    .font(.caption.weight(.semibold))
                    Divider().gridCellUnsizedAxes(.horizontal)
                    ForEach(rows, id: \.0) { r in
                        GridRow {
                            Text(r.0).fontWeight(r.2 ? .medium : .regular).foregroundStyle(r.2 ? .primary : .secondary)
                                .frame(width: 130, alignment: .leading)
                            ForEach(keys, id: \.self) { k in
                                let v = r.1(k)
                                Text(v ?? "—").foregroundStyle(v == nil ? Color.secondary
                                    : v!.hasPrefix("-") ? red : (r.2 ? Color.primary : Color.secondary))
                            }
                        }
                    }
                }
                .font(.system(size: 12).monospacedDigit())
                Text("Source: SEC EDGAR 10-Q / 10-K filings (XBRL). Q4 values are the fiscal year minus Q1–Q3.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.secondary.opacity(0.05)))
    }
}
