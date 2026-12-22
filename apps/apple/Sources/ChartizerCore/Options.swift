import Foundation
import Observation

// The Options window's connection to the core, which has its state and all its rules (options_desk.rs): the window
// sends what the person did and draws the answer; saving prefs.json and strategies.json and fetching off the main
// thread are what is left here.

/// strategies.json, the saved strategies: the core reads and writes its text.
enum StrategiesFile {
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("strategies.json") }
    static var text: String { UserFile.read(url).map { String(decoding: $0, as: UTF8.self) } ?? "" }
    static func save(_ text: String) {
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(text.utf8), to: url)
    }
}

/// The window's words and its Strategies menu, which never change.
enum OptionWords {
    private static let table = RustCore.call("optionsWords", ["phone": Platform.phoneIdiom]) ?? [:]
    static func w(_ k: String) -> String { (table["words"] as? [String: Any])?[k] as? String ?? k }
    static let presets = FinPage(table).list("presets")
}

@MainActor @Observable
final class OptionsDesk {
    /// The desk in the core (AI control's builder commands name it too).
    @ObservationIgnored nonisolated let id = UUID().uuidString
    /// Everything but the table and the payoff chart; each is set only when it changed, so a hover redraws the chart alone.
    private(set) var page = FinPage([:])
    private(set) var chain: FinPage?
    private(set) var payoff: FinPage?
    var strategyWidth = LocalPrefs.shared.double("options.strategyWidth")
    @ObservationIgnored weak var store: Store?
    @ObservationIgnored private var loader: Task<Void, Never>?
    @ObservationIgnored private var shown = false

    func open(_ symbol: String) {
        shown = true
        act("open", ["symbol": symbol, "phone": Platform.isPhone].merging(files) { $1 })
    }

    func close() {
        act("close", files)
        shown = false
    }

    /// Saved strategies as they are now, for the steps that change them.
    func actOnSaved(_ op: String, _ args: [String: Any]) { act(op, args.merging(files) { $1 }) }

    /// Settings, saved strategies or the strategy changed outside the window (AI control, undo, sync).
    func refresh() {
        strategyWidth = LocalPrefs.shared.double("options.strategyWidth")
        if shown { act("", files) }
    }

    /// A step (options_desk.rs `act`) and its answer; what must be fetched follows in the background.
    func act(_ op: String = "", _ args: [String: Any] = [:]) {
        var a = args
        a["desk"] = id
        a["op"] = op
        if chain != nil, let t = page.string("table") { a["have"] = t }
        guard var r = RustCore.call("optionsDo", a) else { return }
        // (Opening and closing save the window's own state: no edits.)
        if r["was"] != nil || !["", "open", "close"].contains(op) && (r["prefs"] is [String: Any] || r["strategies"] is String) { store?.noteUserChange(strategy: r["was"]) }
        if let p = r["prefs"] as? [String: Any] {
            for (k, v) in p { LocalPrefs.shared.set(v is NSNull ? nil : v, forKey: k) }
            strategyWidth = LocalPrefs.shared.double("options.strategyWidth")
        }
        if let t = r["strategies"] as? String { StrategiesFile.save(t) }
        if let c = r["chain"] as? [String: Any] { chain = FinPage(c) } else if !(r["table"] is String) { chain = nil }
        let p = r["payoff"] as? [String: Any]
        if !same(p, payoff?.v) { payoff = p.map(FinPage.init) }
        let symbol = r["chartSymbol"] as? String
        for k in ["was", "prefs", "strategies", "chain", "payoff", "chartSymbol"] { r[k] = nil }
        if !same(r, page.v) { page = FinPage(r) }
        if page.bool("load"), shown { load() }
        if let symbol, let store, store.selectedSymbol != symbol { store.selectedSymbol = symbol }
    }

    private func same(_ a: [String: Any]?, _ b: [String: Any]?) -> Bool { (a as NSDictionary?) == (b as NSDictionary?) }

    private var files: [String: Any] { ["prefs": LocalPrefs.shared.fileText(), "strategies": StrategiesFile.text] }

    private func load() {
        guard loader == nil else { return }
        let id = id
        loader = Task {
            var a = RustRoute.args(brokers: true)
            a["desk"] = id
            if let r = await RustData.reply("optionsLoad", a) { RustRoute.apply(r, brokers: true) }
            loader = nil
            act()
        }
    }

    // MARK: Undo, AI control

    /// The strategy for an undo step, as JSON text.
    var state: String {
        get { RustCore.call("optionsState", ["desk": id]).flatMap(Self.json) ?? "null" }
        set {
            guard newValue != state else { return }
            let v = try? JSONSerialization.jsonObject(with: Data(newValue.utf8), options: .fragmentsAllowed)
            _ = RustCore.call("optionsState", ["desk": id, "set": v ?? NSNull()])
        }
    }

    /// The core's snapshot of a strategy as `state` has it.
    static func text(_ v: Any) -> String { (v as? [String: Any]).flatMap(json) ?? "null" }

    /// The chain's settings, as JSON text.
    static var prefs: String {
        get { json(LocalPrefs.shared.saved("options.")) ?? "{}" }
        set {
            guard newValue != prefs, let m = (try? JSONSerialization.jsonObject(with: Data(newValue.utf8))) as? [String: Any] else { return }
            for k in Set(m.keys).union(LocalPrefs.shared.saved("options.").keys) { LocalPrefs.shared.set(m[k], forKey: k) }
        }
    }

    private static func json(_ v: [String: Any]) -> String? {
        (try? JSONSerialization.data(withJSONObject: v, options: .sortedKeys)).map { String(decoding: $0, as: UTF8.self) }
    }
}
