import SwiftUI

/// A panel whose state and rules are the core's (options_desk.rs, portfolio_desk.rs, screener_desk.rs): the view sends what
/// the person did and draws the answer. The core does what a step means for the chart, the lists and the files, fetches
/// what it needs and says when to look again.
@MainActor @Observable final class Desk {
    /// Everything but the big table and the payoff chart; each is set only when it changed, so a hover redraws the chart alone.
    private(set) var page: [String: Any] = [:]
    private(set) var table: [String: Any]?
    private(set) var payoff: [String: Any]?
    fileprivate let fn: String, name: String, key: String, body: String
    @ObservationIgnored fileprivate weak var store: Store?

    /// `name`: its page, which the core tells of. `key`: the answer's key of the big table (`body`), which an answer leaves
    /// out while it is the same.
    init(_ fn: String, _ name: String, key: String = "", body: String = "") {
        (self.fn, self.name, self.key, self.body) = (fn, name, key, body)
    }

    /// One step and its answer ("": only look).
    @discardableResult func act(_ op: String = "", _ args: [String: Any] = [:]) -> [String: Any] {
        guard let store else { return [:] }
        var a = args
        a["op"] = op
        if table != nil, let k = page[key] as? String { a["have"] = k }
        let r = store.here(fn, a)
        if let t = r[body] as? [String: Any] { table = t } else if !(r[key] is String) { table = nil }
        let p = r["payoff"] as? [String: Any], rest = r.filter { $0.key != body && $0.key != "payoff" }
        if !Self.same(p ?? [:], payoff ?? [:]) { payoff = p }
        if !Self.same(rest, page) { page = rest }
        return r
    }
    private static func same(_ a: [String: Any], _ b: [String: Any]) -> Bool { a as NSDictionary == b as NSDictionary }
}

extension View {
    /// Opens `desk` with the view, looks again when the core has news for it, and closes it with the view.
    func opens(_ desk: Desk, _ args: @escaping () -> [String: Any] = { [:] }) -> some View { modifier(Opens(desk: desk, args: args)) }
}

private struct Opens: ViewModifier {
    @Environment(Store.self) private var store
    let desk: Desk, args: () -> [String: Any]
    func body(content: Content) -> some View {
        content
            .onAppear { desk.store = store; open(asked ?? [:]) }
            .onChange(of: store.panelRequest) { if let a = asked, !a.isEmpty { open(a) } }
            .onChange(of: Core.shared.turn("\(desk.name)/\(store.id)")) { desk.act() }
            .onDisappear { desk.act("close"); desk.store = nil }
    }
    /// What an agent opened this panel with.
    private var asked: [String: Any]? { store.panelRequest.flatMap { $0.name == desk.name ? $0.asks : nil } }
    private func open(_ asks: [String: Any]) {
        desk.act("open", args().merging(asks) { $1 })
        if asked != nil { store.panelRequest = nil }
    }
}
