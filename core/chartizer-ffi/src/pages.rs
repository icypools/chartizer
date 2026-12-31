//! What the apps' pages wait for, fetched here: a page asks and is answered at once with what is known; what comes later
//! is told in `wait`'s "pages" by the page's name ("options", "financials"; "options/<desk>" for a desk of its own),
//! and the page asks again. No app starts a load, waits for a pause in typing or tells an old answer from a new one.
//!
//! - `optionsDo`, `portfolioDo`, `screenerDo`: what "load" in the answer says is missing is already on its way.
//! - `searchView` {"desk","q","field"?,"compare"?,"platform","step"?: ±1 (the arrow keys),"row"?: the symbol of the row the
//!   system's own list is on} → list_ui.rs `search_view`: the matches here at once, those online ("search/<desk>") after a
//!   pause in typing. Each field its own desk. `searchChoice` {"desk","q"} → {"symbol"}: what Enter opens.
//! - `finView` {"symbol","tab"?,"phone"?} ("financials"): the Financials window (fin_desk.rs `frame` and `show`) on the
//!   tab picked last, or on `tab`, which is remembered; "loading" or "error" and "heading" while there is nothing to show,
//!   "refreshing" while a kept copy is brought up to date, "waiting" while the tab's own data is on its way.
//!   `finCard` {"desk","symbol","card","w","phone"?, …} → one of its "cards" with what is picked on it, which the same
//!   call changes (fin_desk.rs `FinDesk::card`). `finClose` {"desk"}: the picks are forgotten.
//!   Debug hook: CHARTIZER_FIN_ANNUAL starts the cards by year.
//! - `curveView` {"symbol","w","h","hover"?} ("curve"), or its titles with "loading". `curveToggle` {"id"}.
//! - `eventCard` {"window"} → the event card its view says is open (null: none), with "at": where its bubble is on the active
//!   chart, [x, y], or null while it is out of view ("event").
//! - `chartSource` {"chart"} → {"label","line","menu","warning"}: a chart's source label, the funding and open interest
//!   under it for a perpetual, whether it opens a menu of sources, and, on a window's active chart, the broker that isn't
//!   connected any more (a click opens Settings' Data Sources). The chart is told to redraw when they change.
//! - `chartQuote` {"chart"} → {"symbol","display","delay"} and, once there is a price, format.rs `quote_text`'s: the
//!   header. `reloadTip` → {"text"}: the reload button's tooltip, with when quotes last came.
//! - `logo` {"symbol"} or {"country"} (its flag) → logo.rs `kind`, one with "urls" with its image file ("png", null while
//!   there is none: the letter shows) and the discs behind it ("light", "dark"). `wait` tells "images"
//!   [{"key","data","px","dots"}] to decode and scale to "px" on the longer side, handed back with `logoKeep`
//!   {"key","png"?,"px"?,"premultiplied"?} (base64; without "png": it didn't decode; "px": its pixels at "dots" ×
//!   "dots", RGBA), and "logos": the keys that show another image now, or an index's flag.

use crate::charts::with;
use crate::options_call::Desks;
use crate::windows::{self, tell};
use base64::Engine;
use chartizer_core::fin_desk::{self, FinDesk};
use chartizer_core::fin_view::{self, Company};
use chartizer_core::lock;
use chartizer_core::logo::LogoKind;
use chartizer_core::search::SearchHit;
use chartizer_data::{logos, net, DataError};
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
            windows::tell_page(page.clone());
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

/// How long a search field waits for the typing to pause before it asks online, in milliseconds.
const SEARCH_PAUSE_MS: u64 = 120;

/// A search field: its text, the online matches once they are in, the symbol the arrow keys moved to, and the rows shown.
#[derive(Default)]
struct Search {
    q: String,
    online: Option<(Vec<SearchHit>, Option<DataError>)>,
    moved: Option<String>,
    shown: Vec<String>,
}

static SEARCH: Mutex<BTreeMap<String, Search>> = Mutex::new(BTreeMap::new());

/// Every symbol of the watchlists.
fn listed(v: &Value) -> Vec<String> {
    let lists = chartizer_core::list_ui::lists_of(v).watchlists;
    lists.into_iter().flat_map(|l| l.symbols).filter(|s| !chartizer_core::watchlist::is_header(s)).collect()
}

fn search(v: &Value) -> Value {
    let (desk, q) = (st(&v["desk"]).to_string(), st(&v["q"]).trim().to_uppercase());
    let known = listed(v);
    let (new, online) = {
        let mut all = lock(&SEARCH);
        let s = all.entry(desk.clone()).or_default();
        let new = s.q != q;
        if new {
            *s = Search { q: q.clone(), ..Search::default() };
        }
        // The keys move from the row they are on; a system's own list says which row that is.
        if let Some(step) = v["step"].as_i64().filter(|_| !s.shown.is_empty()) {
            let at = chartizer_core::search::pick_after_update(s.moved.as_deref(), &s.shown) as i64 + step;
            s.moved = s.shown.get(at.clamp(0, s.shown.len() as i64 - 1) as usize).cloned();
        } else if let Some(row) = v["row"].as_str() {
            s.moved = Some(row.into());
        }
        (new, s.online.clone())
    };
    let mut ask = v.clone();
    (ask["q"], ask["online"]) = (json!(q), json!(online.is_some()));
    let (hits, down) = match online {
        Some(found) => found,
        None if q.is_empty() => Default::default(),
        None => chartizer_data::search(&q, &known, false),
    };
    ask["down"] = json!(down.map(|e| e.to_string()));
    let mut view = chartizer_core::list_ui::search_view(&hits, &chartizer_core::list_ui::lists_of(v), &ask);
    let mut shown = vec![];
    for h in view["hits"].as_array_mut().into_iter().flatten() {
        h["delay"] = chartizer_data::index::delay_json(st(&h["symbol"]));
        shown.push(st(&h["symbol"]).to_string());
    }
    if let Some(s) = lock(&SEARCH).get_mut(&desk).filter(|s| s.q == q) {
        view["pick"] = json!(chartizer_core::search::pick_after_update(s.moved.as_deref(), &shown));
        s.shown = shown;
    }
    if new && !q.is_empty() {
        // (Each text its own: a slow answer for an earlier one doesn't hold this one up.)
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(SEARCH_PAUSE_MS));
            if !lock(&SEARCH).get(&desk).is_some_and(|s| s.q == q) {
                return;
            }
            let found = chartizer_data::search(&q, &known, true);
            if let Some(s) = lock(&SEARCH).get_mut(&desk).filter(|s| s.q == q) {
                s.online = Some(found);
                windows::tell_page(named("search", &desk));
            }
        });
    }
    view
}

/// What Enter opens: the row the keys are on, else the first of the final matches (before anything is typed, of the rows
/// shown), else list_ui.rs `search_choice`.
fn choice(v: &Value) -> Value {
    let q = st(&v["q"]).trim().to_uppercase();
    let picked = lock(&SEARCH).get(st(&v["desk"])).filter(|s| s.q == q).and_then(|s| {
        let first = || if q.is_empty() { s.shown.first().cloned() } else { s.online.as_ref()?.0.first().map(|h| h.symbol.clone()) };
        s.moved.clone().or_else(first)
    });
    json!({"symbol": chartizer_core::list_ui::search_choice(&q, picked.as_deref(), || chartizer_data::search(&q, &listed(v), false).0.first().map(|h| h.symbol.clone()))})
}

// MARK: Financials, the curve, a bubble's card

/// A page's data: when it was last fetched and why it failed, and the pages that wait for it.
#[derive(Default)]
struct Fetch {
    got: Option<(f64, Option<DataError>)>,
    pages: BTreeSet<&'static str>,
}

static FETCHED: Mutex<BTreeMap<String, Fetch>> = Mutex::new(BTreeMap::new());
/// A page opened again after this many seconds fetches again.
const FRESH: f64 = 300.0;

/// Fetches `what` for `page` when it wasn't lately; how that stands: whether it is on its way, and why it failed.
fn fetched(page: &'static str, what: String, work: impl FnOnce() -> Result<(), DataError> + Send + 'static) -> (bool, Option<DataError>) {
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

static FINANCIALS: Desks<FinDesk> = Desks::new();

/// A company's financials, with its dividends when `divs` (their own request, in parallel). Blocks (network); a failure
/// leaves the copy kept from the last time as it is.
fn load_financials(sym: &str, divs: bool) -> Result<(), DataError> {
    let s = sym.to_string();
    let paid = divs.then(|| std::thread::spawn(move || chartizer_data::dividends(&s)));
    let r = chartizer_data::financials(sym).map(|_| ());
    let paid = paid.and_then(|h| h.join().ok()).map_or(Ok(()), |d| d.map(|_| ()));
    r.and(paid)
}

/// What is known of a company, whether more is on its way ("refreshing"), and why the last try failed.
fn company(sym: &str, divs: bool) -> (Option<Company>, bool, Option<DataError>) {
    let now = net::now();
    if crate::demo() {
        let (dividends, splits) = fin_view::demo_dividends(now);
        return (Some(Company { fin: fin_view::demo(now), dividends, splits }), false, None);
    }
    let s = sym.to_string();
    let (busy, failed) = fetched("financials", format!("financials:{sym}:{divs}"), move || load_financials(&s, divs));
    let paid = if divs { chartizer_data::dividends_cached(sym) } else { Some(Default::default()) };
    // (A company Yahoo has no dividends for has none to show once the try is over.)
    let paid = if busy || failed.as_ref().is_some_and(|e| e.is_outage()) { paid } else { paid.or(Some(Default::default())) };
    let c = chartizer_data::financials_cached(sym).zip(paid).map(|((fin, _), (dividends, splits))| Company { fin, dividends, splits });
    (c, busy, failed)
}

fn financials(v: &Value) -> Value {
    let (sym, phone) = (st(&v["symbol"]).trim(), v["phone"] == true);
    let asked = v["tab"].as_str().map(fin_desk::tab_id);
    let tab = fin_desk::tab_id(&chosen("fin.tab", asked));
    let mut r = fin_desk::frame(sym, tab, phone);
    let (c, busy, failed) = company(sym, false);
    let Some(mut c) = c else {
        return match failed {
            Some(e) => json!({"error": e.to_string(), "heading": if e.is_outage() { chartizer_core::words::w("couldntLoad").into() } else { fin_desk::none_for(sym) }, "windowTitle": r["windowTitle"], "name": r["name"]}),
            None => {
                r["loading"] = json!(true);
                r
            }
        };
    };
    r["refreshing"] = json!(busy);
    if tab == "dividends" {
        let (paid, busy, failed) = company(sym, true);
        r["refreshing"] = json!(busy);
        match paid {
            Some(p) => c = p,
            None if failed.is_some() => {
                (r["empty"], r["cards"]) = (json!(failed.map(|e| e.to_string())), json!([]));
                return r;
            }
            None => {
                r["waiting"] = json!(true);
                return r;
            }
        }
    }
    fin_desk::show(&mut r, &c, sym, tab);
    r
}

fn fin_card(v: &Value) -> Value {
    let sym = st(&v["symbol"]).trim();
    let Some(c) = company(sym, v["card"] == "dividends").0 else { return json!({}) };
    let annual = std::env::var_os("CHARTIZER_FIN_ANNUAL").is_some();
    FINANCIALS.with(st(&v["desk"]), |d| d.card(&c, sym, v, crate::look::dark(), annual, net::now()))
}

fn curve(v: &Value) -> Value {
    use chartizer_core::futures::{CurveSpec, Now};
    let mut q = v.clone();
    q["overlays"] = json!(chosen("curve.overlays", None));
    let sym = st(&v["symbol"]).trim();
    let spec = CurveSpec::of(sym, Now::new(chartizer_core::unix_now(), chartizer_core::timezones::exchange_zone(sym)));
    let busy = match spec {
        Some(sp) if v["demo"] != true => fetched("curve", format!("curve:{sym}"), move || {
            chartizer_data::curve(&sp, false).map(|_| ())
        }).0,
        _ => false,
    };
    q["again"] = json!(true);
    q["head"] = json!(busy);
    let mut r = crate::curve_call(&q);
    r["loading"] = json!(busy);
    r
}

/// The open card of the window (fin_view.rs `event_card`): what is known at once, all of it once the financials are in.
fn event(v: &Value) -> Value {
    let Some((sym, spot)) = windows::card_now(st(&v["window"])) else { return Value::Null };
    if spot.is_null() {
        return json!({"at": null});
    }
    let fin = if crate::demo() { Some(fin_view::demo(chartizer_core::unix_now())) } else { chartizer_data::financials_cached(&sym).map(|f| f.0) };
    let what = format!("financials:{sym}:false");
    let busy = fin.is_none() && fetched("event", what, move || chartizer_data::financials(&sym).map(|_| ())).0;
    let mut r = fin_view::event_card(&spot, fin.as_ref(), busy);
    r["at"] = json!([spot["x"], spot["y"]]);
    r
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
        crypto::perp_stats(perp).ok()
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
    let menu = chartizer_core::symbols::crypto_product(&sym).is_some() || chartizer_core::symbols::feed_family(&sym).is_some();
    let label = chartizer_data::source::label_recent(&sym).or_else(|| menu.then(|| chartizer_core::words::w("dataSource").to_string()));
    let active = v["chart"].as_u64().is_some_and(|c| windows::is_active(c as usize));
    json!({"label": label, "line": line, "menu": menu, "warning": active.then(crate::broker_call::warning)})
}

fn chart_symbol(v: &Value) -> Option<String> {
    with(v["chart"].as_u64()? as usize, |s| s.symbol.trim().to_string()).filter(|s| !s.is_empty())
}

fn quote(v: &Value) -> Value {
    let Some(sym) = chart_symbol(v) else { return json!({}) };
    let mut r = chartizer_data::stream::quote(&sym).map_or_else(|| json!({}), |q| quote_text(&q));
    (r["symbol"], r["display"], r["delay"]) = (json!(sym), json!(chartizer_core::symbols::display(&sym)), chartizer_data::index::delay_json(&sym));
    r
}

fn quote_text(q: &chartizer_data::Quote) -> Value {
    chartizer_core::format::quote_text(q.price, q.previous_close, q.ext, q.ext_label.as_deref())
}

// MARK: The watchlist's rows

/// What the apps were last told of each row.
static ROWS: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());

/// The rows of `symbols` that read otherwise than last told, by symbol: {"name","tip","delay"} with a quote's texts (format.rs
/// `quote_text`); without a quote chartizer_core::format::NONE, and under it why there is none, where that is known.
pub(crate) fn rows(symbols: &[String], missing: &Value) -> Value {
    let futures = chartizer_core::docs::pref("watchlist.futuresNames") != false;
    let names = chartizer_core::names::names_json(symbols, futures, crate::phone(), chartizer_core::names::now());
    let mut told = lock(&ROWS);
    told.retain(|k, _| symbols.contains(k));
    let mut out = serde_json::Map::new();
    for s in symbols {
        let mut r = chartizer_data::stream::quote(s).map_or_else(|| json!({"price": chartizer_core::format::NONE, "ext": missing[s]}), |q| quote_text(&q));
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
    asked: BTreeMap<String, Option<(Wanted, logos::Meta, usize)>>,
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
    if kind["urls"].is_null() {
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
            let w = Wanted { key: key.into(), urls: vec![], start: 0, check: true };
            s.asked.insert(key.into(), Some((w, meta, 0)));
            to_app(key, &b);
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
            logos::Fetch::New { bytes, meta, index } => {
                let key = w.key.clone();
                s.asked.insert(key.clone(), Some((w, meta, index)));
                to_app(&key, &bytes);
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

/// An image for the app to decode.
fn to_app(key: &str, image: &[u8]) {
    tell(|n| n.images.push(json!({"key": key, "data": B64.encode(image), "px": logos::PX, "dots": 24})));
}

fn keep(v: &Value) -> Value {
    let key = st(&v["key"]);
    let mut s = lock(&LOGOS);
    let Some(Some((mut w, meta, index))) = s.asked.remove(key) else { return json!({}) };
    if let Some(png) = v["png"].as_str().and_then(|p| B64.decode(p).ok()) {
        let discs = chartizer_core::logo::discs(&B64.decode(st(&v["px"])).unwrap_or_default(), v["premultiplied"] == true);
        logos::store(key, &png, &logos::Meta { discs: Some(discs.clone()), ..meta });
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
    let was = chartizer_core::docs::pref(key);
    let was = st(&was);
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
        // Settings (settings_ui.rs): {"window"?: whose active chart's zone the Time Zone row names}.
        "settingsUi" => {
            let prefs = chartizer_core::docs::text(chartizer_core::docs::Doc::Prefs);
            let window = v["window"].as_str().map(String::from).or_else(|| crate::windows::target(&Value::Null)).unwrap_or_default();
            let zone = chartizer_core::docs::pref("chart.timeZone");
            let zone = chartizer_core::timezones::title(st(&zone), &crate::windows::symbol(&window));
            chartizer_core::settings_ui::all(chartizer_core::platform(v), &prefs, &zone)
        }
        "finCard" => fin_card(v),
        "finClose" => {
            FINANCIALS.with(st(&v["desk"]), |d| *d = FinDesk::default());
            json!({})
        }
        "eventCard" => event(v),
        "chartSource" => source(v),
        "chartQuote" => quote(v),
        "toolbarSteps" => json!({"steps": chartizer_core::menus::toolbar_steps(cfg!(target_os = "macos"))}),
        "reloadTip" => {
            let at = chartizer_data::stream::came() as f64;
            let time = || chartizer_core::timezones::time_of_day(at, true);
            json!({"text": if at > 0.0 { chartizer_core::words::named("reloadUpdated", &time()) } else { chartizer_core::words::here("reloadHelp") }})
        }
        "logo" => {
            let mut k = match v["country"].as_str() {
                Some(c) => LogoKind::Flag(chartizer_core::exchanges::flag(c)),
                None => chartizer_core::logo::kind(st(&v["symbol"]), chartizer_core::names::now()),
            }
            .to_json();
            logo(&mut k);
            k
        }
        "logoKeep" => keep(v),
        // The secure store didn't take a secret (watch.rs): {"account","reason"}.
        "secretFailed" => {
            crate::broker_call::refuse(st(&v["account"]), Some(st(&v["reason"])));
            crate::broker_call::tell_page();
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
