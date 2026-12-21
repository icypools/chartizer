import SwiftUI
import AppKit

@main
struct ChartizerApp: App {
    @StateVar private var store = Store()
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    init() {
        // Running as a bare SwiftPM binary: make sure we show up as a normal app with a Dock icon.
        NSApplication.shared.setActivationPolicy(.regular)
        // CHARTIZER_VALIDATE=1: print the bar-data check (Validate.swift) and quit.
        if ProcessInfo.processInfo.environment["CHARTIZER_VALIDATE"] != nil {
            NSApplication.shared.setActivationPolicy(.prohibited)
            Task { @MainActor in await DataValidation.run(); exit(0) }
        }
    }

    var body: some Scene {
        // One window group; each window has an id that keys its chart grid in windows.json.
        WindowGroup("Chartizer", for: UUID.self) { $windowID in
            ContentView(windowID: windowID ?? Store.mainWindowID)
                // The chart theme sets the whole app's appearance (dark themes dark, light themes light), so the watchlist,
                // toolbar and drawing tools match. Set on NSApp as well: a nil preferredColorScheme (back to a light theme)
                // left the glass sidebar and tool rail dark until the window lost focus.
                .preferredColorScheme(ThemeState.shared.current.dark ? .dark : .light)
                .onChange(of: ThemeState.shared.id, initial: true) { _, _ in ThemeAppearance.apply() }
                .onAppear { SystemAppearance.observe { dark in if store.appearance == .system { store.systemAppearanceChanged(dark) } } }
                .environment(store)
                .frame(minWidth: 900, minHeight: 560)
                .overlay(alignment: .bottom) { AgentToastView().environment(store) }
                .modifier(UserFileNotices())
                .modifier(BrokerReconnectPrompt(store: store))
                .onAppear {
                    // Test copies (another bundle id) open in the background and never take the keyboard from you.
                    // The data check (CHARTIZER_VALIDATE) only prints: no AI-control socket (it would take over the running
                    // app's) and no sync.
                    if ProcessInfo.processInfo.environment["CHARTIZER_VALIDATE"] != nil { return }
                    if Bundle.main.bundleIdentifier == "local.chartizer" { NSApp.activate(ignoringOtherApps: true) }
                    ControlServer.shared.store = store
                    CloudSync.shared.start(store: store)
                    ControlServer.shared.setEnabled(LocalPrefs.shared.bool("aiControl"))
                }
        }
        defaultValue: { Store.mainWindowID }
        // A unified glass toolbar, level with the window buttons, as in Mail and Finder (no title text: the tab bar
        // and the Window menu show "NVDA · D").
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            CommandGroup(replacing: .newItem) { NewWindowButton(store: store) }
            // ⌘Z / ⇧⌘Z: text being edited first (its own undo), else the last chart or watchlist change.
            CommandGroup(replacing: .undoRedo) {
                Button("Undo") {
                    if NSApp.keyWindow?.firstResponder is NSText { NSApp.sendAction(Selector(("undo:")), to: nil, from: nil) }
                    else { store.undoUserChange() }
                }.keyboardShortcut("z")
                Button("Redo") {
                    if NSApp.keyWindow?.firstResponder is NSText { NSApp.sendAction(Selector(("redo:")), to: nil, from: nil) }
                    else { store.redoUserChange() }
                }.keyboardShortcut("z", modifiers: [.command, .shift])
            }
            CommandGroup(after: .toolbar) {
                Button("Symbol Search…") { store.searchForCompare = false; store.showSearch = true }
                    .keyboardShortcut("k")
                Button("Compare Symbol…") { store.searchForCompare = true; store.showSearch = true }
                    .keyboardShortcut("k", modifiers: [.command, .shift])
            }
        }
        Settings {
            SettingsView().environment(store)
        }
        .windowResizability(.contentMinSize)
    }
}

struct ContentView: View {
    static let panelGap: CGFloat = 16, panelRadius: CGFloat = 18
    @Environment(Store.self) private var store
    @Environment(\.openWindow) private var openWindow
    let windowID: UUID
    @StateVar private var keyMonitor: Any?

    var body: some View {
        @Bindable var store = store
        // The watchlist floats on the right as an inset glass panel, like the sidebars of the system apps. The chart
        // keeps its full plot to the panel's left (the panel's room is a safe-area inset) and is mirrored, blurred,
        // underneath the glass (backgroundExtensionEffect). Drag the panel's left edge to resize it.
        let showWatchlist = store.chartWindows.first { $0.id == windowID }?.showWatchlist ?? true
        GeometryReader { geo in
            let total = geo.size.width
            let maxW = max(210, min(700, total - 500))
            let w = min(maxW, max(210, CGFloat(store.savedWatchlistWidth ?? total * Defaults.watchlistFraction)))
            DetailView(windowID: windowID)
                .safeAreaInset(edge: .trailing, spacing: 0) {
                    if showWatchlist { Color.clear.frame(width: w + Self.panelGap) }
                }
                .overlay(alignment: .trailing) {
                    if showWatchlist {
                        WatchlistView()
                            .frame(width: w)
                            .clipShape(RoundedRectangle(cornerRadius: Self.panelRadius, style: .continuous))
                            .glassPanel(cornerRadius: Self.panelRadius)
                            .overlay(alignment: .leading) {
                                SplitHandle { dx in store.setWatchlistWidth(min(maxW, max(210, w - dx))) }
                                    .frame(width: 8).offset(x: -4)
                            }
                            .padding(.vertical, Self.panelGap / 2).padding(.trailing, Self.panelGap / 2)
                            .transition(.move(edge: .trailing).combined(with: .opacity))
                    }
                }
        }
        .animation(.spring(duration: 0.3), value: showWatchlist)
        // Symbol search floats over the window on glass, like Spotlight; a click outside or Esc closes it.
        .overlay {
            if store.showSearch {
                ZStack(alignment: .top) {
                    Color.black.opacity(0.06).contentShape(Rectangle())
                        .onTapGesture { store.showSearch = false }
                    SearchPanel()
                        .glassPanel(cornerRadius: 22)
                        .shadow(color: .black.opacity(0.18), radius: 24, y: 10)
                        .padding(.top, 70)
                }
                .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.12), value: store.showSearch)
        .onAppear(perform: installTypeToSearch)
        .background(WindowTracker(windowID: windowID, store: store))
        .background(SettingsOpener())
        .onAppear {
            store.ensureWindow(windowID)
            store.openWindowAction = { id in openWindow(value: id) }
            // The main window reopens the other windows that were open at quit.
            if windowID == Store.mainWindowID {
                for w in store.chartWindows where w.id != Store.mainWindowID { openWindow(value: w.id) }
            }
        }
    }

    /// Type anywhere (outside a text field) to open symbol search with that first character. Also follows ⌘ for
    /// magnet mode (snap drawing points while it's held).
    private func installTypeToSearch() {
        guard keyMonitor == nil else { return }
        NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { e in
            let held = e.modifierFlags.contains(.command)
            if MagnetState.shared.held != held { MagnetState.shared.held = held }
            return e
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { MagnetState.shared.held = false }
        }
        // Debug hook CHARTIZER_TYPE=<text>:<ms between keys>:<seconds after launch>, in a test copy: the text typed
        // over the chart as key presses, then what the search field holds written to
        // <data dir>/typed.txt. Checks that fast typing loses no letter.
        if let dir = ProcessInfo.processInfo.environment["CHARTIZER_DATA_DIR"], let ask = ProcessInfo.processInfo.environment["CHARTIZER_TYPE"] {
            let parts = ask.split(separator: ":").map(String.init)
            let (text, gap, after) = (parts.first ?? "", (parts.count > 1 ? Double(parts[1]) ?? 10 : 10) / 1000, parts.count > 2 ? Double(parts[2]) ?? 8 : 8)
            DispatchQueue.main.asyncAfter(deadline: .now() + after) {
                SearchKeys.testing = true
                for (i, ch) in text.enumerated() {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.3 + gap * Double(i)) {
                        if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                                    windowNumber: NSApp.keyWindow?.windowNumber ?? 0, context: nil, characters: String(ch), charactersIgnoringModifiers: String(ch), isARepeat: false, keyCode: 0) {
                            NSApp.postEvent(e, atStart: false)
                        }
                    }
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.3 + gap * Double(text.count) + 1.0) {
                    let field = (SearchKeys.window?.firstResponder as? NSTextView)?.string
                    try? "store=\(store.searchText) field=\(field ?? "none")".write(toFile: dir + "/typed.txt", atomically: true, encoding: .utf8)
                }
            }
        }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { e in
            if store.showSearch {
                // In the search field a letter goes in as a capital at once (the field showed the typed lowercase
                // letter until its next redraw).
                if let tv = SearchKeys.window?.firstResponder as? NSTextView {
                    // The field has just taken focus, which selects what was typed while the panel opened: the
                    // caret goes after it before this key lands, so the key adds to it (NVDA, never VDA). Done here,
                    // on the key itself, because a timer can run after the key.
                    if SearchKeys.fresh {
                        SearchKeys.fresh = false
                        let n = (tv.string as NSString).length
                        if n > 0, tv.selectedRange() == NSRange(location: 0, length: n) { tv.setSelectedRange(NSRange(location: n, length: 0)) }
                    }
                    if e.modifierFlags.intersection([.command, .control, .option]).isEmpty, !tv.hasMarkedText(),
                       let ch = e.characters, ch.count == 1, ch != ch.uppercased() {
                        tv.insertText(ch.uppercased(), replacementRange: tv.selectedRange())
                        return nil
                    }
                    return e
                }
                // The panel is up but its field has no focus yet: Return, Escape and the arrows act on the panel
                // (they went to the watchlist underneath, so Return sometimes opened nothing).
                if [36, 76, 53, 125, 126].contains(Int(e.keyCode)), SearchKeys.handler?(e.keyCode, e.modifierFlags) == true { return nil }
                // Keys typed while the search sheet is still opening (its field not focused yet) go into the query,
                // so fast typing never drops a letter.
                guard e.modifierFlags.intersection([.command, .control, .option]).isEmpty else { return e }
                // Backspace while the sheet opens edits the query: it must never reach the watchlist underneath,
                // where Delete would remove the selected symbol.
                if e.keyCode == 51 || e.keyCode == 117 { if !store.searchText.isEmpty { store.searchText.removeLast() }; return nil }
                guard
                      let ch = e.characters, ch.count == 1, let sc = ch.unicodeScalars.first,
                      CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "!.:/-+*()^= ")).contains(sc) else { return e }
                store.searchText += ch.uppercased()
                return nil
            }
            if SearchKeys.window?.firstResponder is NSTextView { return e }
            let mods = e.modifierFlags.intersection([.command, .control, .option])
            guard mods.isEmpty, let ch = e.charactersIgnoringModifiers, ch.count == 1,
                  let scalar = ch.unicodeScalars.first,
                  CharacterSet.alphanumerics.contains(scalar) else { return e }
            store.searchText = ch.uppercased()
            store.searchForCompare = false
            store.showSearch = true
            return nil
        }
    }
}

// MARK: - Drawing tools: a slim glass capsule floating over the chart's left edge

struct ToolRail: View {
    @Environment(Store.self) private var store
    @StateVar private var hoveredTool: String?


    var body: some View {
        if store.toolRailCollapsed {
            Button { withAnimation(.snappy(duration: 0.2)) { store.toolRailCollapsed = false } } label: {
                Image(systemName: "pencil.tip.crop.circle").frame(width: 24, height: 24)
            }
            .buttonStyle(.borderless)
            .padding(4).glassCapsule()
            .help("Show drawing tools")
            .accessibilityLabel("Show drawing tools")
        } else {
            rail
        }
    }

    private var rail: some View {
        @Bindable var store = store
        return VStack(spacing: 4) {
            Button { withAnimation(.snappy(duration: 0.2)) { store.toolRailCollapsed = true } } label: {
                Image(systemName: "chevron.left").font(.caption.weight(.semibold)).foregroundStyle(.secondary).frame(width: 28, height: 18)
            }
            .buttonStyle(.borderless).help("Hide drawing tools")
            toolButton(nil, icon: "cursorarrow", help: "Cursor")
            Divider().frame(width: 20)
            ForEach(DrawingTool.favorites) { t in toolButton(t, icon: t.icon, help: t.rawValue) }
            Menu {
                ForEach(DrawingTool.allCases.filter { !DrawingTool.favorites.contains($0) }) { t in
                    MenuChoice(t.rawValue, icon: t.icon, selected: store.activeTool == t) { store.activeTool = store.activeTool == t ? nil : t }
                }
            } label: { Image(systemName: "ellipsis") }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).frame(width: 28).help("More drawing tools")
            Divider().frame(width: 20)
            magnetButton
            Button { store.locked.toggle() } label: {
                Image(systemName: store.locked ? "lock.fill" : "lock.open").frame(width: 28, height: 28)
            }
            .buttonStyle(.borderless)
            .foregroundStyle(store.locked ? Color.accentColor : .primary)
            .help(store.locked ? "Unlock chart (allow moving, zooming and drawing)" : "Lock chart in place")
            Button {
                if let s = store.selectedSymbol { store.drawings[s] = [] }
            } label: { Image(systemName: "trash").frame(width: 28, height: 28) }
                .buttonStyle(.borderless).help("Remove all drawings on this symbol")
        }
        .padding(.vertical, 10).padding(.horizontal, 4)
        .glassCapsule()
    }

    /// Magnet mode: lit while snapping is on (switched on here, or while ⌘ is held).
    private var magnetButton: some View {
        let magnet = MagnetState.shared
        return Button { magnet.mode.toggle() } label: {
            MagnetGlyph()
                .foregroundStyle(magnet.active ? Color.accentColor : Color.primary)
                .frame(width: 28, height: 28)
                .selectedHighlight(magnet.active)
        }
        .buttonStyle(.borderless)
        .help(magnet.mode ? "Magnet mode is on: points snap to high, low, open or close (hold ⌘ to place freely)"
                          : "Magnet mode (hold ⌘): points snap to high, low, open or close")
        .accessibilityLabel("Magnet mode")
        .accessibilityAddTraits(magnet.active ? .isSelected : [])
        .animation(.easeOut(duration: 0.12), value: magnet.active)
    }

    private func toolButton(_ t: DrawingTool?, icon: String, help: String) -> some View {
        Button { store.activeTool = t } label: {
            Image(systemName: icon).frame(width: 28, height: 28)
                .selectedHighlight(store.activeTool == t)
        }
        .buttonStyle(.borderless)
        .help(help)
        .onHover { hoveredTool = $0 ? help : (hoveredTool == help ? nil : hoveredTool) }
        .overlay(alignment: .leading) {
            if hoveredTool == help {
                Text(help).font(.caption).padding(.horizontal, 6).padding(.vertical, 3)
                    .glassCapsule()
                    .fixedSize().offset(x: 40).allowsHitTesting(false)
            }
        }
        .zIndex(hoveredTool == help ? 1 : 0)
    }
}

// MARK: - Watchlist (right side)

struct WatchlistView: View {
    @Environment(Store.self) private var store
    @Environment(\.colorScheme) private var scheme
    @StateVar private var sectionEdit: SectionEdit?
    @StateVar private var dragList: UUID?
    @StateVar private var dragX: CGFloat = 0
    @StateVar private var dragOrigin: CGFloat = 0
    @StateVar private var dragShift: CGFloat = 0      // how far the dragged tab's slot has moved since the drag began
    @StateVar private var tabFrames: [UUID: CGRect] = [:]
    private let tabSpacing: CGFloat = 6

    /// Swap the dragged tab with a neighbour once its centre passes the neighbour's centre.
    private func reorderWhileDragging(_ id: UUID, proxy: ScrollViewProxy) {
        guard let i = store.watchlists.firstIndex(where: { $0.id == id }) else { return }
        let centre = dragOrigin + dragX     // where the tab is under the pointer, independent of re-layout timing
        if i + 1 < store.watchlists.count, let n = tabFrames[store.watchlists[i + 1].id], centre > n.midX {
            withAnimation(.easeInOut(duration: 0.18)) { store.moveList(id, by: 1) }
            dragShift += n.width + tabSpacing
            proxy.scrollTo(store.watchlists[min(i + 2, store.watchlists.count - 1)].id)
        } else if i > 0, let p = tabFrames[store.watchlists[i - 1].id], centre < p.midX {
            withAnimation(.easeInOut(duration: 0.18)) { store.moveList(id, by: -1) }
            dragShift -= p.width + tabSpacing
            proxy.scrollTo(store.watchlists[max(i - 2, 0)].id)
        }
    }

    struct SectionEdit: Identifiable {
        var id: String { (old ?? "") + "|new|" + (before ?? "") }
        let old: String?   // nil = new section
        var before: String? = nil   // new section goes right above this ticker
    }
    struct ListNameEdit: Identifiable {
        var id: String { (list?.uuidString ?? "new") }
        let list: UUID?    // nil = new watchlist
        let name: String
    }
    @StateVar private var listNameEdit: ListNameEdit?
    @StateVar private var rowFrames = RowFrames()
    @StateVar private var clickedSymbol: String?
    @FocusState private var listFocused: Bool

    var body: some View {
        @Bindable var store = store
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Menu {
                        Button("Add section…") { sectionEdit = SectionEdit(old: nil) }
                    Divider()
                    ForEach(store.watchlists) { w in
                        MenuChoice(w.name, selected: w.id == store.currentList?.id) { store.selectedListID = w.id }
                    }
                    Divider()
                    Button("New watchlist…") { listNameEdit = ListNameEdit(list: nil, name: "") }
                    Button("Delete this watchlist", role: .destructive) { store.deleteCurrentList() }
                        .disabled(store.watchlists.count < 2)
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help("Lists and sections")
                Text(store.currentList?.name ?? "Watchlist").font(.headline).lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 4)
                Button { store.searchForCompare = false; store.searchText = ""; store.showSearch = true } label: {
                    Image(systemName: "plus")
                }.buttonStyle(.borderless).help("Add symbol")
            }
            .padding(.horizontal, 10).padding(.top, 8).padding(.bottom, 4)
            // One click between lists: a horizontally scrolling strip of list names, the current one highlighted.
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: tabSpacing) {
                        ForEach(Array(store.watchlists.enumerated()), id: \.element.id) { k, w in
                            let on = w.id == store.currentList?.id
                            let dragging = dragList == w.id
                            Text(w.name).font(.system(size: 12, weight: on ? .semibold : .regular)).lineLimit(1)
                                .padding(.horizontal, 10).padding(.vertical, 4)
                                .background(Capsule().fill(on ? Color(white: scheme == .dark ? 0.95 : 0.12) : Color.secondary.opacity(0.12)))
                                .foregroundStyle(on ? Color(white: scheme == .dark ? 0.1 : 1) : Color.primary)
                                .contentShape(Capsule())
                                .background(GeometryReader { g in
                                    Color.clear.preference(key: TabFramesKey.self, value: [w.id: g.frame(in: .named("liststrip"))])
                                })
                                .scaleEffect(dragging ? 1.06 : 1)
                                .shadow(color: .black.opacity(dragging ? 0.25 : 0), radius: 4, y: 2)
                                .offset(x: dragging ? dragX - dragShift : 0)
                                .zIndex(dragging ? 1 : 0)
                                .onTapGesture { store.selectedListID = w.id }
                                // Drag sideways to reorder, like Safari tabs; a plain click still selects.
                                .gesture(DragGesture(minimumDistance: 4, coordinateSpace: .named("liststrip"))
                                    .onChanged { v in
                                        if dragList != w.id {
                                            dragList = w.id; dragShift = 0; dragOrigin = tabFrames[w.id]?.midX ?? 0
                                            store.selectedListID = w.id
                                        }
                                        dragX = v.translation.width
                                        reorderWhileDragging(w.id, proxy: proxy)
                                    }
                                    .onEnded { _ in
                                        withAnimation(.spring(duration: 0.25)) { dragList = nil; dragX = 0; dragShift = 0 }
                                    })
                                .contextMenu {
                                    Button("Move left") { withAnimation { store.moveList(w.id, by: -1) } }.disabled(k == 0)
                                    Button("Move right") { withAnimation { store.moveList(w.id, by: 1) } }
                                        .disabled(k == store.watchlists.count - 1)
                                    Divider()
                                    Button("Rename…") { listNameEdit = ListNameEdit(list: w.id, name: w.name) }
                                    Button("Delete", role: .destructive) { store.deleteList(w.id) }
                                        .disabled(store.watchlists.count < 2)
                                }
                                .help("Click to open · drag to reorder · right-click for more")
                                .id(w.id)
                        }
                    }
                    .padding(.horizontal, 10).padding(.vertical, 3)
                    .fixedSize(horizontal: false, vertical: true)
                    .coordinateSpace(name: "liststrip")
                    .onPreferenceChange(TabFramesKey.self) { tabFrames = $0 }
                }
                .frame(height: 30)
                // Tabs cut by the edges fade out instead of ending in a hard clip; the selected one is
                // scrolled fully into view, also when the window opens.
                .mask(EdgeFade())
                .onChange(of: store.selectedListID) { _, id in
                    if let id { withAnimation { proxy.scrollTo(id, anchor: .center) } }
                }
                .onAppear { if let id = store.currentList?.id { proxy.scrollTo(id, anchor: .center) } }
            }
            .padding(.bottom, 8)
            ColumnHeader()
            Divider()
            let all = store.currentList?.symbols ?? []
            // Rows that are shown: every section header, and tickers whose section isn't collapsed.
            let visible: [(Int, String)] = {
                var out: [(Int, String)] = []
                var hidden = false
                for (i, s) in all.enumerated() {
                    if s.hasPrefix("###") { hidden = store.isCollapsed(String(s.dropFirst(3))); out.append((i, s)) }
                    else if !hidden { out.append((i, s)) }
                }
                return out
            }()
            // No List selection: the table's own selection scrolled rows into view and re-laid out the list when a row
            // was clicked (the jump). A click sets the symbol and the row gets the app's soft highlight; the list
            // scrolls only to bring a symbol picked elsewhere (typed, search, MCP) into view, and only if it's off-screen.
            ScrollViewReader { rows in
            List {
                ForEach(visible, id: \.1) { _, sym in
                    if sym.hasPrefix("###") {
                        SectionHeader(name: String(sym.dropFirst(3)), onEdit: { sectionEdit = $0 })
                            .listRowInsets(EdgeInsets(top: 0, leading: watchInset,
                                                      bottom: 0, trailing: watchInset))
                            .selectionDisabled()
                    } else {
                        WatchRow(symbol: sym, cell: store.cell(sym), widths: store.fittedColWidths)
                            .contentShape(Rectangle())
                            .onTapGesture { clickedSymbol = sym; listFocused = true; store.selectedSymbol = sym }
                            .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .global) }) { rowFrames.rows[sym] = $0 }
                            .onDisappear { rowFrames.rows[sym] = nil }
                            .id(sym)
                            .listRowInsets(EdgeInsets(top: 3, leading: watchInset,
                                                      bottom: 3, trailing: watchInset))
                            .listRowBackground(Capsule().fill(sym == store.selectedSymbol ? Color.accentColor.opacity(0.22) : .clear)
                                .padding(.horizontal, 4).padding(.vertical, 1))
                            .contextMenu {
                                Button("Compare with current chart") { store.addCompare(sym) }
                                FlagMenuItems(symbol: sym)
                                if store.currentList?.isPortfolios == true {
                                    // The Portfolios list follows the saved portfolios: they're edited in their panel.
                                    Button("Edit portfolio…") { store.selectedSymbol = sym; store.panelRequest = PanelRequest(name: "portfolio") }
                                } else {
                                if FuturesInfo.of(sym) != nil, !ContractChoices.of(sym).isEmpty {
                                    Menu("Contract") { ContractMenuItems(symbol: sym) { store.switchContract(row: sym, to: $0) } }
                                }
                                let sections = store.currentList?.sections ?? []
                                if !sections.isEmpty {
                                    Menu("Move to section") {
                                        ForEach(sections, id: \.self) { sec in
                                            Button(sec.capitalized) { store.editCurrentList { $0.move(sym, toSection: sec) } }
                                                .disabled(store.currentList?.section(of: sym) == sec)
                                        }
                                        Divider()
                                        Button("End of list") { store.editCurrentList { $0.move(sym, toSection: nil) } }
                                    }
                                }
                                Button("Add section above…") { sectionEdit = SectionEdit(old: nil, before: sym) }
                                Divider()
                                Button("Remove \(SymbolMap.display(sym))") { store.removeSymbol(sym) }
                                }
                            }
                    }
                }
                // Drag and drop within and between sections; map visible positions back to the full list.
                .onMove { from, to in
                    let src = IndexSet(from.map { visible[$0].0 })
                    let dst = to < visible.count ? visible[to].0 : all.count
                    store.moveSymbols(from: src, to: dst)
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .focused($listFocused)
            .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .global) }) { rowFrames.list = $0 }
            .onChange(of: store.selectedSymbol) { _, sym in
                defer { clickedSymbol = nil }
                guard let sym, sym != clickedSymbol, visible.contains(where: { $0.1 == sym }), !rowFrames.fullyShown(sym) else { return }
                rows.scrollTo(sym)      // no anchor: the least scrolling that shows it (animated, List skipped it)
            }
            // ↑ / ↓ move through the symbols, skipping section headers.
            .onKeyPress(keys: [.upArrow, .downArrow], phases: [.down, .repeat]) { k in
                let syms = visible.map(\.1).filter { !$0.hasPrefix("###") }
                guard !syms.isEmpty else { return .ignored }
                let i = store.selectedSymbol.flatMap { syms.firstIndex(of: $0) }
                let n = k.key == .upArrow ? max((i ?? 1) - 1, 0) : min((i ?? -1) + 1, syms.count - 1)
                store.selectedSymbol = syms[n]
                return .handled
            }
            }
            .overlay {
                if all.isEmpty {
                    ContentUnavailableView("No symbols yet", systemImage: "list.bullet",
                                           description: Text("Search for a symbol (or just start typing), then add it to \(store.currentList?.name ?? "this list")."))
                }
            }
            .contextMenu {
                // Right-click on empty space in the list (rows have their own menu).
                if store.currentList?.isPortfolios == true {
                    Button("New portfolio…") { store.panelRequest = PanelRequest(name: "portfolio") }
                } else {
                Button("Add symbol…") { store.searchForCompare = false; store.searchText = ""; store.showSearch = true }
                Button("Add section…") { sectionEdit = SectionEdit(old: nil) }
                Divider()
                Button("New watchlist…") { listNameEdit = ListNameEdit(list: nil, name: "") }
                if let l = store.currentList { Button("Rename list…") { listNameEdit = ListNameEdit(list: l.id, name: l.name) } }
                }
            }
            // ⌘⌫ removes the selected symbol (as in Finder). A plain Delete did too, so one stray Backspace, say
            // while correcting a ticker being typed, silently dropped a row.
            // ⌥Return: flag the selected symbol (the color used last), or remove its flag.
            .onKeyPress(keys: [.return], phases: .down) { k in
                guard k.modifiers.contains(.option), let s = store.selectedSymbol, !s.hasPrefix("###") else { return .ignored }
                store.toggleFlag(s); return .handled
            }
            .onKeyPress(keys: [.delete, .deleteForward], phases: .down) { k in
                guard k.modifiers.contains(.command), let s = store.selectedSymbol, !s.hasPrefix("###") else { return .ignored }
                store.removeSymbol(s); return .handled
            }
        }
        .sheet(isPresented: Bindable(store).flagColorsShown) { FlagColorsView().environment(store) }
        .sheet(item: $sectionEdit) { e in
            SectionNameSheet(title: e.old == nil ? "New section" : "Rename section", name: e.old?.capitalized ?? "") { n in
                if let old = e.old { store.editCurrentList { $0.renameSection(old, to: n) } }
                else { store.editCurrentList { $0.addSection(n, before: e.before) } }
            }
        }
        .background(GeometryReader { g in
            Color.clear
                .onAppear { store.watchlistWidth = g.size.width }
                .onChange(of: g.size.width) { _, w in store.watchlistWidth = w }
        })
        .sheet(item: $listNameEdit) { e in
            SectionNameSheet(title: e.list == nil ? "New watchlist" : "Rename watchlist", name: e.name, placeholder: "Watchlist name") { n in
                if let id = e.list { store.renameList(id, to: n) } else { store.addList(n) }
            }
        }
    }
}

/// Where the watchlist's rows are on screen, written as they move and read only when deciding whether to scroll (a
/// plain class, so scrolling doesn't re-render the list).
final class RowFrames {
    var rows: [String: CGRect] = [:]
    var list: CGRect = .zero
    func fullyShown(_ s: String) -> Bool {
        guard let r = rows[s], !list.isEmpty else { return false }
        return r.minY >= list.minY - 1 && r.maxY <= list.maxY + 1
    }
}

struct WatchRow: View {
    @Environment(Store.self) private var store
    let symbol: String
    let cell: QuoteCell
    var widths: [CGFloat] = Store.defaultColWidths

    var body: some View {
        let quote = cell.quote
        WatchColumns(widths: widths) {
            HStack(spacing: 6) {
                TickerLogo(symbol: symbol)
                    .overlay(alignment: .leading) { FlagMarker(symbol: symbol).offset(x: -6) }
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 6) {
                        Text(SymbolMap.display(symbol)).fontWeight(.medium).lineLimit(1).truncationMode(.tail)
                            .minimumScaleFactor(0.8).layoutPriority(1)
                        DelayBadge(symbol: symbol).padding(.leading, -4)
                    }
                    // Futures: what the contract is, in the size of the pre/post line.
                    if store.showFuturesNames, let f = FuturesInfo.of(symbol) {
                        Text(f.label).font(.system(size: 9)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
                    } else if let n = subtitle {
                        // Yields, economic series, crypto, indices, spreads: what the ticker is.
                        Text(n).font(.system(size: 9)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.tail)
                    } else if quote?.ext != nil, quote?.extLabel != nil {
                        // The pre / post line under the price runs under the ticker: the ticker stays on the price's line.
                        Text(" ").font(.system(size: 9))
                    }
                }
            }
            .help(SymbolNames.shared.legendLabel(symbol) ?? "")
        } last: {
            VStack(alignment: .trailing, spacing: 0) {
                Text(quote.map { fmt($0.price) } ?? "–").tickFlash(cell.flash)
                if let q = quote, let e = q.ext, let l = q.extLabel {
                    // "post 814.25" under the price; its move against the day's close under the day's change.
                    Text("\(l) \(fmt(e))").foregroundStyle(.secondary).font(.system(size: 9)).fixedSize()
                }
            }
            .monospacedDigit().lineLimit(1)
        } chg: {
            VStack(alignment: .trailing, spacing: 0) {
                Text(quote.map { String(format: "%+.2f%%", $0.changePercent) } ?? "")
                    .foregroundStyle((quote?.change ?? 0) >= 0 ? Color(hex: "#089981") : Color(hex: "#F23645"))
                if let q = quote, q.ext != nil, q.extLabel != nil {
                    Text(String(format: "%+.2f%%", q.extChangePercent ?? 0)).font(.system(size: 9))
                        .foregroundStyle((q.extChangePercent ?? 0) >= 0 ? Color(hex: "#089981") : Color(hex: "#F23645"))
                }
            }
            .monospacedDigit().lineLimit(1)
        }
        .font(.system(size: 12))
        // Every row exactly the same height, whether or not it has a second line (post-market price, name). With
        // heights that varied by row, the list re-measured rows when one was clicked and its scroll position jumped.
        .frame(height: 30)
    }

    /// A name line for tickers that don't say what they are (not plain stocks and ETFs, which have logos).
    private var subtitle: String? {
        if case .remote = LogoResolver.kind(symbol), SymbolMap.cryptoProduct(symbol) == nil { return nil }
        if let e = Expr.parse(symbol), e.orderedSymbols.count > 1 { return "Spread" }
        return SymbolNames.shared.describe(symbol)?.name
    }
}

/// Symbol | Last | Chg% header with drag handles. Dragging a handle resizes the column to its
/// left; double-clicking it resets that column.
struct ColumnHeader: View {
    @Environment(Store.self) private var store
    @StateVar private var dragStart: CGFloat?

    var body: some View {
        // Same column model as the rows, so headers line up at any panel width; handles sit on the column edges.
        // Handles sit on the Symbol|Last and Last|Chg% boundaries; Symbol takes the remaining width.
        WatchColumns(widths: store.fittedColWidths, edge: { $0 < 2 ? AnyView(handle($0 + 1)) : AnyView(EmptyView()) }) {
            Text("Symbol").lineLimit(1)
        } last: {
            Text("Last").lineLimit(1)
        } chg: {
            Text("Chg%").lineLimit(1)
        }
        .font(.caption).foregroundStyle(.secondary)
        .padding(.horizontal, watchInset).padding(.bottom, 4)
    }

    private func handle(_ i: Int) -> some View {
        Rectangle().fill(Color.secondary.opacity(0.35)).frame(width: 1, height: 12)
            .padding(.horizontal, 3)
            .offset(x: 3.5)        // centred on the column edge
            .contentShape(Rectangle())
            .onHover { inside in if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() } }
            .gesture(DragGesture(minimumDistance: 1)
                .onChanged { g in
                    // Handle i is the left edge of column i: dragging right makes that column narrower.
                    if dragStart == nil { dragStart = store.fittedColWidths[i] }
                    store.setColWidth(i, min(220, dragStart! - g.translation.width))
                }
                .onEnded { _ in dragStart = nil })
            .onTapGesture(count: 2) { store.setColWidth(i, nil) }
            .help("Drag to resize · double-click to reset")
    }
}

/// Section header: chevron to collapse, ••• menu on hover, double-click to rename inline.
struct SectionHeader: View {
    @Environment(Store.self) private var store
    let name: String
    let onEdit: (WatchlistView.SectionEdit) -> Void
    @StateVar private var hovering = false
    @StateVar private var renaming = false
    @StateVar private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        let collapsed = store.isCollapsed(name)
        HStack(spacing: 4) {
            Image(systemName: collapsed ? "chevron.right" : "chevron.down")
                .font(.system(size: 9, weight: .bold)).foregroundStyle(.secondary).frame(width: 12)
            if renaming {
                TextField("Section name", text: $draft).textFieldStyle(.plain).font(.caption.weight(.bold))
                    .focused($focused)
                    .onSubmit { commit() }
                    .onExitCommand { renaming = false }
                    .onChange(of: focused) { _, f in if !f { commit() } }
            } else {
                Text(name.uppercased()).font(.caption.weight(.bold)).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.tail)
            }
            Spacer(minLength: 4)
            Menu {
                menuItems
            } label: { Image(systemName: "ellipsis") }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                .opacity(hovering ? 1 : 0)
                .help("Section options")
        }
        .padding(.top, 6)
        .frame(height: 26)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(count: 2) { draft = name.capitalized; renaming = true; focused = true }
        .onTapGesture { store.toggleCollapsed(name) }
        .contextMenu { menuItems }
    }

    @ViewBuilder private var menuItems: some View {
        Button(store.isCollapsed(name) ? "Expand" : "Collapse") { store.toggleCollapsed(name) }
        Button("Rename…") { draft = name.capitalized; renaming = true; focused = true }
        Button("Add section…") { onEdit(.init(old: nil)) }
        Divider()
        Button("Remove section (keep tickers)") { store.editCurrentList { $0.removeSection(name) } }
        Button("Delete section and its tickers", role: .destructive) { store.editCurrentList { $0.deleteSectionAndTickers(name) } }
    }

    private func commit() {
        guard renaming else { return }
        renaming = false
        let n = draft.trimmingCharacters(in: .whitespaces)
        if !n.isEmpty, n.uppercased() != name { store.editCurrentList { $0.renameSection(name, to: n) } }
    }
}

// MARK: - Search (type anywhere)

/// The search panel's keys while its field has no focus yet (the app's key monitor asks; true: handled).
@MainActor enum SearchKeys {
    static var handler: ((UInt16, NSEvent.ModifierFlags) -> Bool)?
    /// True from the panel's opening until the first key that reaches its focused field (the app's key monitor).
    static var fresh = false
    /// The window whose first responder the search keys go by: the key window (a hidden test copy has none: the
    /// CHARTIZER_TYPE hook takes the one whose field has the focus).
    static var testing = false
    static var window: NSWindow? { testing ? NSApp.windows.first { $0.firstResponder is NSTextView } : NSApp.keyWindow }
}

struct SearchPanel: View {
    @Environment(Store.self) private var store
    private func dismiss() { store.showSearch = false }
    @StateVar private var hits: [SearchHit] = []
    @StateVar private var pick = 0
    @StateVar private var hovered: String?
    /// The query `hits` answer: a Return faster than the list takes the query's own first match, not a stale row.
    @StateVar private var hitsFor = ""
    @FocusState private var focused: Bool

    var body: some View {
        @Bindable var store = store
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                PanelCloseButton { dismiss() }
                Text(store.searchForCompare ? "Compare symbol" : "Symbol search").font(.headline)
                Spacer()
            }
            // Tickers read best in capitals: what's typed shows in uppercase (name searches don't care about case).
            TextField("Ticker, name, or a formula like AAPL/COST or (NVDA+AMD)/2",
                      text: Binding(get: { store.searchText }, set: { store.searchText = $0.uppercased() }))
                .autocorrectionDisabled()
                .textFieldStyle(.roundedBorder).font(.title3)
                .focused($focused)
                .onSubmit { choose(currentChoice) }
                .onKeyPress(.downArrow) { pick = min(pick + 1, max(hits.count - 1, 0)); return .handled }
                // ⌘Return compares, ⌥Return adds to the watchlist (at the end), whatever the panel was opened for.
                .onKeyPress(.return, phases: .down) { k in
                    if k.modifiers.contains(.command) { compare(currentChoice); return .handled }
                    if k.modifiers.contains(.option) { store.add(currentChoice, toSection: nil); store.searchText = ""; dismiss(); return .handled }
                    return .ignored
                }
                .onKeyPress(.upArrow) { pick = max(pick - 1, 0); return .handled }
            if Expr.parse(store.searchText) != nil {
                Text("Formula: press Return to chart it. Any tickers with + − × ÷ and parentheses work.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            List(Array(hits.enumerated()), id: \.element.id) { k, h in
                // Fixed columns so every row's symbol, name, exchange and type start at the same x.
                HStack(spacing: 8) {
                    TickerLogo(symbol: h.symbol).frame(width: 30, alignment: .leading)
                    HStack(spacing: 2) {
                        Text(SymbolMap.display(h.symbol)).fontWeight(.semibold).lineLimit(1).truncationMode(.tail)
                        DelayBadge(symbol: h.symbol)
                        if store.watchlists.contains(where: { $0.symbols.contains(h.symbol) }) {
                            Image(systemName: "list.bullet").font(.system(size: 9)).foregroundStyle(.secondary)
                                .help("In your watchlists: \(store.watchlists.filter { $0.symbols.contains(h.symbol) }.map(\.name).joined(separator: ", "))")
                        }
                    }.frame(width: 120, alignment: .leading)
                    Text(h.name).lineLimit(1).truncationMode(.tail).frame(maxWidth: .infinity, alignment: .leading)
                    Text(h.exchange).foregroundStyle(.secondary).font(.caption).lineLimit(1).truncationMode(.tail)
                        .frame(width: 130, alignment: .leading)
                    Group {
                        if !h.kind.isEmpty {
                            Text(h.kind).font(.system(size: 9, weight: .semibold)).foregroundStyle(.secondary).lineLimit(1)
                                .padding(.horizontal, 5).padding(.vertical, 1)
                                .background(Capsule().fill(Color.secondary.opacity(0.15)))
                        }
                    }.frame(width: 64, alignment: .trailing)
                    SearchHitButtons(symbol: h.symbol, onDone: { store.searchText = ""; dismiss() })
                        .opacity(k == pick || hovered == h.id ? 1 : 0)
                        .frame(width: 56)
                }
                .contentShape(Rectangle())
                .onHover { hovered = $0 ? h.id : (hovered == h.id ? nil : hovered) }
                .listRowBackground(Capsule().fill(k == pick ? Color.accentColor.opacity(0.22) : Color.clear).padding(.horizontal, 2))
                .onTapGesture { choose(h.symbol) }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .frame(height: 300)
            HStack {
                Text(store.searchForCompare ? "Return: compare · ⌥Return: add to watchlist · Esc: close"
                                            : "Return: open · ⌘Return: compare · ⌥Return: add to watchlist · Esc: close")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
            }
        }
        .padding(18)
        .frame(width: 700)
        .onDisappear { SearchKeys.handler = nil }
        .onAppear {
            focused = true
            SearchKeys.fresh = true
            SearchKeys.handler = { code, mods in
                switch code {
                case 53: dismiss()
                case 125: pick = min(pick + 1, max(hits.count - 1, 0))
                case 126: pick = max(pick - 1, 0)
                default:
                    if mods.contains(.command) { compare(currentChoice) }
                    else if mods.contains(.option) { store.add(currentChoice, toSection: nil); store.searchText = ""; dismiss() }
                    else { choose(currentChoice) }
                }
                return true
            }
            // The focus asked for before the field was in the window is dropped: ask again. (The caret is put after
            // what was typed meanwhile by the key monitor, on the next key: SearchKeys.fresh.)
            for delay in [0.0, 0.05, 0.15] {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
                    if !(SearchKeys.window?.firstResponder is NSTextView) { focused = false; focused = true }
                }
            }
        }
        .task(id: store.searchText) {
            // Local matches at once; the online ones after a short pause in typing (stale requests are cancelled
            // with the task).
            let q = store.searchText
            let wl = store.watchlists.flatMap(\.symbols)
            let local = searchSymbolsLocal(q, watchlistSymbols: wl)
            if !local.isEmpty || q.isEmpty { hits = local; hitsFor = q; pick = 0 }
            try? await Task.sleep(for: .milliseconds(120))
            guard !Task.isCancelled else { return }
            let r = await searchSymbols(q, watchlistSymbols: wl)
            if !Task.isCancelled, q == store.searchText {
                let p = hits.indices.contains(pick) ? hits[pick].symbol : nil
                hits = r
                hitsFor = q
                pick = p.flatMap { s in r.firstIndex { $0.symbol == s } } ?? 0
            }
        }
    }

    private var currentChoice: String {
        let q: String = store.searchText
        guard Expr.parse(q) == nil else { return q }
        if hitsFor == q { return hits.indices.contains(pick) ? hits[pick].symbol : q }
        // Return came before the list caught up with the typing: the query's own first match.
        return searchSymbolsLocal(q, watchlistSymbols: store.watchlists.flatMap(\.symbols)).first?.symbol ?? q
    }

    private func compare(_ raw: String) {
        let s = raw.trimmingCharacters(in: .whitespaces).uppercased()
        guard !s.isEmpty else { return }
        store.addCompare(s); store.searchText = ""; dismiss()
    }

    private func choose(_ raw: String) {
        let s = raw.trimmingCharacters(in: .whitespaces).uppercased()
        guard !s.isEmpty else { return }
        if store.searchForCompare { store.addCompare(s) } else { store.selectedSymbol = s.replacingOccurrences(of: " ", with: "") }
        store.searchText = ""
        dismiss()
    }
}

// MARK: - Chart + toolbar

struct DetailView: View {
    @Environment(Store.self) private var store
    let windowID: UUID
    @StateVar private var showIndicators = false
    @StateVar private var showMAEditor = false
    @StateVar private var showFinancials = false
    @StateVar private var showCurve = false
    @StateVar private var showOptions = false
    @StateVar private var showPortfolio = false
    @StateVar private var showScreener = false
    @StateVar private var showTimeframes = false
    @StateVar private var barWidth: CGFloat = 1400
    @StateVar private var chartWidth: CGFloat = 1000
    @StateVar private var fit = 0
    @StateVar private var levelWidths: [Int: CGFloat] = [:]
    @StateVar private var quoteWidths: [Int: CGFloat] = [:]
    @StateVar private var quoteDetail = 0

    var body: some View {
        attachPanels(chart)
    }

    @StateVar private var railFrame: CGRect = .zero
    /// Window x where the drawing-tools strip ends: legends of charts under it start past this.

    private var chart: some View {
        ChartGridView(windowID: windowID)
            // The drawing tools float over the chart's left edge (candles and lines run underneath); legends start
            // to the right of them.
            .environment(\.legendClearance, railFrame)
            .extendsUnderSidebar()
            .overlay(alignment: .topLeading) {
                ToolRail()
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { r in
                        withAnimation(.easeOut(duration: 0.15)) { railFrame = r }
                    }
                    .padding(.leading, 8).padding(.vertical, 10).frame(maxHeight: .infinity, alignment: .center)
            }
            // The scale buttons float over the chart's bottom-right corner.
            .overlayPreferenceValue(SourceLabelBottomKey.self, alignment: .bottom) { b in floatingControls(bottom: b) }
            .overlay(alignment: .topLeading) { measuringCopies }
            // The toolbar spans the whole window, the watchlist column included.
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { chartWidth = $0 }
            .onChange(of: chartWidth) { updateBarWidth() }
            .onChange(of: store.savedWatchlistWidth) { updateBarWidth() }
            .onChange(of: showsWatchlist) { updateBarWidth() }
            .onChange(of: barWidth) { refit() }
            .onChange(of: levelWidths) { refit() }
            .onChange(of: quoteWidths) { refit() }
            .toolbar { toolbarContent }
            // "NVDA · D": the window's (or tab's) active chart; shown in the tab bar and the Window menu.
            .navigationTitle(windowTitle)
    }

    private var windowTitle: String {
        var sym = store.selectedSymbol, iv = store.interval
        if windowID != store.liveWindow, let w = store.chartWindows.first(where: { $0.id == windowID }), w.cells.indices.contains(w.active) {
            sym = w.cells[w.active].symbol; iv = w.cells[w.active].interval
        }
        let t = sym.map { "\(SymbolMap.display($0)) · \(iv.rawValue)" } ?? "Chartizer"
        return Bundle.main.bundleIdentifier == "local.chartizer" ? t : t + " (test copy)"
    }

    // MARK: Toolbar
    //
    // A native unified toolbar, so the groups get the system's Liquid Glass (refraction, the scroll-edge blur, Reduce
    // Transparency and Increase Contrast handled by the system): symbol | timeframes | chart type, layout, grid,
    // watchlist, indicators | panels, then the quote and reload on the right. When it gets narrow it gives up room in
    // this order (`fit` levels): 1 tighter groups, 2 panel labels become icons, 3 the layout name becomes its icon,
    // 4 grid and watchlist go in a » menu, 5 (last resort) the starred timeframes fold into the ▾ menu. The quote
    // shortens before level 5. Anything that still doesn't fit goes in the toolbar's own » overflow.

    @ToolbarContentBuilder private var toolbarContent: some ToolbarContent {
        // The left side is one toolbar item holding its own glass groups (the system would draw the items of one
        // placement as a single capsule).
        if #available(macOS 26, *) {
            ToolbarItem(placement: .navigation) { leftGroups }.sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: .navigation) { leftGroups }
        }
        // The quote and reload stay at the window's right edge whatever the groups on the left take.
        if #available(macOS 26, *) { ToolbarSpacer(.flexible) }
        ToolbarItem(placement: .primaryAction) {
            if let s = store.selectedSymbol { TopQuote(cell: store.cell(s), detail: quoteDetail).padding(.leading, 12).padding(.trailing, 6) }
        }
        ToolbarItem(placement: .primaryAction) { ReloadButton() }
    }

    private var leftGroups: some View {
        GlassGroup(spacing: 8) {
            HStack(spacing: 8) {
                symbolGroup(fit).padding(.horizontal, 10).padding(.vertical, 5).glassCapsule()
                timeframeGroup(fit, live: true).padding(.horizontal, 6).padding(.vertical, 3).glassCapsule()
                toolsGroup(fit, live: true).padding(.horizontal, 8).padding(.vertical, 5).glassCapsule()
                panelsGroup(fit, live: true).padding(.horizontal, 8).padding(.vertical, 5).glassCapsule()
                if !store.compareSymbols.isEmpty { compareChips.padding(.horizontal, 8).padding(.vertical, 5).glassCapsule() }
            }
        }
    }

    /// Each level's natural width, and the quote's, measured off screen (nothing in these copies is live).
    private var measuringCopies: some View {
        ZStack(alignment: .topLeading) {
            ForEach(0..<6, id: \.self) { l in
                barGroups(l).fixedSize()
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { levelWidths[l] = $0 }
            }
            if let s = store.selectedSymbol {
                ForEach(0..<3, id: \.self) { d in
                    TopQuoteMeasure(cell: store.cell(s), detail: d).padding(.leading, 12).padding(.trailing, 6).fixedSize()
                        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { quoteWidths[d] = $0 }
                }
            }
        }
        .frame(width: 0, height: 0, alignment: .topLeading)
        .hidden().allowsHitTesting(false).accessibilityHidden(true)
    }

    private func attachPanels<V: View>(_ v: V) -> some View {
        v
        .sheet(isPresented: $showFinancials) {
            if let s = store.selectedSymbol { FinancialsView(symbol: s).environment(store).dismissOnOutsideClick() }
        }
        .sheet(isPresented: $showOptions) {
            if let s = store.selectedSymbol { OptionsView(symbol: s).environment(store).dismissOnOutsideClick() }
        }
        .background(Color.clear.sheet(isPresented: $showCurve) {
            if let s = store.selectedSymbol { FuturesCurveView(symbol: s).environment(store).dismissOnOutsideClick() }
        })
        .background(Color.clear.sheet(isPresented: $showPortfolio) { PortfolioView().environment(store) })
        .background(Color.clear.sheet(isPresented: $showScreener) { ScreenerView().environment(store) })
        .onChange(of: store.panelRequest) { _, r in
            // Panels opened by an AI agent (open_panel).
            guard let r else { return }
            showFinancials = r.name == "financials" && (store.selectedSymbol.map(SymbolMap.hasFinancials) ?? false)
            showCurve = r.name == "curve" && store.selectedSymbol.flatMap(CurveSpec.of) != nil
            showOptions = r.name == "options" && store.selectedSymbol != nil
            showPortfolio = r.name == "portfolio"
            showScreener = r.name == "screener"
            if r.name == "none" { store.showSearch = false }
        }
        .onAppear {
            // Debug hooks (screenshots without clicking): CHARTIZER_FIN / _OPTIONS / _CURVE=SYMBOL open that panel.
            let env = ProcessInfo.processInfo.environment
            for (k, open) in [("CHARTIZER_FIN", { showFinancials = true }), ("CHARTIZER_OPTIONS", { showOptions = true }),
                              ("CHARTIZER_CURVE", { showCurve = true }), ("CHARTIZER_PORTFOLIO", { showPortfolio = true })] as [(String, () -> Void)] {
                if let s = env[k] { store.selectedSymbol = s; DispatchQueue.main.asyncAfter(deadline: .now() + 1) { open() } }
            }
            // CHARTIZER_SCREENER=<screen name>: the Screener open on that screen, run.
            if let n = env["CHARTIZER_SCREENER"] { store.screenerRequest = n; DispatchQueue.main.asyncAfter(deadline: .now() + 1) { showScreener = true } }
        }
    }

    private var showsWatchlist: Bool { store.chartWindows.first { $0.id == windowID }?.showWatchlist ?? true }
    private func updateBarWidth() {
        barWidth = chartWidth + (showsWatchlist ? (store.savedWatchlistWidth ?? 340) : 0)
    }

    /// Picks the roomiest arrangement that fits: the bar's levels first, then a shorter quote, and the starred
    /// timeframes fold away only after that.
    private func refit() {
        // The window buttons, the padding and gaps of the glass groups, the quote's capsule and reload.
        let avail = barWidth - 84 - 5 * 28 - 70
        let order = [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (4, 1), (4, 2), (5, 1), (5, 2)]
        let pick = order.first { l, d in
            (levelWidths[l] ?? .infinity) + (store.selectedSymbol == nil ? 0 : (quoteWidths[d] ?? 0)) <= avail
        } ?? (5, 2)
        if pick.0 != fit { fit = pick.0 }
        if pick.1 != quoteDetail { quoteDetail = pick.1 }
    }

    @ViewBuilder private func barLabel(_ title: String, _ icon: String, _ level: Int) -> some View {
        if level >= 2 { Image(systemName: icon) } else { Label(title, systemImage: icon) }
    }

    /// The groups side by side, for measuring.
    private func barGroups(_ level: Int) -> some View {
        HStack(spacing: 0) {
            symbolGroup(level)
            timeframeGroup(level, live: false)
            toolsGroup(level, live: false)
            panelsGroup(level, live: false)
            compareChips
        }
    }

    private func toolsGroup(_ level: Int, live: Bool) -> some View {
        HStack(spacing: level >= 1 ? 8 : 11) {
            ChartTypeMenu()
            LayoutMenu(compact: level >= 3)
            if level < 4 {
                GridMenuButton(windowID: windowID)
                watchlistToggle
            }
            indicatorsButton(level, live: live)
            if level >= 4 { overflowMenu }
        }
        .padding(.horizontal, 4)
    }

    private func panelsGroup(_ level: Int, live: Bool) -> some View {
        HStack(spacing: level >= 1 ? 8 : 11) {
                Button { showFinancials = true } label: { barLabel("Financials", "chart.bar.doc.horizontal", level) }
                    .buttonStyle(.borderless).fixedSize()
                    .keyboardShortcut(live ? KeyboardShortcut("e", modifiers: [.command]) : nil)
                    .tip("Earnings, revenue, P/E (⌘E)")
                    .disabled(!(store.selectedSymbol.map(SymbolMap.hasFinancials) ?? false))
                Button { showOptions = true } label: {
                    if level >= 2 { OptionsChainIcon() } else { Label { Text("Options") } icon: { OptionsChainIcon() } }
                }
                    .buttonStyle(.borderless).fixedSize()
                    .keyboardShortcut(live ? KeyboardShortcut("o", modifiers: [.command]) : nil)
                    .tip("Options chain and strategy builder (⌘O)")
                    .disabled(store.selectedSymbol.map { OptionVenue.of($0) == .none } ?? true)
                Button { showPortfolio = true } label: { barLabel("Portfolio", "briefcase", level) }
                    .buttonStyle(.borderless).fixedSize()
                    .tip("Portfolios: chart a basket of holdings from a start date")
                Button { showScreener = true } label: { barLabel("Screener", "line.3.horizontal.decrease.circle", level) }
                    .buttonStyle(.borderless).fixedSize()
                    .tip("Stock screener: filter US stocks, ETFs or a watchlist on price, volume, fundamentals and technicals")
                if store.selectedSymbol.flatMap(CurveSpec.of) != nil {
                    Button { showCurve = true } label: { barLabel("Curve", "chart.line.uptrend.xyaxis", level) }
                        .buttonStyle(.borderless).fixedSize()
                        .tip("Futures curve: every contract month, vs 1W / 1M / 3M / 1Y ago")
                }
        }
        .padding(.horizontal, 4)
    }

    @ViewBuilder private var compareChips: some View {
        if !store.compareSymbols.isEmpty {
            HStack(spacing: 8) {
                ForEach(store.compareSymbols, id: \.self) { s in
                    HStack(spacing: 3) {
                        Text(SymbolMap.display(s)).font(.caption)
                        Button { store.compareSymbols.removeAll { $0 == s } } label: { Image(systemName: "xmark.circle.fill") }
                            .buttonStyle(.borderless).font(.caption)
                            .tip("Remove \(SymbolMap.display(s)) from the comparison").accessibilityLabel("Remove \(SymbolMap.display(s)) from the comparison")
                    }
                }
            }
            .padding(.horizontal, 4)
        }
    }


    private func symbolGroup(_ level: Int) -> some View {
        HStack(spacing: 6) {
            Button { store.searchForCompare = false; store.showSearch = true } label: {
                HStack(spacing: 4) {
                    Image(systemName: "magnifyingglass")
                    if let sel = store.selectedSymbol { TickerLogo(symbol: sel) }
                    Text(SymbolMap.display(store.selectedSymbol ?? "Search")).fontWeight(.semibold)
                    if let sel = store.selectedSymbol { DelayBadge(symbol: sel) }
                }
            }.buttonStyle(.borderless).tip("Symbol search (or just start typing)").fixedSize()
            // A future: its other contracts (front, next, third month and the dated ones).
            if let sel = store.selectedSymbol, !ContractChoices.of(sel).isEmpty {
                Menu {
                    ContractMenuItems(symbol: sel) { store.selectedSymbol = $0 }
                } label: { Image(systemName: "chevron.up.chevron.down").font(.caption.weight(.semibold)) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                    .padding(.leading, -4)
                    .tip("Switch contract: front month, next month or a dated contract")
                    .accessibilityLabel("Switch contract").accessibilityIdentifier("contractMenu")
            }
            Button { store.searchForCompare = true; store.searchText = ""; store.showSearch = true } label: {
                Image(systemName: "plus.circle")
            }.buttonStyle(.borderless).tip("Compare or add symbol")
        }
    }

    /// Starred timeframes, always on the bar (plus the active one when it isn't starred); ▾ lists them all.
    @ViewBuilder private func timeframeGroup(_ level: Int, live: Bool) -> some View {
        @Bindable var store = store
        HStack(spacing: level >= 1 ? 0 : 2) {
            ForEach(store.shownIntervals.filter { (level < 5 && store.favoriteIntervals.contains($0)) || $0 == store.interval }) { iv in
                Button { store.interval = iv } label: {
                    Text(iv.rawValue)
                        .fontWeight(store.interval == iv ? .semibold : .regular)
                        .foregroundStyle(store.interval == iv ? Color.accentColor : .primary)
                        .selectedChip(store.interval == iv)
                }
                .buttonStyle(.borderless).fixedSize()
                .tip("\(iv.longName.prefix(1).uppercased() + iv.longName.dropFirst()) chart")
            }
            let chevron = Button { showTimeframes.toggle() } label: { Image(systemName: "chevron.down").padding(.horizontal, 3) }
                .buttonStyle(.borderless).tip("All timeframes (star one to pin it to the bar)")
            if live {
                chevron.popover(isPresented: $showTimeframes, arrowEdge: .bottom) {
                    TimeframePicker(onPick: { showTimeframes = false }).environment(store)
                }
            } else { chevron }
        }
    }

    private var watchlistToggle: some View {
        Button {
            if let i = store.windowIndex(windowID) { store.chartWindows[i].showWatchlist.toggle(); store.scheduleGridSave() }
        } label: { Image(systemName: "sidebar.right") }
            .buttonStyle(.borderless).fixedSize()
            .tip("Show or hide the watchlist in this window")
    }

    @ViewBuilder private func indicatorsButton(_ level: Int, live: Bool) -> some View {
        let b = Button { showIndicators.toggle() } label: { barLabel("Indicators", "function", level) }
            .buttonStyle(.borderless).fixedSize()
            .tip("Indicator library (⌘/)")
        if live {
            b.keyboardShortcut("/", modifiers: [.command])
                .popover(isPresented: $showIndicators) {
                    IndicatorPicker(onEditMAs: { showIndicators = false; DispatchQueue.main.async { showMAEditor = true } })
                        .environment(store).padding()
                }
                .popover(isPresented: $showMAEditor) { MovingAverageEditor().environment(store) }
        } else { b }
    }

    /// Grid and watchlist, when the bar is too narrow for their buttons.
    private var overflowMenu: some View {
        Menu {
            Menu("Charts in this window") {
                ForEach(GridPreset.presets.flatMap(\.1).prefix(14), id: \.self) { p in
                    MenuChoice(p.count == 1 ? "1 chart" : "\(p.name)  (\(p.count) charts)",
                               selected: store.chartWindows.first { $0.id == windowID }?.preset == p) { store.setPreset(p, window: windowID) }
                }
            }
            Button(store.chartWindows.first { $0.id == windowID }?.showWatchlist ?? true ? "Hide watchlist" : "Show watchlist") {
                if let i = store.windowIndex(windowID) { store.chartWindows[i].showWatchlist.toggle(); store.scheduleGridSave() }
            }
        } label: { Image(systemName: "chevron.right.2") }
            .borderlessMenu().menuIndicator(.hidden).fixedSize()
            .tip("More: charts in this window, watchlist")
    }

    /// Floating over the chart's bottom edge: the data source (always: SourceLabel, the core's one rule for every
    /// symbol) and any error on the left; the scale buttons (% log invert ETH auto) on the right as glass capsules
    /// that blend into each other.
    private func floatingControls(bottom: CGFloat?) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            let sym = store.selectedSymbol
            // A grid's charts each show their own (GridCellView.sourceTag).
            let grid = (store.chartWindows.first { $0.id == windowID }?.cells.count ?? 1) > 1
            let source = !grid && sym.flatMap(SourceLabel.text) != nil
            if source || (store.error != nil && !store.bars.isEmpty) {
                HStack(spacing: 6) {
                    if source { BrokerWarning() }
                    if source, let sym { SourceLabel(symbol: sym).foregroundStyle(.secondary) }
                    if let e = store.error, !store.bars.isEmpty { Text(e).foregroundStyle(.red).lineLimit(1) }
                }
                .font(.caption).padding(.horizontal, 10).padding(.vertical, 4).glassCapsule()
            }
            Spacer(minLength: 0)
            ScaleControls()
        }
        // On the price chart: above any indicator pane, the date axis and the lowest row of dividend / earnings
        // bubbles (the core's events.rs LABEL_CLEARANCE), so none is covered (SourceLabelBottomKey).
        .padding(.leading, 60).padding(.trailing, 10).padding(.bottom, bottom ?? 46)
    }
}


/// Settings: a window of its own (⌘, or the toolbar gear) with Safari-style section tabs along the top. It opens
/// centered the first time, is resizable, and remembers its frame and the last section. Esc and ⌘W close it.
struct SettingsView: View {
    @Environment(Store.self) private var store
    @StateVar private var confirmReset = false
    /// Bumped by Reset: the pages read their values again.
    @StateVar private var resets = 0

    var body: some View {
        @Bindable var store = store
        TabView(selection: $store.settingsSection) {
            ForEach(SettingsSection.available) { s in
                page(s)
                    .tabItem { Label(s.title, systemImage: s.icon) }
                    .tag(s)
            }
        }
        .id(resets)
        // A grouped form keeps its rows within about 700 points, centered: up to 780 wide they fill the window.
        .frame(minWidth: 600, idealWidth: 720, maxWidth: 780, minHeight: 420, idealHeight: 600, maxHeight: .infinity)
        .background(SettingsWindowSetup())
        .background {
            // Esc closes the window, like ⌘W.
            Button("") { NSApp.keyWindow?.performClose(nil) }.keyboardShortcut(.cancelAction).hidden()
        }
        .confirmationDialog("Reset all settings to defaults?", isPresented: $confirmReset) {
            Button("Reset", role: .destructive) {
                store.resetToDefaults()
                // The person's own Reset: AI control goes back to its default too (off), the switch and the server.
                LocalPrefs.shared.set(nil, forKey: "aiControl")
                ControlServer.shared.setEnabled(Defaults.aiControl)
                store.showFuturesNames = Defaults.showFuturesNames
                store.toolRailCollapsed = Defaults.toolRailCollapsed
                resets += 1
            }
        } message: {
            Text("Chart options, indicators, moving averages, timeframe and app preferences go back to their defaults. Watchlists, drawings and saved layouts are kept.")
        }
    }

    /// A section's grouped form across the window's full width, over a fixed bottom bar that never covers it.
    private func page(_ s: SettingsSection) -> some View {
        Form { SettingsSectionContent(section: s) }
            .formStyle(.grouped)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    Divider()
                    HStack {
                        Spacer()
                        Button("Reset to Defaults…") { confirmReset = true }
                    }
                    .padding(.horizontal, 20).padding(.vertical, 10)
                }
                .background(.bar)
            }
    }
}

/// Opens the Settings window when an agent asks (open_settings, open_panel settings): SwiftUI only opens it through
/// its own action. Each chart window has one; opening twice just brings the window forward.
private struct SettingsOpener: View {
    @Environment(Store.self) private var store
    @Environment(\.openSettings) private var openSettings
    var body: some View {
        Color.clear.onChange(of: store.settingsOpenRequest) { _, _ in
            if NSApp.keyWindow?.identifier?.rawValue != "chartizer.settings" { openSettings() }
        }
    }
}

/// The Settings window's frame: resizable, centered the first time, then where the person left it.
private struct SettingsWindowSetup: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        DispatchQueue.main.async {
            guard let w = v.window else { return }
            w.identifier = NSUserInterfaceItemIdentifier("chartizer.settings")
            w.styleMask.insert(.resizable)
            if !w.setFrameUsingName("ChartizerSettings") {
                w.setContentSize(NSSize(width: 720, height: min(600, (w.screen?.visibleFrame.height ?? 900) - 120)))
                w.center()
            }
            w.setFrameAutosaveName("ChartizerSettings")
        }
        return v
    }
    func updateNSView(_ nsView: NSView, context: Context) {}
}


/// timeframe dropdown: click a row to switch, click its star to pin it to the top bar.
struct TimeframePicker: View {
    @Environment(Store.self) private var store
    var onPick: () -> Void = {}
    @StateVar private var hovered: Interval?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(store.timeframeGroups) { g in
                    // The heading folds its group; folded, it names the current timeframe when that is inside.
                    Button { store.toggleTimeframeGroup(g.title) } label: {
                        HStack(spacing: 4) {
                            Image(systemName: g.collapsed ? "chevron.right" : "chevron.down").font(.system(size: 8, weight: .bold))
                            Text(g.title.uppercased() + (g.collapsed && g.intervals.contains(store.interval) ? " · \(store.interval.rawValue)" : ""))
                                .font(.caption2.weight(.semibold))
                            Spacer()
                        }
                        .foregroundStyle(.secondary).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .padding(.horizontal, 12).padding(.top, 8).padding(.bottom, 2)
                    .help(g.collapsed ? "Show \(g.title.lowercased())" : "Hide \(g.title.lowercased())")
                    .accessibilityLabel(g.collapsed ? "Show \(g.title.lowercased())" : "Hide \(g.title.lowercased())")
                    if !g.collapsed { ForEach(g.intervals) { iv in row(iv) } }
                }
                Divider().padding(.vertical, 8)
                AddTimeframeRow().padding(.horizontal, 12)
            }
            .padding(.vertical, 6)
        }
        .frame(width: 230, height: 500)
    }

    private func row(_ iv: Interval) -> some View {
        let fav = store.favoriteIntervals.contains(iv)
        return HStack {
            Button { store.interval = iv; onPick() } label: {
                Text(iv.longName).fontWeight(store.interval == iv ? .semibold : .regular)
                    .foregroundStyle(store.interval == iv ? Color.accentColor : .primary)
                    .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if iv.isCustom {
                Button { store.removeTimeframe(iv) } label: {
                    Image(systemName: "trash").foregroundStyle(.secondary).opacity(hovered == iv ? 1 : 0.35)
                }
                .buttonStyle(.borderless).help("Remove this timeframe").accessibilityLabel("Remove \(iv.longName)")
            }
            Button { store.toggleFavorite(iv) } label: {
                Image(systemName: fav ? "star.fill" : "star")
                    .foregroundStyle(fav ? Color(hex: "#F7C600") : Color.secondary)
                    .opacity(fav || hovered == iv ? 1 : 0.35)
            }
            .buttonStyle(.borderless).help(fav ? "Remove from favorites" : "Add to favorites")
        }
        .padding(.horizontal, 12).padding(.vertical, 4)
        .background(hovered == iv ? Color.secondary.opacity(0.12) : .clear)
        .contentShape(Rectangle())
        .onHover { hovered = $0 ? iv : (hovered == iv ? nil : hovered) }
    }
}

private struct TabFramesKey: PreferenceKey {
    static var defaultValue: [UUID: CGRect] = [:]
    static func reduce(value: inout [UUID: CGRect], nextValue: () -> [UUID: CGRect]) { value.merge(nextValue()) { $1 } }
}

/// One column model for the watchlist header and rows: Symbol flexes (up to its saved width, down to 40pt),
/// Last and Chg% are fixed-width and right-aligned, so headers stay aligned with values at any panel width.
struct WatchColumns<A: View, B: View, C: View>: View {

    let widths: [CGFloat]
    var edge: (Int) -> AnyView = { _ in AnyView(EmptyView()) }   // e.g. resize handles on each column's right edge
    @ViewBuilder let symbol: () -> A
    @ViewBuilder let last: () -> B
    @ViewBuilder let chg: () -> C

    var body: some View {
        HStack(spacing: 0) {
            symbol().padding(.trailing, 4).frame(minWidth: 40, idealWidth: widths[0], maxWidth: widths[0], alignment: .leading)
                .overlay(alignment: .trailing) { edge(0) }
                .layoutPriority(1)
            last().minimumScaleFactor(0.7).padding(.trailing, 6).frame(width: widths[1], alignment: .trailing)
                .overlay(alignment: .trailing) { edge(1) }
            chg().minimumScaleFactor(0.7).padding(.trailing, 6).frame(width: widths[2], alignment: .trailing)
                .overlay(alignment: .trailing) { edge(2) }
            Spacer(minLength: 0)
        }
    }
}

/// Quit always works (Dock, ⌘Q, the app menu, an AppleEvent): AppKit refuses to terminate while a sheet is attached
/// ("User canceled"), so open sheets, popovers and modal sessions are closed first. State is saved on the
/// willTerminate notification (Store).
/// The toolbar's Reload button. Its tooltip says when quotes last came, so it alone redraws with each quote refresh
/// (the window around it doesn't).
struct ReloadButton: View {
    @Environment(Store.self) private var store
    var body: some View {
        Button { Task { await store.reloadAll() } } label: { Image(systemName: "arrow.clockwise") }
            .tip(store.lastUpdate.map { "Reload · updated \($0.formatted(date: .omitted, time: .standard))" } ?? "Reload")
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationWillFinishLaunching(_ notification: Notification) {
        // Test copies (CHARTIZER_DATA_DIR / CHARTIZER_HIDDEN) keep URL loading off ~/Library.
        Platform.isolateTestCopyStorage()
        // The Dock's Quit and `tell application … to quit` arrive as a quit Apple Event, which AppKit answers with
        // "User canceled" while a sheet is open, before asking this delegate. Handle it here instead.
        NSAppleEventManager.shared().setEventHandler(self, andSelector: #selector(handleQuit(_:reply:)),
                                                     forEventClass: AEEventClass(kCoreEventClass), andEventID: AEEventID(kAEQuitApplication))
        // ⌘Q with a sheet, an alert or a modal panel open: AppKit disables the Quit menu item then, so the key did
        // nothing. It quits the same way the Dock's Quit does: the panels close, then the app terminates.
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { e in
            guard e.keyCode == 12, e.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting([.capsLock, .numericPad, .function]) == .command,
                  MainActor.assumeIsolated({ Self.hasModals }) else { return e }
            MainActor.assumeIsolated { Self.quitClosingPanels() }
            return nil
        }
        // Debug hook CHARTIZER_PRESS_QUIT=<seconds>: a ⌘Q key press that long after launch (checks the above in a test copy).
        if let t = ProcessInfo.processInfo.environment["CHARTIZER_PRESS_QUIT"].flatMap(Double.init) {
            DispatchQueue.main.asyncAfter(deadline: .now() + t) {
                if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: ProcessInfo.processInfo.systemUptime,
                                            windowNumber: NSApp.keyWindow?.windowNumber ?? 0, context: nil, characters: "q", charactersIgnoringModifiers: "q", isARepeat: false, keyCode: 12) {
                    NSApp.postEvent(e, atStart: false)
                }
            }
        }
        // A toolbar item that holds several controls gets the first control's tooltip for all of them; each control
        // carries its own (`tip`), so the item's is cleared.
        // SwiftUI sets the item's tooltip again when it updates the toolbar, so it is cleared after each window update
        // (no timer: nothing runs while nothing changes).
        NotificationCenter.default.addObserver(forName: NSWindow.didUpdateNotification, object: nil, queue: .main) { n in
            MainActor.assumeIsolated {
                // Only items wide enough to hold a group of controls (a single button keeps its own tooltip).
                for item in (n.object as? NSWindow)?.toolbar?.items ?? [] where item.toolTip != nil && (item.view?.frame.width ?? 0) > 120 {
                    item.toolTip = nil
                }
            }
        }
        // Debug hook for test copies: CHARTIZER_HIDDEN=1 runs without a Dock icon, never comes to the front, and
        // keeps every window below the desktop picture, where nobody sees or clicks it. Window captures
        // (`screencapture -l`, which needs the window on a screen) and the MCP screenshot still work.
        if ProcessInfo.processInfo.environment["CHARTIZER_HIDDEN"] == "1" {
            NSApp.setActivationPolicy(.accessory)
            let below = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopWindow)) - 1)
            // A window is pushed down as soon as it updates or becomes key (before it's drawn on screen), and a
            // timer catches anything else.
            let push: @Sendable (Any) -> Void = { _ in
                MainActor.assumeIsolated {
                    for w in NSApp.windows where !w.isMiniaturized {
                        // Back on the screen if it's off every screen (a display was unplugged): captures need it there.
                        if let vis = NSScreen.main?.visibleFrame, !NSScreen.screens.contains(where: { $0.visibleFrame.intersects(w.frame) }) {
                            w.setFrameOrigin(NSPoint(x: vis.minX + 40, y: vis.maxY - w.frame.height - 40))
                        }
                        guard w.level != below else { continue }
                        w.level = below
                        w.ignoresMouseEvents = true
                        w.orderBack(nil)
                    }
                    if NSApp.isActive { NSApp.deactivate() }
                }
            }
            for n in [NSWindow.didUpdateNotification, NSWindow.didBecomeKeyNotification, NSWindow.didBecomeMainNotification] {
                NotificationCenter.default.addObserver(forName: n, object: nil, queue: .main) { push($0) }
            }
            // CHARTIZER_PUSH_EVERY=<s> spaces that timer out (scripts/idle-wakeups.sh: its ten wake-ups a second
            // would hide the app's own).
            let every = Double(ProcessInfo.processInfo.environment["CHARTIZER_PUSH_EVERY"] ?? "") ?? 0.1
            Timer.scheduledTimer(withTimeInterval: max(0.1, every), repeats: true) { push($0) }
            // Debug hook for checking what runs while no chart can be seen (Platform.chartsShowing):
            // CHARTIZER_WINDOW_STATE=shown|minimized|hidden, 20 s after launch (CHARTIZER_WINDOW_AFTER=<s>), shows the
            // app (a test copy starts hidden), minimises its windows or hides the app.
            if let state = ProcessInfo.processInfo.environment["CHARTIZER_WINDOW_STATE"] {
                let after = Double(ProcessInfo.processInfo.environment["CHARTIZER_WINDOW_AFTER"] ?? "") ?? 20
                DispatchQueue.main.asyncAfter(deadline: .now() + after) {
                    switch state {
                    case "minimized": NSApp.unhide(nil); NSApp.windows.filter { $0.isVisible && $0.styleMask.contains(.miniaturizable) }.forEach { $0.miniaturize(nil) }
                    case "hidden": NSApp.unhide(nil); NSApp.hide(nil)
                    default: NSApp.unhide(nil)
                    }
                }
            }
        }
    }

    @objc func handleQuit(_ event: NSAppleEventDescriptor, reply: NSAppleEventDescriptor) {
        MainActor.assumeIsolated { Self.quitClosingPanels() }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        MainActor.assumeIsolated { () -> NSApplication.TerminateReply in
            guard Self.hasModals else { return .terminateNow }
            Self.quitClosingPanels()
            return .terminateCancel      // quitClosingPanels terminates once the panels are gone
        }
    }

    /// SwiftUI owns its sheets, so they're closed through the app's state (as `open_panel none` does); once none is
    /// attached, terminate. If something still holds on after about a second, save and exit anyway.
    @MainActor static func quitClosingPanels(attempt: Int = 0) {
        if let store = ControlServer.shared.store {
            store.panelRequest = PanelRequest(name: "none")
            store.showSearch = false
        }
        closeModals()
        if !hasModals {
            DispatchQueue.main.async { NSApp.terminate(nil) }
        } else if attempt < 6 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { quitClosingPanels(attempt: attempt + 1) }
        } else {
            if let store = ControlServer.shared.store { store.saveGridNow(); store.saveUIStateNow() }
            exit(0)
        }
    }

    @MainActor static var hasModals: Bool { NSApp.modalWindow != nil || NSApp.windows.contains { $0.attachedSheet != nil } }

    @MainActor static func closeModals() {
        if NSApp.modalWindow != nil { NSApp.abortModal() }
        // One pass over a snapshot of the windows: ending a sheet may only detach it on the next run loop turn.
        for w in NSApp.windows {
            if let sheet = w.attachedSheet { w.endSheet(sheet); sheet.orderOut(nil) }
        }
        for w in NSApp.windows where w.isVisible && w.className.contains("Popover") { w.orderOut(nil) }
    }
}

/// The draggable left edge of the watchlist panel.
struct SplitHandle: View {
    let onDrag: (CGFloat) -> Void
    @StateVar private var last: CGFloat = 0
    var body: some View {
        Color.clear.frame(width: 1)
            .padding(.horizontal, 3).contentShape(Rectangle())
            .onHover { if $0 { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() } }
            .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { g in onDrag(g.translation.width - last); last = g.translation.width }
                .onEnded { _ in last = 0 })
            .padding(.horizontal, -3)
    }
}

/// Puts every window, panel, sheet and popover in the theme's appearance at once.
enum ThemeAppearance {
    @MainActor static func apply() {
        let a = NSAppearance(named: ThemeState.shared.current.dark ? .darkAqua : .aqua)
        NSApp.appearance = a
        for w in NSApp.windows {
            w.appearance = a
            // Glass and vibrancy views redraw for the new appearance now, not on the next focus change.
            w.contentView?.needsDisplay = true
            w.contentView?.needsLayout = true
            w.invalidateShadow()
        }
    }
}

