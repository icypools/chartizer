//! Trading days a source leaves out of its daily bars, built from Yahoo's half hours: a day Yahoo itself sends empty
//! (every US stock's Dec 22 2026, the morning after), or one a broker's history lacks. Only days that were a session
//! by Yahoo's own list, only from trades of that day; the source's own bar shows as soon as it has one.

use crate::{chart, memo::Memo, net, num, parse_yahoo_bars, zone_of};
use chartizer_core::bars::{complete_days, date_of, missing_days};
use chartizer_core::ta::{max2, min2};
use chartizer_core::{lock, Bar};
use chrono_tz::Tz;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};

/// How many days back a missing one is looked for: what sixty sessions of half hours surely cover.
const BACK: i64 = 75;

/// A symbol's half hours, and what Yahoo says beside them.
pub struct Hours {
    bars: Vec<Bar>,
    tz: Tz,
    /// The days its exchange had a session.
    sessions: HashSet<i64>,
    /// The latest regular price with its day, and the close of the session before.
    last: Option<(i64, f64)>,
    previous: Option<f64>,
}

impl Hours {
    /// From a chart answer's result (60 days of 30-minute bars).
    pub fn read(r: &Value) -> Hours {
        let (meta, tz) = (&r["meta"], zone_of(&r["meta"]));
        let starts = meta["tradingPeriods"].as_array().into_iter().flatten().filter_map(|d| num(&d[0]["start"]));
        Hours {
            bars: parse_yahoo_bars(r),
            tz,
            sessions: starts.map(|t| date_of(t, tz)).collect(),
            last: num(&meta["regularMarketTime"]).zip(num(&meta["regularMarketPrice"])).map(|(t, p)| (date_of(t, tz), p)),
            previous: num(&meta["previousClose"]),
        }
    }
}

/// `days`, a broker's bars for a daily or longer chart, completed when they are daily ones.
pub(crate) fn completed_for(symbol: &str, days: Vec<Bar>) -> Vec<Bar> {
    if days.len() < 6 || days[days.len() - 1].time - days[days.len() - 6].time > 14.0 * 86_400.0 {
        return days;
    }
    completed(symbol, days, &Value::Null, chartizer_core::timezones::exchange_zone(symbol))
}

/// `days` with the sessions they lack. `meta`: what came with them, when they are Yahoo's.
pub(crate) fn completed(symbol: &str, days: Vec<Bar>, meta: &Value, tz: Tz) -> Vec<Bar> {
    static KEPT: Memo<String, Arc<Hours>> = Memo::new(64);
    let now = net::now();
    complete(days, meta, tz, now, crate::pace::in_regular(symbol, now), |latest| {
        // (Half hours asked for after the day ended have all of it.)
        let whole = |_: &Arc<Hours>, age: f64| age < if latest < date_of(now - age, tz) { 6.0 * 3600.0 } else { 60.0 };
        KEPT.get_if(symbol.to_string(), whole, || Ok((Arc::new(Hours::read(&chart(symbol, "60d", "30m", false)?)), Some(now)))).ok()
    })
}

/// `days` at `now` with the sessions they lack, from the half hours `ask` gets (given the latest day missing) when one
/// may be. `open`: the regular session is known to be under way.
pub fn complete(days: Vec<Bar>, meta: &Value, tz: Tz, now: f64, open: bool, ask: impl FnOnce(i64) -> Option<Arc<Hours>>) -> Vec<Bar> {
    /// Weekdays without a session, by exchange: a holiday is asked about once.
    static CLOSED: LazyLock<Mutex<HashSet<(String, i64)>>> = LazyLock::new(Default::default);
    let today = date_of(now, tz);
    // The day under way counts once its session began.
    let began = open || num(&meta["currentTradingPeriod"]["regular"]["start"]).is_some_and(|t| date_of(t, tz) == today && now > t + 60.0);
    let exchange = meta["exchangeName"].as_str().unwrap_or(tz.name()).to_string();
    let mut missing = missing_days(&days, tz, BACK, today + began as i64);
    missing.retain(|d| !lock(&CLOSED).contains(&(exchange.clone(), *d)));
    let Some(h) = missing.last().and_then(|d| ask(*d)).filter(|h| !h.sessions.is_empty()) else { return days };
    let (sessions, closed): (Vec<i64>, Vec<i64>) = missing.into_iter().partition(|d| h.sessions.contains(d));
    lock(&CLOSED).extend(closed.into_iter().map(|d| (exchange.clone(), d)));
    filled(&days, &sessions, &h)
}

/// `days` with the `missing` ones the half hours have, each closing at the exchange's official close where Yahoo says it.
fn filled(days: &[Bar], missing: &[i64], h: &Hours) -> Vec<Bar> {
    // The session before the latest one.
    let before = h.last.and_then(|(l, _)| h.sessions.iter().copied().filter(|d| *d < l).max());
    let close = |day: i64| h.last.filter(|l| l.0 == day).map(|l| l.1).or(h.previous.filter(|_| before == Some(day))).filter(|c| *c > 0.0);
    let had: HashSet<u64> = days.iter().map(|b| b.time.to_bits()).collect();
    complete_days(days, &h.bars, h.tz)
        .into_iter()
        .filter_map(|b| {
            if had.contains(&b.time.to_bits()) {
                return Some(b);
            }
            let day = missing.iter().find(|d| **d == date_of(b.time + 6.0 * 3600.0, h.tz))?;
            let c = close(*day).unwrap_or(b.close);
            Some(Bar { close: c, high: max2(b.high, c), low: min2(b.low, c), ..b })
        })
        .collect()
}
