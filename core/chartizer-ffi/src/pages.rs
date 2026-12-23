//! What the apps' pages wait for, fetched here: a page asks and is answered at once with what is known; what comes later
//! is told in `wait`'s "pages" by the page's name ("options", "financials"; "options/<desk>" for a desk of its own),
//! and the page asks again. No app starts a load, waits for a pause in typing or tells an old answer from a new one.
//!
//! - `optionsDo`, `portfolioDo`, `screenerDo`: what "load" in the answer says is missing is already on its way.
//! - `searchView` {"desk"?,"q",…} → list_ui.rs `search_view`: the matches here at once, those online ("search") after a pause
//!   in typing. `searchChoice` {"desk"?,"q","picked"?} → {"symbol"}: what Enter opens.
//! - `finView` {"symbol","tab",…} ("financials"): the copy kept from last time with "refreshing", or {"loading"}.
//!   `finTabs` {"phone"?,"symbol"?,"tab"?}: its tabs, its "windowTitle" and the "tab" to show, which is remembered when given.
//! - `curveView` {"symbol","w","h","dark","hover"?} ("curve"), or its titles with "loading". `curveToggle` {"id"}.
//! - `eventDetail` {"spot","symbol"} ("event").
//! - `chartSource` {"chart"} → {"label","line","menu"}: a chart's source label, the funding and open interest under it for
//!   a perpetual, and whether it opens a menu of sources. The chart is told to redraw when they change.
//! - `chartQuote` {"chart"} → {"symbol","display","delay","updated" (when quotes last came, unix seconds),"quote"?}: the header's name, its delayed mark and price
//!   (format.rs `quote_text`).
//! - `logo` {"symbol"} → logo.rs `kind`, a "remote" one with its image file ("png", null while there is none: the letter
//!   shows) and the discs behind it ("light", "dark"). `wait` tells "images" [{"key","data"}] to decode and scale to 36
//!   px, handed back with `logoKeep` {"key","png"?,"px"?,"premultiplied"?} (base64; without "png": it didn't decode; "px":
//!   its pixels at 24 × 24, RGBA), and "logos": the keys that show another image now.

use crate::charts::with;
use crate::windows::{self, tell};
use base64::Engine;
use chartizer_core::lock;
use chartizer_core::search::SearchHit;
use chartizer_data::{logos, net};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn st(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

type Work = Box<dyn FnOnce() + Send>;
/// The pages whose work runs, each with what was asked for since.
static WORK: Mutex<BTreeMap<String, Option<Work>>> = Mutex::new(BTreeMap::new());

/// Runs `work` for a page in the background, then tells the page. One at a time for a page: of those asked for
/// meanwhile, the last one follows.
pub(crate) fn run(page: &str, work: impl FnOnce() + Send + 'static) {
    let mut w = lock(&WORK);
    if let Some(next) = w.get_mut(page) {
        *next = Some(Box::new(work));
        return;
    }
    w.insert(page.into(), None);
    drop(w);
    let page = page.to_string();
    std::thread::spawn(move || {
        let mut now: Option<Work> = Some(Box::new(work));
        while let Some(f) = now {
            // (A page isn't stuck for good by one that failed.)
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let mut w = lock(&WORK);
            now = w.get_mut(&page).and_then(Option::take);
            if now.is_none() {
                w.remove(&page);
            }
            drop(w);
            tell(|n| _ = n.pages.insert(page.clone()));
        }
    });
}

fn running(page: &str) -> bool {
    lock(&WORK).contains_key(page)
}

pub(crate) fn named(page: &str, desk: &str) -> String {
    if desk.is_empty() { page.into() } else { format!("{page}/{desk}") }
}

// MARK: Symbol search

/// What each search field shows: its text, and the online matches once they are in.
static SEARCH: Mutex<BTreeMap<String, (String, Option<Vec<SearchHit>>)>> = Mutex::new(BTreeMap::new());

fn search(v: &Value) -> Value {
    let (desk, q) = (st(&v["desk"]).to_string(), st(&v["q"]).to_string());
    let known: Vec<String> = chartizer_core::list_ui::lists_of(v).watchlists.iter().flat_map(|l| &l.symbols).filter(|s| !chartizer_core::watchlist::is_header(s)).cloned().collect();
    let mut v = v.clone();
    if q.trim().is_empty() {
        v["online"] = json!(true);
        return crate::found(&[], &v);
    }
    let kept = lock(&SEARCH).get(&desk).filter(|s| s.0 == q).cloned();
    if let Some((_, Some(hits))) = kept {
        v["online"] = json!(true);
        return crate::found(&hits, &v);
    }
    v["online"] = json!(false);
    let now = crate::found(&chartizer_data::search(&q, &known, false), &v);
    if kept.is_none() {
        lock(&SEARCH).insert(desk.clone(), (q.clone(), None));
        // (Each text its own: a slow answer for an earlier one doesn't hold this one up.)
        std::thread::spawn(move || {
            let latest = || lock(&SEARCH).get(&desk).is_some_and(|s| s.0 == q);
            std::thread::sleep(Duration::from_millis(chartizer_core::list_ui::SEARCH_PAUSE_MS));
            if !latest() {
                return;
            }
            let hits = chartizer_data::search(&q, &known, true);
            if let Some(s) = lock(&SEARCH).get_mut(&desk).filter(|s| s.0 == q) {
                s.1 = Some(hits);
                tell(|n| _ = n.pages.insert(named("search", &desk)));
            }
        });
    }
    now
}

fn choice(v: &Value) -> Value {
    let mut v = v.clone();
    if v["picked"].is_null() {
        // The first row counts when it is for this very text.
        let kept = lock(&SEARCH).get(st(&v["desk"])).filter(|s| s.0 == st(&v["q"])).and_then(|s| s.1.clone());
        v["picked"] = json!(kept.and_then(|h| h.first().map(|h| h.symbol.clone())));
    }
    crate::list_call("searchChoice", &v)
}

// MARK: Financials, the curve, a bubble's card

/// A page's data: when it was last fetched and why it failed, and the pages that wait for it.
#[derive(Default)]
struct Fetch {
    got: Option<(f64, Option<String>)>,
    pages: BTreeSet<&'static str>,
}

static FETCHED: Mutex<BTreeMap<String, Fetch>> = Mutex::new(BTreeMap::new());
/// A page opened again after this many seconds fetches again.
const FRESH: f64 = 300.0;

/// Fetches `what` for `page` when it wasn't lately; how that stands: whether it is on its way, and why it failed.
fn fetched(page: &'static str, what: String, work: impl FnOnce() -> Result<(), String> + Send + 'static) -> (bool, Option<String>) {
    {
        let mut all = lock(&FETCHED);
        let f = all.entry(what.clone()).or_default();
        if let Some((_, failed)) = f.got.as_ref().filter(|g| net::now() - g.0 < FRESH) {
            return (false, failed.clone());
        }
        f.pages.insert(page);
    }
    if !running(&what) {
        run(&what.clone(), move || {
            let r = work();
            let pages = {
                let mut all = lock(&FETCHED);
                let f = all.entry(what).or_default();
                f.got = Some((net::now(), r.err()));
                std::mem::take(&mut f.pages)
            };
            tell(|n| n.pages.extend(pages.into_iter().map(String::from)));
        });
    }
    (true, None)
}

fn financials(v: &Value) -> Value {
    if v["demo"] == true {
        return crate::fin_view_call(v);
    }
    let (sym, divs) = (st(&v["symbol"]).trim().to_string(), v["tab"] == "dividends");
    let s = sym.clone();
    let (busy, failed) = fetched("financials", format!("financials:{sym}:{divs}"), move || crate::fin_data(&s, false, false, divs).map_or(Ok(()), |r| r.and_then(|d| if d.stale { Err("stale".into()) } else { Ok(()) })));
    let mut q = v.clone();
    q["cached"] = json!(true);
    let mut r = crate::fin_view_call(&q);
    if r["uncached"] == true {
        return match failed {
            Some(e) => json!({"error": e, "heading": chartizer_core::fin_view::none_for(&sym)}),
            None => json!({"loading": true}),
        };
    }
    (r["refreshing"], r["stale"]) = (json!(busy), json!(busy || failed.is_some()));
    r
}

fn curve(v: &Value) -> Value {
    use chartizer_core::futures::{CurveSpec, Now};
    let mut q = v.clone();
    q["overlays"] = json!(chosen("curve.overlays", None));
    let sym = st(&v["symbol"]).trim();
    let spec = CurveSpec::of(sym, Now::new(chartizer_core::unix_now(), chartizer_core::timezones::exchange_zone(sym)));
    let busy = match spec {
        Some(sp) if v["demo"] != true => fetched("curve", format!("curve:{sym}"), move || {
            chartizer_data::curve(&sp, false);
            Ok(())
        }).0,
        _ => false,
    };
    q["again"] = json!(true);
    q["head"] = json!(busy);
    let mut r = crate::curve_call(&q);
    r["loading"] = json!(busy);
    r
}

/// A bubble's card (fin_view.rs `event_card`): what is known at once, all of it once the financials are in.
fn event(v: &Value) -> Value {
    let sym = st(&v["symbol"]).trim().to_string();
    let fin = if v["demo"] == true { Some(chartizer_core::fin_view::demo(chartizer_core::unix_now())) } else { chartizer_data::financials_cached(&sym).map(|f| f.0) };
    let what = format!("financials:{sym}:false");
    let busy = fin.is_none() && fetched("event", what, move || chartizer_data::financials(&sym).map(|_| ()).map_err(|e| e.to_string())).0;
    chartizer_core::fin_view::event_card(&v["spot"], fin.as_ref(), busy)
}

// MARK: The chart's source and price

/// The line under each perpetual's source label, and when it is due again.
static PERPS: Mutex<BTreeMap<String, (f64, Value)>> = Mutex::new(BTreeMap::new());

/// Asks for a perpetual's line when it is due; how long until it is again (None: not a perpetual's).
pub(crate) fn perp_due(symbol: &str) -> Option<f64> {
    let kept = lock(&PERPS).get(symbol).cloned();
    if let Some((at, line)) = kept {
        if line == false {
            return None;
        }
        let left = at - net::now();
        if left > 0.0 {
            return Some(left);
        }
    }
    let every = chartizer_data::index::PERP_LINE_EVERY_S as f64;
    let sym = symbol.to_string();
    let demo = crate::demo();
    run(&format!("perp:{symbol}"), move || {
        let line = perp_line(&sym, demo);
        let was = lock(&PERPS).insert(sym.clone(), (net::now() + every, line.clone()));
        if was.is_none_or(|w| w.1 != line) && line != false {
            windows::redraw(&sym);
        }
    });
    Some(every)
}

/// The funding and open interest under a perpetual's chart: the symbol's own, the picked feed's or the one an index name
/// is shown from (null: not known; false: not a perpetual's). Blocks.
fn perp_line(symbol: &str, demo: bool) -> Value {
    use chartizer_data::{crypto, index};
    let picked = index::perp_of(symbol).map(str::to_string).or_else(|| crypto::feed(symbol));
    let perp = picked.as_deref().unwrap_or(symbol);
    if !chartizer_core::symbols::is_perp(perp) && !crypto::pair(perp).is_some_and(|p| p.perp) {
        return json!(false);
    }
    let stats = if demo {
        Some(crate::control::run(None, &json!({"command": "get_perp_stats", "args": {"symbol": perp}, "state": {"demo": true}}))["result"].clone())
    } else {
        crypto::perp_stats(perp)
    };
    json!(stats.map(|s| index::perp_line(&s)))
}

/// The sources were picked anew: what was known of them isn't true any more.
pub(crate) fn forget_perps() {
    lock(&PERPS).clear();
}

fn source(v: &Value) -> Value {
    let Some(sym) = chart_symbol(v) else { return json!({}) };
    perp_due(&sym);
    let line = lock(&PERPS).get(&sym).map(|p| p.1.clone()).filter(Value::is_string);
    json!({"label": chartizer_data::source::label_recent(&sym), "line": line,
           "menu": chartizer_core::symbols::crypto_product(&sym).is_some() || chartizer_core::symbols::feed_family(&sym).is_some()})
}

fn chart_symbol(v: &Value) -> Option<String> {
    with(v["chart"].as_u64()? as usize, |s| s.symbol.trim().to_string()).filter(|s| !s.is_empty())
}

fn quote(v: &Value) -> Value {
    let Some(sym) = chart_symbol(v) else { return json!({}) };
    json!({"symbol": sym, "display": chartizer_core::symbols::display(&sym), "delay": chartizer_data::index::delay_json(&sym), "updated": chartizer_data::stream::came(), "quote": chartizer_data::stream::quote(&sym).map(|q| quote_text(&q))})
}

fn quote_text(q: &chartizer_data::Quote) -> Value {
    chartizer_core::format::quote_text(q.price, q.previous_close, q.ext, q.ext_label.as_deref())
}

// MARK: The watchlist's rows

/// What the apps were last told of each row.
static ROWS: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

/// The rows of `symbols` that read otherwise than last told, by symbol: {"name","tip","delay"} with a quote's texts (format.rs
/// `quote_text`), or "missing": why there is none.
pub(crate) fn rows(symbols: &[String], missing: &Value) -> Value {
    let names = chartizer_core::docs::text(chartizer_core::docs::Doc::Prefs);
    let futures = chartizer_core::prefs::values(&names, &["watchlist.futuresNames"])["watchlist.futuresNames"] != false;
    let names = chartizer_core::names::names_json(symbols, futures, crate::phone(), chartizer_core::names::now());
    let mut told = lock(&ROWS);
    told.retain(|k, _| symbols.contains(k));
    let mut out = serde_json::Map::new();
    for s in symbols {
        let mut r = chartizer_data::stream::quote(s).map_or_else(|| json!({"missing": missing[s]}), |q| quote_text(&q));
        r["name"] = names[s]["subtitle"].clone();
        r["tip"] = names[s]["legend"].clone();
        r["delay"] = chartizer_data::index::delay_json(s);
        if told.get(s) != Some(&r) {
            told.insert(s.clone(), r.clone());
            out.insert(s.clone(), r);
        }
    }
    Value::Object(out)
}

/// Every row is told again (a window that opened has none).
pub(crate) fn rows_anew() {
    lock(&ROWS).clear();
}

// MARK: Logos

/// Downloads at a time.
const AT_ONCE: usize = 4;

struct Wanted {
    key: String,
    urls: Vec<String>,
    /// The next source to ask, after one whose image didn't decode.
    start: usize,
    check: bool,
}

struct Logos {
    queue: VecDeque<Wanted>,
    at_work: usize,
    /// Asked for, until the app has handed the image back; and what it is told of the source then.
    asked: BTreeMap<String, Option<(Wanted, String, usize)>>,
    /// The images there are, and the discs behind them; None: no source has one.
    known: BTreeMap<String, Option<(String, Value)>>,
}

static LOGOS: Mutex<Logos> = Mutex::new(Logos { queue: VecDeque::new(), at_work: 0, asked: BTreeMap::new(), known: BTreeMap::new() });

/// A logo's kind with its image, and that of each part of a pair; what isn't there is on its way.
fn logo(kind: &mut Value) {
    for part in ["a", "b"] {
        if kind[part].is_object() {
            logo(&mut kind[part]);
        }
    }
    if kind["kind"] != "remote" {
        return;
    }
    let key = st(&kind["key"]).to_string();
    let mut s = lock(&LOGOS);
    if !s.known.contains_key(&key) && !s.asked.contains_key(&key) {
        look(&mut s, &key, chartizer_core::texts(&kind["urls"]));
    }
    let (png, discs) = s.known.get(&key).cloned().flatten().map_or((None, Value::Null), |(p, d)| (Some(p), d));
    (kind["png"], kind["light"], kind["dark"]) = (json!(png), discs["light"].clone(), discs["dark"].clone());
}

/// What the disk holds of a logo, and what is to be fetched.
fn look(s: &mut Logos, key: &str, urls: Vec<String>) {
    let l = logos::lookup(key, net::now());
    if l.miss {
        s.known.insert(key.into(), None);
        return;
    }
    let (meta, png) = (logos::meta(key), l.png);
    if let (Some(p), None) = (&png, &meta.discs) {
        // Kept before its discs were: the app reads it once more.
        if let Ok(b) = std::fs::read(p) {
            let w = Wanted { key: key.into(), urls: vec![meta.url.unwrap_or_default()], start: 0, check: true };
            s.asked.insert(key.into(), Some((w, meta.hash.unwrap_or_default(), 0)));
            tell(|n| n.images.push(json!({"key": key, "data": B64.encode(b)})));
            return;
        }
    }
    let there = png.zip(meta.discs);
    let check = there.is_some();
    if let Some((p, d)) = there {
        s.known.insert(key.into(), Some((p.display().to_string(), d)));
    }
    if !check || l.due {
        s.asked.insert(key.into(), None);
        s.queue.push_back(Wanted { key: key.into(), urls, start: 0, check });
        work(s);
    }
}

fn work(s: &mut Logos) {
    if s.at_work >= AT_ONCE || s.queue.is_empty() {
        return;
    }
    s.at_work += 1;
    std::thread::spawn(|| loop {
        let next = {
            let mut s = lock(&LOGOS);
            let next = s.queue.pop_front();
            if next.is_none() {
                s.at_work -= 1;
            }
            next
        };
        let Some(w) = next else { return };
        let got = logos::fetch(&w.key, &w.urls, w.start, w.check, net::now());
        let mut s = lock(&LOGOS);
        match got {
            logos::Fetch::New { bytes, hash, index } => {
                let key = w.key.clone();
                s.asked.insert(key.clone(), Some((w, hash, index)));
                tell(|n| n.images.push(json!({"key": key, "data": B64.encode(bytes)})));
            }
            _ => {
                s.asked.remove(&w.key);
                if !w.check {
                    s.known.insert(w.key, None);
                }
            }
        }
    });
}

fn keep(v: &Value) -> Value {
    let key = st(&v["key"]);
    let mut s = lock(&LOGOS);
    let Some(Some((mut w, hash, index))) = s.asked.remove(key) else { return json!({}) };
    if let Some(png) = v["png"].as_str().and_then(|p| B64.decode(p).ok()) {
        let discs = chartizer_core::logo::discs(&B64.decode(st(&v["px"])).unwrap_or_default(), v["premultiplied"] == true);
        logos::store(key, &png, &hash, w.urls.get(index).map_or("", String::as_str), Some(discs.clone()), net::now());
        if let Some(p) = logos::lookup(key, net::now()).png {
            let path = p.display().to_string();
            s.known.insert(key.into(), Some((path.clone(), discs)));
            tell(|n| n.logos.push(key.into()));
            return json!({"png": path});
        }
    } else if index + 1 < w.urls.len() {
        s.asked.insert(key.into(), None);
        w.start = index + 1;
        s.queue.push_back(w);
        work(&mut s);
    } else if !w.check {
        logos::note_miss(key);
        s.known.insert(key.into(), None);
    }
    json!({})
}

/// "Clear Cache": every logo is looked for again.
pub(crate) fn forget_logos() {
    lock(&LOGOS).known.clear();
}

/// A page's own choice, kept for the next time it opens.
fn chosen(key: &str, now: Option<&str>) -> String {
    use chartizer_core::docs::{text, Doc};
    let was = chartizer_core::prefs::values(&text(Doc::Prefs), &[key]);
    let was = st(&was[key]);
    match now.filter(|n| *n != was) {
        Some(n) => {
            crate::docs_call::set_prefs(&json!({key: n}));
            n.into()
        }
        None => was.into(),
    }
}

/// None: not one of these.
pub(crate) fn call(name: &str, v: &Value) -> Option<Value> {
    Some(match name {
        "searchView" => search(v),
        "searchChoice" => choice(v),
        "finView" => financials(v),
        "curveView" => curve(v),
        "curveToggle" => {
            chosen("curve.overlays", Some(&chartizer_core::curve_view::toggled(&chosen("curve.overlays", None), st(&v["id"]))));
            json!({})
        }
        "settingsUi" => {
            let prefs = chartizer_core::prefs::values(&chartizer_core::docs::text(chartizer_core::docs::Doc::Prefs), &["appearance"]);
            chartizer_core::settings_ui::all(st(&v["platform"]), &prefs)
        }
        "finTabs" => {
            let mut w = chartizer_core::fin_view::tabs(v["phone"] == true, Some(v["tab"].as_str().unwrap_or(&chosen("fin.tab", None))));
            if v["tab"].is_string() {
                chosen("fin.tab", w["tab"].as_str());
            }
            w["windowTitle"] = json!(chartizer_core::fin_view::window_title(None, st(&v["symbol"])));
            w
        }
        "eventDetail" => event(v),
        "chartSource" => source(v),
        "chartQuote" => quote(v),
        "logo" => {
            let mut k = chartizer_core::logo::kind(st(&v["symbol"]), chartizer_core::names::now()).to_json();
            logo(&mut k);
            k
        }
        "logoKeep" => keep(v),
        // The secure store didn't take a secret (watch.rs): {"account","reason"}.
        "secretFailed" => {
            crate::broker_call::refuse(st(&v["account"]), Some(st(&v["reason"])));
            tell(|n| _ = n.pages.insert("sources".into()));
            json!({})
        }
        "cacheClear" => {
            forget_logos();
            lock(&FETCHED).values_mut().for_each(|f| f.got = None);
            return None;
        }
        _ => return None,
    })
}

/// A desk's step says it needs a load ("load"): it is started here.
pub(crate) fn load(name: &str, v: &Value, r: &Value) {
    let (page, run_it) = match name {
        "optionsDo" => ("options", "optionsLoad"),
        "portfolioDo" => ("portfolios", "portfolioRun"),
        "screenerDo" => ("screener", "screenerRun"),
        _ => return,
    };
    if r["load"] == true {
        let desk = st(&v["desk"]).to_string();
        run(&named(page, &desk), move || _ = crate::call(&json!({"fn": run_it, "desk": desk})));
    }
}
