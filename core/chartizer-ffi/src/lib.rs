//! What the apps call: a C ABI for Swift, C# and Kotlin, `call` for the Linux app. Strings cross as UTF-8, and every
//! string returned must be released with `cz_free`. Data calls block: call them off the UI thread. A chart is an id
//! (`charts`): calls on it wait for each other, one about a chart that is gone does nothing.
//!
//! Flags are ints (0 / 1), not C `bool`, so every caller's marshaling (P/Invoke, JNA) agrees on their size.
//! JSON shapes: the draw list is `session::ops_json`; quotes are `{"SPY":[price, previousClose], …}`.

use chartizer_core::session::{self, Session};
use charts::with;
use std::ffi::{c_char, CStr, CString};

pub mod agent;
pub mod broker_call;
pub mod charts;
mod checks;
pub mod control;
pub mod fred_call;
mod docs_call;
mod effects;
pub mod load;
mod look;
mod draw_list;
mod options_call;
mod pages;
mod serve;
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

/// `f`'s answer for the app; None when it failed: a panic must not reach the app, which it would end.
pub(crate) fn caught<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

fn out(f: impl FnOnce() -> String) -> *mut c_char {
    let v = caught(f).unwrap_or_else(|| serde_json::json!({"error": chartizer_core::words::w("noAnswer")}).to_string());
    CString::new(v.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

fn asked(json: *const c_char) -> serde_json::Value {
    serde_json::from_str(&s(json)).unwrap_or_default()
}

#[no_mangle]
pub extern "C" fn cz_free(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}

/// A JSON command for the chart (`windows::command`); returns the JSON answer.
#[no_mangle]
pub extern "C" fn cz_chart_command(h: usize, json: *const c_char) -> *mut c_char {
    out(|| windows::command(h, &asked(json)).map_or_else(|| r#"{"error":"busy"}"#.into(), |r| r.to_string()))
}

/// A symbol's short name, which the Mac and iPhone ask for on every redraw.
#[no_mangle]
pub extern "C" fn cz_symbol_name(raw: *const c_char) -> *mut c_char {
    out(|| chartizer_core::symbols::display(&s(raw)))
}

/// Everything else, as JSON in and JSON out: `{"fn": …}`, described where each is answered.
#[no_mangle]
pub extern "C" fn cz_call(json: *const c_char) -> *mut c_char {
    out(|| call(&asked(json)).to_string())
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
        _ => json!({"error": format!("unknown fn {f}")}),
    }
}

/// `cz_call` for the Linux app: the same functions on a parsed request.
pub fn call(v: &serde_json::Value) -> serde_json::Value {
    if let Some(r) = docs_call::call(v).or_else(|| windows::call(v)).or_else(|| agent::call(v)).or_else(|| serve::call(v)) {
        return r;
    }
    let name = v["fn"].as_str().unwrap_or("");
    let mut r = docs_call::with_files(v, |v| pages::call(name, v).or_else(|| look::call(name, v)).or_else(|| checks::call(name, v)).unwrap_or_else(|| answer(v)));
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
        f @ ("listView" | "listMenu" | "listRun") => list_call(f, v),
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
        // A move's green and red, wherever a number is up or down outside the chart.
        "moveColors" => chartizer_core::format::move_colors(),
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
        "shortcuts" => chartizer_core::shortcuts::all(),
        // The cache folder (Settings): {"bytes","files","limit","text"}; "Clear cache" → {"files","bytes"} removed.
        "cacheStatus" => chartizer_data::cache::status().to_json(),
        "cacheClear" => {
            let (n, b) = chartizer_data::cache::clear();
            json!({"files": n, "bytes": b})
        }
        // The Options window (options_call.rs); optionsLoad blocks (network).
        "optionsDo" | "optionsLoad" | "optionsPresets" | "optionsState" => options_call::dispatch(v["fn"].as_str().unwrap_or(""), v).unwrap_or_default(),
        // Settings sync through a picked folder: see `sync_call`.
        f if f.starts_with("sync") => sync_call::call(v),
        // Settings > Data sources (broker market data; secrets stay in the system's secure store): see `broker_call`.
        f if f.starts_with("broker") => broker_call::call(v),
        // Settings > Data sources' FRED API key (kept in the system's secure store): see `fred_call`.
        f @ ("fredSetKey" | "fredStatus") => fred_call::call(f, v),
        // Live quotes and tick flashes (chartizer_data::stream): see `stream_call`.
        f if f.starts_with("stream") => stream_call(v),
        // A date field's change (date_presets.rs `change`): {"row", "text"+"dayFirst" | "to" | "step"} → {"value","text"} or null.
        "dateChange" => chartizer_core::date_presets::change(v, &chartizer_core::timezones::local_zone()),
        // A key typed outside a field: {"key"} → {"query"} the symbol search starts with (null: not one that starts it).
        "searchStart" => json!({"query": chartizer_core::search::starts(v["key"].as_str().unwrap_or(""))}),
        // The apps' words (words.rs): {platform} → {key: text}.
        "words" => chartizer_core::words::all(chartizer_core::platform(v)),
        // The date fields' quick dates in the device's zone (or "zone", at "now"): [{"short","date" (Unix seconds),"title"}].
        "datePresets" => {
            let tz = v["zone"].as_str().and_then(|z| z.parse().ok()).unwrap_or_else(chartizer_core::timezones::local_zone);
            let now = chrono::DateTime::from_timestamp(v["now"].as_f64().unwrap_or_else(chartizer_core::unix_now) as i64, 0).unwrap_or_default();
            let list = chartizer_core::date_presets::presets(&now.with_timezone::<chrono_tz::Tz>(&tz));
            list.into_iter().map(|(s, d, t)| json!({"short": s, "date": d, "title": t})).collect()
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
        // (it blocks on the network), then `screenerDo` without an op.
        "screenerDo" | "screenerRun" => screener_call(v["fn"].as_str().unwrap_or(""), v),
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

/// The watchlist panel (list_ui.rs), about the lists in `file` (watchlists.json's text): `listView`, `listMenu`, `listRun`.
fn list_call(f: &str, v: &serde_json::Value) -> serde_json::Value {
    use chartizer_core::list_ui as ui;
    let file = ui::lists_of(v);
    let prefs = v["prefs"].as_str().unwrap_or("");
    match f {
        "listView" => ui::view(&file, prefs, chartizer_core::platform(v)),
        "listMenu" => ui::menu(&file, v),
        _ => ui::run(&file, v),
    }
}

/// The draw list for a `width` × `height` chart (points), as JSON. The chart first takes its symbol's live quote
/// from the stream (`live_quote`).
#[no_mangle]
pub extern "C" fn cz_chart_render(h: usize, width: f64, height: f64) -> *mut c_char {
    let ops = caught(|| {
        with(h, |c| {
            live_quote(c);
            session::ops_json(&c.render(width, height))
        })
    });
    out(|| ops.flatten().unwrap_or_else(|| "[]".into()))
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

/// Which of the panels apply to a symbol ({"symbol"}), and their menu items: Financials and Options are greyed out where
/// they don't, the futures curve's shows only for a future with a curve.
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
    let mut r = curve_view::view(spec.as_ref(), &cs, &overlays, t, w, v["h"].as_f64().unwrap_or(300.0), look::dark(), hover);
    if spec.is_none() {
        r["empty"] = json!(chartizer_core::words::w("curveNone"));
    }
    r
}

/// The unit tests that touch process-wide state (the portfolio book, the agent undo stack and edit history, AI
/// control's prefs and tokens, the brokers' HTTP sender) hold this, so parallel tests don't change it under each other.
#[cfg(test)]
pub(crate) static TEST_STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn test_state() -> std::sync::MutexGuard<'static, ()> {
    chartizer_core::lock(&TEST_STATE_LOCK)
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
        assert_ne!(v["strategy"]["legs"][0]["picks"][1]["text"], v["strategy"]["legs"][1]["picks"][1]["text"]);
        let v = call(serde_json::json!({"fn": "optionsDo", "desk": "test", "op": "days", "v": 5.2, "have": v["table"]}));
        assert!(v["chain"].is_null() && v["payoff"]["ops"].as_str().unwrap().starts_with('['));
        assert_eq!(v["payoff"]["days"], 5.0);
        assert!(call(serde_json::json!({"fn": "optionsPresets"}))["presets"].is_array());
    }
}
