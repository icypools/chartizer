import SwiftUI

/// The Screener window's connection to the core, which has its state and all its rules (screener_desk.rs): the window
/// sends what the person did and draws the answer. The saved screens live in prefs.json ("screener.screens"), so they
/// sync.
@MainActor @Observable
final class ScreenerDesk {
    private(set) var page = FinPage([:])
    /// The matches (an answer leaves them out while they are the same).
    private(set) var table: FinPage?
    @ObservationIgnored private let id = UUID().uuidString

    var editor: FinPage { FinPage(page.v["editor"] as? [String: Any] ?? [:]) }

    /// A step (screener_desk.rs `act`) and its answer; a run follows in the background.
    func act(_ op: String, _ args: [String: Any] = [:], _ store: Store? = nil) {
        var a = args
        a["desk"] = id
        a["op"] = op
        if table != nil, let k = page.string("tableKey") { a["have"] = k }
        if let store {
            a["prefs"] = LocalPrefs.shared.fileText()
            a["lists"] = store.watchlists.map { ["id": $0.id.uuidString, "name": $0.name, "symbols": $0.symbols] as [String: Any] }
        }
        guard let r = RustCore.call("screenerDo", a) else { return }
        if let t = r["table"] as? [String: Any] { table = FinPage(t) } else if !(r["tableKey"] is String) { table = nil }
        page = FinPage(r)
        if let store {
            if let p = r["prefs"] as? [String: Any] {
                store.noteUserChange()
                store.screens = p["screener.screens"] as? [String] ?? []
            }
            if let e = r["listEdit"] as? [String: Any] { store.applyListEdit(e) }
        }
        if page.bool("load") {
            let id = id
            Task {
                _ = await RustData.reply("screenerRun", ["desk": id])
                act("")
            }
        }
    }
}

/// The screener's words from the core (screener.rs `WORDS`).
private let screenerWords = RustCore.call("screenerWords", [:])?["words"] as? [String: String] ?? [:]
private func SW(_ key: String) -> String { screenerWords[key] ?? key }

struct ScreenerView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var desk = ScreenerDesk()
    @StateVar private var naming: Naming?
    @StateVar private var nameText = ""
    @StateVar private var confirmDelete = false
    @StateVar private var confirmReset = false

    private enum Naming: Identifiable { case saveAs, rename; var id: Int { self == .saveAs ? 0 : 1 } }

    private var page: FinPage { desk.page }
    private var editor: FinPage { desk.editor }
    private func text(_ k: String) -> String { page.string(k) ?? "" }
    private func act(_ op: String, _ args: [String: Any] = [:]) { desk.act(op, args, store) }

    /// A value of the screen being edited, changed with `set`.
    private func field<T>(_ k: String, _ fallback: T) -> Binding<T> {
        Binding(get: { editor.v[k] as? T ?? fallback }, set: { desk.act("set", [k: $0]) })
    }

    private var running: Bool { page.bool("running") }

    var body: some View {
        content
            .onAppear {
                act("open", ["name": store.screenerRequest ?? ""])
                store.screenerRequest = nil
            }
            .onDisappear { desk.act("close") }
            .onChange(of: store.screens) { _, _ in act("") }
            .alert(naming == .rename ? SW("renameTitle") : SW("saveTitle"), isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
                TextField(SW("screenName"), text: $nameText)
                Button(SW("save")) { act(naming == .rename ? "rename" : "saveAs", ["name": nameText]) }
                    .disabled(nameText.trimmingCharacters(in: .whitespaces).isEmpty)
                Button(SW("cancel"), role: .cancel) {}
            }
            .confirmationDialog(text("deleteTitle"), isPresented: $confirmDelete, titleVisibility: .visible) {
                Button(SW("deleteButton"), role: .destructive) { act("delete") }
            }
            .confirmationDialog(SW("resetTitle"), isPresented: $confirmReset, titleVisibility: .visible) {
                Button(SW("resetButton"), role: .destructive) { act("reset") }
            } message: { Text(SW("resetBody")) }
    }

    private func duplicate() { nameText = text("copyName"); naming = .saveAs }
    private func rename() { nameText = text("name"); naming = .rename }
    private func save() { if page.bool("saved") { act("save") } else { duplicate() } }

    @ViewBuilder private var content: some View {
        #if os(iOS)
        NavigationStack {
            List {
                Section {
                    universePicker
                    timeframePicker
                    ForEach(filters, id: \.1.label) { i, f in filterRow(i, f) }
                        .onDelete { for i in $0.reversed() { desk.act("removeFilter", ["i": i]) } }
                    noFilters
                    addFilterMenu
                } header: { Text(SW("filters")) }
                Section {
                    sortPicker
                    Toggle(SW("highest"), isOn: field("desc", true))
                }
                Section {
                    Button { act("run") } label: {
                        HStack { Text(SW(running ? "running" : "run")).fontWeight(.semibold); Spacer(); if running { ProgressView() } }
                    }
                    .disabled(running)
                    if !text("problem").isEmpty { Text(text("problem")).font(.footnote).foregroundStyle(.red) }
                }
                if let r = desk.table {
                    Section {
                        ForEach(r.list("rows"), id: \.symbol) { phoneRow($0, r) }
                    } header: {
                        HStack { Text(text("status")); Spacer(); watchlistMenu }
                    } footer: {
                        VStack(alignment: .leading, spacing: 2) {
                            if !text("note").isEmpty { Text(text("note")) }
                            Text(text("notes"))
                        }
                    }
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .keyboardDoneButton()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { PanelCloseButton() }
                ToolbarItem(placement: .principal) { screenMenu }
                ToolbarItem(placement: .confirmationAction) { Button(SW("save")) { save() }.disabled(!page.bool("canSave")) }
            }
        }
        #else
        HStack(spacing: 0) {
            sidebar.frame(width: 220)
            Divider()
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 10) {
                    PanelCloseButton()
                    Text(text("title")).font(.title3.weight(.semibold)).lineLimit(1)
                    Text(text("badge")).font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    timeframePicker.fixedSize()
                    universePicker.fixedSize()
                }
                .padding([.horizontal, .top], 14).padding(.bottom, 8)
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(filters, id: \.1.label) { i, f in filterRow(i, f) }
                        noFilters
                        HStack(spacing: 12) {
                            addFilterMenu.fixedSize()
                            Spacer()
                            sortPicker.fixedSize()
                            Picker("", selection: field("desc", true)) { Text(SW("highest")).tag(true); Text(SW("lowest")).tag(false) }
                                .labelsHidden().fixedSize()
                        }
                        .padding(.top, 2)
                    }
                    .padding(.horizontal, 14)
                }
                .frame(maxHeight: min(CGFloat(max(filters.count, 1)) * 30 + 44, 290))
                HStack(spacing: 8) {
                    Button(SW(running ? "running" : "run")) { act("run") }.keyboardShortcut(.defaultAction).disabled(running)
                    if running { ProgressView().controlSize(.small) }
                    Text(text("problem")).font(.callout).foregroundStyle(.red).lineLimit(2)
                    Spacer()
                    if page.bool("saved") { Button(SW("delete"), role: .destructive) { confirmDelete = true } }
                    if page.bool("canRevert") { Button(SW("revert")) { act("revert") } }
                    Button(SW(page.bool("saved") ? "save" : "saveAs")) { save() }.disabled(!page.bool("canSave"))
                }
                .padding(.horizontal, 14).padding(.vertical, 10)
                Divider()
                resultsTable
            }
        }
        .frame(width: 1040, height: 700)
        .dismissOnOutsideClick()
        #endif
    }

    #if os(macOS)
    private var sidebar: some View {
        VStack(spacing: 0) {
            List {
                ForEach(page.list("sections"), id: \.title) { s in Section(s.title) { ForEach(s.list("screens"), id: \.id) { screenRow($0) } } }
            }
            .listStyle(.sidebar)
            Divider()
            HStack(spacing: 4) {
                Button { act("new") } label: { Image(systemName: "plus").frame(width: 22, height: 20) }.help(SW("newScreen"))
                Button { duplicate() } label: { Image(systemName: "plus.square.on.square").frame(width: 22, height: 20) }
                    .help(SW("duplicate"))
                Button { confirmDelete = true } label: { Image(systemName: "minus").frame(width: 22, height: 20) }.help(SW("deleteButton")).disabled(!page.bool("saved"))
                Spacer()
                Menu {
                    Button(SW("reset")) { confirmReset = true }.disabled(!page.bool("canReset"))
                } label: { Image(systemName: "ellipsis.circle").frame(width: 22, height: 20) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help(SW("more"))
            }
            .buttonStyle(.borderless).padding(6)
        }
    }

    private func screenRow(_ s: FinPage) -> some View {
        let summary = s.string("summary") ?? ""
        return VStack(alignment: .leading, spacing: 1) {
            Text(s.string("name") ?? "").lineLimit(1)
            Text(summary).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { act("pick", ["id": s.id]) }
        .help(summary)
        .listRowBackground(Capsule().fill(s.bool("selected") ? Color.accentColor.opacity(0.12) : .clear).padding(.horizontal, 6))
        .contextMenu {
            CoreMenuItems(items: s.v.list("menu")) { id in
                // All but Run work on the open screen.
                act("pick", ["id": s.id, "run": id == "run"])
                switch id {
                case "duplicate": duplicate()
                case "rename": rename()
                case "delete": confirmDelete = true
                default: break
                }
            }
        }
    }
    #endif

    /// The phone's title: the screen's name, a menu of the screens and New / Rename / Delete.
    private var screenMenu: some View {
        Menu {
            Button { act("new") } label: { Label(SW("newScreen"), systemImage: "plus") }
            ForEach(page.list("sections"), id: \.title) { g in
                Section(g.title) { ForEach(g.list("screens"), id: \.id) { s in Button(s.string("name") ?? "") { act("pick", ["id": s.id]) } } }
            }
            Section {
                Button { duplicate() } label: { Label(SW("duplicate"), systemImage: "plus.square.on.square") }
                if page.bool("saved") {
                    Button { rename() } label: { Label(SW("rename"), systemImage: "pencil") }
                    Button(role: .destructive) { confirmDelete = true } label: { Label(SW("delete"), systemImage: "trash") }
                }
                if page.bool("canRevert") {
                    Button { act("revert") } label: { Label(SW("revert"), systemImage: "arrow.uturn.backward") }
                }
                if page.bool("canReset") {
                    Button(role: .destructive) { confirmReset = true } label: { Label(SW("reset"), systemImage: "arrow.counterclockwise") }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(text("title")).font(.headline).lineLimit(1)
                Image(systemName: "chevron.down").font(.caption2.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
        .accessibilityLabel(SW("screens"))
    }

    // MARK: Filters

    private var filters: [(Int, FinPage)] { Array(editor.list("filters").enumerated()).map { ($0.offset, $0.element) } }

    @ViewBuilder private var noFilters: some View {
        if filters.isEmpty { Text(SW("noFilters")).font(.callout).foregroundStyle(.secondary) }
    }

    /// `[{id, label}]` as a picker's choices.
    private func choices(_ k: String) -> some View { ForEach(editor.list(k), id: \.id) { Text($0.label).tag($0.id) } }

    private var universePicker: some View {
        Picker(SW("universe"), selection: field("universe", "")) {
            choices("universes")
        }
        #if os(macOS)
        .labelsHidden()
        #endif
    }

    /// Which bars the moving-average, RSI, ADR and ATR filters are worked out on.
    private var timeframePicker: some View {
        Picker(SW("technicalsOn"), selection: field("timeframe", "")) {
            choices("timeframes")
        }
        #if os(macOS)
        .labelsHidden().help(SW("technicalsHelp"))
        #endif
    }

    private var sortPicker: some View {
        Picker(SW("sortBy"), selection: field("sort", "")) {
            choices("sorts")
        }
    }

    private var addFilterMenu: some View {
        Menu {
            ForEach(editor.list("addFilter"), id: \.title) { g in
                Section(g.title) { ForEach(g.list("fields"), id: \.id) { f in Button(f.label) { desk.act("addFilter", ["id": f.id]) } } }
            }
        } label: { Label(SW("addFilter"), systemImage: "plus.circle") }
    }

    @ViewBuilder private func filterRow(_ i: Int, _ f: FinPage) -> some View {
        let label = f.label
        let hint = f.string("hint") ?? ""
        let bound = { (k: String) in Binding(get: { f.string(k) ?? "" }, set: { desk.act(k, ["i": i, "v": $0]) }) }
        #if os(iOS)
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.subheadline)
            if f.bool("choice") { choiceMenu(i, f) } else {
                HStack(spacing: 8) {
                    TextField(SW("min"), text: bound("min")).textFieldStyle(.roundedBorder).keyboardType(.numbersAndPunctuation)
                    Text(SW("to")).foregroundStyle(.secondary)
                    TextField(SW("max"), text: bound("max")).textFieldStyle(.roundedBorder).keyboardType(.numbersAndPunctuation)
                    if !hint.isEmpty { Text(hint).font(.caption).foregroundStyle(.secondary) }
                }
                .autocorrectionDisabled().textInputAutocapitalization(.characters)
            }
        }
        #else
        HStack(spacing: 8) {
            Text(label).lineLimit(1).frame(width: 330, alignment: .leading).help(label)
            if f.bool("choice") { choiceMenu(i, f) } else {
                TextField(SW("min"), text: bound("min")).textFieldStyle(.roundedBorder).frame(width: 90).onSubmit { act("run") }
                Text(SW("to")).foregroundStyle(.secondary)
                TextField(SW("max"), text: bound("max")).textFieldStyle(.roundedBorder).frame(width: 90).onSubmit { act("run") }
                Text(hint).font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Button { desk.act("removeFilter", ["i": i]) } label: { Image(systemName: "minus.circle") }
                .buttonStyle(.borderless).help(SW("removeFilter"))
        }
        #endif
    }

    private func choiceMenu(_ i: Int, _ f: FinPage) -> some View {
        Menu {
            ForEach(f.list("choices"), id: \.label) { c in
                Toggle(c.label, isOn: Binding(get: { c.bool("on") }, set: { desk.act("choice", ["i": i, "v": c.label, "on": $0]) }))
            }
        } label: { Text(f.string("text") ?? "").lineLimit(1) }
        #if os(macOS)
        .frame(maxWidth: 320, alignment: .leading)
        #endif
    }

    // MARK: Results

    private func open(_ symbol: String) {
        store.selectedSymbol = symbol
        dismiss()
    }

    private func tone(_ t: Int) -> Color {
        t > 0 ? .up : t < 0 ? .down : .primary
    }

    private var watchlistMenu: some View {
        let to = page.list("addTo")
        func add(_ l: FinPage) { act("addMatches", ["list": l.v["id"] ?? NSNull()]) }
        return Menu {
            if let new = to.first { Button(new.label) { add(new) } }
            Section(SW("addTo")) { ForEach(to.dropFirst(), id: \.id) { l in Button(l.label) { add(l) } } }
        } label: { Label(SW("addToWatchlist"), systemImage: "text.badge.plus") }
        .disabled(!page.bool("canAdd"))
    }

    /// A match's menu (list_ui.rs, "match").
    private func rowMenu(_ symbol: String) -> some View {
        CoreMenuItems(items: store.listMenu("match", ["symbol": symbol])) { id in
            store.runListItem(id, ["symbol": symbol], openChart: { dismiss() })
            if id == "compare" { dismiss() }
        }
    }

    private func cell(_ row: FinPage, _ i: Int) -> Text {
        let cells = row.strings("cells"), tones = row.v["tones"] as? [Int] ?? []
        return Text(i < cells.count ? cells[i] : "").foregroundStyle(tone(i < tones.count ? tones[i] : 0))
    }

    #if os(iOS)
    /// The core's columns for a phone: the first two, then the one sorted on under its title.
    private func phoneRow(_ row: FinPage, _ table: FinPage) -> some View {
        let compact = table.v["compact"] as? [Int] ?? [], columns = table.list("columns")
        return Button { open(row.symbol) } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    TickerLogo(symbol: row.symbol, size: 26)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(SymbolMap.display(row.symbol)).font(.body.weight(.semibold))
                        Text(row.string("name") ?? "").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 0) {
                        ForEach(Array(compact.enumerated()), id: \.offset) { k, i in
                            HStack(spacing: 4) {
                                if k > 1 { Text(columns[i].label).foregroundStyle(.secondary) }
                                cell(row, i)
                            }
                            .font((k == 0 ? Font.body : .caption).monospacedDigit()).lineLimit(1)
                        }
                    }
                }
                if let d = row.string("detail"), !d.isEmpty {
                    Text(d)
                        .font(.caption2.monospacedDigit()).foregroundStyle(.secondary).lineLimit(2)
                }
            }
        }
        .foregroundStyle(.primary)
        .contextMenu { rowMenu(row.symbol) }
    }
    #else
    private var resultsTable: some View {
        VStack(spacing: 0) {
            if let r = desk.table {
                let columns = r.list("columns")
                HStack(spacing: 10) {
                    Text(text("status")).font(.headline)
                    Text(text("note")).font(.callout).foregroundStyle(.secondary)
                    Spacer()
                    watchlistMenu.fixedSize()
                }
                .padding(.horizontal, 14).padding(.vertical, 8)
                // The columns share the room; more of them than fit scroll sideways, header and rows together.
                let w: CGFloat = max(78, min(96, (1040 - 220 - 28 - 230) / CGFloat(max(columns.count, 1))))
                let full = max(1040 - 221, 28 + 230 + w * CGFloat(columns.count))
                ScrollView(.horizontal) {
                VStack(spacing: 0) {
                HStack(spacing: 0) {
                    Text(SW("symbol")).frame(width: 230, alignment: .leading)
                    ForEach(columns, id: \.id) { c in
                        Button { act("sortBy", ["id": c.id]) } label: {
                            HStack(spacing: 2) {
                                Spacer(minLength: 0)
                                Text(c.label).lineLimit(1)
                                if let a = c.string("arrow"), !a.isEmpty { Image(systemName: "chevron.\(a)").font(.caption2) }
                            }
                            .frame(width: w).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain).help(c.string("help") ?? "")
                    }
                    Spacer(minLength: 0)
                }
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                .padding(.horizontal, 14).padding(.bottom, 4)
                Divider()
                ScrollView(.vertical) {
                    LazyVStack(spacing: 0) {
                        ForEach(r.list("rows"), id: \.symbol) { row in
                            HStack(spacing: 0) {
                                HStack(spacing: 6) {
                                    TickerLogo(symbol: row.symbol)
                                    Text(SymbolMap.display(row.symbol)).fontWeight(.medium).lineLimit(1)
                                    Text(row.string("name") ?? "").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                                .frame(width: 230, alignment: .leading)
                                ForEach(columns.indices, id: \.self) { i in
                                    cell(row, i).monospacedDigit().lineLimit(1)
                                        .frame(width: w, alignment: .trailing)
                                }
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 14).padding(.vertical, 4)
                            .contentShape(Rectangle())
                            .onTapGesture { open(row.symbol) }
                            .help(row.string("chartHelp") ?? "")
                            .contextMenu { rowMenu(row.symbol) }
                        }
                        if !page.bool("canAdd") { Text(SW("emptyBody")).foregroundStyle(.secondary).padding(30) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                }
                .frame(width: full)
                }
                if !text("notes").isEmpty {
                    Divider()
                    Text(text("notes")).font(.caption).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 14).padding(.vertical, 6)
                }
            } else {
                Spacer()
                if running { ProgressView(text("status")) } else { Text(text("status")).foregroundStyle(.secondary) }
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    #endif
}

private extension FinPage {
    var id: String { string("id") ?? "" }
    var label: String { string("label") ?? "" }
    var title: String { string("title") ?? "" }
    var symbol: String { string("symbol") ?? "" }
}
