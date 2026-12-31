//! A chart's load: a plan is made on the chart (quick), fetched on a thread of its own that holds no lock, and taken by
//! the chart part by part, so a chart never shows one symbol's name over another's bars.
//!
//! Another symbol or timeframe is on the chart from its plan on: its name at once, over the bars kept of it or over none
//! ("loading…"), so what is up is never another chart's. The rest comes in parts, each as soon as it is known: a coin's
//! newest bars from its own exchange, the bars, the compares, what the studies need beside the bars, and a new symbol's
//! earnings and dividends, once as they are known and once more with what the company's financials add.

use crate::charts::with;
use chartizer_core::events::{fill_reported, ChartEvent};
use chartizer_core::financials::Financials;
use chartizer_core::lock;
use chartizer_core::session::{self, Extras, ExtrasRequest, Session};
use chartizer_core::{symbols, Bar, Interval};
use chartizer_data::router::{self, Route};
use chartizer_data::{net, pace, shelf};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

/// Bars this young (seconds) are shown again without asking.
const FRESH: f64 = 15.0;

type Bars = Result<Vec<Bar>, String>;

/// What to fetch for a chart, which shows `symbol` and `interval`.
#[derive(Clone)]
struct Plan {
    symbol: String,
    interval: Interval,
    extended: bool,
    /// Generated bars, which get generated events.
    demo: bool,
    bars: bool,
    /// Another symbol or timeframe than the chart had bars of.
    new: bool,
    events: bool,
    compares: Vec<String>,
    extras: Option<ExtrasRequest>,
}

impl Plan {
    /// Nothing yet of what the chart shows.
    fn new(c: &Session) -> Plan {
        let demo = crate::demo();
        Plan { symbol: c.symbol.clone(), interval: c.interval, extended: c.prefs.extended_hours, demo, bars: false, new: false, events: false, compares: vec![], extras: None }
    }

    /// All of it. Where its bars are another symbol's or timeframe's the chart is switched (`Session::switch_to`).
    fn whole(c: &mut Session) -> Plan {
        let mut p = Plan { bars: true, new: !c.shows(&c.symbol, c.interval), ..Plan::new(c) };
        if p.new {
            let kept = |s: &str| shelf::peek(s, p.interval, p.route()).filter(|_| !p.demo);
            c.switch_to(&p.symbol, p.interval, kept(&p.symbol).unwrap_or_default());
            for s in c.missing_compares() {
                if let Some(b) = kept(&s) {
                    c.set_compare_bars(&s, b);
                }
            }
        }
        (c.asked_at, c.asked_for, c.load_error) = (net::now(), c.asked_key(), None);
        p.events = !p.demo && c.events_symbol != p.symbol;
        p.compares = c.compare_symbols.clone();
        // Finer bars for volume profiles and venue sums for net dollar volume, fresh with each load.
        p.extras = c.extras_request();
        p
    }

    fn compares(c: &Session) -> Option<Plan> {
        // (Neither loaded nor failed.)
        let compares: Vec<String> = c.missing_compares().into_iter().filter(|s| !c.compare_errors.contains_key(s)).collect();
        (!compares.is_empty()).then(|| Plan { compares, ..Plan::new(c) })
    }

    fn route(&self) -> Route {
        Route { extended: self.extended, brokers: true }
    }

    fn part(&self) -> Part {
        Part { symbol: self.symbol.clone(), interval: self.interval, extended: self.extended, demo: self.demo, bars: None, compares: vec![], extras: None, events: None, next_earnings: None }
    }
}

/// What came of a plan so far.
struct Part {
    symbol: String,
    interval: Interval,
    extended: bool,
    demo: bool,
    /// None: this part has none.
    bars: Option<Bars>,
    compares: Vec<(String, Bars)>,
    extras: Option<Extras>,
    /// A new symbol's events, and its next earnings date as known.
    events: Option<Vec<ChartEvent>>,
    next_earnings: Option<f64>,
}

impl Part {
    /// With the part that came right after it.
    fn and(mut self, l: Part) -> Part {
        self.bars = l.bars.or(self.bars);
        if l.events.is_some() {
            (self.events, self.next_earnings) = (l.events, l.next_earnings);
        }
        self.compares.extend(l.compares);
        self.extras = l.extras.or(self.extras);
        self
    }
}

/// What a chart says instead of showing bars.
fn failure(symbol: &str, b: &Bars) -> Option<String> {
    let name = symbols::display(symbol);
    match b {
        Ok(b) if !b.is_empty() => None,
        Ok(_) => Some(chartizer_core::words::named("noDataFor", &name)),
        Err(e) if e.contains(&name) => Some(e.clone()),
        Err(e) => Some(format!("{name}: {e}")),
    }
}

/// Starts fetching a plan. Each part is there as it comes, with those that are already there.
fn fetch(p: Plan) -> impl Iterator<Item = Part> {
    let (tx, rx): (_, Receiver<Part>) = channel();
    std::thread::spawn(move || run(&p, tx));
    std::iter::from_fn(move || Some(rx.try_iter().fold(rx.recv().ok()?, Part::and)))
}

/// The whole fetch, each part sent as it comes: the bars, then the compares and the extras, asked for beside them; or a
/// symbol's events.
fn run(p: &Plan, tx: Sender<Part>) {
    let (symbol, interval, route) = (&p.symbol, p.interval, p.route());
    let tz = chartizer_core::timezones::local_zone();
    let get = |s: &str, iv: Interval| shelf::bars(s, iv, route, tz, FRESH);
    if p.new && !p.demo {
        chartizer_data::stream::ahead(symbol);
        if let Some((f, _)) = chartizer_data::financials_cached(symbol) {
            let _ = tx.send(Part { next_earnings: f.next_earnings, ..p.part() });
        }
    }
    if p.events {
        return send_events(p, &tx);
    }
    std::thread::scope(|s| {
        let c = s.spawn(|| fetch_compares(&p.compares, interval, p.demo, &|s| get(s, interval).map_err(|e| e.to_string())));
        let x = s.spawn(|| {
            let r = p.extras.as_ref()?;
            Some(chartizer_data::extras::fetch(r, p.demo, &get))
        });
        // (A part nobody waits for any more goes nowhere.)
        let send = |b: Bars| tx.send(Part { bars: Some(b), ..p.part() });
        if p.bars && p.demo {
            let _ = send(Ok(session::demo_of(symbol, interval)));
        } else if p.bars {
            let newest = (p.new && shelf::peek(symbol, interval, route).is_none()).then(|| router::newest_bars(symbol, interval)).flatten();
            if let Some(b) = newest {
                let _ = send(Ok(b));
            }
            let mut b = get(symbol, interval).map_err(|e| e.to_string());
            // (CI's captures of online charts need bars where the network gives none.)
            if b.as_ref().map_or(true, |b| b.is_empty()) && std::env::var_os("CHARTIZER_DEMO_FALLBACK").is_some() {
                b = Ok(session::demo_of(symbol, interval));
            }
            pace::note_load(symbol, interval, b.as_ref().is_ok_and(|b| !b.is_empty()));
            let _ = send(b);
        }
        let compares = c.join().unwrap_or_default();
        if !compares.is_empty() {
            let _ = tx.send(Part { compares, ..p.part() });
        }
        if let Some(e) = x.join().ok().flatten() {
            let _ = tx.send(Part { extras: Some(e), ..p.part() });
        }
    });
}

/// A symbol's earnings and dividends as they are known, then with its financials (the beat or miss, the next date).
fn send_events(p: &Plan, tx: &Sender<Part>) {
    let mut events = chartizer_data::events(&p.symbol).unwrap_or_default();
    let known = chartizer_data::financials_cached(&p.symbol);
    let more = !events.is_empty() && known.as_ref().is_none_or(|(_, age)| *age > 30.0 * 60.0);
    let mut give = |f: Option<&Financials>| {
        if let Some(f) = f {
            fill_reported(&mut events, f);
        }
        let _ = tx.send(Part { events: Some(events.clone()), next_earnings: f.and_then(|f| f.next_earnings), ..p.part() });
    };
    give(known.as_ref().map(|k| &k.0));
    if more {
        give(chartizer_data::financials(&p.symbol).ok().or(known.map(|k| k.0)).as_ref());
    }
}

/// Puts a part on the chart; false when the chart moved on meanwhile (nothing changed).
fn take(c: &mut Session, l: Part) -> bool {
    // (A symbol's events are the same on every timeframe.)
    let here = l.symbol == c.symbol && l.interval == c.interval && l.extended == c.prefs.extended_hours;
    if !here && (l.symbol != c.symbol || l.events.is_none()) {
        return false;
    }
    if let Some(bars) = l.bars.filter(|_| here) {
        (c.loading, c.load_error) = (false, failure(&c.symbol, &bars));
        if c.load_error.is_none() {
            c.set_bars(bars.unwrap_or_default());
            c.forget_extras();
            if l.demo {
                c.demo_events();
            }
        }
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
    true
}

/// Fetches compares side by side (generated bars for demos).
fn fetch_compares(symbols: &[String], iv: Interval, demo: bool, get: &(dyn Fn(&str) -> Bars + Sync)) -> Vec<(String, Bars)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = symbols
            .iter()
            .map(|s| (s, sc.spawn(move || if demo { Ok(session::demo_of(s, iv)) } else { get(s) })))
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
            Ok(_) => c.set_compare_error(&sym, chartizer_core::words::w("noData")),
            Err(e) => c.set_compare_error(&sym, &e),
        }
    }
}

/// How many loads run for a chart, and what its studies last asked for beside the bars.
static RUNNING: Mutex<BTreeMap<usize, (usize, Option<ExtrasRequest>)>> = Mutex::new(BTreeMap::new());

fn running<R>(id: usize, f: impl FnOnce(&mut (usize, Option<ExtrasRequest>)) -> R) -> R {
    f(lock(&RUNNING).entry(id).or_default())
}

pub(crate) fn forget(id: usize) {
    lock(&RUNNING).remove(&id);
}

/// Starts what chart `id` needs and hasn't asked for: the bars of another symbol, timeframe or choice of hours, a compare
/// added, what its studies need beside the bars. While a load runs only new bars start another; the rest is looked at
/// again when it ends (`after`: one ended, so the same request isn't made at once again).
pub(crate) fn see_to(id: usize, after: bool) {
    let plan = with(id, |c| {
        if c.symbol.trim().is_empty() {
            return None;
        }
        if c.asked_for != c.asked_key() {
            return Some(Plan::whole(c));
        }
        if c.loading || running(id, |r| r.0) > 0 {
            return None;
        }
        Plan::compares(c).or_else(|| {
            let extras = Some(c.extras_request()?);
            (!after || running(id, |r| r.1 != extras)).then(|| Plan { extras, ..Plan::new(c) })
        })
    });
    if let Some(p) = plan.flatten() {
        start(id, p);
    }
}

/// Loads chart `id` again: its bars have come due (`only_due`), or the person asks. Seconds until they are due next.
pub(crate) fn again(id: usize, only_due: bool) -> Option<f64> {
    let (plan, next) = with(id, |c| {
        let now = net::now();
        let due = |c: &Session| pace::bars_due(&c.symbol, c.interval, now - c.asked_at, now);
        // (Never asked for: its first load is still to come.)
        let other_hours = c.asked_at > 0.0 && c.asked_for != c.asked_key();
        let skip = only_due && (crate::demo() || c.loading || c.symbol.is_empty() || !other_hours && due(c) != Some(0.0));
        let plan = (!skip).then(|| Plan::whole(c));
        (plan, due(c).filter(|_| !c.loading))
    })?;
    if let Some(p) = plan {
        start(id, p);
    }
    next.filter(|_| !crate::demo())
}

/// Fetches a plan and puts each part on the chart; false when the chart is gone or moved on.
fn bring(id: usize, p: Plan) -> bool {
    fetch(p).all(|part| {
        let on = with(id, |c| take(c, part)) == Some(true);
        if on {
            crate::windows::loaded(id);
        }
        on
    })
}

fn start(id: usize, mut p: Plan) {
    running(id, |r| {
        r.0 += 1;
        r.1 = p.extras.clone().or(r.1.take());
    });
    if p.new {
        crate::windows::switched(id);
    }
    // The events on their own: their sources can be slow, and nothing else waits for them.
    if p.events {
        let events = Plan { bars: false, new: false, compares: vec![], extras: None, ..p.clone() };
        std::thread::spawn(move || bring(id, events));
        p.events = false;
    }
    std::thread::spawn(move || {
        let mut plan = Some(p);
        while let Some(p) = plan.take() {
            if !bring(id, p) {
                break;
            }
            // Compares added while the bars loaded.
            plan = with(id, |c| Plan::compares(c).filter(|_| !c.loading)).flatten();
        }
        if with(id, |_| ()).is_none() {
            return forget(id);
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

    /// A demo plan for the chart, which shows `symbol` at `interval` from now on.
    fn plan(c: &mut Session, symbol: &str, interval: Interval) -> Plan {
        (c.symbol, c.interval) = (symbol.into(), interval);
        Plan { demo: true, events: false, ..Plan::whole(c) }
    }

    /// Runs a planned load to its end; false when the chart had moved on.
    fn go(c: &mut Session, p: Plan) -> bool {
        fetch(p).all(|l| take(c, l))
    }

    #[test]
    fn a_pick_shows_at_once_and_only_the_last_one_loads() {
        let (day, hour) = (Interval::D1, Interval::H1);
        let mut c = Session::new(false);
        let p = plan(&mut c, "AAPL", day);
        assert!(go(&mut c, p));
        assert_eq!((c.symbol.as_str(), c.chart.bars.len(), c.loading, &c.load_error), ("AAPL", 600, false, &None));
        assert!(!c.events.is_empty(), "demo bars bring their events");

        // MSFT picked: its name at once, and nothing of AAPL's under it.
        let first = plan(&mut c, "MSFT", day);
        assert_eq!((c.symbol.as_str(), c.chart.bars.len(), c.loading), ("MSFT", 0, true));
        assert!(c.events.is_empty());
        // A timeframe before the bars arrived.
        let second = plan(&mut c, "MSFT", hour);
        assert!(!go(&mut c, first), "the older answer changes nothing");
        assert_eq!((c.chart.bars.len(), c.loading), (0, true));
        assert!(go(&mut c, second));
        assert_eq!((c.symbol.as_str(), c.interval, c.chart.bars.len(), c.loading), ("MSFT", hour, 600, false));

        // The same chart again (Reload) keeps its bars while it loads.
        let again = plan(&mut c, "MSFT", hour);
        assert_eq!((again.new, c.chart.bars.len(), c.loading), (false, 600, false));
    }

    /// Without a network a chart's bars end at the symbol's made-up price, on every timeframe.
    #[test]
    fn a_demo_chart_ends_at_its_quote() {
        chartizer_data::stream::demo_quotes(&["SPY".into()], "");
        let price = chartizer_data::stream::quote("SPY").map(|q| q.price);
        for iv in [Interval::M5, Interval::D1, Interval::W1] {
            assert_eq!(session::demo_of("SPY", iv).last().map(|b| b.close), price);
        }
    }

    #[test]
    fn a_failed_load_says_so_over_no_other_symbols_bars() {
        let mut c = Session::new(false);
        let p = plan(&mut c, "AAPL", Interval::D1);
        go(&mut c, p);
        c.switch_to("ZZZZ", c.interval, vec![]);
        let failed = Part { bars: Some(Err("offline".into())), ..Plan::new(&c).part() };
        assert!(take(&mut c, failed));
        assert_eq!((c.load_error.as_deref(), c.chart.bars.len(), c.loading), (Some("ZZZZ: offline"), 0, false));
    }
}
