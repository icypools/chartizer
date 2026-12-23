//! When to ask for a symbol's quote again (every platform: the Mac and iPhone's Store.refreshQuotes through `paceDue`,
//! the other shells' quote poller in stream.rs).
//!
//! As often as before (`FRONT` while the app is in front, `BACK` behind it) while the symbol's market is open, by the
//! source's own trading periods (Yahoo's `currentTradingPeriod` / `tradingPeriods`, noted with each quote): no table of
//! hours. Once the source's periods say the market is closed, and the last answer didn't move the price, the next ask is
//! at the next period's start, rechecked at least every `CLOSED_RECHECK` (the source's periods roll to the next day
//! some time after the close, and a later recheck picks the new ones up). A session counts as open for `CLOSE_GRACE`
//! past its end, for the closing prints that come after it. A price that moved at the last ask keeps the symbol at
//! the open cadence whatever the periods say (a broker quoting the overnight session). Symbols without periods (crypto,
//! FRED, CNBC, formulas of such) keep the open cadence.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Seconds between asks while the symbol's market is open: the app in front, and behind other apps.
pub const FRONT: f64 = 5.0;
pub const BACK: f64 = 30.0;
/// The app in front, a symbol a chart shows: from a connected broker (one request, well inside the brokers' limits:
/// E*TRADE's market calls allow several a second), and from the free feeds (a request per symbol, kept gentler).
pub const CHART_BROKER: f64 = 1.0;
pub const CHART_FREE: f64 = 2.0;
/// The app in front, a watchlist row a connected broker quotes (one batched request for up to 50 rows).
pub const ROW_BROKER: f64 = 3.0;

/// Seconds between asks for `symbol`: `chart`: a chart shows it; `brokered`: a connected broker gave its last quote.
pub fn cadence(active: bool, chart: bool, brokered: bool) -> f64 {
    match (active, chart, brokered) {
        (false, _, _) => BACK,
        (true, true, true) => CHART_BROKER,
        (true, true, false) => CHART_FREE,
        (true, false, true) => ROW_BROKER,
        (true, false, false) => FRONT,
    }
}
/// The longest wait while closed.
pub const CLOSED_RECHECK: f64 = 1800.0;
/// How long a session stays open past its end (closing prints, the official close).
pub const CLOSE_GRACE: f64 = 900.0;

/// A symbol's trading periods as its source gives them (start, end in seconds since 1970): the sessions in which its
/// price can move (the regular one, plus pre- and post-market for symbols that have them).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hours {
    pub periods: Vec<(f64, f64)>,
    /// The regular session(s) among them (a quote asked inside one needs no extended-hours bars).
    pub regular: Vec<(f64, f64)>,
}

impl Hours {
    /// Whether `t` falls in a period, or within `CLOSE_GRACE` after one ends.
    pub fn open_at(&self, t: f64) -> bool {
        self.periods.iter().any(|(a, b)| t >= *a && t < *b + CLOSE_GRACE)
    }
    /// The first period start after `t`.
    pub fn next_start(&self, t: f64) -> Option<f64> {
        self.periods.iter().map(|p| p.0).filter(|a| *a > t).fold(None, |m, a| Some(m.map_or(a, |m: f64| m.min(a))))
    }
    pub fn in_regular(&self, t: f64) -> bool {
        self.regular.iter().any(|(a, b)| t >= *a && t < *b)
    }
}

/// When to ask again after an ask at `last`: `every` later while open (or when the periods are unknown, or the price
/// moved at that ask), else at the next period's start, at most `CLOSED_RECHECK` later and never sooner than `every`.
pub fn next_ask(hours: Option<&Hours>, last: f64, moved: bool, every: f64) -> f64 {
    let open = last + every;
    let Some(h) = hours.filter(|h| !h.periods.is_empty()) else { return open };
    if moved || h.open_at(last) {
        return open;
    }
    let recheck = last + CLOSED_RECHECK;
    h.next_start(last).map_or(recheck, |s| s.min(recheck)).max(open)
}

#[derive(Default)]
struct Track {
    hours: Option<Hours>,
    /// When the symbol was last asked for.
    asked: Option<f64>,
    /// The last price seen, and whether the latest answer moved it.
    price: Option<f64>,
    moved: bool,
}

fn table() -> &'static Mutex<HashMap<String, Track>> {
    static T: OnceLock<Mutex<HashMap<String, Track>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The source's trading periods for a symbol (with its quote).
pub fn note_hours(symbol: &str, hours: Hours) {
    if let Ok(mut t) = table().lock() {
        t.entry(symbol.to_string()).or_default().hours = Some(hours);
    }
}

/// A price answered for a symbol (its newest, extended hours included).
pub fn note_price(symbol: &str, price: f64) {
    if !price.is_finite() {
        return;
    }
    if let Ok(mut t) = table().lock() {
        let e = t.entry(symbol.to_string()).or_default();
        e.moved = e.price.is_some_and(|p| p != price);
        e.price = Some(price);
    }
}

/// The noted periods of a symbol.
pub fn hours(symbol: &str) -> Option<Hours> {
    table().lock().ok().and_then(|t| t.get(symbol).and_then(|e| e.hours.clone()))
}

/// Whether a symbol's market is open now by its source's periods (unknown counts as open): the shells reload an
/// intraday chart's bars each minute only then.
pub fn is_open(symbol: &str, now: f64) -> bool {
    let leaves = leaves(symbol);
    let Ok(t) = table().lock() else { return true };
    leaves.iter().any(|s| t.get(s).and_then(|e| e.hours.as_ref()).is_none_or(|h| h.periods.is_empty() || h.open_at(now)))
}

/// A chart's loads that failed in a row: how many, when the last one did, and whether the next try was announced (`retries`).
struct Failed {
    count: u32,
    at: f64,
    told: bool,
}

/// By symbol and timeframe.
type Failures = HashMap<(String, chartizer_core::Interval), Failed>;

fn failures() -> &'static Mutex<Failures> {
    static F: OnceLock<Mutex<Failures>> = OnceLock::new();
    F.get_or_init(Default::default)
}

/// Whether a chart's load brought bars.
pub fn note_load(symbol: &str, interval: chartizer_core::Interval, came: bool) {
    if let Ok(mut f) = failures().lock() {
        let k = (symbol.to_string(), interval);
        if came {
            f.remove(&k);
        } else {
            let e = f.entry(k).or_insert(Failed { count: 0, at: 0.0, told: false });
            (e.count, e.at, e.told) = (e.count + 1, crate::net::now(), false);
        }
    }
    if !came {
        crate::stream::replan();
    }
}

/// The charts among `shown` whose failed load is due again, each named once per failure, and when the next one is.
pub fn retries(shown: &[String], now: f64) -> (Vec<String>, f64) {
    let (mut due, mut next) = (vec![], f64::INFINITY);
    let Ok(mut f) = failures().lock() else { return (due, next) };
    for ((symbol, _), e) in f.iter_mut().filter(|((s, _), e)| !e.told && shown.contains(s)) {
        let at = e.at + retry_wait(e.count);
        if at <= now {
            e.told = true;
            due.push(symbol.clone());
        } else {
            next = next.min(at);
        }
    }
    (due, next)
}

/// Seconds from the `n`th failure in a row to the next try: 10, 20, 40 … to 5 minutes.
fn retry_wait(n: u32) -> f64 {
    (10.0 * 2f64.powi(n.min(6) as i32 - 1)).min(300.0)
}

/// Seconds from a failed load to the next try; None when the last one worked.
fn retry_after(symbol: &str, interval: chartizer_core::Interval) -> Option<f64> {
    failures().lock().ok()?.get(&(symbol.to_string(), interval)).map(|e| retry_wait(e.count))
}

/// Seconds until a chart's bars are loaded again, `age` seconds after its last load: an intraday one's after a minute,
/// so new candles, volumes and corrections come in, and any after a failed load (`retry_after`); 0 when due. None: a
/// daily or longer chart, or a closed market.
pub fn bars_due(symbol: &str, interval: chartizer_core::Interval, age: f64, now: f64) -> Option<f64> {
    let every = retry_after(symbol, interval).or((interval.is_intraday() && is_open(symbol, now)).then_some(60.0))?;
    Some((every - age).max(0.0))
}

/// An app that sleeps between its charts' refreshes: whether to load `chart`'s bars (symbol, timeframe, seconds since
/// the last load) again now, and how long to sleep then. `others`: more charts are shown, looked at each minute.
/// `showing`: any chart can be seen; a change of what is shown wakes the app itself.
pub fn next_pass(chart: Option<(&str, chartizer_core::Interval, f64)>, others: bool, showing: bool, now: f64) -> (bool, f64) {
    if !showing {
        return (false, 3600.0);
    }
    let wait = chart.and_then(|(s, i, age)| bars_due(s, i, age, now));
    let due = wait == Some(0.0);
    // Half a second past the minute, so the source has the new bar.
    let again = chart.and_then(|(s, i, _)| retry_after(s, i)).unwrap_or(60.0);
    let next = wait.map_or(3600.0, |w| if due { again } else { w + 0.5 });
    (due, if others { next.min(60.0) } else { next })
}

/// Whether bars loaded `age` seconds ago can't have changed since, so a chart shows them again without asking: every
/// ticker's market was closed from then to `now` by its source's periods. For `CLOSED_RECHECK` at most, as those periods
/// themselves roll to the next day; unknown periods: never.
pub fn bars_final(symbol: &str, age: f64, now: f64) -> bool {
    let Ok(t) = table().lock() else { return false };
    let from = now - age;
    age < CLOSED_RECHECK
        && leaves(symbol).iter().all(|s| {
            t.get(s).and_then(|e| e.hours.as_ref()).is_some_and(|h| !h.periods.is_empty() && h.periods.iter().all(|(a, b)| *a > now || *b + CLOSE_GRACE <= from))
        })
}

/// Whether `now` is inside the symbol's regular session by its noted periods (false when unknown).
pub fn in_regular(symbol: &str, now: f64) -> bool {
    table().lock().ok().and_then(|t| t.get(symbol).and_then(|e| e.hours.as_ref().map(|h| h.in_regular(now)))).unwrap_or(false)
}

/// How a live quote may move `symbol`'s chart (chartizer_core::live): the regular price starts new bars only inside
/// the regular session by the source's own periods (always for a symbol without periods: crypto, FX and the like);
/// a price without a trade time counts as traded now while the market is open. `price_time`: when the regular price
/// traded. `extended`: the chart shows extended hours.
pub fn live_rules(symbol: &str, price_time: Option<f64>, extended: bool, now: f64) -> chartizer_core::live::Rules {
    // A formula follows its tickers: any of them trading lets it move.
    let leaves = leaves(symbol);
    let known: Vec<Hours> = leaves.iter().filter_map(|s| hours(s).filter(|h| !h.periods.is_empty())).collect();
    let all_known = known.len() == leaves.len();
    let at = price_time.unwrap_or(now);
    chartizer_core::live::Rules {
        extended,
        regular_rolls: !all_known || known.iter().any(|h| if h.regular.is_empty() { h.open_at(at) } else { h.in_regular(at) }),
        untimed_is_now: !all_known || known.iter().any(|h| h.periods.iter().any(|(a, b)| now >= *a && now < *b)),
    }
}

/// The plain symbols a symbol's quote comes from: a formula's tickers, else itself.
fn leaves(symbol: &str) -> Vec<String> {
    match chartizer_core::expr::Expr::parse(symbol) {
        Some(e) => {
            let s = e.symbols();
            if s.is_empty() { vec![symbol.to_string()] } else { s }
        }
        None => vec![symbol.to_string()],
    }
}

/// When each symbol is due: the earliest of its leaves (a formula moves when any of its tickers does).
fn due_at(t: &HashMap<String, Track>, symbol: &str, every: f64) -> f64 {
    leaves(symbol)
        .iter()
        .map(|s| match t.get(s) {
            Some(Track { asked: Some(a), hours, moved, .. }) => next_ask(hours.as_ref(), *a, *moved, every),
            _ => f64::NEG_INFINITY,
        })
        .fold(f64::INFINITY, f64::min)
}

/// The symbols due an ask at `now` (marked as asked), and when the next of the rest is due (seconds since 1970;
/// infinity for none). `active`: the app is in front (`FRONT`), else `BACK`.
pub fn due(symbols: &[String], active: bool, now: f64) -> (Vec<String>, f64) {
    due_with(symbols, &[], active, now, &|_| false)
}

/// `due` with the symbols charts show (`charts`: asked more often, `cadence`) and which symbols a connected broker
/// quotes (`brokered`).
pub fn due_with(symbols: &[String], charts: &[String], active: bool, now: f64, brokered: &dyn Fn(&str) -> bool) -> (Vec<String>, f64) {
    let every = |s: &String| cadence(active, charts.contains(s), brokered(s));
    let Ok(mut t) = table().lock() else { return (symbols.to_vec(), now + FRONT) };
    let mut out = vec![];
    let mut next = f64::INFINITY;
    for s in symbols {
        let at = due_at(&t, s, every(s));
        if at <= now + 0.1 {
            out.push(s.clone());
        } else {
            next = next.min(at);
        }
    }
    for l in out.iter().flat_map(|s| leaves(s)) {
        t.entry(l).or_default().asked = Some(now);
    }
    // The ones just asked come round again too.
    for s in &out {
        next = next.min(due_at(&t, s, every(s)));
    }
    (out, next)
}

/// `symbol`'s quote is being asked for outside the poller's turns.
pub fn note_asked(symbol: &str, now: f64) {
    if let Ok(mut t) = table().lock() {
        for l in leaves(symbol) {
            t.entry(l).or_default().asked = Some(now);
        }
    }
}

/// Forgets every symbol's asks (tests; a broker change that should ask everything again).
pub fn reset_asks() {
    if let Ok(mut t) = table().lock() {
        for e in t.values_mut() {
            e.asked = None;
        }
    }
}

/// Yahoo's trading periods in a chart answer's meta: `currentTradingPeriod` and `tradingPeriods` (per day). The
/// regular periods always; pre- and post-market too with `ext` (a symbol with an extended session that Yahoo says has
/// pre/post-market data).
pub fn yahoo_hours(meta: &serde_json::Map<String, serde_json::Value>, ext: bool) -> Hours {
    use crate::net::swift_num;
    let ext = ext && meta.get("hasPrePostMarketData").and_then(serde_json::Value::as_bool) != Some(false);
    let mut h = Hours::default();
    let add = |k: &str, p: &serde_json::Value, h: &mut Hours| {
        if let (Some(a), Some(b)) = (swift_num(&p["start"]), swift_num(&p["end"])) {
            if b > a && !h.periods.contains(&(a, b)) {
                h.periods.push((a, b));
                if k == "regular" {
                    h.regular.push((a, b));
                }
            }
        }
    };
    for k in ["pre", "regular", "post"] {
        if k != "regular" && !ext {
            continue;
        }
        if let Some(p) = meta.get("currentTradingPeriod").map(|c| &c[k]) {
            add(k, p, &mut h);
        }
        if let Some(days) = meta.get("tradingPeriods").and_then(|t| t.get(k)).and_then(serde_json::Value::as_array) {
            for p in days.iter().flat_map(|d| d.as_array().cloned().unwrap_or_else(|| vec![d.clone()])) {
                add(k, &p, &mut h);
            }
        }
    }
    // A daily answer's `tradingPeriods` is a list of the regular sessions alone.
    if let Some(days) = meta.get("tradingPeriods").and_then(serde_json::Value::as_array) {
        for p in days.iter().flat_map(|d| d.as_array().cloned().unwrap_or_else(|| vec![d.clone()])) {
            add("regular", &p, &mut h);
        }
    }
    h
}
