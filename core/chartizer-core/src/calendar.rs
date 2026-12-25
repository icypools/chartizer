//! Calendar periods on the clock of `tz` (timezones.rs `day_zone`: the symbol's own days): days start at its midnight, weeks
//! on Monday, quarters in January, April, July and October.

use crate::model::{day_start, Interval};
use chrono::{Datelike, NaiveDate};
use chrono_tz::Tz;

/// Start of the period of `p` holding time `t` (seconds since 1970). Several weeks count from 1970's first; several
/// days start a period each.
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
        let week = (monday - NaiveDate::default()).num_days() / 7;
        return midnight(monday - chrono::Duration::weeks(week % w));
    }
    let m = p.months().unwrap_or(1);
    let month = (date.month() - 1) / m * m + 1;
    midnight(NaiveDate::from_ymd_opt(date.year(), month, 1).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_of_several_weeks_are_as_long_as_they_say() {
        for w in 1..6 {
            let p = Interval::from_name(&format!("{w}W")).unwrap_or(Interval::W1);
            let mut starts: Vec<f64> = (0..400).map(|d| period_start(1_760_000_000.0 + d as f64 * 86_400.0, p, chrono_tz::UTC)).collect();
            starts.dedup();
            assert!(starts.windows(2).all(|s| s[1] - s[0] == w as f64 * 7.0 * 86_400.0), "{w}W");
        }
    }
}
