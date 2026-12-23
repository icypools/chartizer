//! Calendar periods: days start at midnight New York time (00:00 UTC for 24-hour
//! markets), weeks on Monday, quarters in January, April, July and October.

use crate::model::Interval;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::America::New_York;

/// Seconds since 1970 of local midnight on `date` in the zone.
fn midnight(date: NaiveDate, utc: bool) -> f64 {
    let naive = date.and_hms_opt(0, 0, 0).unwrap();
    let ts = if utc {
        Utc.from_utc_datetime(&naive).timestamp()
    } else {
        // Midnight is never skipped or repeated in New York (clocks change at 2:00).
        New_York.from_local_datetime(&naive).earliest().unwrap().timestamp()
    };
    ts as f64
}

fn local_date(t: f64, utc: bool) -> NaiveDate {
    let secs = t.floor() as i64;
    let nanos = ((t - t.floor()) * 1e9) as u32;
    let d = Utc.timestamp_opt(secs, nanos).unwrap();
    if utc { d.date_naive() } else { d.with_timezone(&New_York).date_naive() }
}

/// Start of the period of `p` holding time `t` (seconds since 1970).
pub fn period_start(t: f64, p: Interval, utc: bool) -> f64 {
    let date = local_date(t, utc);
    let day = midnight(date, utc);
    if let Some(m) = p.minutes() {
        let mins = ((t - day) / 60.0) as i64;
        return day + ((mins / m * m) * 60) as f64;
    }
    if p.days().is_some() {
        return day;
    }
    if let Some(w) = p.weeks() {
        let monday = date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64);
        let s = midnight(monday, utc);
        if w == 1 {
            return s;
        }
        let wk = (s / (7.0 * 86400.0)) as i64;
        return if wk % w == 0 { s } else { s - 7.0 * 86400.0 };
    }
    let m = p.months().unwrap_or(1);
    let month = (date.month() - 1) / m * m + 1;
    midnight(NaiveDate::from_ymd_opt(date.year(), month, 1).unwrap(), utc)
}
