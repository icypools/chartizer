import SwiftUI

/// The app on the Rust core: its open windows, and what the core tells by itself (`wait`, windows.rs): prices, bars that
/// came, an agent's edit, a sync. The core has the data, the settings and the files; a view asks for what it shows and
/// asks again when what it read (`turn`, a window's `touched`, a chart's `drawn`, a price cell) moves.
@MainActor @Observable final class Core {
    static let shared = Core()

    /// The open windows, in the core's order.
    private(set) var windows: [Store] = []
    /// The one in front last: what the menus and Settings mean. (Closed, it stays until another is in front.)
    private(set) var front = Store("", [:])
    private(set) var canUndo = false
    private(set) var canRedo = false
    /// What an agent did, with Undo.
    var toast: AgentToast?
    let notices = NoticeBoard()
    /// Moves when something asks for the Settings window.
    private(set) var settingsRequests = 0

    /// A number that moves when what it stands for reads otherwise.
    @Observable final class Turn { var count = 0 }
    @ObservationIgnored private var turns: [String: Turn] = [:]
    @ObservationIgnored private var stores: [String: Store] = [:]
    @ObservationIgnored private var cells: [String: QuoteCell] = [:]

    private init() {
        Transport.install()
        DrawListPainter.install()
        let hour = DateFormatter.dateFormat(fromTemplate: "j", options: 0, locale: .current) ?? ""
        var how: [String: Any] = ["dir": Platform.supportDir.path, "cacheDir": Platform.cacheDir.path, "ownNames": true, "readsPlace": true, "clock12": hour.contains("a"), "phone": !Platform.isMac]
        how["syncPlace"] = SharedPlace.shipped
        let restore = RustCore.answer("open", how).object("restore")
        if !restore.isEmpty { SharedPlace.restore(restore) }
        DispatchQueue.global(qos: .userInitiated).async { Secrets.load() }
        // Whichever is saved opens; the system may ask for its window before it shows.
        let saved = RustCore.answer("windowSaved")
        for w in saved.list("windows") { store(w.id) }
        front = stores[saved.text("front")] ?? front
        Task { await listen() }
        NotificationCenter.default.addObserver(forName: Platform.willTerminate, object: nil, queue: .main) { _ in RustCore.answer("flush") }
        Platform.wakeCenter.addObserver(forName: Platform.didWake, object: nil, queue: .main) { _ in RustCore.answer("woke") }
    }

    // MARK: Windows

    /// Window `id` when it is open.
    func known(_ id: String) -> Store? { stores[id] }
    /// Window `id`, opened in the core when it isn't.
    @discardableResult func store(_ id: String) -> Store { stores[id] ?? add(id, RustCore.answer("windowOpen", ["window": id])) }
    private func add(_ id: String, _ view: [String: Any]) -> Store {
        let s = Store(id, view)
        stores[id] = s
        windows.append(s)
        return s
    }

    /// A window for one the system opens by itself: the one in front, else the last one closed.
    func nextID() -> String { RustCore.answer("windowSaved").text("front") }

    /// The person closed it: the tab that comes to the front in its place.
    func closed(_ s: Store) -> String? {
        (stores[s.id], windows) = (nil, windows.filter { $0 !== s })
        return RustCore.answer("windowClose", ["window": s.id])["show"] as? String
    }

    func came(front s: Store) { front = stores[s.place(["front": true]).text("front")] ?? s }

    // MARK: What the views read

    /// Reads how often `name` has changed: one of the person's files ("prefs", "watchlists", …), a page of the core's
    /// ("financials", "options/<window>", …) or a logo ("logo/<key>").
    @discardableResult func turn(_ name: String) -> Int { at(name).count }
    private func at(_ name: String) -> Turn {
        if let t = turns[name] { return t }
        let t = Turn()
        turns[name] = t
        return t
    }
    /// `name` reads otherwise. (The core says so by itself; here where the view the person did it in, a list whose row was
    /// dropped or something that folds, has to show it at once.)
    func turned(_ name: String) { at(name).count &+= 1 }

    /// A symbol's row in the watchlist: a price moves its own cell alone, not the list around it.
    func cell(_ symbol: String) -> QuoteCell {
        if let c = cells[symbol] { return c }
        let c = QuoteCell()
        cells[symbol] = c
        return c
    }

    /// A key of prefs.json: the saved value, else the shipped one.
    func pref(_ key: String) -> Any? {
        turn("prefs")
        let v = RustCore.answer("prefsValues", ["keys": [key]])[key]
        return v is NSNull ? nil : v
    }
    func setPrefs(_ set: [String: Any]) {
        RustCore.answer("prefsEdit", ["set": set])
        turned("prefs")
    }

    func openSettings(_ section: String? = nil) {
        if let section { setPrefs(["settings.section": section]) }
        settingsRequests += 1
    }

    // MARK: What the core tells

    private func listen() async {
        var first = true
        while !Task.isCancelled {
            let r = await RustCore.later("wait", ["ms": 60_000, "anew": first])
            first = false
            if r["charts"] == nil { try? await Task.sleep(for: .seconds(1)) }
            take(r)
        }
    }

    private func take(_ r: [String: Any]) {
        let rows = r["rows"] as? [String: [String: Any]] ?? [:], flash = r["flash"] as? [String: String] ?? [:]
        let told = Set(r.texts("windows")), charts = Set(r["charts"] as? [Int] ?? [])
        if let open = r["open"] as? [String: Any] {
            let l = open.list("windows")
            let now = l.compactMap { w in stores[w.id] ?? RustCore.call("windowView", ["window": w.id]).map { add(w.id, $0) } }
            stores = Dictionary(uniqueKeysWithValues: now.map { ($0.id, $0) })
            if now.map(\.id) != windows.map(\.id) { windows = now }
            front = stores[open.text("front")] ?? front
            #if os(macOS)
            WindowTracker.arrange(l)
            #endif
        }
        if let s = r["style"] as? [String: Any] { TickFlash.style = TickFlash.Style(s) }
        for (s, row) in rows { cell(s).show(row) }
        for (s, way) in flash { cells[s]?.tick(up: way == "up") }
        for w in windows {
            if told.contains(w.id) { w.again() }
            let moved = w.charts.filter { charts.contains($0.number) }
            if !moved.isEmpty { w.charts.count > 1 ? w.redraw() : moved.forEach { $0.redraw() } }
            if moved.contains(where: { $0 === w.chart }) || rows[w.chart.symbol] != nil { w.readHead() }
            if let way = flash[w.chart.symbol] { w.head.tick(up: way == "up") }
        }
        let files = r.texts("files"), pages = r.texts("pages")
        if !files.isEmpty { windows.forEach { $0.touch() } }
        for p in files + pages + r.texts("logos").map({ "logo/" + $0 }) { turned(p) }
        if pages.contains("theme") { ThemeState.shared.refresh() }
        if let u = r["undo"] as? [String: Any] { (canUndo, canRedo) = (u.on("can_undo"), u.on("can_redo")) }
        if let n = r["notice"] as? [String: Any] { withAnimation { toast = AgentToast(text: n.text("text"), seconds: n.number("seconds")) } }
        notices.files += r.texts("notices")
        if let b = r["brokers"] as? [String: Any] { notices.brokers(b) }
        // What only the app can do: decode images, keep secrets, reach the shared folder.
        let (images, secrets, sync) = (r.list("images"), r.list("secrets"), RustCore.Carried(r.object("sync")))
        if !images.isEmpty { DispatchQueue.global(qos: .utility).async { images.forEach(Logo.keep) } }
        if !secrets.isEmpty { DispatchQueue.global(qos: .userInitiated).async { Secrets.keep(secrets) } }
        if !sync.value.isEmpty { DispatchQueue.global(qos: .utility).async { SharedPlace.look(sync.value) } }
        #if os(macOS)
        r.list("asks").forEach(AppCommands.run)
        #endif
    }
}

/// A window of the core's as its views read it: `view` is the core's last word on it (windows.rs `windowView`); what the
/// person does goes to the core, which saves it, loads what it needs and keeps the steps to undo.
@MainActor @Observable final class Store: Identifiable {
    let id: String
    private(set) var view: [String: Any] = [:]
    private(set) var charts: [CoreChart] = []
    /// Which of its charts the keyboard, the top bar and the menus are about.
    private(set) var active = 0
    /// Moves when something about its charts was changed, not only a price or their view.
    private(set) var touched = 0
    /// The active chart's price and delayed mark, for the header.
    let head = QuoteCell()

    // What its own views ask of each other.
    var searchText = ""
    var showSearch = false
    /// The symbol picked in the search joins the chart as a compare.
    var searchForCompare = false
    var panelRequest: PanelRequest?
    /// The legend line of the active chart whose settings are open: "ma" or "st:<id>".
    var lineSettings: String?
    /// The name a watchlist's or a layout's menu item asks for.
    var nameAsk: NameAsk?
    var flagColorsShown = false

    init(_ id: String, _ view: [String: Any]) {
        self.id = id
        take(view)
    }

    var chart: CoreChart { charts.indices.contains(active) ? charts[active] : charts.first ?? .none }
    var symbol: String { get { chart.symbol } set { does("symbol", ["symbol": newValue]) } }
    var interval: String { get { chart.interval } set { does("interval", ["interval": newValue]) } }
    var showsWatchlist: Bool { get { view.on("showWatchlist") } set { does("watchlist", ["shown": newValue]) } }

    /// Takes the core's view of it; false when the answer has none (an error).
    @discardableResult private func take(_ v: [String: Any]) -> Bool {
        guard let list = v["charts"] as? [[String: Any]] else { return false }
        view = v
        let next = list.map { c in charts.first { $0.number == c["chart"] as? Int } ?? CoreChart(c["chart"] as? Int ?? 0) }
        for (c, v) in zip(next, list) { c.take(v) }
        if next.map(\.number) != charts.map(\.number) { charts = next }
        let a = v["active"] as? Int ?? 0
        if a != active { active = a }
        touch()
        readHead()
        return true
    }
    func again() { take(RustCore.answer("windowView", ["window": id])) }
    func touch() { touched &+= 1 }
    /// The charts are drawn again, and what is read off them with them. `moved`: the pointer or a gesture moved that one
    /// alone, and with it the charts that follow it.
    func redraw(moved c: CoreChart? = nil) {
        guard charts.count > 1 else { return chart.redraw() }
        let r = here("windowSync")
        if let c, !r.on("follow") { return c.redraw() }
        charts.forEach { $0.redraw() }
        if r.on("again") { DispatchQueue.main.async { self.redraw(moved: c) } }
    }
    fileprivate func readHead() {
        head.show(RustCore.answer("chartQuote", ["chart": chart.number]))
    }

    /// A question or a step of a page of this window: its menu's symbol, its desk's options, its chart.
    @discardableResult func here(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any] {
        RustCore.answer(fn, args.merging(["window": id, "desk": id]) { a, _ in a })
    }
    /// An edit of the window (window.rs `run`): "ask" (a name to ask for first), "result", or "error".
    @discardableResult func does(_ op: String, _ args: [String: Any] = [:]) -> [String: Any] {
        let r = here("windowDo", args.merging(["op": op]) { a, _ in a })
        if take(r) { redraw() }
        return r
    }
    /// What the window says about itself (window.rs `read`).
    func reads(_ op: String, _ args: [String: Any] = [:]) -> Any? {
        _ = touched
        return here("windowRead", args.merging(["op": op]) { a, _ in a })["result"]
    }
    /// What the app knows of it: where it is, whether it can be seen.
    @discardableResult func place(_ what: [String: Any]) -> [String: Any] { here("windowPlace", what) }
    /// The mouse, a trackpad or fingers on its charts (windows/pointer.rs).
    @discardableResult func pointer(_ phase: String, _ what: [String: Any] = [:]) -> [String: Any] {
        let r = here("windowPointer", what.merging(["phase": phase]) { a, _ in a })
        if r.on("moved") { redraw(moved: charts[safe: r["chart"] as? Int ?? active]) }
        return r
    }

    /// What the active chart says about itself (session.rs `command`).
    func chartAnswer(_ cmd: [String: Any]) -> [String: Any] {
        _ = touched
        return chart.command(cmd)
    }
    /// A step on a chart (the active one). "open" in the answer: the settings it asks for ("ma", "st:<id>").
    @discardableResult func edit(_ cmd: [String: Any], on c: CoreChart? = nil) -> [String: Any] {
        let r = (c ?? chart).command(cmd)
        touch()
        redraw()
        return r
    }
    /// A menu of the window's (windows/menu.rs): "chart", "legend", "layouts", "phone".
    func menu(_ menu: String, _ about: [String: Any] = [:]) -> [[String: Any]] {
        _ = touched
        return here("windowMenu", about.merging(["menu": menu]) { a, _ in a }).list("items")
    }
    /// Runs an item of one of them, a legend line's (`key`) or its button, or of the indicator picker: a name it asks for
    /// is asked for (`nameAsk`), a page it names is opened.
    func run(_ item: String, _ about: [String: Any] = [:]) {
        let r = here("windowRun", about.merging(["id": item]) { a, _ in a })
        again()
        redraw()
        if let q = r["ask"] as? [String: Any] {
            nameAsk = NameAsk(q) { [weak self] n in self?.run(item, about.merging(["name": n]) { $1 }) }
        }
        if let page = r["open"] as? String { open(page) }
        #if os(macOS)
        // Undone in another window: that one comes forward.
        if let w = r["window"] as? String, w != id { WindowTracker.nsWindow(w)?.makeKeyAndOrderFront(nil) }
        #endif
    }
    /// A page by the core's name for it.
    private func open(_ page: String) {
        switch page {
        case "compare": search(compare: true)
        case "settings": Core.shared.openSettings()
        case _ where page == "ma" || page.hasPrefix("st:"): lineSettings = page
        default: openPanel(page)
        }
    }
    /// The symbol search, with `text` typed; `compare`: what is picked joins the chart.
    func search(compare: Bool = false, _ text: String = "") { (searchForCompare, searchText, showSearch) = (compare, text, true) }

    func undo(redo: Bool = false) { run(redo ? "redo" : "undo") }
    /// "Reset to Defaults" (agent.rs): watchlists, drawings and layouts are kept.
    func reset() { here("reset") }
    /// `asks`: what the panel's first step is told ("name" of a screen to run, "builder": the strategy an agent built).
    func openPanel(_ name: String, _ asks: [String: Any] = [:]) { panelRequest = PanelRequest(name: name, asks: asks) }
}

/// A chart of the core's by its number.
@MainActor @Observable final class CoreChart: Identifiable {
    static let none = CoreChart(0)
    nonisolated let number: Int
    /// Its place in the window, which stays when its symbol changes.
    private(set) var cell = ""
    private(set) var symbol = ""
    private(set) var interval = ""
    /// Its bars are on their way; why they didn't come ("": they did).
    private(set) var loading = false
    private(set) var failed = ""
    /// Moves when it is to be drawn again.
    private(set) var drawn = 0

    init(_ number: Int) { self.number = number }

    fileprivate func take(_ v: [String: Any]) {
        if cell != v.id { cell = v.id }
        if symbol != v.text("symbol") { symbol = v.text("symbol") }
        if interval != v.text("interval") { interval = v.text("interval") }
        if loading != v.on("loading") { loading = v.on("loading") }
        if failed != v.text("failed") { failed = v.text("failed") }
        redraw()
    }
    func redraw() { drawn &+= 1 }
}

struct PanelRequest: Equatable {
    let id = UUID()
    let name: String, asks: [String: Any]
    static func == (a: Self, b: Self) -> Bool { a.id == b.id }
}
struct AgentToast: Equatable {
    let id = UUID()
    let text: String, seconds: Double
}

/// What an agent did, at the bottom of the window for a while, with Undo.
struct AgentToastView: View {
    var body: some View {
        if let t = Core.shared.toast {
            HStack(spacing: 10) {
                Image(systemName: "sparkles")
                Text(t.text).lineLimit(1)
                Button(W("undo")) { Core.shared.front.undo(); Core.shared.toast = nil }.buttonStyle(.borderless)
            }
            .font(.callout)
            .padding(.horizontal, 12).padding(.vertical, 7)
            .background(Capsule().fill(.regularMaterial))
            .overlay(Capsule().stroke(Color.secondary.opacity(0.25)))
            .padding(.bottom, 34)
            .transition(.opacity)
            .task(id: t.id) {
                try? await Task.sleep(for: .seconds(t.seconds))
                if Core.shared.toast == t { withAnimation { Core.shared.toast = nil } }
            }
        }
    }
}
