import SwiftUI

// Chartizer for iPhone and iPad. The data feeds, store, charts, financials, options and curves are the Mac app's
// (Sources/ChartizerCore); this file is the phone's shell: a tab bar with Watchlists, Chart, Search and Settings.

@main
struct ChartizerMobileApp: App {
    @StateVar private var store = Store()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            MobileRoot()
                .environment(store)
                // Match system leaves the scheme to the system (SystemAppearanceReader reads it); otherwise the theme's.
                .modifier(SystemAppearanceReader(store: store))
                .modifier(UserFileNotices())
                .modifier(BrokerReconnectPrompt(store: store))
                .preferredColorScheme(ThemeState.shared.followsSystem ? nil : ThemeState.shared.current.dark ? .dark : .light)
                .onAppear { store.ensureWindow(Store.mainWindowID); CloudSync.shared.start(store: store); store.writeSelfTestIfAsked(); UITestProbe.start(store) }
                .onChange(of: phase) { _, p in if p == .active, CloudSync.shared.enabled { CloudSync.shared.syncNow() } }
        }
    }
}

enum MobileTab: Hashable { case watchlists, chart, search, settings }

struct MobileRoot: View {
    @Environment(Store.self) private var store
    @StateVar private var tab: MobileTab = {
        switch ProcessInfo.processInfo.environment["CHARTIZER_TAB"] {
        case "chart": .chart
        case "search": .search
        case "settings": .settings
        default: .watchlists
        }
    }()

    var body: some View {
        TabView(selection: $tab) {
            WatchlistsTab(openChart: { tab = .chart })
                .tabItem { Label("Watchlists", systemImage: "list.bullet") }.tag(MobileTab.watchlists)
            ChartTab(openSearch: { tab = .search })
                .tabItem { Label("Chart", systemImage: "chart.xyaxis.line") }.tag(MobileTab.chart)
            SearchTab(openChart: { tab = .chart })
                .tabItem { Label("Search", systemImage: "magnifyingglass") }.tag(MobileTab.search)
            MobileSettings()
                .tabItem { Label("Settings", systemImage: "gearshape") }.tag(MobileTab.settings)
        }
        .minimizingTabBarOnScroll()
        // "Open Settings → Data Sources" from the Reconnect bar (a broker whose new token or keys go in Settings).
        .onChange(of: store.settingsOpenRequest) { _, _ in tab = .settings }
    }
}

private extension View {
    /// iOS 26: the glass tab bar shrinks while a list scrolls down, as in Music and News.
    @ViewBuilder func minimizingTabBarOnScroll() -> some View {
        if #available(iOS 26, *) { self.tabBarMinimizeBehavior(.onScrollDown) } else { self }
    }
}

// MARK: - Watchlists

struct WatchlistsTab: View {
    @Environment(Store.self) private var store
    let openChart: () -> Void
    @StateVar private var newList = false
    @StateVar private var newSection = false
    /// The new section goes right above this ticker (the row menu's "Add Section Above…", as on the Mac).
    @StateVar private var sectionBefore: String?
    @StateVar private var name = ""
    @StateVar private var renameList = false
    @StateVar private var renamingSection: String?

    var body: some View {
        NavigationStack {
            let all = store.currentList?.symbols ?? []
            let visible: [(Int, String)] = {
                var out: [(Int, String)] = []
                var hidden = false
                for (i, s) in all.enumerated() {
                    if Watchlist.isHeader(s) { hidden = store.isCollapsed(String(s.dropFirst(3))); out.append((i, s)) }
                    else if !hidden { out.append((i, s)) }
                }
                return out
            }()
            ScrollViewReader { rows in
            List {
                if store.watchlists.count > 1 { listStrip.listRowInsets(EdgeInsets()).listRowSeparator(.hidden) }
                ForEach(visible, id: \.1) { _, sym in row(sym) }
                .onMove { from, to in
                    let src = IndexSet(from.map { visible[$0].0 })
                    let dst = to < visible.count ? visible[to].0 : all.count
                    store.moveSymbols(from: src, to: dst)
                }
            }
            .listStyle(.plain)
            // Debug: CHARTIZER_DO=…,edit opens the list in edit mode (reorder handles, delete buttons).
            .modifier(DebugEditMode())
            // Back on the list after picking a symbol elsewhere (Search, a typed ticker): show it, scrolling only as
            // far as needed (nothing if it's on screen).
            .onAppear { if let s = store.selectedSymbol, visible.contains(where: { $0.1 == s }) { rows.scrollTo(s) } }
            }
            .overlay {
                if all.isEmpty {
                    ContentUnavailableView("No symbols yet", systemImage: "list.bullet",
                                           description: Text("Find a symbol in Search, then add it to \(store.currentList?.name ?? "this list")."))
                }
            }
            .refreshable { await store.refreshQuotes() }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { menuItems }
            .sheet(isPresented: Bindable(store).flagColorsShown) { FlagColorsView().environment(store).presentationDetents([.medium, .large]) }
            .modifier(ListAlerts(store: store, name: $name, newList: $newList, renameList: $renameList, newSection: $newSection, sectionBefore: $sectionBefore, renamingSection: $renamingSection))
        }
    }

    @ToolbarContentBuilder private var menuItems: some ToolbarContent {
        ToolbarItem(placement: .principal) { listPicker }
        ToolbarItem(placement: .topBarLeading) { EditButton() }
        ToolbarItem(placement: .topBarTrailing) {
            Menu {
                UndoRedoItems()
                Button { name = ""; sectionBefore = nil; newSection = true } label: { Label("Add Section", systemImage: "rectangle.split.1x2") }
                Button { name = ""; newList = true } label: { Label("New Watchlist", systemImage: "plus.rectangle.on.rectangle") }
                if let l = store.currentList {
                    Button { name = l.name; renameList = true } label: { Label("Rename \(l.name)", systemImage: "pencil") }
                }
                if let l = store.currentList, store.watchlists.count > 1 {
                    Button(role: .destructive) { store.deleteList(l.id) } label: { Label("Delete \(l.name)", systemImage: "trash") }
                }
            } label: { Image(systemName: "ellipsis.circle").accessibilityLabel("Watchlist actions") }
        }
    }

    /// Every watchlist as a tab, like the Mac's tab strip; tap one to show it.
    private var listStrip: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(store.watchlists) { l in
                        let on = l.id == store.currentList?.id
                        Button { store.selectedListID = l.id } label: {
                            Text(l.name).font(.subheadline.weight(on ? .semibold : .regular))
                                .foregroundStyle(on ? Color.accentColor : .primary)
                                .padding(.horizontal, 12).padding(.vertical, 6)
                                .selectedHighlight(on)
                        }
                        .buttonStyle(.plain).id(l.id)
                    }
                }
                .padding(.horizontal, 12).padding(.vertical, 6)
            }
            .mask(EdgeFade())
            .onAppear { if let id = store.currentList?.id { proxy.scrollTo(id, anchor: .center) } }
            .onChange(of: store.selectedListID) { _, id in
                if let id { withAnimation { proxy.scrollTo(id, anchor: .center) } }
            }
        }
    }

    private var listPicker: some View {
        Menu {
            ForEach(store.watchlists) { l in
                MenuChoice(l.name, selected: l.id == store.currentList?.id) { store.selectedListID = l.id }
            }
        } label: {
            HStack(spacing: 4) {
                Text(store.currentList?.name ?? "Watchlist").font(.headline)
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
    }

    @ViewBuilder private func row(_ sym: String) -> some View {
        if Watchlist.isHeader(sym) {
            sectionRow(String(sym.dropFirst(3)))
        } else {
            symbolRow(sym)
        }
    }

    /// A section header: tap to fold it; long-press to rename or remove it.
    private func sectionRow(_ sec: String) -> some View {
        Button { store.toggleCollapsed(sec) } label: {
            HStack {
                Image(systemName: store.isCollapsed(sec) ? "chevron.right" : "chevron.down").font(.caption2.weight(.bold))
                Text(sec).font(.caption.weight(.semibold))
                Spacer()
            }
            .foregroundStyle(.secondary)
        }
        .listRowBackground(Color.secondary.opacity(0.06))
        .contextMenu {
            Button { name = sec; renamingSection = sec } label: { Label("Rename Section", systemImage: "pencil") }
            Button { store.editCurrentList { $0.removeSection(sec) } } label: { Label("Remove Section, Keep Tickers", systemImage: "rectangle.badge.minus") }
            Button(role: .destructive) { store.editCurrentList { $0.deleteSectionAndTickers(sec) } } label: {
                Label("Delete Section and Tickers", systemImage: "trash")
            }
        }
    }

    /// A symbol's row: opens its chart; swipe to remove; long-press for its menu.
    private func symbolRow(_ sym: String) -> some View {
        Button { store.selectedSymbol = sym; openChart() } label: { MobileWatchRow(symbol: sym, cell: store.cell(sym)) }
            .buttonStyle(.plain)
            .id(sym)
            // The app's soft selected highlight, as on the Mac.
            .listRowBackground(Capsule().fill(store.selectedSymbol == sym ? Color.accentColor.opacity(0.22) : .clear)
                .padding(.horizontal, 6).padding(.vertical, 2))
            .swipeActions {
                if store.currentList?.isPortfolios != true {
                    Button(role: .destructive) { store.removeSymbol(sym) } label: { Label("Remove", systemImage: "trash") }
                }
            }
            .contextMenu { rowMenu(sym) }
    }

    @ViewBuilder private func rowMenu(_ sym: String) -> some View {
        Button { store.selectedSymbol = sym; openChart() } label: { Label("Open Chart", systemImage: "chart.xyaxis.line") }
        Button { store.addCompare(sym) } label: { Label("Compare with Current Chart", systemImage: "plus.forwardslash.minus") }
        FlagMenuItems(symbol: sym)
        if store.currentList?.isPortfolios == true {
            // The Portfolios list follows the saved portfolios: they're edited in their panel.
            Button { store.selectedSymbol = sym; openChart(); store.panelRequest = PanelRequest(name: "portfolio") } label: {
                Label("Edit Portfolio…", systemImage: "briefcase")
            }
        } else if let l = store.currentList {
            if !ContractChoices.of(sym).isEmpty {
                Menu { ContractMenuItems(symbol: sym) { store.switchContract(row: sym, to: $0) } } label: {
                    Label("Contract", systemImage: "calendar")
                }
            }
            if !l.sections.isEmpty {
            let here = l.section(of: sym)
            Menu {
                if here != nil { Button("No section (top)") { store.editCurrentList { $0.move(sym, toSection: nil) } } }
                ForEach(l.sections.filter { $0 != here }, id: \.self) { sec in
                    Button(sec) { store.editCurrentList { $0.move(sym, toSection: sec) } }
                }
            } label: { Label("Move to Section", systemImage: "arrow.right.square") }
            }
            Button { name = ""; sectionBefore = sym; newSection = true } label: { Label("Add Section Above…", systemImage: "rectangle.split.1x2") }
        }
        if store.currentList?.isPortfolios != true {
            Button(role: .destructive) { store.removeSymbol(sym) } label: { Label("Remove", systemImage: "trash") }
        }
    }
}

/// The watchlist tab's name prompts: new / rename watchlist, rename / new section.
private struct ListAlerts: ViewModifier {
    let store: Store
    @Binding var name: String
    @Binding var newList: Bool
    @Binding var renameList: Bool
    @Binding var newSection: Bool
    @Binding var sectionBefore: String?
    @Binding var renamingSection: String?

    func body(content: Content) -> some View {
        content
        .alert("New Watchlist", isPresented: $newList) {
            TextField("Name", text: $name)
            Button("Create") { if !name.isEmpty { store.addList(name) } }
            Button("Cancel", role: .cancel) {}
    }
    .alert("Rename Watchlist", isPresented: $renameList) {
        TextField("Name", text: $name)
        Button("Rename") { if !name.isEmpty, let id = store.currentList?.id { store.renameList(id, to: name) } }
        Button("Cancel", role: .cancel) {}
    }
    .alert("Rename Section", isPresented: Binding(get: { renamingSection != nil }, set: { if !$0 { renamingSection = nil } })) {
        TextField("Name", text: $name)
        Button("Rename") { if let old = renamingSection, !name.isEmpty { store.editCurrentList { $0.renameSection(old, to: name) } } }
        Button("Cancel", role: .cancel) {}
    }
    .alert("New Section", isPresented: $newSection) {
        TextField("Name", text: $name)
        Button("Add") { let n = name, b = sectionBefore; if !n.isEmpty { store.editCurrentList { $0.addSection(n, before: b) } } }
        Button("Cancel", role: .cancel) {}
    }
    }
}

struct MobileWatchRow: View {
    @Environment(Store.self) private var store
    let symbol: String
    let cell: QuoteCell

    var body: some View {
        let q = cell.quote
        HStack(spacing: 10) {
            TickerLogo(symbol: symbol, size: 28)
                .overlay(alignment: .leading) { FlagMarker(symbol: symbol, height: 22).offset(x: -8) }
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 4) {
                    Text(SymbolMap.display(symbol)).font(.body.weight(.semibold)).lineLimit(1)
                    DelayBadge(symbol: symbol)
                }
                Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 8)
            VStack(alignment: .trailing, spacing: 1) {
                Text(q.map { fmt($0.price) } ?? "–").font(.body.monospacedDigit()).tickFlash(cell.flash)
                if let q, let e = q.ext, let l = q.extLabel {
                    // "post 814.25" under the price; its move against the day's close under the day's change.
                    Text("\(l) \(fmt(e))").foregroundStyle(.secondary).font(.caption.monospacedDigit()).lineLimit(1)
                }
            }
            // As on the Mac: the change as plain green / red text (only the price flashes, in its pill).
            VStack(alignment: .trailing, spacing: 1) {
                Text(q.map { String(format: "%+.2f%%", $0.changePercent) } ?? "")
                    .font(.body.monospacedDigit())
                    .foregroundStyle((q?.change ?? 0) >= 0 ? Color(hex: "#089981") : Color(hex: "#F23645"))
                if let q, q.ext != nil, q.extLabel != nil {
                    Text(String(format: "%+.2f%%", q.extChangePercent ?? 0)).font(.caption.monospacedDigit())
                        .foregroundStyle((q.extChangePercent ?? 0) >= 0 ? Color(hex: "#089981") : Color(hex: "#F23645"))
                }
            }
            .lineLimit(1).minimumScaleFactor(0.7)
            .frame(width: 76, alignment: .trailing)
        }
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }

    private var subtitle: String {
        if let f = FuturesInfo.of(symbol), store.showFuturesNames { return f.label }
        if let e = Expr.parse(symbol), e.orderedSymbols.count > 1 { return "Spread" }
        return SymbolNames.shared.legendLabel(symbol) ?? ""
    }
}

// MARK: - Chart

struct ChartTab: View {
    @Environment(Store.self) private var store
    var openSearch: () -> Void = {}
    @StateVar private var sheet: MobileSheet?
    @StateVar private var timeframesShown = false
    @StateVar private var layoutName: LayoutMenu.NameEdit?
    // Debug hook: CHARTIZER_DO with tool:… or magnet opens the drawing tools (Store applies the actions).
    @StateVar private var drawing = ProcessInfo.processInfo.environment["CHARTIZER_DO"].map { $0.contains("tool:") || $0.contains("magnet") } ?? false
    @StateVar private var nameText = ""

    enum MobileSheet: String, Identifiable { case financials, curve, options, indicators, style, portfolio, screener, ma, study; var id: String { rawValue } }

    var body: some View {
        @Bindable var store = store
        NavigationStack {
            VStack(spacing: 0) {
                header
                HStack(spacing: 0) {
                    timeframes
                    // Undo / redo, shown only while there is something to undo or redo.
                    if store.canUndo || store.canRedo {
                        HStack(spacing: 0) {
                            Button { store.undoUserChange() } label: { Image(systemName: "arrow.uturn.backward").frame(width: 34, height: 34) }
                                .disabled(!store.canUndo).accessibilityLabel("Undo")
                            Button { store.redoUserChange() } label: { Image(systemName: "arrow.uturn.forward").frame(width: 34, height: 34) }
                                .disabled(!store.canRedo).accessibilityLabel("Redo")
                        }
                        .font(.subheadline.weight(.semibold))
                        .buttonStyle(.plain)
                        .glassCapsule(interactive: true)
                        .padding(.trailing, 6).padding(.bottom, 6)
                        .transition(.opacity.combined(with: .scale(scale: 0.8)))
                    }
                    // Drawing tools: a glass button beside the timeframes.
                    Button { withAnimation(.snappy(duration: 0.2)) { drawing.toggle(); if !drawing { store.activeTool = nil } } } label: {
                        Image(systemName: "pencil.tip.crop.circle").font(.title3)
                            .foregroundStyle(drawing ? Color.accentColor : .primary)
                            .frame(width: 40, height: 34)
                    }
                    .buttonStyle(.plain)
                    .glassCapsule(interactive: true)
                    .padding(.trailing, 10).padding(.bottom, 6)
                    .accessibilityLabel(drawing ? "Hide drawing tools" : "Drawing tools")
                }
                Divider()
                ChartGridView(windowID: Store.mainWindowID)
                    // Over the chart's bottom edge, above the time axis and its time zone corner: the data source on
                    // the left (always: SourceLabel, the core's rule; it gives way to the scale switches when narrow),
                    // the scale switches on the right, on glass.
                    .overlayPreferenceValue(SourceLabelBottomKey.self, alignment: .bottom) { bottom in
                        HStack(alignment: .bottom, spacing: 8) {
                            // A grid's charts each show their own (GridCellView.sourceTag).
                            if let sym = store.selectedSymbol, SourceLabel.text(sym) != nil,
                               (store.chartWindows.first { $0.id == Store.mainWindowID }?.cells.count ?? 1) <= 1 {
                                HStack(spacing: 6) {
                                    BrokerWarning()
                                    SourceLabel(symbol: sym).foregroundStyle(.secondary)
                                }
                                    .font(.caption2).padding(.horizontal, 8).padding(.vertical, 3).glassCapsule()
                                    .accessibilityIdentifier("sourceLabel")
                            }
                            Spacer(minLength: 0)
                            ScaleControls(compact: true).fixedSize()
                        }
                        // Above the price pane's bottom (its indicator panes and time axis) and the lowest row of
                        // dividend / earnings bubbles (SourceLabelBottomKey; 46 pt before the chart reports it).
                        .padding(10).padding(.bottom, max((bottom ?? 46) - 10, 0))
                    }
                    .overlay(alignment: .top) { if drawing { MobileDrawingBar(close: { drawing = false }).padding(.top, 6) } }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.hidden, for: .navigationBar)
            .sheet(isPresented: $timeframesShown) { TimeframeEditor().environment(store) }
            .sheet(item: $sheet) { s in
                NavigationStack {
                    Group {
                        if let sym = store.selectedSymbol {
                            switch s {
                            case .financials: FinancialsView(symbol: sym)
                            case .curve: FuturesCurveView(symbol: sym)
                            case .options: OptionsView(symbol: sym)
                            case .indicators: IndicatorPicker()
                            case .style: ScrollView { ChartStyleSettings() }
                                    // Debug: CHARTIZER_SCROLL=bottom shows the end of the sheet.
                                    .defaultScrollAnchor(ProcessInfo.processInfo.environment["CHARTIZER_SCROLL"] == "bottom" ? .bottom : .top)
                            case .portfolio: PortfolioView()
                            case .screener: ScreenerView()
                            // Debug-only entries (CHARTIZER_SHEET=ma|study): the Indicators sheet's pages, opened directly.
                            case .ma:
                                MovingAverageEditor(isHidden: { store.hiddenSeries.contains("ma:\($0)") }, toggleHidden: { store.toggleHidden("ma:\($0)") })
                                    .navigationTitle("Moving Averages").navigationBarTitleDisplayMode(.inline)
                            case .study:
                                if let st = store.studies.first {
                                    StudySettings(id: st.id).frame(maxWidth: .infinity)
                                        .navigationTitle(st.title).navigationBarTitleDisplayMode(.inline)
                                }
                            }
                        }
                    }
                    .environment(store)
                }
                .presentationDragIndicator(.visible)
                // iPad: the chain, statements and curve need the room of a page sheet, not a narrow form.
                .modifier(PageSheetSizing())
            }
            .alert(layoutName?.rename == nil ? "Save layout as" : "Rename layout",
                   isPresented: Binding(get: { layoutName != nil }, set: { if !$0 { layoutName = nil } })) {
                TextField("Layout name", text: $nameText)
                Button("Save") {
                    let n = nameText.trimmingCharacters(in: .whitespaces)
                    if !n.isEmpty { if let id = layoutName?.rename { store.renameLayout(id, to: n) } else { store.saveLayoutAs(n) } }
                }
                Button("Cancel", role: .cancel) {}
            }
            .onChange(of: store.panelRequest) { _, r in
                if let r { sheet = MobileSheet(rawValue: r.name) }
            }
            .task {
                // Debug: CHARTIZER_SHEET=options|financials|curve opens that panel for screenshots.
                // Debug: CHARTIZER_STUDIES=VWAP,RSI adds those indicators (by short name) first; Vol / MA add the volume /
                // the moving averages back, -Vol / -MA remove them.
                if let list = ProcessInfo.processInfo.environment["CHARTIZER_STUDIES"] {
                    for n in list.split(separator: ",") {
                        let l = n.lowercased()
                        if l == "-vol" { store.removeBuiltin("volume") } else if l == "-ma" { store.removeBuiltin("ma") }
                        else if l == "vol" { store.addBuiltin("volume") } else if l == "ma" { store.addBuiltin("ma") }
                        else if let k = StudyKind.allCases.first(where: { $0.short.lowercased() == n.lowercased() || $0.rawValue.lowercased() == n.lowercased() }) { store.addStudy(k) }
                    }
                }
                // Debug: CHARTIZER_COMPARE=MSFT,QQQ compares those with the chart.
                for c in (ProcessInfo.processInfo.environment["CHARTIZER_COMPARE"] ?? "").split(separator: ",") { store.addCompare(String(c)) }
                if let name = ProcessInfo.processInfo.environment["CHARTIZER_SHEET"] {
                    try? await Task.sleep(for: .seconds(2))
                    sheet = MobileSheet(rawValue: name)
                }
            }
        }
    }

    private var header: some View {
        let sym = store.selectedSymbol ?? ""
        return HStack(spacing: 10) {
            TickerLogo(symbol: sym, size: 30)
            VStack(alignment: .leading, spacing: 1) {
                if ContractChoices.of(sym).isEmpty {
                    Text(SymbolMap.display(sym)).font(.headline).lineLimit(1)
                } else {
                    // A future: a tap on its symbol lists the other contracts.
                    Menu {
                        ContractMenuItems(symbol: sym) { store.selectedSymbol = $0 }
                    } label: {
                        HStack(spacing: 4) {
                            Text(SymbolMap.display(sym)).font(.headline).lineLimit(1)
                            Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).foregroundStyle(.primary)
                    .accessibilityLabel("\(SymbolMap.display(sym)), switch contract").accessibilityIdentifier("contractMenu")
                }
                TopQuote(cell: store.cell(sym)).font(.caption)
            }
            Spacer()
            // The panels and the chart menu share one glass capsule, like a toolbar group.
            HStack(spacing: 16) {
            if CurveSpec.of(sym) != nil {
                Button { sheet = .curve } label: { Image(systemName: "chart.line.uptrend.xyaxis") }
            }
            if OptionVenue.of(sym) != .none {
                Button { sheet = .options } label: { OptionsChainIcon(size: 20) }.accessibilityLabel("Options chain")
            }
            if SymbolMap.hasFinancials(sym) {
                Button { sheet = .financials } label: { Image(systemName: "doc.text.magnifyingglass") }
            }
            if Portfolio.isPortfolio(sym) {
                Button { sheet = .portfolio } label: { Image(systemName: "briefcase") }.accessibilityLabel("Portfolio")
            }
            Menu {
                UndoRedoItems()
                Button { sheet = .indicators } label: { Label("Indicators", systemImage: "function") }
                // The types by name (the Mac's toolbar control is an icon and a popover button, which a menu shows
                // without text); their settings are "Chart Style".
                Menu {
                    ForEach(ChartType.allCases) { t in
                        MenuChoice(t.rawValue, icon: t.icon, selected: store.chartStyle.type == t) { store.chartStyle.type = t }
                    }
                } label: { Label("Chart type: \(store.chartStyle.type.rawValue)", systemImage: store.chartStyle.type.icon) }
                gridMenu
                layoutMenu
                Button { sheet = .style } label: { Label("Chart Style", systemImage: "paintpalette") }
                if SymbolMap.cryptoProduct(sym) != nil {
                    Menu { CryptoFeedItems(symbol: sym) } label: { Label("Data Source", systemImage: "antenna.radiowaves.left.and.right") }
                }
                Button { store.searchForCompare = true; openSearch() } label: { Label("Compare With…", systemImage: "plus.forwardslash.minus") }
                Button { sheet = .portfolio } label: { Label("Portfolios", systemImage: "briefcase") }
                Button { sheet = .screener } label: { Label("Screener", systemImage: "line.3.horizontal.decrease.circle") }
                Divider()
                Toggle("Invert", isOn: Binding(get: { store.inverted }, set: { store.inverted = $0 }))
                if !store.compareSymbols.isEmpty {
                    Button(role: .destructive) { store.compareSymbols = []; store.compareBars = [:] } label: { Label("Remove Compares", systemImage: "xmark") }
                }
            } label: { Image(systemName: "slider.horizontal.3") }
            .accessibilityLabel("Chart menu")
            }
            .padding(.horizontal, 14).padding(.vertical, 8)
            .glassCapsule(interactive: true)
        }
        .font(.title3)
        .padding(.horizontal, 14).padding(.vertical, 8)
    }

    /// Several charts stacked on the phone (side by side too on an iPad); tap a chart to make it the one the controls change.
    private var gridMenu: some View {
        let st = store.chartWindows.first { $0.id == Store.mainWindowID }
        let n = st?.cells.count ?? 1
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        let options: [(String, GridPreset)] = [("1 chart", .single), ("2 stacked", .init(groups: [1, 1])), ("3 stacked", .init(groups: [1, 1, 1])),
                                               ("4 (2 × 2)", .init(groups: [2, 2]))] + (pad ? [("2 side by side", .init(groups: [2])), ("6 (3 × 2)", .init(groups: [2, 2, 2]))] : [])
        return Menu {
            ForEach(options, id: \.0) { name, p in
                MenuChoice(name, selected: st?.preset == p) { store.setPreset(p, window: Store.mainWindowID) }
            }
            if n > 1, let st {
                Divider()
                let s = st.sync
                Toggle("Same Symbol", isOn: Binding(get: { s.symbol }, set: { var x = s; x.symbol = $0; store.setSync(x, window: Store.mainWindowID) }))
                Toggle("Same Timeframe", isOn: Binding(get: { s.interval }, set: { var x = s; x.interval = $0; store.setSync(x, window: Store.mainWindowID) }))
                Toggle("Crosshair", isOn: Binding(get: { s.crosshair }, set: { var x = s; x.crosshair = $0; store.setSync(x, window: Store.mainWindowID) }))
                Toggle("Time Range", isOn: Binding(get: { s.time }, set: { var x = s; x.time = $0; store.setSync(x, window: Store.mainWindowID) }))
            }
        } label: { Label(n > 1 ? "Charts: \(n)" : "Charts", systemImage: n > 1 ? "square.grid.2x2.fill" : "square.grid.2x2") }
    }

    /// Layouts, as on the Mac's top bar: switch, save, save as, rename, revert, delete.
    private var layoutMenu: some View {
        let cur = store.currentLayout
        let builtIn = cur.id == ChartLayout.defaultID
        return Menu {
            ForEach(store.allLayouts) { l in
                MenuChoice(l.name, selected: l.id == cur.id) { store.applyLayout(l) }
            }
            Divider()
            Button { if builtIn { askName(nil, "") } else { store.saveCurrentLayout() } } label: { Label("Save Layout", systemImage: "square.and.arrow.down") }
            Button { askName(nil, builtIn ? "" : cur.name + " copy") } label: { Label("Save As…", systemImage: "plus.square.on.square") }
            if !builtIn { Button { askName(cur.id, cur.name) } label: { Label("Rename…", systemImage: "pencil") } }
            if store.layoutModified { Button { store.applyLayout(cur) } label: { Label("Revert Changes", systemImage: "arrow.uturn.backward") } }
            if !builtIn { Button(role: .destructive) { store.deleteLayout(cur.id) } label: { Label("Delete \"\(cur.name)\"", systemImage: "trash") } }
            Toggle("Include Symbol and Compares", isOn: Binding(get: { store.layoutIncludesSymbol },
                                                                 set: { store.layoutIncludesSymbol = $0; store.saveLayouts() }))
        } label: {
            Label("Layout: \(cur.name)\(store.layoutModified ? " (changed)" : "")", systemImage: "rectangle.3.group")
        }
    }

    private func askName(_ rename: UUID?, _ name: String) {
        nameText = name
        layoutName = LayoutMenu.NameEdit(rename: rename, name: name)
    }

    private var timeframes: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    // Starred timeframes (shared with the Mac's favorites setting), the current one, and the rest in a menu.
                    let shown = store.shownIntervals
                    ForEach(shown) { iv in
                        let on = store.interval == iv
                        Button { store.interval = iv } label: {
                            Text(iv.rawValue).font(.subheadline.weight(on ? .bold : .regular))
                                .foregroundStyle(on ? Color.accentColor : .primary)
                                .padding(.horizontal, 9).padding(.vertical, 5)
                                .selectedHighlight(on)
                        }
                        .buttonStyle(.plain).id(iv)
                    }
                    Menu {
                        // A folded group is a submenu; an open one lists its timeframes.
                        ForEach(store.timeframeGroups) { g in
                            if g.collapsed {
                                Menu(g.title + (g.intervals.contains(store.interval) ? " · \(store.interval.rawValue)" : "")) {
                                    ForEach(g.intervals) { iv in
                                        MenuChoice(iv.longName, selected: store.interval == iv) { store.interval = iv }
                                    }
                                }
                            } else {
                                Section(g.title) {
                                    ForEach(g.intervals) { iv in
                                        MenuChoice(iv.longName, selected: store.interval == iv) { store.interval = iv }
                                    }
                                }
                            }
                        }
                        Divider()
                        Button { timeframesShown = true } label: { Label("Edit Timeframes…", systemImage: "slider.horizontal.3") }
                        Button { store.toggleFavorite(store.interval) } label: {
                            Label(store.favoriteIntervals.contains(store.interval) ? "Unstar \(store.interval.longName)" : "Star \(store.interval.longName)",
                                  systemImage: store.favoriteIntervals.contains(store.interval) ? "star.slash" : "star")
                        }
                    } label: {
                        Image(systemName: "chevron.down.circle").font(.subheadline).padding(.horizontal, 6).padding(.vertical, 5)
                            .accessibilityLabel("All timeframes")
                    }
                }
                .padding(.horizontal, 6).padding(.vertical, 2)
            }
            // Chips cut by the capsule's ends fade instead of a hard clip.
            .mask(EdgeFade(width: 8))
            // The capsule stays the width of what's visible and its contents scroll inside it, so the undo buttons
            // beside it never cut its end off.
            .clipShape(Capsule())
            .glassCapsule()
            .padding(.leading, 10).padding(.trailing, 6).padding(.bottom, 6)
            .onAppear { proxy.scrollTo(store.interval, anchor: .center) }
            .onChange(of: store.interval) { _, iv in withAnimation { proxy.scrollTo(iv, anchor: .center) } }
        }
    }
}

// MARK: - Search

struct SearchTab: View {
    @Environment(Store.self) private var store
    let openChart: () -> Void
    @StateVar private var text = ""
    @StateVar private var hits: [SearchHit] = []

    var body: some View {
        NavigationStack {
            List {
                if store.searchForCompare {
                    HStack {
                        Label("Pick a symbol to compare with \(SymbolMap.display(store.selectedSymbol ?? ""))", systemImage: "plus.forwardslash.minus")
                            .font(.subheadline)
                        Spacer()
                        Button("Cancel") { store.searchForCompare = false }.buttonStyle(.borderless)
                    }
                    .listRowBackground(Color.accentColor.opacity(0.1))
                }
                if Expr.parse(text) != nil {
                    Button { open(text) } label: { Label("Chart the formula \(text.uppercased())", systemImage: "function") }
                }
                ForEach(hits) { h in
                    HStack(spacing: 10) {
                        Button { open(h.symbol) } label: {
                            HStack(spacing: 10) {
                                TickerLogo(symbol: h.symbol, size: 28)
                                VStack(alignment: .leading, spacing: 1) {
                                    HStack(spacing: 4) {
                                        Text(SymbolMap.display(h.symbol)).font(.body.weight(.semibold))
                                        DelayBadge(symbol: h.symbol)
                                    }
                                    Text(h.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                                Spacer()
                                VStack(alignment: .trailing, spacing: 1) {
                                    Text(h.exchange).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                                    if !h.kind.isEmpty {
                                        Text(h.kind).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                                            .padding(.horizontal, 6).padding(.vertical, 1)
                                            .background(Capsule().fill(Color.secondary.opacity(0.15)))
                                    }
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button { store.searchForCompare = false; open(h.symbol) } label: { Label("Open Chart", systemImage: "chart.xyaxis.line") }
                            Button { compare(h.symbol) } label: { Label("Compare with Current Chart", systemImage: "plus.forwardslash.minus") }
                        }
                        .swipeActions(edge: .leading) {
                            Button { compare(h.symbol) } label: { Label("Compare", systemImage: "plus.forwardslash.minus") }.tint(.accentColor)
                        }
                        // Same buttons as on the Mac: + (watchlist, section, other list) and compare (the chart's compare icon).
                        SearchHitButtons(symbol: h.symbol, onCompare: { compare($0) })
                            .font(.title3)
                    }
                }
            }
            .listStyle(.plain)
            .navigationTitle("Search")
            // Debug: CHARTIZER_QUERY=<text> fills the search field for screenshots.
            .onAppear { if text.isEmpty, let q = ProcessInfo.processInfo.environment["CHARTIZER_QUERY"] { text = q.uppercased() } }
            .searchable(text: Binding(get: { text }, set: { text = $0.uppercased() }),
                        placement: .navigationBarDrawer(displayMode: .always), prompt: "Ticker, name, or AAPL/COST")
            .textInputAutocapitalization(.characters)
            .autocorrectionDisabled()
            .onSubmit(of: .search) { if Expr.parse(text) != nil { open(text) } else if let h = hits.first { open(h.symbol) } }
            .task(id: text) {
                // Local matches at once, online ones after a short pause in typing.
                let q = text
                let wl = store.watchlists.flatMap(\.symbols)
                let local = searchSymbolsLocal(q, watchlistSymbols: wl)
                if !local.isEmpty || q.isEmpty { hits = local }
                try? await Task.sleep(for: .milliseconds(120))
                guard !Task.isCancelled else { return }
                let r = await searchSymbols(q, watchlistSymbols: wl)
                if !Task.isCancelled, q == text { hits = r }
            }
        }
    }

    /// Opens the symbol, or adds it as a compare when "Compare With…" sent the person here.
    private func open(_ raw: String) {
        let s = raw.trimmingCharacters(in: .whitespaces).uppercased().replacingOccurrences(of: " ", with: "")
        guard !s.isEmpty else { return }
        if store.searchForCompare { compare(s); return }
        store.selectedSymbol = s
        openChart()
    }

    private func compare(_ s: String) {
        store.searchForCompare = false
        store.addCompare(s)
        openChart()
    }
}

// MARK: - Settings

struct MobileSettings: View {
    @Environment(Store.self) private var store
    @StateVar private var confirmReset = false
    /// Bumped by Reset: the pages read their values again.
    @StateVar private var resets = 0
    /// Debug: CHARTIZER_SETTINGS_PAGE=general|appearance|chart|data|sync opens that page.
    @StateVar private var path: [SettingsSection] = ProcessInfo.processInfo.environment["CHARTIZER_SETTINGS_PAGE"]
        .flatMap(SettingsSection.init(rawValue:)).map { [$0] } ?? []

    var body: some View {
        NavigationStack(path: $path) {
            List {
                Section {
                    ForEach(SettingsSection.available) { s in
                        NavigationLink(value: s) {
                            Label {
                                Text(s.title)
                            } icon: {
                                Image(systemName: s.icon).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                                    .frame(width: 29, height: 29).background(s.tint.gradient, in: RoundedRectangle(cornerRadius: 7))
                            }
                        }
                    }
                }
                Section {
                    Button("Reset to Defaults…", role: .destructive) { confirmReset = true }
                } footer: {
                    Text("Settings, watchlists and layouts are saved on this device. AI control (MCP) is in the Mac app only.")
                }
            }
            .id(resets)
            .navigationTitle("Settings")
            .navigationDestination(for: SettingsSection.self) { s in
                Form { SettingsSectionContent(section: s) }
                    .keyboardDoneButton()
                    .navigationTitle(s.title)
                    .navigationBarTitleDisplayMode(.inline)
                    .onAppear { store.settingsSection = s }
            }
            .confirmationDialog("Reset all settings to defaults?", isPresented: $confirmReset, titleVisibility: .visible) {
                Button("Reset", role: .destructive) {
                    store.resetToDefaults()
                    store.showFuturesNames = Defaults.showFuturesNames
                    resets += 1
                }
            } message: {
                Text("Chart options, indicators, moving averages, timeframe and preferences go back to their defaults. Watchlists, drawings and saved layouts are kept.")
            }
        }
    }
}

/// Undo / Redo at the top of a menu (the iPhone's ⌘Z), shown only when there is something to undo or redo.
struct UndoRedoItems: View {
    @Environment(Store.self) private var store
    var body: some View {
        if store.canUndo || store.canRedo {
            ControlGroup {
                Button { store.undoUserChange() } label: { Label("Undo", systemImage: "arrow.uturn.backward") }.disabled(!store.canUndo)
                Button { store.redoUserChange() } label: { Label("Redo", systemImage: "arrow.uturn.forward") }.disabled(!store.canRedo)
            }
        }
    }
}

/// Drawing tools over the top of the chart: pick a tool, then tap its points on the chart (a trend line takes two taps).
/// Tap a drawing to select it, drag its handles or its body, long-press it to delete.
struct MobileDrawingBar: View {
    @Environment(Store.self) private var store
    let close: () -> Void

    var body: some View {
        @Bindable var store = store
        let magnet = MagnetState.shared
        VStack(spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    ForEach(DrawingTool.allCases) { t in
                        Button { store.activeTool = store.activeTool == t ? nil : t } label: {
                            Image(systemName: t.icon).frame(width: 36, height: 34).selectedHighlight(store.activeTool == t)
                        }
                        .accessibilityLabel(t.rawValue)
                        .accessibilityAddTraits(store.activeTool == t ? .isSelected : [])
                    }
                    Divider().frame(height: 22).padding(.horizontal, 4)
                    Button { magnet.mode.toggle() } label: {
                        MagnetGlyph().foregroundStyle(magnet.active ? Color.accentColor : Color.primary)
                            .frame(width: 36, height: 34).selectedHighlight(magnet.active)
                    }
                    .accessibilityLabel("Magnet mode: snap to high, low, open or close")
                    Button { store.locked.toggle() } label: {
                        Image(systemName: store.locked ? "lock.fill" : "lock.open").frame(width: 36, height: 34)
                            .foregroundStyle(store.locked ? Color.accentColor : .primary)
                    }
                    .accessibilityLabel(store.locked ? "Unlock chart" : "Lock chart in place")
                    Button(role: .destructive) { if let s = store.selectedSymbol { store.drawings[s] = [] } } label: {
                        Image(systemName: "trash").frame(width: 36, height: 34)
                    }
                    .disabled((store.selectedSymbol.flatMap { store.drawings[$0] } ?? []).isEmpty)
                    .accessibilityLabel("Remove all drawings on this symbol")
                    Button { store.activeTool = nil; close() } label: {
                        Image(systemName: "xmark").font(.subheadline.weight(.semibold)).frame(width: 36, height: 34)
                    }
                    .accessibilityLabel("Close drawing tools")
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 6).padding(.vertical, 2)
            }
            .glassCapsule(interactive: true)
            .padding(.horizontal, 10)
            if let t = store.activeTool {
                Text(t.clicks == 1 ? "\(t.rawValue): tap the chart" : "\(t.rawValue): tap \(t.clicks) points on the chart")
                    .font(.caption).padding(.horizontal, 10).padding(.vertical, 4).glassCapsule()
            }
        }
    }
}

/// Debug: CHARTIZER_DO containing "edit" shows the list in edit mode; otherwise the Edit button's own state is untouched.
private struct DebugEditMode: ViewModifier {
    func body(content: Content) -> some View {
        if ProcessInfo.processInfo.environment["CHARTIZER_DO"]?.split(separator: ",").contains("edit") == true {
            content.environment(\.editMode, .constant(.active))
        } else {
            content
        }
    }
}

/// Page-sized sheets on iPad (iOS 18+); the default form sheet elsewhere.
private struct PageSheetSizing: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 18, *) { content.presentationSizing(.page) } else { content }
    }
}
