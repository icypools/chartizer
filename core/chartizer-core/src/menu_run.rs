//! What the items of the chart's menu, a legend line's menu and buttons, and the indicator picker do, by the ids
//! menus.rs gives them, and the stack of panes some of them move.

use super::*;

impl Session {
    /// Runs item `id` ("layer:<move>:<key>", "remove:<key>", "anchorVwap:<time>", "builtin:<key>", "study:<name>"
    /// and "type:<name>" carry their argument); `key`: the legend line it belongs to. The answer is what is left to the shell: `open`
    /// ("ma" or "st:<id>": settings to show), `prefs` (prefs.json keys to save), `save` (the chart's own settings
    /// changed), `compares` (the compared symbols did), `extras` (finer bars or venue sums are missing) and `view` (the
    /// pointer's answer, after "resetView").
    pub fn run_menu(&mut self, id: &str, key: &str) -> Value {
        let (head, arg) = id.split_once(':').unwrap_or((id, ""));
        // One average's line stands for the set.
        let key = if key.starts_with("ma:") { "ma" } else { key };
        let was = (self.prefs.hidden.clone(), self.prefs.layers.clone(), self.prefs.events, self.compare_symbols.clone());
        let mut out = json!({});
        let save = match head {
            "settings" => return json!({"open": key}),
            "editMAs" => return json!({"open": "ma"}),
            "edit" if arg == "ma" => return json!({"open": "ma"}),
            "edit" => return json!({"open": format!("st:{arg}")}),
            "resetView" => return json!({"view": self.home()}),
            "layer" => {
                let (mv, k) = arg.split_once(':').unwrap_or((arg, ""));
                self.command(&json!({"cmd": "moveLayer", "key": k, "move": mv}));
                false
            }
            "layerReset" => {
                self.command(&json!({"cmd": "moveLayer", "reset": true}));
                false
            }
            "toggleHidden" => {
                self.command(&json!({"cmd": "setHidden", "key": key}));
                false
            }
            "remove" => self.command(&json!({"cmd": "removeSeries", "key": arg}))["removed"] == true,
            "deleteDrawing" => self.command(&json!({"cmd": "deleteSelected"}))["removed"] == true,
            "clearCompares" => {
                self.command(&json!({"cmd": "clearCompares"}));
                true
            }
            "paneUp" | "paneDown" => key.strip_prefix("st:").is_some_and(|k| self.move_pane(Some(k), if head == "paneUp" { -1 } else { 1 })),
            "priceUp" | "priceDown" => self.move_pane(None, if head == "priceUp" { -1 } else { 1 }),
            "anchorVwap" => match arg.parse::<i64>() {
                Ok(t) => {
                    let id = self.add_study(StudyKind::Vwap);
                    self.update_study(&id, &json!({"vwap": {"anchor": format!("t:{t}")}}));
                    true
                }
                Err(_) => false,
            },
            "builtin" if arg == "events" => {
                let on = !self.prefs.events;
                self.apply_prefs(&json!({"chart.events": on}));
                false
            }
            "builtin" => self.set_builtin(arg, !self.has_builtin(arg), None),
            "type" => {
                self.command(&json!({"cmd": "setChartStyle", "style": {"type": arg}}));
                true
            }
            "invert" => {
                self.command(&json!({"cmd": "setScale", "inverted": !self.chart.options.inverted}));
                true
            }
            "study" => StudyKind::from_name(arg).map(|k| self.add_study(k)).is_some(),
            _ => false,
        };
        let mut prefs = serde_json::Map::new();
        if was.0 != self.prefs.hidden {
            prefs.insert("chart.hidden".into(), json!(self.prefs.hidden));
        }
        if was.1 != self.prefs.layers {
            prefs.insert("chart.layers".into(), json!(self.prefs.layers));
        }
        if was.2 != self.prefs.events {
            prefs.insert("chart.events".into(), json!(self.prefs.events));
        }
        if !prefs.is_empty() {
            out["prefs"] = Value::Object(prefs);
        }
        out["save"] = json!(save);
        out["compares"] = json!(was.3 != self.compare_symbols);
        out["extras"] = json!(save && self.extras_request().is_some());
        out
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

    /// Each item changes the session as a click should, and names what the shell has to save, open or load.
    #[test]
    fn menu_items_by_id() {
        let mut s = Session::new(false);
        let bars = demo_bars(300, 1, s.interval);
        s.set_bars(bars);
        assert_eq!(s.run_menu("study:RSI", "")["save"], true);
        s.run_menu("study:MACD", "");
        assert_eq!(ids(&s), ["RSI", "MACD"]);
        let macd = format!("st:{}", s.studies[1].id);
        // Up past the RSI, then above the price chart, then no further.
        assert_eq!(s.run_menu("paneUp", &macd)["save"], true);
        assert_eq!(ids(&s), ["MACD", "RSI"]);
        s.run_menu("paneUp", &macd);
        assert_eq!(s.pane_stack()[1], None);
        assert_eq!(s.run_menu("paneUp", &macd)["save"], false);
        assert_eq!(s.pane_moves(&macd), Some(json!({"up": false, "down": true})));
        s.run_menu("priceUp", "");
        assert_eq!(s.pane_stack()[0], None);

        assert_eq!(s.run_menu("settings", &macd)["open"], json!(macd));
        assert_eq!(s.run_menu("settings", "ma:x")["open"], "ma");
        assert_eq!(s.run_menu("editMAs", "")["open"], "ma");
        let r = s.run_menu("toggleHidden", &macd);
        assert_eq!((r["prefs"]["chart.hidden"].clone(), r["save"].clone()), (json!([macd]), json!(false)));
        // Removed: its hidden state goes too.
        let r = s.run_menu(&format!("remove:{macd}"), "");
        assert_eq!((r["prefs"]["chart.hidden"].clone(), r["save"].clone()), (json!([]), json!(true)));

        assert_eq!(s.run_menu("builtin:volume", "")["save"], true);
        assert!(!s.volume);
        assert_eq!(s.run_menu("builtin:events", "")["prefs"], json!({"chart.events": !crate::prefs::Prefs::default().events}));
        s.run_menu("builtin:ma", "");
        assert!(s.has_builtin("ma"));
        let r = s.run_menu("layer:back:ma", "");
        assert_eq!(r["prefs"]["chart.layers"][0], "ma");
        assert_eq!(s.run_menu("layerReset", "")["prefs"], json!({"chart.layers": []}));

        s.add_compare("QQQ");
        assert_eq!(s.run_menu("clearCompares", "")["compares"], true);
        assert!(s.run_menu("resetView", "")["view"]["zoom"] == true);
        // A second VWAP is another color.
        s.run_menu("anchorVwap:1700000000", "");
        s.run_menu("anchorVwap:1700000000", "");
        let v: Vec<&StudyRecord> = s.studies.iter().filter(|r| r.study.kind == StudyKind::Vwap).collect();
        assert_eq!(v[0].to_json()["vw"]["anchor"], "t:1700000000");
        assert_ne!(v[0].study.color, v[1].study.color);
    }
}
