//! The date fields' quick dates (DateField.presetList): the start of this year and 1, 3, 5 and 10 years ago (at the
//! start of the day), in the zone of `now` (the device's).

use chrono::{DateTime, Datelike, NaiveDate, TimeZone};

/// (short label, Unix seconds, menu title), as the Mac lists them.
pub fn presets<T: TimeZone>(now: &DateTime<T>) -> Vec<(&'static str, i64, &'static str)> {
    let tz = now.timezone();
    let day = now.date_naive();
    let start = |d: NaiveDate| d.and_hms_opt(0, 0, 0).and_then(|t| tz.from_local_datetime(&t).earliest()).map(|t| t.timestamp()).unwrap_or(now.timestamp());
    // A year back on the same day (29 February: the 28th).
    let ago = |y: i32| NaiveDate::from_ymd_opt(day.year() - y, day.month(), day.day()).or_else(|| NaiveDate::from_ymd_opt(day.year() - y, day.month(), day.day() - 1)).unwrap_or(day);
    let ytd = NaiveDate::from_ymd_opt(day.year(), 1, 1).unwrap_or(day);
    vec![
        ("YTD", start(ytd), "Start of this year"),
        ("1Y", start(ago(1)), "1 year ago"),
        ("3Y", start(ago(3)), "3 years ago"),
        ("5Y", start(ago(5)), "5 years ago"),
        ("10Y", start(ago(10)), "10 years ago"),
    ]
}

/// A typed date (and time): ISO and the common written forms, as (date, minutes into the day). `day_first`: 3/4/2026
/// is 3 April, as the device's region writes it. None when it isn't a date from 1900 to 2200.
pub fn parse(text: &str, day_first: bool) -> Option<(NaiveDate, u32)> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ").replace(", ", " ").replace(',', " ");
    // "2024-01-15T09:30", "… 09:30", "… 9:30 AM".
    let iso = text.split_once('T').filter(|(d, _)| d.ends_with(|c: char| c.is_ascii_digit()));
    let (day, time) = match iso {
        Some((d, t)) => (d.to_string(), Some(t.to_string())),
        None => match text.find(':') {
            Some(at) => {
                let cut = text[..at].rfind(' ')?;
                (text[..cut].to_string(), Some(text[cut + 1..].to_string()))
            }
            None => (text.clone(), None),
        },
    };
    let day = day.trim_end_matches(" at").to_string();
    let minutes = match time {
        Some(t) => {
            let t = t.trim().to_uppercase();
            let at = ["%H:%M", "%H:%M:%S", "%I:%M %p", "%I:%M%p"].iter().find_map(|f| chrono::NaiveTime::parse_from_str(&t, f).ok())?;
            chrono::Timelike::hour(&at) * 60 + chrono::Timelike::minute(&at)
        }
        None => 0,
    };
    let slashes: [&str; 2] = if day_first { ["%d/%m/%Y", "%d/%m/%y"] } else { ["%m/%d/%Y", "%m/%d/%y"] };
    let forms = ["%Y-%m-%d", "%Y/%m/%d", "%Y%m%d"].into_iter().chain(slashes).chain(["%d.%m.%Y", "%d.%m.%y", "%B %d %Y", "%B %d %y", "%d %B %Y", "%d %B %y"]);
    let ok = |d: &NaiveDate| (1900..=2200).contains(&d.year());
    // "Mar 2024" and "2024": the first day (before "%d %y" could read the year as 20 and 24).
    NaiveDate::parse_from_str(&format!("1 {day}"), "%d %B %Y")
        .ok()
        .filter(ok)
        .or_else(|| forms.into_iter().find_map(|f| NaiveDate::parse_from_str(&day, f).ok().filter(ok)))
        .or_else(|| (day.len() == 4).then(|| day.parse().ok()).flatten().and_then(|y| NaiveDate::from_ymd_opt(y, 1, 1)).filter(ok))
        .map(|d| (d, minutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_dates() {
        let p = |s: &str| parse(s, false).map(|(d, m)| format!("{d} {m}"));
        for s in ["2024-01-15", "2024/01/15", "20240115", "1/15/2024", "1/15/24", "15.1.2024", "15.01.24", "Jan 15 2024", "Jan 15, 2024", "January 15, 2024", "15 Jan 2024", "15 January 2024", " Jan  15 24 "] {
            assert_eq!(p(s).as_deref(), Some("2024-01-15 0"), "{s}");
        }
        for s in ["2024-01-15 09:30", "2024-01-15T09:30", "1/15/2024 9:30 AM", "Jan 15, 2024 at 9:30 AM", "Jan 15, 2024, 9:30am"] {
            assert_eq!(p(s).as_deref(), Some("2024-01-15 570"), "{s}");
        }
        assert_eq!(parse("3/4/2026", true).unwrap().0.to_string(), "2026-04-03");
        assert_eq!(p("Mar 2024").as_deref(), Some("2024-03-01 0"));
        assert_eq!(p("2024").as_deref(), Some("2024-01-01 0"));
        for s in ["", "hello", "13/45/2024", "2024-13-01", "12:30", "0024-01-01"] {
            assert_eq!(p(s), None, "{s}");
        }
    }

    #[test]
    fn quick_dates() {
        let tz = chrono_tz::America::New_York;
        let now = tz.with_ymd_and_hms(2028, 2, 29, 15, 30, 0).unwrap();
        let p = presets(&now);
        let day = |s: i64| chrono::DateTime::from_timestamp(s, 0).unwrap().with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string();
        assert_eq!(p.iter().map(|x| x.0).collect::<Vec<_>>(), ["YTD", "1Y", "3Y", "5Y", "10Y"]);
        assert_eq!(day(p[0].1), "2028-01-01 00:00");
        assert_eq!(day(p[1].1), "2027-02-28 00:00");
        assert_eq!(day(p[4].1), "2018-02-28 00:00");
        assert_eq!(p[2].2, "3 years ago");
    }
}
