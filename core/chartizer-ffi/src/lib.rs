//! C ABI for the shells that aren't written in Rust (Windows: C#, Android: Kotlin). A chart is an opaque handle;
//! strings cross as UTF-8, and every string returned must be released with `cz_free`. Data calls block: call them
//! off the UI thread. Handles aren't thread-safe; the shells serialize access to each one.
//!
//! Flags are ints (0 / 1), not C `bool`, so every caller's marshaling (P/Invoke, JNA) agrees on their size.
//! JSON shapes: the draw list is `session::ops_json`; quotes are `{"SPY":[price, previousClose], …}`.

use chartizer_core::session::{self, Session};
use chartizer_core::watchlist::{self, WatchlistFile};
use std::ffi::{c_char, CStr, CString};

pub mod broker_call;
pub mod control;
pub mod fred_call;
mod grid_call;
pub mod load;
mod swift_broker;
mod swift_call;
mod swift_chart;
mod swift_fast;
mod swift_files;
mod swift_prefs;
mod swift_pure;
mod swift_data;
mod swift_crypto;
mod swift_feeds;
mod options_call;
mod sync_call;

fn s(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn out(v: String) -> *mut c_char {
    CString::new(v.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

/// The chart handles `cz_chart_new` gave out and `cz_chart_free` hasn't taken back. A call on any other handle (null, or
/// one freed while a shell's background load still held it) does nothing instead of reading freed memory; freeing a
/// handle twice does nothing too. The shells still serialize the calls on one handle (and free it under that lock).
static LIVE: std::sync::Mutex<std::collections::BTreeSet<usize>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Tests run in parallel, and the allocator hands a freed chart's address to the next one: a test that checks a
/// freed handle stays dead holds this for writing so no other test's chart lands on that address meanwhile.
#[cfg(test)]
pub(crate) static NEW_CHARTS: std::sync::RwLock<()> = std::sync::RwLock::new(());

pub(crate) fn live(h: *mut Session) -> bool {
    !h.is_null() && LIVE.lock().map(|l| l.contains(&(h as usize))).unwrap_or(false)
}

fn with<R>(h: *mut Session, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    if !live(h) {
        return None;
    }
    Some(f(unsafe { &mut *h }))
}

#[no_mangle]
pub extern "C" fn cz_free(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}

#[no_mangle]
pub extern "C" fn cz_chart_new(dark: i32) -> *mut Session {
    #[cfg(test)]
    let _no_new_chart_at_a_freed_address = NEW_CHARTS.read();
    let h = Box::into_raw(Box::new(Session::new(dark != 0)));
    if let Ok(mut l) = LIVE.lock() {
        l.insert(h as usize);
    }
    h
}

#[no_mangle]
pub extern "C" fn cz_chart_free(h: *mut Session) {
    let was_live = !h.is_null() && LIVE.lock().map(|mut l| l.remove(&(h as usize))).unwrap_or(false);
    if was_live {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// A window's chart as its handle.
struct Handle(*mut Session);

impl Handle {
    fn s(&self) -> &mut Session {
        // Only made of live handles (`cz_window`), used on the caller's thread.
        unsafe { &mut *self.0 }
    }
}

impl chartizer_core::window::ChartCell for Handle {
    fn symbol(&self) -> String {
        self.s().symbol.clone()
    }
    fn set_symbol(&mut self, symbol: &str) {
        self.s().set_symbol(symbol);
    }
    fn interval(&self) -> chartizer_core::model::Interval {
        self.s().interval
    }
    fn set_interval(&mut self, interval: chartizer_core::model::Interval) {
        self.s().interval = interval;
    }
    fn setup(&self) -> serde_json::Value {
        self.s().setup()
    }
    fn restore(&mut self, layout: &serde_json::Value) {
        self.s().restore(layout);
    }
    fn set_extended_hours(&mut self, on: bool) {
        self.s().set_extended_hours(on);
    }
    fn incomplete(&self) -> bool {
        self.s().incomplete()
    }
    fn copy(&self) -> Handle {
        let h = cz_chart_new(0);
        let new = Handle(h);
        *new.s() = self.s().copy();
        new
    }
}

/// A window's edit or read (window.rs `Window::call`) on its charts: `charts` holds their handles (room for 32) and `n`
/// how many; both come back as the edit left them. The core makes and frees the charts that come and go: forget a
/// handle that is no longer among them.
///
/// # Safety
/// `charts` points to 32 handles, `n` to an int, `request` is a C string.
#[no_mangle]
pub unsafe extern "C" fn cz_window(charts: *mut *mut Session, n: *mut i32, request: *const c_char) -> *mut c_char {
    use chartizer_core::layouts::MAX_CELLS;
    if charts.is_null() || n.is_null() || request.is_null() {
        return out(String::new());
    }
    let v: serde_json::Value = serde_json::from_str(&CStr::from_ptr(request).to_string_lossy()).unwrap_or_default();
    let before: Vec<*mut Session> = (0..(*n).clamp(0, MAX_CELLS as i32) as usize).map(|k| *charts.add(k)).collect();
    if !before.iter().all(|h| live(*h)) {
        return out(serde_json::json!({"error": "a chart is gone"}).to_string());
    }
    let mut cells: Vec<Handle> = before.iter().map(|h| Handle(*h)).collect();
    let r = chartizer_core::window::Window::call(&mut cells, &v);
    before.iter().filter(|h| !cells.iter().any(|c| c.0 == **h)).for_each(|h| cz_chart_free(*h));
    cells.iter().enumerate().for_each(|(k, c)| *charts.add(k) = c.0);
    *n = cells.len() as i32;
    out(r.to_string())
}

#[no_mangle]
pub extern "C" fn cz_chart_set_dark(h: *mut Session, dark: i32) {
    with(h, |c| c.set_dark(dark != 0));
}

#[no_mangle]
pub extern "C" fn cz_chart_symbol(h: *mut Session) -> *mut c_char {
    out(with(h, |c| c.symbol.clone()).unwrap_or_default())
}

#[no_mangle]
pub extern "C" fn cz_chart_interval(h: *mut Session) -> *mut c_char {
    out(with(h, |c| c.interval.name().to_string()).unwrap_or_default())
}

#[no_mangle]
pub extern "C" fn cz_chart_set_studies(h: *mut Session, shorts: *const c_char) {
    let v = s(shorts);
    with(h, |c| c.set_studies(&v));
}

/// The crosshair at (x, y); negative x hides it.
#[no_mangle]
pub extern "C" fn cz_chart_hover(h: *mut Session, x: f64, y: f64) {
    with(h, |c| c.chart.hover = if x < 0.0 { None } else { Some((x, y)) });
}

/// Keeps the charts of a grid in step before they are drawn (session.rs `sync_grid`): `charts` are the `n` handles in the
/// grid's order. Answers the time under the pointer the others show, or NaN.
///
/// # Safety
/// `charts` points to `n` handles.
#[no_mangle]
pub unsafe extern "C" fn cz_grid_sync(charts: *const *mut Session, n: usize, active: usize, crosshair: i32, time: i32) -> f64 {
    if charts.is_null() || n == 0 {
        return f64::NAN;
    }
    let mut list: Vec<*mut Session> = std::slice::from_raw_parts(charts, n).to_vec();
    if !list.iter().all(|h| live(*h)) || (1..n).any(|i| list[..i].contains(&list[i])) {
        return f64::NAN;
    }
    let mut refs: Vec<&mut Session> = list.iter_mut().map(|h| &mut **h).collect();
    chartizer_core::session::sync_grid(&mut refs, active, crosshair != 0, time != 0).unwrap_or(f64::NAN)
}

/// A JSON command for the chart (`Session::command`: indicators, their settings, moving averages, saved settings);
/// returns the JSON answer.
#[no_mangle]
pub extern "C" fn cz_chart_command(h: *mut Session, json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<serde_json::Value>(&s(json)).unwrap_or_default();
    out(with(h, |c| {
        // A load's first and last step (load.rs).
        if v["cmd"] == "loadPlan" {
            return load::plan(c, &v).to_string();
        }
        if v["cmd"] == "loadTake" {
            return load::take(c, &v).to_string();
        }
        // What "fetchExtras" fetched off the UI thread.
        if v["cmd"] == "takeExtras" {
            let e = v["ticket"].as_u64().and_then(|t| HELD_EXTRAS.lock().ok()?.remove(&t));
            let ok = e.is_some();
            e.into_iter().for_each(|e| c.set_extras(e));
            return serde_json::json!({"ok": ok}).to_string();
        }
        c.command(&v).to_string()
    })
    .unwrap_or_else(|| r#"{"error":"busy"}"#.into()))
}

/// AI control (see `control`): `{"command","args","state"}` on the live chart `h` (null for `data` commands run off the
/// UI thread); returns `{"ok","result"|"error","mutates","changes"}`. `{"command":"list"}` gives the MCP tools.
#[no_mangle]
pub extern "C" fn cz_control(h: *mut Session, json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<serde_json::Value>(&s(json)).unwrap_or_default();
    let session = if live(h) { Some(unsafe { &mut *h }) } else { None };
    out(control::run(session, &v).to_string())
}

static HELD_EXTRAS: std::sync::Mutex<std::collections::BTreeMap<u64, chartizer_core::session::Extras>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Keeps fetched extras for the chart that asked, by ticket (the last 16: a chart that closed never takes its own).
pub(crate) fn hold_extras(e: chartizer_core::session::Extras) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let t = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut m) = HELD_EXTRAS.lock() {
        m.insert(t, e);
        while m.len() > 16 {
            m.pop_first();
        }
    }
    t
}

/// Stateless helpers as JSON in, JSON out, so new ones don't grow the ABI:
/// `{"fn":"gridFrames","preset","w","h","gap","outer","inner"}`.
#[no_mangle]
pub extern "C" fn cz_call(json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<serde_json::Value>(&s(json)).unwrap_or_default();
    out(call(&v).to_string())
}

/// A crypto symbol's or an index name's source menu (menus.rs `crypto_feed` / `index_feed`): `{"symbol"}` and the
/// watchlists (`file`, or `lists` and `selected`); the markets come from the exchanges (network on the first call).
pub(crate) fn feed_menu(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let sym = v["symbol"].as_str().unwrap_or("");
    let f = chartizer_core::list_ui::lists_of(v);
    let (l, a) = f.watchlists.get(f.current_index()).map_or((json!([]), json!("")), |l| (json!(l.symbols), json!(l.id)));
    match chartizer_data::index::info(sym) {
        Some(info) => json!({"items": chartizer_core::menus::index_feed(&json!({"info": info, "inList": l, "listId": a}))}),
        None => {
            let menu = chartizer_data::crypto::feed_menu(sym);
            json!({"source": menu["source"], "items": chartizer_core::menus::crypto_feed(&json!({"menu": menu, "inList": l, "listId": a}))})
        }
    }
}

/// The Portfolios window's calls, for `call` and the Swift apps; `series` builds a portfolio's daily series.
pub(crate) fn portfolio_desk_call(f: &str, v: &serde_json::Value, series: &(dyn Fn(&chartizer_core::portfolios::SavedPortfolio) + Sync)) -> serde_json::Value {
    use chartizer_core::portfolio_desk::{Known, PortfolioDesk, Work};
    use chartizer_core::portfolios::{self, PortfoliosFile, SavedPortfolio};
    use serde_json::{json, Value};
    static DESKS: std::sync::Mutex<std::collections::BTreeMap<String, PortfolioDesk>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    fn with<T>(v: &Value, f: impl FnOnce(&mut PortfolioDesk) -> T) -> T {
        f(DESKS.lock().unwrap_or_else(|e| e.into_inner()).entry(v["desk"].as_str().unwrap_or("").to_string()).or_default())
    }
    struct Data;
    impl Known for Data {
        fn currency(&self, s: &str) -> Option<String> {
            chartizer_data::currency(s)
        }
        fn result(&self, p: &SavedPortfolio) -> Option<chartizer_core::portfolio::PortfolioResult> {
            chartizer_data::portfolio::result(p)
        }
    }
    match f {
        "portfolioDo" => with(v, |d| {
            let extra = d.act(v);
            let mut out = d.view(&Data);
            for (k, x) in extra {
                out[k] = x;
            }
            out["load"] = json!(d.has_work(&Data));
            out
        }),
        "portfolioRun" => {
            // A symbol being typed: only the one it ends up as.
            if v["typing"] == true {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            match with(v, |d| d.work(&Data)) {
                Some(Work::Basket { id, demo, turn }) => {
                    let r = chartizer_data::screener::basket_holdings(&id, demo).unwrap_or_else(|e| json!({"error": e}));
                    with(v, |d| d.took_basket(turn, &r));
                }
                Some(Work::Fetch { symbols, portfolios }) => std::thread::scope(|s| {
                    s.spawn(|| chartizer_data::quotes(&symbols));
                    for p in &portfolios {
                        s.spawn(move || series(p));
                    }
                }),
                None => {}
            }
            json!({})
        }
        _ => {
            let file = |k: &str| PortfoliosFile::parse(v[k].as_str().unwrap_or(""));
            let new = file("new");
            chartizer_data::set_portfolios(&new);
            portfolios::follow(&file("old"), &new, v["layouts"].as_str().unwrap_or(""))
        }
    }
}

/// The Screener window's calls, for `call` and the Swift apps.
pub(crate) fn screener_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::screener_desk::ScreenerDesk;
    use serde_json::json;
    static DESKS: std::sync::Mutex<std::collections::BTreeMap<String, ScreenerDesk>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    fn with<T>(v: &serde_json::Value, f: impl FnOnce(&mut ScreenerDesk) -> T) -> T {
        f(DESKS.lock().unwrap_or_else(|e| e.into_inner()).entry(v["desk"].as_str().unwrap_or("").to_string()).or_default())
    }
    match f {
        "screenerDo" => with(v, |d| {
            let extra = d.act(v, chartizer_core::watchlist::new_id);
            let mut out = d.view(v["have"].as_str());
            for (k, x) in extra {
                out[k] = x;
            }
            out
        }),
        "screenerRun" => {
            if let Some(w) = with(v, |d| d.wants()) {
                let r = if w.demo {
                    Ok(chartizer_data::screener::run_demo(&w.screen, 0))
                } else {
                    chartizer_data::screener::run(&w.screen, w.symbols.as_deref(), 0).map_err(|e| e.to_string())
                };
                with(v, |d| d.took(&w, r));
            }
            json!({})
        }
        "screenerWords" => json!({"words": chartizer_core::screener::ui_words()}),
        _ => json!({"error": format!("unknown fn {f}")}),
    }
}

/// `cz_call` for Rust shells (the Linux app): the same functions on a parsed request.
/// One quote's text from [price, previousClose, ext?, extLabel?] (`quoteText`).
pub(crate) fn quote_text_of(q: &serde_json::Value) -> serde_json::Value {
    let n = |i: usize| q[i].as_f64();
    chartizer_core::format::quote_text(n(0).unwrap_or(0.0), n(1).unwrap_or(0.0), n(2), q[3].as_str())
}

pub fn call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::layouts::GridPreset;
    use serde_json::{json, Value};
    let r = match v["fn"].as_str().unwrap_or("") {
        "loadFetch" => load::fetch(v),
        "listView" | "listStep" | "searchPick" | "listMenu" | "listRun" | "searchView" | "searchChoice" => list_call(v["fn"].as_str().unwrap_or(""), v),
        // What quotes show (format.rs `quote_text`), for every watchlist row and the quote at the top:
        // {quotes: {symbol: [price, previousClose, ext?, extLabel?]}} → {symbol: {price, change, dir, move, ext?, …}}.
        "quoteText" => Value::Object(
            v["quotes"]
                .as_object()
                .map(|m| m.iter().map(|(k, q)| (k.clone(), quote_text_of(q))).collect())
                .unwrap_or_default(),
        ),
        "gridFrames" => {
            let p = GridPreset::from_json(&v["preset"]).unwrap_or_else(GridPreset::single);
            let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let outer: Vec<f64> = v["outer"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let inner: Vec<Vec<f64>> = v["inner"].as_array().map(|a| a.iter().map(|r| r.as_array().map(|r| r.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            json!(p.frames(f("w"), f("h"), f("gap"), &outer, &inner).iter().map(|r| [r.0, r.1, r.2, r.3]).collect::<Vec<_>>())
        }
        // Grid dividers: see `grid_call`.
        "gridCustom" | "gridDividers" | "gridDivider" | "gridDrag" | "gridEven" => grid_call::call(v),
        // At start: {prefs: prefs.json's text, cacheDir} gives the core the feed picks bars and quotes follow, and its
        // cache folder (the exchanges' market lists, financials, events, SEC series) → null.
        "cryptoFeedsLoad" => {
            chartizer_data::net::set_cache_dir(v["cacheDir"].as_str().unwrap_or(""));
            chartizer_data::crypto::load_feeds(v["prefs"].as_str().unwrap_or(""));
            serde_json::Value::Null
        }
        // A crypto symbol's or an index name's source menu (menus.rs `crypto_feed` / `index_feed`): `{"symbol",
        // "listId", "inList"}`; the markets come from the exchanges (network on the first call).
        "feedMenu" => feed_menu(v),
        // The indicator picker's rows (menus.rs `indicator_picker`).
        "indicatorPicker" => serde_json::json!({"items": chartizer_core::menus::indicator_picker(v), "footer": chartizer_core::menus::indicator_picker_footer(v)}),
        // Settings' sections, its General / Appearance / Chart rows and the reset question (settings_ui.rs).
        // Collapses or expands a section: {list, name, collapsed: the saved keys} → the keys to save.
        "toggleSection" => json!({"collapsed": chartizer_core::watchlist::set_collapsed(v["list"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""), None, &texts(&v["collapsed"]))}),
        // A move's green and red, wherever a number is up or down outside the chart.
        "moveColors" => chartizer_core::format::move_colors(),
        // The notice after an agent's change (words.rs `agent_note`): {command} → {text, seconds}.
        "agentNote" => chartizer_core::words::agent_note(v["command"].as_str().unwrap_or("")),
        // A window's title: {symbol, interval} → {text}.
        "windowTitle" => {
            let (s, i) = (v["symbol"].as_str().unwrap_or(""), v["interval"].as_str().unwrap_or(""));
            json!({"text": chartizer_core::menus::window_title(s, i), "loading": chartizer_core::menus::loading_title(s, i)})
        }
        // A stepper row's label with its value: {row, value} ("Right Margin: 6 bars").
        "stepperText" => json!({"text": chartizer_core::settings_ui::stepper_label(&v["row"], v["value"].as_i64().unwrap_or(0))}),
        // prefs.json's keys, read and written the same way by every app: `prefsEdit` {prefs: the file's text, set: {key:
        // value, null removes}} → {prefs: the new text} (the crypto and index feed picks follow it), `prefsValues`
        // {prefs, keys} → {key: the value as saved, else its default}.
        "prefsEdit" => {
            let t = chartizer_core::prefs::edit(v["prefs"].as_str().unwrap_or(""), &v["set"]);
            chartizer_data::crypto::load_feeds(&t);
            json!({"prefs": t})
        }
        "prefsValues" => chartizer_core::prefs::values(v["prefs"].as_str().unwrap_or(""), &texts(&v["keys"]).iter().map(String::as_str).collect::<Vec<_>>()),
        "settingsUi" => chartizer_core::settings_ui::all(v["platform"].as_str().unwrap_or(""), &v["prefs"]),
        // What a window's charts follow (menus.rs `grid_sync`): the toggles and their title.
        // What the phone's or tablet's window has room for (screen.rs).
        "screenLayout" => chartizer_core::screen::layout(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0)),
        // Which of the toolbar's symbol panels apply to a symbol (the Mac's panelsGroup): Financials and Options are
        // greyed out where they don't, the futures curve's button shows only for a future with a curve.
        "panelsFor" => panels_for(v),
        "shortcuts" => chartizer_core::shortcuts::all(),
        // AI control was switched off: an agent's undo steps are gone.
        "controlStopped" => {
            control::clear_undo();
            json!({})
        }
        // The cache folder (Settings): {"bytes","files","limit","text"}; "Clear cache" → {"files","bytes"} removed.
        "cacheStatus" => chartizer_data::cache::status().to_json(),
        "cacheClear" => {
            let (n, b) = chartizer_data::cache::clear();
            json!({"files": n, "bytes": b})
        }
        // The futures curve window (blocks on the network): {"symbol", "overlays": the "curve.overlays" pref, "w", "h",
        // "dark", "hover"(x), "demo", "again": true to redraw what is loaded, however old}.
        "curveView" => curve_call(v),
        // One of its past curves switched on or off: {"overlays", "id"} → {"overlays"} to save and show.
        "curveToggle" => swift_call::call(v),
        // The Financials window: its words, tabs and the tab to open on ({"fn":"finWords","phone","tab"}), and a tab's
        // content (see `fin_view_call`).
        "finWords" => {
            let mut w = chartizer_core::fin_view::words(v["phone"].as_bool() == Some(true), v["tab"].as_str());
            w["windowTitle"] = json!(chartizer_core::fin_view::window_title(None, v["symbol"].as_str().unwrap_or("")));
            w
        }
        "finView" => fin_view_call(&v),
        "eventDetail" => event_detail_call(&v),
        // The Options window (options_call.rs); optionsLoad blocks (network).
        "optionsDo" | "optionsLoad" | "optionsWords" | "optionsState" => options_call::dispatch(v["fn"].as_str().unwrap_or(""), v).unwrap_or_default(),
        // AI control: the MCP tools, and how a shell routes a command (`control::info`).
        "controlInfo" => control::info(v["command"].as_str().unwrap_or("")),
        // The agent's undo of window changes (control/window_steps.rs): `mark` before a command, "note" after it (or
        // "cell" for another chart's zoom), "take" on undo; `left` is what undo has left.
        "windowSteps" => {
            let mark = |v: &Value| v["mark"].as_u64().unwrap_or(0) as usize;
            let id = v["window"].as_str().unwrap_or("");
            match v["op"].as_str().unwrap_or("") {
                "note" => control::note_windows(&v["before"], &v["after"], id, mark(v)),
                "cell" => control::note_cell(id, v["cell"].as_u64().unwrap_or(0) as usize, &v["before"]),
                "take" => return control::take_windows(),
                _ => {}
            }
            json!({"mark": control::undo_mark(), "left": control::steps_left()})
        }
        "controlOtherChart" => json!({"chart": control::other_chart(v["command"].as_str().unwrap_or(""), &v["args"], v["active"].as_u64().unwrap_or(0) as usize, v["count"].as_u64().unwrap_or(0) as usize)}),
        "controlEventCard" => control::event_card(&v["spots"], &v["args"], std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)),
        // Settings sync through a picked folder: see `sync_call`.
        // grid.json's windows (saved_windows.rs): `put` a `window` in or `forget` an `id` → {"text": the new file, null: no
        // change}, else {"windows"}.
        "savedWindows" => {
            use chartizer_core::saved_windows as sw;
            let file = v["file"].as_str().unwrap_or("");
            match v["op"].as_str() {
                Some("put") => json!({"text": sw::put(file, v["window"].clone())}),
                Some("forget") => json!({"text": sw::forget(file, v["id"].as_str().unwrap_or(""))}),
                _ => json!({"windows": sw::parse(file)}),
            }
        }
        f if f.starts_with("sync") => sync_call::call(v),
        // Settings > Data sources (broker market data; secrets stay in the shell's secure store): see `broker_call`.
        f if f.starts_with("broker") || f == "sourceLabel" => broker_call::call(v),
        // Settings > Data sources' FRED API key (kept in the shell's secure store): see `fred_call`.
        f @ ("fredSetKey" | "fredStatus") => fred_call::call(f, v),
        // Custom themes: see `themes_call`.
        f if f.starts_with("theme") => themes_call(v),
        // Live quotes and tick flashes (chartizer_data::stream): see `stream_call`.
        f if f.starts_with("stream") => stream_call(v),
        // Names under tickers and in the legend, futures decoded (chartizer_core::names).
        "symbolNames" => {
            let syms: Vec<String> = v["symbols"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let now = chartizer_core::names::now();
            let mut r = chartizer_core::names::names_json(&syms, v["futuresNames"].as_bool().unwrap_or(true), v["full"] == true, now);
            // The "D" (delayed) / "EOD" badge: `delay` null when real-time.
            if let Some(m) = r.as_object_mut() {
                for (sym, e) in m.iter_mut() {
                    e["delay"] = chartizer_data::index::delay_json(sym);
                }
            }
            r
        }
        // A chart style row's change (style_ui.rs): {"row", "value"} → {"style"} or {"prefs"} to save.
        // A typed date: {"text", "dayFirst"} → {"y", "m", "d", "minutes"} or null.
        "dateParse" => date_parse(v),
        // The column of a financials chart under the pointer: {"x", "w", "axis", "n"} → {"i"} (null: none).
        "finColumn" => {
            let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
            json!({"i": chartizer_core::fin_view::column_at(n("x"), n("w"), n("axis"), n("n") as usize)})
        }
        // A key typed outside a field: {"key"} → {"query"} the symbol search starts with (null: not one that starts it).
        "searchStart" => json!({"query": chartizer_core::search::starts(v["key"].as_str().unwrap_or(""))}),
        // The apps' words (words.rs): {platform} → {key: text}.
        "words" => chartizer_core::words::all(v["platform"].as_str().unwrap_or("")),
        // The date fields' quick dates (DateField.presetList) in the device's zone: {"zone"?: IANA id, "offset"?:
        // seconds east of UTC, "now"?: Unix seconds} → [{"short", "date" (Unix seconds), "title"}].
        "datePresets" => {
            use chrono::TimeZone;
            let now = v["now"].as_f64().map(|t| t as i64).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0));
            let list = match v["zone"].as_str().and_then(|z| z.parse::<chrono_tz::Tz>().ok()) {
                Some(tz) => tz.timestamp_opt(now, 0).single().map(|d| chartizer_core::date_presets::presets(&d)),
                None => chrono::FixedOffset::east_opt(v["offset"].as_i64().unwrap_or(0) as i32).and_then(|o| o.timestamp_opt(now, 0).single()).map(|d| chartizer_core::date_presets::presets(&d)),
            };
            Value::Array(list.unwrap_or_default().into_iter().map(|(s, d, t)| json!({"short": s, "date": d, "title": t})).collect())
        }
        // Symbol flags (chartizer_core::flags; prefs.json "watchlist.flags" / "watchlist.flagColors").
        // `{"fn":"flags","prefs"}` → `{"colors":[{id,name,hex,custom}],"flags":{SYM:{color,hex,name}},"count"}`;
        // `{"fn":"flagEdit","prefs","op":{"op":"set"|"toggle"|
        // "clear"|"clearAll"|"addColor"|"removeColor","symbol"?,"color"?}}` → `{"prefs"}` (the new prefs.json text) or `{"error"}`.
        "flags" => chartizer_core::flags::view(v["prefs"].as_str().unwrap_or("{}")),
        "flagEdit" => match chartizer_core::flags::edit(v["prefs"].as_str().unwrap_or("{}"), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"error": e}),
        },
        // The Portfolios window (portfolio_desk.rs), the same way: `portfolioDo`, `portfolioRun` ("typing" waits for the end
        // of it). `{"fn":"portfoliosChanged","old","new","layouts"?}` (the files' texts): "PF:" symbols chart from the new
        // ones; answers what else follows (portfolios.rs `follow`).
        "portfolioDo" | "portfolioRun" | "portfoliosChanged" => portfolio_desk_call(v["fn"].as_str().unwrap_or(""), v, &|p| {
            let _ = chartizer_data::portfolio::series(p, chartizer_core::Interval::D1, &chartizer_data::portfolio::Net { extended: false });
        }),
        // The Screener window (screener_desk.rs), one desk per app window ("desk"): `{"fn":"screenerDo","desk","op",…,"have"?}`
        // makes a step and answers the whole view; "load" in it asks for `{"fn":"screenerRun","desk"}` in the background
        // (it blocks on the network), then `screenerDo` without an op. `{"fn":"screenerWords"}` → `{"words"}`.
        "screenerDo" | "screenerRun" | "screenerWords" => screener_call(v["fn"].as_str().unwrap_or(""), v),
        // Ticker logos: which one (logoKind), the disk copy, fetch / re-check, keep (swift_data.rs; chartizer_data::logos).
        f if f.starts_with("logo") => swift_call::call(v),
        // The Mac and iOS apps (swift_call.rs; they call it through cz_swift_call).
        f if f.starts_with("swift.") => swift_call::call(v),
        other => json!({"error": format!("unknown fn {other}")}),
    };
    r
}

/// Live quotes (`chartizer_data::stream`): `{"fn":"streamSet","window"?: its key (each window or tab sends its own;
/// "streamClose" {"window"} once it is gone),"symbols":[…],"charts"?:[the symbols charts show: kept
/// live at the chart's pace; streamPoll's "charts" lists those whose quote changed, redraw the charts then],"collapsed"?:[section
/// names: with the list's "###SECTION" headers among `symbols`, the rows under these aren't quoted or streamed],"active"?:true,"visible"?:true,"demo"?:false,"flash"?:true}`
/// keeps those symbols live (websocket trades for crypto, polling for the rest at pace.rs's pace; `visible` false: a
/// minimised or hidden window, nothing asked or streamed) → `{"ok":true}`; `{"fn":"streamWait","ms"?:30000}` blocks until
/// something changed (or `ms` passed) and answers like `streamPoll` (shells loop on it off the UI thread);
/// `{"fn":"streamRefresh"}` asks for everything again now (Reload, pull to refresh); `{"fn":"streamPoll"}` → `{"quotes":{"SYM":[price, previousClose, ext or null, extLabel ("pre" / "post") or null]},"missing":{"SYM":"FRED key needed"} (rows
/// with no quote and the reason to show in their place),"flash":{"SYM":"up"|"down"},
/// "style":{"up","down","strength","half","stepMs"}}` (call a few times a second; flash a row's background in `up` /
/// `down` at `strength` opacity for `stepMs`, then at `strength × half` for `stepMs`, then clear);
/// `{"fn":"streamInject","symbol","price","previousClose"?,"ext"?,"extLabel"?}` (demo ticks, with a pre / post-market price) and `{"fn":"streamFlash","symbol","up"}` (a
/// flash now, for screenshots).
fn stream_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_data::stream;
    use serde_json::json;
    let sym = v["symbol"].as_str().unwrap_or("").trim().to_string();
    match v["fn"].as_str().unwrap_or("") {
        "streamSet" => {
            let syms: Vec<String> = v["symbols"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            if let Some(f) = v["flash"].as_bool() {
                stream::set_flash_enabled(f);
            }
            // The list as it is (headers included) with its collapsed sections: their rows aren't quoted or streamed.
            let collapsed: Vec<String> = v["collapsed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let syms = chartizer_core::watchlist::open_symbols(&syms, &collapsed);
            let charts: Vec<String> = v["charts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_uppercase())).collect()).unwrap_or_default();
            stream::set_symbols(v["window"].as_str().unwrap_or(""), &syms, &charts, v["active"].as_bool().unwrap_or(true), v["visible"].as_bool().unwrap_or(true), v["demo"].as_bool().unwrap_or(false));
            json!({"ok": true})
        }
        "streamClose" => {
            stream::close_window(v["window"].as_str().unwrap_or(""));
            json!({"ok": true})
        }
        "streamRefresh" => {
            stream::refresh();
            json!({"ok": true})
        }
        "streamPoll" => stream::poll(),
        // Blocks (call it off the UI thread) until a quote or a flash changed, or `ms` passed: then `streamPoll`'s answer.
        "streamWait" => stream::wait(std::time::Duration::from_millis(v["ms"].as_u64().unwrap_or(30_000).min(600_000))),
        "streamInject" => {
            if let Some(p) = v["price"].as_f64() {
                stream::inject(&sym, p, v["previousClose"].as_f64());
            }
            if let Some(e) = v["ext"].as_f64() {
                stream::inject_ext(&sym, e, v["extLabel"].as_str().unwrap_or("pre"));
            }
            json!({"ok": true})
        }
        "streamFlash" => {
            stream::force_flash(&sym, v["up"].as_bool().unwrap_or(true));
            json!({"ok": true})
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}

/// The watchlist panel and symbol search (list_ui.rs), about the lists in `file` (watchlists.json's text) or `lists` and
/// `selected`: `listView` {collapsed, platform}, `listStep` {collapsed, symbol, back} → {symbol} (the arrow keys),
/// `searchPick` {moved, symbols} → {pick}: the row picked after the list changed, `listMenu` {menu, …}, `listRun` {id, …}, `searchView` {q, online, moved,
/// panel, compare, platform} (blocks when `online`) and `searchChoice` {q, picked} → {symbol}: what Enter opens.
pub(crate) fn list_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::list_ui as ui;
    let file = ui::lists_of(v);
    let q = v["q"].as_str().unwrap_or("");
    let known = || -> Vec<String> { file.watchlists.iter().flat_map(|l| &l.symbols).filter(|s| !watchlist::is_header(s)).cloned().collect() };
    match f {
        "listView" => ui::view(&file, &texts(&v["collapsed"]), v["platform"].as_str().unwrap_or("")),
        "listStep" => serde_json::json!({"symbol": ui::step(&file, &texts(&v["collapsed"]), v["symbol"].as_str().unwrap_or(""), v["back"] == true)}),
        "searchPick" => {
            let symbols = texts(&v["symbols"]);
            serde_json::json!({"pick": chartizer_core::search::pick_after_update(v["moved"].as_str(), &symbols.iter().map(String::as_str).collect::<Vec<_>>())})
        }
        "listMenu" => ui::menu(&file, v),
        "listRun" => ui::run(&file, v),
        "searchView" => {
            let mut s = ui::search_view(&chartizer_data::search(q, &known(), v["online"] == true), &file, v);
            for h in s["hits"].as_array_mut().into_iter().flatten() {
                h["delay"] = chartizer_data::index::delay_json(h["symbol"].as_str().unwrap_or(""));
            }
            s
        }
        _ => serde_json::json!({"symbol": ui::search_choice(q, v["picked"].as_str(), || chartizer_data::search(q, &known(), false).first().map(|h| h.symbol.clone()))}),
    }
}

/// The draw list for a `width` × `height` chart (points), as JSON. The chart first takes its symbol's live quote
/// from the stream (`live_quote`).
#[no_mangle]
pub extern "C" fn cz_chart_render(h: *mut Session, width: f64, height: f64) -> *mut c_char {
    out(with(h, |c| {
        live_quote(c);
        session::ops_json(&c.render(width, height))
    })
    .unwrap_or_else(|| "[]".into()))
}

/// Gives a chart its symbol's latest quote from the live stream (chartizer_data::stream: the watchlist's and the
/// chart's symbols), for the extended-hours price line: Linux calls it before each render, cz_chart_render does.
pub fn live_quote(c: &mut Session) {
    let sym = c.symbol.clone();
    let q = chartizer_data::stream::quote(&sym).map(|q| chartizer_core::symbols::LiveQuote {
        price: q.price,
        time: q.time,
        ext: q.ext,
        ext_time: q.ext_time,
        session: q.session.map(str::to_string),
    });
    let time = q.as_ref().and_then(|q| q.time);
    c.set_live_quote(&sym, q);
    // The newest bar follows the quote (live.rs); nothing happens without a new price.
    let now = chartizer_data::net::now();
    c.apply_live(now, chartizer_data::pace::live_rules(&sym, time, c.prefs.extended_hours, now), chartizer_data::stream::traded(&sym));
}

/// The display name of a symbol ("COINBASE:BTCUSD" → "BTCUSD").
#[no_mangle]
pub extern "C" fn cz_display(symbol: *const c_char) -> *mut c_char {
    out(chartizer_core::symbols::display(&s(symbol)))
}

/// watchlists.json as stored (`json`, may be empty or invalid), or the first-run lists. `seed`: 16 random bytes
/// for a new list's id, as 32 hex digits.
#[no_mangle]
pub extern "C" fn cz_watchlists(json: *const c_char, seed: *const c_char) -> *mut c_char {
    if let Some(f) = WatchlistFile::parse(&s(json)) {
        return out(f.to_json());
    }
    let hex = s(seed);
    let mut b = [0u8; 16];
    for (i, x) in b.iter_mut().enumerate() {
        *x = hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or((i * 37) as u8);
    }
    let id = watchlist::uuid_from(b);
    out(WatchlistFile { version: 1, watchlists: watchlist::defaults(id.clone()), selected_list_id: Some(id) }.to_json())
}

/// Applies one watchlist edit (`op`, JSON; see `WatchlistFile::apply`) to watchlists.json (`json`) and returns the new
/// file, or null when nothing changed.
#[no_mangle]
pub extern "C" fn cz_watchlist_apply(json: *const c_char, op: *const c_char) -> *mut c_char {
    let Some(mut f) = WatchlistFile::parse(&s(json)) else { return std::ptr::null_mut() };
    let Ok(op) = serde_json::from_str::<serde_json::Value>(&s(op)) else { return std::ptr::null_mut() };
    if f.apply(&op) {
        out(f.to_json())
    } else {
        std::ptr::null_mut()
    }
}


/// A bubble's card (fin_view::event_card): `{"fn":"eventDetail","spot","symbol","load","demo"}`. Without "load" what is
/// known at once (the bubble's own numbers, else the financials kept from last time); with it the financials are
/// fetched first (blocks).
pub(crate) fn event_detail_call(v: &serde_json::Value) -> serde_json::Value {
    let sym = v["symbol"].as_str().unwrap_or("").trim();
    let load = v["load"].as_bool() == Some(true);
    let fin = if v["demo"].as_bool() == Some(true) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        Some(chartizer_core::fin_view::demo(now))
    } else if load {
        chartizer_data::financials(sym).ok()
    } else {
        chartizer_data::financials_cached(sym).map(|(f, _)| f)
    };
    chartizer_core::fin_view::event_card(&v["spot"], fin.as_ref(), !load && fin.is_none())
}

pub(crate) fn panels_for(v: &serde_json::Value) -> serde_json::Value {
    let sym = v["symbol"].as_str().unwrap_or("").trim();
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let now = chartizer_core::futures::Now::new(at, chartizer_core::timezones::exchange_zone(sym));
    let mut r = serde_json::json!({
        "financials": chartizer_core::symbols::has_financials(sym, now),
        "portfolio": chartizer_core::portfolio::Portfolio::is_portfolio(sym),
        "options": !matches!(chartizer_data::option_venue(sym), chartizer_core::option_chain::OptionVenue::None),
        "curve": chartizer_core::futures::CurveSpec::of(sym, now).is_some(),
    });
    r["items"] = chartizer_core::menus::panels(&r);
    r
}

/// The futures curve window's view ("curveView").
pub(crate) fn curve_call(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    use chartizer_core::curve_view;
    use chartizer_core::futures::{CurveSpec, Now};
    let sym = v["symbol"].as_str().unwrap_or("").trim();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let spec = CurveSpec::of(sym, Now::new(t, chartizer_core::timezones::exchange_zone(sym)));
    let cs = match &spec {
        // The titles alone, while the contracts load.
        _ if v["head"] == true => vec![],
        Some(sp) if v["demo"] == true => curve_view::demo(sp, t),
        Some(sp) => chartizer_data::curve(sp, v["again"] == true),
        None => vec![],
    };
    let w = v["w"].as_f64().unwrap_or(860.0);
    let overlays = curve_view::parse_overlays(v["overlays"].as_str().unwrap_or(chartizer_core::prefs::defaults::CURVE_OVERLAYS));
    let hover = v["hover"].as_f64().and_then(|x| curve_view::index_at(cs.len(), w, x));
    let mut r = curve_view::view(spec.as_ref(), &cs, &overlays, t, w, v["h"].as_f64().unwrap_or(300.0), v["dark"] == true, hover);
    if spec.is_none() {
        r["empty"] = json!(chartizer_core::words::w("curveNone"));
    }
    r
}

/// What the Financials window shows, from `fin_data`.
pub struct FinData {
    pub fin: chartizer_core::financials::Financials,
    pub dividends: Vec<chartizer_core::events::ChartEvent>,
    pub splits: Vec<chartizer_core::financials::Split>,
    /// The copy kept from the last time: asked for, or a refresh that failed.
    pub stale: bool,
}

/// A company's financials, with its dividends when `divs` (their own request, in parallel). `cached`: the copy kept
/// from the last time, at once and without the network; None without one. A failed refresh keeps that copy too.
/// Blocks (network).
pub fn fin_data(symbol: &str, demo: bool, cached: bool, divs: bool) -> Option<Result<FinData, String>> {
    use chartizer_core::fin_view;
    let now = chartizer_data::net::now();
    if demo {
        let (dividends, splits) = fin_view::demo_dividends(now);
        return (!cached).then(|| Ok(FinData { fin: fin_view::demo(now), dividends, splits, stale: false }));
    }
    let kept = || {
        let (fin, _) = chartizer_data::financials_cached(symbol)?;
        let (dividends, splits) = if divs { chartizer_data::dividends_cached(symbol).unwrap_or_default() } else { Default::default() };
        Some(FinData { fin, dividends, splits, stale: true })
    };
    if cached {
        return kept().map(Ok);
    }
    let sym = symbol.to_string();
    let paid = divs.then(|| std::thread::spawn(move || chartizer_data::dividends(&sym)));
    Some(match chartizer_data::financials(symbol) {
        Ok(fin) => {
            let (dividends, splits) = paid.and_then(|h| h.join().ok()).unwrap_or_default();
            Ok(FinData { fin, dividends, splits, stale: false })
        }
        Err(e) => kept().ok_or_else(|| e.to_string()),
    })
}

/// The Financials window's content: `{"fn":"finView","symbol","demo","cached", …}` with fin_view::page's query. The
/// window shows the "cached" page (`{"uncached": true}` without one) while the same call without it refreshes; "stale"
/// in the answer: it is that copy (its tabs ask for "cached" then). A failure is `{"error", "heading"}`. Blocks (network).
pub(crate) fn fin_view_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::fin_view;
    let sym = v["symbol"].as_str().unwrap_or("").trim();
    match fin_data(sym, v["demo"] == true, v["cached"] == true, v["tab"] == "dividends") {
        None => serde_json::json!({"uncached": true}),
        Some(Ok(d)) => {
            let mut r = fin_view::page(&d.fin, &d.dividends, &d.splits, sym, v, chartizer_data::net::now());
            r["stale"] = serde_json::json!(d.stale);
            r
        }
        Some(Err(e)) => serde_json::json!({"error": e, "heading": fin_view::none_for(sym)}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        use serde_json::{json, Value};
        let _state = crate::test_state();
        let h = cz_chart_new(0);
        let run = |v: Value| {
            let t = CString::new(v.to_string()).unwrap();
            let r = cz_chart_command(h, t.as_ptr());
            let v: Value = serde_json::from_str(unsafe { CStr::from_ptr(r) }.to_str().unwrap()).unwrap();
            cz_free(r);
            v
        };
        let plan = run(json!({"cmd": "loadPlan", "symbol": "spy", "interval": "D", "demo": true}));
        let got = call(&json!({"fn": "loadFetch", "plan": plan}));
        assert_eq!(run(json!({"cmd": "loadTake", "ticket": got["ticket"]})), json!({"error": null}));
        let st = CString::new("BB,RSI").unwrap();
        cz_chart_set_studies(h, st.as_ptr());
        let r = cz_chart_render(h, 800.0, 500.0);
        let ops = unsafe { CStr::from_ptr(r) }.to_str().unwrap().to_string();
        cz_free(r);
        assert!(ops.starts_with("[{\"k\":\"f\""));
        let w = cz_watchlists(std::ptr::null(), std::ptr::null());
        assert!(unsafe { CStr::from_ptr(w) }.to_str().unwrap().contains("###INDICES"));
        let op = CString::new(r#"{"op":"add","symbol":"intc"}"#).unwrap();
        let wj = unsafe { CStr::from_ptr(w) }.to_owned();
        let w2 = cz_watchlist_apply(wj.as_ptr(), op.as_ptr());
        assert!(unsafe { CStr::from_ptr(w2) }.to_str().unwrap().contains("\"INTC\""));
        assert!(cz_watchlist_apply(unsafe { CStr::from_ptr(w2) }.as_ptr(), op.as_ptr()).is_null(), "unchanged");
        cz_free(w2);
        cz_free(w);
        cz_chart_free(h);
    }

    #[test]
    fn portfolios() {
        let _state = crate::test_state();
        use serde_json::json;
        let desk = |op: &str, args: serde_json::Value| {
            let mut q = json!({"fn": "portfolioDo", "desk": "test", "op": op});
            q.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
            call(&q)
        };
        desk("open", json!({"file": "", "lists": []}));
        desk("set", json!({"name": "Sixty Forty"}));
        let r = desk("save", json!({"file": ""}));
        let file = r["file"].as_str().unwrap().to_string();
        assert!(file.starts_with("[\n  {\n    \"base\" : \"USD\""), "{file}");
        // The book is set: the symbol resolves, and rows and the chart show it by its own name.
        let r = call(&json!({"fn": "portfoliosChanged", "old": "", "new": file}));
        assert_eq!(r["listEdit"], json!({"op": "syncPortfolios", "symbols": ["PF:SIXTY_FORTY"], "renames": []}));
        assert!(chartizer_data::portfolio::portfolio("PF:SIXTY_FORTY").is_some());
        assert_eq!(chartizer_core::symbols::display("PF:SIXTY_FORTY"), "Sixty Forty");
        assert_eq!(chartizer_core::symbols::display("PFGEO:SIXTY_FORTY"), "Sixty Forty (geometric)");
        // A clash of names says so and isn't saved.
        desk("new", json!({"file": file}));
        desk("set", json!({"name": "sixty-forty"}));
        let r = desk("save", json!({"file": file}));
        assert_eq!((r["file"].is_null(), r["editor"]["problems"][0].as_str()), (true, Some("Another portfolio already has this name.")));
        desk("open", json!({"file": file, "symbol": "PF:SIXTY_FORTY"}));
        let v = desk("holding", json!({"i": 1, "weight": "50"}));
        assert_eq!(v["editor"]["weightSummary"], "Long 110 % · Short 0 % · Cash -10 %");
        assert_eq!(v["editor"]["problems"], json!(["Longs add up to more than 100 % (no leverage)."]));
        assert!(v["editor"]["now"].is_null());
        desk("close", json!({}));
    }

    #[test]
    fn options_view() {
        let _state = crate::test_state();
        let call = |req: serde_json::Value| -> serde_json::Value {
            let q = CString::new(req.to_string()).unwrap();
            let r = cz_call(q.as_ptr());
            let v = serde_json::from_str(unsafe { CStr::from_ptr(r) }.to_str().unwrap()).unwrap();
            cz_free(r);
            v
        };
        // The step answers at once, saying a load is due; the load brings what the next view shows.
        let open = serde_json::json!({"fn": "optionsDo", "desk": "test", "op": "open", "symbol": "SPY", "demo": true, "w": 420, "h": 250, "dark": true, "preset": "Call Calendar"});
        let v = call(open);
        assert_eq!((v["load"].as_bool(), v["chain"].is_null()), (Some(true), true), "{v}");
        call(serde_json::json!({"fn": "optionsLoad", "desk": "test"}));
        let v = call(serde_json::json!({"fn": "optionsDo", "desk": "test"}));
        assert_eq!((v["load"].as_bool(), v["chain"]["rows"].as_array().unwrap().len(), v["strategy"]["legs"].as_array().unwrap().len()), (Some(false), 31, 2));
        assert_ne!(v["strategy"]["legs"][0]["expiryLabel"], v["strategy"]["legs"][1]["expiryLabel"]);
        let v = call(serde_json::json!({"fn": "optionsDo", "desk": "test", "op": "days", "v": 5.2, "have": v["table"]}));
        assert!(v["chain"].is_null() && v["payoff"]["ops"].as_str().unwrap().starts_with('['));
        assert_eq!(v["payoff"]["days"], 5.0);
        assert!(call(serde_json::json!({"fn": "optionsWords"}))["presets"].is_array());
    }
}

/// A theme's small sample chart (theme_preview.rs) at "w" × "h" points: `{"ops"}`, a draw list's text.
pub(crate) fn theme_preview(theme: Option<chartizer_core::theme::ChartTheme>, v: &serde_json::Value) -> serde_json::Value {
    let size = |k: &str| v[k].as_f64().unwrap_or(0.0);
    serde_json::json!({"ops": theme.map_or("[]".into(), |t| chartizer_core::session::ops_json(&chartizer_core::theme_preview::ops(&t, size("w"), size("h"))))})
}

/// Custom themes (themes.json, the Swift app's shape). The shell loads the file once with
/// `{"fn":"themesLoad","file"}`; every edit returns `{"file","themes","colorKeys","theme"?,"prefs"?}` (save `file` to
/// themes.json, then apply `prefs`, or none, so charts redraw) or `{"error"}`. `themes` holds each theme's editor view
/// (`CustomTheme::to_view`). Edits: `themeCreate {"name"?,"from"?}` (family id, Paper by default),
/// `themeDuplicate {"id"}`, `themeRename {"id","name"}`, `themeSetColor {"id","dark","key","color"}` (key as in
/// `colorKeys`, "ma1"…"ma8", "series1"…"series15"), `themeSetMonospaced {"id","dark","on"}`, `themeReset {"id"}`
/// (colors back to the family it came from), `themeDelete {"id"}`, `themeImport {"text"}`, and `themeDemo` (a sample
/// theme for screenshots, not meant to be saved). `themesList` reads; `themePreview {"id","w","h"}` draws a
/// variant's sample chart; `themeExport {"id"}` gives `{"text","name"}`.
pub(crate) fn themes_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::theme::{self, CustomThemes};
    use serde_json::json;
    let id = v["id"].as_str().unwrap_or("");
    let dark = v["dark"].as_bool().unwrap_or(false);
    let view = |picked: Option<theme::CustomTheme>| {
        let c = theme::custom();
        let mut o = json!({
            "file": c.to_json(),
            "themes": c.themes.iter().map(|t| t.to_view()).collect::<Vec<_>>(),
            "colorKeys": theme::color_keys_json(),
            "words": theme::ui_words(),
        });
        if let Some(t) = picked {
            o["theme"] = t.to_view();
        }
        o
    };
    // A theme just made is picked at once: "prefs" for the shell to apply.
    let made = |t: theme::CustomTheme| {
        let prefs = json!({"lightTheme": t.light.id, "darkTheme": t.dark.id});
        let mut o = view(Some(t));
        o["prefs"] = prefs;
        o
    };
    let missing = || json!({"error": "No such theme."});
    match v["fn"].as_str().unwrap_or("") {
        "themesLoad" => {
            theme::set_custom(CustomThemes::parse(v["file"].as_str().unwrap_or("[]")));
            view(None)
        }
        "themesList" => view(None),
        "themePreview" => theme_preview(theme::lookup(id), v),
        "themeCreate" => {
            let t = theme::edit_custom(|c| c.create(v["name"].as_str().unwrap_or("My Theme"), v["from"].as_str().unwrap_or("paper")));
            made(t)
        }
        "themeDemo" => {
            let t = theme::edit_custom(|c| c.theme("Sunset").cloned().unwrap_or_else(|| c.demo()));
            made(t)
        }
        "themeDuplicate" => theme::edit_custom(|c| c.duplicate(id)).map(made).unwrap_or_else(missing),
        "themeRename" => theme::edit_custom(|c| c.rename(id, v["name"].as_str().unwrap_or(""))).map(|t| view(Some(t))).unwrap_or_else(missing),
        "themeSetColor" => {
            let mut m = serde_json::Map::new();
            m.insert(v["key"].as_str().unwrap_or("").to_string(), v["color"].clone());
            match theme::edit_custom(|c| c.set_colors(id, dark, &m)) {
                Ok(t) => view(Some(t)),
                Err(e) => json!({"error": e}),
            }
        }
        "themeSetMonospaced" => theme::edit_custom(|c| c.set_monospaced(id, dark, v["on"].as_bool().unwrap_or(false))).map(|t| view(Some(t))).unwrap_or_else(missing),
        "themeReset" => theme::edit_custom(|c| c.reset(id)).map(|t| view(Some(t))).unwrap_or_else(missing),
        "themeDelete" => {
            if theme::edit_custom(|c| c.delete(id)) { view(None) } else { missing() }
        }
        "themeExport" => match theme::custom().theme(id) {
            Some(t) => json!({"text": theme::custom().export(id), "name": t.name}),
            None => missing(),
        },
        "themeImport" => match theme::edit_custom(|c| c.import(v["text"].as_str().unwrap_or(""))) {
            Ok(t) => made(t),
            Err(e) => json!({"error": e}),
        },
        other => json!({"error": format!("unknown fn {other}")}),
    }
}

/// The unit tests that touch process-wide state (the portfolio book, the agent undo stack and edit history, AI
/// control's prefs and tokens, the brokers' HTTP sender) hold this, so parallel tests don't change it under each other.
#[cfg(test)]
pub(crate) static TEST_STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn test_state() -> std::sync::MutexGuard<'static, ()> {
    TEST_STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A JSON array's texts.
pub(crate) fn texts(v: &serde_json::Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

pub(crate) fn date_parse(v: &serde_json::Value) -> serde_json::Value {
    use chrono::Datelike;
    use serde_json::{json, Value};
    match chartizer_core::date_presets::parse(v["text"].as_str().unwrap_or(""), v["dayFirst"] == true) {
        Some((d, m)) => json!({"y": d.year(), "m": d.month(), "d": d.day(), "minutes": m}),
        None => Value::Null,
    }
}
