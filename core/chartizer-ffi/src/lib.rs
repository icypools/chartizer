//! C ABI for the shells that aren't written in Rust (Windows: C#, Android: Kotlin). A chart is an opaque handle;
//! strings cross as UTF-8, and every string returned must be released with `cz_free`. Data calls block: call them
//! off the UI thread. A chart is an id (`charts`): calls on it wait for each other, one about a chart that is gone does nothing.
//!
//! Flags are ints (0 / 1), not C `bool`, so every caller's marshaling (P/Invoke, JNA) agrees on their size.
//! JSON shapes: the draw list is `session::ops_json`; quotes are `{"SPY":[price, previousClose], …}`.

use chartizer_core::session::{self, Session};
use chartizer_core::watchlist::{self, WatchlistFile};
use charts::with;
use std::ffi::{c_char, CStr, CString};

mod agent;
pub mod broker_call;
pub mod charts;
mod checks;
pub mod control;
pub mod fred_call;
mod docs_call;
mod effects;
pub mod load;
mod draw_list;
mod options_call;
mod pages;
mod sync_call;
mod transport;
mod watch;
pub mod windows;

pub use draw_list::{cz_chart_draw, cz_drawlist_free, cz_drawlist_nums};

/// Generated bars and prices, no network (`open`).
static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the device is a phone (`open`).
static PHONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn phone() -> bool {
    PHONE.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn demo() -> bool {
    DEMO.load(std::sync::atomic::Ordering::Relaxed)
}

fn s(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn out(v: String) -> *mut c_char {
    CString::new(v.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn cz_free(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}

#[no_mangle]
pub extern "C" fn cz_chart_set_dark(h: usize, dark: i32) {
    with(h, |c| c.set_dark(dark != 0));
}

/// The crosshair at (x, y); negative x hides it.
#[no_mangle]
pub extern "C" fn cz_chart_hover(h: usize, x: f64, y: f64) {
    with(h, |c| c.chart.hover = if x < 0.0 { None } else { Some((x, y)) });
}

/// A JSON command for the chart (`windows::command`); returns the JSON answer.
#[no_mangle]
pub extern "C" fn cz_chart_command(h: usize, json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<serde_json::Value>(&s(json)).unwrap_or_default();
    out(windows::command(h, &v).map_or_else(|| r#"{"error":"busy"}"#.into(), |r| r.to_string()))
}

/// A symbol's short name, which the Mac and iPhone ask for on every redraw.
#[no_mangle]
pub extern "C" fn cz_symbol_name(raw: *const c_char) -> *mut c_char {
    out(chartizer_core::symbols::display(&s(raw)))
}

/// Everything else, as JSON in and JSON out: `{"fn": …}`, described where each is answered.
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

/// Runs a source menu's item for a symbol ({"symbol","id"}): "feed:<market>" (crypto; empty: the default) and
/// "indexFeed:<kind>" → {"prefs": the keys to save}, the charts to load again; "addRow:<symbol>" → {"listEdit"}.
fn feed_pick(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let (sym, text) = (v["symbol"].as_str().unwrap_or(""), v["prefs"].as_str().unwrap_or(""));
    let (kind, arg) = v["id"].as_str().and_then(|id| id.split_once(':')).unwrap_or_default();
    let (key, prefs) = match kind {
        "feed" => ("crypto.feeds", Ok(chartizer_core::crypto::set_feed_in_prefs(text, sym, Some(arg)))),
        "indexFeed" => ("index.feeds", chartizer_data::index::set_choice(text, sym, Some(arg).filter(|a| !a.is_empty()))),
        "addRow" => return json!({"listEdit": {"op": "add", "symbol": arg}}),
        _ => return json!({}),
    };
    match prefs {
        Ok(t) => json!({"prefs": {key: chartizer_core::prefs::parse_file(&t).and_then(|m| m.get(key).cloned())}}),
        Err(e) => json!({"error": e}),
    }
}

/// The Portfolios window's calls (portfolio_desk.rs): `portfolioDo` makes a step and answers the view, `portfolioRun` loads
/// what it says is missing (blocks).
fn portfolio_desk_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::portfolio_desk::{Known, PortfolioDesk, Work};
    use chartizer_core::portfolios::SavedPortfolio;
    use serde_json::json;
    static DESKS: options_call::Desks<PortfolioDesk> = options_call::Desks::new();
    let desk = v["desk"].as_str().unwrap_or("");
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
        "portfolioDo" => DESKS.with(desk, |d| {
            let extra = d.act(v);
            let mut out = d.view(&Data);
            for (k, x) in extra {
                out[k] = x;
            }
            out["load"] = json!(d.has_work(&Data));
            out
        }),
        _ => {
            // A symbol being typed: only the one it ends up as.
            if DESKS.with(desk, |d| d.typing) {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            match DESKS.with(desk, |d| d.work(&Data)) {
                Some(Work::Basket { id, demo, turn }) => {
                    let r = chartizer_data::screener::basket_holdings(&id, demo).unwrap_or_else(|e| json!({"error": e}));
                    DESKS.with(desk, |d| d.took_basket(turn, &r));
                }
                Some(Work::Fetch { symbols, portfolios }) => std::thread::scope(|s| {
                    s.spawn(|| chartizer_data::quotes(&symbols));
                    for p in &portfolios {
                        s.spawn(move || chartizer_data::portfolio::series(p, chartizer_core::Interval::D1, &chartizer_data::portfolio::Net { extended: false }));
                    }
                }),
                None => {}
            }
            json!({})
        }
    }
}

/// The Screener window's calls.
fn screener_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::screener_desk::ScreenerDesk;
    use serde_json::json;
    static DESKS: options_call::Desks<ScreenerDesk> = options_call::Desks::new();
    let desk = v["desk"].as_str().unwrap_or("");
    match f {
        "screenerDo" => DESKS.with(desk, |d| {
            let extra = d.act(v, chartizer_core::watchlist::new_id);
            let mut out = d.view(v["have"].as_str());
            for (k, x) in extra {
                out[k] = x;
            }
            out
        }),
        "screenerRun" => {
            if let Some(w) = DESKS.with(desk, |d| d.wants()) {
                let r = if w.demo {
                    Ok(chartizer_data::screener::run_demo(&w.screen, 0))
                } else {
                    chartizer_data::screener::run(&w.screen, w.symbols.as_deref(), 0).map_err(|e| e.to_string())
                };
                DESKS.with(desk, |d| d.took(&w, r));
            }
            json!({})
        }
        "screenerWords" => json!({"words": chartizer_core::screener::ui_words()}),
        _ => json!({"error": format!("unknown fn {f}")}),
    }
}

/// `cz_call` for Rust shells (the Linux app): the same functions on a parsed request.
pub fn call(v: &serde_json::Value) -> serde_json::Value {
    if let Some(r) = docs_call::call(v).or_else(|| windows::call(v)).or_else(|| agent::call(v)) {
        return r;
    }
    let name = v["fn"].as_str().unwrap_or("");
    let mut r = docs_call::with_files(v, |v| pages::call(name, v).or_else(|| checks::call(name, v)).unwrap_or_else(|| answer(v)));
    pages::load(name, v, &r);
    effects::of(name, v, &mut r);
    // (A key or sign-in this step made: for the secure store, whoever asked.)
    if let Some(serde_json::Value::Array(s)) = r.as_object_mut().and_then(|o| o.remove("saves")) {
        watch::keep(s);
    }
    r
}

fn answer(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::layouts::GridPreset;
    use serde_json::{json, Value};
    match v["fn"].as_str().unwrap_or("") {
        f @ ("listApply" | "listView" | "listStep" | "listMenu" | "listRun") => list_call(f, v),
        "gridFrames" => {
            let p = GridPreset::from_json(&v["preset"]).unwrap_or_else(GridPreset::single);
            let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let outer: Vec<f64> = v["outer"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let inner: Vec<Vec<f64>> = v["inner"].as_array().map(|a| a.iter().map(|r| r.as_array().map(|r| r.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()).collect()).unwrap_or_default();
            json!(p.frames(f("w"), f("h"), f("gap"), &outer, &inner).iter().map(|r| [r.0, r.1, r.2, r.3]).collect::<Vec<_>>())
        }
        // The person's own rows and columns: {"rows","cols"} → {"preset"} (null: too many charts).
        "gridCustom" => {
            let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
            json!({"preset": GridPreset::custom_fitting(n("rows"), n("cols")).map(|p| p.to_json())})
        }
        // A crypto symbol's or an index name's source menu (menus.rs `crypto_feed` / `index_feed`): `{"symbol",
        // "listId", "inList"}`; the markets come from the exchanges (network on the first call).
        "feedMenu" => feed_menu(v),
        "feedPick" => feed_pick(v),
        // The indicator picker's rows (menus.rs `indicator_picker`).
        "indicatorPicker" => serde_json::json!({"items": chartizer_core::menus::indicator_picker(v), "footer": chartizer_core::menus::indicator_picker_footer(v)}),
        // A move's green and red, wherever a number is up or down outside the chart.
        "moveColors" => chartizer_core::format::move_colors(),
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
        "prefsValues" => chartizer_core::prefs::values(v["prefs"].as_str().unwrap_or(""), &chartizer_core::texts(&v["keys"]).iter().map(String::as_str).collect::<Vec<_>>()),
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
        // The Options window (options_call.rs); optionsLoad blocks (network).
        "optionsDo" | "optionsLoad" | "optionsWords" | "optionsState" => options_call::dispatch(v["fn"].as_str().unwrap_or(""), v).unwrap_or_default(),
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
            let now = v["now"].as_f64().map(|t| t as i64).unwrap_or_else(|| chartizer_core::unix_now() as i64);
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
        f @ ("portfolioDo" | "portfolioRun") => portfolio_desk_call(f, v),
        // The Screener window (screener_desk.rs), one desk per app window ("desk"): `{"fn":"screenerDo","desk","op",…,"have"?}`
        // makes a step and answers the whole view; "load" in it asks for `{"fn":"screenerRun","desk"}` in the background
        // (it blocks on the network), then `screenerDo` without an op. `{"fn":"screenerWords"}` → `{"words"}`.
        "screenerDo" | "screenerRun" | "screenerWords" => screener_call(v["fn"].as_str().unwrap_or(""), v),
        // Damaged files kept aside in the app's folder: Settings' line ("1 damaged file kept aside"), what to "ask" first, and
        // its Remove (after the person confirms). Not in AI control: removing them is destructive, like clearing the cache.
        f @ ("userFilesAside" | "userFilesAsideRemove") => {
            use chartizer_core::userfile;
            let dir = chartizer_core::docs::dir().unwrap_or_default();
            let removed = if f == "userFilesAsideRemove" { userfile::remove_set_asides(&dir) } else { 0 };
            let files: Vec<String> = userfile::set_asides(&dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            json!({"count": files.len(), "text": userfile::set_asides_text(files.len()), "files": files, "removed": removed,
                "ask": {"title": "Remove the damaged files kept aside?", "message": "They are copies of files that couldn't be read. This can't be undone.", "button": "Remove"}})
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}

/// Live quotes (`chartizer_data::stream`; the windows say what they show, windows.rs `streams`): `streamRefresh` asks for
/// everything again now (pull to refresh); `streamInject` {"symbol","price","previousClose"?,"ext"?,"extLabel"?} (demo
/// ticks, with a pre / post-market price) and `streamFlash` {"symbol","up"} (a flash now), for screenshots.
fn stream_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_data::stream;
    use serde_json::json;
    let sym = v["symbol"].as_str().unwrap_or("").trim().to_string();
    match v["fn"].as_str().unwrap_or("") {
        "streamRefresh" => {
            stream::refresh();
            json!({"ok": true})
        }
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

/// The watchlist panel and symbol search (list_ui.rs), about the lists in `file` (watchlists.json's text): `listApply` {op}
/// (`WatchlistFile::apply`) → {file} when it changed anything; `listView` {platform}, `listStep` {symbol, back} →
/// {symbol} (the arrow keys), `listMenu` {menu, …}, `listRun` {id, …} and `searchChoice` {q, picked} → {symbol}.
pub(crate) fn list_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::list_ui as ui;
    if f == "listApply" {
        let mut l = WatchlistFile::stored(v["file"].as_str().unwrap_or(""));
        return if l.apply(&v["op"]) { serde_json::json!({"file": l.to_json()}) } else { serde_json::json!({}) };
    }
    let file = ui::lists_of(v);
    let q = v["q"].as_str().unwrap_or("");
    let known = || -> Vec<String> { file.watchlists.iter().flat_map(|l| &l.symbols).filter(|s| !watchlist::is_header(s)).cloned().collect() };
    const FOLDED: &str = "watchlist.collapsed";
    let folded = || chartizer_core::texts(&chartizer_core::prefs::values(v["prefs"].as_str().unwrap_or(""), &[FOLDED])[FOLDED]);
    match f {
        "listView" => ui::view(&file, &folded(), v["platform"].as_str().unwrap_or("")),
        "listStep" => serde_json::json!({"symbol": ui::step(&file, &folded(), v["symbol"].as_str().unwrap_or(""), v["back"] == true)}),
        "listMenu" => ui::menu(&file, v),
        "listRun" => ui::run(&file, v),
        _ => serde_json::json!({"symbol": ui::search_choice(q, v["picked"].as_str(), || chartizer_data::search(q, &known(), false).first().map(|h| h.symbol.clone()))}),
    }
}

/// What a search shows for `hits`, each with its delay badge.
pub(crate) fn found(hits: &[chartizer_core::search::SearchHit], v: &serde_json::Value) -> serde_json::Value {
    let mut s = chartizer_core::list_ui::search_view(hits, &chartizer_core::list_ui::lists_of(v), v);
    for h in s["hits"].as_array_mut().into_iter().flatten() {
        h["delay"] = chartizer_data::index::delay_json(h["symbol"].as_str().unwrap_or(""));
    }
    s
}

/// The draw list for a `width` × `height` chart (points), as JSON. The chart first takes its symbol's live quote
/// from the stream (`live_quote`).
#[no_mangle]
pub extern "C" fn cz_chart_render(h: usize, width: f64, height: f64) -> *mut c_char {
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

/// A bubble's card (fin_view::event_card): `{"fn":"eventDetail","spot","symbol","load","demo"}`. Without "load" what is
/// known at once (the bubble's own numbers, else the financials kept from last time); with it the financials are
/// fetched first (blocks).
pub(crate) fn event_detail_call(v: &serde_json::Value) -> serde_json::Value {
    let sym = v["symbol"].as_str().unwrap_or("").trim();
    let load = v["load"].as_bool() == Some(true);
    let fin = if v["demo"].as_bool() == Some(true) {
        let now = chartizer_core::unix_now();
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
    let at = chartizer_core::unix_now();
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
    let t = chartizer_core::unix_now();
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

/// A theme's small sample chart (theme_preview.rs) at "w" × "h" points: `{"ops"}`, a draw list's text.
pub(crate) fn theme_preview(theme: Option<chartizer_core::theme::ChartTheme>, v: &serde_json::Value) -> serde_json::Value {
    let size = |k: &str| v[k].as_f64().unwrap_or(0.0);
    serde_json::json!({"ops": theme.map_or("[]".into(), |t| chartizer_core::session::ops_json(&chartizer_core::theme_preview::ops(&t, size("w"), size("h"))))})
}

/// Custom themes (themes.json): every edit returns `{"file","themes","colorKeys","theme"?,"prefs"?}` (`file` for themes.json,
/// `prefs` for the pick) or `{"error"}`. `themes` holds each theme's editor view
/// (`CustomTheme::to_view`). Edits: `themeCreate {"name"?,"from"?}` (family id, Paper by default),
/// `themeDuplicate {"id"}` (a custom theme, or a built-in family to change), `themeRename {"id","name"}`, `themeSetColor {"id","dark","key","color"}` (key as in
/// `colorKeys`, "ma1"…"ma8", "series1"…"series15"), `themeSetMonospaced {"id","dark","on"}`, `themeReset {"id"}`
/// (colors back to the family it came from), `themeDelete {"id"}`, `themeImport {"text"}`, and `themeDemo` (a sample
/// theme for screenshots, not meant to be saved). `themesList` reads; `themePreview {"id","w","h"}` draws a
/// variant's sample chart; `themeExport {"id"}` gives `{"text","name"}`; `themeNow {"systemDark"}` the one in use:
/// `{"id","dark","background","text","hover","showsDark","appearance"}`.
pub(crate) fn themes_call(v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::theme;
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
    // A theme just made is picked at once: "prefs".
    let made = |t: theme::CustomTheme| {
        let prefs = json!({"lightTheme": t.light.id, "darkTheme": t.dark.id});
        let mut o = view(Some(t));
        o["prefs"] = prefs;
        o
    };
    let missing = || json!({"error": "No such theme."});
    match v["fn"].as_str().unwrap_or("") {
        "themesList" => view(None),
        "themeNow" => {
            let mut p = chartizer_core::prefs::Prefs::default();
            p.apply(&chartizer_core::prefs::whole(v["prefs"].as_str().unwrap_or("")));
            let sys = v["systemDark"] == true;
            let t = p.theme(sys);
            json!({"id": t.id, "dark": t.dark, "background": t.background, "text": t.text, "hover": t.hover, "showsDark": p.is_dark(sys), "appearance": p.appearance})
        }
        "themePreview" => theme_preview(theme::lookup(id), v),
        "themeCreate" => {
            let t = theme::edit_custom(|c| c.create(v["name"].as_str().or(theme::ui_words()["defaultName"].as_str()).unwrap_or_default(), v["from"].as_str().unwrap_or("paper")));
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

/// A typed date ("text", "dayFirst") as `{"y","m","d","minutes"}`; null when it isn't one.
pub(crate) fn date_parse(v: &serde_json::Value) -> serde_json::Value {
    use chrono::Datelike;
    use serde_json::{json, Value};
    match chartizer_core::date_presets::parse(v["text"].as_str().unwrap_or(""), v["dayFirst"] == true) {
        Some((d, m)) => json!({"y": d.year(), "m": d.month(), "d": d.day(), "minutes": m}),
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        use serde_json::json;
        let h = charts::add(Session::new(false));
        let text = |p: *mut c_char| {
            let t = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
            cz_free(p);
            t
        };
        charts::with(h, |c| c.set_bars(chartizer_core::session::demo_bars(200, 3, chartizer_core::Interval::D1)));
        let q = CString::new(json!({"cmd": "studies"}).to_string()).unwrap();
        assert_eq!(text(cz_chart_command(h, q.as_ptr())), "[]");
        assert!(text(cz_chart_render(h, 800.0, 500.0)).starts_with("[{\"k\":\"f\""));
        charts::remove(h);
        assert_eq!(text(cz_chart_render(h, 800.0, 500.0)), "[]", "gone");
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
