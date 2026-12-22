//! AI control for the desktop ports (Linux, Windows): the command registry the `chartizer-mcp` bridge serves as MCP
//! tools, and the execution of every command that only needs core state, so the shells don't each reimplement them.
//! The Mac app's equivalent is Control.swift (`AppCommands.all`); names, parameters and answers follow it.
//!
//! A request is `{"command","args","state"}`. `state` carries what the shell keeps as files and the chart's defaults
//! for calls made without a chart: `{"watchlists","layouts","portfolios"` (the files' text), `"demo"` (generated data,
//! no network), `"symbol","interval"}`. The answer is `{"ok":true,"result",…}` or `{"ok":false,"error"}`, plus
//! `"mutates"` (show the agent toast with Undo) and `"changes"`, what the shell applies after the core edited the chart
//! in place: `"chart"` (save chart.json, redraw, refresh the header), `"prefs"` (save prefs.json, apply the appearance,
//! give every chart the same prefs), `"reload"` (fetch bars: the symbol or timeframe changed, or compares are
//! missing), `"watchlists"` / `"layouts"` / `"portfolios"` (the new files' text), `"applyLayout"` (a layout the shell
//! applies through its own path, grid included), `"extras"` (load what volume profiles / net dollar volume need:
//! `chartizer_ffi::load_extras` or the `loadExtras` chart command), `"themes"` (themes.json's new text), `"sync"`
//! (`{"enabled"}` after set_sync_enabled, `{"reload":[files]}` after sync_now: re-read them), `"grid"` (`{"preset"}`,
//! `{"select": index}` or `{"sync"}`, applied through the shell's grid). `state` may also carry `"localDir"` (the
//! settings folder, for the sync tools) and `"grid": {"preset","sync"}` (the window's grid, for the grid tools).
//!
//! Kinds: `session` commands need the live chart and run on the UI thread; `data` commands only read the network (or
//! demo data) and the shells run them off the UI thread without a chart; `shell` commands (screenshot, open_panel) are
//! the shell's to run. Every mutating command snapshots the chart and the files first; `undo` restores the last
//! snapshot. Not reachable here, as on the Mac: keys, broker sign-ins and the AI-control switch itself.

use chartizer_core::chart::AXIS_WIDTH;
use chartizer_core::drawings::{ChartPoint, Drawing, DrawingTool};
use chartizer_core::indicators::StudyKind;
use chartizer_core::layouts::{LayoutFile, DEFAULT_LAYOUT_ID};
use chartizer_core::session::{self, Session};
use chartizer_core::theme::{self, ChartStyle, ChartType};
use chartizer_core::watchlist::{self, WatchlistFile};
use chartizer_core::Interval;
use serde_json::{json, Map, Value};
use std::sync::Mutex;

mod cells;
mod lists;
mod mac_data;
mod mac_layouts;
mod mac_themes;
mod mac_portfolios;
mod mac_settings;
mod mac_state;
mod more;
mod screens;
mod shared;
pub use more::{clear_history, event_card, pane_intervals, run_with_shell, shell_supports, single_window, unavailable, validate, ShellHost, SECTIONS, SHELL_SUPPORT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Needs the live chart (UI thread).
    Session,
    /// Network or demo reads; no chart needed.
    Data,
    /// The shell runs it (screenshot, panels).
    Shell,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Session => "session",
            Kind::Data => "data",
            Kind::Shell => "shell",
        }
    }
}

pub struct Param {
    pub name: &'static str,
    pub kind: &'static str,
    pub summary: String,
    pub required: bool,
    pub choices: Option<Vec<String>>,
    pub items: Option<&'static str>,
}

fn req(name: &'static str, kind: &'static str, summary: &str) -> Param {
    Param { name, kind, summary: summary.into(), required: true, choices: None, items: None }
}

fn opt(name: &'static str, kind: &'static str, summary: &str) -> Param {
    Param { name, kind, summary: summary.into(), required: false, choices: None, items: None }
}

impl Param {
    fn choices<S: ToString>(mut self, c: impl IntoIterator<Item = S>) -> Param {
        self.choices = Some(c.into_iter().map(|s| s.to_string()).collect());
        self
    }
    fn items(mut self, k: &'static str) -> Param {
        self.items = Some(k);
        self
    }
}

pub struct Command {
    pub name: &'static str,
    pub summary: String,
    pub params: Vec<Param>,
    /// Changes app state (the agent toast with Undo, and an undo snapshot first).
    pub mutates: bool,
    pub kind: Kind,
}

impl Command {
    /// JSON Schema of the parameters (MCP inputSchema).
    pub fn schema(&self) -> Value {
        let mut props = Map::new();
        for p in &self.params {
            let mut s = json!({"type": p.kind, "description": p.summary});
            if let Some(c) = &p.choices {
                s["enum"] = json!(c);
            }
            if let Some(i) = p.items {
                s["items"] = json!({"type": i});
            }
            props.insert(p.name.into(), s);
        }
        json!({"type": "object", "properties": props, "required": self.params.iter().filter(|p| p.required).map(|p| p.name).collect::<Vec<_>>()})
    }
}

fn cmd(name: &'static str, kind: Kind, mutates: bool, summary: &str, params: Vec<Param>) -> Command {
    Command { name, summary: summary.into(), params, mutates, kind }
}

pub(super) fn color_keys_doc() -> String {
    let keys: Vec<&str> = theme::COLOR_KEYS.iter().map(|k| k.0).collect();
    format!("Color keys: {}, ma1…ma8, series1…series15. Values are hex (#RRGGBB).", keys.join(", "))
}

/// The `vp` / `period` / `nv` part of an indicator update from an agent's parameters (None when it set none).
fn profile_nv_update(kind: StudyKind, a: &Args) -> Value {
    let mut upd = json!({});
    if matches!(kind, StudyKind::VpFixed | StudyKind::VpVisible) {
        let mut vp = Map::new();
        if let Some(p) = a.str("placement") {
            vp.insert("left".into(), json!(p == "left"));
        }
        for (k, key) in [("split_up_down", "split"), ("poc", "poc"), ("value_area_lines", "valueArea"), ("extend_poc", "extendPOC"), ("labels", "labels"), ("extend_value_area", "extendVA"), ("prior_levels", "priorLevels"), ("open_lines", "openLines"), ("stats", "stats")] {
            if let Some(b) = a.bool(k) {
                vp.insert(key.into(), json!(b));
            }
        }
        if let Some(b) = a.bool("outline") {
            vp.insert("outline".into(), json!(b));
            vp.insert("style".into(), Value::Null);
        }
        if let Some(st) = a.str("style").filter(|s| ["filled", "outline", "both"].contains(&s.as_str())) {
            vp.insert("outline".into(), json!(st != "filled"));
            vp.insert("style".into(), json!(st));
        }
        if let Some(w) = a.f64("outline_width") {
            vp.insert("outlineWidth".into(), json!(w.clamp(0.5, 4.0)));
        }
        if !vp.is_empty() {
            upd["vp"] = Value::Object(vp);
        }
        if kind == StudyKind::VpFixed {
            if let Some(p) = a.str("period") {
                upd["period"] = if p == "auto" { Value::Null } else { json!(parse_interval(&p).map(|i| i.name()).unwrap_or("")) };
            }
        }
    }
    if kind == StudyKind::NetVolume {
        let nv = nv_options_patch(a);
        if !nv.is_empty() {
            upd["nv"] = Value::Object(nv);
        }
    }
    upd
}

fn nv_options_patch(a: &Args) -> Map<String, Value> {
    let mut nv = Map::new();
    if let Some(m) = a.str("mode").filter(|m| ["net", "gross", "holdings"].contains(&m.as_str())) {
        nv.insert("mode".into(), json!(m));
    }
    for (k, key) in [("all_venues", "allVenues"), ("perps", "perps"), ("filter_outliers", "dropOutliers")] {
        if let Some(b) = a.bool(k) {
            nv.insert(key.into(), json!(b));
        }
    }
    if let Some(x) = a.0["exclude_venues"].as_array() {
        nv.insert("excluded".into(), json!(x.iter().filter_map(|v| v.as_str().map(str::to_uppercase)).collect::<Vec<_>>()));
    }
    nv
}

/// Every command the desktop ports serve.
pub fn registry() -> Vec<Command> {
    use Kind::*;
    let types: Vec<&str> = ChartType::ALL.iter().map(|t| t.name()).collect();
    let sym = || opt("symbol", "string", "Defaults to the chart's symbol");
    let mut c = vec![
        // State and data
        cmd("search", Data, false, "Search symbols (stocks, ETFs, futures, crypto on each exchange, indices, FX, crypto market caps).", vec![req("query", "string", "Ticker or name, e.g. 'nvda', '2330', 'crude'")]),
        cmd("get_quotes", Data, false, "Latest price and change for symbols.", vec![req("symbols", "array", "Symbols").items("string")]),
        cmd("get_bars", Data, false, "OHLCV bars, newest last, as parallel arrays (t = unix seconds).", vec![sym(), opt("timeframe", "string", "e.g. 1m 5m 15m 1h 4h D W M; defaults to the chart's"), opt("count", "integer", "How many recent bars (default 200, max 5000)")]),
        cmd("get_events", Data, false, "Earnings and dividend events for a stock (dates, EPS actual vs estimate, dividend amounts).", vec![sym()]),
        cmd("get_financials", Data, false, "Company financials: valuation, earnings (EPS/revenue actual and estimates by quarter and year), dividends, income statement.", vec![sym()]),
        cmd("get_futures_curve", Data, false, "Futures curve: every listed contract's price, with the curve 1 week, 1/3 months and 1 year ago.", vec![opt("symbol", "string", "e.g. CL1!, USOIL, GC1!, ES1!; defaults to the chart's symbol")]),
        cmd("list_indicator_types", Session, false, "Every indicator in the library with its parameters and defaults.", vec![]),
        // Chart
        cmd("set_symbol", Session, true, "Open a symbol or formula on the chart (e.g. AAPL, COINBASE:BTCUSD, CRYPTOCAP:BTC.D, 'NVDA/AMD').", vec![req("symbol", "string", "Symbol or formula")]),
        cmd("set_timeframe", Session, true, "Chart timeframe.", vec![req("timeframe", "string", "A built-in timeframe (1m, 2m, 3m, 5m, 10m, 15m, 30m, 45m, 1h, 2h, 3h, 4h, 6h, 8h, 12h, D, 2D, 3D, W, 2W, M, 3M, 6M, 12M) or a custom one: a whole number of m, h, D, W or M, e.g. 7m, 90m, 5h, 4D, 3W, 2M")]),
        cmd("set_chart_type", Session, true, "Chart type (candles, Heikin-Ashi, line, area…).", vec![req("type", "string", "Chart type").choices(types)]),
        cmd("set_chart_style", Session, true, "Candle/line colors and sizes. Pass only the fields to change; 'reset': true restores defaults.", vec![opt("style", "object", "Fields of chart_style from get_state, e.g. {\"upBody\":\"#26A69A\",\"thickness\":0.6}"), opt("reset", "boolean", "Back to the default style (keeps the chart type)")]),
        // Indicators
        cmd("remove_indicator", Session, true, "Remove an indicator (by id or name). 'all': true removes every indicator.", vec![opt("id", "string", "Indicator id or name"), opt("all", "boolean", "Remove all")]),
        // Watchlists
        cmd("select_watchlist", Session, true, "Show a watchlist.", vec![req("list", "string", "Watchlist name")]),
        cmd("rename_watchlist", Session, true, "Rename a watchlist.", vec![req("list", "string", "Current name"), req("new_name", "string", "New name")]),
        cmd("delete_watchlist", Session, true, "Delete a watchlist (not the last one).", vec![req("list", "string", "Name")]),
        // Portfolios
        cmd("delete_portfolio", Session, true, "Delete a portfolio.", vec![req("name", "string", "Portfolio name or symbol")]),
        // Scale, visibility, timeframes, names
        cmd("set_visibility", Session, true, "Show or hide a series: 'volume', 'ma' (all moving averages), 'ma:<id>', 'st:<indicator id>', 'cmp:<symbol>'.", vec![req("key", "string", "Series key"), req("visible", "boolean", "Show (true) or hide (false)")]),
        cmd("get_timeframes", Session, false, "Timeframes in the picker by group (built in and added, with which groups are folded), the starred ones (shown as chips beside it) and the current one.", vec![]),
        cmd("add_timeframe", Session, true, "Add a timeframe of your own to the picker: a whole number of minutes, hours, days, weeks or months (7m, 90m, 5h, 4D, 3W, 2M). set_timeframe then takes it like any other. Its bars are built from the same data as the built-in ones; nothing shorter than a minute.", vec![req("timeframe", "string", "e.g. 7m, 90m, 5h, 4D, 3W, 2M")]),
        cmd("remove_timeframe", Session, true, "Remove a timeframe you added from the picker (and its star).", vec![req("timeframe", "string", "An added timeframe, e.g. 90m")]),
        cmd("fold_timeframe_group", Session, true, "Fold or unfold a group in the timeframe picker.", vec![req("group", "string", "Minutes, Hours, Days, Weeks or Months"), opt("folded", "boolean", "Leave out to toggle")]),
        cmd("list_contracts", Data, false, "The contracts a future can be switched to: the front month (GC1!), the next (GC2!) and the third, then the dated contracts with their months (GCG27, Feb 2027), and which one the symbol is. Takes continuous and dated symbols and a commodity's name (USOIL, SILVER). Chart one with set_symbol; change a watchlist row with watchlist_set_contract.", vec![opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("describe_symbol", Data, false, "What a symbol is: name, exchange, kind and, for futures, the contract month (ZC1! front month, ZC2! 2nd month, ZCZ6 Dec 2026).", vec![req("symbol", "string", "Symbol")]),
        // Custom themes
        cmd("delete_theme", Session, true, "Delete a custom theme; charts using it go back to Paper.", vec![req("theme", "string", "Custom theme id or name")]),
        cmd("export_theme", Session, false, "A custom theme as JSON text, the same as the editor's Export… file (import_theme reads it back).", vec![req("theme", "string", "Custom theme id or name")]),
        cmd("import_theme", Session, true, "Add a theme from exported JSON ({name, light: {key: hex}, dark: {key: hex}}); missing colors come from Paper. Picks it.", vec![req("json", "string", "The theme's JSON text")]),
    ];
    c.extend(shared::registry_shared());
    c.extend(more::registry_more());
    c.sort_by_key(|x| x.name);
    c
}

/// The tools as MCP lists them: `[{"name","description","inputSchema","mutates"}]` (the bridge turns `mutates` into the
/// readOnlyHint annotation).
pub fn tools() -> Value {
    Value::Array(registry().iter().map(|c| json!({"name": c.name, "description": c.summary, "inputSchema": c.schema(), "mutates": c.mutates})).collect())
}

/// `{"known","kind","mutates"}` for a command name (shells route by kind).
pub fn info(name: &str) -> Value {
    match registry().into_iter().find(|c| c.name == name) {
        Some(c) => json!({"known": true, "kind": c.kind.name(), "mutates": c.mutates}),
        None => json!({"known": name == "list", "kind": if name == "list" { "data" } else { "" }, "mutates": false}),
    }
}

/// Where the Linux app listens and the bridge connects (Unix): `$CHARTIZER_SOCKET`, else
/// `$XDG_RUNTIME_DIR/chartizer/control.sock`, else `<config dir>/chartizer/control.sock`. On Windows the app serves the
/// named pipe `\\.\pipe\chartizer-control-<user name>` instead.
pub fn socket_path() -> std::path::PathBuf {
    use std::path::PathBuf;
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(p) = env("CHARTIZER_SOCKET") {
        return p;
    }
    let base = env("XDG_RUNTIME_DIR").or_else(|| env("XDG_CONFIG_HOME")).or_else(|| env("HOME").map(|h| h.join(".config"))).unwrap_or_else(std::env::temp_dir);
    base.join("chartizer").join("control.sock")
}

// MARK: - Undo

static UNDO: Mutex<Vec<more::Snap>> = Mutex::new(Vec::new());
const UNDO_DEPTH: usize = 50;

/// The chart's state an agent can change, as JSON (restored by `restore`).
pub fn snapshot(s: &Session) -> Value {
    let o = s.chart.options;
    json!({
        "symbol": s.symbol,
        "interval": s.interval.name(),
        "settings": s.settings_json(),
        "style": serde_json::to_value(&s.chart.style).unwrap_or(Value::Null),
        "options": {"log": o.log, "percent": o.percent, "inverted": o.inverted, "auto": o.auto_scale, "locked": s.locked, "fromCompare": s.percent_from_compare},
        "prefs": s.prefs.to_json(),
        "view": {"count": s.chart.visible_count, "offset": s.chart.right_offset},
        "range": s.chart.manual_range.map(|r| json!([r.0, r.1])),
        // Custom themes (themes.json), so theme edits undo too.
        "themes": if theme::custom_loaded() { json!(theme::custom().to_json()) } else { Value::Null },
    })
}

pub fn restore(s: &mut Session, v: &Value) {
    if let Some(t) = v["themes"].as_str() {
        if theme::custom().to_json() != t {
            theme::set_custom(theme::CustomThemes::parse(t));
        }
    }
    if let Some(sym) = v["symbol"].as_str() {
        s.symbol = sym.to_string();
    }
    if let Some(i) = v["interval"].as_str().and_then(Interval::from_name) {
        s.interval = i;
    }
    if v["prefs"].is_object() {
        s.apply_prefs(&v["prefs"]);
    }
    if v["style"].is_object() {
        s.chart.style = ChartStyle::from_value(&v["style"]);
    }
    let o = &v["options"];
    let opts = &mut s.chart.options;
    opts.log = o["log"].as_bool().unwrap_or(opts.log);
    opts.percent = o["percent"].as_bool().unwrap_or(opts.percent);
    opts.inverted = o["inverted"].as_bool().unwrap_or(opts.inverted);
    opts.auto_scale = o["auto"].as_bool().unwrap_or(opts.auto_scale);
    s.locked = o["locked"].as_bool().unwrap_or(s.locked);
    s.percent_from_compare = o["fromCompare"].as_bool().unwrap_or(s.percent_from_compare);
    if let (Some(c), Some(off)) = (v["view"]["count"].as_f64(), v["view"]["offset"].as_f64()) {
        s.chart.visible_count = c;
        s.chart.right_offset = off;
    }
    s.chart.manual_range = v["range"].as_array().and_then(|r| Some((r.first()?.as_f64()?, r.get(1)?.as_f64()?)));
    if v["settings"].is_object() {
        s.apply_settings(&v["settings"]);
    } else {
        s.recompute();
    }
}

fn files_of(state: &Value) -> Value {
    json!({
        "watchlists": state["watchlists"].as_str().unwrap_or(""),
        "layouts": state["layouts"].as_str().unwrap_or(""),
        "portfolios": state["portfolios"].as_str().unwrap_or(""),
    })
}

/// Forgets the agent's undo history (tests; a shell may call it when the person turns AI control off).
/// The options builder for a shell's Options window (more::options_builder).
pub fn options_builder(v: &Value) -> Value {
    more::options_builder(v)
}

pub fn clear_undo() {
    if let Ok(mut u) = UNDO.lock() {
        u.clear();
    }
}

pub fn undo_depth() -> usize {
    UNDO.lock().map(|u| u.len()).unwrap_or(0)
}

// MARK: - Running commands

struct Ctx<'a> {
    s: Option<&'a mut Session>,
    state: &'a Value,
    changes: Map<String, Value>,
    demo: bool,
}

type R = Result<Value, String>;

impl<'a> Ctx<'a> {
    fn s(&mut self) -> Result<&mut Session, String> {
        self.s.as_deref_mut().ok_or_else(|| "No chart".to_string())
    }
    fn chart_changed(&mut self) {
        self.changes.insert("chart".into(), json!(true));
    }
    fn prefs_changed(&mut self) {
        self.changes.insert("prefs".into(), json!(true));
    }
    fn reload(&mut self) {
        self.changes.insert("reload".into(), json!(true));
    }
    /// The chart's studies need data beside the bars (volume profiles, net dollar volume): the shell loads it.
    fn extras(&mut self) {
        self.changes.insert("extras".into(), json!(true));
    }
    fn symbol(&self, a: &Args) -> String {
        a.str("symbol")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| self.s.as_ref().map(|s| s.symbol.clone()))
            .or_else(|| self.state["symbol"].as_str().map(str::to_string))
            .unwrap_or_else(|| session::defaults::SYMBOL.into())
    }
    fn interval(&self) -> Interval {
        self.s
            .as_ref()
            .map(|s| s.interval)
            .or_else(|| self.state["interval"].as_str().and_then(parse_interval))
            .unwrap_or(session::defaults::INTERVAL)
    }
    fn lists(&self) -> WatchlistFile {
        // Changes made earlier in the same command win over the state passed in.
        let text = self.changes.get("watchlists").and_then(Value::as_str).or_else(|| self.state["watchlists"].as_str()).unwrap_or("");
        WatchlistFile::parse(text).unwrap_or_else(|| {
            let id = watchlist::new_id();
            WatchlistFile { version: 1, watchlists: watchlist::defaults(id.clone()), selected_list_id: Some(id) }
        })
    }
    fn layouts(&self) -> LayoutFile {
        LayoutFile::parse(self.changes.get("layouts").and_then(Value::as_str).or_else(|| self.state["layouts"].as_str()).unwrap_or(""))
    }
    fn portfolios_text(&self) -> String {
        self.changes.get("portfolios").and_then(Value::as_str).or_else(|| self.state["portfolios"].as_str()).unwrap_or("").to_string()
    }
}

struct Args<'a>(&'a Value);

impl Args<'_> {
    fn str(&self, k: &str) -> Option<String> {
        match &self.0[k] {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
    fn need(&self, k: &str) -> Result<String, String> {
        self.str(k).filter(|s| !s.trim().is_empty()).ok_or_else(|| format!("Missing parameter {k}"))
    }
    fn f64(&self, k: &str) -> Option<f64> {
        match &self.0[k] {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    fn bool(&self, k: &str) -> Option<bool> {
        match &self.0[k] {
            Value::Bool(b) => Some(*b),
            Value::Number(n) => n.as_f64().map(|x| x != 0.0),
            Value::String(s) => match s.as_str() {
                "true" | "1" | "yes" => Some(true),
                "false" | "0" | "no" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Timeframe from what an agent is likely to write: "5m", "1h", "D", "1D", "daily", "W", "1W", "M" (month).
pub fn parse_interval(s: &str) -> Option<Interval> {
    let t = s.trim();
    if let Some(i) = Interval::from_name(t) {
        return Some(i);
    }
    let l = t.to_lowercase();
    let alias = match l.as_str() {
        "1d" | "d1" | "daily" | "day" | "d" => Some("D"),
        "1w" | "weekly" | "week" | "w" => Some("W"),
        "1mo" | "monthly" | "month" | "1month" => Some("M"),
        "60m" | "60" => Some("1h"),
        "240m" => Some("4h"),
        "1min" => Some("1m"),
        "5min" => Some("5m"),
        "15min" => Some("15m"),
        _ => None,
    };
    if let Some(i) = alias.and_then(Interval::from_name).or_else(|| Interval::ALL.iter().copied().find(|i| i.name().to_lowercase() == l)) {
        return Some(i);
    }
    // A custom timeframe in the other case: "5H", "4d", "3w" ("m" and "M" stay as typed: minutes and months).
    let (digits, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
    let unit = match unit {
        "H" => "h",
        "d" => "D",
        "w" => "W",
        _ => return None,
    };
    Interval::from_name(&format!("{digits}{unit}"))
}

fn study_kind(s: &str) -> Option<StudyKind> {
    let l = s.trim().to_lowercase();
    StudyKind::ALL
        .iter()
        .copied()
        .find(|k| k.name().to_lowercase() == l || k.short().to_lowercase() == l)
        .or_else(|| StudyKind::ALL.iter().copied().find(|k| k.name().to_lowercase().contains(&l)))
}

fn parse_time(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(if n > 1e11 { n / 1000.0 } else { n });
    }
    let s = v.as_str()?.trim();
    if let Ok(n) = s.parse::<f64>() {
        return Some(if n > 1e11 { n / 1000.0 } else { n });
    }
    // YYYY-MM-DD[THH:MM[:SS]][Z], taken as UTC.
    let (date, time) = s.split_once(['T', ' ']).unwrap_or((s, ""));
    let day = chartizer_core::financials::parse_ymd(date)?;
    let time = time.trim_end_matches('Z');
    let time = time.split(['+']).next().unwrap_or("");
    let mut secs = 0.0;
    for (k, part) in time.split(':').filter(|p| !p.is_empty()).enumerate().take(3) {
        secs += part.parse::<f64>().ok()? * [3600.0, 60.0, 1.0][k];
    }
    Some(day + secs)
}

fn iso(t: f64) -> String {
    let d = (t / 86_400.0).floor() as i64;
    let rem = (t - d as f64 * 86_400.0).max(0.0) as i64;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The chart's time zone: the setting, the zone it means now (and its offset, title and abbreviation), the symbol's
/// exchange zone, the zones picked lately, whether the device's times show in a second row, and the device's zone.
/// `p`: the settings; `zone`, `exchange`: the zone the setting means and the symbol's exchange zone as the shell resolves
/// them (the Mac's index feed picks), when it says.
fn time_zone_info(s: &Session, p: &chartizer_core::prefs::Prefs, zone: Option<chrono_tz::Tz>, exchange: Option<chrono_tz::Tz>) -> Value {
    use chartizer_core::timezones as tz;
    let t = now();
    let (z, local) = (zone.unwrap_or(s.chart.tz), tz::local_zone());
    let ex = exchange.unwrap_or_else(|| tz::exchange_zone(&s.symbol));
    json!({
        "setting": p.time_zone, "zone": if z.name() == "UTC" { "GMT" } else { z.name() }, "offset": tz::offset(z, t),
        "title": tz::title_with(&p.time_zone, z.name(), tz::seconds_from_gmt(z, t) as i64),
        "exchange_zone": ex.name(), "recents": p.time_zone_recents, "show_local": p.show_local_time,
        "local_zone": local.name(), "local_abbreviation": tz::abbr(local, t), "zone_abbreviation": tz::abbr(z, t),
    })
}

/// A zone a shell puts in a request's state (`exchangeZone`, `zone`).
fn state_zone(state: &Value, key: &str) -> Option<chrono_tz::Tz> {
    state[key].as_str().and_then(|z| z.parse().ok())
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Runs one request (see the module docs). `s`: the live chart, or None for `data` commands run off the UI thread.
pub fn run(s: Option<&mut Session>, req: &Value) -> Value {
    let name = req["command"].as_str().unwrap_or("").to_string();
    let null = Value::Null;
    let args = if req["args"].is_object() { &req["args"] } else { &null };
    let state = &req["state"];
    if name == "list" {
        return json!({"ok": true, "result": tools()});
    }
    if name == "history" {
        return more::history(&Args(args));
    }
    if name == "snapshot" {
        // The chart as the session holds it (a shell's undo puts it back through the same path as a command's change).
        return json!({"ok": true, "result": s.map(|s| snapshot(s)).unwrap_or(Value::Null)});
    }
    if name == "restore" {
        // A snapshot put back: a shell's own undo step for a chart of its grid other than the active one.
        if let Some(s) = s {
            restore(s, &args["snapshot"]);
        }
        return json!({"ok": true, "result": Value::Null, "mutates": false, "changes": {}});
    }
    if name == "note_edit" {
        let mut ctx = Ctx { s, state, changes: Map::new(), demo: false };
        return more::note_edit(&mut ctx, args.get("before"));
    }
    if name == "edit_peek" {
        return json!({"ok": true, "result": more::edit_peek(args["redo"].as_bool() == Some(true))});
    }
    if name == "edit_snapshot" {
        let ctx = Ctx { s, state, changes: Map::new(), demo: false };
        return json!({"ok": true, "result": more::edit_snapshot(&ctx)});
    }
    let Some(c) = registry().into_iter().find(|c| c.name == name) else {
        return json!({"ok": false, "error": format!("Unknown command {name}")});
    };
    if req["check"].as_bool() == Some(true) {
        // Only the parameter check, for a command the shell runs itself with its own rules (the Mac's window,
        // panel and broker commands).
        return match more::unknown_args(&c, args).map(|_| args.clone()) {
            Ok(a) => json!({"ok": true, "args": a, "kind": c.kind.name(), "mutates": c.mutates}),
            Err(e) => json!({"ok": false, "error": e, "mutates": false, "changes": {}}),
        };
    }
    if c.kind == Kind::Shell {
        // The shell runs it (`run_with_shell`, or itself over the C ABI) with the arguments checked here.
        return match validate(&name, args) {
            Ok(a) => json!({"ok": false, "error": format!("{name} is run by the app"), "shell": true, "args": a}),
            Err(e) => json!({"ok": false, "error": e, "mutates": false, "changes": {}}),
        };
    }
    if let Err(e) = more::check_args(&c, args, &req["state"]) {
        return json!({"ok": false, "error": e, "mutates": false, "changes": {}});
    }
    if matches!(name.as_str(), "undo" | "undo_edit" | "redo_edit") && state["shellHistory"].as_bool() == Some(true) {
        // The shell's own history (the Mac's Store): the core keeps its snapshots and hands back the one to restore.
        let mut ctx = Ctx { s, state, changes: Map::new(), demo: false };
        let mut out = match more::shell_step(&mut ctx, &name) {
            Ok(v) => json!({"ok": true, "result": v}),
            Err(e) => json!({"ok": false, "error": e}),
        };
        out["mutates"] = json!(false);
        out["changes"] = Value::Object(ctx.changes);
        return out;
    }
    if c.kind == Kind::Session && s.is_none() && !lists::handles(&name) && !screens::handles(&name) && !mac_layouts::handles(&name, state) && !mac_themes::handles(&name, state) && !mac_portfolios::handles(&name, state) && !mac_settings::handles(&name, state) && !mac_data::handles(&name, state) {
        return json!({"ok": false, "error": format!("{name} needs the chart")});
    }
    if let (Kind::Data, Some(p)) = (c.kind, state["prefsFile"].as_str()) {
        chartizer_data::crypto::load_feeds(p); // the feed picks as the shell holds them
    }
    let mut ctx = Ctx { s, state, changes: Map::new(), demo: state["demo"].as_bool().unwrap_or(false) };
    if name == "undo" {
        return undo(&mut ctx);
    }
    let before = if c.mutates { Some(more::snap_now(&ctx)) } else { None };
    let with_snapshot = state["withSnapshot"].as_bool() == Some(true);
    let snapshot_before = if with_snapshot { ctx.s().ok().map(|s| snapshot(s)) } else { None };
    let r = exec(&mut ctx, &name, &Args(args));
    let mut out = match r {
        Ok(v) => json!({"ok": true, "result": v}),
        Err(e) => json!({"ok": false, "error": e}),
    };
    if let Some(b) = before {
        let after = more::snap_now(&ctx);
        let changed = after.chart != b.chart
            || after.builder != b.builder
            || ["watchlists", "layouts", "portfolios", "strategies", "prefsFile"].iter().any(|k| ctx.changes.get(*k).is_some_and(|v| v != &b.files[*k]))
            || ctx.changes.contains_key("applyLayout");
        // A shell that keeps its own undo snapshots and edit history (the Mac's Store) says so.
        if changed && state["shellUndo"].as_bool() != Some(true) {
            more::push_edit(b.clone());
            if let Ok(mut u) = UNDO.lock() {
                u.push(b);
                let n = u.len();
                if n > UNDO_DEPTH {
                    u.drain(..n - UNDO_DEPTH);
                }
            }
        }
        out["mutates"] = json!(changed);
    } else {
        out["mutates"] = json!(false);
    }
    // The chart as the command left it, for a shell that takes it back into its own state (the Mac's Store).
    // (and before it, so the shell takes only what changed).
    if with_snapshot {
        if let Ok(s) = ctx.s() {
            out["snapshot"] = snapshot(s);
        }
        out["before"] = snapshot_before.unwrap_or(Value::Null);
    }
    out["changes"] = Value::Object(ctx.changes);
    out
}

fn undo(ctx: &mut Ctx) -> Value {
    let Some(snap) = UNDO.lock().ok().and_then(|mut u| u.pop()) else {
        return json!({"ok": false, "error": "Nothing to undo", "mutates": false, "changes": {}});
    };
    let ch = more::restore_snap(ctx, &snap);
    json!({"ok": true, "result": {"undone": true, "remaining": undo_depth()}, "mutates": false, "changes": ch})
}

/// VWAP's anchor, bands and band fill from an agent's parameters (Control.swift applyVWAPArgs).
fn apply_vwap_args(s: &mut Session, id: &str, a: &Args) -> Result<(), String> {
    let Some(rec) = s.studies.iter_mut().find(|x| x.id == id) else { return Ok(()) };
    if rec.study.kind != StudyKind::Vwap || (a.str("anchor").is_none() && a.0["bands"].is_null() && a.bool("band_fill").is_none()) {
        return Ok(());
    }
    let mut o = rec.study.vwap.clone().unwrap_or_default();
    if let Some(v) = a.str("anchor") {
        let names = [("session", "D"), ("day", "D"), ("week", "W"), ("month", "M"), ("quarter", "3M"), ("half", "6M"), ("year", "12M")];
        let raw = names.iter().find(|(n, _)| *n == v.to_lowercase()).map(|(_, r)| r.to_string()).unwrap_or(v.clone());
        if v == "auto" {
            o.anchor = None;
        } else if v == "visible" {
            o.anchor = Some("visible".into());
        } else if let Some(iv) = Interval::from_name(&raw).filter(|i| ["D", "W", "M", "3M", "6M", "12M"].contains(&i.name())) {
            o.anchor = Some(iv.name().into());
        } else if let Some(t) = parse_time(&json!(v)) {
            o.anchor = Some(format!("t:{}", t as i64));
        } else {
            return Err(format!("Unknown anchor {v}: use session, week, month, quarter, half, year, visible, auto or a date (2026-03-02 or 2026-03-02T14:30)"));
        }
    }
    if let Some(b) = a.0["bands"].as_array() {
        let on: Vec<i64> = b.iter().filter_map(Value::as_f64).map(|x| x as i64).collect();
        o.bands = [1, 2, 3].iter().map(|k| on.contains(k)).collect();
    }
    if let Some(v) = a.bool("band_fill") {
        o.fill = v;
    }
    rec.extra.insert("vw".into(), json!({"anchor": o.anchor, "bands": o.bands, "fill": o.fill}));
    rec.study.vwap = Some(o);
    s.recompute();
    Ok(())
}

/// The person's saved default for an indicator kind (prefs.json "indicator.defaults"), as a study record.
fn indicator_default(ctx: &Ctx, kind: StudyKind) -> Option<chartizer_core::records::StudyRecord> {
    let m = more::prefs_map(ctx);
    let t = m.get("indicator.defaults")?.get(kind.name())?.as_str()?.to_string();
    chartizer_core::records::StudyRecord::from_json(&serde_json::from_str(&t).ok()?)
}

/// Puts a saved default on a study, keeping its id and pane.
fn apply_default(s: &mut Session, id: &str, d: &chartizer_core::records::StudyRecord) {
    if let Some(rec) = s.studies.iter_mut().find(|x| x.id == id) {
        rec.study = d.study.clone();
        rec.extra = d.extra.clone();
    }
    s.recompute();
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    // create_portfolio from_basket: the sector's members, weighted by market cap, stand in for `holdings`.
    let with_basket;
    let a = match a.str("from_basket").filter(|_| name == "create_portfolio" && !a.0["holdings"].is_array()) {
        Some(b) => {
            let mut v = a.0.clone();
            v["holdings"] = chartizer_data::screener::basket_holdings(&b, ctx.demo)?["holdings"].take();
            with_basket = v;
            &Args(&with_basket)
        }
        None => a,
    };
    if let Some(r) = cells::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = lists::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = screens::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_layouts::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_data::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_themes::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_portfolios::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_settings::run(ctx, name, a) {
        return r;
    }
    if let Some(r) = mac_state::run(ctx, name, a) {
        return r;
    }
    match name {
        "get_state" => get_state(ctx),
        "search" | "get_quotes" | "get_bars" | "get_events" | "get_financials" | "get_estimates" | "get_futures_curve" => data(ctx, name, a),
        "get_option_expiries" | "get_option_chain" | "get_greeks" | "list_strategy_presets" => options(ctx, name, a),
        "list_indicator_types" => Ok(Value::Array(
            // The built-in ones first: the moving-average set (its averages are set with set_moving_averages) and volume.
            session::BUILTIN_STUDIES
                .iter()
                .map(|(_, short, name)| json!({"name": name, "short": short, "pane": "price", "params": []}))
                .chain(StudyKind::ALL.iter().map(|k| json!({"name": k.name(), "short": k.short(), "pane": if k.overlay() { "price" } else { "below" }, "params": k.params().iter().map(|(n, d)| json!({"name": n, "default": d})).collect::<Vec<_>>()})))
                .collect(),
        )),
        "list_chart_types" => Ok(json!({
            "chart_types": ChartType::ALL.iter().map(|t| t.name()).collect::<Vec<_>>(),
            "drawing_tools": DrawingTool::ALL.iter().map(|t| t.name()).collect::<Vec<_>>(),
            "timeframes": Interval::ALL.iter().map(|i| i.name()).collect::<Vec<_>>(),
        })),
        "set_symbol" => {
            let sym = a.need("symbol")?.trim().to_uppercase();
            let s = ctx.s()?;
            s.symbol = sym.clone();
            ctx.chart_changed();
            ctx.reload();
            Ok(json!("ok"))
        }
        "set_timeframe" => {
            let t = a.need("timeframe")?;
            let i = parse_interval(&t).ok_or_else(|| format!("Unknown timeframe {t}"))?;
            ctx.s()?.interval = i;
            ctx.chart_changed();
            ctx.reload();
            Ok(json!(i.name()))
        }
        "pan_chart" => {
            // By bars, kept within the history (viewport.rs, as a drag ends), or back to the latest bar; the shell's
            // chart view follows `changes.viewOffset` (`viewLatest`: its own latest-bar spot).
            let s = ctx.s()?;
            let (n, count, off) = (s.chart.bars.len(), s.chart.visible_count, s.chart.right_offset);
            let latest = a.bool("latest") == Some(true);
            let to = if latest {
                -(s.prefs.right_margin as f64)
            } else {
                chartizer_core::viewport::clamp_offset(off + a.f64("bars").unwrap_or(0.0), count, n)
            };
            s.chart.right_offset = to;
            ctx.changes.insert("viewOffset".into(), json!(to));
            if latest {
                ctx.changes.insert("viewLatest".into(), json!(true));
            }
            ctx.chart_changed();
            Ok(json!({"bars_hidden_right": to, "bars": n}))
        }
        "get_zoom" => {
            let s = ctx.s()?;
            Ok(zoom_json(s))
        }
        "set_zoom" => {
            let mut prefs = false;
            {
                let s = ctx.s()?;
                if let Some(m) = a.f64("right_margin") {
                    s.apply_prefs(&json!({"chart.rightMargin": m}));
                    s.chart.right_offset = -(s.prefs.right_margin as f64);
                    prefs = true;
                }
                let pw = (s.size.0 - AXIS_WIDTH).max(50.0);
                if a.bool("reset") == Some(true) {
                    s.reset_view();
                } else if let Some(w) = a.f64("width") {
                    if w.is_nan() || w <= 0.0 {
                        return Err("width: points per bar, e.g. 6".into());
                    }
                    let w = w.clamp(0.2, 80.0);
                    let target = pw / w;
                    s.chart.zoom(target / s.chart.visible_count, pw);
                } else if !prefs {
                    return Err("Give width, reset or right_margin".into());
                }
            }
            if prefs {
                ctx.prefs_changed();
            }
            ctx.chart_changed();
            Ok(zoom_json(ctx.s()?))
        }
        "set_chart_type" => {
            let t = a.need("type")?;
            let k = ChartType::ALL.iter().copied().find(|x| x.name().eq_ignore_ascii_case(t.trim())).ok_or_else(|| format!("Unknown chart type {t}"))?;
            ctx.s()?.set_type(k);
            ctx.chart_changed();
            Ok(json!(k.name()))
        }
        "set_chart_style" => {
            let s = ctx.s()?;
            s.set_chart_style(a.0["style"].as_object(), a.bool("reset") == Some(true), true);
            let v = serde_json::to_value(&s.chart.style).unwrap_or(Value::Null);
            ctx.chart_changed();
            Ok(v)
        }
        "set_toggles" => {
            let mut prefs = false;
            let s = ctx.s()?;
            let (log, pct) = (a.bool("log").unwrap_or(s.chart.options.log), a.bool("percent").unwrap_or(s.chart.options.percent));
            s.set_scale(log, pct);
            if let Some(v) = a.bool("invert") {
                s.chart.options.inverted = v;
            }
            if let Some(v) = a.bool("auto") {
                s.chart.options.auto_scale = v;
                if v {
                    s.chart.manual_range = None;
                }
            }
            if let Some(v) = a.bool("locked") {
                s.locked = v;
            }
            if let Some(v) = a.bool("eth") {
                if v != s.prefs.extended_hours {
                    s.apply_prefs(&json!({"chart.eth": v}));
                    prefs = true;
                }
            }
            s.recompute();
            let t = toggles(s);
            ctx.chart_changed();
            if prefs {
                ctx.prefs_changed();
                ctx.reload();
            }
            Ok(t)
        }
        "add_indicator" if session::builtin_study(&a.need("name")?).is_some() => {
            // The moving-average set (your saved set, else the shipped one) or the volume; one of each per chart.
            let key = session::builtin_study(&a.need("name")?).unwrap_or_default();
            let mine = more::prefs_map(ctx).get("indicator.movingAverages").and_then(Value::as_str).and_then(|t| serde_json::from_str::<Value>(t).ok());
            let s = ctx.s()?;
            if s.has_builtin(key) {
                return Err(format!("{} is already on the chart (id {key})", builtin_name(key)));
            }
            s.set_builtin(key, true, if key == "ma" { mine.as_ref() } else { None });
            let info = builtin_answer(s, key);
            ctx.chart_changed();
            Ok(info)
        }
        "add_indicator" => {
            let n = a.need("name")?;
            let k = study_kind(&n).ok_or_else(|| format!("No indicator called {n}"))?;
            let def = indicator_default(ctx, k);
            let s = ctx.s()?;
            let id = s.add_study(k);
            if let Some(d) = &def {
                apply_default(s, &id, d);
            }
            let mut upd = json!({});
            if let Some(p) = a.0["params"].as_object() {
                upd["params"] = params_by_name(k, &p_values(s, &id), p);
            }
            if let Some(c) = a.str("color") {
                upd["color"] = json!(c);
            }
            if let Some(o) = profile_nv_update(k, a).as_object() {
                for (key, v) in o {
                    upd[key] = v.clone();
                }
            }
            if upd.as_object().is_some_and(|o| !o.is_empty()) {
                s.update_study(&id, &upd);
            }
            apply_vwap_args(s, &id, a)?;
            let info = study_answer(s, &id, def.is_some());
            ctx.chart_changed();
            if matches!(k, StudyKind::VpFixed | StudyKind::VpVisible | StudyKind::NetVolume) {
                ctx.extras();
            }
            Ok(info)
        }
        "update_indicator" if builtin_on_chart(ctx, &a.need("id")?).is_some() => {
            // The volume and the moving-average set: shown or hidden here; the averages themselves with set_moving_averages.
            let key = builtin_on_chart(ctx, &a.need("id")?).unwrap_or_default();
            let other = a.0.as_object().map(|o| o.keys().any(|k| k != "id" && k != "visible")).unwrap_or(false);
            if other {
                return Err(if key == "ma" {
                    "The moving averages are set with set_moving_averages; update_indicator shows or hides them (visible)".into()
                } else {
                    "Volume has no parameters; update_indicator shows or hides it (visible)".to_string()
                });
            }
            let s = ctx.s()?;
            if let Some(v) = a.bool("visible") {
                s.prefs.set_hidden(key, !v);
                s.recompute();
            }
            let info = builtin_answer(s, key);
            if a.bool("visible").is_some() {
                ctx.prefs_changed();
            }
            ctx.chart_changed();
            Ok(info)
        }
        "update_indicator" => {
            let key = a.need("id")?;
            let (id, kind) = {
                let s = ctx.s()?;
                let id = find_study(s, &key)?;
                let kind = s.studies.iter().find(|x| x.id == id).map(|x| x.study.kind).unwrap_or(StudyKind::ALL[0]);
                (id, kind)
            };
            // reset: 'mine' (the saved default, else shipped) or 'shipped' (also forgets the saved default).
            let reset = a.str("reset").filter(|r| r == "mine" || r == "shipped").or_else(|| (a.bool("reset") == Some(true)).then(|| "mine".to_string()));
            if reset.as_deref() == Some("shipped") {
                more::edit_prefs(ctx, |m| {
                    if let Some(o) = m.get_mut("indicator.defaults").and_then(Value::as_object_mut) {
                        o.remove(kind.name());
                    }
                });
            }
            let has_default = indicator_default(ctx, kind).is_some();
            let def = if reset.as_deref() == Some("mine") { indicator_default(ctx, kind) } else { None };
            let s = ctx.s()?;
            if reset.is_some() {
                s.update_study(&id, &json!({"reset": true}));
                if let Some(d) = &def {
                    apply_default(s, &id, d);
                }
            }
            let mut upd = json!({});
            if let Some(p) = a.0["params"].as_object() {
                upd["params"] = params_by_name(kind, &p_values(s, &id), p);
            }
            for (from, to) in [("color", "color"), ("source", "source"), ("ma_type", "maType")] {
                if let Some(v) = a.str(from) {
                    upd[to] = json!(v);
                }
            }
            if let Some(o) = a.f64("offset") {
                upd["offset"] = json!(o.round() as i64);
            }
            if let Some(p) = a.str("precision") {
                upd["precision"] = p.parse::<u64>().map(|x| json!(x.min(8))).unwrap_or(Value::Null);
            }
            if let Some(ls) = a.0["lines"].as_object() {
                let mut m = Map::new();
                for (k, l) in ls {
                    let mut e = l.clone();
                    if let Some(v) = l["visible"].as_bool() {
                        e["hidden"] = json!(!v);
                    }
                    m.insert(k.clone(), e);
                }
                upd["lines"] = Value::Object(m);
            }
            // Shows or hides the whole study, as the legend's eye does (a hidden series, "st:<id>").
            let visible = a.bool("visible");
            if let Some(v) = visible {
                s.prefs.set_hidden(&format!("st:{id}"), !v);
            }
            if a.0["levels"].is_array() {
                upd["levels"] = a.0["levels"].clone();
            }
            if let Some(b) = a.bool("show_levels") {
                upd["showLevels"] = json!(b);
            }
            if let Some(b) = a.bool("level_fill") {
                upd["levelFill"] = json!(b);
            }
            if let Some(o) = profile_nv_update(kind, a).as_object() {
                for (key, v) in o {
                    upd[key] = v.clone();
                }
            }
            if upd.as_object().is_some_and(|o| !o.is_empty()) {
                s.update_study(&id, &upd);
            }
            apply_vwap_args(s, &id, a)?;
            let rec = s.studies.iter().find(|x| x.id == id).map(|r| r.to_json());
            let save = a.bool("save_as_default") == Some(true);
            let info = study_answer(s, &id, save || (reset.as_deref() != Some("shipped") && has_default));
            if let (true, Some(rec)) = (save, rec) {
                let t = chartizer_core::ui_state::indicator_template(&rec, &watchlist::new_id());
                more::edit_prefs(ctx, |m| {
                    let e = m.entry("indicator.defaults").or_insert(json!({}));
                    if !e.is_object() {
                        *e = json!({});
                    }
                    e[kind.name()] = json!(t);
                });
            }
            if visible.is_some() {
                ctx.prefs_changed();
            }
            ctx.chart_changed();
            if matches!(kind, StudyKind::VpFixed | StudyKind::VpVisible | StudyKind::NetVolume) {
                ctx.extras();
            }
            Ok(info)
        }
        "remove_indicator" => {
            let s = ctx.s()?;
            let mut prefs = false;
            if a.bool("all") == Some(true) {
                // Every indicator, the moving averages and the volume too.
                prefs = !s.prefs.hidden.is_empty();
                for (k, _, _) in session::BUILTIN_STUDIES {
                    s.set_builtin(k, false, None);
                }
                s.studies.clear();
                s.recompute();
            } else if let Some(k) = session::builtin_study(&a.need("id")?) {
                if !s.set_builtin(k, false, None) {
                    return Err(format!("No indicator {} on the chart", a.need("id")?));
                }
            } else {
                let id = find_study(s, &a.need("id")?)?;
                s.remove_study(&id);
            }
            let left = s.studies.len() + session::BUILTIN_STUDIES.iter().filter(|b| s.has_builtin(b.0)).count();
            if prefs {
                ctx.prefs_changed();
            }
            ctx.chart_changed();
            Ok(json!({"indicators": left}))
        }
        "set_moving_averages" => {
            // reset: 'mine' (the saved set, else shipped) or 'shipped' (also forgets the saved set).
            let reset = a.str("reset").filter(|r| r == "mine" || r == "shipped").or_else(|| (a.bool("reset") == Some(true)).then(|| "shipped".to_string()));
            if reset.as_deref() == Some("shipped") {
                more::edit_prefs(ctx, |m| {
                    m.remove("indicator.movingAverages");
                });
            }
            let mine = more::prefs_map(ctx).get("indicator.movingAverages").and_then(Value::as_str).and_then(|t| serde_json::from_str::<Value>(t).ok());
            let s = ctx.s()?;
            if let Some(r) = reset {
                match (r.as_str(), mine) {
                    ("mine", Some(m)) => s.set_averages(&m),
                    _ => s.reset_averages(),
                }
            } else {
                let list = a.0["averages"].as_array().ok_or("Give averages (a list) or reset")?;
                let mut out = vec![];
                let mut hide: Vec<String> = vec![];
                for (i, m) in list.iter().enumerate() {
                    let kind = m["kind"].as_str().unwrap_or("EMA");
                    let k = chartizer_core::indicators::MaKind::ALL.iter().find(|x| x.name().eq_ignore_ascii_case(kind)).ok_or_else(|| format!("Unknown average kind {kind}"))?;
                    let len = m["length"].as_f64().ok_or_else(|| format!("Average {}: length missing", i + 1))?;
                    let color = m["color"].as_str().or(m["colorHex"].as_str()).unwrap_or("#2962FF");
                    let mut o = json!({"kind": k.name(), "length": len.round() as u64, "colorHex": color, "id": watchlist::new_id()});
                    for key in ["source", "offset", "width", "dashed", "id"] {
                        if !m[key].is_null() {
                            o[key] = m[key].clone();
                        }
                    }
                    if m["visible"].as_bool() == Some(false) {
                        hide.push(format!("ma:{}", o["id"].as_str().unwrap_or_default()));
                    }
                    out.push(o);
                }
                s.set_averages(&Value::Array(out));
                for k in &hide {
                    s.prefs.set_hidden(k, true);
                }
                if !hide.is_empty() {
                    s.recompute();
                }
            }
            let v = s.averages_json();
            let answer = averages_answer(s);
            if a.bool("save_as_default") == Some(true) {
                let t = chartizer_core::swift_json::encoder_compact(&v);
                more::edit_prefs(ctx, |m| {
                    m.insert("indicator.movingAverages".into(), json!(t));
                });
            }
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(answer)
        }
        "add_compare" => {
            // The symbol without spaces; one already there (or the chart's own) changes nothing.
            let sym = a.need("symbol")?.replace(' ', "");
            let s = ctx.s()?;
            let added = s.add_compare(&sym);
            let list = s.compare_symbols.clone();
            if added {
                ctx.chart_changed();
                ctx.reload();
            }
            Ok(json!(list))
        }
        "remove_compare" => {
            let s = ctx.s()?;
            if a.bool("all") == Some(true) {
                for c in s.compare_symbols.clone() {
                    s.remove_compare(&c);
                }
            } else {
                let sym = a.need("symbol")?.trim().to_uppercase();
                if s.compare_symbols.contains(&sym) {
                    s.remove_compare(&sym);
                }
            }
            let list = s.compare_symbols.clone();
            ctx.chart_changed();
            Ok(json!(list))
        }
        "list_drawings" => {
            let s = ctx.s()?;
            s.sync_drawings();
            // Another symbol's drawings (kept per symbol) when asked.
            if let Some(sym) = a.str("symbol").map(|x| x.trim().to_uppercase()).filter(|x| *x != s.symbol.to_uppercase()) {
                return Ok(Value::Array(s.drawings.iter().find(|(k, _)| k.to_uppercase() == sym).map(|(_, d)| d.iter().map(drawing_info).collect()).unwrap_or_default()));
            }
            Ok(Value::Array(s.chart.drawings.iter().map(drawing_info).collect()))
        }
        "add_drawing" => {
            // As the Mac: points without a price are skipped, a missing time is the last bar's; a second and third
            // point are used when given (one point: both ends on it), the color is the drawing default.
            let t = a.need("tool")?;
            let tool = DrawingTool::ALL.iter().copied().find(|x| x.name().eq_ignore_ascii_case(t.trim())).ok_or_else(|| format!("Unknown tool {t}"))?;
            let s = ctx.s()?;
            let last = s.chart.bars.last().map(|b| b.time).unwrap_or_else(now);
            let pts: Vec<ChartPoint> = a.0["points"]
                .as_array()
                .map(|v| v.iter().filter_map(|p| Some(ChartPoint { time: parse_time(&p["time"]).unwrap_or(last), price: p["price"].as_f64()? })).collect())
                .unwrap_or_default();
            let first = *pts.first().ok_or("Need at least one point with a price")?;
            s.sync_drawings();
            let color = a.str("color").unwrap_or_else(|| "#2962FF".to_string());
            let d = Drawing { id: watchlist::new_id(), tool, a: first, b: *pts.get(1).unwrap_or(&first), c: pts.get(2).copied(), color };
            let id = d.id.clone();
            s.chart.drawings.push(d);
            let settings = s.settings_json();
            s.apply_settings(&json!({"drawings": settings["drawings"]}));
            ctx.chart_changed();
            Ok(json!({"id": id}))
        }
        "remove_drawing" => {
            let s = ctx.s()?;
            s.sync_drawings();
            if a.bool("all") == Some(true) {
                s.command(&json!({"cmd": "clearDrawings"}));
            } else {
                let id = a.need("id")?;
                if !s.chart.drawings.iter().any(|d| d.id == id) {
                    return Err(format!("No drawing {id}"));
                }
                s.chart.selected = Some(id);
                s.command(&json!({"cmd": "deleteSelected"}));
            }
            let all = a.bool("all") == Some(true);
            ctx.chart_changed();
            Ok(json!(if all { "cleared" } else { "removed" }))
        }
        "set_magnet_mode" => {
            let on = a.bool("on").unwrap_or(false);
            ctx.s()?.chart.magnet = on;
            ctx.chart_changed();
            Ok(json!({"magnet_mode": on}))
        }
        "get_time_zone" => {
            // A shell that keeps its own settings (the Mac's Store) says them in the request: its prefs.json and the
            // zones it resolves; the session it mirrors into can be a frame behind.
            let (ex, zone) = (state_zone(ctx.state, "exchangeZone"), state_zone(ctx.state, "zone"));
            let prefs = ctx.state["prefsFile"].is_string().then(|| {
                let mut p = chartizer_core::prefs::Prefs::default();
                p.apply(&Value::Object(more::prefs_map(ctx)));
                p
            });
            let s = ctx.s()?;
            let p = prefs.unwrap_or_else(|| s.prefs.clone());
            Ok(time_zone_info(s, &p, zone, ex))
        }
        "set_time_zone" => {
            if let Some(v) = a.bool("show_local") {
                ctx.s()?.apply_prefs(&json!({"chart.showLocalTime": v}));
                ctx.prefs_changed();
            }
            let ex = state_zone(ctx.state, "exchangeZone");
            let Some(z) = a.str("zone") else {
                let s = ctx.s()?;
                return Ok(time_zone_info(s, &s.prefs.clone(), None, ex));
            };
            let z = match z.trim().to_lowercase().as_str() {
                "exchange" | "utc" | "local" => z.trim().to_lowercase(),
                _ => z.trim().to_string(),
            };
            if !chartizer_core::timezones::is_valid(&z) {
                return Err(format!("Unknown time zone {z}: use exchange, utc, local or an IANA id like Europe/London"));
            }
            let s = ctx.s()?;
            s.command(&json!({"cmd": "applyPrefs", "prefs": {"chart.timeZone": z}}));
            let r = time_zone_info(s, &s.prefs.clone(), None, ex);
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(r)
        }
        "list_themes" => Ok(json!({
            "themes": theme::builtin().iter().map(|t| json!({"id": t.id, "name": t.name, "dark": t.dark})).collect::<Vec<_>>(),
            "families": theme::families().iter().map(|f| json!({"id": f.id, "name": f.name, "light": f.light, "dark": f.dark})).collect::<Vec<_>>(),
        })),
        "get_appearance" => Ok(appearance(ctx.s()?)),
        "set_appearance" => {
            let mut p = json!({});
            if let Some(m) = a.str("mode") {
                if !["system", "light", "dark"].contains(&m.as_str()) {
                    return Err(format!("mode: system, light or dark, not {m}"));
                }
                p["appearance"] = json!(m);
            }
            for (k, key, dark) in [("light_theme", "lightTheme", false), ("dark_theme", "darkTheme", true)] {
                if let Some(t) = a.str(k) {
                    check_theme(&t, dark)?;
                    p[key] = json!(t);
                }
            }
            let s = ctx.s()?;
            s.apply_prefs(&p);
            let r = appearance(s);
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(r)
        }
        "set_theme" => {
            let reset = a.bool("reset_colors") == Some(true);
            if reset {
                ctx.s()?.reset_colors();
                ctx.chart_changed();
            }
            let Some(t) = a.str("theme") else { return Ok(appearance(ctx.s()?)) };
            let fam = theme::families().iter().find(|f| f.id == t || f.light == t || f.dark == t);
            let p = if let Some(v) = a.str("variant") {
                let f = fam.ok_or_else(|| format!("Unknown theme {t}"))?;
                if v == "dark" { json!({"darkTheme": f.dark}) } else { json!({"lightTheme": f.light}) }
            } else if let Some(f) = theme::families().iter().find(|f| f.id == t || f.name.eq_ignore_ascii_case(&t)) {
                json!({"lightTheme": f.light, "darkTheme": f.dark})
            } else if let Some(th) = theme::builtin().iter().find(|x| x.id == t || x.name.eq_ignore_ascii_case(&t)) {
                if th.dark { json!({"darkTheme": th.id}) } else { json!({"lightTheme": th.id}) }
            } else {
                return Err(format!("No theme {t} (see list_themes)"));
            };
            let s = ctx.s()?;
            s.apply_prefs(&p);
            let r = appearance(s);
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(r)
        }
        "set_preferences" => {
            let mut p = json!({});
            if let Some(c) = a.str("extended_hours_color") {
                p["chart.extHoursColor"] = json!(if c == "theme" { String::new() } else { c });
            }
            if let Some(v) = a.f64("extended_hours_opacity") {
                p["chart.extHoursOpacity"] = json!(v.clamp(0.0, 40.0));
            }
            if let Some(v) = a.f64("overnight_opacity") {
                p["chart.overnightOpacity"] = json!(v.clamp(0.0, 40.0));
            }
            if let Some(v) = a.bool("show_futures_names") {
                p["watchlist.futuresNames"] = json!(v);
            }
            if let Some(v) = a.bool("flash_ticks") {
                p["flashTicks"] = json!(v);
            }
            if let Some(f) = a.0["favorite_timeframes"].as_array() {
                p["tf.favorites"] = json!(f.iter().filter_map(|x| x.as_str().and_then(parse_interval)).map(|i| i.name()).collect::<Vec<_>>());
            }
            // The drawing-tools strip is the shell's (settings.json's toolRailCollapsed).
            if let Some(v) = a.bool("drawing_tools_folded") {
                ctx.changes.insert("toolRailCollapsed".into(), json!(v));
            }
            // The legend's indicator rows are the Mac's and the iPhone's (the other shells' legend is one line).
            if let Some(v) = a.bool("legend_folded") {
                ctx.changes.insert("legendFolded".into(), json!(v));
            }
            let s = ctx.s()?;
            if p.as_object().is_some_and(|o| !o.is_empty()) {
                s.apply_prefs(&p);
            }
            let v = s.prefs.to_json();
            let color = v["chart.extHoursColor"].as_str().unwrap_or("").to_string();
            let out = json!({"flash_ticks": v["flashTicks"], "favorite_timeframes": v["tf.favorites"],
                "extended_hours_color": if color.is_empty() { "theme".to_string() } else { color }, "extended_hours_opacity": v["chart.extHoursOpacity"], "overnight_opacity": v["chart.overnightOpacity"]});
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(out)
        }
        "reset_to_defaults" => {
            // Chart options, indicators, moving averages, timeframe and preferences (watchlists, drawings and layouts
            // stay), and the saved indicator defaults.
            more::edit_prefs(ctx, |m| {
                m.remove("indicator.defaults");
                m.remove("indicator.movingAverages");
            });
            let s = ctx.s()?;
            s.studies.clear();
            s.volume = session::defaults::VOLUME;
            for c in s.compare_symbols.clone() {
                s.remove_compare(&c);
            }
            s.chart.style = ChartStyle::default();
            s.set_scale(false, false);
            s.chart.options.inverted = false;
            s.chart.options.auto_scale = true;
            s.chart.manual_range = None;
            s.interval = session::defaults::INTERVAL;
            s.reset_averages();
            s.reset_view();
            s.command(&json!({"cmd": "resetPrefs"}));
            let v = s.prefs.to_json();
            ctx.prefs_changed();
            ctx.chart_changed();
            ctx.reload();
            Ok(v)
        }
        "get_price_scale" | "set_price_scale" | "set_visibility" | "get_volume_profile" => chart_extra(ctx, name, a),
        "list_contracts" => {
            let sym = ctx.symbol(a);
            contracts_of(&sym)
        }
        "describe_symbol" => {
            let sym = a.need("symbol")?; // as given, as the Mac answers
            if !ctx.demo && chartizer_core::names::describe(&sym, chartizer_core::names::now()).is_none() {
                let _ = chartizer_data::quote(&sym); // fetches the name with the quote
            }
            Ok(describe(&sym))
        }
        "get_net_volume" => {
            // A shell routing through the core (the Mac) gets its own answer's shape and checks (mac_data.rs).
            let mac = ctx.state["route"].is_object();
            if mac {
                mac_data::check_nv_options(a)?;
            }
            let mut sym = ctx.symbol(a);
            if mac {
                sym = mac_data::portfolio_symbol(ctx, &sym).unwrap_or(sym);
            }
            let iv = match a.str("timeframe") {
                Some(t) if mac => Interval::from_name(&t).unwrap_or_else(|| ctx.interval()),
                Some(t) => parse_interval(&t).ok_or_else(|| format!("Unknown timeframe {t}"))?,
                None => ctx.interval(),
            };
            let mut o = chartizer_core::net_volume::NetVolumeOptions::default();
            let patch = Value::Object(nv_options_patch(a));
            if patch.as_object().is_some_and(|m| !m.is_empty()) {
                let mut cur = o.to_json();
                for (k, v) in patch.as_object().unwrap() {
                    cur[k] = v.clone();
                }
                o = chartizer_core::net_volume::NetVolumeOptions::from_json(&cur);
            }
            let d = if ctx.demo {
                let mut d = chartizer_core::net_volume::NetVolumeData::default();
                for b in session::demo_bars(200, 42, iv) {
                    let t = chartizer_core::expr::bucket(b.time, iv, chrono_tz::America::New_York).to_bits();
                    let x = chartizer_core::net_volume::dollars(&b);
                    d.net.insert(t, x);
                    d.gross.insert(t, x);
                }
                d
            } else if let Some(r) = mac_data::routed(ctx) {
                let d = chartizer_data::extras::net_volume_with(&sym, iv, &o, &|s, i| r.bars(s, i), r.tz);
                r.finish(ctx);
                d
            } else {
                chartizer_data::extras::net_volume(&sym, iv, &o)
            };
            let n = a.f64("count").map(|c| c.max(1.0) as usize).unwrap_or(30);
            let mut times: Vec<u64> = d.gross.keys().copied().collect();
            times.sort_by(|x, y| f64::from_bits(*x).total_cmp(&f64::from_bits(*y)));
            let times = &times[times.len().saturating_sub(n)..];
            let r1 = |v: f64| (v * 10.0).round() / 10.0;
            let note = d.note();
            if mac {
                return Ok(mac_data::net_volume_answer(&sym, iv, &d, times));
            }
            Ok(json!({
                "symbol": sym,
                "timeframe": iv.name(),
                "options": o.to_json(),
                "bars": times.iter().map(|t| json!({
                    "time": iso(f64::from_bits(*t)),
                    "net": r1(d.net.get(t).copied().unwrap_or(0.0)),
                    "gross": r1(d.gross.get(t).copied().unwrap_or(0.0)),
                    "by_holding": d.holdings.iter().map(|(n, s)| (n.clone(), json!(r1(s.get(t).copied().unwrap_or(0.0))))).collect::<Map<_, _>>(),
                })).collect::<Vec<_>>(),
                "venues": d.to_json()["venues"].clone(),
                "note": note.as_ref().map(|x| x.0.clone()),
                "detail": note.map(|x| x.1),
            }))
        }
        "get_theme" | "create_theme" | "update_theme" | "delete_theme" | "export_theme" | "import_theme" => theme_cmd(ctx, name, a),
        "sync_status" | "sync_now" | "set_sync_enabled" => sync_cmd(ctx, name, a),
        "set_grid" | "select_chart" | "set_chart_sync" => grid_cmd(ctx, name, a),
        "list_layouts" => Ok(ctx.layouts().menu()),
        "load_layout" => {
            let n = a.need("name")?;
            let mut f = ctx.layouts();
            let (id, l) = if n == DEFAULT_LAYOUT_ID || n.eq_ignore_ascii_case("default") {
                let mut l = Session::new(false).capture_layout("Default", false);
                l["id"] = json!(DEFAULT_LAYOUT_ID);
                (DEFAULT_LAYOUT_ID.to_string(), l)
            } else {
                let l = find_layout(&f, &n)?.clone();
                (l["id"].as_str().unwrap_or("").to_string(), l)
            };
            if f.apply(&json!({"op": "select", "id": id})) {
                ctx.changes.insert("layouts".into(), json!(f.to_json().to_string()));
            }
            let name = l["name"].clone();
            ctx.changes.insert("applyLayout".into(), l);
            ctx.chart_changed();
            Ok(json!({"loaded": name}))
        }
        "save_layout" => {
            let mut f = ctx.layouts();
            // Without a name: the current layout (never the built-in Default).
            let n = match a.str("name").filter(|n| !n.trim().is_empty()) {
                Some(n) => n.trim().to_string(),
                None => {
                    let cur = f.current_id();
                    if cur == DEFAULT_LAYOUT_ID {
                        return Err("The built-in Default can't be overwritten; pass a name".into());
                    }
                    f.layouts.iter().find(|l| l["id"] == cur.as_str()).and_then(|l| l["name"].as_str()).unwrap_or("").to_string()
                }
            };
            let include = a.bool("include_symbol").unwrap_or(f.include_symbol);
            let mut l = ctx.s()?.capture_layout(&n, include);
            // Several charts: the window's grid, as the shell saves it with a layout of the person's.
            if ctx.state["grid"]["snapshot"].is_object() {
                l["grid"] = ctx.state["grid"]["snapshot"].clone();
            }
            let existing = f.layouts.iter().find(|x| x["name"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&n))).and_then(|x| x["id"].as_str()).map(str::to_string);
            match &existing {
                Some(id) => {
                    f.apply(&json!({"op": "save", "id": id, "layout": l}));
                    f.apply(&json!({"op": "select", "id": id}));
                }
                None => {
                    f.apply(&json!({"op": "saveAs", "layout": l}));
                }
            }
            ctx.changes.insert("layouts".into(), json!(f.to_json().to_string()));
            Ok(json!({"saved": n, "replaced": existing.is_some()}))
        }
        "rename_layout" => {
            let mut f = ctx.layouts();
            let id = find_layout(&f, &a.need("name")?)?["id"].as_str().unwrap_or("").to_string();
            let nn = a.need("new_name")?;
            if !f.apply(&json!({"op": "rename", "id": id, "name": nn})) {
                return Err("Nothing renamed".into());
            }
            ctx.changes.insert("layouts".into(), json!(f.to_json().to_string()));
            Ok(json!({"renamed": nn.trim()}))
        }
        "delete_layout" => {
            let mut f = ctx.layouts();
            let n = a.need("name")?;
            let id = find_layout(&f, &n)?["id"].as_str().unwrap_or("").to_string();
            f.apply(&json!({"op": "delete", "id": id}));
            ctx.changes.insert("layouts".into(), json!(f.to_json().to_string()));
            Ok(json!({"deleted": n}))
        }
        "list_portfolios" | "create_portfolio" | "update_portfolio" | "delete_portfolio" => portfolio_cmd(ctx, name, a),
        other => more::exec_more(ctx, other, a).unwrap_or_else(|| Err(format!("{other} isn't available here"))),
    }
}

fn zoom_json(s: &Session) -> Value {
    let pw = (s.size.0 - AXIS_WIDTH).max(50.0);
    json!({"candle_width": pw / s.chart.visible_count, "bars_across": s.chart.visible_count, "right_margin": s.prefs.right_margin, "bars_hidden_right": s.chart.right_offset})
}

fn toggles(s: &Session) -> Value {
    let o = s.chart.options;
    json!({"log": o.log, "percent": o.percent, "invert": o.inverted, "auto": o.auto_scale, "eth": s.prefs.extended_hours, "locked": s.locked})
}

fn appearance(s: &Session) -> Value {
    json!({"mode": s.prefs.appearance, "light_theme": s.prefs.light_theme, "dark_theme": s.prefs.dark_theme, "dark": s.is_dark(), "theme": s.chart.theme.id})
}

fn check_theme(id: &str, dark: bool) -> Result<(), String> {
    match theme::builtin().iter().find(|t| t.id == id) {
        Some(t) if t.dark == dark => Ok(()),
        Some(_) => Err(format!("{id} is a {} theme", if dark { "light" } else { "dark" })),
        None if id.starts_with(theme::CUSTOM_PREFIX) => Ok(()),
        None => Err(format!("No theme {id} (see list_themes)")),
    }
}

fn find_study(s: &Session, key: &str) -> Result<String, String> {
    if s.studies.iter().any(|x| x.id == key) {
        return Ok(key.to_string());
    }
    let k = study_kind(key);
    s.studies.iter().find(|x| Some(x.study.kind) == k).map(|x| x.id.clone()).ok_or_else(|| format!("No indicator {key} on the chart"))
}

fn study_info(s: &Session, id: &str) -> Value {
    s.studies_json().as_array().and_then(|a| a.iter().find(|x| x["id"] == id).cloned()).unwrap_or(Value::Null)
}

/// The moving averages as the AI control answers them (the Mac's shape): defaults filled in, and whether each shows.
fn averages_answer(s: &Session) -> Value {
    let v: Vec<Value> = s
        .averages
        .iter()
        .map(|m| {
            json!({"id": m.id, "kind": m.kind.name(), "length": m.length, "color": m.color, "source": m.source.map(|x| x.name()).unwrap_or("close"),
                   "offset": m.offset.unwrap_or(0), "width": m.width.unwrap_or(1.2), "dashed": m.dashed == Some(true),
                   "visible": !s.prefs.is_hidden(&format!("ma:{}", m.id))})
        })
        .collect();
    Value::Array(v)
}

/// A study as the AI control answers it (the Mac's shape, StudyRecord::agent_info).
/// A built-in indicator's name ("Moving Averages", "Volume").
fn builtin_name(key: &str) -> &'static str {
    session::BUILTIN_STUDIES.iter().find(|b| b.0 == key).map(|b| b.2).unwrap_or("")
}

/// The built-in indicator ("ma", "volume") an id or name means, when it is on the live chart.
fn builtin_on_chart(ctx: &mut Ctx, key: &str) -> Option<&'static str> {
    let k = session::builtin_study(key)?;
    ctx.s().ok()?.has_builtin(k).then_some(k)
}

/// What add / update answer for a built-in indicator: its id, name, whether it shows, and the averages.
fn builtin_answer(s: &Session, key: &str) -> Value {
    let mut v = json!({"id": key, "name": builtin_name(key), "visible": !s.prefs.is_hidden(key)});
    if key == "ma" {
        v["moving_averages"] = averages_answer(s);
    }
    v
}

fn study_answer(s: &Session, id: &str, has_default: bool) -> Value {
    s.studies.iter().find(|x| x.id == id).map(|r| r.agent_info(has_default)).unwrap_or(Value::Null)
}

fn p_values(s: &Session, id: &str) -> Vec<f64> {
    study_info(s, id)["params"].as_array().map(|a| a.iter().filter_map(|p| p["value"].as_f64()).collect()).unwrap_or_default()
}

/// The full parameter list with the named values replaced (names matched without case).
fn params_by_name(k: StudyKind, current: &[f64], p: &Map<String, Value>) -> Value {
    let vals: Vec<f64> = k
        .params()
        .iter()
        .enumerate()
        .map(|(i, (n, d))| {
            p.iter().find(|(key, _)| key.eq_ignore_ascii_case(n)).and_then(|(_, v)| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(current.get(i).copied().unwrap_or(*d))
        })
        .collect();
    json!(vals)
}

fn drawing_info(d: &Drawing) -> Value {
    let pt = |p: &ChartPoint| json!({"time": iso(p.time), "price": p.price});
    let mut pts = vec![pt(&d.a), pt(&d.b)];
    if let Some(c) = &d.c {
        pts.push(pt(c));
    }
    pts.truncate(d.tool.clicks().max(1).max(if d.c.is_some() { 3 } else { 0 }));
    json!({"id": d.id, "tool": d.tool.name(), "points": pts, "color": d.color})
}

fn find_layout<'f>(f: &'f LayoutFile, key: &str) -> Result<&'f Value, String> {
    f.layouts
        .iter()
        .find(|l| l["id"] == key || l["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(key.trim())))
        .ok_or_else(|| format!("No layout {key}"))
}

fn get_state(ctx: &mut Ctx) -> R {
    let lists = ctx.lists();
    let layouts = ctx.layouts().menu();
    let pf = chartizer_core::portfolios::PortfoliosFile::parse(&ctx.portfolios_text());
    let s = ctx.s()?;
    s.sync_drawings();
    let cur_layout = layouts["layouts"].as_array().and_then(|a| a.iter().find(|l| l["id"] == layouts["current"]).map(|l| l["name"].clone())).unwrap_or(Value::Null);
    Ok(json!({
        "symbol": s.symbol,
        "timeframe": s.interval.name(),
        "chart_type": s.chart.style.kind.name(),
        "chart_style": serde_json::to_value(&s.chart.style).unwrap_or(Value::Null),
        "bars": s.chart.bars.len(),
        "last_close": s.chart.bars.last().map(|b| b.close),
        "extended_price": s.extended_json(),
        "indicators": s.studies_json(),
        "moving_averages": s.averages_json(),
        "volume": s.volume,
        "compares": s.compare_symbols,
        "drawings": s.chart.drawings.len(),
        "toggles": toggles(s),
        "zoom": zoom_json(s),
        "time_zone": {"zone": s.prefs.time_zone, "title": chartizer_core::timezones::title(&s.prefs.time_zone, &s.symbol)},
        "appearance": appearance(s),
        "layout": cur_layout,
        "watchlist": {"shown": lists.current().name, "lists": lists.watchlists.iter().map(|w| w.name.clone()).collect::<Vec<_>>(), "symbols": lists.current().symbols},
        "portfolios": pf.portfolios.iter().map(|p| p.symbol()).collect::<Vec<_>>(),
    }))
}

fn portfolio_cmd(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::portfolios::PortfoliosFile;
    let text = ctx.portfolios_text();
    let file = PortfoliosFile::parse(&text);
    let info = |file: &PortfoliosFile, id: &str| -> Value {
        let mut v: Value = serde_json::from_str(&file.to_json()).unwrap_or(Value::Null);
        let p = v.as_array_mut().and_then(|a| a.iter_mut().find(|p| p["id"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(id)))).map(|p| p.take()).unwrap_or(Value::Null);
        let mut p = p;
        if let Some(sp) = file.by_id(id) {
            p["symbol"] = json!(sp.symbol());
        }
        p
    };
    if name == "list_portfolios" {
        return Ok(Value::Array(file.portfolios.iter().map(|p| info(&file, &p.id)).collect()));
    }
    let find = |file: &PortfoliosFile, n: &str| -> Result<String, String> {
        file.portfolios
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(n.trim()) || p.symbol().eq_ignore_ascii_case(n.trim()) || p.id.eq_ignore_ascii_case(n.trim()))
            .map(|p| p.id.clone())
            .ok_or_else(|| format!("No portfolio {n}"))
    };
    let mut ops: Vec<Value> = vec![];
    let id = match name {
        "create_portfolio" => {
            let n = a.need("name")?;
            if find(&file, &n).is_ok() {
                return Err(format!("There's already a portfolio {n}: use update_portfolio"));
            }
            let id = watchlist::new_id();
            let mut op = json!({"op": "new", "id": id, "name": n});
            if let Some(l) = a.str("from_watchlist") {
                op["watchlist"] = json!(l);
            }
            ops.push(op);
            id
        }
        "update_portfolio" | "delete_portfolio" => find(&file, &a.need("name")?)?,
        _ => return Err(format!("{name} isn't available here")),
    };
    if name == "delete_portfolio" {
        ops.push(json!({"op": "delete", "id": id}));
    } else {
        if let Some(nn) = a.str("new_name") {
            ops.push(json!({"op": "rename", "id": id, "name": nn}));
        }
        let mut set = json!({"op": "set", "id": id});
        for (k, key) in [("start", "start"), ("base_currency", "base"), ("rebalance", "rebalance")] {
            if let Some(v) = a.str(k) {
                set[key] = json!(v);
            }
        }
        if let Some(v) = a.f64("start_value") {
            set["startValue"] = json!(v);
        }
        if let Some(v) = a.bool("dividends") {
            set["dividends"] = json!(v);
        }
        if set.as_object().is_some_and(|o| o.len() > 2) {
            ops.push(set);
        }
        if let Some(hs) = a.0["holdings"].as_array() {
            ops.push(json!({"op": "clearHoldings", "id": id}));
            for h in hs {
                let w = h["weight"].as_f64().unwrap_or(0.0);
                let short = h["side"].as_str() == Some("short") || w < 0.0;
                let mut op = json!({"op": "addHolding", "id": id, "symbol": h["symbol"], "weight": w.abs(), "short": short});
                if let Some(c) = h["currency"].as_str() {
                    op["currency"] = json!(c);
                }
                ops.push(op);
            }
        }
    }
    let mut cur = text;
    let mut wl = ctx.changes.get("watchlists").and_then(Value::as_str).or_else(|| ctx.state["watchlists"].as_str()).map(str::to_string);
    // "clearHoldings": as many removals as the portfolio has holdings by then (a new one starts with some).
    let mut queue = std::collections::VecDeque::from(ops);
    while let Some(op) = queue.pop_front() {
        if op["op"] == "clearHoldings" {
            let n = PortfoliosFile::parse(&cur).by_id(&id).map(|p| p.holdings.len()).unwrap_or(0);
            for _ in 0..n {
                queue.push_front(json!({"op": "removeHolding", "id": id, "holding": 0}));
            }
            continue;
        }
        let mut q = json!({"fn": "portfolioEdit", "file": cur, "op": op});
        if let Some(w) = &wl {
            q["watchlists"] = json!(w);
        }
        let r = crate::portfolio_call(&q);
        if let Some(e) = r["error"].as_str() {
            return Err(e.to_string());
        }
        cur = r["file"].as_str().unwrap_or("").to_string();
        if let Some(w) = r["watchlists"].as_str() {
            wl = Some(w.to_string());
            ctx.changes.insert("watchlists".into(), json!(w));
        }
    }
    ctx.changes.insert("portfolios".into(), json!(cur));
    let after = PortfoliosFile::parse(&cur);
    if name == "create_portfolio" && a.bool("chart") == Some(true) {
        if let (Some(p), Some(s)) = (after.by_id(&id), ctx.s.as_deref_mut()) {
            s.symbol = p.symbol();
            ctx.chart_changed();
            ctx.reload();
        }
    }
    Ok(if name == "delete_portfolio" { json!({"deleted": a.need("name")?}) } else { info(&after, &id) })
}

fn data(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let sym = ctx.symbol(a);
    let demo = ctx.demo;
    match name {
        "search" => {
            let q = a.need("query")?;
            let wl: Vec<String> = ctx.lists().watchlists.iter().flat_map(|w| w.symbols.clone()).filter(|s| watchlist::section(s).is_none()).collect();
            let hits = chartizer_data::search(&q, &wl, !demo);
            Ok(Value::Array(hits.iter().take(25).map(|h| json!({"symbol": h.symbol, "name": h.name, "exchange": h.exchange, "type": h.kind})).collect()))
        }
        "get_quotes" => {
            let syms: Vec<String> = a.0["symbols"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(|s| s.trim().to_uppercase())).collect();
            let mut m = Map::new();
            if demo {
                for (k, s) in syms.iter().enumerate() {
                    let b = session::demo_bars(2, 42 + k as u64, Interval::D1);
                    let (p, c) = (b[1].close, b[0].close);
                    m.insert(s.clone(), json!({"price": p, "previous_close": c, "change": p - c, "change_percent": (p / c - 1.0) * 100.0}));
                }
            } else if let Some(r) = mac_data::routed(ctx) {
                // The shell's routing (the Mac): its symbols as given, as its quotes answer them.
                let given: Vec<String> = a.0["symbols"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
                for (k, q) in r.quotes(&given) {
                    m.insert(k, quote_answer(&q));
                }
                r.finish(ctx);
            } else {
                for (k, q) in chartizer_data::quotes(&syms) {
                    m.insert(k, quote_answer(&q));
                }
            }
            Ok(Value::Object(m))
        }
        "get_bars" => {
            let iv = match a.str("timeframe") {
                Some(t) => parse_interval(&t).ok_or_else(|| format!("Unknown timeframe {t}"))?,
                None => ctx.interval(),
            };
            let n = a.f64("count").unwrap_or(200.0).clamp(1.0, 5000.0) as usize;
            let bars = if demo {
                session::demo_bars(600, 42, iv)
            } else if let Some(r) = mac_data::routed(ctx) {
                let b = r.bars(&sym, iv);
                r.finish(ctx);
                b.map_err(|e| e.to_string())?
            } else {
                chartizer_data::bars(&sym, iv, true).map_err(|e| e.to_string())?
            };
            let b = &bars[bars.len().saturating_sub(n)..];
            Ok(json!({"symbol": sym, "timeframe": iv.name(), "t": b.iter().map(|x| x.time as i64).collect::<Vec<_>>(),
                "o": b.iter().map(|x| x.open).collect::<Vec<_>>(), "h": b.iter().map(|x| x.high).collect::<Vec<_>>(),
                "l": b.iter().map(|x| x.low).collect::<Vec<_>>(), "c": b.iter().map(|x| x.close).collect::<Vec<_>>(),
                "v": b.iter().map(|x| x.volume).collect::<Vec<_>>()}))
        }
        "get_events" => {
            let ev = if demo {
                let mut s = Session::new(false);
                s.symbol = sym.clone();
                s.set_bars(session::demo_bars(600, 42, Interval::D1));
                s.command(&json!({"cmd": "demoEvents"}));
                s.events.clone()
            } else {
                chartizer_data::events(&sym)
            };
            Ok(Value::Array(ev.iter().map(|e| json!({"time": iso(e.time), "kind": e.kind.name(), "value": e.value, "estimate": e.estimate})).collect()))
        }
        "get_financials" | "get_estimates" => {
            let f = if demo { Ok(chartizer_core::fin_view::demo(now())) } else { chartizer_data::financials(&sym) };
            let f = f.map_err(|e| e.to_string())?;
            let mut j = f.to_json();
            j["symbol"] = json!(sym);
            if name == "get_financials" {
                return Ok(j);
            }
            let est = |k: &str| -> Vec<Value> { j[k].as_array().map(|a| a.iter().filter(|p| p["isEstimate"] == true).cloned().collect()).unwrap_or_default() };
            Ok(json!({"symbol": sym, "quarters": est("quarterly"), "years": est("annual")}))
        }
        "get_futures_curve" => {
            use chartizer_core::futures::{CurveSpec, Now};
            let t = now();
            let spec = CurveSpec::of(&sym, Now::new(t, chartizer_core::timezones::exchange_zone(&sym))).ok_or_else(|| format!("No futures curve for {sym}"))?;
            let cs = if demo { chartizer_core::curve_view::demo(&spec, t) } else { chartizer_data::curve(&spec) };
            let ago = [("1W", 7.0), ("1M", 30.0), ("3M", 91.0), ("1Y", 365.0)];
            Ok(json!({"name": spec.name, "root": spec.root, "contracts": cs.iter().map(|c| {
                let mut r = json!({"symbol": c.symbol, "month": &iso(c.month)[..7], "last": c.last});
                for (k, d) in ago {
                    r[format!("close_{k}")] = json!(c.close_on_or_before(t - d * 86_400.0));
                }
                r
            }).collect::<Vec<_>>()}))
        }
        _ => Err(format!("{name} isn't available here")),
    }
}

fn options(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::options::{self as om, OptionRight};
    if name == "get_greeks" {
        let right = if a.need("type")?.to_lowercase().starts_with('p') { OptionRight::Put } else { OptionRight::Call };
        let (k, spot) = (a.f64("strike").ok_or("strike and spot are required")?, a.f64("spot").ok_or("strike and spot are required")?);
        let t = match (a.f64("days"), a.str("expiry")) {
            (Some(d), _) => d / 365.0,
            (None, Some(e)) => om::years(chartizer_core::option_chain::parse_day(&e).ok_or("Expiry as YYYY-MM-DD")?, now()),
            _ => return Err("Give days or expiry".into()),
        };
        // The 13-week T-bill unless given (4 % offline or in a demo).
        let rate = a.f64("rate").unwrap_or_else(|| if ctx.demo { om::DEFAULT_RATE } else { chartizer_data::risk_free_rate() });
        let q = if a.str("model").as_deref() == Some("black76") { rate } else { a.f64("dividend_yield").unwrap_or(0.0) };
        let vol = a.f64("iv").map(|v| if v > 3.0 { v / 100.0 } else { v }).or_else(|| a.f64("price").and_then(|p| om::implied_vol(right, p, spot, k, t, rate, q)));
        let v = vol.ok_or("Give iv, or a price within what any volatility gives")?;
        let g = om::greeks(right, spot, k, t, rate, q, v);
        let r = |x: f64, places: i32| more::round(x, places);
        return Ok(json!({"price": r(om::price(right, spot, k, t, rate, q, v), 4), "iv": r(v, 4), "delta": r(g.delta, 4), "gamma": r(g.gamma, 5),
            "theta_per_day": r(g.theta, 4), "vega_per_vol_point": r(g.vega, 4), "rho_per_point": r(g.rho, 4), "rate": r(rate, 4)}));
    }
    if name == "list_strategy_presets" {
        // Each preset with what it is for and its legs (offsets in strike steps; target delta when picked by delta).
        use chartizer_core::{options::LegKind, presets};
        return Ok(Value::Array(
            presets::GROUPS
                .iter()
                .map(|g| {
                    let ps: Vec<Value> = presets::PRESETS
                        .iter()
                        .filter(|p| p.group == *g)
                        .map(|p| {
                            let legs: Vec<Value> = p
                                .legs
                                .iter()
                                .map(|l| {
                                    let t = match l.0 {
                                        LegKind::Underlying => "shares",
                                        LegKind::Call => "call",
                                        LegKind::Put => "put",
                                    };
                                    let mut d = json!({"type": t, "quantity": l.1, "strike_offset": l.2});
                                    if l.3 {
                                        d["later_expiry"] = json!(true);
                                    }
                                    if let Some(t) = l.4 {
                                        d["target_delta"] = json!(t);
                                    }
                                    d
                                })
                                .collect();
                            json!({"name": p.name, "description": p.blurb, "legs": legs})
                        })
                        .collect();
                    json!({"group": g, "presets": ps})
                })
                .collect(),
        ));
    }
    more::chain_commands(ctx, name, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_well_formed() {
        let _state = crate::test_state();
        let r = registry();
        let mut names: Vec<&str> = r.iter().map(|c| c.name).collect();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n, "names are unique");
        assert!(n >= 60, "{n} commands");
        for c in &r {
            assert!(c.name.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'), "{}", c.name);
            assert!(!c.summary.is_empty(), "{}", c.name);
            let s = c.schema();
            assert_eq!(s["type"], "object");
            let props = s["properties"].as_object().unwrap();
            for p in &c.params {
                let ty = props[p.name]["type"].as_str().unwrap();
                assert!(["string", "number", "integer", "boolean", "array", "object"].contains(&ty), "{}.{}", c.name, p.name);
                if ty == "array" {
                    assert!(props[p.name]["items"]["type"].is_string(), "{}.{} needs items", c.name, p.name);
                }
                assert!(!p.summary.is_empty());
            }
            for q in s["required"].as_array().unwrap() {
                assert!(props.contains_key(q.as_str().unwrap()), "{}: required {q} not a property", c.name);
            }
            let mut pn: Vec<&str> = c.params.iter().map(|p| p.name).collect();
            pn.sort();
            let m = pn.len();
            pn.dedup();
            assert_eq!(pn.len(), m, "{}: duplicate params", c.name);
        }
        let t = tools();
        assert_eq!(t.as_array().unwrap().len(), n);
        assert_eq!(info("set_symbol")["kind"], "session");
        assert_eq!(info("get_bars")["kind"], "data");
        assert_eq!(info("screenshot")["kind"], "shell");
        // What the person alone controls isn't reachable.
        for c in &r {
            assert!(!c.name.contains("control") && (!c.name.contains("broker") || c.name == "disconnect_broker") && !c.name.contains("key"), "{}", c.name);
        }
    }

    #[test]
    fn helpers() {
        let _state = crate::test_state();
        assert_eq!(parse_interval("daily"), Some(Interval::D1));
        assert_eq!(parse_interval("1W"), Some(Interval::W1));
        assert_eq!(parse_interval("15m"), Some(Interval::M15));
        assert_eq!(parse_interval("4H"), Some(Interval::H4));
        assert_eq!(parse_time(&json!("2024-03-01")), Some(1_709_251_200.0));
        assert_eq!(parse_time(&json!("2024-03-01T12:30:00Z")), Some(1_709_251_200.0 + 45_000.0));
        assert_eq!(iso(1_709_251_200.0 + 45_000.0), "2024-03-01T12:30:00Z");
        assert_eq!(study_kind("rsi").map(|k| k.short()), Some("RSI"));
    }
    /// Several commands through the control layer on a demo chart, with undo. One test, since the undo history is
    /// shared by the process.
    /// What every shell answers without the Mac's state: reset_colors, an indicator pane's stretch, the lock, and a
    /// chart of the grid other than the active one (its own session, undone by the shell with `restore`).
    #[test]
    fn options_every_shell_has() {
        let _state = crate::test_state();
        clear_undo();
        let mut s = Session::new(false);
        s.set_bars(session::demo_bars(600, 42, s.interval));
        let state = json!({"watchlists": "", "layouts": "", "portfolios": "", "demo": true, "grid": {"active": 0, "cells": 2}});
        let go = |s: &mut Session, state: &Value, c: &str, a: Value| run(Some(s), &json!({"command": c, "args": a, "state": state}));

        let r = go(&mut s, &state, "add_indicator", json!({"name": "rsi", "color": "#112233"}));
        let id = r["result"]["id"].as_str().unwrap().to_string();
        go(&mut s, &state, "set_chart_style", json!({"style": {"upBody": "#010203"}}));
        let r = go(&mut s, &state, "set_theme", json!({"reset_colors": true}));
        assert_eq!((r["ok"].clone(), r["mutates"].clone()), (json!(true), json!(true)), "{r}");
        assert_eq!(s.chart.style.up_body, chartizer_core::theme::ChartStyle::default().up_body);
        assert_ne!(s.studies[0].study.color, "#112233");

        let r = go(&mut s, &state, "set_price_scale", json!({"indicator": id, "stretch": 2.0}));
        assert_eq!(r["ok"], true, "{r}");
        let r = go(&mut s, &state, "set_toggles", json!({"locked": true}));
        assert_eq!(r["result"]["locked"], true, "{r}");
        assert!(s.locked);

        // Chart 2 while chart 1 is active: refused on the active chart's session, run by the shell on chart 2's.
        let r = go(&mut s, &state, "set_price_scale", json!({"chart": 2, "stretch": 2.0}));
        assert_eq!(r["error"], "Chart 2 isn't the active chart here: select_chart 2 first");
        let mut other = Session::new(false);
        other.set_bars(session::demo_bars(600, 7, other.interval));
        let was = other.chart.manual_range;
        let depth = undo_depth();
        let cell = json!({"watchlists": "", "layouts": "", "portfolios": "", "demo": true, "grid": {"active": 1, "cells": 2}, "shellUndo": true, "withSnapshot": true});
        let r = go(&mut other, &cell, "set_price_scale", json!({"chart": 2, "stretch": 2.0}));
        assert_eq!((r["ok"].clone(), r["mutates"].clone()), (json!(true), json!(true)), "{r}");
        assert_ne!(other.chart.manual_range, was);
        assert_eq!(undo_depth(), depth, "the shell keeps this step");
        go(&mut other, &cell, "restore", json!({"snapshot": r["before"]}));
        assert_eq!(other.chart.manual_range, was);
    }

    #[test]
    fn round_trip() {
        let _state = crate::test_state();
        clear_undo();
        let mut s = Session::new(false);
        s.set_bars(session::demo_bars(600, 42, s.interval));
        let wl = WatchlistFile { version: 1, watchlists: watchlist::defaults("L1".into()), selected_list_id: Some("L1".into()) }.to_json();
        let mut state = json!({"watchlists": wl, "layouts": "", "portfolios": "", "demo": true});
        let go = |s: &mut Session, state: &Value, c: &str, a: Value| run(Some(s), &json!({"command": c, "args": a, "state": state}));

        let r = go(&mut s, &state, "set_symbol", json!({"symbol": "aapl"}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["mutates"], true);
        assert_eq!(r["changes"]["reload"], true);
        assert_eq!(s.symbol, "AAPL");
        assert_eq!(r["result"], "ok");
        let r = go(&mut s, &state, "add_indicator", json!({"name": "rsi", "params": {"length": 7}, "color": "#112233"}));
        assert_eq!(r["result"]["short"], "RSI", "{r}");
        assert_eq!(r["result"]["params"]["Length"], 7.0);
        assert_eq!(r["result"]["levels"], json!([30.0, 50.0, 70.0]));
        assert_eq!(r["result"]["has_my_default"], false);
        assert_eq!(r["result"]["color"], "#112233");
        let id = r["result"]["id"].as_str().unwrap().to_string();
        let r = go(&mut s, &state, "update_indicator", json!({"id": "RSI", "params": {"Length": 9}, "visible": false}));
        assert_eq!(r["result"]["id"], id.as_str());
        assert_eq!(r["result"]["params"]["Length"], 9.0);
        assert!(s.prefs.is_hidden(&format!("st:{id}")), "hidden as a series, as the legend's eye does");
        let r = go(&mut s, &state, "set_timeframe", json!({"timeframe": "daily"}));
        assert_eq!(r["result"], "D");
        let r = go(&mut s, &state, "set_chart_type", json!({"type": "line"}));
        assert_eq!(r["ok"], true, "{r}");
        let r = go(&mut s, &state, "set_chart_type", json!({"type": "nope"}));
        assert_eq!(r["ok"], false);
        assert_eq!(r["mutates"], false, "a failed command leaves no undo step");

        // Drawings, by time and price.
        let t0 = s.chart.bars[500].time;
        let r = go(&mut s, &state, "add_drawing", json!({"tool": "Trend line", "points": [{"time": t0, "price": 100}, {"time": iso(t0 + 86_400.0 * 20.0), "price": 110}]}));
        assert_eq!(r["ok"], true, "{r}");
        let r = go(&mut s, &state, "list_drawings", json!({}));
        assert_eq!(r["result"].as_array().unwrap().len(), 1, "{r}");
        assert_eq!(r["mutates"], false);
        assert_eq!(s.settings_json()["drawings"]["AAPL"].as_array().unwrap().len(), 1, "saved with the chart's settings");

        // Files the shell keeps come back as new text.
        let r = go(&mut s, &state, "watchlist_add", json!({"symbol": "intc", "section": "stocks"}));
        assert_eq!(r["ok"], true, "{r}");
        let new_wl = r["changes"]["watchlists"].as_str().unwrap().to_string();
        assert!(new_wl.contains("\"INTC\""));
        state["watchlists"] = json!(new_wl);
        state["grid"]["snapshot"] = json!({"cells": [{}, {}]});
        let r = go(&mut s, &state, "save_layout", json!({"name": "Agent"}));
        assert_eq!(serde_json::from_str::<Value>(r["changes"]["layouts"].as_str().unwrap()).unwrap()["layouts"][0]["grid"]["cells"].as_array().map(Vec::len), Some(2), "every chart of the grid");
        // The first layout ever, undone: an empty file the shells can read, not empty text.
        let mut saved = state.clone();
        saved["layouts"] = r["changes"]["layouts"].clone();
        let back = go(&mut s, &saved, "undo", json!({}));
        let text = back["changes"]["layouts"].as_str().unwrap_or("none");
        assert_eq!(serde_json::from_str::<Value>(text).expect("JSON")["layouts"], json!([]), "{back}");
        let r = go(&mut s, &state, "save_layout", json!({"name": "Agent"}));
        let layouts = r["changes"]["layouts"].as_str().unwrap().to_string();
        state["layouts"] = json!(layouts);
        let r = go(&mut s, &state, "list_layouts", json!({}));
        assert_eq!(r["result"]["layouts"][1]["name"], "Agent", "{r}");
        let r = go(&mut s, &state, "load_layout", json!({"name": "default"}));
        assert_eq!(r["changes"]["applyLayout"]["name"], "Default", "{r}");
        let r = go(&mut s, &state, "create_portfolio", json!({"name": "Agent Mix", "holdings": [{"symbol": "SPY", "weight": 60}, {"symbol": "TLT", "weight": 40}]}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["result"]["symbol"], "PF:AGENT_MIX");
        assert_eq!(r["result"]["holdings"].as_array().unwrap().len(), 2, "{r}");
        state["portfolios"] = r["changes"]["portfolios"].clone();

        // Settings in the core.
        let r = go(&mut s, &state, "set_appearance", json!({"mode": "dark"}));
        assert_eq!(r["changes"]["prefs"], true);
        assert!(s.is_dark());
        let r = go(&mut s, &state, "set_time_zone", json!({"zone": "Europe/London"}));
        assert_eq!(r["result"]["zone"], "Europe/London", "{r}");
        let st = go(&mut s, &state, "get_state", json!({}));
        assert_eq!(st["result"]["symbol"], "AAPL");
        assert_eq!(st["result"]["timeframe"], "D");
        assert_eq!(st["result"]["watchlist"]["symbols"].as_array().unwrap().iter().filter(|x| *x == "INTC").count(), 1);
        assert_eq!(st["result"]["portfolios"], json!(["PF:AGENT_MIX"]));

        // Undo walks back, files included.
        let u = go(&mut s, &state, "undo", json!({}));
        assert_eq!(s.prefs.time_zone, "exchange", "{u}");
        let u = go(&mut s, &state, "undo", json!({}));
        assert!(!s.is_dark(), "{u}");
        let u = go(&mut s, &state, "undo", json!({}));
        assert_eq!(u["changes"]["portfolios"], "[]", "{u}");
        for _ in 0..3 {
            go(&mut s, &state, "undo", json!({}));
        }
        let u = go(&mut s, &state, "undo", json!({}));
        assert_eq!(u["changes"]["watchlists"].as_str(), Some(wl.as_str()), "{u}");
        while go(&mut s, &state, "undo", json!({}))["ok"] == true {}
        assert_eq!(s.symbol, "SPY");
        assert!(s.studies.is_empty());
        assert_eq!(s.chart.style.kind, ChartStyle::default().kind);

        // Data commands run without a chart.
        let r = run(None, &json!({"command": "get_bars", "args": {"symbol": "SPY", "timeframe": "D", "count": 5}, "state": {"demo": true}}));
        assert_eq!(r["result"]["c"].as_array().unwrap().len(), 5, "{r}");
        let r = run(None, &json!({"command": "get_greeks", "args": {"type": "call", "strike": 100, "spot": 100, "days": 30, "iv": 20}, "state": {"demo": true}}));
        assert_eq!(r["result"]["rate"], 0.04, "{r}");
        assert!((r["result"]["delta"].as_f64().unwrap() - 0.53).abs() < 0.03, "{r}");
        let r = run(None, &json!({"command": "get_option_chain", "args": {"symbol": "SPY", "strikes": 3}, "state": {"demo": true}}));
        assert_eq!(r["ok"], true, "{r}");
        // get_payoff reads the builder's strategy (build_strategy sets it).
        let r = run(None, &json!({"command": "build_strategy", "args": {"symbol": "SPY", "preset": "Iron Condor", "open": false}, "state": {"demo": true}}));
        assert_eq!(r["ok"], true, "{r}");
        let r = run(None, &json!({"command": "get_payoff", "args": {"points": 5, "days_forward": 3}, "state": {"demo": true}}));
        assert_eq!(r["result"]["legs"].as_array().unwrap().len(), 4, "{r}");
        assert_eq!(r["result"]["days_forward"], 3.0, "{r}");
        assert!(r["result"]["max_profit"].is_number(), "{r}");
        // A shell whose Options window keeps the strategy (the Mac) sends it and takes the builder back.
        let window = json!({"strategy": {"name": "Mine", "symbol": "SPY", "multiplier": 100.0, "model": "bsm", "rate": 0.04, "yield": 0.0, "view": null,
            "legs": [{"kind": "C", "quantity": 1, "strike": 500.0, "expiry": 4102444800.0, "price": 2.0, "iv": 0.2}]}, "spot": 500.0, "daysForward": 2.0, "ivShift": 0.0});
        let r = run(None, &json!({"command": "remove_option_leg", "args": {"all": true}, "state": {"demo": true, "builder": window}}));
        assert_eq!((r["result"]["name"].clone(), r["result"]["days_forward"].clone(), r["result"]["legs"].clone()), (json!("Mine"), json!(2.0), json!([])), "{r}");
        assert_eq!(r["changes"]["builder"]["strategy"]["legs"], json!([]), "{r}");
        let r = run(None, &json!({"command": "get_payoff", "args": {}, "state": {"demo": true, "builder": null}}));
        assert_eq!((r["result"]["symbol"].clone(), r["changes"]["builder"]["spot"].clone()), (json!(""), json!(0.0)), "no window strategy: none in the builder: {r}");
        let r = run(None, &json!({"command": "get_option_chain", "args": {"symbol": "SPY", "strikes": 1}, "state": {"demo": true}}));
        assert_eq!(r["result"]["strikes"].as_array().map(Vec::len), Some(3), "{r}");
        assert!(r["result"]["strikes"][1]["call"]["contract"].is_string() && r["result"]["expiry"].as_str().is_some_and(|d| d.len() == 10), "{r}");
        let r = run(None, &json!({"command": "get_option_expiries", "args": {"symbol": "SPY"}, "state": {"demo": true}}));
        assert!(r["result"]["expiries"][0]["date"].is_string() && r["result"]["expiries"][0]["days"].is_number(), "{r}");
        let r = run(None, &json!({"command": "get_payoff", "args": {"preset": "Straddle"}}));
        assert_eq!(r["error"], "get_payoff doesn't take preset; it takes: days_forward, iv_change, points");
        assert_eq!(run(None, &json!({"command": "set_symbol", "args": {"symbol": "X"}}))["ok"], false);
        assert_eq!(run(None, &json!({"command": "screenshot"}))["shell"], true);
        assert_eq!(run(None, &json!({"command": "list"}))["result"].as_array().unwrap().len(), registry().len());
    }
}


// MARK: - Scale, visibility, timeframes, profiles

/// The auto-fitted price range of the chart as drawn now.
fn fitted_range(s: &mut Session) -> Option<(f64, f64)> {
    let (auto, manual) = (s.chart.options.auto_scale, s.chart.manual_range);
    s.chart.options.auto_scale = true;
    let plot = s.chart.plot_rect(s.size.0, s.size.1);
    let r = s.chart.frame(plot).map(|f| (f.lo, f.hi));
    s.chart.options.auto_scale = auto;
    s.chart.manual_range = manual;
    r
}

fn price_scale_json(s: &mut Session) -> Value {
    let fit = fitted_range(s);
    let (stretch, shift) = match (s.chart.options.auto_scale, s.chart.manual_range, fit) {
        (false, Some((lo, hi)), Some((a, b))) if b > a => {
            let h = b - a;
            (json!((hi - lo) / h), json!(((hi + lo) / 2.0 - (a + b) / 2.0) / h))
        }
        _ => (Value::Null, Value::Null),
    };
    json!({"auto": s.chart.options.auto_scale, "stretch": stretch, "shift": shift})
}

fn chart_extra(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    match name {
        "get_price_scale" => Ok(price_scale_json(ctx.s()?)),
        "set_price_scale" => {
            let s = ctx.s()?;
            if a.bool("auto") == Some(true) {
                s.set_auto_scale(true);
            } else if let Some(k) = a.f64("stretch") {
                let fit = fitted_range(s).ok_or("No bars on the chart yet")?;
                let ps = chartizer_core::theme::PriceScale { stretch: k.clamp(0.05, 20.0), shift: a.f64("shift").unwrap_or(0.0) };
                s.chart.manual_range = Some(ps.apply(fit.0, fit.1));
                s.chart.options.auto_scale = false;
            } else if a.bool("auto") == Some(false) {
                s.set_auto_scale(false);
            } else {
                return Err("Give auto: true, or a stretch".into());
            }
            let r = price_scale_json(s);
            ctx.chart_changed();
            Ok(r)
        }
        "set_visibility" => {
            let k = a.need("key")?;
            let v = a.bool("visible").unwrap_or(true);
            let s = ctx.s()?;
            if !(k == "volume" || k == "ma" || k.starts_with("ma:") || k.starts_with("st:") || k.starts_with("cmp:")) {
                return Err(format!("Unknown series {k}: use volume, ma, ma:<id>, st:<indicator id> or cmp:<symbol>"));
            }
            s.prefs.set_hidden(&k, !v);
            s.recompute();
            ctx.prefs_changed();
            ctx.chart_changed();
            Ok(json!({"key": k, "visible": v}))
        }
        "get_volume_profile" => {
            let s = ctx.s()?;
            let id = find_study(s, &a.need("id")?)?;
            let kind = s.studies.iter().find(|x| x.id == id).map(|x| x.study.kind);
            if !matches!(kind, Some(StudyKind::VpFixed | StudyKind::VpVisible)) {
                return Err(format!("{} is not a volume profile", kind.map(|k| k.name()).unwrap_or("?")));
            }
            if s.chart.bars.is_empty() {
                return Err("No bars on the chart yet".into());
            }
            let mut v = s.volume_profile_json(Some(&id));
            let mut one = v.as_array_mut().and_then(|x| x.pop()).unwrap_or(Value::Null);
            // Visible range between from and to (default: the last 150 bars), as the Mac reads it.
            if kind == Some(StudyKind::VpVisible) && (a.str("from").is_some() || a.str("to").is_some()) {
                let rec = s.studies.iter().find(|x| x.id == id).unwrap();
                let (rows, va) = (rec.study.p(0) as i64, rec.study.p(1));
                let bars = &s.chart.bars;
                let from = a.str("from").and_then(|f| parse_time(&json!(f))).unwrap_or(bars[bars.len().saturating_sub(150)].time);
                let to = a.str("to").and_then(|t| parse_time(&json!(t)));
                one["profiles"] = json!(chartizer_core::volume_profile::build(bars, rows, va, Some(from), to)
                    .map(|p| vec![json!({"start": p.start, "end": p.end, "poc": p.poc_price(), "vah": p.vah(), "val": p.val(), "high": p.high(), "low": p.lo, "volume": p.total(),
                        "rows": p.rows.iter().enumerate().map(|(k, r)| json!({"from": p.price(k as f64), "to": p.price(k as f64 + 1.0), "up": r.up, "down": r.down})).collect::<Vec<_>>()})])
                    .unwrap_or_default());
            }
            let count = a.f64("count").map(|c| c.max(1.0) as usize).unwrap_or(1);
            let rows = a.bool("rows").unwrap_or(true);
            if let Some(ps) = one["profiles"].as_array_mut() {
                let keep = ps.len().saturating_sub(count);
                ps.drain(..keep);
                for p in ps.iter_mut() {
                    for k in ["start", "end"] {
                        if let Some(t) = p[k].as_f64() {
                            p[k] = json!(iso(t));
                        }
                    }
                    if !rows {
                        if let Some(o) = p.as_object_mut() {
                            o.remove("rows");
                        }
                    }
                }
            }
            Ok(one)
        }
        _ => Err(format!("Unknown command {name}")),
    }
}

/// Name, exchange, kind and (futures) contract month of a symbol (Control.swift describe).
fn describe(sym: &str) -> Value {
    use chartizer_core::names;
    let now = names::now();
    let mut out = json!({"symbol": sym, "display": chartizer_core::symbols::display(sym), "kind": chartizer_core::search::instrument_kind(sym, now)});
    if let Some((n, e, m)) = names::describe(sym, now) {
        out["name"] = json!(n);
        out["exchange"] = json!(e);
        out["contract_month"] = json!(m);
    }
    // What the symbol is, and each source's symbol for it by its rules ("lookup" where the source needs its own id).
    if let Some(i) = chartizer_core::instrument::Instrument::parse(sym, now) {
        let mut ij = crate::swift_pure::inst_json(&i);
        if let Some(k) = i.strike {
            ij["strike"] = json!(k);
        }
        out["instrument"] = ij;
        let ps: Map<String, Value> = chartizer_core::instrument::translators()
            .iter()
            .map(|t| (t.provider().to_string(), t.symbol(&i, now).map(Value::String).unwrap_or(if t.needs_lookup(&i) { json!("lookup") } else { Value::Null })))
            .collect();
        out["provider_symbols"] = Value::Object(ps);
    }
    if chartizer_core::symbols::crypto_product(sym).is_some() {
        out["crypto_market"] = chartizer_data::crypto::pair(sym).map(|p| json!({"symbol": p.symbol(), "exchange": p.venue.title(), "perpetual": p.perp})).unwrap_or(Value::Null);
        if let Some(b) = chartizer_data::crypto::bar_sources(sym) {
            out["bar_sources"] = b;
        }
        out["crypto_feed_choice"] = json!(chartizer_data::crypto::feed(sym).unwrap_or_else(|| "default".into()));
    }
    if let Some(f) = names::futures(sym, now) {
        out["futures_root"] = json!(f.root);
        out["contract_month"] = json!(f.month.clone().unwrap_or_else(|| "front month".into()));
        out["data_symbol"] = json!(chartizer_core::symbols::yahoo(sym, now));
    }
    out
}

// MARK: - Custom themes

fn theme_info(t: &chartizer_core::theme::CustomTheme) -> Value {
    json!({"id": t.id, "name": t.name, "light": t.light.colors(), "dark": t.dark.colors(), "monospaced": t.light.monospaced})
}

fn theme_cmd(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::theme::{custom, edit_custom};
    let find = |a: &Args| -> Result<String, String> {
        let k = a.need("theme")?;
        custom().theme(&k).map(|t| t.id.clone()).ok_or_else(|| format!("No custom theme {k}; list_themes shows them (custom: true)"))
    };
    let colors = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let r = match name {
        "get_theme" => return Ok(theme_info(custom().theme(&find(a)?).ok_or("No such theme")?)),
        "export_theme" => return custom().export(&find(a)?).map(Value::String).ok_or_else(|| "No such theme".into()),
        "create_theme" => {
            let from = a.str("from").unwrap_or_else(|| {
                let s = ctx.s.as_ref().map(|s| s.prefs.light_theme.clone()).unwrap_or_default();
                theme::families().iter().find(|f| f.light == s).map(|f| f.id.clone()).unwrap_or_else(|| "paper".into())
            });
            let t = edit_custom(|c| c.create(&a.str("name").unwrap_or_else(|| "My Theme".into()), &from));
            let mut ignored = vec![];
            for (dark, k) in [(false, "light"), (true, "dark")] {
                let m = colors(&a.0[k]);
                if !m.is_empty() {
                    if let Err(e) = edit_custom(|c| c.set_colors(&t.id, dark, &m)) {
                        ignored.push(e);
                    }
                }
            }
            let t = custom().theme(&t.id).cloned().ok_or("Theme lost")?;
            pick_theme(ctx, &t)?;
            let mut out = theme_info(&t);
            if !ignored.is_empty() {
                out["ignored"] = json!(ignored);
            }
            out
        }
        "update_theme" => {
            let id = find(a)?;
            if let Some(n) = a.str("name").filter(|n| !n.trim().is_empty()) {
                edit_custom(|c| c.rename(&id, &n));
            }
            let mut ignored = vec![];
            for (dark, k) in [(false, "light"), (true, "dark")] {
                let m = colors(&a.0[k]);
                if !m.is_empty() {
                    if let Err(e) = edit_custom(|c| c.set_colors(&id, dark, &m)) {
                        ignored.push(e);
                    }
                }
            }
            if let Some(m) = a.bool("monospaced") {
                edit_custom(|c| {
                    c.set_monospaced(&id, false, m);
                    c.set_monospaced(&id, true, m)
                });
            }
            let mut out = theme_info(custom().theme(&id).ok_or("No such theme")?);
            if !ignored.is_empty() {
                out["ignored"] = json!(ignored);
            }
            out
        }
        "delete_theme" => {
            let id = find(a)?;
            edit_custom(|c| c.delete(&id));
            json!(theme::all_families_json().iter().filter_map(|f| f["name"].as_str().map(str::to_string)).collect::<Vec<_>>())
        }
        "import_theme" => {
            let t = edit_custom(|c| c.import(&a.need("json")?))?;
            pick_theme(ctx, &t)?;
            theme_info(&t)
        }
        _ => return Err(format!("Unknown command {name}")),
    };
    // The chart re-reads its theme (a deleted one falls back to Paper); the shell saves themes.json.
    if let Ok(s) = ctx.s() {
        s.apply_prefs(&json!({}));
    }
    ctx.changes.insert("themes".into(), json!(custom().to_json()));
    ctx.prefs_changed();
    ctx.chart_changed();
    Ok(r)
}

/// Uses a custom theme for both modes (as picking its family in the style settings).
fn pick_theme(ctx: &mut Ctx, t: &chartizer_core::theme::CustomTheme) -> Result<(), String> {
    let s = ctx.s()?;
    s.apply_prefs(&json!({"lightTheme": t.light.id, "darkTheme": t.dark.id}));
    Ok(())
}

// MARK: - Sync

fn sync_cmd(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let dir = ctx.state["localDir"].as_str().filter(|d| !d.is_empty()).ok_or("The app didn't say where its settings live")?.to_string();
    let r = match name {
        "sync_status" => crate::sync_call::call(&json!({"fn": "syncStatus", "localDir": dir})),
        "set_sync_enabled" => {
            let on = a.bool("enabled").ok_or("Give enabled: true or false")?;
            let st = crate::sync_call::call(&json!({"fn": "syncSet", "localDir": dir, "enabled": on}));
            ctx.changes.insert("sync".into(), json!({"enabled": on}));
            st
        }
        "sync_now" => {
            let st = crate::sync_call::call(&json!({"fn": "syncStatus", "localDir": dir}));
            if st["enabled"] != json!(true) {
                return Err("Sync is off (set_sync_enabled)".into());
            }
            if st["folder"].is_null() {
                return Err("No sync folder picked yet (Settings > Sync)".into());
            }
            let r = crate::sync_call::call(&json!({"fn": "syncNow", "localDir": dir}));
            // Files another device changed: the shell reads them again.
            ctx.changes.insert("sync".into(), json!({"reload": r["reload"].clone()}));
            r
        }
        _ => return Err(format!("Unknown command {name}")),
    };
    if r["error"].is_string() && r["state"] == "error" {
        return Err(r["error"].as_str().unwrap_or("Sync failed").to_string());
    }
    Ok(r)
}

// MARK: - Chart grid (the shell applies it through its own grid path)

fn grid_cmd(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::layouts::{GridPreset, MAX_CELLS};
    let grid = &ctx.state["grid"];
    let cur = GridPreset::from_json(&grid["preset"]).unwrap_or_else(GridPreset::single);
    match name {
        "set_grid" => {
            let p = if let Some(g) = a.0["groups"].as_array().filter(|g| !g.is_empty()) {
                let groups: Vec<usize> = g.iter().map(|x| x.as_f64().unwrap_or(1.0).max(1.0) as usize).collect();
                GridPreset::new(&groups, a.bool("columns").unwrap_or(false))
            } else {
                let rows = a.f64("rows").unwrap_or(1.0).max(1.0) as usize;
                let cols = a.f64("cols").unwrap_or(1.0).max(1.0) as usize;
                GridPreset::custom(rows, cols)
            };
            if p.count() > MAX_CELLS {
                return Err(format!("Up to {MAX_CELLS} charts"));
            }
            ctx.changes.insert("grid".into(), json!({"preset": p.to_json()}));
            Ok(json!({"grid": p.name(), "charts": p.count(), "preset": p.to_json()}))
        }
        "select_chart" => {
            let n = a.f64("chart").ok_or("Give chart (a number from 1)")? as usize;
            if n < 1 || n > cur.count() {
                return Err(chartizer_core::words::counted("noChartN", n, cur.count()));
            }
            ctx.changes.insert("grid".into(), json!({"select": n - 1}));
            Ok(json!({"grid": cur.name(), "charts": cur.count(), "active": n}))
        }
        "set_chart_sync" => {
            let mut y = grid["sync"].clone();
            if !y.is_object() {
                y = json!({"symbol": false, "interval": false, "crosshair": true, "time": false});
            }
            for (k, key) in [("symbol", "symbol"), ("timeframe", "interval"), ("crosshair", "crosshair"), ("time", "time")] {
                if let Some(b) = a.bool(k) {
                    y[key] = json!(b);
                }
            }
            ctx.changes.insert("grid".into(), json!({"sync": y.clone()}));
            Ok(json!({"grid": cur.name(), "sync": y}))
        }
        _ => Err(format!("Unknown command {name}")),
    }
}

/// list_contracts' answer: a future's contract menu, or why the symbol has none.
pub(crate) fn contracts_of(sym: &str) -> Result<Value, String> {
    let v = chartizer_core::futures::contract_choices_json(sym, chartizer_core::names::now());
    if v["choices"].as_array().is_some_and(|c| c.is_empty()) {
        return Err(format!("{} isn't a future with other contracts to switch to (try GC1!, CL2!, ESH27, USOIL)", sym.trim()));
    }
    Ok(v)
}

/// A `get_quotes` entry: the price and the day's change, and the pre-market / after-hours / overnight price when the
/// quote has one (`extended`: price, label "pre" / "post" / "night", the move against the day's close, the session).
fn quote_answer(q: &chartizer_data::Quote) -> Value {
    let mut v = json!({"price": q.price, "previous_close": q.previous_close, "change": q.change(), "change_percent": q.change_percent()});
    if let (Some(e), Some(l)) = (q.ext, q.ext_label) {
        let pc = if q.price != 0.0 { (e - q.price) / q.price * 100.0 } else { 0.0 };
        v["extended"] = json!({"price": e, "label": l, "change_percent": pc, "session": q.session});
    }
    v
}
