//! Calendar periods on the clock of `tz` (timezones.rs `day_zone`: the symbol's own days): days start at its midnight, weeks
//! on Monday, quarters in January, April, July and October.

use crate::model::{day_start, Interval};
use chrono::{Datelike, NaiveDate};
use chrono_tz::Tz;

/// Start of the period of `p` holding time `t` (seconds since 1970).
pub fn period_start(t: f64, p: Interval, tz: Tz) -> f64 {
    let midnight = |d: NaiveDate| day_start(d, &tz) as f64;
    let date = crate::timezones::at(t, tz).date_naive();
    let day = midnight(date);
    if let Some(m) = p.minutes() {
        return crate::bars::period_start(t, m, tz);
    }
    if p.days().is_some() {
        return day;
    }
    if let Some(w) = p.weeks() {
        let monday = date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64);
        let s = midnight(monday);
        if w == 1 {
            return s;
        }
        let wk = (s / (7.0 * 86400.0)) as i64;
        return if wk % w == 0 { s } else { s - 7.0 * 86400.0 };
    }
    let m = p.months().unwrap_or(1);
    let month = (date.month() - 1) / m * m + 1;
    midnight(NaiveDate::from_ymd_opt(date.year(), month, 1).unwrap())
}
