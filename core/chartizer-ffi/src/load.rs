//! A chart's load in three steps, so a shell never holds its chart's lock while the network answers: `loadPlan` (a chart
//! command, quick: what to fetch, without changing the chart), `loadFetch` (`cz_call`, slow, touches no chart) and
//! `loadTake` (a chart command, quick: symbol, timeframe, bars, compares and extras at once, so a chart never shows one
//! symbol's name over another's bars).
//!
//! Another symbol or timeframe is on the chart from its plan on: its name at once, over the bars kept of it or over none
//! ("loading…"), so what is up is never another chart's. The rest comes in parts, each as soon as it is known: a load
//! that has more to come answers `loadTake` with `"more"`, and the shell runs `loadFetch` and `loadTake` for the next,
//! until nothing is left. The first part of a new symbol or timeframe is there at once, for the shell to show the switch
//! (`"loading"`: its bars are still to come); then a coin's newest bars from its own exchange, the bars, the compares,
//! what the studies need beside the bars, and a new symbol's earnings and dividends, once as they are known and once
//! more with what the company's financials add.

use chartizer_core::events::{fill_reported, ChartEvent};
use chartizer_core::financials::Financials;
use chartizer_core::session::{self, Extras, ExtrasRequest, Session};
use chartizer_core::{symbols, Bar, Interval};
use chartizer_data::router::{self, Route};
use chartizer_data::shelf;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Mutex;

/// Bars this young (seconds) are shown again without asking.
const FRESH: f64 = 15.0;

type Bars = Result<Vec<Bar>, String>;

/// What a fetch brought, until its chart takes it.
struct Loaded {
    symbol: String,
    interval: Interval,
    extended: bool,
    /// Generated bars, which get generated events.
    demo: bool,
    /// The bars are still to come.
    loading: bool,
    /// None: this part has none.
    bars: Option<Bars>,
    compares: Vec<(String, Bars)>,
    extras: Option<Extras>,
    /// A new symbol's events, and its next earnings date as known.
    events: Option<Vec<ChartEvent>>,
    next_earnings: Option<f64>,
}

impl Loaded {
    fn new(symbol: &str, interval: Interval, extended: bool) -> Loaded {
        Loaded { symbol: symbol.into(), interval, extended, demo: false, loading: false, bars: None, compares: vec![], extras: None, events: None, next_earnings: None }
    }

    /// With the part that came right after it.
    fn and(mut self, l: Loaded) -> Loaded {
        if l.bars.is_some() {
            (self.bars, self.loading, self.demo) = (l.bars, l.loading, l.demo);
        }
        if l.events.is_some() {
            (self.events, self.next_earnings) = (l.events, l.next_earnings);
        }
        self.compares.extend(l.compares);
        self.extras = l.extras.or(self.extras);
        self
    }
}

/// With the ticket of the part after it.
static HELD: Mutex<BTreeMap<u64, (Loaded, Option<u64>)>> = Mutex::new(BTreeMap::new());
/// What fetches still under way will bring (`"more"`).
static COMING: Mutex<BTreeMap<u64, Receiver<Loaded>>> = Mutex::new(BTreeMap::new());

/// Keeps `x` under a new ticket (the last 64: a chart that closed never takes its own).
fn hold<T>(m: &Mutex<BTreeMap<u64, T>>, x: T) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let t = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut m) = m.lock() {
        m.insert(t, x);
        while m.len() > 64 {
            m.pop_first();
        }
    }
    t
}

/// `{"cmd":"loadPlan","symbol"?,"interval"?,"demo"?,"only"?}`: what to fetch for the chart, which shows `symbol` and
/// `interval` from now on when given (`Session::switch_to`). `only`: "compares" or "extras", for the ones not loaded
/// yet; "due": the bars again when their time has come (`pace::bars_due`); `"empty"` when there is nothing to do.
pub fn plan(c: &mut Session, v: &Value) -> Value {
    let _ = chartizer_core::session::HOURS_CHANGED.set(chartizer_data::stream::tick_charts);
    let demo = v["demo"].as_bool() == Some(true);
    let extended = c.prefs.extended_hours;
    let only = v["only"].as_str().unwrap_or("");
    let head = |symbol: &str, iv: Interval| json!({"symbol": symbol, "interval": iv.name(), "extended": extended, "demo": demo});
    let now = chartizer_data::net::now();
    if only == "due" {
        // (Never asked for: its first load is still to come.)
        let other_hours = c.asked_at > 0.0 && c.asked_for != c.asked_key();
        let due = other_hours || chartizer_data::pace::bars_due(&c.symbol, c.interval, now - c.asked_at, now) == Some(0.0);
        if demo || c.loading || c.symbol.is_empty() || !due {
            return json!({"empty": true});
        }
    } else if !only.is_empty() {
        let mut p = head(&c.symbol, c.interval);
        match only {
            "compares" => p["compares"] = json!(waiting(c)),
            _ => p["extras"] = c.extras_request().map(|r| r.to_json()).unwrap_or(Value::Null),
        }
        p["empty"] = json!(p["compares"].as_array().is_none_or(|a| a.is_empty()) && p["extras"].is_null());
        return p;
    }
    let symbol = Some(v["symbol"].as_str().unwrap_or("").trim().to_uppercase()).filter(|s| !s.is_empty()).unwrap_or_else(|| c.symbol.clone());
    let interval = v["interval"].as_str().and_then(Interval::from_name).unwrap_or(c.interval);
    let new = !c.shows(&symbol, interval);
    if new {
        let kept = |s: &str| shelf::peek(s, interval, Route { extended, brokers: true }).filter(|_| !demo);
        c.switch_to(&symbol, interval, kept(&symbol).unwrap_or_default());
        for s in c.missing_compares() {
            if let Some(b) = kept(&s) {
                c.set_compare_bars(&s, b);
            }
        }
    }
    (c.asked_at, c.asked_for) = (now, c.asked_key());
    c.load_error = None;
    let mut p = head(&symbol, interval);
    p["bars"] = json!(true);
    p["new"] = json!(new);
    p["events"] = json!(!demo && c.events_symbol != symbol);
    p["compares"] = json!(c.compare_symbols);
    // Finer bars for volume profiles and venue sums for net dollar volume, fresh with each load.
    p["extras"] = c.extras_request().map(|r| r.to_json()).unwrap_or(Value::Null);
    p
}

/// `{"fn":"loadFetch","plan" | "more"}` → `{"ticket"}` (0: nothing more came). Blocks.
pub fn fetch(v: &Value) -> Value {
    let p = &v["plan"];
    let route = Route { extended: p["extended"].as_bool() == Some(true), brokers: true };
    let got = part(v, p, route, chartizer_core::timezones::local_zone());
    json!({"ticket": got.map_or(0, |l| hold(&HELD, l))})
}

/// The part `v["more"]` stands for, else the first one of the load `p`.
fn part(v: &Value, p: &Value, route: Route, tz: chrono_tz::Tz) -> Option<(Loaded, Option<u64>)> {
    match v["more"].as_u64() {
        Some(t) => COMING.lock().ok().and_then(|mut m| m.remove(&t)).and_then(next),
        None => start(p, route, tz),
    }
}

/// `fetch` for a shell that keeps its charts' data itself (the Mac and iPhone): `{"symbol","interval","new","events",
/// "compares","bars"}` or `{"more"}`, as a plan → what came, `{"bars"?,"loading","error"?,"compares":{symbol: bars |
/// null},"events"?,"nextEarnings"?,"more"?}`. Each part there is replaces the chart's own. The first answer for a new
/// symbol or timeframe is there at once, with the bars kept of it or none, and no events of the last symbol's
/// ("loading": its own are still to come); without "events" the chart keeps them and the next earnings date.
pub fn answer(v: &Value, route: Route, tz: chrono_tz::Tz) -> Value {
    let Some((mut l, more)) = part(v, v, route, tz) else { return json!({}) };
    if l.loading {
        l.bars = l.bars.or_else(|| Some(Ok(shelf::peek(&l.symbol, l.interval, route).unwrap_or_default())));
        if v["events"] == true {
            l.events.get_or_insert_with(Vec::new);
        }
    }
    let mut o = json!({"more": more, "loading": l.loading});
    if let Some(b) = &l.bars {
        match failure(&l.symbol, b).filter(|_| !l.loading) {
            Some(e) => o["error"] = json!(e),
            None => o["bars"] = crate::swift_call::enc_bars(b.as_deref().unwrap_or_default()),
        }
    }
    if !l.compares.is_empty() {
        o["compares"] = l.compares.iter().map(|(s, b)| (s.clone(), b.as_deref().map(|b| crate::swift_call::enc_bars(b)).unwrap_or(Value::Null))).collect();
    }
    if let Some(e) = &l.events {
        o["events"] = e.iter().map(|e| e.to_json()).collect();
        o["nextEarnings"] = json!(l.next_earnings);
    }
    o
}

/// What a chart says instead of showing bars.
fn failure(symbol: &str, b: &Bars) -> Option<String> {
    let name = symbols::display(symbol);
    match b {
        Ok(b) if !b.is_empty() => None,
        Ok(_) => Some(chartizer_core::words::named("noDataFor", &name)),
        Err(e) => Some(format!("{name}: {e}")),
    }
}

/// The next part of a load under way with those that are there already, and the ticket of what comes after them.
fn next(rx: Receiver<Loaded>) -> Option<(Loaded, Option<u64>)> {
    let mut l = rx.recv().ok()?;
    loop {
        match rx.try_recv() {
            Ok(later) => l = l.and(later),
            Err(TryRecvError::Empty) => return Some((l, Some(hold(&COMING, rx)))),
            Err(TryRecvError::Disconnected) => return Some((l, None)),
        }
    }
}

fn start(p: &Value, route: Route, tz: chrono_tz::Tz) -> Option<(Loaded, Option<u64>)> {
    let symbol = p["symbol"].as_str()?;
    let interval = p["interval"].as_str().and_then(Interval::from_name)?;
    let (tx, rx) = channel();
    let job = p.clone();
    if p["new"] != true {
        let whole = p["bars"] != true;
        std::thread::spawn(move || run(&job, route, tz, tx));
        // (The compares or the extras alone: one part.)
        return if whole { Some((rx.iter().reduce(Loaded::and)?, None)) } else { next(rx) };
    }
    // The switch itself, at once.
    let mut l = Loaded::new(symbol, interval, route.extended);
    (l.loading, l.next_earnings) = (true, chartizer_data::financials_cached(symbol).and_then(|(f, _)| f.next_earnings));
    std::thread::spawn(move || run(&job, route, tz, tx));
    Some((l, Some(hold(&COMING, rx))))
}

/// The whole fetch, each part sent as it comes: the bars, then the compares and the extras, asked for beside them; the
/// events whenever they are known.
fn run(p: &Value, route: Route, tz: chrono_tz::Tz, tx: Sender<Loaded>) {
    let symbol = p["symbol"].as_str().unwrap_or("").to_string();
    let interval = p["interval"].as_str().and_then(Interval::from_name).unwrap_or(Interval::D1);
    let (demo, new) = (p["demo"].as_bool() == Some(true), p["new"] == true);
    let compares: Vec<String> = chartizer_core::texts(&p["compares"]);
    let get = |s: &str, iv: Interval| shelf::bars(s, iv, route, tz, FRESH);
    let part = || Loaded::new(&symbol, interval, route.extended);
    if new && !demo {
        chartizer_data::stream::ahead(&symbol);
    }
    if p["events"].as_bool() == Some(true) {
        let (l, tx) = (part(), tx.clone());
        std::thread::spawn(move || send_events(l, &tx));
    }
    std::thread::scope(|s| {
        let c = s.spawn(|| fetch_compares(compares, interval, demo, &|s| get(s, interval).map_err(|e| e.to_string())));
        let x = s.spawn(|| {
            let r = ExtrasRequest::from_json(&p["extras"])?;
            Some(if demo { chartizer_data::extras::fetch(&r, true) } else {
                chartizer_data::extras::fetch_with(&r, &get, &|o| chartizer_data::extras::net_volume(&r.symbol, r.interval, o))
            })
        });
        // (A part nobody waits for any more goes nowhere.)
        if p["bars"].as_bool() == Some(true) {
            let send = |b: Bars| tx.send(Loaded { bars: Some(b), demo, ..part() });
            if demo {
                let _ = send(Ok(session::demo_bars(600, 42, interval)));
            } else {
                let newest = (new && shelf::peek(&symbol, interval, route).is_none()).then(|| router::newest_bars(&symbol, interval)).flatten();
                if let Some(b) = newest {
                    let _ = send(Ok(b));
                }
                let mut b = get(&symbol, interval).map_err(|e| e.to_string());
                // (CI's captures of online charts need bars where the network gives none.)
                if b.as_ref().map_or(true, |b| b.is_empty()) && std::env::var_os("CHARTIZER_DEMO_FALLBACK").is_some() {
                    b = Ok(session::demo_bars(600, 42, interval));
                }
                chartizer_data::pace::note_load(&symbol, interval, b.as_ref().is_ok_and(|b| !b.is_empty()));
                let _ = send(b);
            }
        }
        let compares = c.join().unwrap_or_default();
        if !compares.is_empty() {
            let _ = tx.send(Loaded { compares, ..part() });
        }
        if let Some(e) = x.join().ok().flatten() {
            let _ = tx.send(Loaded { extras: Some(e), ..part() });
        }
    });
}

/// A symbol's earnings and dividends as they are known, then with its financials (the beat or miss, the next date).
fn send_events(l: Loaded, tx: &Sender<Loaded>) {
    let mut events = chartizer_data::events(&l.symbol);
    let known = chartizer_data::financials_cached(&l.symbol);
    let more = !events.is_empty() && known.as_ref().is_none_or(|(_, age)| *age > 30.0 * 60.0);
    let mut give = |f: Option<&Financials>| {
        if let Some(f) = f {
            fill_reported(&mut events, f);
        }
        let _ = tx.send(Loaded { events: Some(events.clone()), next_earnings: f.and_then(|f| f.next_earnings), ..Loaded::new(&l.symbol, l.interval, l.extended) });
    };
    give(known.as_ref().map(|k| &k.0));
    if more {
        give(chartizer_data::financials(&l.symbol).ok().or(known.map(|k| k.0)).as_ref());
    }
}

/// `{"cmd":"loadTake","ticket"}` → `{"stale"}` when the chart moved on meanwhile (nothing changed), else `{"loading"}`
/// (its bars are still to come) with `"error": text | null` when it brought bars, and `"more"` when there is another part.
pub fn take(c: &mut Session, v: &Value) -> Value {
    let ticket = v["ticket"].as_u64();
    if ticket == Some(0) {
        return json!({"loading": c.loading, "more": added_meanwhile(c)});
    }
    let Some((l, more)) = ticket.and_then(|t| HELD.lock().ok()?.remove(&t)) else { return json!({"stale": true}) };
    // (A symbol's events are the same on every timeframe.)
    let here = l.symbol == c.symbol && l.interval == c.interval && l.extended == c.prefs.extended_hours;
    if !here && (l.symbol != c.symbol || l.events.is_none()) {
        return json!({"stale": true});
    }
    let mut out = json!({});
    if let Some(bars) = l.bars.filter(|_| here) {
        (c.loading, c.load_error) = (l.loading, failure(&c.symbol, &bars));
        if c.load_error.is_none() {
            c.set_bars(bars.unwrap_or_default());
            c.forget_extras();
            if l.demo {
                c.demo_events();
            }
        }
        out["error"] = json!(c.load_error);
    }
    if let Some(ev) = l.events {
        let s = c.symbol.clone();
        c.set_events(&s, ev, l.next_earnings);
    } else if l.next_earnings.is_some() {
        c.chart.next_earnings = l.next_earnings;
    }
    if here {
        take_compares(c, l.compares);
        if let Some(e) = l.extras {
            c.set_extras(e);
        }
    }
    out["more"] = json!(more.or_else(|| added_meanwhile(c)));
    out["loading"] = json!(c.loading);
    out
}

/// The compares neither loaded nor failed.
fn waiting(c: &Session) -> Vec<String> {
    c.missing_compares().into_iter().filter(|s| !c.compare_errors.contains_key(s)).collect()
}

/// Compares added while the bars loaded: fetched as one more part.
fn added_meanwhile(c: &mut Session) -> Option<u64> {
    if c.loading || waiting(c).is_empty() {
        return None;
    }
    let (p, (tx, rx)) = (plan(c, &json!({"only": "compares"})), channel());
    let route = Route { extended: c.prefs.extended_hours, brokers: true };
    std::thread::spawn(move || run(&p, route, chartizer_core::timezones::local_zone(), tx));
    Some(hold(&COMING, rx))
}

/// Fetches compares side by side (generated bars for demos).
fn fetch_compares(symbols: Vec<String>, iv: Interval, demo: bool, get: &(dyn Fn(&str) -> Bars + Sync)) -> Vec<(String, Bars)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = symbols
            .iter()
            .enumerate()
            .map(|(k, s)| (s, sc.spawn(move || if demo { Ok(session::demo_bars(600, 43 + k as u64, iv)) } else { get(s) })))
            .collect();
        // A fetch that failed (several at once can be refused for a moment) is tried once more, alone.
        jobs.into_iter()
            .filter_map(|(s, j)| {
                let b = j.join().ok()?;
                Some((s.clone(), if demo || b.as_ref().is_ok_and(|b| !b.is_empty()) { b } else { get(s) }))
            })
            .collect()
    })
}

/// Still failing, a compare is marked so its chip says so instead of "loading…" for good.
fn take_compares(c: &mut Session, got: Vec<(String, Bars)>) {
    for (sym, b) in got {
        match b {
            Ok(b) if !b.is_empty() => c.set_compare_bars(&sym, b),
            Ok(_) => c.set_compare_error(&sym, "No data"),
            Err(e) => c.set_compare_error(&sym, &e),
        }
    }
}

// MARK: The loads the core runs for the charts of its windows (windows.rs)

/// How many loads run for a chart, and what its studies last asked for beside the bars.
static RUNNING: Mutex<BTreeMap<usize, (usize, String)>> = Mutex::new(BTreeMap::new());

fn running<R>(id: usize, f: impl FnOnce(&mut (usize, String)) -> R) -> R {
    f(RUNNING.lock().unwrap_or_else(|e| e.into_inner()).entry(id).or_default())
}

pub(crate) fn forget(id: usize) {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
}

/// Starts what chart `id` needs and hasn't asked for: the bars of another symbol, timeframe or choice of hours, a compare
/// added, what its studies need beside the bars. While a load runs only new bars start another; the rest is looked at
/// again when it ends (`after`: one ended, so the same request isn't made at once again).
pub(crate) fn see_to(id: usize, after: bool) {
    let demo = crate::demo();
    let plan = crate::charts::with(id, |c| {
        if c.symbol.trim().is_empty() {
            return None;
        }
        if c.asked_for != c.asked_key() {
            return Some(plan(c, &json!({"demo": demo})));
        }
        if c.loading || running(id, |r| r.0) > 0 {
            return None;
        }
        let missing = plan(c, &json!({"only": "compares", "demo": demo}));
        if missing["empty"] != true {
            return Some(missing);
        }
        let extras = plan(c, &json!({"only": "extras", "demo": demo}));
        (extras["empty"] != true && !(after && running(id, |r| r.1 == extras["extras"].to_string()))).then_some(extras)
    });
    if let Some(p) = plan.flatten() {
        start_for(id, p);
    }
}

/// Loads chart `id` again: its bars have come due (`only_due`), or the person asks. Seconds until they are due next.
pub(crate) fn again(id: usize, only_due: bool) -> Option<f64> {
    let mut v = json!({"demo": crate::demo()});
    if only_due {
        v["only"] = json!("due");
    }
    let (p, next) = crate::charts::with(id, |c| {
        let p = plan(c, &v);
        let now = chartizer_data::net::now();
        (p, chartizer_data::pace::bars_due(&c.symbol, c.interval, now - c.asked_at, now).filter(|_| !c.loading))
    })?;
    if p["empty"] != true {
        start_for(id, p);
    }
    next.filter(|_| !crate::demo())
}

fn start_for(id: usize, p: Value) {
    running(id, |r| {
        r.0 += 1;
        if p["extras"].is_object() {
            r.1 = p["extras"].to_string();
        }
    });
    if p["new"] == true {
        crate::windows::switched(id);
    }
    std::thread::spawn(move || {
        let mut q = json!({"plan": p});
        loop {
            let part = fetch(&q);
            let Some(r) = crate::charts::with(id, |c| take(c, &part)) else { return forget(id) };
            if r["stale"] == true {
                break;
            }
            crate::windows::loaded(id);
            let Some(more) = r["more"].as_u64() else { break };
            q = json!({"more": more});
        }
        running(id, |r| r.0 = r.0.saturating_sub(1));
        see_to(id, true);
        // (When it is due next depends on how this went.)
        crate::windows::wake();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a planned load to its end; the last answer that brought something.
    fn go(c: &mut Session, plan: &Value) -> Value {
        let mut got = take(c, &fetch(&json!({"plan": plan})));
        let mut last = got.clone();
        while let Some(m) = got["more"].as_u64() {
            got = take(c, &fetch(&json!({"more": m})));
            if got.get("error").is_some() || got["stale"] == true {
                last = got.clone();
            }
        }
        last["more"].take();
        last
    }

    #[test]
    fn a_pick_shows_at_once_and_only_the_last_one_loads() {
        let mut c = Session::new(false);
        let p = plan(&mut c, &json!({"symbol": "aapl", "interval": "D", "demo": true}));
        assert_eq!(go(&mut c, &p), json!({"error": null, "loading": false, "more": null}));
        assert_eq!((c.symbol.as_str(), c.chart.bars.len(), c.loading), ("AAPL", 600, false));
        assert!(!c.events.is_empty(), "demo bars bring their events");

        // MSFT picked: its name at once, and nothing of AAPL's under it.
        let first = plan(&mut c, &json!({"symbol": "MSFT", "demo": true}));
        assert_eq!((c.symbol.as_str(), c.chart.bars.len(), c.loading), ("MSFT", 0, true));
        assert!(c.events.is_empty());
        let part = fetch(&json!({"plan": first}));
        assert_eq!(take(&mut c, &part)["loading"], true, "the first part is the switch alone");
        // A timeframe before the bars arrived is MSFT's.
        let second = plan(&mut c, &json!({"interval": "1h", "demo": true}));
        assert_eq!((second["symbol"].as_str(), second["interval"].as_str()), (Some("MSFT"), Some("1h")));
        assert_eq!(go(&mut c, &first)["stale"], true, "the older answer changes nothing");
        assert_eq!((c.chart.bars.len(), c.loading), (0, true));
        assert_eq!(go(&mut c, &second)["error"], Value::Null);
        assert_eq!((c.symbol.as_str(), c.interval.name(), c.chart.bars.len(), c.loading), ("MSFT", "1h", 600, false));

        // The same chart again (Reload) keeps its bars while it loads.
        let again = plan(&mut c, &json!({"demo": true}));
        assert_eq!((again["new"].as_bool(), c.chart.bars.len(), c.loading), (Some(false), 600, false));
    }

    /// The Mac and iPhone hand the answer's events back to their chart's session as they came.
    #[test]
    fn an_answers_events_reach_the_mirrored_chart() {
        let mut demo = Session::new(false);
        let p = plan(&mut demo, &json!({"symbol": "AAPL", "interval": "D", "demo": true}));
        go(&mut demo, &p);
        assert!(!demo.events.is_empty());
        let (tx, rx) = channel();
        tx.send(Loaded { events: Some(demo.events.clone()), ..Loaded::new("AAPL", Interval::D1, false) }).unwrap();
        drop(tx);
        let a = answer(&json!({"more": hold(&COMING, rx)}), Route { extended: false, brokers: false }, chrono_tz::Tz::UTC);
        let mut c = Session::new(false);
        c.mirror(&json!({"symbol": "AAPL", "interval": "D", "events": a["events"]}));
        assert_eq!(c.events, demo.events);
    }

    #[test]
    fn a_failed_load_says_so_over_no_other_symbols_bars() {
        let mut c = Session::new(false);
        let p = plan(&mut c, &json!({"symbol": "AAPL", "demo": true}));
        go(&mut c, &p);
        c.switch_to("ZZZZ", c.interval, vec![]);
        let held = Loaded { bars: Some(Err("offline".into())), ..Loaded::new("ZZZZ", c.interval, c.prefs.extended_hours) };
        HELD.lock().unwrap().insert(u64::MAX, (held, None));
        assert_eq!(take(&mut c, &json!({"ticket": u64::MAX}))["error"], "ZZZZ: offline");
        assert_eq!((c.symbol.as_str(), c.chart.bars.len(), c.loading), ("ZZZZ", 0, false));
    }
}
