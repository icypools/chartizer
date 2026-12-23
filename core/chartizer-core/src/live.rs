//! The live price on a chart's newest bar, between reloads: one rule for every platform (Store.livePatched on the
//! Mac and iPhone through `liveStep`, the core session on Linux, Windows and Android).
//!
//! A trade never goes into a bar that has ended. On sub-day timeframes a trade inside the newest bar's period moves
//! that bar; a later one starts a new bar at its own period's clock-aligned start (bars::period_start), so the chart
//! keeps tracking the newest price on every sub-day timeframe, after the close too (the extended-hours price, when
//! the chart shows extended hours). A trade older than the newest bar changes nothing. Daily and longer bars take
//! the regular price only and lock at the close (the extended-hours price is the dotted line, symbols::extended_price);
//! a regular trade on a later day starts that day's bar.
//!
//! The owner's cases (2026-12-16): the app opened after hours with yesterday's bars cached and the first quote drew a
//! giant wick on the last candle; the 1h and 4h charts stayed at the 4 PM close while the 5m one moved.

use crate::bars::period_start;
use crate::model::Interval;
use crate::symbols::LiveQuote;
use crate::ta::{max2, min2};
use crate::Bar;
use chrono_tz::Tz;

/// How long after a bar's end a regular-session print that can't start a bar of its own still belongs to it (the
/// closing auction's official price comes seconds to minutes after the bell).
pub const CLOSE_PRINT_SECS: f64 = 900.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Nothing to change.
    None,
    /// The newest bar, moved.
    Move(Bar),
    /// A new bar after the newest.
    Add(Bar),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// The chart shows extended hours: the quote's pre- / post-market price counts on sub-day timeframes.
    pub extended: bool,
    /// The regular price may start a new bar: its trade falls inside the regular session by the source's own trading
    /// periods, or the symbol has none (crypto, FX: always trading).
    pub regular_rolls: bool,
    /// A price without a trade time counts as traded now (a market that is open); else it only moves a bar still
    /// under way.
    pub untimed_is_now: bool,
}

/// The newest price of a quote for a sub-day chart, and when it traded: the extended-hours trade when the chart shows
/// extended hours and that trade is the later one (or the regular price has no time and the extended one has).
pub fn newest(q: &LiveQuote, extended: bool) -> (f64, Option<f64>, bool) {
    let ext = q.ext.filter(|e| extended && e.is_finite() && *e > 0.0);
    match (ext, q.ext_time.filter(|t| t.is_finite()), q.time) {
        (Some(e), Some(et), Some(t)) if et > t => (e, Some(et), true),
        (Some(e), Some(et), None) => (e, Some(et), true),
        _ => (q.price, q.time, false),
    }
}

/// The volume traded since the chart's last look (`seen`, None right after its bars loaded: they hold it until now).
pub fn volume_since(seen: Option<f64>, traded: f64) -> f64 {
    seen.map_or(0.0, |s| (traded - s).max(0.0))
}

/// What the quote does to the newest bar `last` of a chart at `interval` (bars on the clock of `tz`), at `now`.
/// `volume`: the trade's size, added to the bar (0 for a quote).
pub fn step(last: &Bar, interval: Interval, tz: Tz, q: &LiveQuote, now: f64, volume: f64, r: Rules) -> Step {
    let moved = |p: f64| {
        if p == last.close && p <= last.high && p >= last.low && volume == 0.0 {
            Step::None
        } else {
            Step::Move(Bar { high: max2(last.high, p), low: min2(last.low, p), close: p, volume: last.volume + volume, ..*last })
        }
    };
    let Some(mins) = interval.minutes() else {
        let p = q.price;
        if !(p.is_finite() && p > 0.0) {
            return Step::None;
        }
        // Daily: a regular trade on a later day than the newest bar's starts that day's bar (stamped as the feed
        // stamps its days: whole days after the newest). Longer bars, and prices without a time, move the newest.
        if interval == Interval::D1 {
            if let Some(t) = q.time.filter(|t| t.is_finite()) {
                let bar_day = crate::expr::bucket(last.time, interval, tz);
                // Around the clock (crypto, FX) the day turns at midnight; a futures day starts the evening before,
                // which `bucket`'s six hours cover.
                let day = if tz == Tz::UTC { (t / 86_400.0).floor() * 86_400.0 } else { crate::expr::bucket(t, interval, tz) };
                if day < bar_day {
                    return Step::None;
                }
                if day > bar_day {
                    if !r.regular_rolls {
                        return Step::None;
                    }
                    let days = ((day - bar_day) / 86_400.0).round().max(1.0);
                    return Step::Add(Bar { time: last.time + days * 86_400.0, open: p, high: p, low: p, close: p, volume });
                }
            }
        }
        return moved(p);
    };
    let (p, t, is_ext) = newest(q, r.extended);
    if !(p.is_finite() && p > 0.0) {
        return Step::None;
    }
    let secs = (mins * 60) as f64;
    let end = last.time + secs;
    let Some(t) = t.filter(|t| t.is_finite()).or(r.untimed_is_now.then_some(now)) else {
        // No trade time and no open market to assume: only a bar still under way moves.
        return if now >= last.time && now < end { moved(p) } else { Step::None };
    };
    if t < last.time {
        return Step::None;
    }
    if t < end {
        return moved(p);
    }
    if is_ext || r.regular_rolls {
        let start = period_start(t, mins, tz);
        if start > last.time {
            return Step::Add(Bar { time: start, open: p, high: p, low: p, close: p, volume });
        }
        return moved(p);
    }
    // A regular print after its session (the official close): the bar that just ended takes it; a later one waits
    // for the reload.
    if t < end + CLOSE_PRINT_SECS { moved(p) } else { Step::None }
}

/// `step` applied to a chart's bars. Returns whether they changed.
pub fn apply(bars: &mut Vec<Bar>, interval: Interval, tz: Tz, q: &LiveQuote, now: f64, volume: f64, r: Rules) -> bool {
    let Some(last) = bars.last().copied() else { return false };
    match step(&last, interval, tz, q, now, volume, r) {
        Step::None => false,
        Step::Move(b) => {
            *bars.last_mut().unwrap() = b;
            true
        }
        Step::Add(b) => {
            bars.push(b);
            true
        }
    }
}
