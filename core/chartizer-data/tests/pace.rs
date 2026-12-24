//! When quotes are asked for again (pace.rs): the open cadence while the source's periods say the market is open, the
//! next session's start while they say it's closed, and the stream's `wait` (no network).

mod common;
use chartizer_data::pace::{self, bars_final, next_ask, note_hours, yahoo_hours, Hours, BACK, CLOSED_RECHECK, CLOSE_GRACE, FRONT};
use chartizer_data::stream;
use common::fixture;
use std::time::{Duration, Instant};

/// AAPL's saved answer: pre 04:00, regular 09:30–16:00, post until 20:00 New York time, on one day.
fn aapl() -> Hours {
    let v = chartizer_data::net::json(&fixture("yahoo-quotes", "aapl-15m.json")).unwrap();
    yahoo_hours(v["chart"]["result"][0]["meta"].as_object().unwrap(), true)
}

#[test]
fn periods_from_yahoo() {
    let h = aapl();
    let (pre, close, post_end) = (1796979600.0, 1797022800.0, 1797037200.0);
    assert_eq!(h.periods.len(), 3);
    assert_eq!(h.regular, vec![(1796999400.0, close)]);
    assert!(h.in_regular(close - 1.0) && !h.in_regular(close));
    // Without the extended session only the regular period counts.
    let v = chartizer_data::net::json(&fixture("yahoo-quotes", "aapl-15m.json")).unwrap();
    let plain = yahoo_hours(v["chart"]["result"][0]["meta"].as_object().unwrap(), false);
    assert_eq!(plain.periods, vec![(1796999400.0, close)]);
    // An index that Yahoo says has no pre/post-market: regular only, even asked with the extended session.
    let v = chartizer_data::net::json(&fixture("yahoo-quotes", "gspc.json")).unwrap();
    assert_eq!(yahoo_hours(v["chart"]["result"][0]["meta"].as_object().unwrap(), true).periods.len(), 1);
    assert!(h.open_at(pre) && h.open_at(post_end + CLOSE_GRACE - 1.0) && !h.open_at(post_end + CLOSE_GRACE));
}

/// The day after Thanksgiving 2026 ends at 1 PM, as NVDA's answer says (its regular sessions of that week).
#[test]
fn a_half_day_shades_as_it_was() {
    use chartizer_core::symbols::{note_us_sessions, UsSession};
    let day = |a: f64, b: f64| serde_json::json!([{"start": a, "end": b}]);
    let meta = serde_json::json!({"tradingPeriods": {"regular": [day(1795617000.0, 1795640400.0), day(1795789800.0, 1795802400.0), day(1796049000.0, 1796072400.0)]}});
    note_us_sessions(&yahoo_hours(meta.as_object().unwrap(), false).regular);
    let (close, half) = (1795802400.0, 13.0 * 3600.0);
    assert_eq!([close - 60.0, close, close + 3.0 * 3600.0].map(UsSession::of), [UsSession::Regular, UsSession::Post, UsSession::Post]);
    // The days around it, and one nobody told of, are the usual ones.
    for d in [1795617000.0, 1796049000.0, 1794839400.0] {
        assert_eq!([d - 60.0, d, d + half - 9.5 * 3600.0, d + 6.5 * 3600.0].map(UsSession::of), [UsSession::Pre, UsSession::Regular, UsSession::Regular, UsSession::Post]);
    }
}

#[test]
fn open_markets_keep_the_cadence() {
    let h = aapl();
    for t in [1796979600.0, 1797000000.0, 1797030000.0, 1797037200.0 + 60.0] {
        assert_eq!(next_ask(Some(&h), t, false, FRONT), t + FRONT, "open at {t}");
        assert_eq!(next_ask(Some(&h), t, false, BACK), t + BACK);
    }
    // No periods (crypto, FRED): always the cadence.
    assert_eq!(next_ask(None, 100.0, false, FRONT), 105.0);
    assert_eq!(next_ask(Some(&Hours::default()), 100.0, false, FRONT), 105.0);
}

/// An app left open, or a computer that slept, still gets every day: daily charts are loaded again too, and any chart
/// once after the session it was loaded in or before.
#[test]
fn charts_are_loaded_again() {
    use chartizer_core::Interval::{D1, M5, W1};
    note_hours("DUE", aapl());
    let (pre, over) = (1796979600.0, 1797037200.0 + CLOSE_GRACE);
    let due = |i, asked: f64, now: f64| pace::bars_due("DUE", i, now - asked, now);
    let t = pre + 7200.0;
    assert_eq!((due(M5, t - 20.0, t), due(D1, t - 20.0, t), due(W1, t - 1000.0, t)), (Some(40.0), Some(880.0), Some(0.0)));
    // Asleep from before the session until after it; loaded in it; loaded after it.
    assert_eq!((due(D1, pre - 9000.0, over + 60.0), due(M5, over - 300.0, over + 60.0)), (Some(0.0), Some(0.0)));
    assert_eq!((due(D1, over + 60.0, over + 7200.0), due(D1, pre - 9000.0, pre - 60.0)), (None, None));
}

#[test]
fn a_closed_market_waits_for_the_next_session() {
    let h = aapl();
    let (pre, post_end) = (1796979600.0, 1797037200.0);
    // The night before: the next ask is at the pre-market's start (rechecked every CLOSED_RECHECK until then).
    let night = pre - 600.0;
    assert_eq!(next_ask(Some(&h), night, false, FRONT), pre);
    let early = pre - 5.0 * 3600.0;
    assert_eq!(next_ask(Some(&h), early, false, FRONT), early + CLOSED_RECHECK);
    // After the post-market (and its grace): no next period known in this answer, so a recheck.
    let late = post_end + CLOSE_GRACE + 10.0;
    assert_eq!(next_ask(Some(&h), late, false, FRONT), late + CLOSED_RECHECK);
    // A price that moved at the last ask keeps the open cadence (a broker's overnight quotes).
    assert_eq!(next_ask(Some(&h), late, true, FRONT), late + FRONT);
    // Never sooner than the cadence.
    assert_eq!(next_ask(Some(&h), pre - 1.0, false, FRONT), pre - 1.0 + FRONT);
}

#[test]
fn due_symbols_and_the_next_wake() {
    let h = aapl();
    let pre = 1796979600.0;
    pace::note_hours("PACE.A", h.clone());
    pace::note_price("PACE.A", 10.0);
    // Asked once (never before: due at once), then not again until the next session.
    let t = pre - 1200.0;
    let (due, next) = pace::due(&["PACE.A".into(), "PACE.B".into()], true, t);
    assert_eq!(due, vec!["PACE.A".to_string(), "PACE.B".to_string()]);
    assert_eq!(next, t + FRONT, "PACE.B has no periods: the cadence");
    let (due, next) = pace::due(&["PACE.A".into()], true, t + 60.0);
    assert!(due.is_empty());
    assert_eq!(next, pre);
    let (due, _) = pace::due(&["PACE.A".into()], true, pre);
    assert_eq!(due, vec!["PACE.A".to_string()]);
    // A formula is due when any of its tickers is.
    let (due, _) = pace::due(&["PACE.A/PACE.B".into()], true, pre + 10.0);
    assert_eq!(due, vec!["PACE.A/PACE.B".to_string()]);
}

#[test]
fn wait_returns_on_a_change_only() {
    stream::set_symbols("", &["WAIT1".into()], &[], true, true, true);
    stream::inject("WAIT1", 10.0, Some(9.0));
    let p = stream::wait(Duration::from_secs(5));
    assert_eq!(p["quotes"]["WAIT1"][0], 10.0);
    // Nothing new: it waits the whole time.
    let t = Instant::now();
    stream::wait(Duration::from_millis(300));
    assert!(t.elapsed() >= Duration::from_millis(290));
    // A change from another thread ends the wait at once.
    let h = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(100));
        stream::inject("WAIT1", 10.5, None);
    });
    let t = Instant::now();
    let p = stream::wait(Duration::from_secs(10));
    h.join().unwrap();
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(p["quotes"]["WAIT1"][0], 10.5);
    // The same price again is no change.
    stream::inject("WAIT1", 10.5, None);
    let t = Instant::now();
    stream::wait(Duration::from_millis(200));
    assert!(t.elapsed() >= Duration::from_millis(190));
}

#[test]
fn bars_are_final_only_in_a_market_closed_all_along() {
    note_hours("FINALTEST", Hours { periods: vec![(1000.0, 2000.0), (90_000.0, 91_000.0)], regular: vec![] });
    let end = 2000.0 + CLOSE_GRACE;
    assert!(bars_final("FINALTEST", 60.0, end + 60.0));
    assert!(!bars_final("FINALTEST", 61.0, end + 60.0), "loaded while closing prints came");
    assert!(!bars_final("FINALTEST", 100.0, 1500.0), "open");
    assert!(!bars_final("FINALTEST", 100.0, 90_050.0), "opened since");
    assert!(!bars_final("FINALTEST", CLOSED_RECHECK, 50_000.0));
    assert!(!bars_final("FINALUNKNOWN", 10.0, 50_000.0));
    assert!(!bars_final("FINALTEST/FINALUNKNOWN", 10.0, 50_000.0), "a formula: every ticker");
}
