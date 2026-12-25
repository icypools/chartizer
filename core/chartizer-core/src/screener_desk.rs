//! The Screener window's state and rules on every platform: the screen being edited (its bounds as typed), the last
//! run's matches, saving, renaming and deleting screens. The app sends what was done (`act`), draws `view`, and runs
//! what `wants` in the background when `act` says "load" (chartizer-ffi: `screenerDo`, `screenerRun`).

use crate::screener::{self as sc, Field, Screen, Unit, FIELDS, GROUPS};
use crate::watchlist::Watchlist;
use crate::words::w;
use serde_json::{json, Map, Value};

#[derive(Clone, Default, PartialEq)]
struct DraftFilter {
    field: String,
    min: String,
    max: String,
    values: Vec<String>,
}

/// A screen as the editor holds it.
#[derive(Clone, Default, PartialEq)]
struct Draft {
    id: String,
    name: String,
    builtin: bool,
    universe: String,
    timeframe: String,
    sort: String,
    desc: bool,
    filters: Vec<DraftFilter>,
}

impl Draft {
    fn of(s: &Screen) -> Draft {
        Draft {
            id: s.id.clone(),
            name: s.name.clone(),
            builtin: s.builtin,
            universe: s.universe.clone(),
            timeframe: s.timeframe.into(),
            sort: s.sort.id.into(),
            desc: s.desc,
            filters: s
                .filters
                .iter()
                .map(|x| DraftFilter {
                    field: x.field.id.into(),
                    min: x.min.map(sc::amount_text).unwrap_or_default(),
                    max: x.max.map(sc::amount_text).unwrap_or_default(),
                    values: x.values.clone(),
                })
                .collect(),
        }
    }

    /// The screen as `Screen::parse` reads it; a built-in one's copy gets its own id.
    fn json(&self) -> Value {
        json!({
            "id": if self.builtin { "" } else { &self.id }, "name": self.name, "universe": self.universe, "timeframe": self.timeframe,
            "sort": self.sort, "desc": self.desc,
            "filters": self.filters.iter().map(|x| json!({"field": x.field, "min": x.min, "max": x.max, "values": x.values})).collect::<Vec<_>>(),
        })
    }

    fn title(&self) -> &str {
        if self.name.trim().is_empty() { w("newScreen") } else { &self.name }
    }
}

/// A run to make: the screen, the symbols of the watchlist it is on, and which run it is.
pub struct Want {
    pub screen: Screen,
    pub symbols: Option<Vec<String>>,
    pub demo: bool,
    run: u64,
}

#[derive(Default)]
pub struct ScreenerDesk {
    /// prefs.json's text, for the saved screens.
    prefs: String,
    lists: Vec<Watchlist>,
    demo: bool,
    draft: Option<Draft>,
    /// `Screen::table` of the last run, and the run that made it.
    results: Option<(u64, Value)>,
    run: u64,
    want: Option<Want>,
    running: bool,
    error: String,
    note: String,
}

fn fill(key: &str, name: &str, n: usize, m: usize) -> String {
    w(key).replace("{name}", name).replace("{n}", &n.to_string()).replace("{m}", &m.to_string())
}

impl ScreenerDesk {
    fn saved(&self) -> Vec<Screen> {
        sc::saved_in(&self.prefs)
    }

    /// The saved screen being edited.
    fn original(&self) -> Option<Draft> {
        let d = self.draft.as_ref().filter(|d| !d.builtin && !d.id.is_empty())?;
        self.saved().iter().find(|s| s.id == d.id).map(Draft::of)
    }

    fn show(&mut self, d: Option<Draft>, run: bool) {
        self.draft = d;
        self.results = None;
        self.stop();
        self.error.clear();
        self.note.clear();
        if run {
            self.start();
        }
    }

    fn stop(&mut self) {
        self.run += 1;
        self.running = false;
        self.want = None;
    }

    fn start(&mut self) {
        self.stop();
        self.error.clear();
        self.note.clear();
        let Some(d) = &self.draft else { return };
        match Screen::parse(&d.json()) {
            Ok(screen) => {
                let symbols = screen.watchlist().map(|n| self.lists.iter().find(|w| w.name.to_lowercase() == n.to_lowercase()).map(|w| w.symbols.clone()).unwrap_or_default());
                self.want = Some(Want { screen, symbols, demo: self.demo, run: self.run });
                self.running = true;
            }
            Err(e) => self.error = e,
        }
    }

    /// The run to make, once.
    pub fn wants(&mut self) -> Option<Want> {
        self.want.take()
    }

    /// A run's table, or why it failed; dropped when another screen or run came meanwhile.
    pub fn took(&mut self, w: &Want, r: Result<Value, String>) {
        if w.run != self.run {
            return;
        }
        self.running = false;
        match r {
            Ok(t) => self.results = Some((w.run, t)),
            Err(e) => self.error = if e.is_empty() { crate::words::w("screenerFailed").into() } else { e },
        }
    }

    /// An edit of the saved screens; the prefs.json key it changed goes in `out`.
    fn edit(&mut self, op: Value, out: &mut Map<String, Value>) -> bool {
        match sc::edit(&self.prefs, &op) {
            Ok(t) => {
                let saved = serde_json::from_str::<Value>(&t).ok().and_then(|v| v.get(sc::KEY).cloned()).unwrap_or(Value::Null);
                self.prefs = t;
                self.error.clear();
                out.insert("prefs".into(), json!({ sc::KEY: saved }));
                true
            }
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    /// Saves the draft under a name: its own screen, or a new one (`copy`).
    fn save(&mut self, name: &str, copy: bool, out: &mut Map<String, Value>) {
        let Some(mut d) = self.draft.clone() else { return };
        d.name = name.trim().to_string();
        if copy {
            (d.id, d.builtin) = (String::new(), false);
        }
        if self.edit(json!({"op": "save", "screen": d.json()}), out) {
            // As the core wrote it: its id, its bounds normalized.
            let l = d.name.to_lowercase();
            self.draft = self.saved().iter().find(|s| s.name.to_lowercase() == l).map(Draft::of).or(Some(d));
        }
    }

    /// One step: `op` and what it needs, with the files as they are: "prefs" (prefs.json's text) and "lists"
    /// (watchlists.json's). The answer: "prefs" (keys to save), "listEdit" (a watchlist edit to make),
    /// "load" (a run to make), "typing" (the form shows what was set already), and the question a menu's item asks first:
    /// "ask" {title, name, placeholder, op} (the step to make with the "name" typed) or "confirm" {title, message,
    /// button, op}.
    ///
    /// Ops: `open` {name?, list?, demo?} (that screen, else the first, run; "list": the phone starts on the list of
    /// screens), `pick` {id, run?}, `list` (back to the list), `new`, `set` {universe|timeframe|sort|desc|name},
    /// `min`|`max` {i, v}, `choice` {i, v, on}, `addFilter` {id}, `removeFilter` {i}, `sortBy` {id} (a column header),
    /// `run`, `revert`, `save` (a new screen under the name typed), `saveAs` {name}, `rename` {name}, `delete`,
    /// `reset`, `menu` {item, id?} (an item of that screen's menu, of the open one's or of "addTo"), `addMatches`
    /// {list|null}, `close`.
    pub fn act(&mut self, v: &Value, new_id: fn() -> String) -> Map<String, Value> {
        let mut out = Map::new();
        if let Some(p) = v["prefs"].as_str() {
            self.prefs = p.into();
        }
        if !v["lists"].is_null() {
            self.lists = crate::list_ui::lists_of(v).watchlists.into_iter().filter(|w| !w.is_portfolios()).collect();
        }
        // What is being set in the form: its fields aren't drawn again for it.
        if matches!(v["op"].as_str(), Some("min" | "max" | "choice")) || v["name"].is_string() && v["op"] == "set" {
            out.insert("typing".into(), json!(true));
        }
        let st = |k: &str| v[k].as_str().unwrap_or("");
        let first = |s: &Self| s.saved().iter().chain(sc::builtin()).next().map(Draft::of);
        let i = v["i"].as_u64().map_or(usize::MAX, |i| i as usize);
        match st("op") {
            "open" => {
                self.demo = v["demo"] == true;
                let named = Some(st("name")).filter(|n| !n.trim().is_empty()).and_then(|n| sc::find(&self.prefs, n)).map(|s| Draft::of(&s));
                let d = named.or_else(|| if v["list"] == true { None } else { first(self) });
                self.show(d, true);
            }
            "pick" => {
                if let Some(s) = sc::find(&self.prefs, st("id")) {
                    self.show(Some(Draft::of(&s)), v["run"] != false);
                }
            }
            "list" => self.show(None, false),
            "new" => self.show(Some(Draft::of(&sc::new_screen())), false),
            "run" => self.start(),
            "revert" => {
                if let Some(d) = self.original() {
                    self.draft = Some(d);
                    self.error.clear();
                }
            }
            "save" => {
                let Some(d) = &self.draft else { return out };
                let name = d.title().to_string();
                let taken = d.builtin && sc::builtin().iter().any(|b| b.name.to_lowercase() == name.trim().to_lowercase());
                let copy = self.original().is_none();
                self.save(&if taken { fill("screener.copyName", &name, 0, 0) } else { name }, copy, &mut out);
            }
            "saveAs" => self.save(st("name"), true, &mut out),
            "rename" => {
                let Some(d) = self.original() else {
                    self.error = crate::words::w("screenBuiltinRename").into();
                    return out;
                };
                if self.edit(json!({"op": "rename", "id": d.id, "to": st("name")}), &mut out) {
                    let name = self.saved().iter().find(|s| s.id == d.id).map(|s| s.name.clone());
                    if let (Some(now), Some(name)) = (&mut self.draft, name) {
                        now.name = name;
                    }
                }
            }
            "delete" => {
                let Some(d) = self.original() else {
                    self.error = crate::words::w("screenBuiltinDelete").into();
                    return out;
                };
                if self.edit(json!({"op": "delete", "id": d.id}), &mut out) {
                    let next = if v["list"] == true { None } else { first(self) };
                    self.show(next, false);
                }
            }
            "reset" => {
                if self.edit(json!({"op": "reset"}), &mut out) && self.draft.as_ref().is_some_and(|d| !d.builtin && !d.id.is_empty()) {
                    let next = first(self);
                    self.show(next, true);
                }
            }
            // The open screen, or the one whose menu it is: that one is opened first.
            "menu" => {
                let item = st("item");
                if v["id"].is_string() {
                    out = self.act(&json!({"op": "pick", "id": v["id"], "run": item == "run"}), new_id);
                }
                let ask = |op: &str, title: &str, name: &str| json!({"op": op, "title": w(title), "name": name, "placeholder": w("screener.screenName")});
                let confirm = |op: &str, title: &str, message: &str, button: &str| json!({"op": op, "title": title, "message": message, "button": w(button)});
                let mine = self.original().is_some();
                let d = self.draft.clone().unwrap_or_default();
                match item {
                    "run" if v["id"].is_string() => {}
                    "duplicate" | "saveAs" => {
                        let name = if d.name.trim().is_empty() { d.title().to_string() } else { fill("screener.copyName", d.name.trim(), 0, 0) };
                        out.insert("ask".into(), ask("saveAs", "screener.saveTitle", &name));
                    }
                    "save" if !mine => return self.act(&json!({"op": "menu", "item": "saveAs"}), new_id),
                    "rename" if mine => {
                        out.insert("ask".into(), ask("rename", "screener.renameTitle", &d.name));
                    }
                    "delete" if mine => {
                        out.insert("confirm".into(), confirm("delete", &fill("deleteNamed", &d.name, 0, 0), "", "delete"));
                    }
                    "reset" => {
                        out.insert("confirm".into(), confirm("reset", w("screener.resetTitle"), w("screener.resetBody"), "screener.resetButton"));
                    }
                    to if to.starts_with("addMatches:") => return self.act(&json!({"op": "addMatches", "list": to.split_once(':').map(|t| t.1)}), new_id),
                    // Nothing to ask, or why it can't be done.
                    op => return self.act(&json!({"op": op}), new_id),
                }
            }
            "addMatches" => {
                let symbols = self.results.as_ref().map(|r| r.1["symbols"].clone()).unwrap_or(json!([]));
                let name = self.draft.as_ref().map(|d| d.name.trim()).filter(|n| !n.is_empty()).unwrap_or(w("screener.listName"));
                let op = json!({"op": "addMatches", "symbols": symbols, "list": st("list"), "name": name, "id": new_id()});
                self.note = crate::watchlist::matches_text(&self.lists, &op);
                out.insert("listEdit".into(), op);
            }
            "close" => {
                let (prefs, lists) = (std::mem::take(&mut self.prefs), std::mem::take(&mut self.lists));
                *self = ScreenerDesk { prefs, lists, run: self.run + 1, ..Default::default() };
            }
            op => self.edit_draft(op, v, i),
        }
        if self.want.is_some() {
            out.insert("load".into(), json!(true));
        }
        out
    }

    fn edit_draft(&mut self, op: &str, v: &Value, i: usize) {
        let st = |k: &str| v[k].as_str().unwrap_or("");
        let Some(d) = &mut self.draft else { return };
        match op {
            "set" => {
                for (k, x) in [("universe", &mut d.universe), ("timeframe", &mut d.timeframe), ("sort", &mut d.sort), ("name", &mut d.name)] {
                    if let Some(s) = v[k].as_str() {
                        *x = s.into();
                    }
                }
                d.desc = v["desc"].as_bool().unwrap_or(d.desc);
            }
            "min" | "max" => {
                if let Some(f) = d.filters.get_mut(i) {
                    *(if op == "min" { &mut f.min } else { &mut f.max }) = st("v").into();
                }
            }
            // One choice always stays.
            "choice" => {
                if let Some(f) = d.filters.get_mut(i) {
                    let on = v["on"] == true;
                    if on && !f.values.iter().any(|x| x == st("v")) {
                        f.values.push(st("v").into());
                    } else if !on && f.values.len() > 1 {
                        f.values.retain(|x| x != st("v"));
                    }
                }
            }
            "addFilter" => {
                if let Some(f) = sc::field(st("id")).filter(|f| !d.filters.iter().any(|x| x.field == f.id)) {
                    d.filters.push(DraftFilter { field: f.id.into(), values: f.choices().into_iter().take(1).collect(), ..Default::default() });
                }
            }
            "removeFilter" => {
                if i < d.filters.len() {
                    d.filters.remove(i);
                }
            }
            // The column already sorted on turns around; another starts with its highest.
            "sortBy" => {
                d.desc = d.sort != st("id") || !d.desc;
                d.sort = st("id").into();
                self.start();
            }
            _ => {}
        }
    }

    /// The window: `{title, name, badge, saved, actions (menu items for the open screen: menus.rs `open_item`),
    /// sections, editor (null on the list of screens), running, status, problem, note, notes, addTo (menu items: where
    /// the matches can go, none without any), empty ({title, text} when nothing matches), tableKey, table?}`; the table
    /// is left out while it is the one `have` names.
    pub fn view(&self, have: Option<&str>) -> Value {
        let saved = self.saved();
        let d = self.draft.clone().unwrap_or_default();
        let original = self.original();
        let changed = original.as_ref().is_some_and(|o| *o != d);
        let row = |s: &Screen| json!({"id": s.id, "name": s.name, "summary": s.summary(), "builtin": s.builtin, "menu": crate::menus::saved_item(("run", w("screener.runShort")), false, !s.builtin), "selected": self.draft.is_some() && s.id == d.id});
        let section = |title: &str, l: &[Screen]| json!({"title": w(title), "screens": l.iter().map(row).collect::<Vec<_>>()});
        let mut sections = vec![section("screener.builtIn", sc::builtin())];
        if !saved.is_empty() {
            sections.insert(0, section("screener.myScreens", &saved));
        }
        let badge = match &original {
            _ if self.draft.is_none() => "",
            _ if d.builtin => w("screener.builtIn"),
            None => w("newDraft"),
            Some(_) if changed => w("edited"),
            _ => "",
        };
        let table = self.results.as_ref().map(|r| &r.1);
        let (count, matched) = table.map_or((0, 0), |t| {
            let n = t["count"].as_u64().unwrap_or(0) as usize;
            (n, t["matched"].as_u64().map_or(n, |m| m as usize))
        });
        let status = match (self.running, table) {
            (true, _) => w("screener.screening").into(),
            (_, None) => w("screener.idle").into(),
            _ if count == 0 => w("screener.empty").into(),
            _ if matched > count => fill("screener.matchesOf", "", count, matched),
            _ if count == 1 => w("screener.match").into(),
            _ => fill("screener.matches", "", count, 0),
        };
        let list_name = if d.name.trim().is_empty() { w("screener.listName") } else { d.name.trim() };
        let mut add_to = vec![];
        if count > 0 {
            add_to.push(json!({"id": "addMatches:", "label": fill("screener.newWatchlist", list_name, 0, 0), "icon": "add"}));
            if !self.lists.is_empty() {
                add_to.push(json!({"section": w("screener.addTo"), "items": self.lists.iter().map(|w| json!({"id": format!("addMatches:{}", w.id), "label": w.name})).collect::<Vec<_>>()}));
            }
        }
        let mut out = json!({
            "title": d.title(), "name": d.name, "badge": badge, "saved": original.is_some(),
            "actions": crate::menus::open_item((if original.is_some() { "save" } else { "screener.saveAs" }, self.draft.is_some() && (original.is_none() || changed)), changed, original.is_some(), true, !saved.is_empty()),
            "sections": sections, "editor": self.draft.as_ref().map(|d| self.editor(d)),
            "running": self.running, "status": status, "problem": self.error, "note": self.note,
            "notes": table.map(|t| t["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("  ")).unwrap_or_default(),
            "addTo": add_to,
            "empty": (count == 0 && table.is_some() && !self.running).then(|| json!({"title": w("screener.empty"), "text": w("screener.emptyBody")})),
        });
        let key = self.results.as_ref().map(|r| r.0.to_string());
        out["tableKey"] = json!(key);
        if let Some(t) = table.filter(|_| key.as_deref() != have) {
            out["table"] = shown(t);
        }
        out
    }

    fn editor(&self, d: &Draft) -> Value {
        let tf = d.timeframe.as_str();
        let named = |f: &Field| json!({"id": f.id, "label": f.title(tf)});
        let filters: Vec<Value> = d
            .filters
            .iter()
            .filter_map(|x| {
                let f = sc::field(&x.field)?;
                let hint = f.hint();
                let choices: Vec<Value> = f.choices().iter().map(|c| json!({"label": c, "on": x.values.iter().any(|v| v == c)})).collect();
                Some(json!({
                    "label": f.title(tf), "choice": f.unit == Unit::Choice, "choices": choices, "text": x.values.join(", "),
                    "min": x.min, "max": x.max, "hint": hint,
                }))
            })
            .collect();
        let add: Vec<Value> = GROUPS
            .iter()
            .map(|g| (g, FIELDS.iter().filter(|f| f.group == *g && !d.filters.iter().any(|x| x.field == f.id)).map(named).collect::<Vec<_>>()))
            .filter(|(_, l)| !l.is_empty())
            .map(|(g, l)| json!({"title": g, "fields": l}))
            .collect();
        let names: Vec<String> = self.lists.iter().map(|w| w.name.clone()).collect();
        let universes = sc::universes(&names);
        // The list's id as the picker has it, whatever case the screen spells the watchlist in.
        let universe = universes.iter().filter_map(|u| u["id"].as_str()).find(|u| u.to_lowercase() == d.universe.to_lowercase()).unwrap_or(&d.universe).to_string();
        json!({
            "universe": universe, "universes": universes, "timeframe": tf, "timeframes": sc::timeframes(),
            "sort": d.sort, "sorts": FIELDS.iter().filter(|f| f.sortable()).map(named).collect::<Vec<_>>(), "desc": d.desc,
            "filters": filters, "addFilter": add,
        })
    }
}

/// The matches as the window draws them: the headers with the sort's arrow and their hint, the columns a phone has
/// room for ("compact": the first two and the one sorted on) and each row's other numbers as a line ("detail").
fn shown(t: &Value) -> Value {
    let cols = t["columns"].as_array().cloned().unwrap_or_default();
    let sorted = cols.iter().position(|c| c["id"] == t["sort"]);
    let heads: Vec<Value> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let arrow = match t["desc"] == true {
                _ if Some(i) != sorted => "",
                true => "down",
                false => "up",
            };
            json!({"id": c["id"], "label": c["label"], "arrow": arrow, "help": fill("screener.sortHelp", c["title"].as_str().unwrap_or(""), 0, 0)})
        })
        .collect();
    let compact: Vec<usize> = (0..cols.len().min(2)).chain(sorted.filter(|i| *i > 1)).collect();
    let rows: Vec<Value> = t["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let sym = r["symbol"].as_str().unwrap_or("");
            let rest = cols.iter().zip(r["cells"].as_array().into_iter().flatten()).enumerate().filter(|(i, _)| !compact.contains(i));
            let detail: Vec<String> = rest.map(|(_, (c, x))| format!("{} {}", c["label"].as_str().unwrap_or(""), x.as_str().unwrap_or(""))).collect();
            json!({"symbol": sym, "name": r["name"], "cells": r["cells"], "tones": r["tones"], "detail": detail.join("  ·  "),
                "chartHelp": fill("chartNamed", sym, 0, 0), "addHelp": fill("screener.addOneHelp", sym, 0, 0)})
        })
        .collect();
    json!({"columns": heads, "rows": rows, "compact": compact})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> String {
        crate::watchlist::new_id()
    }

    fn desk() -> ScreenerDesk {
        let mut d = ScreenerDesk::default();
        let lists = json!({"version": 2, "watchlists": [{"id": "11111111-1111-4111-8111-111111111111", "name": "Tech", "symbols": ["AAPL", "MSFT"]}]}).to_string();
        assert_eq!(d.act(&json!({"op": "open", "prefs": "{\"theme\":\"x\"}", "lists": lists}), id)["load"], true);
        d
    }

    #[test]
    fn opens_on_the_first_screen_and_takes_the_last_run_only() {
        let mut d = desk();
        let v = d.view(None);
        assert_eq!((v["title"].as_str(), v["badge"].as_str(), v["running"].as_bool()), (Some("Top Gainers"), Some("Built In"), Some(true)));
        let old = d.wants().unwrap();
        d.act(&json!({"op": "sortBy", "id": "volume"}), id);
        let new = d.wants().unwrap();
        assert!(new.screen.desc && new.screen.sort.id == "volume");
        d.took(&old, Err("late".into()));
        assert_eq!(d.view(None)["problem"], "");
        let rows = [sc::Row { symbol: "AAPL".into(), ..Default::default() }];
        d.took(&new, Ok(new.screen.table(&rows, &["One.".into()])));
        let v = d.view(None);
        assert_eq!((v["status"].as_str(), v["empty"].as_object().map(|_| true), v["notes"].as_str()), (Some("1 match"), None, Some("One.")));
        assert_eq!(v["table"]["columns"][2]["arrow"], "down");
        assert_eq!(v["table"]["compact"], json!([0, 1, 2]));
        assert!(d.view(v["tableKey"].as_str()).get("table").is_none());
        // The same column again turns the order around.
        d.act(&json!({"op": "sortBy", "id": "volume"}), id);
        assert!(!d.wants().unwrap().screen.desc);
        let e = d.act(&json!({"op": "addMatches", "list": null}), id);
        assert_eq!((e["listEdit"]["symbols"][0].as_str(), e["listEdit"]["name"].as_str()), (Some("AAPL"), Some("Top Gainers")));
    }

    #[test]
    fn saves_renames_and_deletes() {
        let mut d = desk();
        let out = d.act(&json!({"op": "save"}), id);
        assert_eq!(out["prefs"][sc::KEY].as_array().map(Vec::len), Some(1));
        assert!(d.prefs.contains("theme"));
        let v = d.view(None);
        assert_eq!((v["name"].as_str(), v["saved"].as_bool(), v["actions"][0]["enabled"].as_bool()), (Some("Top Gainers Copy"), Some(true), Some(false)));
        assert_eq!(v["sections"][0]["screens"][0]["selected"], true);
        d.act(&json!({"op": "min", "i": 0, "v": "7"}), id);
        assert_eq!(d.view(None)["badge"], "Edited");
        d.act(&json!({"op": "revert"}), id);
        assert_eq!(d.view(None)["badge"], "");
        d.act(&json!({"op": "rename", "name": "Mine"}), id);
        assert_eq!(d.view(None)["title"], "Mine");
        d.act(&json!({"op": "rename", "name": "Top Losers"}), id);
        assert!(!d.view(None)["problem"].as_str().unwrap().is_empty());
        let out = d.act(&json!({"op": "delete"}), id);
        assert!(out["prefs"][sc::KEY].is_null());
        assert_eq!(d.view(None)["title"], "Top Gainers");
        d.act(&json!({"op": "delete"}), id);
        assert!(!d.view(None)["problem"].as_str().unwrap().is_empty());
    }

    #[test]
    fn a_menu_asks_about_its_own_screen() {
        let mut d = desk();
        let menu = |d: &mut ScreenerDesk, item: &str, of: Value| d.act(&json!({"op": "menu", "item": item, "id": of}), id);
        // A built-in screen: a copy under a new name; it is neither renamed nor deleted, and says so.
        let r = menu(&mut d, "duplicate", json!("builtin:losers"));
        assert_eq!((r["ask"]["op"].as_str(), r["ask"]["name"].as_str(), r.contains_key("load")), (Some("saveAs"), Some("Top Losers Copy"), false));
        assert_eq!(menu(&mut d, "save", Value::Null)["ask"], r["ask"]);
        assert!(menu(&mut d, "delete", Value::Null).is_empty() && !d.view(None)["problem"].as_str().unwrap().is_empty());
        assert_eq!(menu(&mut d, "run", json!("builtin:losers"))["load"], true);
        // One of one's own.
        d.act(&json!({"op": "saveAs", "name": "Mine"}), id);
        assert_eq!(menu(&mut d, "rename", Value::Null)["ask"]["name"], "Mine");
        assert_eq!(menu(&mut d, "delete", Value::Null)["confirm"]["title"], "Delete “Mine”?");
        assert!(menu(&mut d, "reset", Value::Null)["confirm"]["message"].as_str().is_some_and(|m| !m.is_empty()));
        d.act(&json!({"op": "min", "i": 0, "v": "7"}), id);
        assert!(menu(&mut d, "save", Value::Null).contains_key("prefs"));
    }

    #[test]
    fn edits_filters_and_finds_the_watchlist() {
        sc::tests::sectors();
        let mut d = desk();
        d.act(&json!({"op": "new"}), id);
        assert_eq!(d.view(None)["badge"], "New");
        d.act(&json!({"op": "addFilter", "id": "sector"}), id);
        let last = |d: &ScreenerDesk| d.view(None)["editor"]["filters"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last(&d)["text"], "Technology");
        d.act(&json!({"op": "choice", "i": 2, "v": "Technology", "on": false}), id);
        assert_eq!(last(&d)["text"], "Technology");
        d.act(&json!({"op": "choice", "i": 2, "v": "Energy", "on": true}), id);
        assert_eq!(last(&d)["text"], "Technology, Energy");
        d.act(&json!({"op": "set", "universe": "watchlist:tech"}), id);
        assert_eq!(d.view(None)["editor"]["universe"], "watchlist:Tech");
        // Sectors can't be checked on a list.
        d.act(&json!({"op": "run"}), id);
        assert!(d.wants().is_none() && !d.view(None)["problem"].as_str().unwrap().is_empty());
        d.act(&json!({"op": "removeFilter", "i": 2}), id);
        d.act(&json!({"op": "run"}), id);
        assert_eq!(d.wants().unwrap().symbols.unwrap(), ["AAPL", "MSFT"]);
    }

    #[test]
    fn the_phone_starts_on_the_list() {
        let mut d = ScreenerDesk::default();
        assert!(d.act(&json!({"op": "open", "list": true}), id).is_empty());
        assert!(d.view(None)["editor"].is_null());
        assert_eq!(d.act(&json!({"op": "pick", "id": "builtin:losers"}), id)["load"], true);
        assert_eq!(d.view(None)["title"], "Top Losers");
    }
}
