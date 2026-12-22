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

    /// Room for the watchlist beside the chart (the core's screenLayout: an iPad, a foldable open).
    @StateVar private var beside = false
    @StateVar private var listWidth = 320.0
    @StateVar private var seen = CGSize.zero

    var body: some View {
        TabView(selection: $tab) {
            if !beside {
                WatchlistsTab(openChart: { tab = .chart })
                    .tabItem { Label(W("watchlists"), systemImage: "list.bullet") }.tag(MobileTab.watchlists)
            }
            HStack(spacing: 0) {
                ChartTab(openSearch: { tab = .search }, beside: beside)
                // The Mac's watchlist panel, on its side of the chart.
                if beside, store.chartWindows.first(where: { $0.id == Store.mainWindowID })?.showWatchlist ?? true {
                    Divider()
                    WatchlistsTab(openChart: {}).frame(width: listWidth)
                }
            }
                .tabItem { Label(W("chart"), systemImage: "chart.xyaxis.line") }.tag(MobileTab.chart)
            SearchTab(openChart: { tab = .chart })
                .tabItem { Label(W("search"), systemImage: "magnifyingglass") }.tag(MobileTab.search)
            MobileSettings()
                .tabItem { Label(W("settings"), systemImage: "gearshape") }.tag(MobileTab.settings)
        }
        .minimizingTabBarOnScroll()
        .onGeometryChange(for: CGSize.self) { $0.size } action: { new in
            // Only lower: the keyboard came up.
            if new.width == seen.width, new.height < seen.height { return }
            seen = new
            let r = RustCore.call("screenLayout", ["width": new.width, "height": new.height])
            beside = r?["beside"] as? Bool ?? false
            listWidth = r?["listWidth"] as? Double ?? 320
            // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
            if beside, tab == .watchlists { tab = .chart }
        }
        // The question a core menu's "confirm" item asks, from whichever tab's menu.
        .coreMenuConfirmations()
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
            let visible: [(Int, String)] = store.shownRows.map { ($0.index, $0.symbol) }
            ScrollViewReader { rows in
            List {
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
            // The strip of lists above the rows, not a row of the List: a List row gives one context menu to the
            // whole row, so every tab would show the first tab's menu.
            .safeAreaInset(edge: .top, spacing: 0) {
                if store.watchlists.count > 1 { listStrip.background(.background) }
            }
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
                // The core's watchlists menu (menus.rs); the title's picker lists the watchlists.
                if let l = store.currentList {
                    CoreMenuItems(items: store.watchlistsMenu(choices: false)) { runListMenu($0, l) }
                }
            } label: { Image(systemName: "ellipsis.circle").accessibilityLabel("Watchlist actions") }
        }
    }

    /// A watchlists or tab menu's item on list `l` (renaming selects it: the prompt renames the shown list).
    private func runListMenu(_ id: String, _ l: Watchlist) {
        if store.runListMenu(id, list: l.id) { return }
        switch id {
        case "addSection": name = ""; sectionBefore = nil; newSection = true
        case "newList": name = ""; newList = true
        case "renameList": store.selectedListID = l.id; name = l.name; renameList = true
        default: break
        }
    }

    /// Every watchlist as a tab, like the Mac's tab strip; tap one to show it; long-press for its menu.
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
                        // The core's tab menu (menus.rs), as on the Mac's strip.
                        .contextMenu { CoreMenuItems(items: store.listTabMenu(l.id)) { id in withAnimation { runListMenu(id, l) } } }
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
                Text(store.currentList?.name ?? W("watchlist")).font(.headline)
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
        // The core's section menu (menus.rs), the same items on every platform.
        .contextMenu {
            CoreMenuItems(items: store.sectionMenu(sec)) { id in
                if store.runSectionMenu(id, sec) { return }
                switch id {
                case "rename": name = sec.capitalized; renamingSection = sec
                case "addSection": name = ""; sectionBefore = nil; newSection = true
                default: break
                }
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
                    Button(role: .destructive) { store.removeSymbol(sym) } label: { Label(W("remove"), systemImage: "trash") }
                }
            }
            .contextMenu { rowMenu(sym) }
    }

    /// The core's row menu (menus.rs), the same items as every platform's, with "Open Chart" first on the phone.
    private func rowMenu(_ sym: String) -> some View {
        CoreMenuItems(items: store.rowMenu(sym, drag: true, open: true)) { id in
            if store.runRowMenu(id, sym) { return }
            switch id {
            case "open": store.selectedSymbol = sym; openChart()
            case "flagColors": store.flagColorsShown = true
            case "editPortfolio": store.selectedSymbol = sym; openChart(); store.panelRequest = PanelRequest(name: "portfolio")
            case "addSectionAbove": name = ""; sectionBefore = sym; newSection = true
            default: break
            }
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
        .alert(W("newWatchlist"), isPresented: $newList) {
            TextField(W("name"), text: $name)
            Button(W("create")) { if !name.isEmpty { store.addList(name) } }
            Button(W("cancel"), role: .cancel) {}
    }
    .alert(W("renameWatchlist"), isPresented: $renameList) {
        TextField(W("name"), text: $name)
        Button(W("rename")) { if !name.isEmpty, let id = store.currentList?.id { store.renameList(id, to: name) } }
        Button(W("cancel"), role: .cancel) {}
    }
    .alert(W("renameSection"), isPresented: Binding(get: { renamingSection != nil }, set: { if !$0 { renamingSection = nil } })) {
        TextField(W("name"), text: $name)
        Button(W("rename")) { if let old = renamingSection, !name.isEmpty { store.editCurrentList { $0.renameSection(old, to: name) } } }
        Button(W("cancel"), role: .cancel) {}
    }
    .alert(W("newSection"), isPresented: $newSection) {
        TextField(W("name"), text: $name)
        Button(W("add")) { let n = name, b = sectionBefore; if !n.isEmpty { store.editCurrentList { $0.addSection(n, before: b) } } }
        Button(W("cancel"), role: .cancel) {}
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
                    // Shrunk before it is cut ("GOOGL" in the narrow list of an open foldable).
                    Text(SymbolMap.display(symbol)).font(.body.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.75)
                    DelayBadge(symbol: symbol)
                }
                Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            VStack(alignment: .trailing, spacing: 1) {
                let t = cell.text
                Text(t?.price ?? "–").font(.body.monospacedDigit()).tickFlash(cell.flash)
                if let x = t?.ext {
                    // "post 814.25" under the price; its move against the day's close under the day's change.
                    Text(x).foregroundStyle(.secondary).font(.caption.monospacedDigit())
                }
            }
            // A price is never cut or wrapped: beside the chart, the name gives way.
            .lineLimit(1).fixedSize()
            // As on the Mac: the change as plain green / red text (only the price flashes, in its pill).
            VStack(alignment: .trailing, spacing: 1) {
                let t = cell.text
                Text(t?.change ?? "").font(.body.monospacedDigit()).foregroundStyle(Color.move(t?.dir ?? 0))
                if let t, let x = t.extChange {
                    Text(x).font(.caption.monospacedDigit()).foregroundStyle(Color.move(t.extDir))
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
    var beside = false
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
                                .disabled(!store.canUndo).accessibilityLabel(W("undo"))
                            Button { store.redoUserChange() } label: { Image(systemName: "arrow.uturn.forward").frame(width: 34, height: 34) }
                                .disabled(!store.canRedo).accessibilityLabel(W("redo"))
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
                    .accessibilityLabel(drawing ? W("hideDrawingTools") : W("drawingTools"))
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
                                    .navigationTitle(W("movingAverages")).navigationBarTitleDisplayMode(.inline)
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
            .alert(layoutName?.rename == nil ? W("saveLayoutAs") : W("renameLayout"),
                   isPresented: Binding(get: { layoutName != nil }, set: { if !$0 { layoutName = nil } })) {
                TextField(W("layoutName"), text: $nameText)
                Button(W("save")) {
                    let n = nameText.trimmingCharacters(in: .whitespaces)
                    if !n.isEmpty { if let id = layoutName?.rename { store.renameLayout(id, to: n) } else { store.saveLayoutAs(n) } }
                }
                Button(W("cancel"), role: .cancel) {}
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
        let sym = store.topSymbol ?? ""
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
                Button { sheet = .portfolio } label: { Image(systemName: "briefcase") }.accessibilityLabel(W("portfolio"))
            }
            Menu {
                UndoRedoItems()
                // The core's phone chart menu (menus.rs `phone_chart`), as on Android; the panels are the buttons
                // beside it, the crypto Data Source this phone's own list.
                CoreMenuItems(items: chartMenuItems(sym), custom: ["dataSource": AnyView(
                    Menu { CryptoFeedItems(symbol: sym) } label: { Label(W("dataSource"), systemImage: "antenna.radiowaves.left.and.right") })]) { runChartMenu($0) }
            } label: { Image(systemName: "slider.horizontal.3") }
            .accessibilityLabel("Chart menu")
            if beside {
                Button {
                    if let i = store.windowIndex(Store.mainWindowID) { withAnimation { store.chartWindows[i].showWatchlist.toggle() }; store.scheduleGridSave() }
                } label: { Image(systemName: "sidebar.right") }.accessibilityLabel(W("showHideWatchlist"))
            }
            }
            .padding(.horizontal, 14).padding(.vertical, 8)
            .glassCapsule(interactive: true)
        }
        .font(.title3)
        .padding(.horizontal, 14).padding(.vertical, 8)
    }

    /// The chart menu's items: charts stack on the phone (side by side too on an iPad); tap a chart to make it the one
    /// the controls change.
    private func chartMenuItems(_ sym: String) -> [[String: Any]] {
        let st = store.chartWindows.first { $0.id == Store.mainWindowID }
        let s = st?.sync ?? GridSync()
        let layouts = store.allLayouts.map { ["id": $0.id.uuidString, "name": $0.name] }
        let v: [String: Any] = [
            "type": store.chartStyle.type.rawValue,
            "grid": ["groups": st?.preset.groups ?? [1], "wide": beside,
                     "sync": ["symbol": s.symbol, "interval": s.interval, "crosshair": s.crosshair, "time": s.time]],
            "layout": ["name": store.currentLayout.name, "modified": store.layoutModified],
            "layouts": ["layouts": layouts, "current": store.currentLayout.id.uuidString, "modified": store.layoutModified,
                        "includeSymbol": store.layoutIncludesSymbol],
            "crypto": SymbolMap.cryptoProduct(sym) != nil,
            "compares": store.compareSymbols.count, "inverted": store.inverted,
            "omit": ["options", "curve", "financials"],
        ]
        return RustCore.call("phoneChartMenu", v)?["items"] as? [[String: Any]] ?? []
    }

    private func runChartMenu(_ id: String) {
        let arg = id.split(separator: ":", maxSplits: 1).last.map(String.init) ?? ""
        switch id {
        case "indicators": sheet = .indicators
        case "style": sheet = .style
        case "compare": store.searchForCompare = true; openSearch()
        case "portfolios": sheet = .portfolio
        case "screener": sheet = .screener
        case "options": sheet = .options
        case "curve": sheet = .curve
        case "financials": sheet = .financials
        case "invert": store.inverted.toggle()
        case "clearCompares": store.compareSymbols = []; store.compareBars = [:]
        case _ where id.hasPrefix("type:"): if let t = ChartType(rawValue: arg) { store.chartStyle.type = t }
        case _ where id.hasPrefix("grid:"):
            store.setPreset(GridPreset(groups: arg.split(separator: ",").compactMap { Int($0) }), window: Store.mainWindowID)
        case _ where id.hasPrefix("sync:"):
            var x = store.chartWindows.first { $0.id == Store.mainWindowID }?.sync ?? GridSync()
            switch arg { case "symbol": x.symbol.toggle(); case "interval": x.interval.toggle(); case "crosshair": x.crosshair.toggle(); default: x.time.toggle() }
            store.setSync(x, window: Store.mainWindowID)
        default: store.runLayoutMenu(id) { askName($0, $1) }
        }
    }

    private func askName(_ rename: UUID?, _ name: String) {
        nameText = name
        layoutName = LayoutMenu.NameEdit(rename: rename, name: name)
    }

    private var timeframes: some View {
        HStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        // The core's chips: the starred timeframes and the current one; the rest in the sheet.
                        ForEach(store.shownIntervals) { iv in
                            let on = store.interval == iv
                            Button { store.interval = iv } label: {
                                Text(iv.rawValue).font(.subheadline.weight(on ? .bold : .regular))
                                    .foregroundStyle(on ? Color.accentColor : .primary)
                                    .padding(.horizontal, 9).padding(.vertical, 5)
                                    .selectedHighlight(on)
                            }
                            .buttonStyle(.plain).id(iv)
                        }
                    }
                    .padding(.horizontal, 6).padding(.vertical, 2)
                }
                // Chips cut by the strip's ends fade instead of a hard clip.
                .mask(EdgeFade(width: 8))
                .onAppear { proxy.scrollTo(store.interval, anchor: .center) }
                .onChange(of: store.interval) { _, iv in withAnimation { proxy.scrollTo(iv, anchor: .center) } }
            }
            // Pinned at the strip's end, never scrolled out of sight: every timeframe in a sheet, as on Android and in
            // the Mac's popover (groups that fold, a star per row for the chips, the person's own, "Add Timeframe").
            Button { timeframesShown = true } label: {
                Image(systemName: "chevron.down.circle").font(.subheadline).padding(.horizontal, 8).padding(.vertical, 5)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain).foregroundStyle(.tint)
            .accessibilityLabel("All Timeframes")
        }
        // The capsule stays the width of what's visible and its chips scroll inside it, so the undo buttons beside it
        // never cut its end off.
        .clipShape(Capsule())
        .glassCapsule()
        .padding(.leading, 10).padding(.trailing, 6).padding(.bottom, 6)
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
                        Button(W("cancel")) { store.searchForCompare = false }.buttonStyle(.borderless)
                    }
                    .listRowBackground(Color.accentColor.opacity(0.1))
                }
                if Expr.parse(text) != nil {
                    Button { open(text) } label: { Label("Chart the Formula \(text.uppercased())", systemImage: "function") }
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
                            Button { store.searchForCompare = false; open(h.symbol) } label: { Label(W("openChart"), systemImage: "chart.xyaxis.line") }
                            Button { compare(h.symbol) } label: { Label("Compare with Current Chart", systemImage: "plus.forwardslash.minus") }
                        }
                        .swipeActions(edge: .leading) {
                            Button { compare(h.symbol) } label: { Label(W("compare"), systemImage: "plus.forwardslash.minus") }.tint(.accentColor)
                        }
                        // Same buttons as on the Mac: + (watchlist, section, other list) and compare (the chart's compare icon).
                        SearchHitButtons(symbol: h.symbol, onCompare: { compare($0) })
                            .font(.title3)
                    }
                }
            }
            .listStyle(.plain)
            .navigationTitle(W("search"))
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
                    Button(W("resetToDefaultsMore"), role: .destructive) { confirmReset = true }
                } footer: {
                    Text("Settings, watchlists and layouts are saved on this device. AI control (MCP) is in the Mac app only.")
                }
            }
            .id(resets)
            .navigationTitle(W("settings"))
            .navigationDestination(for: SettingsSection.self) { s in
                Form { SettingsSectionContent(section: s) }
                    .keyboardDoneButton()
                    .navigationTitle(s.title)
                    .navigationBarTitleDisplayMode(.inline)
                    .onAppear { store.settingsSection = s }
            }
            .confirmationDialog(CoreSettings.reset["title"] as? String ?? "", isPresented: $confirmReset, titleVisibility: .visible) {
                Button(CoreSettings.reset["button"] as? String ?? "", role: .destructive) {
                    store.resetToDefaults()
                    store.showFuturesNames = Defaults.showFuturesNames
                    resets += 1
                }
            } message: {
                Text(CoreSettings.reset["message"] as? String ?? "")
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
                Button { store.undoUserChange() } label: { Label(W("undo"), systemImage: "arrow.uturn.backward") }.disabled(!store.canUndo)
                Button { store.redoUserChange() } label: { Label(W("redo"), systemImage: "arrow.uturn.forward") }.disabled(!store.canRedo)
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
                        .accessibilityLabel(t.title)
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
                    .accessibilityLabel(store.locked ? W("unlockChart") : W("lockChart"))
                    Button(role: .destructive) { if let s = store.selectedSymbol { store.drawings[s] = [] } } label: {
                        Image(systemName: "trash").frame(width: 36, height: 34)
                    }
                    .disabled((store.selectedSymbol.flatMap { store.drawings[$0] } ?? []).isEmpty)
                    .accessibilityLabel(W("removeDrawings"))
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
                Text(t.clicks == 1 ? "\(t.title): tap the chart" : "\(t.title): tap \(t.clicks) points on the chart")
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
