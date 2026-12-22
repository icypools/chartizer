import Foundation

// MCP tools for options. The core runs them all on the Options window's own strategy (control/more.rs), as on Linux and
// Windows; here what they changed is saved and shown.

@MainActor
enum OptionsCommands {
    static let builder = ["build_strategy", "apply_preset", "add_option_leg", "remove_option_leg", "get_payoff", "set_payoff_range",
                          "save_strategy", "list_strategies", "load_strategy", "delete_strategy", "set_option_columns", "set_option_strikes"]

    static func add(_ c: inout [AppCommand]) {
        for name in builder {
            c.append(AppCommand(name: name) { (s: Store, a: CommandArgs) async throws -> Any in
                let r = try await CoreControl.runChanging(name, a.raw, store: s)
                if let t = r.changes["strategies"] as? String { StrategiesFile.save(t) }
                if name.hasPrefix("set_option"), let t = r.changes["prefsFile"] as? String { OptionsDesk.prefs = t }
                if r.changes["options"] as? Bool == true { s.options.refresh() }
                if r.changes["panel"] as? String == "options" { showOptions(s) }
                return r.result
            })
        }
    }

    /// Opens the Options window on the builder's strategy. The window shows the chart's symbol, so a strategy built for
    /// another one (build_strategy with symbol) puts that on the chart first, as load_strategy does.
    static func showOptions(_ s: Store) {
        let strategy = RustCore.call("optionsState", ["desk": s.options.id])?["strategy"] as? [String: Any]
        if let sym = strategy?["symbol"] as? String, !(strategy?["legs"] as? [Any] ?? []).isEmpty, s.selectedSymbol != sym { s.selectedSymbol = sym }
        s.panelRequest = PanelRequest(name: "options")
    }
}
