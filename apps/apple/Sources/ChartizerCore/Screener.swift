import SwiftUI

/// The stock screener (chartizer_core::screener, chartizer_data::screener): screens are a universe (US stocks, US
/// ETFs or a watchlist), filters on price, volume, fundamentals and technicals, and a sort. The saved ones live in
/// prefs.json ("screener.screens"), so they sync. The fields, the checks, the fetching and the results table are the
/// core's; this keeps the Store's copy and the views.
struct ScreenField: Identifiable, Equatable {
    let id: String
    /// The name by the screen's timeframe: "Price vs 50-Day Average %" reads "50-Week" on a weekly screen.
    let labels: [String: String]
    let group: String
    let unit: String
    let choices: [String]
    let sortable: Bool

    func label(_ timeframe: String) -> String { labels[timeframe] ?? labels["1d"] ?? id }
}

struct ScreenFilter: Identifiable, Equatable {
    var id = UUID()
    var field: String
    var min = ""
    var max = ""
    var values: [String] = []
}

struct ScreenDraft: Identifiable {
    var id = ""
    var name = ""
    var builtin = false
    var universe = "us_stocks"
    /// The bars the technical filters are worked out on: "1h", "1d", "1w", "1q" or "1y".
    var timeframe = "1d"
    var filters: [ScreenFilter] = []
    var sort = "volume"
    var desc = true
    var summary = ""

    init() {}

    /// A screen as the core's view gives it.
    init(_ v: [String: Any]) {
        id = v["id"] as? String ?? ""
        name = v["name"] as? String ?? ""
        builtin = v["builtin"] as? Bool ?? false
        universe = v["universe"] as? String ?? "us_stocks"
        timeframe = v["timeframe"] as? String ?? "1d"
        sort = v["sort"] as? String ?? "volume"
        desc = v["desc"] as? Bool ?? true
        summary = v["summary"] as? String ?? ""
        filters = ((v["filters"] as? [[String: Any]]) ?? []).map { f in
            ScreenFilter(field: f["field"] as? String ?? "", min: f["minText"] as? String ?? "", max: f["maxText"] as? String ?? "",
                         values: f["values"] as? [String] ?? [])
        }
    }

    /// The screen as the core reads it (bounds as typed: "1.5B").
    var json: [String: Any] {
        ["id": builtin ? "" : id, "name": name, "universe": universe, "timeframe": timeframe, "sort": sort, "desc": desc,
         "filters": filters.map { f -> [String: Any] in
             f.values.isEmpty ? ["field": f.field, "min": f.min, "max": f.max] : ["field": f.field, "values": f.values]
         }]
    }

    /// What makes two drafts the same screen (the filters' own ids aside).
    var key: String {
        (try? JSONSerialization.data(withJSONObject: json, options: [.sortedKeys])).flatMap { String(data: $0, encoding: .utf8) } ?? ""
    }
}

struct ScreenRow: Identifiable {
    let id: String
    let name: String
    let cells: [String]
    let tones: [Int]
}

struct ScreenResults {
    var columns: [(id: String, label: String, title: String)] = []
    var rows: [ScreenRow] = []
    var symbols: [String] = []
    var notes: [String] = []
    var matched = 0

    init(_ v: [String: Any]) {
        columns = ((v["columns"] as? [[String: Any]]) ?? []).map { ($0["id"] as? String ?? "", $0["label"] as? String ?? "", $0["title"] as? String ?? "") }
        rows = ((v["rows"] as? [[String: Any]]) ?? []).map {
            ScreenRow(id: $0["symbol"] as? String ?? "", name: $0["name"] as? String ?? "", cells: $0["cells"] as? [String] ?? [],
                      tones: ($0["tones"] as? [NSNumber])?.map(\.intValue) ?? [])
        }
        symbols = v["symbols"] as? [String] ?? []
        notes = v["notes"] as? [String] ?? []
        matched = (v["matched"] as? NSNumber)?.intValue ?? rows.count
    }
}

struct ScreenerCatalog {
    var saved: [ScreenDraft] = []
    var builtin: [ScreenDraft] = []
    var fields: [ScreenField] = []
    var groups: [String] = []
    var universes: [(id: String, label: String)] = []
    var timeframes: [(id: String, label: String)] = []

    func field(_ id: String) -> ScreenField? { fields.first { $0.id == id } }

    /// The screener's words from the core (screener.rs `WORDS`), `{name}`, `{n}` and `{m}` filled in.
    static let words: [String: String] = (RustCore.call("screener", ["prefs": "{}", "watchlists": [String]()])?["words"] as? [String: String]) ?? [:]
    static func w(_ key: String, name: String = "", n: Int = 0, m: Int = 0) -> String {
        (words[key] ?? key).replacingOccurrences(of: "{name}", with: name)
            .replacingOccurrences(of: "{n}", with: "\(n)").replacingOccurrences(of: "{m}", with: "\(m)")
    }
}

private func W(_ key: String, name: String = "", n: Int = 0, m: Int = 0) -> String { ScreenerCatalog.w(key, name: name, n: n, m: m) }

extension Store {
    /// The saved screens as the core reads them.
    var screenPrefsText: String {
        let m: [String: Any] = screens.isEmpty ? [:] : ["screener.screens": screens]
        return (try? JSONSerialization.data(withJSONObject: m, options: [.sortedKeys])).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
    }

    /// The screens, the fields a filter can be on and the universes (the watchlists among them).
    func screenerCatalog() -> ScreenerCatalog {
        let names: [String] = watchlists.filter { !$0.isPortfolios }.map(\.name)
        let v: [String: Any] = RustCore.call("screener", ["prefs": screenPrefsText, "watchlists": names]) ?? [:]
        var c = ScreenerCatalog()
        c.saved = ((v["saved"] as? [[String: Any]]) ?? []).map(ScreenDraft.init)
        c.builtin = ((v["builtin"] as? [[String: Any]]) ?? []).map(ScreenDraft.init)
        c.groups = v["groups"] as? [String] ?? []
        c.fields = ((v["fields"] as? [[String: Any]]) ?? []).map {
            ScreenField(id: $0["id"] as? String ?? "", labels: $0["labels"] as? [String: String] ?? [:], group: $0["group"] as? String ?? "",
                        unit: $0["unit"] as? String ?? "", choices: $0["choices"] as? [String] ?? [], sortable: $0["sortable"] as? Bool ?? false)
        }
        c.universes = ((v["universes"] as? [[String: Any]]) ?? []).map { ($0["id"] as? String ?? "", $0["label"] as? String ?? "") }
        c.timeframes = ((v["timeframes"] as? [[String: Any]]) ?? []).map { ($0["id"] as? String ?? "", $0["label"] as? String ?? "") }
        return c
    }

    /// One edit of the saved screens (screener.rs `edit`); the core's message when it is refused.
    @discardableResult func editScreens(_ op: [String: Any]) -> String? {
        let r: [String: Any] = RustCore.call("screenerEdit", ["prefs": screenPrefsText, "op": op]) ?? [:]
        guard let t = r["prefs"] as? String else { return r["error"] as? String ?? "Couldn't change the screen" }
        noteUserChange()
        takeScreenPrefs(t)
        return nil
    }

    /// The saved screens from a prefs.json text (an edit's answer, AI control).
    func takeScreenPrefs(_ text: String) {
        let m: [String: Any] = ((try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any]) ?? [:]
        let s: [String] = m["screener.screens"] as? [String] ?? []
        if s != screens { screens = s }
    }

    /// Adds symbols to a watchlist (by id), or to a new one named `name`; the ones already there are skipped.
    /// Returns how many were added.
    @discardableResult func addScreenResults(_ symbols: [String], to list: UUID?, newName: String) -> Int {
        var target = list
        if target == nil {
            var n = newName.trimmingCharacters(in: .whitespaces)
            if n.isEmpty { n = W("listName") }
            let taken = Set(watchlists.map { $0.name.lowercased() })
            var name = n, k = 2
            while taken.contains(name.lowercased()) { name = "\(n) \(k)"; k += 1 }
            let id = UUID()
            applyListEdit(["op": "addList", "name": name, "id": id.uuidString])
            target = id
        }
        guard let i = watchlists.firstIndex(where: { $0.id == target }) else { return 0 }
        let have = Set(watchlists[i].symbols)
        let new = symbols.filter { !have.contains($0) }
        if !new.isEmpty { watchlists[i].symbols.append(contentsOf: new) }
        if selectedListID != target { selectedListID = target }
        return new.count
    }
}

struct ScreenerView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var catalog = ScreenerCatalog()
    @StateVar private var draft = ScreenDraft()
    @StateVar private var results: ScreenResults?
    @StateVar private var running = false
    @StateVar private var message: String?
    @StateVar private var runID = 0
    @StateVar private var naming: Naming?
    @StateVar private var nameText = ""
    @StateVar private var confirmDelete = false
    @StateVar private var confirmReset = false
    @StateVar private var added: String?

    private enum Naming: Identifiable { case saveAs, rename; var id: Int { self == .saveAs ? 0 : 1 } }

    private var saved: ScreenDraft? { draft.builtin ? nil : catalog.saved.first { $0.id == draft.id } }
    private var dirty: Bool { saved.map { $0.key != draft.key } ?? !draft.builtin }

    var body: some View {
        content
            .onAppear { load() }
            .onChange(of: store.screens) { _, _ in catalog = store.screenerCatalog() }
            .alert(naming == .rename ? W("renameTitle") : W("saveTitle"), isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
                TextField(W("screenName"), text: $nameText)
                Button(W("save")) { finishNaming() }
                Button(W("cancel"), role: .cancel) {}
            }
            .confirmationDialog(W("deleteTitle", name: draft.name), isPresented: $confirmDelete, titleVisibility: .visible) {
                Button(W("deleteButton"), role: .destructive) { delete() }
            }
            .confirmationDialog(W("resetTitle"), isPresented: $confirmReset, titleVisibility: .visible) {
                Button(W("resetButton"), role: .destructive) {
                    message = store.editScreens(["op": "reset"])
                    if !draft.builtin { pick(catalog.builtin.first ?? ScreenDraft()) }
                }
            } message: { Text(W("resetBody")) }
    }

    @ViewBuilder private var content: some View {
        #if os(iOS)
        NavigationStack {
            List {
                Section {
                    universePicker
                    timeframePicker
                    ForEach($draft.filters) { $f in filterRow($f) }
                        .onDelete { draft.filters.remove(atOffsets: $0) }
                    addFilterMenu
                } header: { Text(W("filters")) }
                Section {
                    sortPicker
                    Toggle(W("highest"), isOn: $draft.desc)
                }
                Section {
                    Button { run() } label: {
                        HStack { Text(running ? W("running") : W("run")).fontWeight(.semibold); Spacer(); if running { ProgressView() } }
                    }
                    .disabled(running)
                    if let m = message { Text(m).font(.footnote).foregroundStyle(.red) }
                }
                if let r = results {
                    Section {
                        ForEach(r.rows) { row in phoneRow(row, r) }
                    } header: {
                        HStack { Text(resultsTitle(r)); Spacer(); watchlistMenu(r) }
                    } footer: {
                        VStack(alignment: .leading, spacing: 2) { ForEach(r.notes, id: \.self) { Text($0) } }
                    }
                }
            }
            .navigationBarTitleDisplayMode(.inline)
            .keyboardDoneButton()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { PanelCloseButton() }
                ToolbarItem(placement: .principal) { screenMenu }
                ToolbarItem(placement: .confirmationAction) { Button(W("save")) { save() }.disabled(!dirty && !draft.builtin) }
            }
        }
        #else
        HStack(spacing: 0) {
            sidebar.frame(width: 220)
            Divider()
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 10) {
                    PanelCloseButton()
                    Text(draft.name.isEmpty ? W("newScreen") : draft.name).font(.title3.weight(.semibold)).lineLimit(1)
                    if draft.builtin { Text(W("builtIn")).font(.caption).foregroundStyle(.secondary) }
                    else if dirty { Text(saved == nil ? W("new") : W("edited")).font(.caption).foregroundStyle(.secondary) }
                    Spacer()
                    timeframePicker.fixedSize()
                    universePicker.fixedSize()
                }
                .padding([.horizontal, .top], 14).padding(.bottom, 8)
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach($draft.filters) { $f in filterRow($f) }
                        HStack(spacing: 12) {
                            addFilterMenu.fixedSize()
                            Spacer()
                            sortPicker.fixedSize()
                            Picker("", selection: $draft.desc) { Text(W("highest")).tag(true); Text(W("lowest")).tag(false) }
                                .labelsHidden().fixedSize()
                        }
                        .padding(.top, 2)
                    }
                    .padding(.horizontal, 14)
                }
                .frame(maxHeight: min(CGFloat(draft.filters.count) * 30 + 44, 290))
                HStack(spacing: 8) {
                    Button(running ? W("running") : W("run")) { run() }.keyboardShortcut(.defaultAction).disabled(running)
                    if running { ProgressView().controlSize(.small) }
                    if let m = message { Text(m).font(.callout).foregroundStyle(.red).lineLimit(2) }
                    Spacer()
                    if saved != nil { Button(W("delete"), role: .destructive) { confirmDelete = true } }
                    if saved != nil && dirty { Button(W("revert")) { if let s = saved { draft = s } } }
                    Button(saved == nil ? W("saveAs") : W("save")) { save() }.disabled(saved != nil && !dirty)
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

    // MARK: Screens

    private func load() {
        catalog = store.screenerCatalog()
        let wanted = store.screenerRequest?.lowercased()
        store.screenerRequest = nil
        let all = catalog.saved + catalog.builtin
        if let w = wanted, let s = all.first(where: { $0.name.lowercased() == w || $0.id.lowercased() == w }) {
            pick(s)
        } else if draft.name.isEmpty, draft.filters.isEmpty, let s = all.first {
            pick(s)
        }
    }

    private func pick(_ s: ScreenDraft, run now: Bool = true) {
        draft = s
        results = nil
        message = nil
        added = nil
        if now { run() }
    }

    private func newScreen() {
        var d = ScreenDraft()
        d.filters = [ScreenFilter(field: "price", min: "5"), ScreenFilter(field: "volume", min: "500K")]
        d.sort = "change"
        draft = d
        results = nil
        message = nil
    }

    private func save() {
        if saved == nil { nameText = draft.builtin ? W("copyName", name: draft.name) : draft.name; naming = .saveAs; return }
        message = store.editScreens(["op": "save", "screen": draft.json])
        if message == nil { reloadDraft(named: draft.name) }
    }

    private func finishNaming() {
        let n = nameText.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty, let mode = naming else { return }
        if mode == .rename {
            message = store.editScreens(["op": "rename", "id": draft.id, "to": n])
        } else {
            var d = draft
            d.name = n
            d.builtin = false
            d.id = ""
            message = store.editScreens(["op": "save", "screen": d.json])
        }
        if message == nil { reloadDraft(named: n) }
    }

    /// The saved screen as the core wrote it (its id, its bounds normalized).
    private func reloadDraft(named n: String) {
        catalog = store.screenerCatalog()
        if let s = catalog.saved.first(where: { $0.name.lowercased() == n.lowercased() }) { draft = s }
    }

    private func delete() {
        message = store.editScreens(["op": "delete", "id": draft.id])
        catalog = store.screenerCatalog()
        if message == nil { pick(catalog.saved.first ?? catalog.builtin.first ?? ScreenDraft(), run: false) }
    }

    #if os(macOS)
    private var sidebar: some View {
        VStack(spacing: 0) {
            List {
                if !catalog.saved.isEmpty {
                    Section(W("myScreens")) { ForEach(catalog.saved) { screenRow($0) } }
                }
                Section(W("builtIn")) { ForEach(catalog.builtin) { screenRow($0) } }
            }
            .listStyle(.sidebar)
            Divider()
            HStack(spacing: 4) {
                Button { newScreen() } label: { Image(systemName: "plus").frame(width: 22, height: 20) }.help(W("newScreen"))
                Button { nameText = W("copyName", name: draft.name); naming = .saveAs } label: { Image(systemName: "plus.square.on.square").frame(width: 22, height: 20) }
                    .help(W("duplicate"))
                Button { confirmDelete = true } label: { Image(systemName: "minus").frame(width: 22, height: 20) }.help(W("deleteButton")).disabled(saved == nil)
                Spacer()
                Menu {
                    Button(W("reset")) { confirmReset = true }.disabled(catalog.saved.isEmpty)
                } label: { Image(systemName: "ellipsis.circle").frame(width: 22, height: 20) }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize().help(W("more"))
            }
            .buttonStyle(.borderless).padding(6)
        }
    }

    private func screenRow(_ s: ScreenDraft) -> some View {
        let on = s.id == draft.id && s.builtin == draft.builtin
        return VStack(alignment: .leading, spacing: 1) {
            Text(s.name).lineLimit(1)
            Text(s.summary).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { pick(s) }
        .help(s.summary)
        .listRowBackground(Capsule().fill(on ? Color.accentColor.opacity(0.12) : .clear).padding(.horizontal, 6))
        .contextMenu {
            Button(W("runShort")) { pick(s) }
            Button(W("duplicate")) { draft = s; nameText = W("copyName", name: s.name); naming = .saveAs }
            if !s.builtin {
                Button(W("rename")) { draft = s; nameText = s.name; naming = .rename }
                Button(W("delete"), role: .destructive) { draft = s; confirmDelete = true }
            }
        }
    }
    #endif

    /// The phone's title: the screen's name, a menu of the screens and New / Rename / Delete.
    private var screenMenu: some View {
        Menu {
            Button { newScreen() } label: { Label(W("newScreen"), systemImage: "plus") }
            if !catalog.saved.isEmpty {
                Section(W("myScreens")) { ForEach(catalog.saved) { s in Button(s.name) { pick(s) } } }
            }
            Section(W("builtIn")) { ForEach(catalog.builtin) { s in Button(s.name) { pick(s) } } }
            Section {
                Button { nameText = W("copyName", name: draft.name); naming = .saveAs } label: { Label(W("duplicate"), systemImage: "plus.square.on.square") }
                if saved != nil {
                    Button { nameText = draft.name; naming = .rename } label: { Label(W("rename"), systemImage: "pencil") }
                    Button(role: .destructive) { confirmDelete = true } label: { Label(W("delete"), systemImage: "trash") }
                }
                if !catalog.saved.isEmpty {
                    Button(role: .destructive) { confirmReset = true } label: { Label(W("reset"), systemImage: "arrow.counterclockwise") }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(draft.name.isEmpty ? W("newScreen") : draft.name).font(.headline).lineLimit(1)
                Image(systemName: "chevron.down").font(.caption2.weight(.semibold))
            }
            .foregroundStyle(.primary)
        }
        .accessibilityLabel(W("screens"))
    }

    // MARK: Filters

    private var universePicker: some View {
        Picker(W("universe"), selection: $draft.universe) {
            ForEach(catalog.universes, id: \.id) { Text($0.label).tag($0.id) }
        }
        #if os(macOS)
        .labelsHidden()
        #endif
    }

    /// Which bars the moving-average, RSI, ADR and ATR filters are worked out on.
    private var timeframePicker: some View {
        Picker(W("technicalsOn"), selection: $draft.timeframe) {
            ForEach(catalog.timeframes, id: \.id) { Text($0.label).tag($0.id) }
        }
        #if os(macOS)
        .labelsHidden().help(W("technicalsHelp"))
        #endif
    }

    private var sortPicker: some View {
        Picker(W("sortBy"), selection: $draft.sort) {
            ForEach(catalog.fields.filter(\.sortable)) { Text($0.label(draft.timeframe)).tag($0.id) }
        }
    }

    private var addFilterMenu: some View {
        Menu {
            ForEach(catalog.groups, id: \.self) { g in
                Section(g) {
                    ForEach(catalog.fields.filter { f in f.group == g && !draft.filters.contains { $0.field == f.id } }) { f in
                        Button(f.label(draft.timeframe)) { draft.filters.append(ScreenFilter(field: f.id, values: f.unit == "choice" ? [f.choices.first ?? ""] : [])) }
                    }
                }
            }
        } label: { Label(W("addFilter"), systemImage: "plus.circle") }
    }

    private func unitHint(_ f: ScreenField?) -> String {
        switch f?.unit {
        case "percent": return "%"
        case "amount": return "1.5B, 500M, 20K"
        default: return ""
        }
    }

    @ViewBuilder private func filterRow(_ f: Binding<ScreenFilter>) -> some View {
        let field = catalog.field(f.wrappedValue.field)
        let label = field?.label(draft.timeframe) ?? f.wrappedValue.field
        #if os(iOS)
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.subheadline)
            if field?.unit == "choice" { choiceMenu(f, field) } else {
                HStack(spacing: 8) {
                    TextField(W("min"), text: f.min).textFieldStyle(.roundedBorder).keyboardType(.numbersAndPunctuation)
                    Text(W("to")).foregroundStyle(.secondary)
                    TextField(W("max"), text: f.max).textFieldStyle(.roundedBorder).keyboardType(.numbersAndPunctuation)
                    if field?.unit == "percent" { Text("%").foregroundStyle(.secondary) }
                }
                .autocorrectionDisabled().textInputAutocapitalization(.characters)
            }
        }
        #else
        HStack(spacing: 8) {
            Text(label).lineLimit(1).frame(width: 330, alignment: .leading).help(label)
            if field?.unit == "choice" { choiceMenu(f, field) } else {
                TextField(W("min"), text: f.min).textFieldStyle(.roundedBorder).frame(width: 90).onSubmit { run() }
                Text(W("to")).foregroundStyle(.secondary)
                TextField(W("max"), text: f.max).textFieldStyle(.roundedBorder).frame(width: 90).onSubmit { run() }
                Text(unitHint(field)).font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Button { draft.filters.removeAll { $0.id == f.wrappedValue.id } } label: { Image(systemName: "minus.circle") }
                .buttonStyle(.borderless).help(W("removeFilter"))
        }
        #endif
    }

    private func choiceMenu(_ f: Binding<ScreenFilter>, _ field: ScreenField?) -> some View {
        Menu {
            ForEach(field?.choices ?? [], id: \.self) { c in
                Toggle(c, isOn: Binding(get: { f.wrappedValue.values.contains(c) }, set: { on in
                    if on { f.wrappedValue.values.append(c) } else if f.wrappedValue.values.count > 1 { f.wrappedValue.values.removeAll { $0 == c } }
                }))
            }
        } label: { Text(f.wrappedValue.values.joined(separator: ", ")).lineLimit(1) }
        #if os(macOS)
        .frame(maxWidth: 320, alignment: .leading)
        #endif
    }

    // MARK: Running and results

    private func run() {
        runID += 1
        let id = runID
        running = true
        message = nil
        added = nil
        var args: [String: Any] = ["screen": draft.json, "limit": 200]
        if draft.universe.hasPrefix("watchlist:") {
            let n = String(draft.universe.dropFirst("watchlist:".count)).lowercased()
            args["symbols"] = store.watchlists.first { $0.name.lowercased() == n }?.symbols ?? []
        }
        Task {
            var failure: String?
            var r: [String: Any]?
            do { r = try await RustData.call("screenerRun", args) } catch { failure = error.localizedDescription }
            guard id == runID else { return }
            running = false
            if let r, r["rows"] != nil {
                results = ScreenResults(r)
            } else {
                message = failure ?? W("runFailed")
            }
        }
    }

    private func resultsTitle(_ r: ScreenResults) -> String {
        r.matched > r.rows.count ? W("matchesOf", n: r.rows.count, m: r.matched) : (r.rows.count == 1 ? W("match") : W("matches", n: r.rows.count))
    }

    private func open(_ symbol: String) {
        store.selectedSymbol = symbol
        dismiss()
    }

    private func tone(_ t: Int) -> Color {
        t > 0 ? Color(hex: Palette.up) : t < 0 ? Color(hex: Palette.down) : .primary
    }

    private func watchlistMenu(_ r: ScreenResults) -> some View {
        Menu {
            Button(W("newWatchlist", name: draft.name.isEmpty ? W("listName") : draft.name)) { add(r, to: nil) }
            Section(W("addTo")) {
                ForEach(store.watchlists.filter { !$0.isPortfolios }) { w in Button(w.name) { add(r, to: w.id) } }
            }
        } label: { Label(W("addToWatchlist"), systemImage: "text.badge.plus") }
        .disabled(r.symbols.isEmpty)
    }

    private func add(_ r: ScreenResults, to list: UUID?) {
        let n = store.addScreenResults(r.symbols, to: list, newName: draft.name)
        let name = store.currentList?.name ?? "the watchlist"
        added = n == 0 ? W("allThere", name: name) : W("added", name: name, n: n)
    }

    @ViewBuilder private func rowMenu(_ symbol: String) -> some View {
        Button(W("openChart")) { open(symbol) }
        Button(W("compare")) { store.addCompare(symbol); dismiss() }
        Menu(W("addToWatchlist")) {
            ForEach(store.watchlists.filter { !$0.isPortfolios }) { w in
                Button(w.name) { store.applyListEdit(["op": "addToList", "raw": symbol, "list": w.id.uuidString]) }
            }
        }
    }

    #if os(iOS)
    private func phoneRow(_ row: ScreenRow, _ r: ScreenResults) -> some View {
        Button { open(row.id) } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    TickerLogo(symbol: row.id, size: 26)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(SymbolMap.display(row.id)).font(.body.weight(.semibold))
                        Text(row.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 0) {
                        Text(row.cells.first ?? "").font(.body.monospacedDigit())
                        if row.cells.count > 1 { Text(row.cells[1]).font(.caption.monospacedDigit()).foregroundStyle(tone(row.tones.count > 1 ? row.tones[1] : 0)) }
                    }
                }
                if r.columns.count > 2 {
                    Text(zip(r.columns, row.cells).dropFirst(2).map { "\($0.0.label) \($0.1)" }.joined(separator: "  ·  "))
                        .font(.caption2.monospacedDigit()).foregroundStyle(.secondary).lineLimit(2)
                }
            }
        }
        .foregroundStyle(.primary)
        .contextMenu { rowMenu(row.id) }
    }
    #else
    private var resultsTable: some View {
        VStack(spacing: 0) {
            if let r = results {
                HStack(spacing: 10) {
                    Text(resultsTitle(r)).font(.headline)
                    if let a = added { Text(a).font(.callout).foregroundStyle(.secondary) }
                    Spacer()
                    watchlistMenu(r).fixedSize()
                }
                .padding(.horizontal, 14).padding(.vertical, 8)
                // The columns share the room; more of them than fit scroll sideways, header and rows together.
                let w: CGFloat = max(78, min(96, (1040 - 220 - 28 - 230) / CGFloat(max(r.columns.count, 1))))
                let full = max(1040 - 221, 28 + 230 + w * CGFloat(r.columns.count))
                ScrollView(.horizontal) {
                VStack(spacing: 0) {
                HStack(spacing: 0) {
                    Text(W("symbol")).frame(width: 230, alignment: .leading)
                    ForEach(r.columns, id: \.id) { c in
                        Button {
                            if draft.sort == c.id { draft.desc.toggle() } else { draft.sort = c.id; draft.desc = true }
                            run()
                        } label: {
                            HStack(spacing: 2) {
                                Spacer(minLength: 0)
                                Text(c.label).lineLimit(1)
                                if draft.sort == c.id { Image(systemName: draft.desc ? "chevron.down" : "chevron.up").font(.caption2) }
                            }
                            .frame(width: w).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain).help(W("sortHelp", name: c.title))
                    }
                    Spacer(minLength: 0)
                }
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                .padding(.horizontal, 14).padding(.bottom, 4)
                Divider()
                ScrollView(.vertical) {
                    LazyVStack(spacing: 0) {
                        ForEach(r.rows) { row in
                            HStack(spacing: 0) {
                                HStack(spacing: 6) {
                                    TickerLogo(symbol: row.id)
                                    Text(SymbolMap.display(row.id)).fontWeight(.medium).lineLimit(1)
                                    Text(row.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                }
                                .frame(width: 230, alignment: .leading)
                                ForEach(Array(row.cells.enumerated()), id: \.offset) { i, c in
                                    Text(c).monospacedDigit().lineLimit(1).foregroundStyle(tone(i < row.tones.count ? row.tones[i] : 0))
                                        .frame(width: w, alignment: .trailing)
                                }
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 14).padding(.vertical, 4)
                            .contentShape(Rectangle())
                            .onTapGesture { open(row.id) }
                            .help(W("chartHelp", name: row.id))
                            .contextMenu { rowMenu(row.id) }
                        }
                        if r.rows.isEmpty { Text(W("empty") + ". " + W("emptyBody")).foregroundStyle(.secondary).padding(30) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                }
                .frame(width: full)
                }
                if !r.notes.isEmpty {
                    Divider()
                    Text(r.notes.joined(separator: "  ")).font(.caption).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 14).padding(.vertical, 6)
                }
            } else {
                Spacer()
                if running { ProgressView(W("screening")) } else {
                    Text(W("idle")).foregroundStyle(.secondary)
                }
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    #endif
}
