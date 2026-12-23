//! A chart's load in three steps, so a shell never holds its chart's lock while the network answers: `loadPlan` (a chart
//! command, quick: what to fetch, without changing the chart), `loadFetch` (`cz_call`, slow, touches no chart) and
//! `loadTake` (a chart command, quick: symbol, timeframe, bars, compares and extras at once, so a chart never shows one
//! symbol's name over another's bars).
//!
//! A chart paints a new symbol or timeframe once, from the final data: the previous chart stays up while the bars load,
//! and the live price, back within `QUOTE_WAIT` of them, goes into the same paint. A load that has more to come answers
//! `loadTake` with `"more"`: the shell runs `loadFetch` and `loadTake` for the rest, until nothing is left. That is
//! an older copy of the bars when the source takes longer than `HOLD`, and a new symbol's earnings and dividends, which
//! never hold the chart back: as soon as they are known, then once more with what the company's financials add.

use chartizer_core::events::{fill_reported, ChartEvent};
use chartizer_core::financials::Financials;
use chartizer_core::session::{self, Extras, ExtrasRequest, Session};
use chartizer_core::{symbols, Bar, Interval};
use chartizer_data::{router::Route, shelf};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

const HOLD: Duration = Duration::from_secs(1);
const QUOTE_WAIT: Duration = Duration::from_millis(300);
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
    /// None: the compares, extras or events only.
    bars: Option<Bars>,
    compares: Vec<(String, Bars)>,
    extras: Option<Extras>,
    /// A new symbol's events (None: still loading, or not a new symbol) and its next earnings date, as known.
    events: Option<Vec<ChartEvent>>,
    next_earnings: Option<f64>,
    /// The events come once more, with the company's financials (their beat or miss, the next date).
    again: bool,
}

impl Loaded {
    fn new(symbol: &str, interval: Interval, extended: bool) -> Loaded {
        Loaded { symbol: symbol.into(), interval, extended, demo: false, bars: None, compares: vec![], extras: None, events: None, next_earnings: None, again: false }
    }
}

/// With the ticket of the part after it.
static HELD: Mutex<BTreeMap<u64, (Loaded, Option<u64>)>> = Mutex::new(BTreeMap::new());
/// What fetches still under way will bring (`"more"`).
static COMING: Mutex<BTreeMap<u64, Receiver<(Loaded, Option<Receiver<Loaded>>)>>> = Mutex::new(BTreeMap::new());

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

/// `{"cmd":"loadPlan","symbol"?,"interval"?,"demo"?,"only"?}`: what to fetch for the chart, on `symbol` and
/// `interval` when given. Without them it is what the chart shows, or what a load still under way is about to show (a
/// timeframe picked while a new symbol loads is for the new symbol). `only`: "compares" or "extras", for the ones not
/// loaded yet; "due": the bars again when their time has come (`pace::bars_due`); `"empty"` when there is nothing to do.
pub fn plan(c: &mut Session, v: &Value) -> Value {
    let _ = chartizer_core::session::HOURS_CHANGED.set(chartizer_data::stream::tick_charts);
    let demo = v["demo"].as_bool() == Some(true);
    let extended = c.prefs.extended_hours;
    let only = v["only"].as_str().unwrap_or("");
    let head = |symbol: &str, iv: Interval| json!({"symbol": symbol, "interval": iv.name(), "extended": extended, "demo": demo});
    let now = chartizer_data::net::now();
    if only == "due" {
        let loading = c.wanted() != (c.symbol.clone(), c.interval);
        // (Never asked for: its first load is still to come.)
        let other_hours = c.asked_at > 0.0 && c.interval.is_intraday() && c.asked_extended != extended;
        let due = other_hours || chartizer_data::pace::bars_due(&c.symbol, c.interval, now - c.asked_at, now) == Some(0.0);
        if demo || loading || c.symbol.is_empty() || !due {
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
    let (base, base_iv) = c.wanted();
    let symbol = Some(v["symbol"].as_str().unwrap_or("").trim().to_uppercase()).filter(|s| !s.is_empty()).unwrap_or(base);
    let interval = v["interval"].as_str().and_then(Interval::from_name).unwrap_or(base_iv);
    let new = !c.shows(&symbol, interval);
    c.want(&symbol, interval);
    (c.asked_at, c.asked_extended) = (now, extended);
    c.load_error = None;
    let mut p = head(&symbol, interval);
    p["bars"] = json!(true);
    p["new"] = json!(new);
    p["events"] = json!(!demo && c.events_symbol != symbol);
    p["compares"] = json!(c.compare_symbols);
    // Finer bars for volume profiles and venue sums for net dollar volume, fresh with each load.
    p["extras"] = c.extras_request_for(&symbol, interval).map(|r| r.to_json()).unwrap_or(Value::Null);
    p
}

/// `{"fn":"loadFetch","plan" | "more"}` → `{"ticket"}`. Blocks.
pub fn fetch(v: &Value) -> Value {
    let route = |p: &Value| Route { extended: p["extended"].as_bool() == Some(true), brokers: true };
    let r = match v["more"].as_u64() {
        Some(t) => COMING.lock().ok().and_then(|mut m| m.remove(&t)).and_then(next),
        None => start(&v["plan"], route(&v["plan"]), chartizer_core::timezones::local_zone()),
    };
    r.map(|l| json!({"ticket": hold(&HELD, l)})).unwrap_or(Value::Null)
}

/// `fetch` for a shell that keeps its charts' data itself (the Mac and iPhone): `{"symbol","interval","new","events",
/// "compares","bars"}` or `{"more"}`, as a plan → what came, `{"bars"?,"error"?,"compares":{symbol: bars | null},
/// "events"?,"nextEarnings"?,"more"?}`. Each part there is replaces the chart's own: a new symbol's first answer always
/// has its bars and events (none when they failed or are still to come), so the last symbol's don't stay up under the
/// new name; without "events" the chart keeps them and the next earnings date.
pub fn answer(v: &Value, route: Route, tz: chrono_tz::Tz) -> Value {
    let got = match v["more"].as_u64() {
        Some(t) => COMING.lock().ok().and_then(|mut m| m.remove(&t)).and_then(next),
        None => start(v, route, tz),
    };
    let Some((l, more)) = got else { return json!({}) };
    let moved = v["more"].is_null() && v["events"] == true;
    let mut o = json!({"more": more});
    if let Some(b) = &l.bars {
        match failure(&l.symbol, b) {
            Some(e) => {
                o["error"] = json!(e);
                if moved {
                    o["bars"] = json!([]);
                }
            }
            None => o["bars"] = crate::swift_call::enc_bars(b.as_deref().unwrap_or_default()),
        }
        if moved {
            (o["events"], o["nextEarnings"]) = (json!([]), json!(l.next_earnings));
        }
    }
    if !l.compares.is_empty() {
        o["compares"] = l.compares.iter().map(|(s, b)| (s.clone(), b.as_deref().map(|b| crate::swift_call::enc_bars(b)).unwrap_or(Value::Null))).collect();
    }
    if let Some(e) = &l.events {
        o["events"] = e.iter().map(crate::swift_data::event_json).collect();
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

/// The next part of a load under way, and the ticket of the one after it.
fn next(rx: Receiver<(Loaded, Option<Receiver<Loaded>>)>) -> Option<(Loaded, Option<u64>)> {
    let (l, events) = rx.recv().ok()?;
    Some((l, events.map(events_later)))
}

fn events_later(rx: Receiver<Loaded>) -> u64 {
    let (tx, out) = channel();
    std::thread::spawn(move || {
        if let Ok(l) = rx.recv() {
            let rest = l.again.then_some(rx);
            let _ = tx.send((l, rest));
        }
    });
    hold(&COMING, out)
}

fn start(p: &Value, route: Route, tz: chrono_tz::Tz) -> Option<(Loaded, Option<u64>)> {
    let symbol = p["symbol"].as_str()?.to_string();
    let interval = p["interval"].as_str().and_then(Interval::from_name)?;
    let demo = p["demo"].as_bool() == Some(true);
    let (tx, rx) = channel();
    let job = p.clone();
    std::thread::spawn(move || tx.send(run(&job, route, tz)));
    // An older copy shows while a slow source answers.
    if p["new"] == true && !demo {
        match rx.recv_timeout(HOLD) {
            Ok((l, events)) => return Some((l, events.map(events_later))),
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(old) = shelf::peek(&symbol, interval, route) {
                    let mut l = Loaded::new(&symbol, interval, route.extended);
                    (l.bars, l.next_earnings) = (Some(Ok(old)), known_earnings(&symbol));
                    return Some((l, Some(hold(&COMING, rx))));
                }
            }
        }
    }
    next(rx)
}

fn known_earnings(symbol: &str) -> Option<f64> {
    chartizer_data::financials_cached(symbol).and_then(|(f, _)| f.next_earnings)
}

/// The whole fetch: bars, compares and extras side by side; the events when they are back by then, else where they come.
fn run(p: &Value, route: Route, tz: chrono_tz::Tz) -> (Loaded, Option<Receiver<Loaded>>) {
    let symbol = p["symbol"].as_str().unwrap_or("").to_string();
    let interval = p["interval"].as_str().and_then(Interval::from_name).unwrap_or(Interval::D1);
    let (demo, new) = (p["demo"].as_bool() == Some(true), p["new"] == true);
    let compares: Vec<String> = p["compares"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    let get = |s: &str, iv: Interval| shelf::bars(s, iv, route, tz, FRESH);
    let blank = || Loaded::new(&symbol, interval, route.extended);
    let events = (p["events"].as_bool() == Some(true)).then(|| {
        let ((tx, rx), mut l) = (channel(), blank());
        std::thread::spawn(move || {
            let mut events = chartizer_data::events(&l.symbol);
            let known = chartizer_data::financials_cached(&l.symbol);
            l.again = !events.is_empty() && known.as_ref().is_none_or(|(_, age)| *age > 30.0 * 60.0);
            let (symbol, more) = (l.symbol.clone(), l.again);
            let mut give = |f: Option<&Financials>, mut l: Loaded| {
                if let Some(f) = f {
                    fill_reported(&mut events, f);
                }
                l.next_earnings = f.and_then(|f| f.next_earnings);
                l.events = Some(events.clone());
                tx.send(l)
            };
            let _ = give(known.as_ref().map(|k| &k.0), l);
            if more {
                let fresh = chartizer_data::financials(&symbol).ok().or(known.map(|k| k.0));
                let _ = give(fresh.as_ref(), Loaded::new(&symbol, interval, route.extended));
            }
        });
        rx
    });
    let mut l = blank();
    l.demo = demo;
    let live = new && !demo && chartizer_data::stream::ahead(&symbol);
    std::thread::scope(|s| {
        let c = s.spawn(|| fetch_compares(compares, interval, demo, &|s| get(s, interval).map_err(|e| e.to_string())));
        let x = s.spawn(|| {
            let r = ExtrasRequest::from_json(&p["extras"])?;
            Some(if demo { chartizer_data::extras::fetch(&r, true) } else {
                chartizer_data::extras::fetch_with(&r, &get, &|o| chartizer_data::extras::net_volume(&r.symbol, r.interval, o))
            })
        });
        l.bars = (p["bars"].as_bool() == Some(true)).then(|| {
            if demo { Ok(session::demo_bars(600, 42, interval)) } else { get(&symbol, interval).map_err(|e| e.to_string()) }
        });
        if let Some(b) = l.bars.as_ref().filter(|_| !demo) {
            chartizer_data::pace::note_load(&symbol, interval, b.as_ref().is_ok_and(|b| !b.is_empty()));
        }
        // The live price goes into the first paint when it comes soon after the bars.
        if live && matches!(l.bars, Some(Ok(_))) {
            let by = std::time::Instant::now() + QUOTE_WAIT;
            while chartizer_data::stream::quote(&symbol).is_none() && std::time::Instant::now() < by {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        l.compares = c.join().unwrap_or_default();
        l.extras = x.join().ok().flatten();
    });
    let Some(rx) = events else { return (l, None) };
    match rx.try_recv() {
        Ok(e) => {
            (l.events, l.next_earnings) = (e.events, e.next_earnings);
            (l, e.again.then_some(rx))
        }
        Err(_) => {
            l.next_earnings = known_earnings(&symbol);
            (l, Some(rx))
        }
    }
}

/// `{"cmd":"loadTake","ticket"}` → `{"stale"}` when the chart moved on meanwhile (nothing changed), else `{}` with
/// `"error": text | null` when it brought bars, and `"more"` when there is another part.
pub fn take(c: &mut Session, v: &Value) -> Value {
    let Some((l, more)) = v["ticket"].as_u64().and_then(|t| HELD.lock().ok()?.remove(&t)) else { return json!({"stale": true}) };
    let (symbol, interval) = if l.bars.is_some() { c.wanted() } else { (c.symbol.clone(), c.interval) };
    // (A symbol's events are the same on every timeframe.)
    let events_only = l.bars.is_none() && l.events.is_some();
    if symbol != l.symbol || (!events_only && (interval != l.interval || l.extended != c.prefs.extended_hours)) {
        return json!({"stale": true});
    }
    let mut out = json!({});
    if let Some(bars) = l.bars {
        let moved = !c.shows(&symbol, interval);
        let new_symbol = c.events_symbol != symbol;
        c.symbol = symbol;
        c.interval = interval;
        c.done_wanting();
        let error = failure(&c.symbol, &bars);
        c.load_error = error.clone();
        if error.is_none() {
            c.set_bars(bars.unwrap_or_default());
            c.forget_extras();
            if new_symbol && l.events.is_none() {
                c.chart.next_earnings = l.next_earnings;
            }
            if l.demo {
                c.demo_events();
            }
        } else if moved {
            // The last symbol's bars don't stay up under the new one's name.
            c.set_bars(vec![]);
        }
        out["error"] = json!(error);
    }
    if let Some(ev) = l.events {
        let s = c.symbol.clone();
        c.set_events(&s, ev, l.next_earnings);
    }
    take_compares(c, l.compares);
    if let Some(e) = l.extras {
        c.set_extras(e);
    }
    let took_bars = out.get("error").is_some_and(|e| e.is_null());
    if let Some(t) = more.or_else(|| added_meanwhile(c, !took_bars)) {
        out["more"] = json!(t);
    }
    out
}

/// The compares neither loaded nor failed.
fn waiting(c: &Session) -> Vec<String> {
    c.missing_compares().into_iter().filter(|s| !c.compare_errors.contains_key(s)).collect()
}

/// Compares added while the bars loaded: fetched as one more part.
fn added_meanwhile(c: &mut Session, skip: bool) -> Option<u64> {
    if skip || waiting(c).is_empty() {
        return None;
    }
    let (p, (tx, rx)) = (plan(c, &json!({"only": "compares"})), channel());
    let route = Route { extended: c.prefs.extended_hours, brokers: true };
    std::thread::spawn(move || tx.send(run(&p, route, chartizer_core::timezones::local_zone())));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn go(c: &mut Session, plan: &Value) -> Value {
        let t = fetch(&json!({"plan": plan}));
        take(c, &t)
    }

    #[test]
    fn a_chart_changes_in_one_step_and_only_for_the_last_pick() {
        let mut c = Session::new(false);
        let p = plan(&mut c, &json!({"symbol": "aapl", "interval": "D", "demo": true}));
        assert_eq!(go(&mut c, &p), json!({"error": null}));
        assert_eq!((c.symbol.as_str(), c.chart.bars.len()), ("AAPL", 600));
        assert!(!c.events.is_empty(), "demo bars bring their events");

        // MSFT picked, then a timeframe before it arrived: the timeframe is for MSFT, and AAPL shows until then.
        let first = plan(&mut c, &json!({"symbol": "MSFT", "demo": true}));
        assert_eq!(c.symbol, "AAPL");
        let second = plan(&mut c, &json!({"interval": "1h", "demo": true}));
        assert_eq!((second["symbol"].as_str(), second["interval"].as_str()), (Some("MSFT"), Some("1h")));
        assert_eq!(go(&mut c, &first), json!({"stale": true}), "the older answer changes nothing");
        assert_eq!((c.symbol.as_str(), c.interval), ("AAPL", Interval::D1));
        assert_eq!(go(&mut c, &second), json!({"error": null}));
        assert_eq!((c.symbol.as_str(), c.interval.name()), ("MSFT", "1h"));

        // A layout moved the chart while it loaded: the chart's own symbol counts, not the pick before it.
        let _ = plan(&mut c, &json!({"symbol": "NVDA", "demo": true}));
        c.symbol = "SPY".into();
        assert_eq!(plan(&mut c, &json!({"demo": true}))["symbol"], "SPY");
    }

    #[test]
    fn a_failed_load_leaves_no_other_symbols_bars() {
        let mut c = Session::new(false);
        let p = plan(&mut c, &json!({"symbol": "AAPL", "demo": true}));
        go(&mut c, &p);
        c.want("ZZZZ", c.interval);
        let mut held = Loaded::new("ZZZZ", c.interval, c.prefs.extended_hours);
        held.bars = Some(Err("offline".into()));
        HELD.lock().unwrap().insert(u64::MAX, (held, None));
        assert_eq!(take(&mut c, &json!({"ticket": u64::MAX}))["error"], "ZZZZ: offline");
        assert_eq!((c.symbol.as_str(), c.chart.bars.len()), ("ZZZZ", 0));
    }
}
