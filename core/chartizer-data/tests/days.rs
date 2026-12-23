//! Every trading day has its bar: the days a source leaves out of its daily bars, built from its own finer ones. The
//! answers are the ones of Wednesday, December 23 2026, 10:58 New York time (fixtures/days): Yahoo sent every US
//! stock's Tuesday empty and Toyota's Wednesday without a close, and CNBC's daily yields stopped at Tuesday.

mod common;
use chartizer_core::bars::{complete_days, day_turn, resample, weekends_folded};
use chartizer_core::{timezones::at, Bar, Interval};
use chartizer_data::days::{complete, Hours};
use chartizer_data::{cnbc, parse_yahoo_bars};
use chrono_tz::{America::New_York as NY, Asia::Tokyo, Tz};
use common::json;
use serde_json::Value;
use std::sync::Arc;

const NOW: f64 = 1_798_041_893.0;

fn yahoo(name: &str) -> Value {
    json("days", name)["chart"]["result"][0].clone()
}

fn dates(b: &[Bar], tz: Tz) -> Vec<String> {
    b.iter().map(|b| at(b.time, tz).format("%a %d %H:%M").to_string()).collect()
}

fn completed(name: &str, tz: Tz) -> (Vec<Bar>, Vec<Bar>) {
    let r = yahoo(&format!("{name}-1d.json"));
    let days = parse_yahoo_bars(&r);
    (days.clone(), complete(days, &r["meta"], tz, NOW, false, |_| Some(Arc::new(Hours::read(&yahoo(&format!("{name}-30m.json")))))))
}

#[test]
fn a_day_yahoo_sends_empty_is_built_from_its_half_hours() {
    let (days, all) = completed("mu", NY);
    assert_eq!(dates(&days[days.len() - 2..], NY), ["Mon 21 09:30", "Wed 23 09:30"]);
    assert_eq!(dates(&all[all.len() - 3..], NY), ["Mon 21 09:30", "Tue 22 09:30", "Wed 23 09:30"]);
    assert_eq!(all.len(), days.len() + 1);
    let b = all[all.len() - 2];
    // The close is the official one, not the last half hour's.
    assert_eq!((b.open, b.high, b.low, b.close), (753.52, 777.4, 747.85, 773.915));
    assert!(b.volume > 2e7);
    // The week and the month have the day's low too.
    assert_eq!(resample(&all, Interval::W1, NY).last().unwrap().low, 747.85);
    assert_eq!(dates(&resample(&all, Interval::W1, NY)[2..3], NY)[0][..3], *"Mon");
}

/// A futures day starts the evening before: learned from the days that are there.
#[test]
fn a_futures_day_is_built_from_its_own_hours() {
    let r = yahoo("es-1d.json");
    let days = parse_yahoo_bars(&r);
    let half = yahoo("es-30m.json");
    assert_eq!(day_turn(&days, &parse_yahoo_bars(&half), NY), 6);
    let half = Arc::new(Hours::read(&half));
    // Nothing missing but Thanksgiving, which was no session: nothing changed (Sunday evening is no day of its own).
    assert_eq!(complete(days.clone(), &r["meta"], NY, NOW, false, |_| Some(half.clone())), days);
    // Without its Tuesday, and its Thursday of the week before, when the days were the old contract's and the half hours
    // are the new one's: the first is built, the other isn't.
    let k = days.len();
    let short: Vec<Bar> = days.iter().enumerate().filter(|(i, _)| *i != k - 2 && *i != k - 5).map(|x| *x.1).collect();
    let all = complete(short, &r["meta"], NY, NOW, false, |_| Some(half));
    let want: Vec<Bar> = days.iter().enumerate().filter(|(i, _)| *i != k - 5).map(|x| *x.1).collect();
    assert_eq!(dates(&all, NY), dates(&want, NY));
    let (a, b) = (all[k - 3], days[k - 2]);
    assert!((a.high / b.high - 1.0).abs() < 0.003 && (a.low / b.low - 1.0).abs() < 0.003, "{a:?} {b:?}");
}

/// A holiday is no missing day: it is asked about once for the whole exchange.
#[test]
fn a_holiday_stays_out() {
    let (days, all) = completed("toyota", Tokyo);
    // (Yahoo's Wednesday came without a close: the regular price.)
    assert_eq!((all.len(), dates(&all[all.len() - 1..], Tokyo)[0].as_str(), all[all.len() - 1].close), (days.len(), "Wed 23 09:00", 3595.0));
    assert!(!dates(&all, Tokyo).iter().any(|d| d.starts_with("Mon 23")), "Labour Thanksgiving Day");
    let meta = yahoo("toyota-1d.json")["meta"].clone();
    assert_eq!(complete(days.clone(), &meta, Tokyo, NOW, false, |_| panic!("asked again")), days);
}

/// Without an answer the days stay as they are.
#[test]
fn no_half_hours_no_day() {
    let r = yahoo("mu-1d.json");
    let days = parse_yahoo_bars(&r);
    let mut other = r["meta"].clone();
    other["exchangeName"] = "elsewhere".into();
    assert_eq!(complete(days.clone(), &other, NY, NOW, false, |_| None), days);
}

/// CNBC's daily yields leave out the day under way; its day starts at 15:00 New York time, nine hours before midnight.
#[test]
fn a_yield_has_today() {
    let (days, hours) = (cnbc::parse_bars(&json("days", "us10y-1d.json")), cnbc::parse_bars(&json("days", "us10y-1h.json")));
    assert_eq!(dates(&days[days.len() - 1..], NY), ["Tue 22 00:00"]);
    assert_eq!(day_turn(&days, &hours, NY), 9);
    let all = complete_days(&days, &hours, NY);
    assert_eq!((all.len(), dates(&all[all.len() - 1..], NY)[0].as_str()), (days.len() + 1, "Wed 23 00:00"));
    assert_eq!(all[..days.len()], days[..]);
    let from = at(NOW, NY).date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() as f64 + 5.0 * 3600.0 - 9.0 * 3600.0;
    let today: Vec<&Bar> = hours.iter().filter(|h| h.time >= from).collect();
    let b = all[all.len() - 1];
    assert_eq!((b.open, b.close), (today[0].open, today[today.len() - 1].close));
    assert_eq!(b.high, today.iter().map(|h| h.high).fold(f64::MIN, f64::max));
    assert_eq!(b.low, today.iter().map(|h| h.low).fold(f64::MAX, f64::min));
}

/// CNBC dates Friday's late trades of the foreign yields to Saturday: they are Friday's.
#[test]
fn no_weekend_candles() {
    let days = cnbc::parse_bars(&json("days", "de10y-1d.json"));
    assert!(dates(&days, NY).iter().any(|d| d.starts_with("Sat")));
    let folded = weekends_folded(&days, NY);
    assert!(!dates(&folded, NY).iter().any(|d| d.starts_with('S')));
    let at_day = |b: &[Bar], d: &str| *b.iter().find(|b| dates(&[**b], NY)[0].starts_with(d)).unwrap();
    let (fri, sat, week) = (at_day(&days, "Fri 18"), at_day(&days, "Sat 19"), at_day(&folded, "Fri 18"));
    assert_eq!((week.time, week.open, week.close), (fri.time, fri.open, sat.close));
    assert_eq!((week.high, week.low), (fri.high.max(sat.high), fri.low.min(sat.low)));
    let all = complete_days(&folded, &cnbc::parse_bars(&json("days", "de10y-1h.json")), NY);
    assert_eq!(dates(&all[all.len() - 1..], NY), ["Wed 23 00:00"]);
}
