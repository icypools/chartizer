//! A date field: the date typed, stepped or picked in it and its quick dates (the start of this year and 1, 3, 5 and 10
//! years ago, at the start of the day), all on the device's clock.

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Timelike};
use serde_json::{json, Value};

/// A field's row: {"kind": "date","id","label","value": Unix seconds,"text","time": whether it takes a time of day,"clock":
/// that time as text,"clock12": whether it says AM / PM,"min"?,"max"}. `text` is ISO; an app whose system writes dates its
/// own way shows that with the `clock` instead.
pub fn row(id: &str, label: &str, value: f64, time: bool, min: Option<f64>, max: f64) -> Value {
    json!({"kind": "date", "id": id, "label": label, "value": value, "text": text(value as i64, time, &crate::timezones::local_zone()), "time": time,
        "clock": time.then(|| crate::timezones::time_of_day(value, false)), "clock12": crate::timezones::clock12(), "min": min, "max": max})
}

fn text<T: TimeZone>(t: i64, time: bool, tz: &T) -> String {
    let at = tz.timestamp_opt(t, 0).earliest().map(|d| d.naive_local()).unwrap_or_default();
    let day = at.format("%Y-%m-%d").to_string();
    if time { format!("{day} {}", at.format(crate::timezones::clock(crate::timezones::clock12()))) } else { day }
}

/// What a person did in the field `row`: typed "text" (a day alone keeps the time of day; "dayFirst": 3/4 is 3 April, as the
/// region writes it), picked "to" (seconds), or stepped it by "step" days (hours in a field with a time) from what is typed.
/// → {"value","text"} within the field's range, or null: it isn't a date.
pub fn change<T: TimeZone>(v: &Value, tz: &T) -> Value {
    let row = &v["row"];
    let (now, time) = (row["value"].as_f64().unwrap_or(0.0) as i64, row["time"] == true);
    let clock = |t: i64| tz.timestamp_opt(t, 0).earliest().map(|d| d.naive_local()).unwrap_or_default();
    let at = |d: NaiveDate, minutes: u32| {
        let start = crate::model::day_start(d, tz);
        d.and_hms_opt(minutes / 60, minutes % 60, 0).and_then(|t| tz.from_local_datetime(&t).earliest()).map_or(start, |t| t.timestamp())
    };
    let typed = v["text"].as_str().and_then(|t| parse(t, v["dayFirst"] == true)).map(|(d, m)| at(d, m.unwrap_or_else(|| clock(now).hour() * 60 + clock(now).minute())));
    let to = match (v["step"].as_i64(), v["to"].as_f64()) {
        (Some(n), _) => {
            let from = typed.unwrap_or(now);
            if time { from + n * 3600 } else { crate::model::day_start(clock(from).date() + chrono::Duration::days(n), tz) }
        }
        (_, Some(t)) => t as i64,
        _ => match typed {
            Some(t) => t,
            None => return Value::Null,
        },
    };
    let to = to.min(row["max"].as_f64().map_or(i64::MAX, |t| t as i64)).max(row["min"].as_f64().map_or(i64::MIN, |t| t as i64));
    let to = if time { to } else { crate::model::day_start(clock(to).date(), tz) };
    json!({"value": to, "text": text(to, time, tz)})
}

/// (short label, Unix seconds, menu title), as the Mac lists them.
pub fn presets<T: TimeZone>(now: &DateTime<T>) -> Vec<(&'static str, i64, &'static str)> {
    let tz = now.timezone();
    let day = now.date_naive();
    let start = |d: NaiveDate| crate::model::day_start(d, &tz);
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

/// A typed date (and time): ISO and the common written forms, as (date, minutes into the day where they are given).
/// `day_first`: 3/4/2026 is 3 April, as the device's region writes it. None when it isn't a date from 1900 to 2200.
pub fn parse(text: &str, day_first: bool) -> Option<(NaiveDate, Option<u32>)> {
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
            Some(at.hour() * 60 + at.minute())
        }
        None => None,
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
        let p = |s: &str| parse(s, false).map(|(d, m)| format!("{d} {}", m.unwrap_or(0)));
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
    fn a_fields_changes() {
        let tz = chrono_tz::America::New_York;
        // 2026-06-15 09:30 in New York.
        let row = |time: bool| json!({"value": 1_781_530_200, "time": time, "min": 0, "max": 1_790_000_000});
        let did = |time: bool, k: &str, x: Value| change(&json!({"row": row(time), k: x}), &tz)["text"].as_str().map(String::from);
        assert_eq!(did(true, "text", json!("Jan 15 2024")).as_deref(), Some("2024-01-15 09:30"));
        assert_eq!(did(true, "text", json!("1/15/2024 10:45")).as_deref(), Some("2024-01-15 10:45"));
        assert_eq!(did(false, "text", json!("2024-01-15")).as_deref(), Some("2024-01-15"));
        assert_eq!((did(false, "text", json!("soon")), did(false, "text", json!("2050-01-01")).as_deref()), (None, Some("2026-09-21")));
        assert_eq!((did(true, "step", json!(-1)).as_deref(), did(false, "step", json!(1)).as_deref()), (Some("2026-06-15 08:30"), Some("2026-06-16")));
        assert_eq!(did(false, "to", json!(-5)).as_deref(), Some("1969-12-31"));
        // A day whose clock changes at 2: the time typed, not so many hours after midnight.
        assert_eq!(did(true, "text", json!("2024-03-10")).as_deref(), Some("2024-03-10 09:30"));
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
