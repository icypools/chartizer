import SwiftUI

// The Options window: the chain (calls | strike | puts) and the strategy builder with its payoff chart. Click a bid to
// sell, an ask to buy. All of it is drawn from the core's answers (`OptionsDesk`).

struct OptionsView: View {
    @Environment(Store.self) private var store
    @Environment(\.colorScheme) private var scheme
    let symbol: String
    @StateVar private var dragWidth: Double?
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// Debug: CHARTIZER_OPTIONS_PAGE=strategy opens the phone's strategy page.
    @StateVar private var page = ProcessInfo.processInfo.environment["CHARTIZER_OPTIONS_PAGE"] == "strategy" ? 1 : 0
    #endif

    var body: some View {
        let o = store.options
        VStack(spacing: 0) {
            header(o)
            Divider()
            #if os(iOS)
            // Side by side only when both fit (iPad landscape, ~1000 pt); otherwise the chain and the strategy
            // as two pages (phone, iPad portrait, split view).
            GeometryReader { g in
                if sizeClass == .compact || g.size.width < 1000 {
                    VStack(spacing: 0) {
                        Picker("", selection: $page) {
                            Text(OptionWords.w("chain")).tag(0)
                            Text(o.page.string("strategyTab") ?? "").tag(1)
                        }
                        .pickerStyle(.segmented).padding(.horizontal, 12).padding(.vertical, 6)
                        if page == 0 { OptionChainView(o: o) } else { StrategyBuilderView(o: o) }
                    }
                } else {
                    HStack(spacing: 0) {
                        OptionChainView(o: o).frame(maxWidth: .infinity)
                        Divider()
                        StrategyBuilderView(o: o).frame(width: 400)
                    }
                }
            }
            #else
            HStack(spacing: 0) {
                OptionChainView(o: o).frame(minWidth: 420, maxWidth: .infinity)
                StrategyDivider(width: Binding(get: { dragWidth ?? o.strategyWidth }, set: { dragWidth = $0 }), limits: o.page.dict("settings"),
                                onEnd: { if let w = dragWidth { LocalPrefs.shared.set(w, forKey: "options.strategyWidth"); o.strategyWidth = w; dragWidth = nil } })
                StrategyBuilderView(o: o).frame(width: dragWidth ?? o.strategyWidth)
            }
            #endif
        }
        #if os(macOS)
        .frame(minWidth: 1100, idealWidth: 1340, maxWidth: .infinity, minHeight: 720, idealHeight: 820, maxHeight: .infinity)
        #endif
        .onChange(of: symbol, initial: true) { _, s in o.open(s) }
        .onChange(of: scheme, initial: true) { _, s in o.act("", ["dark": s == .dark]) }
        .onDisappear { o.close() }
    }

    private func header(_ o: OptionsDesk) -> some View {
        HStack(spacing: 12) {
            PanelCloseButton()
            PanelSymbolSwitcher(symbol: symbol) {
                TickerLogo(symbol: symbol)
                Text(o.page.string("title") ?? "").font(.title3.weight(.semibold)).lineLimit(1)
            }
            Text(o.page.string("subtitle") ?? "").font(.callout.monospacedDigit()).foregroundStyle(.secondary).lineLimit(1).minimumScaleFactor(0.7)
            if o.page.bool("load") { ProgressView().controlSize(.small) }
            Spacer()
            Button { o.act("reload") } label: { Image(systemName: "arrow.clockwise") }
                .buttonStyle(.borderless).help(OptionWords.w("reload")).accessibilityLabel(OptionWords.w("reload"))
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
    }
}

// MARK: - Chain

private struct OptionChainView: View {
    let o: OptionsDesk
    @StateVar private var showColumns = false

    var body: some View {
        VStack(spacing: 0) {
            expiries
            Divider()
            if let c = o.chain {
                table(c)
            } else {
                VStack(spacing: 8) {
                    if o.page.bool("load") { ProgressView() }
                    if let e = o.page.string("note") { Text(e).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 420) }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    /// The expiries and the chain's switches: one row, or on a phone two (the dates need the width).
    @ViewBuilder private var expiries: some View {
        if Platform.isPhone {
            VStack(spacing: 0) {
                expiryStrip
                HStack(spacing: 8) { chainSwitches; Spacer(minLength: 0) }.padding(.bottom, 6)
            }
            .padding(.horizontal, 10)
        } else {
            HStack(spacing: 8) {
                expiryStrip
                Divider().frame(height: 22)
                chainSwitches
            }
            .padding(.horizontal, 10)
        }
    }

    private var expiryStrip: some View {
        let list = o.chain?.list("expiries") ?? []
        return ScrollViewReader { strip in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(list, id: \.time) { e in
                        // A year marker where the year changes along the strip.
                        if let year = e.string("newYear") {
                            VStack(spacing: 1) {
                                Rectangle().fill(Color.secondary.opacity(0.35)).frame(width: 1, height: 12)
                                Text(year).font(.system(size: 9, weight: .semibold)).foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 3)
                        }
                        let sel = e.bool("selected")
                        Button { o.act("expiry", ["t": e.time]) } label: {
                            VStack(spacing: 0) {
                                Text(e.string("label") ?? "").font(.system(size: 11, weight: sel ? .semibold : .regular))
                                Text(e.string("dteText") ?? "").font(.system(size: 9)).foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 9).padding(.vertical, 3)
                            .selectedHighlight(sel)
                            .overlay(Capsule().stroke(sel ? Color.clear : Color.secondary.opacity(0.25)))
                        }
                        .buttonStyle(.plain)
                        .help(e.string("hint") ?? "")
                    }
                }
                .padding(.vertical, 6)
            }
            // The chosen expiry is always in view.
            .onChange(of: list.first { $0.bool("selected") }?.time, initial: true) { _, t in
                guard let t else { return }
                DispatchQueue.main.async { withAnimation { strip.scrollTo(t, anchor: .center) } }
            }
        }
    }

    private func toggle(_ word: String, _ op: String, _ key: String) -> some View {
        Toggle(OptionWords.w(word), isOn: Binding(get: { o.page.dict("settings").bool(key) }, set: { o.act(op, ["on": $0]) }))
    }

    @ViewBuilder private var chainSwitches: some View {
        let s = o.page.dict("settings")
        Stepper(s.string("strikesText") ?? "", onIncrement: s.bool("canMore") ? { o.act("strikes", ["d": 1]) } : nil,
                onDecrement: s.bool("canFewer") ? { o.act("strikes", ["d": -1]) } : nil)
            .font(.caption).fixedSize().disabled(s.bool("allStrikes")).opacity(s.bool("allStrikes") ? 0.5 : 1)
        toggle("allStrikes", "allStrikes", "allStrikes").toggleStyle(.button).font(.caption).fixedSize().help(OptionWords.w("allStrikesHint"))
        if Platform.isPhone { toggle("greeks", "greeks", "greeks").toggleStyle(.button).font(.caption).fixedSize() }
        Button { showColumns.toggle() } label: {
            if Platform.isPhone { Image(systemName: "tablecells") }
            else { Label(OptionWords.w("columns"), systemImage: "tablecells").labelStyle(.titleAndIcon).font(.caption) }
        }
        .buttonStyle(.borderless).help(OptionWords.w("columnsHint")).accessibilityLabel(OptionWords.w("columnsHint"))
        .popover(isPresented: $showColumns, arrowEdge: .bottom) { columnsPicker }
    }

    private var columnsPicker: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(OptionWords.w("columnsTitle")).font(.headline)
            ForEach(o.page.dict("settings").list("columns"), id: \.key) { c in
                Toggle(c.string("title") ?? "", isOn: Binding(get: { c.bool("on") }, set: { o.act("column", ["key": c.key, "on": $0]) }))
                    .checkboxStyle().disabled(!c.bool("enabled"))
            }
            Divider()
            toggle("twoSided", "twoSided", "twoSided").checkboxStyle().help(OptionWords.w("twoSidedHint"))
            Text(OptionWords.w("emptyColumns")).font(.caption).foregroundStyle(.secondary)
            Divider()
            Button(OptionWords.w("reset")) { o.act("resetChain") }
        }
        .padding(12)
    }

    /// A column as the table draws it: its place in the core's texts, its width, what a click on it adds.
    private struct Column: Identifiable { let id: Int, title: String, width: CGFloat, tap: Int }

    private func table(_ c: FinPage) -> some View {
        let fit = CGFloat(o.page.double("fit") ?? 1)
        let cols = c.list("columns").enumerated().map { Column(id: $0, title: $1.string("title") ?? "", width: CGFloat($1.double("width") ?? 0) * fit, tap: $1.int("tap") ?? 0) }
        let side = cols.map { $0.width + 4 }.reduce(0, +), strikeW = CGFloat(c.double("strikeWidth") ?? 0) * fit
        let rows = c.list("rows"), spot = c.int("spotIndex") ?? 0, atm = c.int("atmIndex") ?? 0
        let accent = Color(hex: c.string("accent") ?? ""), tint = Color(hex: c.string("itmTint") ?? "")
        return ScrollView(.horizontal) { VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text(OptionWords.w("calls")).font(.caption.weight(.semibold)).frame(width: side)
                Text(c.string("expiryLabel") ?? "").font(.caption2).foregroundStyle(.secondary).frame(width: strikeW)
                Text(OptionWords.w("puts")).font(.caption.weight(.semibold)).frame(width: side)
            }
            .padding(.top, 6)
            HStack(spacing: 0) {
                ForEach(cols) { heading($0) }
                Text(OptionWords.w("strike")).frame(width: strikeW)
                ForEach(cols.reversed()) { heading($0) }
            }
            .font(.system(size: 10, weight: .medium)).foregroundStyle(.secondary).padding(.vertical, 4)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(rows.enumerated()), id: \.offset) { n, r in
                            VStack(spacing: 0) {
                                if n == spot { spotRow(c, accent) }
                                HStack(spacing: 0) {
                                    cells(r, "call", cols, tint, accent)
                                    Text(r.string("strikeText") ?? "").fontWeight(.semibold).frame(width: strikeW).background(Color.secondary.opacity(0.08))
                                    cells(r, "put", cols.reversed(), tint, accent)
                                }
                                .frame(height: 22)
                                .overlay(alignment: .bottom) { Divider().opacity(0.5) }
                                if n == rows.count - 1, spot > n { spotRow(c, accent) }
                            }
                        }
                    }
                }
                // Another expiry (or all strikes) opens at the money.
                .onChange(of: c.string("center"), initial: true) { _, _ in DispatchQueue.main.async { proxy.scrollTo(atm, anchor: .center) } }
            }
            if Platform.isPhone { Text(c.string("sourceLine") ?? "").font(.caption2).foregroundStyle(.secondary).padding(.vertical, 4) }
        }
        .frame(minWidth: side * 2 + strikeW) }
        .font(.system(size: 11 * min(1, fit + 0.05)).monospacedDigit())
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { w in o.act("", ["tableWidth": Double(w)]) }
    }

    private func heading(_ c: Column) -> some View {
        Text(c.title).lineLimit(1).minimumScaleFactor(0.7).frame(width: c.width, alignment: .trailing).padding(.trailing, 4)
    }

    private func spotRow(_ c: FinPage, _ accent: Color) -> some View {
        HStack(spacing: 6) {
            Rectangle().fill(accent).frame(height: 1.5)
            Text(c.string("spotText") ?? "").font(.system(size: 10, weight: .semibold)).foregroundStyle(accent).fixedSize()
            Rectangle().fill(accent).frame(height: 1.5)
        }
        .padding(.vertical, 2)
    }

    /// A side of a row (empty where the contract isn't listed): in the money tinted, one of the strategy's legs marked.
    private func cells(_ row: FinPage, _ side: String, _ cols: [Column], _ tint: Color, _ accent: Color) -> some View {
        let q = row.dict(side)
        let texts = q.strings("text"), colors = q.v["color"] as? [Any] ?? [], hints = q.v["hint"] as? [Any] ?? []
        return HStack(spacing: 0) {
            ForEach(cols) { c in
                let text = c.id < texts.count ? texts[c.id] : ""
                let color = c.id < colors.count ? (colors[c.id] as? String).map { Color(hex: $0) } : nil
                if c.tap != 0, !texts.isEmpty, let color {
                    let hint = c.id < hints.count ? hints[c.id] as? String ?? "" : ""
                    Button { o.act("quote", ["kind": side == "call" ? "C" : "P", "strike": row.double("strike") ?? 0, "quantity": c.tap]) } label: {
                        Text(text).frame(width: c.width - 6, alignment: .trailing).padding(.horizontal, 3).padding(.vertical, 2)
                            .background(RoundedRectangle(cornerRadius: 3).fill(color.opacity(0.08)))
                    }
                    .buttonStyle(.plain).foregroundStyle(color).help(hint).accessibilityHint(hint)
                    .frame(width: c.width).padding(.trailing, 4)
                } else {
                    Text(text).foregroundStyle(color ?? .primary).frame(width: c.width, alignment: .trailing).padding(.trailing, 4).lineLimit(1)
                }
            }
        }
        .background(q.bool("itm") ? tint : .clear)
        .overlay(alignment: side == "call" ? .leading : .trailing) { if q.bool("held") { Rectangle().fill(accent).frame(width: 3) } }
    }
}

private extension FinPage {
    func dict(_ k: String) -> FinPage { FinPage(v[k] as? [String: Any] ?? [:]) }
    var time: Double { double("t") ?? 0 }
    var key: String { string("key") ?? "" }
    var id: String { string("id") ?? "" }
}

// MARK: - Strategy builder

private struct StrategyBuilderView: View {
    let o: OptionsDesk
    @StateVar private var saving = false
    @StateVar private var saveName = ""
    /// Why the last save didn't.
    @StateVar private var failed: String?

    var body: some View {
        let s = o.page.dict("strategy"), legs = s.list("legs")
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(s.string("title") ?? "").font(.headline)
                    Spacer()
                    Menu {
                        ForEach(OptionWords.presets, id: \.group) { g in
                            Section(g.group) {
                                ForEach(g.list("presets"), id: \.name) { p in
                                    Button { o.act("preset", ["name": p.name]) } label: {
                                        Label { Text(p.name); Text(p.string("blurb") ?? "") } icon: { Image(systemName: icon(p.string("view"))) }
                                    }
                                }
                            }
                        }
                    } label: { Label(OptionWords.w("strategies"), systemImage: "square.stack.3d.up") }
                    .fixedSize().help(OptionWords.w("strategiesHint"))
                    Menu(OptionWords.w("saved")) {
                        let saved = o.page.list("saved")
                        if saved.isEmpty { Text(OptionWords.w("noSaved")) }
                        ForEach(saved, id: \.id) { st in
                            Menu(st.string("label") ?? "") {
                                Button(OptionWords.w("load")) { o.actOnSaved("load", ["id": st.id]) }
                                Button(OptionWords.w("delete"), role: .destructive) { o.actOnSaved("delete", ["id": st.id]) }
                            }
                        }
                    }
                    .fixedSize().help(OptionWords.w("savedHint"))
                }
                table(legs)
                HStack {
                    Menu(OptionWords.w("addLeg")) {
                        ForEach(Array(s.rows("addLeg").enumerated()), id: \.offset) { _, i in
                            Button(i.count > 1 ? i[1] as? String ?? "" : "") { o.act("add", ["id": i[0]]) }
                        }
                    }
                    .fixedSize().help(OptionWords.w("addLegHint"))
                    Spacer()
                    if !legs.isEmpty {
                        Button(OptionWords.w("save")) { saveName = s.name; failed = nil; saving = true }.glassProminentButton()
                        Button(OptionWords.w("clear")) { o.act("clear") }.glassButton()
                    }
                }
                if let failed { Text(failed).font(.callout).foregroundStyle(.red) }
                if o.page.bool("empty") {
                    Text(OptionWords.w("empty"))
                        .font(.callout).foregroundStyle(.secondary).padding(.vertical, 30).frame(maxWidth: .infinity)
                } else if o.payoff != nil {
                    PayoffChart(o: o).frame(height: 250)
                    if o.payoff?.bool("zoomed") == true { Text(OptionWords.w("zoomedHint")).font(.caption).foregroundStyle(.secondary) }
                    controls
                    stats
                }
            }
            .padding(12)
        }
        .alert(OptionWords.w("saveTitle"), isPresented: $saving) {
            TextField(OptionWords.w("saveName"), text: $saveName)
            Button(OptionWords.w("saveOk")) { o.actOnSaved("save", ["name": saveName]); failed = o.page.string("failed") }
            Button(OptionWords.w("cancel"), role: .cancel) {}
        } message: { Text(OptionWords.w("saveNote")) }
    }

    /// The core's market view as an SF Symbol.
    private func icon(_ view: String?) -> String {
        switch view {
        case "up": "arrow.up.right"
        case "down": "arrow.down.right"
        case "bigMove": "arrow.up.and.down"
        case "range": "arrow.left.and.right"
        case "hedge": "shield"
        default: "calendar"
        }
    }

    /// Column widths of the legs table; narrower on a phone so a row fits 375–440 pt.
    private struct LegCols { var qty, type, strike, expiry, price, iv, gap: CGFloat }
    private var cols: LegCols {
        Platform.isPhone ? LegCols(qty: 72, type: 32, strike: 50, expiry: 58, price: 46, iv: 42, gap: 4)
                         : LegCols(qty: 76, type: 46, strike: 70, expiry: 66, price: 64, iv: 52, gap: 6)
    }

    private func table(_ legs: [FinPage]) -> some View {
        let c = cols
        return VStack(spacing: 4) {
            HStack(spacing: c.gap) {
                Text(OptionWords.w("qty")).frame(width: c.qty, alignment: .leading)
                Text(OptionWords.w("type")).frame(width: c.type, alignment: .leading)
                ForEach([("strike", c.strike), ("expiry", c.expiry), ("price", c.price), ("iv", c.iv)], id: \.0) { k, w in
                    Text(OptionWords.w(k)).frame(width: w, alignment: .trailing)
                }
                Spacer(minLength: 0)
            }
            .font(.caption).foregroundStyle(.secondary)
            ForEach(Array(legs.enumerated()), id: \.offset) { i, l in
                HStack(spacing: c.gap) {
                    HStack(spacing: 2) {
                        Button { o.act("bump", ["i": i, "d": -1]) } label: { Image(systemName: "minus") }.buttonStyle(.borderless).accessibilityLabel(OptionWords.w("fewer"))
                        Text(l.string("quantityText") ?? "").monospacedDigit().lineLimit(1).fixedSize().frame(minWidth: 30)
                            .foregroundStyle(Color(hex: l.string("quantityColor") ?? ""))
                        Button { o.act("bump", ["i": i, "d": 1]) } label: { Image(systemName: "plus") }.buttonStyle(.borderless).accessibilityLabel(OptionWords.w("more"))
                    }
                    .padding(.horizontal, 4).padding(.vertical, 1)
                    // Plain glass like the app's other controls (the quantity's color says long or short); wide enough
                    // for "+100" shares.
                    .glassCapsule(interactive: true)
                    .frame(minWidth: c.qty, alignment: .leading)
                    Text(l.string("kindName") ?? "").lineLimit(1).minimumScaleFactor(0.8).frame(width: c.type, alignment: .leading)
                    choice(l, i, "strikeText", "strikes", op: "strike", hint: "strikeHint").frame(width: c.strike, alignment: .trailing)
                    choice(l, i, "expiryLabel", "expiries", op: "expiryOf", hint: "expiryHint").frame(width: c.expiry, alignment: .trailing)
                    LegField(value: l.string("priceText") ?? "", title: OptionWords.w("price")) { o.act("price", ["i": i, "v": $0]) }.frame(width: c.price)
                    if l.bool("option") {
                        LegField(value: l.string("ivText") ?? "", title: OptionWords.w("iv")) { o.act("iv", ["i": i, "v": $0]) }.frame(width: c.iv)
                    } else { Text("").frame(width: c.iv) }
                    Spacer(minLength: 0)
                    Button { o.act("remove", ["i": i]) } label: { Image(systemName: "xmark.circle.fill") }
                        .buttonStyle(.borderless).foregroundStyle(.secondary)
                        .tip(OptionWords.w("removeLeg")).accessibilityLabel(OptionWords.w("removeLeg"))
                }
                .font(.system(size: 12).monospacedDigit())
            }
        }
    }

    /// A leg's strike or expiry, picked from what the core lists for it; nothing for shares.
    @ViewBuilder private func choice(_ l: FinPage, _ i: Int, _ text: String, _ list: String, op: String, hint: String) -> some View {
        let items = l.rows(list)
        if l.bool("option") {
            Menu(l.string(text) ?? "") {
                ForEach(Array(items.enumerated()), id: \.offset) { _, k in Button(k.last as? String ?? "") { o.act(op, ["i": i, "v": k[0]]) } }
            }
            .borderlessMenu().fixedSize().disabled(items.isEmpty).help(OptionWords.w(hint))
        } else { Text("") }
    }

    private var controls: some View {
        let p = o.payoff ?? FinPage([:])
        let days = max(p.double("maxDays") ?? 0, 1)
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(OptionWords.w("date")).foregroundStyle(.secondary).frame(minWidth: 64, alignment: .leading)
                Slider(value: Binding(get: { min(p.double("days") ?? 0, days) }, set: { o.act("days", ["v": $0]) }), in: 0...days)
                Text(p.string("dateLabel") ?? "").monospacedDigit().lineLimit(1).frame(width: 70, alignment: .trailing)
            }
            HStack {
                Text(OptionWords.w("ivChange")).foregroundStyle(.secondary).lineLimit(1).fixedSize().frame(minWidth: 64, alignment: .leading)
                Slider(value: Binding(get: { p.double("ivPercent") ?? 0 }, set: { o.act("ivShift", ["v": $0]) }), in: -(p.double("ivRange") ?? 1)...(p.double("ivRange") ?? 1))
                Text(p.string("ivShiftText") ?? "").monospacedDigit().frame(width: 70, alignment: .trailing)
            }
        }
        .font(.callout)
    }

    private var stats: some View {
        // The first five (cost to breakevens, which gets its own line), then the greeks two by two.
        let rows = (o.payoff?.rows("rows") ?? []).filter { $0.count == 3 }
        return Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 5) {
            pairs(Array(rows.prefix(4)))
            if rows.count > 4 { GridRow { stat(rows[4]).gridCellColumns(2) } }
            Divider().gridCellColumns(2)
            pairs(Array(rows.dropFirst(5)))
            Text(o.payoff?.string("note") ?? "").font(.caption2).foregroundStyle(.secondary).gridCellColumns(2)
        }
        .font(.callout)
    }

    private func pairs(_ r: [[Any]]) -> some View {
        ForEach(Array(stride(from: 0, to: r.count, by: 2)), id: \.self) { i in
            GridRow {
                stat(r[i])
                if i + 1 < r.count { stat(r[i + 1]) } else { Color.clear.frame(height: 1) }
            }
        }
    }

    /// [title, value, color?]
    private func stat(_ r: [Any]) -> some View {
        HStack {
            Text(r[0] as? String ?? "").foregroundStyle(.secondary)
            Spacer()
            Text(r[1] as? String ?? "").monospacedDigit().foregroundStyle((r[2] as? String).map { Color(hex: $0) } ?? .primary)
        }
        .frame(minWidth: Platform.isPhone ? 0 : 190)
    }
}

private extension FinPage {
    var name: String { string("name") ?? "" }
    var group: String { string("group") ?? "" }
}

/// A leg's price or volatility to type in: sent with Return or on leaving the field; the core reads the text.
private struct LegField: View {
    let value: String
    let title: String
    let set: (String) -> Void
    @StateVar private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $text)
            .multilineTextAlignment(.trailing).textFieldStyle(.roundedBorder).focused($focused).accessibilityLabel(title)
            #if os(iOS)
            .keyboardType(.decimalPad)
            #endif
            .onChange(of: value, initial: true) { _, v in text = v }
            .onSubmit(commit)
            .onChange(of: focused) { _, on in if !on { commit() } }
    }

    private func commit() {
        guard text != value else { return }
        let typed = text
        text = value
        set(typed)
    }
}

// MARK: - Payoff chart

/// The payoff chart the core draws. Its gestures go to the core as they come, as the main chart's do: scroll or pinch
/// zooms, a drag pans or stretches an axis, a double-click fits it again.
private struct PayoffChart: View {
    let o: OptionsDesk
    @StateVar private var dragging = false
    @StateVar private var wheel = Wheel()
    /// The scroll monitor and where the pointer is.
    private final class Wheel { var monitor: Any?; var x: Double? }

    var body: some View {
        let ops = o.payoff?.string("ops") ?? "[]"
        Canvas { ctx, _ in DrawListPainter.paint(ctx, ops: ops) }
            .onContinuousHover { phase in
                if case .active(let p) = phase { wheel.x = p.x } else { wheel.x = nil }
                if !dragging { o.act("hover", ["x": wheel.x ?? NSNull()]) }
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 2)
                .onChanged { g in
                    if !dragging { dragging = true; o.act("payoffDown", ["x": g.startLocation.x, "y": g.startLocation.y]) }
                    o.act("payoffDrag", ["x": g.location.x, "y": g.location.y])
                }
                .onEnded { _ in dragging = false; o.act("payoffUp") })
            .simultaneousGesture(MagnifyGesture()
                .onChanged { g in o.act("payoffPinch", ["m": g.magnification, "x": g.startLocation.x]) }
                .onEnded { _ in o.act("payoffPinchEnd") })
            .gesture(SpatialTapGesture(count: 2).onEnded { _ in o.act("payoffReset") }
                .exclusively(before: SpatialTapGesture().onEnded { g in o.act("hover", ["x": g.location.x]) }))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("payoffChart")
            .onGeometryChange(for: CGSize.self) { $0.size } action: { s in o.act("", ["w": s.width, "h": s.height]) }
            #if os(macOS)
            .onAppear {
                guard wheel.monitor == nil else { return }
                let (w, o) = (wheel, o)
                w.monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
                    guard let x = w.x, e.window?.identifier?.rawValue != "chartizer.settings" else { return e }
                    MainActor.assumeIsolated {
                        o.act("payoffWheel", ["x": x, "dx": e.scrollingDeltaX, "dy": e.scrollingDeltaY, "precise": e.hasPreciseScrollingDeltas])
                    }
                    return nil
                }
            }
            .onDisappear {
                if let m = wheel.monitor { NSEvent.removeMonitor(m); wheel.monitor = nil }
            }
            #endif
    }
}

#if os(macOS)
/// The line between the chain and the strategy builder: drag it to give either more room.
private struct StrategyDivider: View {
    @Binding var width: Double
    let limits: FinPage
    var onEnd: () -> Void
    @StateVar private var start: Double?
    var body: some View {
        Divider()
            .overlay {
                Color.clear.frame(width: 9).contentShape(Rectangle())
                    .onHover { inside in if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() } }
                    .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .global)
                        .onChanged { g in
                            let s = start ?? width
                            if start == nil { start = width }
                            width = min(max(s - g.translation.width, limits.double("strategyWidthMin") ?? 0), limits.double("strategyWidthMax") ?? .infinity)
                        }
                        .onEnded { _ in start = nil; onEnd() })
            }
            .help(OptionWords.w("resizeHint"))
    }
}
#endif

/// The options chain's icon: a small table with calls | strike | puts, the strike column highlighted. Drawn in the
/// current foreground style, so it tints like an SF Symbol.
struct OptionsChainIcon: View {
    var size: CGFloat = 16
    var body: some View {
        let w = size * 1.15, h = size * 0.9, cw = w / 3
        ZStack {
            Rectangle().fill(.foreground.opacity(0.5)).frame(width: cw, height: h)
            Canvas { ctx, sz in
                var p = Path(roundedRect: CGRect(x: 0.6, y: 0.6, width: sz.width - 1.2, height: sz.height - 1.2), cornerRadius: 2)
                for k in 1...2 { let x = sz.width * CGFloat(k) / 3; p.move(to: CGPoint(x: x, y: 0)); p.addLine(to: CGPoint(x: x, y: sz.height)) }
                for k in 1...2 { let y = sz.height * CGFloat(k) / 3; p.move(to: CGPoint(x: 0, y: y)); p.addLine(to: CGPoint(x: sz.width, y: y)) }
                ctx.stroke(p, with: .foreground, lineWidth: 1.2)
            }
        }
        .frame(width: w, height: h)
        .accessibilityLabel(W("options"))
    }
}
