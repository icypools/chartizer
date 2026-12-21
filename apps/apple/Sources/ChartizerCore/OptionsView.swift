import SwiftUI
import ChartizerFFI

// Options panel: the chain (calls | strike | puts, with IV and greeks) and the strategy builder with its payoff
// diagram. Click a bid to sell, an ask to buy: the leg goes into the strategy on the right.

struct OptionsView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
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
                        Picker("", selection: $page) { Text("Chain").tag(0); Text("Strategy (\(o.strategy.legs.count))").tag(1) }
                            .pickerStyle(.segmented).padding(.horizontal, 12).padding(.vertical, 6)
                        if page == 0 { OptionChainView() } else { StrategyBuilderView() }
                    }
                } else {
                    HStack(spacing: 0) {
                        OptionChainView().frame(maxWidth: .infinity)
                        Divider()
                        StrategyBuilderView().frame(width: 400)
                    }
                }
            }
            #else
            HStack(spacing: 0) {
                OptionChainView().frame(minWidth: 420, maxWidth: .infinity)
                StrategyDivider(width: Binding(get: { dragWidth ?? o.strategyWidth }, set: { dragWidth = $0 }),
                                onEnd: { if let w = dragWidth { o.strategyWidth = w; dragWidth = nil } })
                StrategyBuilderView().frame(width: dragWidth ?? o.strategyWidth)
            }
            #endif
        }
        #if os(macOS)
        .frame(minWidth: 1100, idealWidth: 1340, maxWidth: .infinity, minHeight: 720, idealHeight: 820, maxHeight: .infinity)
        #endif
        .task(id: symbol) { await store.loadOptionChain(symbol: symbol) }
    }

    private func header(_ o: OptionsState) -> some View {
        HStack(spacing: 12) {
            PanelCloseButton()
            PanelSymbolSwitcher(symbol: symbol) {
                TickerLogo(symbol: symbol)
                Text("\(SymbolMap.display(symbol)) Options").font(.title3.weight(.semibold)).lineLimit(1)
            }
            if o.spot > 0 { Text(fmt(o.spot)).font(.title3.monospacedDigit()) }
            if !Platform.isMac {
                // Phone: no room for the source line in the header (it's under the chain).
            } else if let c = o.chain {
                Text("\(c.source) · as of \(c.asOf.formatted(date: .omitted, time: .shortened))").font(.caption).foregroundStyle(.secondary)
                if let v = c.atmIV { Text("ATM IV \(String(format: "%.1f%%", v * 100))").font(.caption.monospacedDigit()).foregroundStyle(.secondary) }
            }
            if o.loading { ProgressView().controlSize(.small) }
            Spacer()
            Button { Task { await store.loadOptionChain(symbol: symbol, expiry: o.expiry, force: true) } } label: { Image(systemName: "arrow.clockwise") }
                .buttonStyle(.borderless).help("Reload the chain")
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
    }
}

// MARK: - Chain

struct OptionChainView: View {
    @Environment(Store.self) private var store
    @StateVar private var showColumns = false
    /// Columns shrink (down to 70 %) so both sides fit the room the chain has; past that it scrolls sideways.
    @StateVar private var availableWidth: CGFloat = 0
    @StateVar private var fit: CGFloat = 1
    private var colW: CGFloat { (Platform.isPhone ? 52 : 54) * fit }
    /// Greeks are short numbers: narrower columns, so all four fit beside the prices.
    private func w(_ c: OptionColumn) -> CGFloat { [.gamma, .theta, .vega, .rho].contains(c) ? colW - 8 * fit : colW }
    private func sideW(_ cols: [OptionColumn]) -> CGFloat { cols.map { w($0) + 4 }.reduce(0, +) }
    private var strikeW: CGFloat { (Platform.isPhone ? 64 : 70) * fit }
    /// Below the table's natural width, everything shrinks to fit (down to 70%; options_view.rs).
    static func fitScale(_ cols: [OptionColumn], width: CGFloat) -> CGFloat {
        let r = RustCore.call("optNum", ["op": "fit", "columns": cols.map(\.rawValue), "width": RustCore.hex(Double(width))])
        return CGFloat(RustCore.num(r?["r"]) ?? 1)
    }

    /// What the table shows (options_view.rs): its columns (volume / open interest only when the chain has some), the
    /// strikes, the ATM strike (scrolled to), the row the spot line goes before (nil: after the last), the scale, and
    /// each row's call and put texts (nil: not listed).
    struct Table {
        var cols: [OptionColumn] = [], shown: [Double] = [], atm = 0.0, firstAbove: Int?, scale: CGFloat = 1
        var calls: [[String]?] = [], puts: [[String]?] = []
    }
    /// The last table, read again while nothing it depends on changed (the view redraws on hover and scroll).
    nonisolated(unsafe) private static var lastTable: (key: Int, table: Table)?

    static func table(_ c: OptionChain, columns: [OptionColumn], strikeCount: Int, allStrikes: Bool, twoSidedOnly: Bool, width: CGFloat) -> Table {
        var h = Hasher()
        h.combine(c.symbol); h.combine(c.underlying); h.combine(c.expiry); h.combine(c.calls); h.combine(c.puts)
        h.combine(columns); h.combine(strikeCount); h.combine(allStrikes); h.combine(twoSidedOnly); h.combine(Double(width).bitPattern)
        let key = h.finalize()
        if let last = lastTable, last.key == key { return last.table }
        var a: [String: Any] = ["chain": StrategyBuild.chainJSON(c), "columns": columns.map(\.rawValue), "n": strikeCount, "all": allStrikes]
        a["two"] = twoSidedOnly; a["width"] = RustCore.hex(Double(width))
        var t = Table()
        t.atm = c.underlying
        if let r = RustCore.call("optTable", a) {
            t.cols = ((r["cols"] as? [String]) ?? []).compactMap(OptionColumn.init(rawValue:))
            t.shown = RustCore.dec(r["shown"]) ?? []
            t.atm = RustCore.num(r["atm"]) ?? c.underlying
            t.firstAbove = r["above"] as? Int
            t.scale = CGFloat(RustCore.num(r["scale"]) ?? 1)
            t.calls = ((r["calls"] as? [Any]) ?? []).map { $0 as? [String] }
            t.puts = ((r["puts"] as? [Any]) ?? []).map { $0 as? [String] }
        }
        lastTable = (key, t)
        return t
    }

    /// The table's layout alone (`table` without the texts).
    static func tableLayout(_ c: OptionChain, columns: [OptionColumn], strikeCount: Int, allStrikes: Bool, twoSidedOnly: Bool)
        -> (cols: [OptionColumn], shown: [Double], atm: Double, firstAbove: Int?) {
        let t = table(c, columns: columns, strikeCount: strikeCount, allStrikes: allStrikes, twoSidedOnly: twoSidedOnly, width: 0)
        return (t.cols, t.shown, t.atm, t.firstAbove)
    }

    /// A chain cell's text (options_view.rs).
    static func cellText(_ col: OptionColumn, _ q: OptionContract?) -> String {
        guard let q else { return "" }
        return (RustCore.call("optCell", ["col": col.rawValue, "contract": StrategyBuild.contractRow(q)])?["r"] as? String) ?? ""
    }

    var body: some View {
        let o = store.options
        VStack(spacing: 0) {
            expiries(o)
            Divider()
            if let c = o.chain {
                table(c, o)
            } else {
                VStack(spacing: 8) {
                    if o.loading { ProgressView() }
                    if let e = o.error { Text(e).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 420) }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private func expiries(_ o: OptionsState) -> some View {
        HStack(spacing: 8) {
            ScrollViewReader { strip in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    let exps = o.chain?.expiries ?? []
                    ForEach(Array(exps.enumerated()), id: \.element) { k, e in
                        // A year marker where the year changes along the strip.
                        if k > 0, OptionDays.year(e) != OptionDays.year(exps[k - 1]) {
                            VStack(spacing: 1) {
                                Rectangle().fill(Color.secondary.opacity(0.35)).frame(width: 1, height: 12)
                                Text(String(OptionDays.year(e))).font(.system(size: 9, weight: .semibold)).foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 3)
                        }
                        // The chosen expiry (marked as soon as it is clicked, while its chain loads), else the chain's.
                        let sel = (o.expiry ?? o.chain?.expiry).map { OptionDays.sameDay($0, e) } ?? false
                        Button {
                            Task { await store.loadOptionChain(symbol: o.chain?.symbol, expiry: e) }
                        } label: {
                            VStack(spacing: 0) {
                                Text(OptionDays.label(e)).font(.system(size: 11, weight: sel ? .semibold : .regular))
                                Text("\(OptionDays.dte(e))d").font(.system(size: 9)).foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 9).padding(.vertical, 3)
                            .selectedHighlight(sel)
                            .overlay(Capsule().stroke(sel ? Color.clear : Color.secondary.opacity(0.25)))
                        }
                        .buttonStyle(.plain)
                        .id(e)
                        .help("\(OptionDays.label(e)) expiry, \(OptionDays.dte(e)) days")
                    }
                }
                .padding(.vertical, 6)
            }
            // The chosen expiry is always in view (the panel opens on the one about a month out).
            .onChange(of: o.chain?.expiry, initial: true) { _, e in
                guard let e, let hit = o.chain?.expiries.first(where: { OptionDays.sameDay($0, e) }) else { return }
                DispatchQueue.main.async { withAnimation { strip.scrollTo(hit, anchor: .center) } }
            }
            }
            Divider().frame(height: 22)
            Stepper("±\(o.strikeCount) strikes", value: Binding(get: { o.strikeCount }, set: { o.strikeCount = min(max($0, 3), 60) }), in: 3...60)
                .font(.caption).fixedSize().disabled(o.allStrikes).opacity(o.allStrikes ? 0.5 : 1)
            Toggle(Platform.isPhone ? "All" : "All strikes", isOn: Binding(get: { o.allStrikes }, set: { o.allStrikes = $0 }))
                .toggleStyle(.button).font(.caption).fixedSize()
                .help("Show every listed strike (the table opens at the money)")
            if Platform.isPhone {
                Toggle("Greeks", isOn: Binding(get: { o.phoneGreeks }, set: { o.phoneGreeks = $0 }))
                    .toggleStyle(.button).font(.caption).fixedSize()
            }
            Button { showColumns.toggle() } label: {
                if Platform.isPhone { Image(systemName: "tablecells") }
                else { Label("Columns", systemImage: "tablecells").labelStyle(.titleAndIcon).font(.caption) }
            }
                .buttonStyle(.borderless).help("Choose the columns, greeks included")
                .popover(isPresented: $showColumns, arrowEdge: .bottom) { columnsPicker(o) }
        }
        .padding(.horizontal, 10)
    }

    private func columnsPicker(_ o: OptionsState) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Columns (Each Side)").font(.headline)
            ForEach(OptionColumn.allCases) { col in
                Toggle(col.title, isOn: Binding(get: { o.columns.contains(col) }, set: { on in
                    var c = o.columns
                    if on { c.append(col); c = OptionColumn.allCases.filter { c.contains($0) } } else { c.removeAll { $0 == col } }
                    o.columns = c
                }))
                .checkboxStyle()
            }
            Divider()
            Toggle("Only strikes with both a call and a put", isOn: Binding(get: { o.twoSidedOnly }, set: { o.twoSidedOnly = $0 }))
                .checkboxStyle()
                .help("Index weeklies list many strikes on one side only; hiding them keeps each row a call and a put")
            Text("Empty columns (no volume or open interest from the source) are hidden.").font(.caption).foregroundStyle(.secondary)
            Divider()
            Button("Reset to Defaults") {
                o.columns = OptionsState.defaultColumns; o.strikeCount = Defaults.optionStrikes; o.allStrikes = Defaults.optionAllStrikes
                o.twoSidedOnly = Defaults.optionTwoSidedOnly; o.strategyWidth = Defaults.optionStrategyWidth
            }
        }
        .padding(12)
    }

    private func table(_ c: OptionChain, _ o: OptionsState) -> some View {
        let t = Self.table(c, columns: o.columns, strikeCount: o.strikeCount, allStrikes: o.allStrikes, twoSidedOnly: o.twoSidedOnly, width: availableWidth)
        let cols = t.cols, shown = t.shown, atm = t.atm, firstAbove = t.firstAbove
        let scale = t.scale
        return ScrollView(.horizontal) { VStack(spacing: 0) {
            // Header: CALLS | strike | PUTS
            HStack(spacing: 0) {
                Text("CALLS").font(.caption.weight(.semibold)).frame(width: sideW(cols))
                Text(OptionDays.label(c.expiry)).font(.caption2).foregroundStyle(.secondary).frame(width: strikeW)
                Text("PUTS").font(.caption.weight(.semibold)).frame(width: sideW(cols))
            }
            .padding(.top, 6)
            HStack(spacing: 0) {
                ForEach(cols) { headerCell($0) }
                Text("Strike").frame(width: strikeW)
                ForEach(cols.reversed()) { headerCell($0) }
            }
            .font(.system(size: 10, weight: .medium)).foregroundStyle(.secondary).padding(.vertical, 4)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(shown.enumerated()), id: \.element) { n, k in
                            if n == firstAbove { spotRow(c) }
                            row(n, k, c, t)
                        }
                        if firstAbove == nil { spotRow(c) }
                    }
                }
                .onAppear { proxy.scrollTo(atm, anchor: .center) }
                .onChange(of: c.expiry) { _, _ in proxy.scrollTo(atm, anchor: .center) }
                .onChange(of: o.allStrikes) { _, _ in DispatchQueue.main.async { proxy.scrollTo(atm, anchor: .center) } }
            }
        }
        .frame(minWidth: sideW(cols) * 2 + strikeW) }
        .font(.system(size: 11 * min(1, scale + 0.05)).monospacedDigit())
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .onChange(of: scale, initial: true) { _, v in if abs(v - fit) > 0.005 { fit = v } }
    }

    private func headerCell(_ col: OptionColumn) -> some View {
        Text(col.title).lineLimit(1).minimumScaleFactor(0.7).frame(width: w(col), alignment: .trailing).padding(.trailing, 4)
    }

    private func spotRow(_ c: OptionChain) -> some View {
        HStack(spacing: 6) {
            Rectangle().fill(Color.accentColor).frame(height: 1.5)
            Text("\(SymbolMap.display(c.symbol)) \(fmt(c.underlying))").font(.system(size: 10, weight: .semibold)).foregroundStyle(Color.accentColor).fixedSize()
            Rectangle().fill(Color.accentColor).frame(height: 1.5)
        }
        .padding(.vertical, 2)
    }

    private func row(_ n: Int, _ k: Double, _ c: OptionChain, _ t: Table) -> some View {
        let call = c.call(k), put = c.put(k)
        let cols = t.cols
        let callTexts: [String]? = t.calls.indices.contains(n) ? t.calls[n] : nil
        let putTexts: [String]? = t.puts.indices.contains(n) ? t.puts[n] : nil
        func text(_ texts: [String]?, _ col: OptionColumn) -> String {
            guard let texts, let i = cols.firstIndex(of: col), i < texts.count else { return "" }
            return texts[i]
        }
        let legs = store.options.strategy.legs
        let inCall = legs.contains { $0.kind == .call && $0.strike == k && OptionDays.sameDay($0.expiry, c.expiry) }
        let inPut = legs.contains { $0.kind == .put && $0.strike == k && OptionDays.sameDay($0.expiry, c.expiry) }
        let itmTint = Color(red: 1, green: 0.96, blue: 0.82)
        return HStack(spacing: 0) {
            HStack(spacing: 0) { ForEach(cols) { cell($0, call, text(callTexts, $0)) } }
                .background(k < c.underlying ? itmTint : .clear)
                .overlay(alignment: .leading) { if inCall { Rectangle().fill(Color.accentColor).frame(width: 3) } }
            Text(fmt(k)).fontWeight(.semibold).frame(width: strikeW).background(Color.secondary.opacity(0.08))
            HStack(spacing: 0) { ForEach(cols.reversed()) { cell($0, put, text(putTexts, $0)) } }
                .background(k > c.underlying ? itmTint : .clear)
                .overlay(alignment: .trailing) { if inPut { Rectangle().fill(Color.accentColor).frame(width: 3) } }
        }
        .frame(height: 22)
        .overlay(alignment: .bottom) { Divider().opacity(0.5) }
        .id(k)
    }

    @ViewBuilder private func cell(_ col: OptionColumn, _ q: OptionContract?, _ text: String) -> some View {
        let color: Color = col == .change ? ((q?.change ?? 0) >= 0 ? Color(hex: "#089981") : Color(hex: "#F23645")) : .primary
        if let q, col == .bid || col == .ask {
            // Sell at the bid, buy at the ask.
            Button { store.addOptionLeg(q, quantity: col == .ask ? 1 : -1) } label: {
                Text(text).frame(width: w(col) - 6, alignment: .trailing).padding(.horizontal, 3).padding(.vertical, 2)
                    .background(RoundedRectangle(cornerRadius: 3).fill((col == .ask ? Color(hex: "#089981") : Color(hex: "#F23645")).opacity(0.08)))
            }
            .buttonStyle(.plain)
            .foregroundStyle(col == .ask ? Color(hex: "#089981") : Color(hex: "#F23645"))
            .help(col == .ask ? "Buy 1 \(q.right.name.lowercased()) at \(text)" : "Sell 1 \(q.right.name.lowercased()) at \(text)")
            .frame(width: w(col))
        } else {
            Text(text).foregroundStyle(color).frame(width: w(col), alignment: .trailing).padding(.trailing, 4).lineLimit(1)
        }
    }
}

// MARK: - Strategy builder

struct StrategyBuilderView: View {
    @Environment(Store.self) private var store
    @StateVar private var saving = false
    @StateVar private var saveName = ""

    var body: some View {
        let o = store.options
        let a = o.analysis()
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text(o.strategy.legs.isEmpty ? "Strategy" : o.strategy.name).font(.headline)
                    Spacer()
                    Menu {
                        ForEach(StrategyPreset.groups, id: \.0) { title, items in
                            Section(title) {
                                ForEach(items) { p in
                                    Button { Task { await store.applyPreset(p) } } label: {
                                        Label { Text(p.rawValue); Text(p.blurb) } icon: { Image(systemName: p.icon) }
                                    }
                                }
                            }
                        }
                    } label: { Label("Strategies", systemImage: "square.stack.3d.up") }
                    .fixedSize().help("Ready-made strategies around the money; short strikes picked by delta")
                    Menu("Saved") {
                        if o.saved.isEmpty { Text("No saved strategies") }
                        ForEach(o.saved) { st in
                            Menu("\(st.name) · \(SymbolMap.display(st.symbol))\(st.firstExpiry.map { " · " + OptionDays.label($0) } ?? "")") {
                                Button("Load") { Task { await store.loadStrategy(st) } }
                                Button("Delete", role: .destructive) { store.deleteStrategy(st.id) }
                            }
                        }
                    }
                    .fixedSize()
                    .help("Strategies you saved: load or delete")
                }
                legs(o)
                HStack {
                    Menu("Add Leg") {
                        Button("Buy Call at the Money") { addATM(.call, 1) }
                        Button("Buy Put at the Money") { addATM(.put, 1) }
                        Button("Sell Call at the Money") { addATM(.call, -1) }
                        Button("Sell Put at the Money") { addATM(.put, -1) }
                        Button("Buy \(Int(o.strategy.multiplier)) shares") { addATM(.underlying, Int(o.strategy.multiplier)) }
                    }
                    .fixedSize()
                    .help("Add a call, a put or shares to the strategy")
                    Spacer()
                    if !o.strategy.legs.isEmpty {
                        Button("Save…") { saveName = o.strategy.name; saving = true }.glassProminentButton()
                        Button("Clear") { o.strategy.legs = [] }.glassButton()
                    }
                }
                if o.strategy.legs.isEmpty {
                    Text("Click a bid (sell) or an ask (buy) in the chain, or pick a preset.")
                        .font(.callout).foregroundStyle(.secondary).padding(.vertical, 30).frame(maxWidth: .infinity)
                } else if let a {
                    PayoffChart(analysis: a, spot: o.spot, view: o.strategy.view, onView: { o.setPayoffView($0) }).frame(height: 250)
                    controls(o, a)
                    stats(a, o)
                }
            }
            .padding(12)
        }
        .alert("Save Strategy", isPresented: $saving) {
            TextField("Name", text: $saveName)
            Button("Save") { if !saveName.isEmpty { store.saveStrategy(name: saveName) } }
            Button("Cancel", role: .cancel) {}
        } message: { Text("Saved on this Mac, in strategies.json.") }
    }

    private func addATM(_ kind: LegKind, _ q: Int) {
        let o = store.options
        let t = StrategyBuild.atmTarget(kind, chain: o.chain, o.strategy, spot: o.spot, now: Date())
        store.addTheoreticalLeg(kind, quantity: q, strike: t.strike, expiry: t.expiry)
    }

    /// Column widths of the legs table; narrower on a phone so a row fits 375–440 pt.
    private struct LegCols { var qty, type, strike, expiry, price, iv: CGFloat }
    private var cols: LegCols {
        Platform.isPhone ? LegCols(qty: 72, type: 32, strike: 54, expiry: 58, price: 48, iv: 46)
                         : LegCols(qty: 76, type: 46, strike: 70, expiry: 66, price: 64, iv: 52)
    }

    private func legs(_ o: OptionsState) -> some View {
        let c = cols
        return VStack(spacing: 4) {
            HStack(spacing: 6) {
                Text("Qty").frame(width: c.qty, alignment: .leading)
                Text("Type").frame(width: c.type, alignment: .leading)
                Text("Strike").frame(width: c.strike, alignment: .trailing)
                Text("Expiry").frame(width: c.expiry, alignment: .trailing)
                Text("Price").frame(width: c.price, alignment: .trailing)
                Text("IV").frame(width: c.iv, alignment: .trailing)
                Spacer()
            }
            .font(.caption).foregroundStyle(.secondary)
            ForEach(Array(o.strategy.legs.enumerated()), id: \.element.id) { i, l in
                HStack(spacing: 6) {
                    HStack(spacing: 2) {
                        Button { bump(i, -1) } label: { Image(systemName: "minus") }.buttonStyle(.borderless)
                        Text("\(l.quantity > 0 ? "+" : "")\(l.quantity)").monospacedDigit().lineLimit(1).fixedSize().frame(minWidth: 30)
                            .foregroundStyle(l.quantity > 0 ? Color(hex: "#089981") : Color(hex: "#F23645"))
                        Button { bump(i, 1) } label: { Image(systemName: "plus") }.buttonStyle(.borderless)
                    }
                    .padding(.horizontal, 4).padding(.vertical, 1)
                    // Plain glass like the app's other controls (the quantity's color says long or short); wide enough
                    // for "+100" shares.
                    .glassCapsule(interactive: true)
                    .frame(minWidth: c.qty, alignment: .leading)
                    Text(l.kind.name).lineLimit(1).minimumScaleFactor(0.8).frame(width: c.type, alignment: .leading)
                    Group {
                        if l.kind == .underlying { Text("") } else { strikeMenu(i, l, o) }
                    }
                    .frame(width: c.strike, alignment: .trailing)
                    Group {
                        if l.kind == .underlying { Text("") } else { expiryMenu(i, l, o) }
                    }
                    .frame(width: c.expiry, alignment: .trailing)
                    TextField("", value: Binding(get: { l.price }, set: { if o.strategy.legs.indices.contains(i) { o.strategy.legs[i].price = $0 } }),
                              format: .number.precision(.fractionLength(2)))
                        .multilineTextAlignment(.trailing).frame(width: c.price).textFieldStyle(.roundedBorder)
                    if l.kind == .underlying { Text("").frame(width: c.iv) } else {
                        TextField("", value: Binding(get: { l.iv * 100 }, set: { if o.strategy.legs.indices.contains(i) { o.strategy.legs[i].iv = max($0, 1) / 100 } }),
                                  format: .number.precision(.fractionLength(1)))
                            .multilineTextAlignment(.trailing).frame(width: c.iv).textFieldStyle(.roundedBorder)
                    }
                    Spacer()
                    Button { o.strategy.legs.remove(at: i) } label: { Image(systemName: "xmark.circle.fill") }
                        .buttonStyle(.borderless).foregroundStyle(.secondary)
                        .tip("Remove this leg").accessibilityLabel("Remove this leg")
                }
                .font(.system(size: 12).monospacedDigit())
            }
        }
    }

    private func strikeMenu(_ i: Int, _ l: OptionLeg, _ o: OptionsState) -> some View {
        // The strikes the chain table shows (its ± N strikes or All setting), plus the leg's own. Without a chain
        // (futures), round strikes around the leg.
        var ks: [Double]
        if let c = o.chain {
            ks = OptionChainView.tableLayout(c, columns: o.columns, strikeCount: o.strikeCount, allStrikes: o.allStrikes, twoSidedOnly: o.twoSidedOnly).shown
            if !ks.contains(l.strike) { ks = (ks + [l.strike]).sorted() }
        } else {
            ks = Self.roundStrikes(around: l.strike, spot: o.spot)
        }
        return Menu(fmt(l.strike)) {
            ForEach(ks, id: \.self) { k in
                Button(fmt(k)) { setStrike(i, k) }
            }
        }
        .borderlessMenu().fixedSize()
        .help("Strike: the strikes the chain shows")
    }

    /// The leg's expiry, picked from the chain's expiries (a leg can sit on another expiry than the chain shown:
    /// calendars and diagonals).
    private func expiryMenu(_ i: Int, _ l: OptionLeg, _ o: OptionsState) -> some View {
        let exps = o.chain?.expiries ?? []
        return Menu(OptionDays.label(l.expiry)) {
            ForEach(exps, id: \.self) { e in
                Button("\(OptionDays.label(e))  ·  \(OptionDays.dte(e))d") { setExpiry(i, e) }
            }
        }
        .borderlessMenu().fixedSize().disabled(exps.isEmpty)
        .help("Expiry of this leg")
    }

    private func setExpiry(_ i: Int, _ e: Date) {
        let o = store.options
        guard o.strategy.legs.indices.contains(i) else { return }
        var leg = o.strategy.legs[i]
        leg.expiry = e
        // Priced again at the same strike: the chain's quote when it shows that expiry, else the model's price.
        o.strategy.legs[i] = StrategyBuild.settingStrike(leg, leg.strike, o.strategy, chain: o.chain, spot: o.spot, now: Date())
    }

    static func roundStrikes(around k: Double, spot: Double) -> [Double] { StrategyBuild.roundStrikes(around: k, spot: spot) }

    private func setStrike(_ i: Int, _ k: Double) {
        let o = store.options
        guard o.strategy.legs.indices.contains(i) else { return }
        o.strategy.legs[i] = StrategyBuild.settingStrike(o.strategy.legs[i], k, o.strategy, chain: o.chain, spot: o.spot, now: Date())
    }

    private func bump(_ i: Int, _ d: Int) {
        let o = store.options
        guard o.strategy.legs.indices.contains(i) else { return }
        o.strategy.legs[i].quantity = StrategyBuild.bumped(o.strategy.legs[i].quantity, o.strategy.legs[i].kind, by: d)
    }

    private func controls(_ o: OptionsState, _ a: StrategyAnalysis) -> some View {
        let maxDays = max(Double(OptionDays.dte(a.expiry ?? Date())), 0)
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("Date").foregroundStyle(.secondary).frame(minWidth: 64, alignment: .leading)
                Slider(value: Binding(get: { min(o.daysForward, maxDays) }, set: { o.daysForward = $0.rounded() }), in: 0...max(maxDays, 1))
                Text(o.daysForward == 0 ? "Today" : OptionDays.label(o.evaluationDate)).monospacedDigit().lineLimit(1).frame(width: 70, alignment: .trailing)
            }
            HStack {
                Text("IV change").foregroundStyle(.secondary).lineLimit(1).fixedSize().frame(minWidth: 64, alignment: .leading)
                Slider(value: Binding(get: { o.ivShift }, set: { o.ivShift = ($0 * 20).rounded() / 20 }), in: -0.5...0.5)
                // "0%" for none, never "-0%" (the core's iv_shift_text).
                let pct = (o.ivShift * 100).rounded()
                Text(pct == 0 ? "0%" : (pct < 0 ? "−" : "+") + String(format: "%.0f%%", abs(pct))).monospacedDigit().frame(width: 70, alignment: .trailing)
            }
        }
        .font(.callout)
    }

    private func stats(_ a: StrategyAnalysis, _ o: OptionsState) -> some View {
        let money: (Double?) -> String = { v in v.map { String(format: "%@$%@", $0 < 0 ? "−" : "", compactMoney(abs($0))) } ?? "Unlimited" }
        return Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 5) {
            GridRow {
                stat(a.cost >= 0 ? "Net debit" : "Net credit", money(abs(a.cost)))
                stat("Prob. of profit", a.probProfit.map { String(format: "%.0f%%", $0 * 100) } ?? "–")
            }
            GridRow {
                stat("Max profit", money(a.maxProfit), color: Color(hex: "#089981"))
                stat("Max loss", money(a.maxLoss), color: Color(hex: "#F23645"))
            }
            GridRow {
                stat("Breakevens", a.breakevens.isEmpty ? "None" : a.breakevens.map { fmt($0) }.joined(separator: ", "))
                    .gridCellColumns(2)
            }
            Divider().gridCellColumns(2)
            GridRow {
                stat("Delta", String(format: "%.2f", a.greeks.delta))
                stat("Gamma", String(format: "%.4f", a.greeks.gamma))
            }
            GridRow {
                stat("Theta / day", money(a.greeks.theta))
                stat("Vega / vol pt", money(a.greeks.vega))
            }
            GridRow {
                stat("Rho / rate pt", money(a.greeks.rho))
                Color.clear.frame(height: 1)
            }
            Text("Position greeks in dollars per contract set (× \(Int(o.strategy.multiplier))). \(o.strategy.model == .black76 ? "Black-76" : "Black-Scholes") at \(String(format: "%.2f%%", o.strategy.rate * 100)) risk-free; probability log-normal at the legs' average IV.")
                .font(.caption2).foregroundStyle(.secondary).gridCellColumns(2)
        }
        .font(.callout)
    }

    private func stat(_ title: String, _ value: String, color: Color = .primary) -> some View {
        HStack { Text(title).foregroundStyle(.secondary); Spacer(); Text(value).monospacedDigit().foregroundStyle(color) }
            .frame(minWidth: Platform.isPhone ? 0 : 190)
    }
}

/// "1234.56" under 100 000, "123.5K" above (options_view.rs).
func compactMoney(_ v: Double) -> String { (RustCore.call("optMoney", ["v": RustCore.hex(v)])?["money"] as? String) ?? "" }

/// Payoff axis labels: "−1.2K", "350.00".
func compactSigned(_ v: Double) -> String { (RustCore.call("optMoney", ["v": RustCore.hex(v)])?["signed"] as? String) ?? "" }

// MARK: - Payoff diagram

/// Payoff diagram. Zoom like the main chart: scroll or pinch zooms the price range around the cursor, horizontal
/// scroll or a drag pans, a drag on the price axis zooms it, a drag on the P&L axis scales P&L (else it fits the
/// visible curves), double-click resets. The zoom is kept on the strategy (`PayoffView`).
struct PayoffChart: View {
    let analysis: StrategyAnalysis
    let spot: Double
    var view: PayoffView? = nil
    var onView: (PayoffView?) -> Void = { _ in }
    @StateVar private var hover: CGPoint?
    @StateVar private var drag: (start: PayoffView, mode: DragMode)?
    @StateVar private var pinch: PayoffView?
    @StateVar private var box = Box()
    enum DragMode { case pan, priceAxis, pnlAxis }
    /// What the scroll monitor needs from the last layout.
    final class Box { var rect = CGRect.zero; var x0 = 0.0, x1 = 1.0, lo = 0.0, hi = 1.0; var hover: CGPoint?; var monitor: Any?; var zoom: ((Double, Double) -> Void)?; var pan: ((Double) -> Void)? }

    /// Zoom the price range by `factor` (<1 zooms in) around `price`.
    private func zoom(_ factor: Double, at price: Double, from v: PayoffView) {
        onView(PayoffMath.zoomed(v, factor, at: price, spot: spot))
    }

    var body: some View {
        GeometryReader { geo in
            let a = analysis
            let rect = CGRect(x: 52, y: 8, width: geo.size.width - 60, height: geo.size.height - 30)
            let (lo, hi) = PayoffMath.pnlRange(a, view: view)
            let x0 = a.prices.first ?? 0, x1 = a.prices.last ?? 1
            let current = PayoffView(lo: x0, hi: x1, pnlLo: view?.pnlLo, pnlHi: view?.pnlHi)
            let _ = { box.rect = rect; box.x0 = x0; box.x1 = x1; box.lo = lo; box.hi = hi
                      box.zoom = { f, px in zoom(f, at: px, from: current) }
                      box.pan = { dp in onView(PayoffMath.panned(current, by: dp, spot: spot)) } }()
            let fx: (Double) -> CGFloat = { rect.minX + CGFloat(($0 - x0) / max(x1 - x0, 1e-9)) * rect.width }
            let fy: (Double) -> CGFloat = { rect.maxY - CGFloat(($0 - lo) / max(hi - lo, 1e-9)) * rect.height }
            Canvas { ctx, _ in
                let green = Color(hex: "#089981"), red = Color(hex: "#F23645")
                // Profit / loss areas under the expiry curve.
                for (positive, color) in [(true, green), (false, red)] {
                    var p = Path()
                    p.move(to: CGPoint(x: fx(x0), y: fy(0)))
                    for (x, y) in zip(a.prices, a.atExpiry) { p.addLine(to: CGPoint(x: fx(x), y: fy(positive ? max(y, 0) : min(y, 0)))) }
                    p.addLine(to: CGPoint(x: fx(x1), y: fy(0))); p.closeSubpath()
                    ctx.fill(p, with: .color(color.opacity(0.12)))
                }
                // Grid and labels
                // Round tick values on both axes.
                let ticks = PayoffMath.ticks(lo: lo, hi: hi, x0: x0, x1: x1)
                for (v, label) in ticks.ys {
                    var g = Path(); g.move(to: CGPoint(x: rect.minX, y: fy(v))); g.addLine(to: CGPoint(x: rect.maxX, y: fy(v)))
                    ctx.stroke(g, with: .color(.secondary.opacity(0.12)), lineWidth: 0.5)
                    ctx.draw(Text(label).font(.system(size: 9)).foregroundColor(.secondary), at: CGPoint(x: rect.minX - 4, y: fy(v)), anchor: .trailing)
                }
                for (x, label) in ticks.xs {
                    ctx.draw(Text(label).font(.system(size: 9)).foregroundColor(.secondary), at: CGPoint(x: fx(x), y: rect.maxY + 4), anchor: .top)
                }
                var zero = Path(); zero.move(to: CGPoint(x: rect.minX, y: fy(0))); zero.addLine(to: CGPoint(x: rect.maxX, y: fy(0)))
                ctx.stroke(zero, with: .color(.secondary.opacity(0.6)), lineWidth: 1)
                // Spot
                if spot > x0, spot < x1 {
                    var s = Path(); s.move(to: CGPoint(x: fx(spot), y: rect.minY)); s.addLine(to: CGPoint(x: fx(spot), y: rect.maxY))
                    ctx.stroke(s, with: .color(.accentColor.opacity(0.6)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                }
                // Curves: on the chosen date (dashed orange), at expiry (solid).
                func line(_ ys: [Double]) -> Path {
                    var p = Path()
                    for (i, (x, y)) in zip(a.prices, ys).enumerated() {
                        let pt = CGPoint(x: fx(x), y: fy(y))
                        if i == 0 { p.move(to: pt) } else { p.addLine(to: pt) }
                    }
                    return p
                }
                ctx.stroke(line(a.atDate), with: .color(Color(hex: "#EE8E3C")), style: StrokeStyle(lineWidth: 1.6, dash: [5, 3]))
                ctx.stroke(line(a.atExpiry), with: .color(.primary), lineWidth: 1.8)
                for b in a.breakevens where b > x0 && b < x1 {
                    ctx.fill(Path(ellipseIn: CGRect(x: fx(b) - 3, y: fy(0) - 3, width: 6, height: 6)), with: .color(.primary))
                }
                // Hover readout
                if let h = hover, rect.contains(h) {
                    let readout = PayoffMath.readout(a, fraction: Double((h.x - rect.minX) / rect.width))
                    var v = Path(); v.move(to: CGPoint(x: h.x, y: rect.minY)); v.addLine(to: CGPoint(x: h.x, y: rect.maxY))
                    ctx.stroke(v, with: .color(.secondary.opacity(0.5)), lineWidth: 1)
                    let txt = Text(readout)
                        .font(.system(size: 10).monospacedDigit())
                    ctx.draw(txt, at: CGPoint(x: rect.minX + 6, y: rect.minY + 2), anchor: .topLeading)
                }
            }
            .onContinuousHover { phase in
                if case .active(let p) = phase { hover = p } else { hover = nil }
                box.hover = hover
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 2)
                .onChanged { g in
                    if drag == nil {
                        let p = g.startLocation
                        let mode: DragMode = p.x < rect.minX ? .pnlAxis : p.y > rect.maxY ? .priceAxis : .pan
                        drag = (current, mode)
                    }
                    guard let (v, mode) = drag else { return }
                    let w = max(rect.width, 1), h = max(rect.height, 1)
                    switch mode {
                    case .pan:
                        onView(PayoffMath.dragged(v, dx: Double(g.translation.width / w), dy: Double(g.translation.height / h), spot: spot))
                    case .priceAxis:
                        // Drag right to zoom in, left to zoom out, around the middle.
                        onView(PayoffMath.priceAxisDragged(v, Double(g.translation.width), spot: spot))
                    case .pnlAxis:
                        // Drag down to squeeze (show more P&L), up to stretch.
                        onView(PayoffMath.pnlAxisDragged(v, Double(g.translation.height), lo: lo, hi: hi, spot: spot))
                    }
                }
                .onEnded { _ in drag = nil })
            .simultaneousGesture(MagnifyGesture()
                .onChanged { g in
                    if pinch == nil { pinch = current }
                    guard let v = pinch else { return }
                    onView(PayoffMath.pinched(v, Double(g.magnification), fraction: Double((g.startLocation.x - rect.minX) / max(rect.width, 1)), spot: spot))
                }
                .onEnded { _ in pinch = nil })
            .onTapGesture(count: 2) { onView(nil) }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("payoffChart")
        }
        .onAppear(perform: installScroll)
        .onDisappear(perform: removeScroll)
        .overlay(alignment: .bottomTrailing) {
            HStack(spacing: 10) {
                HStack(spacing: 3) { Rectangle().fill(.primary).frame(width: 14, height: 2); Text("At expiry") }
                HStack(spacing: 3) { Rectangle().fill(Color(hex: "#EE8E3C")).frame(width: 14, height: 2); Text("On date") }
            }
            .font(.caption2).foregroundStyle(.secondary).padding(.trailing, 8).padding(.bottom, 26)
        }
    }

    /// Scroll wheel / trackpad over the chart, the same directions as the main chart: vertical zooms around the
    /// cursor (up zooms in), horizontal pans.
    private func installScroll() {
        #if os(macOS)
        guard box.monitor == nil else { return }
        let b = box
        b.monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { e in
            guard let h = b.hover, b.rect.contains(h), e.window?.identifier?.rawValue != "chartizer.settings" else { return e }
            let s = PayoffMath.scrolled(dx: Double(e.scrollingDeltaX), dy: Double(e.scrollingDeltaY), precise: e.hasPreciseScrollingDeltas,
                                        fraction: Double((h.x - b.rect.minX) / max(b.rect.width, 1)), width: Double(b.rect.width), x0: b.x0, x1: b.x1)
            if let dp = s.pan { b.pan?(dp) } else if let z = s.zoom { b.zoom?(z.factor, z.price) }
            return nil
        }
        #endif
    }
    private func removeScroll() {
        #if os(macOS)
        if let m = box.monitor { NSEvent.removeMonitor(m); box.monitor = nil }
        #endif
    }
}

/// The payoff chart's numbers: the P&L range, round ticks with their labels, the hover readout, and the zoom after
/// a scroll, drag or pinch (PayoffView.clamped keeps it sane).
enum PayoffMath {
    /// Visible P&L range: the user's, or fitted to the curves (always including zero). Per frame: a direct C call.
    static func pnlRange(_ a: StrategyAnalysis, view: PayoffView?) -> (Double, Double) {
        var out = [-1.0, 1.0]
        let pl = view?.pnlLo, ph = view?.pnlHi
        let has: Int32 = pl != nil && ph != nil ? 1 : 0
        a.atExpiry.withUnsafeBufferPointer { e in
            a.atDate.withUnsafeBufferPointer { d in
                out.withUnsafeMutableBufferPointer { o in
                    cz_payoff_range(e.baseAddress, e.count, d.baseAddress, d.count, has, pl ?? 0, ph ?? 0, o.baseAddress)
                }
            }
        }
        return (out[0], out[1])
    }

    private static func text(_ p: UnsafeMutablePointer<CChar>?) -> String {
        guard let p else { return "" }
        defer { cz_free(p) }
        return String(cString: p)
    }

    /// Round tick values on both axes, with their labels.
    static func ticks(lo: Double, hi: Double, x0: Double, x1: Double) -> (ys: [(Double, String)], xs: [(Double, String)]) {
        let lines = text(cz_payoff_ticks(lo, hi, x0, x1)).split(separator: "\n", omittingEmptySubsequences: true)
        var ys: [(Double, String)] = [], xs: [(Double, String)] = []
        var prices = false
        for l in lines {
            if l == "|" { prices = true; continue }
            let parts = l.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
            guard parts.count == 2, let bits = UInt64(parts[0], radix: 16) else { continue }
            let tick = (Double(bitPattern: bits), String(parts[1]))
            if prices { xs.append(tick) } else { ys.append(tick) }
        }
        return (ys, xs)
    }

    /// The readout at `fraction` of the width: price, P&L at expiry and on the date at the nearest curve point.
    static func readout(_ a: StrategyAnalysis, fraction: Double) -> String {
        let n = min(a.prices.count, a.atExpiry.count, a.atDate.count)
        return a.prices.withUnsafeBufferPointer { p in
            a.atExpiry.withUnsafeBufferPointer { e in
                a.atDate.withUnsafeBufferPointer { d in text(cz_payoff_readout(p.baseAddress, e.baseAddress, d.baseAddress, n, fraction)) }
            }
        }
    }

    static func view(_ r: [String: Any]?) -> PayoffView? {
        guard let v = r?["view"] as? [String: Any], let lo = RustCore.num(v["lo"]), let hi = RustCore.num(v["hi"]) else { return nil }
        return PayoffView(lo: lo, hi: hi, pnlLo: RustCore.num(v["pl"]), pnlHi: RustCore.num(v["ph"]))
    }

    private static func call(_ op: String, _ v: PayoffView, spot: Double, _ extra: [String: Double]) -> PayoffView {
        let o: (Double?) -> Any = { $0.map(RustCore.hex) ?? NSNull() }
        var a: [String: Any] = ["op": op, "spot": RustCore.hex(spot)]
        a["view"] = ["lo": RustCore.hex(v.lo), "hi": RustCore.hex(v.hi), "pl": o(v.pnlLo), "ph": o(v.pnlHi)] as [String: Any]
        for (k, x) in extra { a[k] = RustCore.hex(x) }
        return view(RustCore.call("optPayoff", a)) ?? v
    }

    /// The price range zoomed by `factor` (<1 zooms in) around `price`.
    static func zoomed(_ v: PayoffView, _ factor: Double, at price: Double, spot: Double) -> PayoffView {
        call("zoom", v, spot: spot, ["factor": factor, "price": price])
    }

    /// The price range moved by `dp`.
    static func panned(_ v: PayoffView, by dp: Double, spot: Double) -> PayoffView { call("pan", v, spot: spot, ["dp": dp]) }

    /// A drag on the plot by `dx`, `dy` (fractions of its size): the price range moves, and the P&L range when set.
    static func dragged(_ v: PayoffView, dx: Double, dy: Double, spot: Double) -> PayoffView { call("drag", v, spot: spot, ["dx": dx, "dy": dy]) }

    /// A drag along the price axis by `dx` points: right zooms in, left out, around the middle.
    static func priceAxisDragged(_ v: PayoffView, _ dx: Double, spot: Double) -> PayoffView { call("priceAxis", v, spot: spot, ["dx": dx]) }

    /// A drag along the P&L axis by `dy` points: down squeezes (more P&L shown), up stretches. `lo`, `hi`: the range
    /// shown now.
    static func pnlAxisDragged(_ v: PayoffView, _ dy: Double, lo: Double, hi: Double, spot: Double) -> PayoffView {
        call("pnlAxis", v, spot: spot, ["dy": dy, "lo": lo, "hi": hi])
    }

    /// A pinch by `magnification` started at `fraction` of the width.
    static func pinched(_ v: PayoffView, _ magnification: Double, fraction: Double, spot: Double) -> PayoffView {
        call("pinch", v, spot: spot, ["m": magnification, "fraction": fraction])
    }

    /// The scroll wheel / trackpad at `fraction` of the width: horizontal pans by a price distance, vertical zooms
    /// (factor, around a price; up zooms in).
    static func scrolled(dx: Double, dy: Double, precise: Bool, fraction: Double, width: Double, x0: Double, x1: Double)
        -> (pan: Double?, zoom: (factor: Double, price: Double)?) {
        var a: [String: Any] = ["op": "scroll", "dx": RustCore.hex(dx), "dy": RustCore.hex(dy), "precise": precise, "fraction": RustCore.hex(fraction)]
        a["width"] = RustCore.hex(width); a["x0"] = RustCore.hex(x0); a["x1"] = RustCore.hex(x1)
        let r = RustCore.call("optPayoff", a)
        let z = r?["zoom"] as? [Any]
        let zoom: (factor: Double, price: Double)? = z.flatMap { z in
            guard z.count == 2, let f = RustCore.num(z[0]), let p = RustCore.num(z[1]) else { return nil }
            return (f, p)
        }
        return (RustCore.num(r?["pan"]), zoom)
    }
}

/// The line between the chain and the strategy builder: drag it to give either more room (Mac).
struct StrategyDivider: View {
    @Binding var width: Double
    var onEnd: () -> Void
    @StateVar private var start: Double?
    var body: some View {
        Divider()
            .overlay {
                Color.clear.frame(width: 9).contentShape(Rectangle())
                    #if os(macOS)
                    .onHover { inside in if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() } }
                    #endif
                    .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .global)
                        .onChanged { g in
                            let s = start ?? width
                            if start == nil { start = width }
                            width = min(max(s - g.translation.width, 320), 760)
                        }
                        .onEnded { _ in start = nil; onEnd() })
            }
            .help("Drag to resize the chain and the strategy")
    }
}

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
        .accessibilityLabel("Options chain")
    }
}
