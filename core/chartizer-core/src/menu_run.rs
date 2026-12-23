//! What the items of the chart's menu, a legend line's menu and buttons, and the indicator picker do, by the ids
//! menus.rs gives them, and the stack of panes some of them move.

use super::*;

impl Session {
    /// Runs item `id` ("layer:<move>:<key>", "remove:<key>", "anchorVwap:<time>", "builtin:<key>", "study:<name>"
    /// and "type:<name>" carry their argument); `key`: the legend line it belongs to. The answer: `{"open": "ma" |
    /// "st:<id>" | a page's id}` when it is something to show, else `{}`.
    pub fn run_menu(&mut self, id: &str, key: &str) -> Value {
        let (head, arg) = id.split_once(':').unwrap_or((id, ""));
        // One average's line stands for the set.
        let key = if key.starts_with("ma:") { "ma" } else { key };
        match head {
            "settings" => return json!({"open": key}),
            // The app's pages, by the names menus.rs `panels` has for them ("sheet").
            "portfolios" => return json!({"open": "portfolio"}),
            "indicators" | "style" | "compare" | "screener" | "options" | "curve" | "financials" | "arrange" if arg.is_empty() => return json!({"open": head}),
            "resetView" => _ = self.home(),
            "layer" => {
                let (mv, k) = arg.split_once(':').unwrap_or((arg, ""));
                self.move_layer(k, mv);
            }
            "layerReset" => self.set_layers(vec![]),
            "toggleHidden" => self.set_hidden(key, !self.prefs.is_hidden(key)),
            "remove" => _ = self.remove_series(arg),
            "deleteDrawing" => _ = self.command(&json!({"cmd": "deleteSelected"})),
            "clearCompares" => self.compare_symbols.clone().iter().for_each(|s| self.remove_compare(s)),
            "paneUp" | "paneDown" => {
                if let Some(k) = key.strip_prefix("st:") {
                    self.move_pane(Some(k), if head == "paneUp" { -1 } else { 1 });
                }
            }
            "priceUp" | "priceDown" => _ = self.move_pane(None, if head == "priceUp" { -1 } else { 1 }),
            "anchorVwap" => {
                if let Ok(t) = arg.parse::<i64>() {
                    let id = self.add_study(StudyKind::Vwap);
                    self.update_study(&id, &json!({"vwap": {"anchor": format!("t:{t}")}}));
                }
            }
            "builtin" if arg == "events" => self.apply_prefs(&json!({"chart.events": !self.prefs.events})),
            "builtin" => _ = self.set_builtin(arg, !self.has_builtin(arg), None),
            "type" => self.set_chart_style(json!({"type": arg}).as_object(), false, false),
            "invert" => _ = self.command(&json!({"cmd": "setScale", "inverted": !self.chart.options.inverted})),
            "study" => {
                if let Some(k) = StudyKind::from_name(arg) {
                    self.add_study(k);
                }
            }
            _ => {}
        }
        json!({})
    }

    /// Hides or shows something on the chart by its key ("ma:<id>" is one average).
    pub fn set_hidden(&mut self, key: &str, hidden: bool) {
        self.prefs.set_hidden(key, hidden);
        self.recompute();
    }

    /// Takes a series off the chart by its key ("volume" and "ma": the built-in indicators); false when it isn't there.
    pub fn remove_series(&mut self, key: &str) -> bool {
        let removed = if let Some(id) = key.strip_prefix("st:") {
            let had = self.studies.iter().any(|r| r.id == id);
            self.remove_study(id);
            had
        } else if let Some(id) = key.strip_prefix("ma:") {
            let n = self.averages.len();
            self.averages.retain(|m| m.id != id);
            self.prefs.hidden.retain(|h| h != key);
            self.recompute();
            n != self.averages.len()
        } else if let Some(sym) = key.strip_prefix("cmp:") {
            let had = self.compare_symbols.iter().any(|c| c == sym);
            self.remove_compare(sym);
            had
        } else {
            matches!(key, "volume" | "ma") && self.set_builtin(key, false, None)
        };
        if removed && self.chart.selected_series.as_deref() == Some(key) {
            self.chart.selected_series = None;
        }
        removed
    }

    /// Moves a series among what is drawn over each other (layers.rs `MOVES`); false when it can't.
    pub fn move_layer(&mut self, key: &str, mv: &str) -> bool {
        use crate::layers as lay;
        let present = self.layers_present();
        let Some(order) = lay::moved(&self.prefs.layers, key, mv, &present, &self.layer_studies()) else { return false };
        self.set_layers(lay::stored(order, &present));
        true
    }

    /// The order kept (empty: the shipped one).
    pub fn set_layers(&mut self, order: Vec<String>) {
        self.prefs.layers = order;
        self.chart.layers = self.resolved_layers();
    }

    /// The panes top to bottom: indicators above the price chart, the price chart (None), then the others.
    pub fn pane_stack(&self) -> Vec<Option<String>> {
        let above = |r: &&StudyRecord| r.extra.get("abovePrice").and_then(Value::as_bool) == Some(true);
        let panes = || self.studies.iter().filter(|r| !r.study.kind.overlay());
        let id = |r: &StudyRecord| Some(r.id.clone());
        panes().filter(above).map(id).chain([None]).chain(panes().filter(|r| !above(r)).map(id)).collect()
    }

    /// Puts the panes in this order (as `pane_stack`); overlays keep their places among the indicators.
    pub fn set_pane_stack(&mut self, stack: &[Option<String>]) {
        let price = stack.iter().position(Option::is_none).unwrap_or(0);
        for (k, id) in stack.iter().enumerate() {
            if let Some(r) = id.as_ref().and_then(|id| self.studies.iter_mut().find(|r| &r.id == id)) {
                if k < price {
                    r.extra.insert("abovePrice".into(), json!(true));
                } else {
                    r.extra.remove("abovePrice");
                }
            }
        }
        let ordered: Vec<StudyRecord> = stack.iter().flatten().filter_map(|id| self.studies.iter().find(|r| &r.id == id).cloned()).collect();
        let mut it = ordered.into_iter();
        for r in self.studies.iter_mut().filter(|r| !r.study.kind.overlay()) {
            if let Some(n) = it.next() {
                *r = n;
            }
        }
        self.recompute();
    }

    /// Moves a pane (an indicator's id, or None for the price chart) up (-1) or down (1); false when it can't.
    pub fn move_pane(&mut self, id: Option<&str>, by: isize) -> bool {
        let mut stack = self.pane_stack();
        let Some(k) = stack.iter().position(|x| x.as_deref() == id) else { return false };
        let Some(j) = k.checked_add_signed(by).filter(|j| *j < stack.len()) else { return false };
        stack.swap(k, j);
        self.set_pane_stack(&stack);
        true
    }

    /// Whether an indicator in a pane of its own can move up or down among the panes and the price chart:
    /// {"up", "down"}, or None for anything on the price chart.
    pub(crate) fn pane_moves(&self, key: &str) -> Option<Value> {
        let id = key.strip_prefix("st:")?;
        let stack = self.pane_stack();
        let k = stack.iter().position(|x| x.as_deref() == Some(id))?;
        Some(json!({"up": k > 0, "down": k + 1 < stack.len()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(s: &Session) -> Vec<&'static str> {
        s.studies.iter().map(|r| r.study.kind.short()).collect()
    }

    /// Each item changes the session as a click should.
    #[test]
    fn menu_items_by_id() {
        let mut s = Session::new(false);
        let bars = demo_bars(300, 1, s.interval);
        s.set_bars(bars);
        s.run_menu("study:RSI", "");
        s.run_menu("study:MACD", "");
        assert_eq!(ids(&s), ["RSI", "MACD"]);
        let macd = format!("st:{}", s.studies[1].id);
        // Up past the RSI, then above the price chart, then no further.
        s.run_menu("paneUp", &macd);
        assert_eq!(ids(&s), ["MACD", "RSI"]);
        s.run_menu("paneUp", &macd);
        assert_eq!(s.pane_stack()[1], None);
        s.run_menu("paneUp", &macd);
        assert_eq!(s.pane_stack()[1], None);
        assert_eq!(s.pane_moves(&macd), Some(json!({"up": false, "down": true})));
        s.run_menu("priceUp", "");
        assert_eq!(s.pane_stack()[0], None);

        assert_eq!(s.run_menu("settings", &macd)["open"], json!(macd));
        assert_eq!(s.run_menu("settings", "ma:x")["open"], "ma");
        assert_eq!(s.run_menu("settings", "ma")["open"], "ma");
        s.run_menu("toggleHidden", &macd);
        assert_eq!(s.prefs.hidden, [macd.clone()]);
        // Removed: its hidden state goes too.
        s.run_menu(&format!("remove:{macd}"), "");
        assert!(s.prefs.hidden.is_empty() && ids(&s) == ["RSI"]);

        s.run_menu("builtin:volume", "");
        assert!(!s.volume);
        s.run_menu("builtin:events", "");
        assert_eq!(s.prefs.events, !crate::prefs::Prefs::default().events);
        s.run_menu("builtin:ma", "");
        assert!(s.has_builtin("ma"));
        s.run_menu("layer:back:ma", "");
        assert_eq!(s.prefs.layers[0], "ma");
        s.run_menu("layerReset", "");
        assert!(s.prefs.layers.is_empty());

        s.add_compare("QQQ");
        s.run_menu("clearCompares", "");
        assert!(s.compare_symbols.is_empty());
        s.chart.manual_range = Some((1.0, 2.0));
        s.run_menu("resetView", "");
        assert_eq!(s.chart.manual_range, None);
        // A second VWAP is another color.
        s.run_menu("anchorVwap:1700000000", "");
        s.run_menu("anchorVwap:1700000000", "");
        let v: Vec<&StudyRecord> = s.studies.iter().filter(|r| r.study.kind == StudyKind::Vwap).collect();
        assert_eq!(v[0].to_json()["vw"]["anchor"], "t:1700000000");
        assert_ne!(v[0].study.color, v[1].study.color);
    }
}
