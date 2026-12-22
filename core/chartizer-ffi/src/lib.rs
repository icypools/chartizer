//! C ABI for the shells that aren't written in Rust (Windows: C#, Android: Kotlin). A chart is an opaque handle;
//! strings cross as UTF-8, and every string returned must be released with `cz_free`. Data calls block: call them
//! off the UI thread. Handles aren't thread-safe; the shells serialize access to each one.
//!
//! Flags are ints (0 / 1), not C `bool`, so every caller's marshaling (P/Invoke, JNA) agrees on their size.
//! JSON shapes: the draw list is `session::ops_json`; quotes are `{"SPY":[price, previousClose], …}`.

use chartizer_core::indicators::StudyKind;
use chartizer_core::session::{self, Session};
use chartizer_core::theme::ChartType;
use chartizer_core::watchlist::{self, WatchlistFile};
use std::ffi::{c_char, CStr, CString};

pub mod broker_call;
pub mod control;
mod crypto_call;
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
mod swift_search;
mod swift_fin;
mod swift_data;
mod swift_crypto;
mod swift_feeds;
mod swift_options;
mod swift_curve;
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
pub extern "C" fn cz_version() -> *mut c_char {
    out(env!("CARGO_PKG_VERSION").into())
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

/// Fetches and shows `symbol` at `interval` ("D", "1h", …; empty keeps the current one). Blocks, the chart's lock held
/// by the caller all the while: a shell with a window uses load.rs's three steps. Returns null on success, else an error
/// message (to free). `demo`: generated bars instead of the network.
#[no_mangle]
pub extern "C" fn cz_chart_load(h: *mut Session, symbol: *const c_char, interval: *const c_char, demo: i32) -> *mut c_char {
    let ask = serde_json::json!({"symbol": s(symbol), "interval": s(interval), "demo": demo != 0});
    let r = with(h, |c| {
        let plan = load::plan(c, &ask);
        load::take(h as usize, c, &load::fetch(&serde_json::json!({"plan": plan})))
    });
    match r.as_ref().and_then(|r| r["error"].as_str()) {
        None => std::ptr::null_mut(),
        Some(e) => out(e.to_string()),
    }
}

/// Events still loading when their chart took its bars: the shell picks them up with cz_chart_events_wait (off its
/// lock) and cz_chart_events_apply (under it) and redraws.
pub(crate) fn hold_events(h: usize, symbol: String, job: std::thread::JoinHandle<Vec<chartizer_core::events::ChartEvent>>) {
    if let Ok(mut g) = PENDING_EVENTS.lock() {
        g.put(h, (symbol, job));
    }
}

type EventsJob = (String, std::thread::JoinHandle<Vec<chartizer_core::events::ChartEvent>>);
static PENDING_EVENTS: std::sync::Mutex<Vec<(usize, EventsJob)>> = std::sync::Mutex::new(Vec::new());
static READY_EVENTS: std::sync::Mutex<Vec<(usize, String, Vec<chartizer_core::events::ChartEvent>)>> = std::sync::Mutex::new(Vec::new());

trait Keyed<V> {
    fn put(&mut self, k: usize, v: V);
    fn take_key(&mut self, k: usize) -> Option<V>;
}

impl Keyed<EventsJob> for Vec<(usize, EventsJob)> {
    fn put(&mut self, k: usize, v: EventsJob) {
        self.retain(|(x, _)| *x != k);
        self.push((k, v));
    }
    fn take_key(&mut self, k: usize) -> Option<EventsJob> {
        let i = self.iter().position(|(x, _)| *x == k)?;
        Some(self.remove(i).1)
    }
}

/// Waits for the events a load left loading (a new symbol's earnings and dividends), without touching the chart:
/// call it off the chart's lock after cz_chart_load. 1 when there are events to apply, else 0.
#[no_mangle]
pub extern "C" fn cz_chart_events_wait(h: *mut Session) -> i32 {
    let job = PENDING_EVENTS.lock().ok().and_then(|mut g| g.take_key(h as usize));
    let Some((sym, t)) = job else { return 0 };
    let ev = t.join().unwrap_or_default();
    if let Ok(mut g) = READY_EVENTS.lock() {
        g.retain(|(k, _, _)| *k != h as usize);
        g.push((h as usize, sym, ev));
    }
    1
}

/// Shows the events cz_chart_events_wait waited for (under the chart's lock), if the chart still shows that symbol.
/// 1 when they changed the chart (redraw), else 0.
#[no_mangle]
pub extern "C" fn cz_chart_events_apply(h: *mut Session) -> i32 {
    let ready = READY_EVENTS.lock().ok().and_then(|mut g| {
        let i = g.iter().position(|(k, _, _)| *k == h as usize)?;
        Some(g.remove(i))
    });
    let Some((_, sym, ev)) = ready else { return 0 };
    with(h, |c| {
        if c.symbol == sym {
            c.set_events(&sym, ev, None);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn cz_chart_set_type(h: *mut Session, index: u32) {
    with(h, |c| {
        if let Some(t) = ChartType::ALL.get(index as usize) {
            c.set_type(*t)
        }
    });
}

#[no_mangle]
pub extern "C" fn cz_chart_set_studies(h: *mut Session, shorts: *const c_char) {
    let v = s(shorts);
    with(h, |c| c.set_studies(&v));
}

#[no_mangle]
pub extern "C" fn cz_chart_pan(h: *mut Session, dx: f64) {
    with(h, |c| {
        let pw = c.size.0 - chartizer_core::chart::AXIS_WIDTH;
        // A locked chart stays in place (the toolbar's lock).
        if !c.locked {
            c.chart.pan(dx, pw)
        }
    });
}

#[no_mangle]
pub extern "C" fn cz_chart_zoom(h: *mut Session, factor: f64) {
    with(h, |c| {
        let pw = c.size.0 - chartizer_core::chart::AXIS_WIDTH;
        if !c.locked {
            c.chart.zoom(factor, pw)
        }
    });
}

#[no_mangle]
pub extern "C" fn cz_chart_reset_view(h: *mut Session) {
    with(h, |c| c.reset_view());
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
        // Commands that fetch (and so block): the shells call them off the UI thread.
        if v["cmd"] == "loadCompares" {
            load::load_compares(c, v["demo"].as_bool().unwrap_or(false));
            return c.command(&serde_json::json!({"cmd": "compares"})).to_string();
        }
        // What the volume profiles and net dollar volume need beyond the bars (after adding one of them).
        if v["cmd"] == "loadExtras" {
            if v["refresh"].as_bool() == Some(true) {
                c.forget_extras();
            }
            let loaded = load_extras(c, v["demo"].as_bool().unwrap_or(false));
            return serde_json::json!({"loaded": loaded}).to_string();
        }
        // A load's first and last step (load.rs).
        if v["cmd"] == "loadPlan" {
            return load::plan(c, &v).to_string();
        }
        if v["cmd"] == "loadTake" {
            return load::take(h as usize, c, &v).to_string();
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

/// Fetches the compare symbols not loaded for this timeframe yet, in parallel (generated bars for demos).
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

/// Fetches what the chart's studies need beside the bars (`Session::extras_request`); false when nothing was needed.
pub fn load_extras(c: &mut Session, demo: bool) -> bool {
    match c.extras_request() {
        Some(req) => {
            let e = chartizer_data::extras::fetch(&req, demo);
            c.set_extras(e);
            true
        }
        None => false,
    }
}

/// Stateless helpers as JSON in, JSON out, so new ones don't grow the ABI: `{"fn":"gridPresets"}`,
/// `{"fn":"gridFrames","preset","w","h","gap","outer","inner"}`, `{"fn":"layoutsMenu","file"}`,
/// `{"fn":"layoutsApply","file","op"}` (the new file text, or null when nothing changed), `{"fn":"layoutGet","file","id"}`,
/// `{"fn":"sameSetup","a","b"}`, `{"fn":"financials","symbol","reportedOn"?}` (`Financials::to_json`, or
/// `{"error"}`; blocks). `file` is layouts.json's text. Portfolios: `setPortfolios`, `portfolioView`, `portfolioEdit`
/// (see `portfolio_call`).
#[no_mangle]
pub extern "C" fn cz_call(json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<serde_json::Value>(&s(json)).unwrap_or_default();
    out(call(&v).to_string())
}

/// The screener's three calls, for `call` and the Swift apps.
pub(crate) fn screener_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::screener as sc;
    use serde_json::json;
    let prefs = v["prefs"].as_str().unwrap_or("{}");
    let strings = |k: &str| -> Vec<String> { v[k].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default() };
    match f {
        "screener" => sc::view(prefs, &strings("watchlists")),
        "baskets" => json!({"baskets": chartizer_core::baskets::list()}),
        "basketHoldings" => chartizer_data::screener::basket_holdings(v["basket"].as_str().unwrap_or(""), v["demo"].as_bool() == Some(true)).unwrap_or_else(|e| json!({"error": e})),
        // What the app says after its list edit `op` ("addMatches"), asked before making it.
        "screenerAddText" => json!({"text": chartizer_core::watchlist::matches_text_json(&v["lists"], &v["op"])}),
        "screenerEdit" => match sc::edit(prefs, &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"error": e}),
        },
        _ => {
            let screen = match sc::Screen::parse(&v["screen"]) {
                Ok(s) => s,
                Err(e) => return json!({"error": e}),
            };
            let limit = v["limit"].as_u64().unwrap_or(0) as usize;
            if v["demo"].as_bool() == Some(true) {
                return chartizer_data::screener::run_demo(&screen, limit);
            }
            let syms = strings("symbols");
            match chartizer_data::screener::run(&screen, v["symbols"].is_array().then_some(syms.as_slice()), limit) {
                Ok(t) => t,
                Err(e) => json!({"error": e.to_string()}),
            }
        }
    }
}

/// `cz_call` for Rust shells (the Linux app): the same functions on a parsed request.
/// One quote's text from [price, previousClose, ext?, extLabel?] (`quoteText`).
pub(crate) fn quote_text_of(symbol: &str, q: &serde_json::Value) -> serde_json::Value {
    let n = |i: usize| q[i].as_f64();
    chartizer_core::format::quote_text(symbol, n(0).unwrap_or(0.0), n(1).unwrap_or(0.0), n(2), q[3].as_str())
}

pub fn call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::layouts::{same_setup, GridPreset, LayoutFile};
    use serde_json::{json, Value};
    let file = || LayoutFile::parse(v["file"].as_str().unwrap_or(""));
    let r = match v["fn"].as_str().unwrap_or("") {
        "loadFetch" => load::fetch(v),
        // The read-only list's id, for the pickers that leave it out.
        "portfoliosListId" => json!(chartizer_core::watchlist::PORTFOLIOS_ID),
        "gridPresets" => Value::Array(
            GridPreset::presets()
                .into_iter()
                .map(|(n, ps)| json!({"count": n, "presets": ps.iter().map(|p| json!({"preset": p.to_json(), "name": p.name()})).collect::<Vec<_>>()}))
                .collect(),
        ),
        // Menus defined once (menus.rs): a watchlist row's, a section header's, the watchlists menu, a list tab's; a
        // section's name as shown.
        "rowMenu" => chartizer_core::menus::row(v),
        "sectionMenu" => chartizer_core::menus::section_header(v),
        "watchlistsMenu" => chartizer_core::menus::watchlists(v),
        "listTabMenu" => chartizer_core::menus::list_tab(v),
        "sectionTitle" => serde_json::json!({"title": chartizer_core::menus::section_title(v["name"].as_str().unwrap_or(""))}),
        // What quotes show (format.rs `quote_text`), for every watchlist row and the quote at the top:
        // {quotes: {symbol: [price, previousClose, ext?, extLabel?]}} → {symbol: {price, change, dir, move, ext?, …}}.
        "quoteText" => Value::Object(
            v["quotes"]
                .as_object()
                .map(|m| m.iter().map(|(k, q)| (k.clone(), quote_text_of(k, q))).collect())
                .unwrap_or_default(),
        ),
        "gridParse" => GridPreset::parse(v["text"].as_str().unwrap_or("")).map(|p| p.to_json()).unwrap_or(Value::Null),
        "gridFrames" => {
            let p = GridPreset::from_json(&v["preset"]).unwrap_or_else(GridPreset::single);
            let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let outer: Vec<f64> = v["outer"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let inner: Vec<Vec<f64>> = v["inner"].as_array().map(|a| a.iter().map(|r| r.as_array().map(|r| r.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            json!(p.frames(f("w"), f("h"), f("gap"), &outer, &inner).iter().map(|r| [r.0, r.1, r.2, r.3]).collect::<Vec<_>>())
        }
        // Grid dividers and the crypto Feed menu: see `grid_call` and `crypto_call`.
        "gridDivider" | "gridDrag" | "gridEven" | "gridShares" => grid_call::call(v),
        f if f.starts_with("cryptoFeed") => crypto_call::call(v),
        "chartTypeMenu" => serde_json::json!({"items": chartizer_core::menus::chart_type(v)}),
        // A crypto symbol's or an index name's source menu (menus.rs `crypto_feed` / `index_feed`): `{"symbol",
        // "listId", "inList"}`; the markets come from the exchanges (network on the first call).
        "feedMenu" => {
            let sym = v["symbol"].as_str().unwrap_or("");
            let (l, a) = (v["inList"].clone(), v["listId"].clone());
            match chartizer_data::index::info(sym) {
                Some(info) => serde_json::json!({"items": chartizer_core::menus::index_feed(&serde_json::json!({"info": info, "inList": l, "listId": a}))}),
                None => {
                    let menu = chartizer_data::crypto::feed_menu(sym);
                    serde_json::json!({"source": menu["source"].clone(), "items": chartizer_core::menus::crypto_feed(&serde_json::json!({"menu": menu, "inList": l, "listId": a}))})
                }
            }
        }
        // The indicator picker's rows (menus.rs `indicator_picker`).
        "indicatorPicker" => serde_json::json!({"items": chartizer_core::menus::indicator_picker(v), "footer": chartizer_core::menus::indicator_picker_footer(v)}),
        // Settings' sections, its General / Appearance / Chart rows and the reset question (settings_ui.rs).
        // A list's rows that show, with collapsed sections' tickers left out: {symbols, list, collapsed: the saved keys}.
        "watchRows" => json!({"rows": chartizer_core::watchlist::shown_rows(&texts(&v["symbols"]), v["list"].as_str().unwrap_or(""), &texts(&v["collapsed"]))}),
        // Collapses or expands a section: {list, name, collapsed: the saved keys} → the keys to save.
        "toggleSection" => json!({"collapsed": chartizer_core::watchlist::set_collapsed(v["list"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""), None, &texts(&v["collapsed"]))}),
        // A move's green and red, wherever a number is up or down outside the chart.
        "moveColors" => chartizer_core::format::move_colors(),
        // A stepper row's label with its value: {row, value} ("Right Margin: 6 bars").
        "stepperText" => json!({"text": chartizer_core::settings_ui::stepper_label(&v["row"], v["value"].as_i64().unwrap_or(0))}),
        "settingsUi" => chartizer_core::settings_ui::all(v["platform"].as_str().unwrap_or(""), &v["prefs"]),
        // What a window's charts follow (menus.rs `grid_sync`): the toggles and their title.
        "gridSyncItems" => serde_json::json!({"title": chartizer_core::menus::GRID_SYNC_TITLE, "items": chartizer_core::menus::grid_sync(&v["sync"])}),
        // What the phone's or tablet's window has room for (screen.rs).
        "screenLayout" => chartizer_core::screen::layout(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0)),
        // The phones' chart menu (menus.rs `phone_chart`); "layouts" may be given as layouts.json's text in "file".
        "phoneChartMenu" => {
            let mut v = v.clone();
            if v["layouts"].is_null() {
                v["layouts"] = file().menu();
                v["layouts"]["modified"] = v["layout"]["modified"].clone();
            }
            serde_json::json!({"items": chartizer_core::menus::phone_chart(&v)})
        }
        "layoutsMenu" => file().menu(),
        // The Layouts menu's items (menus.rs `layouts`) for layouts.json and whether the chart differs from the layout.
        "layoutMenuItems" => {
            let mut m = file().menu();
            m["modified"] = v["modified"].clone();
            serde_json::json!({"items": chartizer_core::menus::layouts(&m)})
        }
        "layoutsApply" => {
            let mut f = file();
            if f.apply(&v["op"]) { Value::String(f.to_json().to_string()) } else { Value::Null }
        }
        "layoutGet" => file().get(v["id"].as_str().unwrap_or("")).cloned().unwrap_or(Value::Null),
        "sameSetup" => json!(same_setup(&v["a"], &v["b"])),
        // Which of the toolbar's symbol panels apply to a symbol (the Mac's panelsGroup): Financials and Options are
        // greyed out where they don't, the futures curve's button shows only for a future with a curve.
        "panelsFor" => {
            let sym = v["symbol"].as_str().unwrap_or("").trim();
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let now = chartizer_core::futures::Now::new(at, chartizer_core::timezones::exchange_zone(sym));
            json!({
                "financials": chartizer_core::symbols::has_financials(sym, now),
                "options": !matches!(chartizer_core::option_chain::OptionVenue::of(sym, now), chartizer_core::option_chain::OptionVenue::None),
                "curve": chartizer_core::futures::CurveSpec::of(sym, now).is_some(),
            })
        }
        // A future's contract menu (futures.rs `contract_choices_json`): the front, next and third month, then the
        // dated contracts; "choices" empty where there is nothing to switch to.
        "contractChoices" => {
            let sym = v["symbol"].as_str().unwrap_or("").trim();
            chartizer_core::futures::contract_choices_json(sym, chartizer_core::names::now())
        }
        // Blocks (network). `reportedOn` (unix seconds, optional): adds "reportedQuarter", the key of the quarter an
        // earnings release on that date reports (the E marker's popover).
        "financials" => match chartizer_data::financials(v["symbol"].as_str().unwrap_or("").trim()) {
            Ok(f) => {
                let mut j = f.to_json();
                if let Some(t) = v["reportedOn"].as_f64() {
                    j["reportedQuarter"] = json!(f.quarter_reported_on(t).map(|p| p.key.clone()));
                }
                j
            }
            Err(e) => json!({"error": e.to_string()}),
        },
        // The cache folder (Settings): {"bytes","files","limit","text"}; "Clear cache" → {"files","bytes"} removed.
        "cacheStatus" => chartizer_data::cache::status().to_json(),
        "cacheClear" => {
            let (n, b) = chartizer_data::cache::clear();
            json!({"files": n, "bytes": b})
        }
        // The futures curve window: {"fn":"curveView","symbol","overlays":"1M,1Y","w","h","dark","hover"(x),"demo"}.
        "curveView" => {
            use chartizer_core::curve_view;
            use chartizer_core::futures::{CurveSpec, Now};
            let sym = v["symbol"].as_str().unwrap_or("").trim();
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let spec = CurveSpec::of(sym, Now::new(t, chartizer_core::timezones::exchange_zone(sym)));
            let cs = match &spec {
                Some(sp) if v["demo"].as_bool() == Some(true) => curve_view::demo(sp, t),
                Some(sp) => chartizer_data::curve(sp),
                None => vec![],
            };
            let w = v["w"].as_f64().unwrap_or(860.0);
            let overlays = curve_view::parse_overlays(v["overlays"].as_str().unwrap_or("1M"));
            let hover = v["hover"].as_f64().and_then(|x| curve_view::index_at(cs.len(), w, x));
            let mut r = curve_view::view(spec.as_ref(), &cs, &overlays, t, w, v["h"].as_f64().unwrap_or(300.0), v["dark"].as_bool().unwrap_or(false), hover);
            if spec.is_none() {
                r["empty"] = json!(chartizer_core::words::w("curveNone"));
            }
            r
        }
        // The Financials window: its words, tabs and the tab to open on ({"fn":"finWords","phone","tab"}), and a tab's
        // content (see `fin_view_call`).
        "finWords" => chartizer_core::fin_view::words(v["phone"].as_bool() == Some(true), v["tab"].as_str()),
        "finView" => fin_view_call(&v),
        "eventDetail" => event_detail_call(&v),
        // The Options window: see `options_view_call`. Blocks (network) unless "demo".
        "optionsView" => options_view_call(&v),
        // Portfolios: see `portfolio_call`.
        "setPortfolios" | "portfolioView" | "portfolioEdit" => portfolio_call(v),
        // AI control: the MCP tools, and how a shell routes a command (`control::info`).
        "controlInfo" => control::info(v["command"].as_str().unwrap_or("")),
        // Shell commands' shared logic: a grid's shared / own timeframes, the bubble show_event_card means.
        // How many agent steps the core can undo (a shell keeping its own window steps orders them by it).
        "controlUndoDepth" => serde_json::json!({"depth": control::undo_depth()}),
        "controlShellSupports" => serde_json::json!({"supported": control::shell_supports(v["command"].as_str().unwrap_or(""), v["platform"].as_str().unwrap_or(""))}),
        // A grid's name ("2x1", "1+2"…) and its charts' indicators by short name, for a shell's list_windows.
        "gridName" => serde_json::json!({"name": GridPreset::from_json(&v["preset"]).map(|p| p.name()).unwrap_or_default()}),
        "studyShorts" => Value::Array(v["kinds"].as_array().into_iter().flatten().filter_map(|k| StudyKind::from_name(k.as_str().unwrap_or(""))).map(|k| serde_json::json!(k.short())).collect()),
        "controlPaneIntervals" => control::pane_intervals(v).unwrap_or_else(|e| serde_json::json!({"error": e})),
        "controlEventCard" => control::event_card(&v["spots"], &v["args"], std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)),
        // Settings sync through a picked folder: see `sync_call`.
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
            let mut r = chartizer_core::names::names_json(&syms, v["futuresNames"].as_bool().unwrap_or(true), now);
            // The watchlist's "D" (delayed) / "EOD" badge (FeedDelay.swift's DelayBadge): `delay` null when real-time.
            if let Some(m) = r.as_object_mut() {
                for (sym, e) in m.iter_mut() {
                    let d = chartizer_data::fred::badge(sym, chartizer_core::feeds::feed_delay(sym, None, now));
                    e["delay"] = match &d {
                        Some(chartizer_core::feeds::FeedDelay::Delayed { .. }) => json!({"kind": "delayed", "badge": "D", "tooltip": d.as_ref().map(|d| d.tooltip())}),
                        Some(chartizer_core::feeds::FeedDelay::EndOfDay { .. }) => json!({"kind": "eod", "badge": "EOD", "tooltip": d.as_ref().map(|d| d.tooltip())}),
                        None => Value::Null,
                    };
                }
            }
            r
        }
        // Index names' sources (the Feed menu): `{"fn":"indexFeeds","symbol"}` → list_index_feeds' answer or null;
        // `{"fn":"indexFeedSet","prefs","symbol","feed"}` (feed "automatic" for none) → `{"prefs"}` (the new prefs.json
        // text, picks loaded) or `{"error"}`. `{"fn":"perpStats","symbol","demo"?}` (blocks) → get_perp_stats' answer,
        // with "line" ("funding 0.0013%/1h · OI $1.24B"), or `{"error"}`.
        // A chart style row's change (style_ui.rs): {"row", "value"} → {"style"} or {"prefs"} to save.
        "styleEdit" => chartizer_core::style_ui::edit(v["row"].as_str().unwrap_or(""), &v["value"]),
        // A typed date: {"text", "dayFirst"} → {"y", "m", "d", "minutes"} or null.
        "dateParse" => date_parse(v),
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
        // The stock screener (chartizer_core::screener; prefs.json "screener.screens").
        // `{"fn":"screener","prefs","watchlists":[name]}` → `{"saved":[screen],"builtin":[screen],"fields","groups","universes"}`;
        // `{"fn":"screenerEdit","prefs","op":{"op":"save","screen"}|{"op":"delete"|"rename","id"|"name","to"?}|{"op":"reset"}}`
        // → `{"prefs"}` (the new prefs.json text) or `{"error"}`;
        // `{"fn":"screenerRun","screen":{…},"symbols":[…]?,"limit"?,"demo"?}` (blocks on the network; `symbols`: the
        // rows of the watchlist a watchlist screen names) → the results table (`Screen::table`) or `{"error"}`.
        // `{"fn":"baskets"}` → `{"baskets": [{id, label, count, sector}]}` (baskets.rs); `{"fn":"basketHoldings","basket","demo"?}`
        // (blocks on the network) → `{"name", "holdings": [{symbol, weight}]}` for portfolioEdit's "new", or `{"error"}`.
        "screener" | "screenerEdit" | "screenerAddText" | "screenerRun" | "baskets" | "basketHoldings" => screener_call(v["fn"].as_str().unwrap_or(""), v),
        "indexFeeds" => chartizer_data::index::info(v["symbol"].as_str().unwrap_or("")).unwrap_or(Value::Null),
        "indexFeedSet" => match chartizer_data::index::set_choice(v["prefs"].as_str().unwrap_or("{}"), v["symbol"].as_str().unwrap_or(""), v["feed"].as_str()) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"error": e}),
        },
        "perpStats" => {
            let r = control::run(None, &json!({"command": "get_perp_stats", "args": {"symbol": v["symbol"]}, "state": {"demo": v["demo"]}}));
            if r["ok"] == true { r["result"].clone() } else { json!({"error": r["error"]}) }
        }
        // The options builder AI control edits (Options window): `{"fn":"optionsBuilder","set"?}` → `{"strategy":
        // {name, symbol, multiplier, model, rate, yield, view, legs: [{kind, quantity, strike, expiry, price, iv}]}, "spot",
        // "daysForward", "ivShift"}` or null; `set` (that shape, or null) puts the window's strategy there first.
        "optionsBuilder" => control::options_builder(v),
        // `{"fn":"savedStrategies","text"}` (strategies.json) → `{"items":[{"name","id","label"}]}`, the Saved menu.
        "savedStrategies" => json!({"items": chartizer_core::strategies::menu_json(v["text"].as_str().unwrap_or(""))}),
        // Ticker logos: which one (logoKind), the disk copy, fetch / re-check, keep (swift_data.rs; chartizer_data::logos).
        f if f.starts_with("logo") => swift_call::call(v),
        // The Mac and iOS apps (swift_call.rs; they call it through cz_swift_call).
        f if f.starts_with("swift.") => swift_call::call(v),
        other => json!({"error": format!("unknown fn {other}")}),
    };
    r
}

/// Live quotes (`chartizer_data::stream`): `{"fn":"streamSet","symbols":[…],"charts"?:[the symbols charts show: kept
/// live at the chart's pace; streamPoll's "charts" lists those whose quote changed, redraw the charts then],"collapsed"?:[section
/// names: with the list's "###SECTION" headers among `symbols`, the rows under these aren't quoted or streamed],"active"?:true,"visible"?:true,"demo"?:false,"flash"?:true}`
/// keeps those symbols live (websocket trades for crypto, polling for the rest at pace.rs's pace; `visible` false: a
/// minimised or hidden window, nothing asked or streamed) → `{"ok":true}`; `{"fn":"streamWait","ms"?:30000}` blocks until
/// something changed (or `ms` passed) and answers like `streamPoll` (shells loop on it off the UI thread);
/// `{"fn":"streamPoll"}` → `{"quotes":{"SYM":[price, previousClose, ext or null, extLabel ("pre" / "post") or null]},"missing":{"SYM":"FRED key needed"} (rows
/// with no quote and the reason to show in their place),"flash":{"SYM":"up"|"down"},"streaming":[…],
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
            stream::set_symbols_charts(&syms, &charts, v["active"].as_bool().unwrap_or(true), v["visible"].as_bool().unwrap_or(true), v["demo"].as_bool().unwrap_or(false));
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

/// Portfolios (portfolios.json's text is `file`, in the Swift app's shape; see `chartizer_core::portfolios`).
///
/// - `{"fn":"setPortfolios","file"}` → `{"count","symbols":["PF:…"]}`: the portfolios "PF:NAME" / "PFGEO:NAME" chart
///   (through `cz_chart_load`, compares and `cz_quotes`). Call at launch and whenever the file changes.
/// - `{"fn":"portfolioView","file","id"?|"symbol"?,"draft"?,"fetch"?}` → `portfolios::view` (the editor's content),
///   or `{"error"}`. `draft`: an unsaved portfolio in the Swift shape to show instead. `fetch` true blocks: builds the
///   daily series of every portfolio not built yet (gains, "now") and asks for quotes of holdings whose currency isn't
///   known; otherwise only what's already loaded is used.
/// - `{"fn":"portfolioEdit","file","op","watchlists"?}` → `{"file","changed","id","watchlists","error"?}`: `op` as
///   `PortfoliosFile::apply`; `file` is the new portfolios.json text, `id` the portfolio to show next, `watchlists`
///   the new watchlists.json text when `watchlists` was given and changed (renames followed, the "Portfolios" list
///   kept in step), else null. On a change the book is set too.
fn portfolio_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::portfolios::{self, PortfoliosFile, SavedPortfolio};
    use serde_json::{json, Value};
    let file = PortfoliosFile::parse(v["file"].as_str().unwrap_or(""));
    match v["fn"].as_str().unwrap_or("") {
        "setPortfolios" => {
            chartizer_data::set_portfolios(&file);
            json!({"count": file.portfolios.len(), "symbols": file.portfolios.iter().map(SavedPortfolio::symbol).collect::<Vec<_>>()})
        }
        "portfolioView" => {
            let p = if v["draft"].is_object() {
                SavedPortfolio::from_json(&v["draft"])
            } else if let Some(id) = v["id"].as_str() {
                file.by_id(id).cloned()
            } else if let Some(sym) = v["symbol"].as_str() {
                file.find(sym).cloned()
            } else {
                file.portfolios.first().cloned()
            };
            let Some(p) = p else { return json!({"error": "No such portfolio"}) };
            if v["fetch"].as_bool() == Some(true) {
                use chartizer_data::portfolio::{self as dp, Net};
                let unknown: Vec<String> = p
                    .holdings
                    .iter()
                    .map(|h| h.holding.symbol.trim().to_uppercase())
                    .filter(|s| !s.is_empty() && chartizer_data::currency(s).is_none())
                    .collect();
                let mut todo: Vec<&SavedPortfolio> = file.portfolios.iter().collect();
                if !todo.iter().any(|q| q.fingerprint() == p.fingerprint()) {
                    todo.push(&p);
                }
                std::thread::scope(|s| {
                    s.spawn(|| chartizer_data::quotes(&unknown));
                    for q in todo {
                        if dp::result(q).is_none() && q.engine().problems().is_empty() {
                            s.spawn(move || dp::series(q, chartizer_core::Interval::D1, &Net { extended: false }).ok());
                        }
                    }
                });
            }
            let result = chartizer_data::portfolio::result(&p);
            let gain = |id: &str| {
                let q = file.by_id(id)?;
                let r = chartizer_data::portfolio::result(q)?;
                let v = r.bars.last()?.close;
                (q.start_value > 0.0).then(|| (v / q.start_value - 1.0) * 100.0)
            };
            portfolios::view(&file, &p, result.as_ref(), &|s| chartizer_data::currency(s), &gain)
        }
        "portfolioEdit" => {
            let mut new = file.clone();
            // "new" with "watchlist" (a list's name or id): the portfolio holds that list's symbols, equally
            // weighted, and takes its name unless one is given.
            let mut op = v["op"].clone();
            if let Some(want) = op["watchlist"].as_str().map(str::to_string) {
                let lists = v["watchlists"].as_str().and_then(chartizer_core::watchlist::WatchlistFile::parse);
                let Some(l) = lists.as_ref().and_then(|f| f.watchlists.iter().find(|l| l.id.eq_ignore_ascii_case(&want) || l.name.eq_ignore_ascii_case(want.trim()))) else {
                    return json!({"file": file.to_json(), "changed": false, "id": Value::Null, "watchlists": Value::Null, "error": format!("No watchlist {want}")});
                };
                op["symbols"] = json!(l.symbols);
                if op["name"].as_str().is_none_or(|n| n.trim().is_empty()) {
                    op["name"] = json!(l.name);
                }
            }
            match new.apply(&op) {
                Ok(id) => {
                    let changed = new != file;
                    if changed {
                        chartizer_data::set_portfolios(&new);
                    }
                    let wl = v["watchlists"].as_str().and_then(chartizer_core::watchlist::WatchlistFile::parse).and_then(|mut w| {
                        portfolios::sync_watchlists(&file, &new, &mut w).then(|| w.to_json())
                    });
                    json!({"file": new.to_json(), "changed": changed, "id": id, "watchlists": wl})
                }
                Err(e) => json!({"file": file.to_json(), "changed": false, "id": Value::Null, "watchlists": Value::Null, "error": e}),
            }
        }
        _ => Value::Null,
    }
}

/// `{"fn":"optionsView","symbol","expiry"?,"demo"?,"reload"?,"phone"?,"w","h","dark","strategy"?,"edits"?,"ivShift"?,
/// "date"?,"daysForward"?,"hover"?,"columns"?,"strikes"?,"allStrikes"?,"twoSidedOnly"?}`.
/// `expiry`: unix seconds or "YYYY-MM-DD" (nearest listed; none: the one about a month out). `reload`: ask the source
/// again. `strategy`: `{"preset":"Iron Condor","width"?:1}`, the last answer's "state", or `{"name"?,"legs":[{"kind":
/// "C"|"P"|"U","quantity","strike","expiry"?,"price"?,"iv"?}]}`, plus an optional `"view":{"lo","hi","pnlLo"?,
/// "pnlHi"?}` (payoff zoom). `edits`: changes to its legs, in order (options_view.rs `edit`). `date`: unix seconds of the
/// "on date" curve (or `daysForward` from now; default today). `hover`: x in points over the payoff chart.
/// Answer: `{"title","chain","underlying","words","columnsCatalog","presets","strategy","state","payoff"}`: `state` goes
/// back with the next request, `payoff` is the stats with `"ops"` (the draw list, `session::ops_json`) or null without
/// legs. A future has no chain (null, with why in "note") and its legs are priced by the model. `{"error"}` when the
/// chain didn't load.
fn options_view_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::option_chain::{self as oc, OptionChain, OptionVenue};
    use chartizer_core::options::{OptionStrategy, PayoffView};
    use chartizer_core::options_view as ov;
    use serde_json::{json, Value};
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let demo = v["demo"].as_bool() == Some(true);
    let phone = v["phone"].as_bool() == Some(true);
    let sym = v["symbol"].as_str().unwrap_or("").trim().to_string();
    let expiry = oc::num(&v["expiry"]).filter(|t| *t > 1e8).or_else(|| v["expiry"].as_str().and_then(oc::parse_day));
    if v["reload"].as_bool() == Some(true) {
        chartizer_data::forget_options(&sym);
    }
    let load = |e: Option<f64>| -> Result<OptionChain, String> {
        if demo {
            Ok(ov::demo(&sym, e, now))
        } else {
            chartizer_data::options(&sym, e).map_err(|e| e.to_string())
        }
    };
    let at = chartizer_core::futures::Now::new(now, chrono_tz::America::New_York);
    let future = !demo && matches!(OptionVenue::of(&sym, at), OptionVenue::Futures(_));
    let loaded = if future { chartizer_data::futures_options_base(&sym).map(|b| (None, Some(b))) } else { load(expiry).map(|c| (Some(c), None)) };
    let (chain, base) = match loaded {
        Ok(x) => x,
        Err(e) => return json!({"error": e, "words": ov::words(phone, 100.0), "presets": ov::presets_json(), "columnsCatalog": ov::columns_catalog()}),
    };
    let desk = match (&chain, base) {
        (Some(c), _) => ov::Desk::of(c, now),
        (None, Some((base, spot, default_iv))) => ov::Desk { chain: None, base, spot, default_iv, now },
        (None, None) => return Value::Null,
    };
    let st = &v["strategy"];
    let mut strategy = if let Some(p) = st["preset"].as_str().and_then(chartizer_core::presets::named) {
        let next = chain.as_ref().and_then(|c| ov::later_expiry(p, c)).and_then(|e| load(Some(e)).ok());
        let mut s = OptionStrategy { name: p.name.to_string(), ..desk.base.clone() };
        s.legs = ov::preset_legs(p, &s, desk.chain, next.as_ref(), desk.spot, desk.default_iv, st["width"].as_i64().unwrap_or(1).max(1), now);
        s
    } else {
        ov::strategy_from(&st["legs"], &desk, st["name"].as_str())
    };
    if let (Some(lo), Some(hi)) = (st["view"]["lo"].as_f64(), st["view"]["hi"].as_f64()) {
        strategy.view = Some(PayoffView::clamped(lo, hi, desk.spot, st["view"]["pnlLo"].as_f64(), st["view"]["pnlHi"].as_f64()));
    }
    for e in v["edits"].as_array().into_iter().flatten() {
        ov::edit(&mut strategy, e, &desk);
    }
    let mut opts = ov::ChainOptions::default();
    if let Some(c) = v["columns"].as_array() {
        opts.columns = c.iter().filter_map(|x| x.as_str().map(String::from)).collect();
    }
    opts.strikes = v["strikes"].as_u64().map(|n| n.clamp(3, 60) as usize).unwrap_or(opts.strikes);
    opts.all_strikes = v["allStrikes"].as_bool().unwrap_or(opts.all_strikes);
    opts.two_sided_only = v["twoSidedOnly"].as_bool().unwrap_or(opts.two_sided_only);
    let date = v["date"].as_f64().or_else(|| v["daysForward"].as_f64().map(|d| now + d * 86400.0)).unwrap_or(now).max(now);
    let payoff = (!strategy.legs.is_empty() && desk.spot > 0.0).then(|| {
        let (w, h) = (v["w"].as_f64().unwrap_or(400.0), v["h"].as_f64().unwrap_or(250.0));
        let (mut stats, ops) = ov::payoff(&strategy, desk.spot, now, date, v["ivShift"].as_f64().unwrap_or(0.0).clamp(-0.5, 0.5), w, h, v["dark"].as_bool().unwrap_or(false), v["hover"].as_f64());
        stats["ops"] = json!(session::ops_json(&ops));
        stats
    });
    let mut words = ov::words(phone, strategy.multiplier);
    words["strikesShown"] = json!(ov::strikes_text(opts.strikes));
    json!({
        "title": format!("{} {}", chartizer_core::symbols::display(&sym), words["title"].as_str().unwrap_or("")),
        "underlying": desk.spot, "underlyingText": chartizer_core::format::fmt(desk.spot),
        "chain": chain.as_ref().map(|c| ov::chain(c, &opts, Some(&strategy), now)),
        // The line under the title: the price, the volatility at the money, the source.
        "subtitle": match &chain {
            Some(c) => ov::subtitle(c, phone),
            None => chartizer_core::format::fmt(desk.spot),
        },
        "note": if future { words["noChain"].clone() } else { Value::Null },
        "words": words,
        "columnsCatalog": ov::columns_catalog(),
        "presets": ov::presets_json(),
        "strategy": ov::strategy_view(&strategy, &desk, &opts),
        "state": ov::strategy_state(&strategy),
        "payoff": payoff.unwrap_or(Value::Null),
    })
}

/// OptionMath for the Swift apps (RustCore.swift), without text in between: `op` 0 price, 1 greeks
/// (delta, gamma, theta, vega, rho into `out[0..5]`), 2 implied volatility (`x` the price; returns 0 when there is none),
/// 3 ncdf(`s`), 4 npdf(`s`), 5 years(expiry `s`, from `k`). `x` is the volatility for 0 and 1. Returns 1, or -1 for an
/// unknown op.
#[no_mangle]
pub extern "C" fn cz_option_math(op: i32, call: i32, s: f64, k: f64, t: f64, r: f64, q: f64, x: f64, out: *mut f64) -> i32 {
    if out.is_null() {
        return -1;
    }
    let (rc, o) = std::panic::catch_unwind(|| {
        let mut o = [0.0; 5];
        (swift_call::option_math(op, call != 0, [s, k, t, r, q, x, 0.0], &mut o), o)
    })
    .unwrap_or((-1, [0.0; 5]));
    let dst = unsafe { std::slice::from_raw_parts_mut(out, 5) };
    dst.copy_from_slice(&o);
    rc
}

/// Symbol search: `[{"symbol","display","name","exchange","kind"}, …]`. `watchlist`: a JSON array of the watchlists'
/// symbols; `online` 0 gives the instant offline part only (no network), 1 adds Yahoo's search (blocks).
#[no_mangle]
pub extern "C" fn cz_search(query: *const c_char, watchlist: *const c_char, online: i32) -> *mut c_char {
    let wl: Vec<String> = serde_json::from_str(&s(watchlist)).unwrap_or_default();
    let hits = chartizer_data::search(&s(query), &wl, online != 0);
    out(serde_json::Value::Array(hits.iter().map(|h| h.to_json()).collect()).to_string())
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
    c.apply_live(now, chartizer_data::pace::live_rules(&sym, time, c.prefs.extended_hours, now));
}

/// Picker contents as JSON: `{"intervals":[…],"types":[…] (saved names),"typeLabels":[…] (shown, Title Case)}` (the
/// indicator picker is the session's "indicatorPicker").
#[no_mangle]
pub extern "C" fn cz_catalog() -> *mut c_char {
    let v = serde_json::json!({
        "intervals": session::PICKER_INTERVALS.iter().map(|i| i.name()).collect::<Vec<_>>(),
        "types": ChartType::ALL.iter().map(|t| t.name()).collect::<Vec<_>>(),
        "typeLabels": ChartType::ALL.iter().map(|t| t.label()).collect::<Vec<_>>(),
    });
    out(v.to_string())
}

/// Quotes for comma-separated symbols, fetched in parallel. Blocks.
#[no_mangle]
pub extern "C" fn cz_quotes(symbols: *const c_char) -> *mut c_char {
    let syms: Vec<String> = s(symbols).split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let mut m = serde_json::Map::new();
    for (k, q) in chartizer_data::quotes(&syms) {
        m.insert(k, serde_json::json!([q.price, q.previous_close]));
    }
    out(serde_json::Value::Object(m).to_string())
}

/// The display name of a symbol ("COINBASE:BTCUSD" → "BTCUSD").
#[no_mangle]
pub extern "C" fn cz_display(symbol: *const c_char) -> *mut c_char {
    out(chartizer_core::symbols::display(&s(symbol)))
}

/// A price formatted as the apps show it.
#[no_mangle]
pub extern "C" fn cz_format_price(v: f64) -> *mut c_char {
    out(chartizer_core::format::fmt(v))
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

/// A new list or watchlist id (upper-case UUID) from 32 hex digits of randomness.
#[no_mangle]
pub extern "C" fn cz_uuid(seed: *const c_char) -> *mut c_char {
    let hex = s(seed);
    let mut b = [0u8; 16];
    for (i, x) in b.iter_mut().enumerate() {
        *x = hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
    }
    out(watchlist::uuid_from(b))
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

/// The Financials window's content: `{"fn":"finView","symbol","demo","cached", …}` with fin_view::page's query. "cached":
/// the copy kept from the last time, at once and without the network (`{"uncached": true}` without one), which the
/// window shows while the same call without "cached" refreshes it. A failure is `{"error", "heading"}`. Blocks (network).
pub(crate) fn fin_view_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::fin_view;
    let demo = v["demo"].as_bool() == Some(true);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let sym = v["symbol"].as_str().unwrap_or("").trim().to_string();
    let cached = !demo && v["cached"].as_bool() == Some(true);
    // Dividends come from their own request, in parallel with the financials.
    let divs = (v["tab"].as_str() == Some("dividends")).then(|| {
        let sym = sym.clone();
        std::thread::spawn(move || {
            if demo {
                fin_view::demo_dividends(now)
            } else if cached {
                chartizer_data::dividends_cached(&sym).unwrap_or_default()
            } else {
                chartizer_data::dividends(&sym)
            }
        })
    });
    let fin = if demo {
        Ok(fin_view::demo(now))
    } else if cached {
        match chartizer_data::financials_cached(&sym) {
            Some((f, _)) => Ok(f),
            None => return serde_json::json!({"uncached": true}),
        }
    } else {
        chartizer_data::financials(&sym)
    };
    match fin {
        Ok(f) => {
            let (d, s) = divs.and_then(|h| h.join().ok()).unwrap_or_default();
            fin_view::page(&f, &d, &s, &sym, v, now)
        }
        Err(e) => serde_json::json!({"error": e.to_string(), "heading": fin_view::none_for(&sym)}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let _state = crate::test_state();
        let h = cz_chart_new(0);
        let iv = CString::new("D").unwrap();
        let sym = CString::new("spy").unwrap();
        assert!(cz_chart_load(h, sym.as_ptr(), iv.as_ptr(), 1).is_null());
        let st = CString::new("BB,RSI").unwrap();
        cz_chart_set_studies(h, st.as_ptr());
        let r = cz_chart_render(h, 800.0, 500.0);
        let json = unsafe { CStr::from_ptr(r) }.to_str().unwrap().to_string();
        cz_free(r);
        assert!(json.starts_with("[{\"k\":\"f\""));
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
        let wl = r#"{"version":1,"watchlists":[{"id":"L1","name":"Watchlist","symbols":["SPY"]}],"selectedListID":"L1"}"#;
        let r = call(&json!({"fn": "portfolioEdit", "file": "", "watchlists": wl,
            "op": {"op": "new", "id": "11111111-1111-4111-8111-111111111111", "name": "Sixty Forty"}}));
        assert_eq!(r["changed"], true);
        assert_eq!(r["id"], "11111111-1111-4111-8111-111111111111");
        let file = r["file"].as_str().unwrap().to_string();
        assert!(file.starts_with("[\n  {\n    \"base\" : \"USD\""), "{file}");
        let w: serde_json::Value = serde_json::from_str(r["watchlists"].as_str().unwrap()).unwrap();
        assert_eq!(w["watchlists"][1]["symbols"], json!(["PF:SIXTY_FORTY"]));
        // The book is set: the symbol resolves (a clash of names is an error and changes nothing).
        assert!(chartizer_data::portfolio::portfolio("PF:SIXTY_FORTY").is_some());
        // Rows and the chart show it by its own name.
        assert_eq!(chartizer_core::symbols::display("PF:SIXTY_FORTY"), "Sixty Forty");
        assert_eq!(chartizer_core::symbols::display("PFGEO:SIXTY_FORTY"), "Sixty Forty (geometric)");
        let r2 = call(&json!({"fn": "portfolioEdit", "file": file, "op": {"op": "new", "name": "x"}}));
        let r3 = call(&json!({"fn": "portfolioEdit", "file": r2["file"], "op": {"op": "rename", "id": r2["id"], "name": "sixty-forty"}}));
        assert_eq!(r3["changed"], false);
        assert_eq!(r3["error"], "Another portfolio already has this name.");
        let r = call(&json!({"fn": "portfolioEdit", "file": file, "op": {"op": "setHolding", "id": "11111111-1111-4111-8111-111111111111", "holding": 1, "weight": 50}}));
        let v = call(&json!({"fn": "portfolioView", "file": r["file"], "symbol": "PF:SIXTY_FORTY"}));
        assert_eq!(v["weightSummary"], "Long 110 % · Short 0 % · Cash -10 %");
        assert_eq!(v["problems"], json!(["Longs add up to more than 100 % (no leverage)."]));
        assert!(v["now"].is_null());
        let s = call(&json!({"fn": "setPortfolios", "file": file}));
        assert_eq!(s, json!({"count": 1, "symbols": ["PF:SIXTY_FORTY"]}));
        assert_eq!(call(&json!({"fn": "portfolioView", "file": file, "id": "nope"}))["error"], "No such portfolio");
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
        let v = call(serde_json::json!({"fn": "optionsView", "symbol": "SPY", "demo": true, "w": 420, "h": 250, "dark": true,
            "strategy": {"preset": "Call Calendar"}, "daysForward": 5, "ivShift": 0.1}));
        assert!(v["error"].is_null(), "{v}");
        assert_eq!(v["chain"]["rows"].as_array().unwrap().len(), 31);
        assert_eq!(v["strategy"]["legs"].as_array().unwrap().len(), 2);
        assert_ne!(v["strategy"]["legs"][0]["expiry"], v["strategy"]["legs"][1]["expiry"]);
        assert!(v["payoff"]["ops"].as_str().unwrap().starts_with('['));
        assert_eq!(v["payoff"]["daysForward"], 5.0);
        let e = v["chain"]["expiries"][3]["day"].as_str().unwrap().to_string();
        let v = call(serde_json::json!({"fn": "optionsView", "symbol": "SPY", "demo": true, "expiry": e,
            "strategy": {"legs": [{"kind": "P", "quantity": -1}], "view": {"lo": 500, "hi": 650}}}));
        assert_eq!(v["chain"]["expiry"]["day"], e);
        assert_eq!(v["payoff"]["priceRange"][0], 500.0);
        let v = call(serde_json::json!({"fn": "optionsView", "symbol": "SPY", "demo": true}));
        assert!(v["payoff"].is_null() && v["presets"].is_array());
    }
}

/// Custom themes (themes.json, the Swift app's shape). The shell loads the file once with
/// `{"fn":"themesLoad","file"}`; every edit returns `{"file","themes","colorKeys","theme"?}` (save `file` to
/// themes.json, then re-apply prefs so charts redraw) or `{"error"}`. `themes` holds each theme's editor view
/// (`CustomTheme::to_view`). Edits: `themeCreate {"name"?,"from"?}` (family id, Paper by default),
/// `themeDuplicate {"id"}`, `themeRename {"id","name"}`, `themeSetColor {"id","dark","key","color"}` (key as in
/// `colorKeys`, "ma1"…"ma8", "series1"…"series15"), `themeSetMonospaced {"id","dark","on"}`, `themeReset {"id"}`
/// (colors back to the family it came from), `themeDelete {"id"}`, `themeImport {"text"}`, and `themeDemo` (a sample
/// theme for screenshots, not meant to be saved). `themesList` reads; `themeExport {"id"}` gives `{"text","name"}`.
fn themes_call(v: &serde_json::Value) -> serde_json::Value {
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
    let missing = || json!({"error": "No such theme."});
    match v["fn"].as_str().unwrap_or("") {
        "themesLoad" => {
            theme::set_custom(CustomThemes::parse(v["file"].as_str().unwrap_or("[]")));
            view(None)
        }
        "themesList" => view(None),
        "themeCreate" => {
            let t = theme::edit_custom(|c| c.create(v["name"].as_str().unwrap_or("My Theme"), v["from"].as_str().unwrap_or("paper")));
            view(Some(t))
        }
        "themeDemo" => {
            let t = theme::edit_custom(|c| c.theme("Sunset").cloned().unwrap_or_else(|| c.demo()));
            view(Some(t))
        }
        "themeDuplicate" => theme::edit_custom(|c| c.duplicate(id)).map(|t| view(Some(t))).unwrap_or_else(missing),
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
            Ok(t) => view(Some(t)),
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
