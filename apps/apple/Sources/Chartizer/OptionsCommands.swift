import Foundation

// MCP tools for options. The core runs them all (control/more.rs: the chain and its expiries, the strategy builder,
// saved strategies, the chain's columns and strikes), as on Linux and Windows. The Options window keeps the strategy
// here, so the builder commands send it with the request and take the core's back.

@MainActor
enum OptionsCommands {
    static let builder = ["build_strategy", "apply_preset", "add_option_leg", "remove_option_leg", "get_payoff", "set_payoff_range",
                          "save_strategy", "list_strategies", "load_strategy", "delete_strategy", "set_option_columns", "set_option_strikes"]

    static func add(_ c: inout [AppCommand]) {
        for name in builder {
            c.append(AppCommand(name: name) { (s: Store, a: CommandArgs) async throws -> Any in
                // A strategy put back by undo may be for another symbol than the chain the window holds: its own
                // chain first, so it is valued at its own price.
                let o = s.options, held = o.strategy
                if !held.symbol.isEmpty, let c = o.chain, c.symbol != held.symbol {
                    await s.loadOptionChain(symbol: held.symbol, expiry: held.legs.filter { $0.kind != .underlying }.map(\.expiry).min())
                    o.strategy = held
                }
                let extra: [String: Any] = ["builder": snapshot(s), "strategies": StrategiesFile.text(s.options.saved) ?? "[]"]
                let r = try await CoreControl.runChanging(name, a.raw, store: s, extra: extra)
                await take(name, r.changes, s)
                return r.result
            })
        }
    }

    /// The payoff chart's zoom for get_state: null when it fits the strategy by default.
    static func payoffRange(_ s: Store) -> Any {
        guard let v = s.options.strategy.view else { return NSNull() }
        func r(_ x: Double?) -> Any { x.map { ($0 * 100).rounded() / 100 } ?? NSNull() }
        return ["min": r(v.lo), "max": r(v.hi), "pnl_min": r(v.pnlLo), "pnl_max": r(v.pnlHi)] as [String: Any]
    }

    /// The window's strategy as the core's builder takes it (null before any symbol), with the expiry the window shows.
    static func snapshot(_ s: Store) -> Any {
        let o = s.options, st = o.strategy
        guard !st.symbol.isEmpty else { return NSNull() }
        let legs: [[String: Any]] = st.legs.map {
            ["kind": $0.kind.rawValue, "quantity": $0.quantity, "strike": $0.strike, "expiry": $0.expiry.timeIntervalSince1970, "price": $0.price, "iv": $0.iv]
        }
        let view: Any = st.view.map { ["lo": $0.lo, "hi": $0.hi, "pnlLo": $0.pnlLo ?? NSNull(), "pnlHi": $0.pnlHi ?? NSNull()] as [String: Any] } ?? NSNull()
        var d: [String: Any] = ["strategy": ["name": st.name, "symbol": st.symbol, "multiplier": st.multiplier, "model": st.model.rawValue,
                                             "rate": st.rate, "yield": st.yield, "view": view, "legs": legs] as [String: Any],
                                "spot": o.spot, "daysForward": o.daysForward, "ivShift": o.ivShift, "defaultIV": o.defaultIV]
        if let e = o.chain?.expiry { d["expiry"] = e.timeIntervalSince1970 }
        return d
    }

    /// What a builder command changed, into the window: the saved list, the chain's columns and strikes, the strategy
    /// (with its symbol's chain loaded for the window to show), the panel.
    static func take(_ name: String, _ changes: [String: Any], _ s: Store) async {
        let o = s.options
        if let text = changes["strategies"] as? String {
            o.saved = StrategiesFile.decode(Data(text.utf8)); o.persist()
        }
        if let text = changes["prefsFile"] as? String, let m = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any] {
            if name == "set_option_columns" {
                let cols = (m["options.columns"] as? [String] ?? []).compactMap(OptionColumn.init(rawValue:))
                o.columns = cols.isEmpty ? OptionsState.defaultColumns : cols
                if cols.isEmpty { LocalPrefs.shared.set(nil, forKey: OptionsState.columnsKey) }
            }
            if name == "set_option_strikes" {
                if let n = m["options.strikes"] as? Int { o.strikeCount = n }
                if let v = m["options.allStrikes"] as? Bool { o.allStrikes = v }
            }
        }
        if let b = changes["builder"] as? [String: Any], let v = b["strategy"] as? [String: Any], let sym = v["symbol"] as? String, !sym.isEmpty {
            var st = OptionStrategy(symbol: sym)
            if o.strategy.symbol == sym { st.id = o.strategy.id; st.created = o.strategy.created }
            st.name = v["name"] as? String ?? st.name
            st.multiplier = v["multiplier"] as? Double ?? st.multiplier
            st.model = (v["model"] as? String).flatMap(OptionModel.init(rawValue:)) ?? .bsm
            st.rate = v["rate"] as? Double ?? st.rate
            st.yield = v["yield"] as? Double ?? 0
            if let w = v["view"] as? [String: Any], let lo = w["lo"] as? Double, let hi = w["hi"] as? Double {
                st.view = PayoffView(lo: lo, hi: hi, pnlLo: w["pnlLo"] as? Double, pnlHi: w["pnlHi"] as? Double)
            }
            st.legs = (v["legs"] as? [[String: Any]] ?? []).compactMap { l in
                guard let kind = (l["kind"] as? String).flatMap(LegKind.init(rawValue:)), let q = l["quantity"] as? Int,
                      let k = l["strike"] as? Double, let e = l["expiry"] as? Double, let px = l["price"] as? Double, let iv = l["iv"] as? Double else { return nil }
                return OptionLeg(kind: kind, quantity: q, strike: k, expiry: Date(timeIntervalSince1970: e), price: px, iv: iv)
            }
            // A saved strategy keeps its identity, so a later zoom of its payoff is saved with it.
            if ["save_strategy", "load_strategy"].contains(name),
               let m = o.saved.first(where: { $0.name.lowercased() == st.name.lowercased() && $0.symbol == sym }) { st.id = m.id }
            // The window shows the strategy's symbol and the expiry of its first option leg.
            let first = st.legs.filter { $0.kind != .underlying }.map(\.expiry).min()
            let fresh = ["build_strategy", "apply_preset", "load_strategy"].contains(name)
            let other = first.map { e in o.chain.map { abs($0.expiry.timeIntervalSince(e)) > 12 * 3600 } ?? true } ?? false
            if o.strategy.symbol != sym || (o.chain == nil && o.spotOverride == nil) || (fresh && other) {
                await s.loadOptionChain(symbol: sym, expiry: first)
            }
            o.strategy = st
            o.daysForward = b["daysForward"] as? Double ?? 0
            o.ivShift = b["ivShift"] as? Double ?? 0
        }
        if changes["panel"] as? String == "options" { showOptions(s) }
    }
}

extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }
}

extension OptionsCommands {
    /// Opens the Options window on the builder's strategy. The window shows the chart's symbol and loading another
    /// symbol's chain starts a new strategy, so a strategy built for another symbol (build_strategy with symbol) puts
    /// that symbol on the chart first, as load_strategy does; otherwise the window would replace it with an empty one.
    @MainActor static func showOptions(_ s: Store) {
        let sym = s.options.strategy.symbol
        if !s.options.strategy.legs.isEmpty, !sym.isEmpty, s.selectedSymbol != sym { s.selectedSymbol = sym }
        s.panelRequest = PanelRequest(name: "options")
    }
}
