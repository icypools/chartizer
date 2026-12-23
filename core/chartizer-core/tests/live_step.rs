//! The live price on the newest bar (live.rs): never into an ended bar, new bars at clock-aligned starts, every
//! sub-day timeframe tracking the newest price, daily bars locked at the close.

use chartizer_core::live::{apply, step, Rules, Step};
use chartizer_core::symbols::LiveQuote;
use chartizer_core::{Bar, Interval};
use chrono::TimeZone;
use chrono_tz::America::New_York as NY;

/// 2026-12-15 (a Tuesday) at h:m New York.
fn ny(h: u32, m: u32) -> f64 {
    NY.with_ymd_and_hms(2026, 12, 15, h, m, 0).unwrap().timestamp() as f64
}

fn bar(t: f64, c: f64) -> Bar {
    Bar { time: t, open: c, high: c + 1.0, low: c - 1.0, close: c, volume: 10.0 }
}

const STOCK: Rules = Rules { extended: true, regular_rolls: false, untimed_is_now: false, turn: None };
/// CNBC's yields: always trading, their day dated nine hours ahead of New York's.
const YIELD: Rules = Rules { extended: false, regular_rolls: true, untimed_is_now: true, turn: Some(9) };
const OPEN: Rules = Rules { extended: true, regular_rolls: true, untimed_is_now: true, turn: None };

fn post(price: f64, ext: f64, at: f64) -> LiveQuote {
    LiveQuote { price, time: Some(ny(16, 0) + 1.0), ext: Some(ext), ext_time: Some(at), session: Some("post".into()) }
}

#[test]
fn a_stale_last_bar_never_takes_a_later_price() {
    // The owner's wick: cached 15m bars end at 11:45, the app opens at 9 PM and the first quote is the post price.
    let last = bar(ny(11, 45), 801.0);
    let q = post(809.0, 814.25, ny(19, 58));
    let s = step(&last, Interval::M15, NY, &q, ny(21, 0), 0.0, STOCK);
    assert_eq!(s, Step::Add(Bar { time: ny(19, 45), open: 814.25, high: 814.25, low: 814.25, close: 814.25, volume: 0.0 }));
    // Extended hours off: the regular close is hours past the bar; nothing is drawn until the reload.
    assert_eq!(step(&last, Interval::M15, NY, &q, ny(21, 0), 0.0, Rules { extended: false, ..STOCK }), Step::None);
    // A quote without any time, market closed: the ended bar stays as it is.
    let untimed = LiveQuote { price: 809.0, ..Default::default() };
    assert_eq!(step(&last, Interval::M15, NY, &untimed, ny(21, 0), 0.0, STOCK), Step::None);
    // A trade older than the bar changes nothing.
    assert_eq!(step(&bar(ny(19, 45), 814.0), Interval::M15, NY, &post(809.0, 813.0, ny(19, 40)), ny(21, 0), 0.0, STOCK), Step::None);
}

#[test]
fn every_sub_day_timeframe_tracks_the_after_hours_price() {
    let q = post(123.28, 123.66, ny(17, 12));
    for (iv, last, start) in [
        (Interval::M5, ny(15, 55), ny(17, 10)),
        (Interval::H1, ny(15, 0), ny(17, 0)),
        (Interval::H4, ny(12, 0), ny(16, 0)),
        (Interval::H12, ny(12, 0), ny(12, 0)),
    ] {
        let mut b = vec![bar(last, 123.28)];
        assert!(apply(&mut b, iv, NY, &q, ny(17, 12), 0.0, STOCK), "{}", iv.name());
        let n = b.last().unwrap();
        assert_eq!((n.time, n.close), (start, 123.66), "{}", iv.name());
    }
    // The next trade in the same hour moves that bar; its open stays.
    let mut b = vec![bar(ny(15, 0), 123.28)];
    apply(&mut b, Interval::H1, NY, &q, ny(17, 12), 0.0, STOCK);
    apply(&mut b, Interval::H1, NY, &post(123.28, 124.0, ny(17, 40)), ny(17, 40), 0.0, STOCK);
    assert_eq!(b.len(), 2);
    assert_eq!((b[1].open, b[1].high, b[1].close), (123.66, 124.0, 124.0));
}

#[test]
fn regular_prints_roll_only_in_session_and_the_close_belongs_to_the_last_bar() {
    let last = bar(ny(15, 0), 100.0);
    let close = LiveQuote { price: 100.4, time: Some(ny(16, 0) + 2.0), ..Default::default() };
    assert_eq!(step(&last, Interval::H1, NY, &close, ny(16, 1), 0.0, STOCK), Step::Move(Bar { close: 100.4, ..last }));
    let live = LiveQuote { price: 100.4, time: Some(ny(10, 31)), ..Default::default() };
    let s = step(&bar(ny(10, 15), 100.0), Interval::M15, NY, &live, ny(10, 31), 0.0, OPEN);
    assert_eq!(s, Step::Add(Bar { time: ny(10, 30), open: 100.4, high: 100.4, low: 100.4, close: 100.4, volume: 0.0 }));
    // Crypto and the like: no time on the quote, always trading.
    let s = step(&bar(ny(10, 0), 100.0), Interval::H1, NY, &LiveQuote { price: 99.0, ..Default::default() }, ny(11, 5), 2.0, OPEN);
    assert_eq!(s, Step::Add(Bar { time: ny(11, 0), open: 99.0, high: 99.0, low: 99.0, close: 99.0, volume: 2.0 }));
    // Nothing new: no change, so no redraw.
    assert_eq!(step(&last, Interval::H1, NY, &LiveQuote { price: 100.0, time: Some(ny(15, 30)), ..Default::default() }, ny(15, 30), 0.0, OPEN), Step::None);
}

#[test]
fn daily_bars_lock_at_the_close_and_roll_on_a_new_day() {
    let day = bar(ny(9, 30), 100.0);
    let q = post(100.5, 103.0, ny(17, 0));
    assert_eq!(step(&day, Interval::D1, NY, &q, ny(17, 0), 0.0, STOCK), Step::Move(Bar { close: 100.5, ..day }));
    let next = LiveQuote { price: 101.0, time: Some(ny(9, 31) + 86_400.0), ..Default::default() };
    assert_eq!(step(&day, Interval::D1, NY, &next, ny(9, 31) + 86_400.0, 0.0, STOCK), Step::None, "not in session by the source");
    let s = step(&day, Interval::D1, NY, &next, ny(9, 31) + 86_400.0, 0.0, OPEN);
    assert_eq!(s, Step::Add(Bar { time: day.time + 86_400.0, open: 101.0, high: 101.0, low: 101.0, close: 101.0, volume: 0.0 }));
    let week = step(&day, Interval::W1, NY, &next, ny(9, 31) + 86_400.0, 0.0, OPEN);
    assert_eq!(week, Step::Move(Bar { close: 101.0, ..day }));
}

/// A chart left open over a weekend or a month's end: Monday's trades start the new week's bar, a new month's its own,
/// however the feed stamps them (a week by its first day here), and an older trade changes neither.
#[test]
fn a_new_week_and_month_start_their_own_bars() {
    let on = |day: f64| LiveQuote { price: 101.0, time: Some(ny(9, 31) + day * 86_400.0), ..Default::default() };
    let go = |b: &Bar, i: Interval, day: f64| step(b, i, NY, &on(day), ny(9, 31) + day * 86_400.0, 0.0, OPEN);
    let new = |time: f64| Step::Add(Bar { time, open: 101.0, high: 101.0, low: 101.0, close: 101.0, volume: 0.0 });
    // Tuesday, December 15: the week's bar stands on Monday, December 14; the next begins on the 21st.
    let week = bar(ny(0, 0) - 86_400.0, 100.0);
    assert_eq!(go(&week, Interval::W1, 3.0), Step::Move(Bar { close: 101.0, ..week }));
    assert_eq!(go(&week, Interval::W1, 6.0), new(week.time + 7.0 * 86_400.0));
    assert_eq!(go(&week, Interval::W1, -5.0), Step::None);
    // December's bar; January 4 is 20 days on (its first trade that a chart saw).
    let month = bar(ny(9, 30) - 14.0 * 86_400.0, 100.0);
    assert_eq!(go(&month, Interval::Mo1, 16.0), Step::Move(Bar { close: 101.0, ..month }));
    assert_eq!(go(&month, Interval::Mo1, 20.0), new(month.time + 34.0 * 86_400.0));
    // Two weeks a bar: no calendar period, the newest moves.
    assert_eq!(go(&week, Interval::W2, 6.0), Step::Move(Bar { close: 101.0, ..week }));
}

/// CNBC's day turns at 15:00 New York time: from then on a yield's trades are the next day's, Friday's stay Friday's.
#[test]
fn a_yield_rolls_when_its_source_does() {
    let day = |d: i64| bar(ny(0, 0) + d as f64 * 86_400.0, 5.0);
    let at = |d: i64, h: u32| {
        let t = ny(h, 5) + d as f64 * 86_400.0;
        step(&day(d), Interval::D1, NY, &LiveQuote { price: 5.5, time: Some(t), ..Default::default() }, t, 0.0, YIELD)
    };
    assert_eq!(at(0, 14), Step::Move(Bar { close: 5.5, ..day(0) }));
    assert_eq!(at(0, 15), Step::Add(Bar { time: day(1).time, open: 5.5, high: 5.5, low: 5.5, close: 5.5, volume: 0.0 }));
    assert_eq!(at(3, 16), Step::None, "Friday, December 18, after its day ended");
}

#[test]
fn resampled_bars_sit_on_the_clock() {
    use chartizer_core::bars::{period_start, resample};
    let half: Vec<Bar> = [(9, 30), (10, 0), (10, 30), (11, 0), (15, 30), (16, 0)].iter().map(|(h, m)| bar(ny(*h, *m), 50.0)).collect();
    let h1 = resample(&half, Interval::H1, NY);
    assert_eq!(h1.iter().map(|b| b.time).collect::<Vec<_>>(), [ny(9, 0), ny(10, 0), ny(11, 0), ny(15, 0), ny(16, 0)]);
    assert_eq!(h1[1].volume, 20.0);
    let h4 = resample(&half, Interval::H4, NY);
    assert_eq!(h4.iter().map(|b| b.time).collect::<Vec<_>>(), [ny(8, 0), ny(12, 0), ny(16, 0)]);
    // A source's bars stamped off the clock (CNBC's hours came at :02) land on it.
    assert_eq!(period_start(ny(2, 2), 60, NY), ny(2, 0));
    assert_eq!(period_start(ny(10, 44) + 59.0, 45, NY), ny(10, 30));
    // India's half-hour zone: hours on its own clock.
    let k = chrono_tz::Asia::Kolkata;
    let t = k.with_ymd_and_hms(2026, 12, 15, 9, 15, 0).unwrap().timestamp() as f64;
    assert_eq!(period_start(t, 60, k), t - 900.0);
}

/// The US overnight session: 8 PM to 4 AM New York time, Sunday to Thursday nights.
#[test]
fn us_overnight_window() {
    use chartizer_core::symbols::{in_us_overnight, us_overnight_periods};
    // 2026-12-20 is a Sunday.
    let ny = |d: u32, h: u32, m: u32| (NY.with_ymd_and_hms(2026, 12, d, 0, 0, 0).unwrap().timestamp() + (h * 3600 + m * 60) as i64) as f64;
    assert!(!in_us_overnight(ny(20, 19, 59)), "Sunday before 8 PM");
    assert!(in_us_overnight(ny(20, 21, 20)), "Sunday night");
    assert!(in_us_overnight(ny(21, 3, 59)) && !in_us_overnight(ny(21, 4, 0)), "ends at 4 AM Monday");
    assert!(in_us_overnight(ny(24, 23, 0)), "Thursday night");
    assert!(!in_us_overnight(ny(25, 21, 0)) && !in_us_overnight(ny(26, 22, 0)), "Friday and Saturday nights");
    let p = us_overnight_periods(ny(20, 21, 20));
    assert!(p.contains(&(ny(20, 20, 0), ny(20, 28, 0))));
}

/// Bitcoin's day is UTC's: until midnight a trade moves today's bar, also in the evening (it started an empty second bar
/// at 18:00 UTC).
#[test]
fn a_round_the_clock_day_rolls_at_midnight_utc() {
    let utc = chrono_tz::Tz::UTC;
    let start = 1_797_897_600.0; // 2026-12-22 00:00 UTC
    let day = Bar { time: start, open: 100.0, high: 110.0, low: 90.0, close: 101.0, volume: 5.0 };
    for h in [0.1, 12.0, 18.1, 23.9] {
        let t = start + h * 3600.0;
        let q = LiveQuote { price: 102.0, time: Some(t), ..Default::default() };
        assert_eq!(step(&day, Interval::D1, utc, &q, t, 0.0, OPEN), Step::Move(Bar { close: 102.0, ..day }), "{h}");
    }
    let t = start + 86_460.0;
    let q = LiveQuote { price: 102.0, time: Some(t), ..Default::default() };
    assert!(matches!(step(&day, Interval::D1, utc, &q, t, 0.0, OPEN), Step::Add(b) if b.time == start + 86_400.0));
}
