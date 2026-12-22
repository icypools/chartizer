//! A chart's load in three steps, so a shell never holds its chart's lock while the network answers: `loadPlan` (a chart
//! command, quick: what to fetch, without changing the chart), `loadFetch` (`cz_call`, slow, touches no chart) and
//! `loadTake` (a chart command, quick: symbol, timeframe, bars, compares and extras at once, so a chart never shows one
//! symbol's name over another's bars). `cz_chart_load` is the three in a row.

use chartizer_core::events::ChartEvent;
use chartizer_core::session::{self, Extras, ExtrasRequest, Session};
use chartizer_core::{symbols, Bar, Interval};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::thread::JoinHandle;

type Bars = Result<Vec<Bar>, String>;

/// What a fetch brought, until its chart takes it.
struct Loaded {
    symbol: String,
    interval: Interval,
    extended: bool,
    /// None: a plan for the compares or extras only.
    bars: Option<Bars>,
    compares: Vec<(String, Bars)>,
    extras: Option<Extras>,
    events: Option<JoinHandle<Vec<ChartEvent>>>,
}

static HELD: Mutex<BTreeMap<u64, Loaded>> = Mutex::new(BTreeMap::new());

/// `{"cmd":"loadPlan","symbol"?,"interval"?,"demo"?,"only"?}`: what to fetch for the chart, on `symbol` and `interval`
/// when given. Without them it is what the chart shows, or what a load still under way is about to show (a timeframe
/// picked while a new symbol loads is for the new symbol). `only`: "compares" or "extras", for the ones not loaded yet.
pub fn plan(c: &mut Session, v: &Value) -> Value {
    let demo = v["demo"].as_bool() == Some(true);
    let extended = c.prefs.extended_hours;
    let only = v["only"].as_str().unwrap_or("");
    let head = |symbol: &str, iv: Interval| json!({"symbol": symbol, "interval": iv.name(), "extended": extended, "demo": demo});
    if !only.is_empty() {
        let mut p = head(&c.symbol, c.interval);
        match only {
            "compares" => p["compares"] = json!(c.missing_compares()),
            _ => p["extras"] = c.extras_request().map(|r| r.to_json()).unwrap_or(Value::Null),
        }
        p["empty"] = json!(p["compares"].as_array().is_none_or(|a| a.is_empty()) && p["extras"].is_null());
        return p;
    }
    let (base, base_iv) = c.wanted();
    let symbol = Some(v["symbol"].as_str().unwrap_or("").trim().to_uppercase()).filter(|s| !s.is_empty()).unwrap_or(base);
    let interval = v["interval"].as_str().and_then(Interval::from_name).unwrap_or(base_iv);
    c.want(&symbol, interval);
    let mut p = head(&symbol, interval);
    p["bars"] = json!(true);
    p["events"] = json!(!demo && c.events_symbol != symbol);
    p["compares"] = json!(if interval == c.interval { c.missing_compares() } else { c.compare_symbols.clone() });
    // Finer bars for volume profiles and venue sums for net dollar volume, fresh with each load.
    p["extras"] = c.extras_request_for(&symbol, interval).map(|r| r.to_json()).unwrap_or(Value::Null);
    p
}

/// `{"fn":"loadFetch","plan"}` → `{"ticket"}`. Blocks.
pub fn fetch(v: &Value) -> Value {
    let p = &v["plan"];
    let (Some(symbol), Some(interval)) = (p["symbol"].as_str().map(String::from), p["interval"].as_str().and_then(Interval::from_name)) else { return Value::Null };
    let (demo, extended) = (p["demo"].as_bool() == Some(true), p["extended"].as_bool() == Some(true));
    let compares: Vec<String> = p["compares"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    // A new symbol's earnings and dividends load beside its bars and never hold them back.
    let events = (p["events"].as_bool() == Some(true)).then(|| {
        let s = symbol.clone();
        std::thread::spawn(move || chartizer_data::events(&s))
    });
    let (bars, compares, extras) = std::thread::scope(|s| {
        let c = s.spawn(|| fetch_compares(compares, interval, extended, demo));
        let x = s.spawn(|| ExtrasRequest::from_json(&p["extras"]).map(|r| chartizer_data::extras::fetch(&r, demo)));
        let bars = (p["bars"].as_bool() == Some(true)).then(|| {
            if demo { Ok(session::demo_bars(600, 42, interval)) } else { chartizer_data::bars(&symbol, interval, extended).map_err(|e| e.to_string()) }
        });
        (bars, c.join().unwrap_or_default(), x.join().ok().flatten())
    });
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let t = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut m) = HELD.lock() {
        m.insert(t, Loaded { symbol, interval, extended, bars, compares, extras, events });
        // (A chart that closed never takes its own.)
        while m.len() > 64 {
            m.pop_first();
        }
    }
    json!({"ticket": t})
}

/// `{"cmd":"loadTake","ticket"}` → `{"stale"}` when the chart moved on meanwhile (nothing changed), else
/// `{"error": text | null}`. `h`: the chart's handle, its events' key (`cz_chart_events_wait`).
pub fn take(h: usize, c: &mut Session, v: &Value) -> Value {
    let Some(l) = v["ticket"].as_u64().and_then(|t| HELD.lock().ok()?.remove(&t)) else { return json!({"stale": true}) };
    let same = |s: &str, iv: Interval| s == l.symbol && iv == l.interval;
    let (symbol, interval) = if l.bars.is_some() { c.wanted() } else { (c.symbol.clone(), c.interval) };
    if !same(&symbol, interval) || l.extended != c.prefs.extended_hours {
        return json!({"stale": true});
    }
    let mut error = None;
    if let Some(bars) = l.bars {
        let moved = !same(&c.symbol, c.interval);
        c.symbol = symbol;
        c.interval = interval;
        c.done_wanting();
        let name = symbols::display(&c.symbol);
        match bars {
            Ok(b) if !b.is_empty() => {
                c.set_bars(b);
                c.forget_extras();
            }
            r => {
                error = Some(match r {
                    Err(e) => format!("{name}: {e}"),
                    Ok(_) => chartizer_core::words::named("noDataFor", &name),
                });
                // The last symbol's bars don't stay up under the new one's name.
                if moved {
                    c.set_bars(vec![]);
                }
            }
        }
        if let Some(ev) = l.events {
            if ev.is_finished() {
                let s = c.symbol.clone();
                c.set_events(&s, ev.join().unwrap_or_default(), None);
            } else {
                crate::hold_events(h, c.symbol.clone(), ev);
            }
        }
    }
    take_compares(c, l.compares);
    if let Some(e) = l.extras {
        c.set_extras(e);
    }
    json!({"error": error})
}

/// Fetches compares side by side (generated bars for demos).
fn fetch_compares(symbols: Vec<String>, iv: Interval, extended: bool, demo: bool) -> Vec<(String, Bars)> {
    let get = |s: &str| chartizer_data::bars(s, iv, extended).map_err(|e| e.to_string());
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

/// The compares not loaded yet, fetched and set in one go (blocks).
pub fn load_compares(c: &mut Session, demo: bool) {
    let got = fetch_compares(c.missing_compares(), c.interval, c.prefs.extended_hours, demo);
    take_compares(c, got);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(c: &mut Session, plan: &Value) -> Value {
        let t = fetch(&json!({"plan": plan}));
        take(0, c, &t)
    }

    #[test]
    fn a_chart_changes_in_one_step_and_only_for_the_last_pick() {
        let mut c = Session::new(false);
        let p = plan(&mut c, &json!({"symbol": "aapl", "interval": "D", "demo": true}));
        assert_eq!(go(&mut c, &p), json!({"error": null}));
        assert_eq!((c.symbol.as_str(), c.chart.bars.len()), ("AAPL", 600));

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
        let held = Loaded { symbol: "ZZZZ".into(), interval: c.interval, extended: c.prefs.extended_hours, bars: Some(Err("offline".into())), compares: vec![], extras: None, events: None };
        HELD.lock().unwrap().insert(u64::MAX, held);
        assert_eq!(take(0, &mut c, &json!({"ticket": u64::MAX}))["error"], "ZZZZ: offline");
        assert_eq!((c.symbol.as_str(), c.chart.bars.len()), ("ZZZZ", 0));
    }
}
