//! When a future trades, read off its own bars: Yahoo's trading periods for one are the calendar day, and every product
//! has hours of its own (the grains stop for breakfast, coffee trades from 4:15 AM to 1:30 PM in New York). A month of
//! its 15-minute bars says which quarter hours of the week it trades in; asked for once a week and kept in a file.

use crate::memo::Memo;
use crate::pace::Hours;
use crate::{cache, net, now, parse_yahoo_bars, DataError};
use chartizer_core::futures;
use chartizer_core::timezones::ny;
use chrono::{Datelike, Days, TimeZone, Timelike};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const FRESH: f64 = 7.0 * 86_400.0;
const RETRY: f64 = 300.0;

/// Quarter hours in a day and in a week.
const DAY: usize = 96;
const WEEK: usize = 7 * DAY;

/// The sessions of a week: from and to, in quarter hours from Monday's midnight in New York (a session over Sunday's
/// midnight ends past `WEEK`).
#[derive(Clone, Debug, PartialEq)]
pub struct Week(pub Vec<(usize, usize)>);

impl Week {
    /// The week that bars at `times` traded in. None for a product that trades too seldom to tell its breaks from its
    /// quiet hours.
    pub fn of(times: impl Iterator<Item = f64>) -> Option<Week> {
        let mut days: BTreeMap<chrono::NaiveDate, BTreeSet<usize>> = BTreeMap::new();
        for t in times.map(ny) {
            days.entry(t.date_naive()).or_default().insert((t.hour() * 4 + t.minute() / 15) as usize);
        }
        // A time of day counts when it traded on more than a stray day.
        let often = (days.len() / 10).max(2);
        let trades: Vec<bool> = (0..DAY).map(|q| days.values().filter(|d| d.contains(&q)).count() >= often).collect();
        let (mut runs, mut open, mut traded) = (vec![], 0, 0);
        for weekday in 0..7 {
            let its: Vec<&BTreeSet<usize>> = days.iter().filter(|(d, _)| d.weekday().num_days_from_monday() == weekday as u32).map(|d| d.1).collect();
            let seen = || its.iter().flat_map(|d| d.iter()).filter(|q| trades[**q]);
            let (Some(first), Some(last)) = (seen().min(), seen().max()) else { continue };
            for q in (*first..=*last).filter(|q| trades[*q]) {
                open += its.len();
                traded += its.iter().filter(|d| d.contains(&q)).count();
                let at = weekday * DAY + q;
                match runs.last_mut() {
                    // (Half an hour without a trade is no break.)
                    Some((_, end)) if at <= *end + 2 => *end = at + 1,
                    _ => runs.push((at, at + 1)),
                }
            }
        }
        if runs.is_empty() || traded * 2 < open {
            return None;
        }
        // Sunday evening's goes on into Monday.
        if runs.len() > 1 && runs[0].0 == 0 && runs[runs.len() - 1].1 == WEEK {
            let monday = runs.remove(0);
            runs.last_mut()?.1 += monday.1;
        }
        Some(Week(runs))
    }

    /// The sessions of last week, this one and the next, as times.
    pub fn around(&self, t: f64) -> Hours {
        let today = ny(t).date_naive();
        let monday = today - Days::new(today.weekday().num_days_from_monday() as u64 + 7);
        let at = |quarter: usize| {
            let clock = (monday + Days::new((quarter / DAY) as u64)).and_hms_opt((quarter % DAY / 4) as u32, (quarter % 4 * 15) as u32, 0)?;
            Some(chrono_tz::America::New_York.from_local_datetime(&clock).earliest()?.timestamp() as f64)
        };
        let periods: Vec<(f64, f64)> = (0..3).flat_map(|w| self.0.iter().map(move |(a, b)| (a + w * WEEK, b + w * WEEK))).filter_map(|(a, b)| Some((at(a)?, at(b)?))).collect();
        Hours { regular: periods.clone(), periods }
    }
}

static KEPT: Memo<&'static str, Option<Arc<Week>>> = Memo::new(128);

/// A root's week (blocks when it must be asked for): its front month's bars', or those of `symbol`, a contract of it,
/// where Yahoo has no front month. The last one known when there is no answer.
fn load(root: &'static str, symbol: &str) -> Option<Arc<Week>> {
    KEPT.get_if(root, |_, age| age < FRESH, || {
        let file = cache::file("markets", &format!("{root}-hours"));
        let old = cache::kept(&file, |v| serde_json::from_value(v["week"].clone()).ok().map(Week));
        let t = net::now();
        if let Some((week, at)) = old.as_ref().filter(|(_, at)| t - at < FRESH) {
            return Ok((Some(Arc::new(week.clone())), Some(*at)));
        }
        let week = |s: &str| {
            let r = crate::chart(s, "1mo", "15m", false).ok()?;
            Week::of(parse_yahoo_bars(&r).iter().map(|b| b.time))
        };
        match week(&format!("{root}1!")).or_else(|| week(symbol)) {
            Some(week) => {
                cache::keep(&file, t, json!({"week": week.0}));
                Ok((Some(Arc::new(week)), Some(t)))
            }
            None => Ok::<_, DataError>((old.map(|o| Arc::new(o.0)), Some(t - FRESH + RETRY))),
        }
    })
    .ok()?
}

/// The hours of the future `symbol` is around `t`, empty while they aren't known (asked for behind the caller); None for
/// anything else.
pub fn of(symbol: &str, t: f64) -> Option<Hours> {
    let root = futures::root_of(symbol, now())?;
    let kept = KEPT.peek(&root);
    if kept.as_ref().is_none_or(|k| k.1 >= FRESH) {
        let symbol = symbol.to_string();
        std::thread::spawn(move || load(root, &symbol));
    }
    Some(kept.and_then(|k| k.0).map(|w| w.around(t)).unwrap_or_default())
}

/// When the session of `future` that `t` belongs to opened: the one under way, or the last one (blocks when its hours
/// must be asked for).
pub fn session_open(future: &str, t: f64) -> Option<f64> {
    let week = load(futures::root_of(future, now())?, future)?;
    week.around(t).periods.iter().map(|p| p.0).filter(|a| *a <= t).max_by(f64::total_cmp)
}
