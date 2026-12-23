//! A window and its charts: the grid's shape, which chart is active, what the charts follow from each other, their
//! shared and own timeframes, saved layouts, and what AI control reads and changes of it. Every app keeps a `Window`
//! beside its charts, sends an edit (`Window::run`) and loads the charts the answer names. What a chart is differs
//! (`ChartCell`): a `Session`, a C handle, or a saved ChartLayout as JSON (the Apple apps' charts).

use crate::layouts::{same_setup, GridPreset, GridShares, GridSync, LayoutFile, DEFAULT_LAYOUT_ID, MAX_CELLS};
use crate::model::Interval;
use crate::session::Session;
use crate::words::{counted, named, w};
use serde_json::{json, Value};

/// One chart of a window.
pub trait ChartCell: Sized {
    fn symbol(&self) -> String;
    fn set_symbol(&mut self, symbol: &str);
    fn interval(&self) -> Interval;
    fn set_interval(&mut self, interval: Interval);
    /// Its whole setup as a ChartLayout, with the symbol and compares.
    fn setup(&self) -> Value;
    /// Takes a saved setup (a ChartLayout, or parts of one).
    fn restore(&mut self, layout: &Value);
    fn set_extended_hours(&mut self, on: bool);
    /// Compares without bars yet.
    fn incomplete(&self) -> bool;
    /// A new chart with this one's setup, symbol and settings.
    fn copy(&self) -> Self;
}

impl ChartCell for Session {
    fn symbol(&self) -> String {
        self.symbol.clone()
    }
    fn set_symbol(&mut self, symbol: &str) {
        self.symbol = symbol.to_string();
    }
    fn interval(&self) -> Interval {
        self.interval
    }
    fn set_interval(&mut self, interval: Interval) {
        self.interval = interval;
    }
    fn setup(&self) -> Value {
        self.capture_layout("", true)
    }
    fn restore(&mut self, layout: &Value) {
        let was = self.symbol.clone();
        self.apply_layout(layout);
        if self.symbol != was {
            // Another symbol's bars never show under this one's name.
            self.chart.bars.clear();
        }
    }
    fn set_extended_hours(&mut self, on: bool) {
        self.apply_prefs(&json!({"chart.eth": on}));
    }
    fn incomplete(&self) -> bool {
        !self.missing_compares().is_empty()
    }
    fn copy(&self) -> Session {
        let mut s = Session::new(self.system_dark);
        s.apply_prefs(&self.prefs.to_json());
        s.apply_layout(&self.setup());
        s
    }
}

/// The window as it was before the layout applied last: the undo step of that has it (`before_layout`).
static BEFORE_LAYOUT: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// The snapshot of the window from before a layout was applied since the last call.
pub fn before_layout() -> Option<Value> {
    BEFORE_LAYOUT.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// A chart kept as its saved setup.
impl ChartCell for Value {
    fn symbol(&self) -> String {
        self["symbol"].as_str().unwrap_or("").to_string()
    }
    fn set_symbol(&mut self, symbol: &str) {
        self["symbol"] = json!(symbol);
    }
    fn interval(&self) -> Interval {
        self["interval"].as_str().and_then(Interval::from_name).unwrap_or(crate::session::defaults::INTERVAL)
    }
    fn set_interval(&mut self, interval: Interval) {
        self["interval"] = json!(interval.name());
    }
    fn setup(&self) -> Value {
        self.clone()
    }
    fn restore(&mut self, layout: &Value) {
        let whole = layout["studies"].is_array();
        if let (Some(me), Some(l)) = (self.as_object_mut(), layout.as_object()) {
            // Left out of a whole setup when they are as shipped.
            if whole {
                me.remove("layers");
                me.remove("volume");
            }
            for (k, v) in l.iter().filter(|(k, v)| !matches!(k.as_str(), "id" | "name" | "grid") && !v.is_null()) {
                me.insert(k.clone(), v.clone());
            }
        }
    }
    fn set_extended_hours(&mut self, on: bool) {
        self["extendedHours"] = json!(on);
    }
    fn incomplete(&self) -> bool {
        false
    }
    fn copy(&self) -> Value {
        let mut v = self.clone();
        v["id"] = json!(crate::watchlist::new_id());
        v
    }
}

/// A window's state beside its charts, saved with them as a GridSnapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub preset: GridPreset,
    /// Each row's and cell's share: the dividers' places.
    pub shares: GridShares,
    /// The chart the header, the watchlist and the drawing tools act on.
    pub active: usize,
    pub sync: GridSync,
    /// The timeframe every chart follows unless it has its own; None: the first chart's.
    pub shared: Option<Interval>,
    /// The charts (0-based) with their own timeframe.
    pub own: Vec<usize>,
    pub show_watchlist: bool,
    /// Each chart's id, what its zoom is saved under (ui_state.rs); a chart saved before there were ids has its place.
    pub ids: Vec<String>,
}

impl Default for Window {
    fn default() -> Self {
        let preset = GridPreset::single();
        Window { shares: GridShares::even(&preset), preset, active: 0, sync: GridSync::default(), shared: None, own: vec![], show_watchlist: true, ids: vec!["0".into()] }
    }
}

/// What an edit leaves to the app: the charts to load, the prefs.json keys to save (null: remove the key), the new
/// layouts.json, a name to ask for (`{"id", "title", "name", "placeholder"}`: the action to send again with the name).
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    pub load: Vec<usize>,
    pub prefs: Option<Value>,
    pub file: Option<LayoutFile>,
    pub ask: Option<Value>,
}

impl Done {
    fn load(load: Vec<usize>) -> Done {
        Done { load, ..Done::default() }
    }
}

impl Window {
    pub fn to_json(&self) -> Value {
        let mut v = json!({"preset": self.preset.to_json(), "active": self.active, "sync": self.sync.to_json(), "showWatchlist": self.show_watchlist, "cellIDs": self.ids});
        if let Some(i) = self.shared {
            v["sharedInterval"] = json!(i.name());
        }
        if !self.own.is_empty() {
            v["ownInterval"] = json!(self.own);
        }
        self.shares.fit(&self.preset).write(&mut v);
        v
    }

    /// A saved window; anything missing as shipped.
    pub fn from_json(v: &Value) -> Window {
        let preset = GridPreset::from_json(&v["preset"]).unwrap_or_else(GridPreset::single);
        let n = preset.count();
        Window {
            shares: GridShares::from_json(&preset, v),
            active: (v["active"].as_u64().unwrap_or(0) as usize).min(n - 1),
            sync: GridSync::from_json(&v["sync"]),
            shared: v["sharedInterval"].as_str().and_then(Interval::from_name),
            own: v["ownInterval"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|k| k as usize).filter(|k| *k < n).collect(),
            show_watchlist: v["showWatchlist"].as_bool().unwrap_or(true),
            ids: (0..n).map(|k| v["cellIDs"][k].as_str().map_or_else(|| k.to_string(), String::from)).collect(),
            preset,
        }
    }

    /// The window with every chart's setup (GridSnapshot): what is saved, put back by "restore".
    pub fn snapshot<C: ChartCell>(&self, cells: &[C]) -> Value {
        let mut v = self.to_json();
        v["cells"] = Value::Array(cells.iter().map(ChartCell::setup).collect());
        v
    }

    /// The active chart's setup as a layout to save, with the whole grid when there are several charts.
    pub fn capture<C: ChartCell>(&self, cells: &[C], name: &str, include_symbol: bool) -> Value {
        let mut l = cells[self.active].setup();
        l["id"] = json!(crate::watchlist::new_id());
        l["name"] = json!(name);
        if !include_symbol {
            crate::layouts::without_symbols(&mut l);
        }
        if cells.len() > 1 {
            l["grid"] = self.snapshot(cells);
            // The ids are this window's: another one that takes the layout keeps its own.
            l["grid"].as_object_mut().map(|g| g.remove("cellIDs"));
        }
        l
    }

    /// The Layouts menu (menus.rs `layouts`), the current layout's name, and whether the chart differs from it.
    pub fn layout_menu<C: ChartCell>(&self, cells: &[C], file: &LayoutFile) -> Value {
        let mut m = file.menu();
        let cur = file.layout(&file.current_id());
        let mut now = cells[self.active].setup();
        crate::layouts::without_symbols(&mut now);
        m["modified"] = json!(!same_setup(&now, &cur));
        m["items"] = crate::menus::layouts(&m);
        m["name"] = cur["name"].clone();
        m
    }

    /// The phones' chart menu (menus.rs `phone_chart`): `view` has what the app knows ("wide", "panels", "crypto", "platform").
    /// Its grid, sync and layout items are the "menu" edit's.
    pub fn phone_menu<C: ChartCell>(&self, cells: &[C], file: &LayoutFile, view: &Value) -> Value {
        let (l, layouts, mut v) = (cells[self.active].setup(), self.layout_menu(cells, file), view.clone());
        v["type"] = l["chartStyle"]["type"].clone();
        v["grid"] = json!({"groups": self.preset.groups, "wide": view["wide"], "sync": self.sync.to_json()});
        v["layout"] = json!({"name": layouts["name"], "modified": layouts["modified"]});
        v["layouts"] = layouts;
        v["compares"] = json!(l["compares"].as_array().map_or(0, Vec::len));
        v["inverted"] = l["inverted"].clone();
        crate::menus::phone_chart(&v)
    }

    /// The window as AI control reads it (list_windows and the answer to every grid command). `number`: from 1.
    pub fn info<C: ChartCell>(&self, cells: &[C], number: i64) -> Value {
        let (shared, own) = self.timeframes(cells);
        let charts: Vec<Value> = cells
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let l = c.setup();
                let kinds: Vec<&str> = l["studies"].as_array().into_iter().flatten().filter_map(|s| crate::indicators::StudyKind::from_name(s["kind"].as_str()?)).map(|k| k.short()).collect();
                json!({"chart": k + 1, "symbol": l["symbol"], "timeframe": c.interval().name(), "own_timeframe": own.contains(&k), "chart_type": l["chartStyle"]["type"], "indicators": kinds})
            })
            .collect();
        json!({"window": number, "layout": self.preset.name(), "rows_or_columns": self.preset.groups, "columns": self.preset.columns, "active_chart": self.active + 1,
               "shared_timeframe": shared.name(), "charts": charts,
               "sync": {"symbol": self.sync.symbol, "timeframe": self.sync.interval, "crosshair": self.sync.crosshair, "time": self.sync.time},
               "watchlist_shown": self.show_watchlist})
    }

    /// The grid button's panel: the arrangements by number of charts, rows and columns of one's own, what the charts
    /// follow, the shared timeframe (several charts), a line of help and the way back. `added`: the person's own
    /// timeframes. Its edits: "preset", "sync", "shared", "clear", "reset".
    pub fn panel<C: ChartCell>(&self, cells: &[C], added: &Value) -> Value {
        let preset = |p: &GridPreset| json!({"preset": p.to_json(), "name": p.name(), "selected": *p == self.preset,
                                               "label": if p.count() == 1 { "1 Chart".into() } else { format!("{}  ({} Charts)", p.name(), p.count()) }});
        let presets: Vec<Value> = GridPreset::presets().iter().map(|(n, ps)| json!({"count": n, "presets": ps.iter().map(preset).collect::<Vec<_>>()})).collect();
        let even = !self.preset.columns && self.preset.groups.windows(2).all(|g| g[0] == g[1]);
        let (rows, cols) = if even { (self.preset.groups.len(), self.preset.groups[0]) } else { (2, 2) };
        let (shared, own) = self.timeframes(cells);
        let mut names: Vec<&str> = Interval::ALL.iter().map(|i| i.name()).collect();
        names.extend(added.as_array().into_iter().flatten().filter_map(Value::as_str));
        let follow = (cells.len() > 1).then(|| {
            json!({"label": "Shared Timeframe", "value": shared.name(),
                   "options": Interval::ordered(&names).iter().map(|i| json!({"id": i.name(), "label": i.long_name()})).collect::<Vec<_>>(),
                   "clear": (!own.is_empty()).then(|| format!("Use It on All Charts ({} {} Their Own)", own.len(), if own.len() == 1 { "Has" } else { "Have" }))})
        });
        json!({"title": w("chartsInWindow"), "presets": presets,
               "custom": {"label": "Custom", "rows": rows.min(CUSTOM_SIDE), "cols": cols.min(CUSTOM_SIDE), "side": CUSTOM_SIDE,
                          "rowsLabel": "Rows", "colsLabel": "Columns", "apply": "Apply", "tooMany": format!("Up to {MAX_CELLS} charts")},
               "sync": {"title": crate::menus::GRID_SYNC_TITLE, "items": crate::menus::grid_sync(&self.sync.to_json())},
               "shared": follow, "reset": w("resetToDefaults"),
               "help": "Click a chart to make it the one the top bar and the watchlist change. A timeframe picked then is that chart's own, unless Same Timeframe is on. Drawings belong to the symbol, so they show on every chart of it."})
    }

    /// The mark on each chart with a timeframe of its own ("label": the timeframe, "tooltip", "item": the way back, the
    /// "interval" edit without one); null for the others.
    pub fn marks<C: ChartCell>(&self, cells: &[C]) -> Value {
        let (shared, own) = self.timeframes(cells);
        let mark = |k: usize| json!({"label": cells[k].interval().name(), "tooltip": named("ownTimeframe", shared.name()), "item": named("useSharedTimeframe", shared.name())});
        (0..cells.len()).map(|k| if own.contains(&k) { mark(k) } else { Value::Null }).collect()
    }

    /// The shared timeframe and the charts with their own: those marked, and any that shows another one.
    pub fn timeframes<C: ChartCell>(&self, cells: &[C]) -> (Interval, Vec<usize>) {
        let shared = self.shared.or_else(|| cells.first().map(ChartCell::interval)).unwrap_or(crate::session::defaults::INTERVAL);
        let own = (0..cells.len()).filter(|k| self.own.contains(k) || cells[*k].interval() != shared).collect();
        (shared, own)
    }

    /// Keeps the timeframes and answers the charts whose timeframe changed.
    fn keep<C: ChartCell>(&mut self, cells: &mut [C], shared: Interval, own: Vec<usize>, want: impl Fn(usize) -> Option<Interval>) -> Vec<usize> {
        self.shared = Some(shared);
        let mut load = vec![];
        for (k, c) in cells.iter_mut().enumerate() {
            let i = want(k).or_else(|| (!own.contains(&k)).then_some(shared));
            if let Some(i) = i.filter(|i| *i != c.interval()) {
                c.set_interval(i);
                load.push(k);
            }
        }
        self.own = own;
        load
    }

    /// Chart `k` on a timeframe of its own (None, or the shared one: back to following).
    fn set_interval<C: ChartCell>(&mut self, cells: &mut [C], k: usize, i: Option<Interval>) -> Vec<usize> {
        let (shared, mut own) = self.timeframes(cells);
        own.retain(|o| *o != k);
        if i.is_some_and(|i| i != shared) {
            own.push(k);
            own.sort_unstable();
        }
        self.keep(cells, shared, own, |c| if c == k { i } else { None })
    }

    /// The active chart's symbol or timeframe changed: the charts that follow it change too. One chart, or "same
    /// timeframe", makes its timeframe the shared one; else it has its own unless it matches.
    fn follow<C: ChartCell>(&mut self, cells: &mut [C], a: usize) -> Vec<usize> {
        let (symbol, i) = (cells[a].symbol(), cells[a].interval());
        let mut load = if cells.len() <= 1 || self.sync.interval { self.keep(cells, i, vec![], |_| None) } else { self.set_interval(cells, a, Some(i)) };
        for (k, c) in cells.iter_mut().enumerate() {
            if self.sync.symbol && k != a && c.symbol() != symbol {
                c.set_symbol(&symbol);
                if !load.contains(&k) {
                    load.push(k);
                }
            }
        }
        load
    }

    /// Another number or arrangement of charts: new ones copy the active chart on the shared timeframe; with fewer,
    /// the active chart stays, as the last one when its place goes.
    fn set_preset<C: ChartCell>(&mut self, cells: &mut Vec<C>, p: GridPreset) -> Vec<usize> {
        let n = p.count();
        let (mut shared, mut own) = self.timeframes(cells);
        if self.shared.is_none() && !self.own.contains(&self.active) {
            shared = cells[self.active].interval();
            own = (0..cells.len()).filter(|k| cells[*k].interval() != shared).collect();
        }
        self.shared = Some(shared);
        if self.active >= n {
            cells.swap(self.active, n - 1);
            self.ids.swap(self.active, n - 1);
            own = own.into_iter().map(|k| if k == self.active { n - 1 } else if k == n - 1 { self.active } else { k }).collect();
            own.sort_unstable();
            self.active = n - 1;
        }
        own.retain(|k| *k < n);
        self.own = own;
        let old = cells.len();
        cells.truncate(n);
        self.ids.truncate(n);
        while cells.len() < n {
            let mut c = cells[self.active].copy();
            c.set_interval(shared);
            cells.push(c);
            self.ids.push(crate::watchlist::new_id());
        }
        if n == 1 {
            // One chart: its timeframe is the shared one.
            self.shared = Some(cells[0].interval());
            self.own.clear();
        }
        self.shares = GridShares::even(&p);
        self.preset = p;
        (old.min(n)..n).collect()
    }

    /// A snapshot put back. `keep_symbols`: charts that are there already keep their symbol and compares.
    fn restore<C: ChartCell>(&mut self, cells: &mut Vec<C>, g: &Value, keep_symbols: bool) -> Vec<usize> {
        let Some(p) = GridPreset::from_json(&g["preset"]) else { return vec![] };
        let (n, had, watchlist) = (p.count(), cells.len(), self.show_watchlist);
        self.set_preset(cells, p);
        for (k, l) in g["cells"].as_array().into_iter().flatten().enumerate().take(n) {
            let mut l = l.clone();
            if keep_symbols && k < had {
                crate::layouts::without_symbols(&mut l);
            }
            cells[k].restore(&l);
        }
        let ids = std::mem::take(&mut self.ids);
        *self = Window::from_json(g);
        if !g["cellIDs"].is_array() {
            self.ids = ids;
        }
        if g["showWatchlist"].is_null() {
            self.show_watchlist = watchlist;
        }
        (0..n).collect()
    }

    /// A layout applied: its grid, or back to one chart, then the active chart's setup. Extended hours go to every chart.
    fn apply_layout<C: ChartCell>(&mut self, cells: &mut Vec<C>, l: &Value) -> Done {
        *BEFORE_LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.snapshot(cells));
        let was = (cells[self.active].symbol(), cells[self.active].interval());
        let mut load = if l["grid"].is_object() {
            let mut g = l["grid"].clone();
            g.as_object_mut().map(|g| g.remove("cellIDs"));
            self.restore(cells, &g, l["symbol"].is_null())
        } else {
            self.set_preset(cells, GridPreset::single())
        };
        let a = self.active;
        cells[a].restore(l);
        if cells.len() == 1 {
            self.shared = Some(cells[0].interval());
        }
        if let Some(on) = l["extendedHours"].as_bool() {
            cells.iter_mut().for_each(|c| c.set_extended_hours(on));
        }
        if !load.contains(&a) && (was != (cells[a].symbol(), cells[a].interval()) || cells[a].incomplete()) {
            load.push(a);
        }
        let list = |k: &str| l[k].as_array().filter(|a| !a.is_empty()).map(|a| json!(a)).unwrap_or(Value::Null);
        Done { load, prefs: Some(json!({"chart.hidden": list("hidden"), "chart.layers": list("layers"), "chart.eth": l["extendedHours"]})), ..Done::default() }
    }

    /// One item of the Layouts menu. "saveAs" and "rename" ask for a name unless one is given; "save" on the built-in
    /// Default is "saveAs".
    fn layout_action<C: ChartCell>(&mut self, cells: &mut Vec<C>, mut f: LayoutFile, id: &str, name: Option<&str>) -> Done {
        let cur = f.current_id();
        let built_in = cur == DEFAULT_LAYOUT_ID;
        let old = f.layout(&cur);
        let ask = |id: &str, title: &str, name: Value| Done { ask: Some(json!({"id": id, "title": w(title), "name": name, "placeholder": w("layoutName")})), ..Done::default() };
        let mut done = Done::default();
        let changed = match (id, name) {
            ("save", _) if !built_in => {
                let l = self.capture(cells, "", old["symbol"].is_string() || f.include_symbol);
                f.apply(&json!({"op": "save", "id": cur, "layout": l}))
            }
            ("save" | "saveAs", Some(n)) => {
                let l = self.capture(cells, n.trim(), f.include_symbol);
                f.apply(&json!({"op": "saveAs", "layout": l}))
            }
            ("save" | "saveAs", None) => return ask("saveAs", "saveLayoutAs", f.menu()["copyName"].clone()),
            ("rename", Some(n)) => f.apply(&json!({"op": "rename", "id": cur, "name": n})),
            ("rename", None) => return ask("rename", "renameLayout", old["name"].clone()),
            ("delete", _) => f.apply(&json!({"op": "delete", "id": cur})),
            ("includeSymbol", _) => f.apply(&json!({"op": "includeSymbol", "on": !f.include_symbol})),
            ("revert", _) => {
                done = self.apply_layout(cells, &old);
                false
            }
            _ => match id.strip_prefix("layout:") {
                Some(l) if l == DEFAULT_LAYOUT_ID || f.get(l).is_some() => {
                    done = self.apply_layout(cells, &f.layout(l));
                    f.apply(&json!({"op": "select", "id": l}))
                }
                _ => false,
            },
        };
        if changed {
            done.file = Some(f);
        }
        done
    }

    /// One edit. Charts are 0-based; an error is for the agent (or a person's typo).
    /// - `preset` {"preset"}, `activate` {"cell"}, `watchlist` {"shown"};
    /// - `sync` {"sync": the switches that change}, `follow` (the active chart's symbol or timeframe just changed);
    /// - `symbol` {"cell"?, "symbol"}, `interval` {"cell", "interval"?: null follows the shared one} for a timeframe of the
    ///   chart's own, or {"interval"} alone for the active chart as picked in its toolbar, `shared` {"interval"},
    ///   `clear` (every chart back on the shared timeframe), `reset` (one chart, the shipped sync);
    /// - `restore` {"snapshot"}, `start` {"snapshot"} (the window saved last time: one chart takes only its symbol and
    ///   timeframe, its setup is saved apart), `demo` {"grid": "2x2", "sizes"?, "symbols"?} (a debug hook: chart k shows symbol k);
    /// - `layout` {"layout"} applies one, `layoutAction` {"file": layouts.json, "id": the menu item's, "name"?};
    /// - `menu` {"id", "file", "name"?}: the phones' chart menu's grid, sync and layout items; an error for any other;
    /// - `command` {"name", "args"}: AI control's window commands (`COMMANDS`), checked and run as one of the above.
    pub fn run<C: ChartCell>(&mut self, cells: &mut Vec<C>, op: &Value) -> Result<Done, String> {
        let n = cells.len();
        // (Without one: the active chart.)
        let active = self.active;
        let cell = || if op["cell"].is_null() { Some(active) } else { op["cell"].as_u64().map(|k| k as usize) }.filter(|k| *k < n).ok_or_else(|| counted("noChartN", op["cell"].as_i64().unwrap_or(-1) + 1, n));
        let interval = || op["interval"].as_str().and_then(Interval::typed).ok_or_else(|| "Unknown timeframe".to_string());
        Ok(Done::load(match op["op"].as_str().unwrap_or("") {
            "preset" => {
                let p = GridPreset::from_json(&op["preset"]).ok_or_else(|| format!("Up to {MAX_CELLS} charts"))?;
                self.set_preset(cells, p)
            }
            "activate" => {
                self.active = cell()?;
                vec![]
            }
            "watchlist" => {
                self.show_watchlist = op["shown"].as_bool().unwrap_or(true);
                vec![]
            }
            "sync" => {
                let mut v = self.sync.to_json();
                for (k, on) in op["sync"].as_object().into_iter().flatten().filter(|(_, on)| on.is_boolean()) {
                    v[k] = on.clone();
                }
                self.sync = GridSync::from_json(&v);
                self.follow(cells, self.active)
            }
            "follow" => {
                // The chart that changed: the active one unless another is named.
                let a = op["cell"].as_u64().map(|i| i as usize).filter(|i| *i < cells.len()).unwrap_or(self.active);
                self.follow(cells, a)
            }
            "symbol" => {
                let k = cell()?;
                let s = op["symbol"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("symbol is required")?;
                cells[k].set_symbol(s);
                let mut load = if k == self.active { self.follow(cells, self.active) } else { vec![] };
                if !load.contains(&k) {
                    load.push(k);
                }
                load
            }
            "interval" => {
                let i = if op["interval"].is_null() { None } else { Some(interval()?) };
                match i.filter(|_| op["cell"].is_null()) {
                    // Picked for the chart in use.
                    Some(i) => {
                        let (a, new) = (self.active, cells[self.active].interval() != i);
                        cells[a].set_interval(i);
                        let mut load = self.follow(cells, a);
                        if new && !load.contains(&a) {
                            load.push(a);
                        }
                        load
                    }
                    None => self.set_interval(cells, cell()?, i),
                }
            }
            "shared" => {
                let i = interval()?;
                let (_, own) = self.timeframes(cells);
                self.keep(cells, i, own, |_| None)
            }
            "clear" => {
                let (shared, _) = self.timeframes(cells);
                self.keep(cells, shared, vec![], |_| None)
            }
            // Settings' reset ("defaults") shows the watchlist again too.
            "reset" | "defaults" => {
                if op["op"] == "defaults" {
                    self.show_watchlist = true;
                }
                self.sync = GridSync::default();
                self.set_preset(cells, GridPreset::single())
            }
            "restore" => self.restore(cells, &op["snapshot"], false),
            "start" => {
                let g = &op["snapshot"];
                if g["cells"].as_array().is_some_and(|c| c.len() > 1) {
                    self.restore(cells, g, false)
                } else {
                    let c = &g["cells"][0];
                    if let Some(s) = c["symbol"].as_str().filter(|s| !s.is_empty()) {
                        cells[0].set_symbol(s);
                    }
                    if let Some(i) = c["interval"].as_str().and_then(Interval::from_name) {
                        cells[0].set_interval(i);
                    }
                    *self = Window::from_json(g);
                    vec![0]
                }
            }
            "demo" => {
                let p = op["name"].as_str().and_then(GridPreset::parse).filter(|p| p.count() <= MAX_CELLS).ok_or_else(|| format!("Up to {MAX_CELLS} charts"))?;
                let mut load = self.set_preset(cells, p);
                if let Some(s) = op["sizes"].as_str().and_then(|t| GridShares::parse(&self.preset, t)) {
                    self.shares = s;
                }
                for (k, s) in op["symbols"].as_array().into_iter().flatten().enumerate().take(cells.len()).skip(1) {
                    cells[k].set_symbol(s.as_str().unwrap_or(""));
                    if !load.contains(&k) {
                        load.push(k);
                    }
                }
                load
            }
            "layout" => return Ok(self.apply_layout(cells, &op["layout"])),
            "layoutAction" => {
                let f = LayoutFile::parse(op["file"].as_str().unwrap_or(""));
                return Ok(self.layout_action(cells, f, op["id"].as_str().unwrap_or(""), op["name"].as_str().filter(|n| !n.trim().is_empty())));
            }
            "menu" => {
                let id = op["id"].as_str().unwrap_or("");
                let (head, arg) = id.split_once(':').unwrap_or((id, ""));
                let op = match head {
                    "grid" => json!({"op": "preset", "preset": {"groups": arg.split(',').filter_map(|n| n.parse::<usize>().ok()).collect::<Vec<_>>(), "columns": false}}),
                    "sync" => json!({"op": "sync", "sync": {arg: self.sync.to_json()[arg] != true}}),
                    "layout" | "save" | "saveAs" | "rename" | "revert" | "delete" | "includeSymbol" => json!({"op": "layoutAction", "id": id, "file": op["file"], "name": op["name"]}),
                    _ => return Err(format!("{id} is not the window's")),
                };
                return self.run(cells, &op);
            }
            "command" => {
                let op = command(op["name"].as_str().unwrap_or(""), &op["args"], n)?;
                return self.run(cells, &op);
            }
            other => return Err(format!("unknown window edit {other}")),
        }))
    }

    /// What an app shows of the window, by `op`: "snapshot", "info", "panel" {"timeframes"}, "marks", "layoutMenu" {"file"},
    /// "phoneMenu" {"file", "view"}, "capture" {"name", "includeSymbol"}; None: it is an edit. `number`: the window's, from 1.
    pub fn read<C: ChartCell>(&self, cells: &[C], v: &Value, number: i64) -> Option<Value> {
        let layouts = || LayoutFile::parse(v["file"].as_str().unwrap_or(""));
        Some(match v["op"].as_str().unwrap_or("") {
            "snapshot" => self.snapshot(cells),
            "info" => self.info(cells, number),
            "panel" => self.panel(cells, &v["timeframes"]),
            "marks" => self.marks(cells),
            "layoutMenu" => self.layout_menu(cells, &layouts()),
            "phoneMenu" => self.phone_menu(cells, &layouts(), &v["view"]),
            "capture" => self.capture(cells, v["name"].as_str().unwrap_or(""), v["includeSymbol"].as_bool().unwrap_or(false)),
            _ => return None,
        })
    }

    /// `run` with everything as JSON, for the apps that keep the window as text: `{"grid": the window, "op", …}` →
    /// `{"grid", "load", "prefs"?, "file"?, "ask"?}` or `{"error"}`. Reads: "snapshot", "layoutMenu" {"file"}, "capture"
    /// {"name", "includeSymbol"}, "info" {"window"}, "panel" {"timeframes"}, "marks" and "phoneMenu" {"file", "view"} answer `{"result"}`; a "command" answers with the window's info too.
    pub fn call<C: ChartCell>(cells: &mut Vec<C>, v: &Value) -> Value {
        if cells.is_empty() {
            return json!({"error": counted("noChartN", 1, 0)});
        }
        let mut win = Window::from_json(&v["grid"]);
        // The charts there are decide: a window saved with another number of them is shown in one row.
        if win.preset.count() != cells.len() {
            win.preset = GridPreset::new(&[cells.len()], false);
            win.shares = GridShares::even(&win.preset);
            win.ids = (0..cells.len()).map(|k| v["grid"]["cellIDs"][k].as_str().map_or_else(|| k.to_string(), String::from)).collect();
            win.active = (v["grid"]["active"].as_u64().unwrap_or(0) as usize).min(cells.len() - 1);
        }
        let number = v["window"].as_i64().unwrap_or(1);
        if let Some(r) = win.read(cells, v, number) {
            return json!({"result": r});
        }
        match win.run(cells, v) {
            Ok(d) => {
                let mut r = json!({"grid": win.to_json(), "load": d.load});
                for (k, x) in [("prefs", d.prefs), ("file", d.file.map(|f| json!(f.text()))), ("ask", d.ask)] {
                    if let Some(x) = x {
                        r[k] = x;
                    }
                }
                if v["op"] == "command" {
                    r["result"] = win.info(cells, number);
                }
                r
            }
            Err(e) => json!({"error": e}),
        }
    }
}

/// The most rows or columns the grid panel offers.
const CUSTOM_SIDE: usize = 8;

/// AI control's commands on a window's charts, answered with `Window::info`.
pub const COMMANDS: [&str; 8] = ["set_grid", "select_chart", "set_chart_sync", "set_pane_symbol", "set_pane_interval", "clear_pane_interval", "set_shared_timeframe", "show_watchlist"];

/// The edit (`Window::run`) an AI-control command asks for, in a window of `n` charts.
pub fn command(name: &str, a: &Value, n: usize) -> Result<Value, String> {
    // A number the agent wrote as text counts too.
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()));
    let on = |k: &str| a[k].as_bool().or_else(|| a[k].as_str().and_then(|s| s.parse().ok()));
    let cell = || -> Result<usize, String> {
        let k = num(&a["chart"]).ok_or("Give chart (a number from 1)")? as i64;
        if k < 1 || k as usize > n { Err(counted("noChartN", k, n)) } else { Ok(k as usize - 1) }
    };
    Ok(match name {
        "set_grid" => {
            let p = match a["groups"].as_array().filter(|g| !g.is_empty()) {
                Some(g) => GridPreset::new(&g.iter().map(|x| num(x).unwrap_or(1.0).max(1.0) as usize).collect::<Vec<_>>(), on("columns").unwrap_or(false)),
                None => {
                    let side = |k: &str| num(&a[k]).unwrap_or(1.0).clamp(1.0, 1000.0) as usize;
                    GridPreset::custom(side("rows"), side("cols"))
                }
            };
            json!({"op": "preset", "preset": p.to_json()})
        }
        "select_chart" => json!({"op": "activate", "cell": cell()?}),
        "set_chart_sync" => json!({"op": "sync", "sync": {"symbol": on("symbol"), "interval": on("timeframe"), "crosshair": on("crosshair"), "time": on("time")}}),
        "set_pane_symbol" => json!({"op": "symbol", "cell": cell()?, "symbol": a["symbol"]}),
        "set_pane_interval" if a["timeframe"].is_null() => return Err("Unknown timeframe".into()),
        "set_pane_interval" => json!({"op": "interval", "cell": cell()?, "interval": a["timeframe"]}),
        "clear_pane_interval" if a["chart"].is_null() => json!({"op": "clear"}),
        "clear_pane_interval" => json!({"op": "interval", "cell": cell()?}),
        "set_shared_timeframe" => json!({"op": "shared", "interval": a["timeframe"]}),
        "show_watchlist" => json!({"op": "watchlist", "shown": on("shown")}),
        other => return Err(format!("Unknown command {other}")),
    })
}
