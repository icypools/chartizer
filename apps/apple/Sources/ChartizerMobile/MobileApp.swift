import SwiftUI

// Chartizer for iPhone and iPad: the phone's shell over the views it shares with the Mac app (Sources/ChartizerCore),
// a tab bar with Watchlists, Chart, Search and Settings.

@main
struct ChartizerMobileApp: App {
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            MobileRoot()
                .environment(Core.shared.front)
                // Match system leaves the scheme to the system (SystemAppearanceReader reads it); otherwise the theme's.
                .modifier(SystemAppearanceReader())
                .overlay(alignment: .top) { Notices() }
                .preferredColorScheme(ThemeState.shared.appearance == "system" ? nil : ThemeState.shared.current.dark ? .dark : .light)
                .onAppear { Hooks.start() }
                .onChange(of: phase, initial: true) { _, p in Core.shared.front.place(["visible": p != .background, "front": p == .active]) }
        }
    }
}

enum MobileTab: Hashable { case watchlists, chart, search, settings }

struct MobileRoot: View {
    @Environment(Store.self) private var store
    @StateVar private var tab: MobileTab = {
        switch Platform.debug("TAB") {
        case "chart": .chart
        case "search": .search
        case "settings": .settings
        default: .watchlists
        }
    }()

    /// Room for the watchlist beside the chart (the core's screenLayout: an iPad, a foldable open).
    @StateVar private var beside = false
    @StateVar private var listWidth = 0.0
    @StateVar private var seen = CGSize.zero

    var body: some View {
        TabView(selection: $tab) {
            if !beside {
                WatchlistsTab(openChart: { tab = .chart })
                    .tabItem { Label(W("watchlists"), systemImage: "list.bullet") }.tag(MobileTab.watchlists)
            }
            HStack(spacing: 0) {
                ChartTab(beside: beside)
                // The Mac's watchlist panel, on its side of the chart.
                if beside, store.showsWatchlist {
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
            let r = store.here("screenLayout", ["width": new.width, "height": new.height])
            beside = r.on("beside")
            listWidth = r.number("listWidth")
            // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
            if beside, tab == .watchlists { tab = .chart }
        }
        // The prices of the list's rows are asked for while it can be seen.
        .onChange(of: tab == .watchlists || (beside && tab == .chart && store.showsWatchlist), initial: true) { _, on in store.place(["rows": on]) }
        // The question a core menu's "confirm" item asks, from whichever tab's menu.
        .coreMenuConfirmations()
        // "Open Settings → Data Sources" from the Reconnect bar (a broker whose new token or keys go in Settings).
        .onChange(of: Core.shared.settingsRequests) { _, _ in tab = .settings }
        // "Compare With…", or what a watchlist's + opens.
        .onChange(of: store.showSearch) { _, on in if on { tab = .search; store.showSearch = false } }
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

    var body: some View {
        NavigationStack {
            let panel = store.listPanel
            let visible = panel.list("rows")
            ScrollViewReader { rows in
            List {
                ForEach(visible, id: \.symbol) { row($0) }
                .onMove(perform: panel.on("readOnly") ? nil : { store.moveRows($0, to: $1) })
            }
            .listStyle(.plain)
            // Debug: CHARTIZER_DO=…,edit opens the list in edit mode (reorder handles, delete buttons).
            .modifier(DebugEditMode())
            // The strip of lists above the rows, not a row of the List: a List row gives one context menu to the
            // whole row, so every tab would show the first tab's menu.
            .safeAreaInset(edge: .top, spacing: 0) {
                if panel.list("lists").count > 1 { listStrip.background(.background) }
            }
            // Back on the list after picking a symbol elsewhere (Search, a typed ticker): show it, scrolling only as
            // far as needed (nothing if it's on screen).
            .onAppear { if visible.contains(where: { $0.symbol == store.symbol }) { rows.scrollTo(store.symbol) } }
            }
            .overlay { panel.emptyList }
            .refreshable { store.run("reload") }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { menuItems }
            .sheet(isPresented: Bindable(store).flagColorsShown) { FlagColorsView().environment(store).presentationDetents([.medium, .large]) }
            .namePrompt(Bindable(store).nameAsk)
        }
    }

    @ToolbarContentBuilder private var menuItems: some ToolbarContent {
        ToolbarItem(placement: .principal) { listPicker }
        ToolbarItem(placement: .topBarLeading) { if !store.listPanel.on("readOnly") { EditButton() } }
        ToolbarItem(placement: .topBarTrailing) {
            Menu {
                // (The title's picker lists the watchlists.)
                CoreMenuItems(items: store.listMenu("lists")) { store.runList($0) }
            } label: { Image(systemName: "ellipsis.circle").accessibilityLabel(W("listsAndSections")) }
        }
    }

    /// Every watchlist as a tab, like the Mac's tab strip; tap one to show it; long-press for its menu.
    private var listStrip: some View {
        let panel = store.listPanel
        return ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(panel.list("lists"), id: \.id) { l in
                        let on = l.id == panel.id
                        Button { store.runList("list:" + l.id) } label: {
                            Text(l.name).font(.subheadline.weight(on ? .semibold : .regular))
                                .foregroundStyle(on ? Color.accentColor : .primary)
                                .padding(.horizontal, 12).padding(.vertical, 6)
                                .selectedHighlight(on)
                        }
                        .buttonStyle(.plain).id(l.id)
                        .contextMenu {
                            CoreMenuItems(items: store.listMenu("tab", ["list": l.id])) { id in withAnimation { _ = store.runList(id, ["list": l.id]) } }
                        }
                    }
                }
                .padding(.horizontal, 12).padding(.vertical, 6)
            }
            .mask(EdgeFade())
            .onAppear { proxy.scrollTo(panel.id, anchor: .center) }
            .onChange(of: panel.id) { _, id in withAnimation { proxy.scrollTo(id, anchor: .center) } }
        }
    }

    private var listPicker: some View {
        let panel = store.listPanel
        return Menu {
            ForEach(panel.list("lists"), id: \.id) { l in
                MenuChoice(l.name, selected: l.id == panel.id) { store.runList("list:" + l.id) }
            }
        } label: {
            HStack(spacing: 4) {
                Text(panel.name).font(.headline)
                Image(systemName: "chevron.down").font(.caption.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
    }

    @ViewBuilder private func row(_ r: [String: Any]) -> some View {
        if r["section"] is String { sectionRow(r) } else { symbolRow(r.symbol, flag: r["flag"] as? String) }
    }

    /// A section header: tap to fold it; long-press to rename or remove it.
    private func sectionRow(_ r: [String: Any]) -> some View {
        let sec = r.section
        return Button { withAnimation { _ = store.runList("toggle", ["section": sec]) } } label: {
            HStack {
                Image(systemName: r.on("collapsed") ? "chevron.right" : "chevron.down").font(.caption2.weight(.bold))
                Text(r.title).font(.caption.weight(.semibold))
                Spacer()
            }
            .foregroundStyle(.secondary)
        }
        .listRowBackground(Color.secondary.opacity(0.06))
        .contextMenu { CoreMenuItems(items: store.listMenu("section", ["section": sec])) { store.runList($0, ["section": sec]) } }
    }

    /// A symbol's row: opens its chart; swipe to remove; long-press for its menu.
    private func symbolRow(_ sym: String, flag: String?) -> some View {
        Button { store.symbol = sym; openChart() } label: { MobileWatchRow(symbol: sym, flag: flag, cell: Core.shared.cell(sym)) }
            .buttonStyle(.plain)
            .id(sym)
            // The app's soft selected highlight, as on the Mac.
            .listRowBackground(Capsule().fill(store.symbol == sym ? Color.accentColor.opacity(0.22) : .clear)
                .padding(.horizontal, 6).padding(.vertical, 2))
            .swipeActions {
                if !store.listPanel.on("readOnly") {
                    Button(role: .destructive) { store.runList("remove", ["symbol": sym]) } label: { Label(W("remove"), systemImage: "trash") }
                }
            }
            .contextMenu {
                CoreMenuItems(items: store.listMenu("row", ["symbol": sym])) { store.runList($0, ["symbol": sym], openChart: openChart) }
            }
    }
}

struct MobileWatchRow: View {
    let symbol: String, flag: String?
    let cell: QuoteCell

    var body: some View {
        HStack(spacing: 10) {
            TickerLogo(symbol: symbol, size: 28)
                .overlay(alignment: .leading) { FlagMarker(hex: flag, height: 22).offset(x: -8) }
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 4) {
                    // Shrunk before it is cut ("GOOGL" in the narrow list of an open foldable).
                    Text(SymbolMap.display(symbol)).font(.body.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.75)
                    DelayBadge(cell.delay)
                }
                Text(cell.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            RowPrice(cell: cell, small: .caption, gap: 1).font(.body)
            // A price is never cut or wrapped: beside the chart, the name gives way.
            .fixedSize()
            // As on the Mac: the change as plain green / red text (only the price flashes, in its pill).
            RowChange(cell: cell, small: .caption, gap: 1).font(.body)
            .minimumScaleFactor(0.7)
            .frame(width: 76, alignment: .trailing)
        }
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }
}

// MARK: - Chart

struct ChartTab: View {
    @Environment(Store.self) private var store
    var beside = false
    /// The page over the chart, by the core's name.
    @StateVar private var sheet: Page?
    @StateVar private var timeframesShown = false
    // Debug hook: CHARTIZER_DO with tool:… or magnet opens the drawing tools (Hooks.swift applies the actions).
    @StateVar private var drawing = Platform.debug("DO").map { $0.contains("tool:") || $0.contains("magnet") } ?? false

    struct Page: Identifiable { let id: String }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                header
                HStack(spacing: 0) {
                    timeframes
                    // Undo / redo, shown only while there is something to undo or redo.
                    if Core.shared.canUndo || Core.shared.canRedo {
                        HStack(spacing: 0) { UndoButton(); UndoButton(redo: true) }
                        .font(.subheadline.weight(.semibold))
                        .buttonStyle(.plain)
                        .glassCapsule(interactive: true)
                        .padding(.trailing, 6).padding(.bottom, 6)
                        .transition(.opacity.combined(with: .scale(scale: 0.8)))
                    }
                    // Drawing tools: a glass button beside the timeframes.
                    Button { withAnimation(.snappy(duration: 0.2)) { drawing.toggle(); if !drawing { store.pick(tool: nil) } } } label: {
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
                ChartGridView()
                    // Over the chart's bottom edge, above the time axis and its time zone corner: the data source on
                    // the left (always: SourceLabel, the core's rule; it gives way to the scale switches when narrow),
                    // the scale switches on the right, on glass.
                    .overlayPreferenceValue(SourceLabelBottomKey.self, alignment: .bottom) { bottom in
                        HStack(alignment: .bottom, spacing: 8) {
                            ChartSourcePill()
                            Spacer(minLength: 0)
                            ScaleControls(compact: true).fixedSize()
                        }
                        // Above the price pane's bottom (its indicator panes and time axis) and the lowest row of
                        // dividend / earnings bubbles (SourceLabelBottomKey).
                        .padding(10).padding(.bottom, max((bottom ?? 0) - 10, 0))
                    }
                    .overlay(alignment: .top) { if drawing { MobileDrawingBar(close: { drawing = false }).padding(.top, 6) } }
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.hidden, for: .navigationBar)
            .sheet(isPresented: $timeframesShown) { TimeframeEditor().environment(store) }
            .sheet(item: $sheet) { s in
                NavigationStack {
                    Group {
                            let sym = store.symbol
                            switch s.id {
                            case "financials": FinancialsView(symbol: sym).id(sym)
                            case "curve": FuturesCurveView(symbol: sym)
                            case "options": OptionsView(symbol: sym)
                            case "indicators": IndicatorPicker()
                            case "style": ScrollView { ChartStyleSettings() }
                                    // Debug: CHARTIZER_SCROLL=bottom shows the end of the sheet.
                                    .defaultScrollAnchor(Platform.debug("SCROLL") == "bottom" ? .bottom : .top)
                            case "portfolio": PortfolioView()
                            case "screener": ScreenerView()
                            default: EmptyView()
                            }
                    }
                    .environment(store)
                }
                .presentationDragIndicator(.visible)
                // iPad: the chain, statements and curve need the room of a page sheet, not a narrow form.
                .modifier(PageSheetSizing())
            }
            .namePrompt(Bindable(store).nameAsk)
            .onChange(of: store.panelRequest) { _, r in
                if let r { sheet = r.name.isEmpty ? nil : Page(id: r.name) }
            }
            .task {
                // Debug: CHARTIZER_SHEET=options|financials|curve… opens that page for screenshots, ma or study an
                // indicator's settings.
                // Debug: CHARTIZER_COMPARE=MSFT,QQQ compares those with the chart.
                for c in (Platform.debug("COMPARE") ?? "").split(separator: ",") { store.runList("compare", ["symbol": String(c)]) }
                if let name = Platform.debug("SHEET") {
                    try? await Task.sleep(for: .seconds(2))
                    switch name {
                    case "ma": store.open(name)
                    case "study": store.lineSettings = (store.chart.command(any: ["cmd": "studies"]) as? [[String: Any]])?.first.map { "st:" + $0.id }
                    default: sheet = Page(id: name)
                    }
                }
            }
        }
    }

    private var header: some View {
        let sym = store.symbol
        return HStack(spacing: 10) {
            TickerLogo(symbol: sym, size: 30)
            VStack(alignment: .leading, spacing: 1) {
                // A future: a tap on its symbol lists the other contracts.
                ContractMenu(symbol: sym) { hasMenu in
                    HStack(spacing: 4) {
                        Text(SymbolMap.display(sym)).font(.headline).lineLimit(1)
                        DelayBadge(store.head.delay)
                        if hasMenu { Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold)).foregroundStyle(.secondary) }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain).foregroundStyle(.primary)
                TopQuote(cell: store.head).font(.caption)
            }
            Spacer()
            // The panels and the chart menu share one glass capsule, like a toolbar group.
            HStack(spacing: 16) {
            ForEach(store.view.object("panels").list("items").filter { $0.on("onChart") }, id: \.id) { p in
                Button { sheet = Page(id: p.text("sheet")) } label: {
                    if p.id == "options" { OptionsChainIcon(size: 20) } else { Image(systemName: CoreMenuItems.icon(p.text("icon")) ?? "") }
                }
                .accessibilityLabel(p.label)
            }
            Menu {
                // Everything of the chart, the Mac's right click included; the panels are the buttons beside it, the
                // source is the chart's own label.
                CoreMenuItems(items: store.menu("phone")) { store.run($0) }
            } label: { Image(systemName: "slider.horizontal.3") }
            .accessibilityLabel(W("chartMenu"))
            if beside {
                Button {
                    withAnimation { store.showsWatchlist.toggle() }
                } label: { Image(systemName: "sidebar.right") }.accessibilityLabel(W("showHideWatchlist"))
            }
            }
            .padding(.horizontal, 14).padding(.vertical, 8)
            .glassCapsule(interactive: true)
        }
        .font(.title3)
        .padding(.horizontal, 14).padding(.vertical, 8)
    }

    private var timeframes: some View {
        HStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        // The core's chips: the starred timeframes and the current one; the rest in the sheet.
                        ForEach(store.timeframes.list("chips"), id: \.name) { iv in
                            let on = iv.on("current")
                            Button { store.interval = iv.name } label: {
                                Text(iv.name).font(.subheadline.weight(on ? .bold : .regular))
                                    .foregroundStyle(on ? Color.accentColor : .primary)
                                    .padding(.horizontal, 9).padding(.vertical, 5)
                                    .selectedHighlight(on)
                            }
                            .buttonStyle(.plain).id(iv.name)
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
            .accessibilityLabel(W("allTimeframes"))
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
    @StateVar private var search = SymbolSearch()

    var body: some View {
        NavigationStack {
            List {
                if store.searchForCompare {
                    HStack {
                        Label(W("pickToCompare", SymbolMap.display(store.symbol)), systemImage: "plus.forwardslash.minus")
                            .font(.subheadline)
                        Spacer()
                        Button(W("cancel")) { store.searchForCompare = false }.buttonStyle(.borderless)
                    }
                    .listRowBackground(Color.accentColor.opacity(0.1))
                }
                if let f = search.view["formula"] as? [String: Any] {
                    Button { open(f.symbol) } label: { Label(f.label, systemImage: "function") }
                }
                if !search.note.isEmpty { Text(search.note).font(.callout).foregroundStyle(.secondary) }
                ForEach(search.hits, id: \.symbol) { h in
                    HStack(spacing: 10) {
                        Button { open(h.symbol) } label: {
                            HStack(spacing: 10) {
                                TickerLogo(symbol: h.symbol, size: 28)
                                VStack(alignment: .leading, spacing: 1) {
                                    HStack(spacing: 4) {
                                        Text(h.text("display")).font(.body.weight(.semibold))
                                        DelayBadge(FeedDelay(h["delay"]))
                                    }
                                    Text(h.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                    if case let lists = h.text("lists"), !lists.isEmpty { Text(lists).font(.caption2).foregroundStyle(.secondary).lineLimit(1) }
                                }
                                Spacer()
                                VStack(alignment: .trailing, spacing: 1) {
                                    Text(h.text("exchange")).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                                    if case let kind = h.text("kind"), !kind.isEmpty {
                                        Text(kind).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                                            .padding(.horizontal, 6).padding(.vertical, 1)
                                            .background(Capsule().fill(Color.secondary.opacity(0.15)))
                                    }
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            CoreMenuItems(items: store.listMenu("hit", ["symbol": h.symbol])) { run($0, h.symbol) }
                        }
                        .swipeActions(edge: .leading) {
                            Button { run("compare", h.symbol) } label: { Label(W("compare"), systemImage: "plus.forwardslash.minus") }.tint(.accentColor)
                        }
                        // Same buttons as on the Mac: + (watchlist, section, other list) and compare (the chart's compare icon).
                        SearchHitButtons(hit: h, openChart: shown)
                            .font(.title3)
                    }
                }
            }
            .listStyle(.plain)
            .navigationTitle(W("search"))
            // Debug: CHARTIZER_QUERY=<text> fills the search field for screenshots.
            .onAppear { if text.isEmpty, let q = Platform.debug("QUERY") { text = q.uppercased() } }
            .searchable(text: Binding(get: { text }, set: { text = $0.uppercased() }),
                        placement: .navigationBarDrawer(displayMode: .always), prompt: W("searchPrompt"))
            .textInputAutocapitalization(.characters)
            .autocorrectionDisabled()
            .onSubmit(of: .search) { if let s = search.choice(text) { open(s) } }
            .searches(search, text, compare: store.searchForCompare)
        }
    }

    /// Opens the symbol, or adds it as a compare when "Compare With…" sent the person here.
    private func open(_ s: String) { run(store.searchForCompare ? "compare" : "open", s) }
    private func run(_ item: String, _ s: String) { store.runList(item, ["symbol": s], openChart: shown) }
    private func shown() { store.searchForCompare = false; openChart() }
}

// MARK: - Settings

struct MobileSettings: View {
    @Environment(Store.self) private var store
    @StateVar private var question: Question?
    /// Debug: CHARTIZER_SETTINGS_PAGE=general|appearance|chart|data|sync opens that page.
    @StateVar private var path: [String] = Platform.debug("SETTINGS_PAGE").map { [$0] } ?? []

    var body: some View {
        let now = CoreSettings.now, sections = now.list("sections")
        NavigationStack(path: $path) {
            List {
                Section {
                    ForEach(sections, id: \.id) { s in
                        NavigationLink(value: s.id) {
                            Label {
                                Text(s.title)
                            } icon: {
                                let look = CoreSettings.look(s.id)
                                Image(systemName: look.icon).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                                    .frame(width: 29, height: 29).background(look.tint.gradient, in: RoundedRectangle(cornerRadius: 7))
                            }
                        }
                    }
                }
                Section {
                    Button(W("resetToDefaultsMore"), role: .destructive) { question = Question(now["reset"]) { store.reset() } }
                } footer: {
                    Text(W("phoneSettingsNote"))
                }
            }
            .navigationTitle(W("settings"))
            .navigationDestination(for: String.self) { id in
                Form { SettingsSectionContent(id: id) }
                    .keyboardDoneButton()
                    .navigationTitle(sections.first { $0.id == id }?.title ?? "")
                    .navigationBarTitleDisplayMode(.inline)
                    .onAppear { RustCore.answer("windowRun", ["id": "settings:\(id)"]) }
            }
            .question($question)
            // A page asked for from elsewhere (Reconnect: Data Sources) is the one Settings opens on.
            .onChange(of: Core.shared.settingsRequests, initial: true) { _, n in if n > 0 { path = [CoreSettings.now.section] } }
        }
    }
}

/// Undo or redo, beside the timeframes.
private struct UndoButton: View {
    @Environment(Store.self) private var store
    var redo = false
    var body: some View {
        Button { store.undo(redo: redo) } label: {
            Image(systemName: redo ? "arrow.uturn.forward" : "arrow.uturn.backward").frame(width: 34, height: 34).contentShape(Rectangle())
        }
        .accessibilityLabel(W(redo ? "redo" : "undo"))
        .disabled(redo ? !Core.shared.canRedo : !Core.shared.canUndo)
    }
}

/// Drawing tools over the top of the chart: pick a tool, then tap its points on the chart (a trend line takes two taps).
/// Tap a drawing to select it (its color and Delete show here), drag its handles or its body.
struct MobileDrawingBar: View {
    @Environment(Store.self) private var store
    let close: () -> Void

    var body: some View {
        let drawn = store.drawState, tool = drawn.text("tool"), magnet = drawn.on("magnet"), locked = drawn.on("locked")
        VStack(spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    ForEach(DrawingTool.all) { t in
                        Button { store.pick(tool: t.name) } label: {
                            Image(systemName: t.icon).frame(width: 36, height: 34).selectedHighlight(t.name == tool)
                        }
                        .accessibilityLabel(t.title)
                        .accessibilityAddTraits(t.name == tool ? .isSelected : [])
                    }
                    Divider().frame(height: 22).padding(.horizontal, 4)
                    Button { store.edit(["cmd": "magnet", "on": !magnet]) } label: {
                        MagnetGlyph().foregroundStyle(magnet ? Color.accentColor : Color.primary)
                            .frame(width: 36, height: 34).selectedHighlight(magnet)
                    }
                    .accessibilityLabel(drawn.text("magnetTip"))
                    Button { store.edit(["cmd": "lock", "on": !locked]) } label: {
                        Image(systemName: locked ? "lock.fill" : "lock.open").frame(width: 36, height: 34)
                            .foregroundStyle(locked ? Color.accentColor : .primary)
                    }
                    .accessibilityLabel(drawn.text("lockTip"))
                    SelectedDrawingButtons(state: drawn, size: CGSize(width: 36, height: 34))
                    Button(role: .destructive) { store.edit(["cmd": "clearDrawings"]) } label: {
                        Image(systemName: "trash").frame(width: 36, height: 34)
                    }
                    .disabled(!drawn.on("canClear"))
                    .accessibilityLabel(W("removeDrawings"))
                    Button { store.pick(tool: nil); close() } label: {
                        Image(systemName: "xmark").font(.subheadline.weight(.semibold)).frame(width: 36, height: 34)
                    }
                    .accessibilityLabel(W("hideDrawingTools"))
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 6).padding(.vertical, 2)
            }
            .glassCapsule(interactive: true)
            .padding(.horizontal, 10)
            if case let hint = drawn.text("hint"), !hint.isEmpty {
                Text(hint)
                    .font(.caption).padding(.horizontal, 10).padding(.vertical, 4).glassCapsule()
            }
        }
    }
}

/// Debug: CHARTIZER_DO containing "edit" shows the list in edit mode; otherwise the Edit button's own state is untouched.
private struct DebugEditMode: ViewModifier {
    func body(content: Content) -> some View {
        if Platform.debug("DO")?.split(separator: ",").contains("edit") == true {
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
