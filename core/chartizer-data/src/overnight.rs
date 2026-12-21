//! US stocks' overnight session (8 PM–4 AM New York time, Sunday to Thursday nights; symbols::us_overnight_periods).
//!
//! Yahoo's chart answers stop at 8 PM: the overnight price is only its `meta.fulldayPrice` (the price the website
//! shows as "Overnight"), without a trade time and without bars. So during the session the quote's extended-hours
//! price is that one, labelled "night", traded when the app first saw it at that level (`seen`); and the intraday
//! charts get overnight candles built from those prices from the moment the app sees them (`bars`), whatever source
//! the chart's history came from (router::stocks_bars), at the chart's timeframe, aligned to each period's clock
//! start. No history before that exists anywhere free.

use chartizer_core::Bar;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// How long the prices seen are kept (a night and the day after it).
const KEEP: f64 = 36.0 * 3600.0;

fn table() -> &'static Mutex<HashMap<String, Vec<(f64, f64)>>> {
    static T: OnceLock<Mutex<HashMap<String, Vec<(f64, f64)>>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The overnight price `price` of `symbol` seen at `now`: when it was first seen at that price (the time it is taken
/// to have traded). A new price is kept as a tick for the overnight candles.
pub fn seen(symbol: &str, price: f64, now: f64) -> f64 {
    let Ok(mut t) = table().lock() else { return now };
    let ticks = t.entry(symbol.trim().to_uppercase()).or_default();
    match ticks.last() {
        Some(&(at, p)) if p == price => at,
        _ => {
            ticks.retain(|(at, _)| now - at < KEEP);
            ticks.push((now, price));
            now
        }
    }
}

/// The overnight candles of `symbol` from the prices seen after `after` (the end of the chart's newest bar), `mins`
/// minutes per bar, each at its period's clock start in New York time (bars::period_start, as the chart's own bars).
/// A bar opens at its first price: no wick back to the close before it.
pub fn bars(symbol: &str, mins: i64, after: f64) -> Vec<Bar> {
    let ticks = table().lock().ok().and_then(|t| t.get(&symbol.trim().to_uppercase()).cloned()).unwrap_or_default();
    candles(&ticks, mins, after)
}

/// `bars` on the ticks given (time, price), oldest first.
pub fn candles(ticks: &[(f64, f64)], mins: i64, after: f64) -> Vec<Bar> {
    let mut out: Vec<Bar> = vec![];
    if mins <= 0 {
        return out;
    }
    for &(t, p) in ticks.iter().filter(|(t, p)| *t >= after && p.is_finite() && *p > 0.0) {
        let start = chartizer_core::bars::period_start(t, mins, chrono_tz::America::New_York);
        match out.last_mut() {
            Some(b) if b.time == start => {
                b.high = b.high.max(p);
                b.low = b.low.min(p);
                b.close = p;
            }
            _ => out.push(Bar { time: start, open: p, high: p, low: p, close: p, volume: 0.0 }),
        }
    }
    out
}

/// Forgets every price seen (tests).
pub fn reset() {
    if let Ok(mut t) = table().lock() {
        t.clear();
    }
}
