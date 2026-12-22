//! The freshest source wins (src/fresh.rs), with synthetic timestamps: a broker and Yahoo both serving a symbol,
//! poll after poll, as the router asks them. No clock times anywhere: only the quotes' own timestamps.
use chartizer_data::fresh::{decide, pick, Tracker, MAX_SKIPPED_POLLS, STALE_POLLS, TOLERANCE_SECS};
use chartizer_data::Quote;

const T0: f64 = 1_797_200_000.0;
const BROKER: &str = "E*TRADE";
const YAHOO: &str = "Yahoo";

fn q(price: f64, time: f64, session: &'static str) -> Quote {
    Quote { price, previous_close: 100.0, time: Some(time), session: Some(session), ..Default::default() }
}

/// One poll as the router does it: each source asked unless it is backing off (`due`), then the freshest wins.
/// Returns the winner's name and quote.
fn poll(t: &mut Tracker, broker: Option<Quote>, yahoo: Option<Quote>) -> Option<(&'static str, Quote)> {
    let b = t.due("AAPL", BROKER).then_some(broker);
    let y = t.due("AAPL", YAHOO).then_some(yahoo);
    let (i, q) = decide(t, "AAPL", &[(BROKER, b), (YAHOO, y)])?;
    Some(([BROKER, YAHOO][i], q))
}

#[test]
fn the_fresher_broker_wins() {
    let mut t = Tracker::default();
    let (src, got) = poll(&mut t, Some(q(101.0, T0, "regular")), Some(q(100.5, T0 - 900.0, "regular"))).unwrap();
    assert_eq!((src, got.price), (BROKER, 101.0));
}

#[test]
fn a_broker_stale_beyond_the_tolerance_loses_to_yahoo_with_its_session() {
    let mut t = Tracker::default();
    // The broker's last trade is from the close; Yahoo has an after-hours trade later than that.
    let b = Quote { ext: Some(101.0), ext_time: Some(T0), ..q(100.0, T0, "post") };
    let y = Quote { ext: Some(102.5), ext_time: Some(T0 + 3600.0), ext_label: Some("post"), ..q(100.0, T0, "post") };
    let (src, got) = poll(&mut t, Some(b), Some(y)).unwrap();
    assert_eq!(src, YAHOO);
    assert_eq!((got.ext, got.session), (Some(102.5), Some("post")), "Yahoo's quote, with the session Yahoo gave");
}

#[test]
fn within_the_tolerance_the_broker_keeps_it() {
    let mut t = Tracker::default();
    let newer = T0 + TOLERANCE_SECS - 1.0;
    let (src, _) = poll(&mut t, Some(q(101.0, T0, "regular")), Some(q(101.1, newer, "regular"))).unwrap();
    assert_eq!(src, BROKER, "Yahoo {}s newer: still the broker", TOLERANCE_SECS - 1.0);
    // Poll after poll, the two taking turns being a few seconds newer: no flip-flop.
    for i in 1..10 {
        let (bt, yt) = if i % 2 == 0 { (T0 + i as f64 * 5.0 + 3.0, T0 + i as f64 * 5.0) } else { (T0 + i as f64 * 5.0, T0 + i as f64 * 5.0 + 3.0) };
        assert_eq!(poll(&mut t, Some(q(101.0, bt, "regular")), Some(q(101.1, yt, "regular"))).unwrap().0, BROKER);
    }
}

#[test]
fn a_broker_that_fails_or_has_expired_gives_way_to_yahoo() {
    let mut t = Tracker::default();
    assert_eq!(poll(&mut t, Some(q(101.0, T0, "regular")), Some(q(101.1, T0, "regular"))).unwrap().0, BROKER);
    // It fails (an error, or nothing for the symbol): its last quote doesn't stand in.
    assert_eq!(poll(&mut t, None, Some(q(101.2, T0 + 5.0, "regular"))).unwrap().0, YAHOO);
    // Expired: not connected any more, so the router has no broker answer at all.
    let mut t = Tracker::default();
    let (i, _) = decide(&mut t, "AAPL", &[(BROKER, None), (YAHOO, Some(Some(q(101.2, T0, "regular"))))]).unwrap();
    assert_eq!(i, 1);
    // Nobody has anything: no quote.
    assert!(decide(&mut Tracker::default(), "AAPL", &[(BROKER, Some(None)), (YAHOO, Some(None))]).is_none());
}

#[test]
fn the_broker_wins_again_once_its_timestamp_moves_ahead() {
    let mut t = Tracker::default();
    // Evening: the broker's timestamp stops at T0, Yahoo's keeps moving.
    assert_eq!(poll(&mut t, Some(q(100.0, T0, "post")), Some(q(100.0, T0, "post"))).unwrap().0, BROKER);
    assert_eq!(poll(&mut t, Some(q(100.0, T0, "post")), Some(q(100.4, T0 + 600.0, "overnight"))).unwrap().0, YAHOO);
    assert_eq!(poll(&mut t, Some(q(100.0, T0, "post")), Some(q(100.6, T0 + 1200.0, "overnight"))).unwrap().0, YAHOO);
    // Morning: the broker's timestamp moves ahead of Yahoo's again.
    let (src, got) = poll(&mut t, Some(q(101.0, T0 + 1300.0, "pre")), Some(q(100.6, T0 + 1200.0, "overnight"))).unwrap();
    assert_eq!((src, got.session), (BROKER, Some("pre")));
}

#[test]
fn a_source_whose_timestamp_stops_is_asked_less_often_until_it_moves() {
    let mut t = Tracker::default();
    let stale = q(100.0, T0, "closed");
    let mut asked = vec![];
    for _ in 0..40 {
        let due = t.due("AAPL", BROKER);
        asked.push(due);
        decide(&mut t, "AAPL", &[(BROKER, due.then_some(Some(stale)))]);
    }
    // The first poll and the next STALE_POLLS (which don't advance) are all asked; then it backs off.
    let first = 1 + STALE_POLLS as usize;
    assert!(asked[..first].iter().all(|a| *a), "{asked:?}");
    assert!(!asked[first], "backing off after {STALE_POLLS} polls without a newer timestamp");
    let n = asked.iter().filter(|a| **a).count();
    assert!(n < 40 / 2, "asked {n} times in 40 polls");
    // Never more than MAX_SKIPPED_POLLS in a row unasked.
    let longest = asked.split(|a| *a).map(<[bool]>::len).max().unwrap();
    assert_eq!(longest, MAX_SKIPPED_POLLS as usize);
    // Meanwhile its last quote stands in.
    assert_eq!(t.cached("AAPL", BROKER).map(|q| q.price), Some(100.0));

    // The next time it is asked and its timestamp has moved, it is asked every poll again.
    while !t.due("AAPL", BROKER) {}
    decide(&mut t, "AAPL", &[(BROKER, Some(Some(q(100.5, T0 + 60.0, "pre"))))]);
    assert_eq!(t.stale_polls("AAPL", BROKER), 0);
    assert!((0..5).all(|_| t.due("AAPL", BROKER)));
}

#[test]
fn a_failure_does_not_back_off_and_untimed_quotes_keep_their_place() {
    let mut t = Tracker::default();
    for _ in 0..10 {
        assert!(t.due("AAPL", BROKER));
        t.observe("AAPL", BROKER, None);
    }
    // No timestamp: nothing to judge by, so priority decides (as before the rule), and it never backs off.
    let untimed = Quote { price: 101.0, previous_close: 100.0, ..Default::default() };
    assert_eq!(pick(&[Some(untimed), Some(q(100.0, T0, "regular"))]), Some(0));
    for _ in 0..10 {
        assert!(t.due("AAPL", "Tradier"));
        t.observe("AAPL", "Tradier", Some(untimed));
    }
    // A later extended-hours trade counts as the quote's newest price.
    let b = Quote { ext: Some(101.0), ext_time: Some(T0 + 600.0), ..q(100.0, T0, "post") };
    assert_eq!(pick(&[Some(q(100.0, T0 + 300.0, "post")), Some(b)]), Some(1));
}

#[test]
fn forgetting_a_source_drops_its_back_off_and_last_quote() {
    let mut t = Tracker::default();
    for _ in 0..6 {
        if t.due("AAPL", BROKER) {
            t.observe("AAPL", BROKER, Some(q(100.0, T0, "closed")));
        }
    }
    assert!(!t.due("AAPL", BROKER) || t.stale_polls("AAPL", BROKER) >= STALE_POLLS);
    t.forget(BROKER);
    assert!(t.due("AAPL", BROKER));
    assert_eq!(t.cached("AAPL", BROKER), None);
    assert_eq!(t.stale_polls("AAPL", BROKER), 0);
}

/// Overnight, with a broker connected: Yahoo's overnight price wins over a broker that has nothing from the session
/// (its price still the regular close, even with a fresh snapshot time; or no time at all), and loses to a broker
/// that trades overnight itself and is newer.
#[test]
fn overnight_price_beats_a_broker_without_one() {
    use chartizer_data::fresh::overnight_wins;
    let mut yahoo = q(100.5, T0, "closed");
    chartizer_data::with_overnight(&mut yahoo, 99.8, T0 + 5000.0);
    // Pick alone: a broker stamped "now" at the close price is within the tolerance and would win.
    let stale_now = q(100.5, T0 + 5030.0, "regular");
    assert_eq!(pick(&[Some(stale_now), Some(yahoo)]), Some(0));
    assert!(overnight_wins(&stale_now, &yahoo), "the close price with a fresh snapshot time is no overnight trade");
    let untimed = Quote { price: 100.5, previous_close: 100.0, ..Default::default() };
    assert!(overnight_wins(&untimed, &yahoo));
    // A broker quoting the overnight session itself (moved off the close): the freshest-wins rule stands.
    assert!(!overnight_wins(&q(99.7, T0 + 5030.0, "regular"), &yahoo));
    // No overnight price on Yahoo's side: nothing changes.
    assert!(!overnight_wins(&stale_now, &q(100.5, T0, "closed")));
    // A broker stopped at 8 PM with its own post price: Yahoo's later overnight price is newer anyway.
    let post = Quote { ext: Some(100.9), ext_time: Some(T0 + 1000.0), ext_label: Some("post"), ..q(100.5, T0, "post") };
    assert_eq!(pick(&[Some(post), Some(yahoo)]), Some(1));
}

/// GFS on 2026-12-21, the evening before it went ex 0.12: E*TRADE gave the close less the dividend, and its overnight
/// trades as after-hours ones.
#[test]
fn a_brokers_close_is_the_exchanges_and_a_late_trade_goes_under_it() {
    use chartizer_data::fresh::settle;
    const CLOSE: f64 = 1_797_886_800.0; // 2026-12-21 16:00 New York
    let no = |_: f64| false;
    let yahoo = Quote { price: 39.5, previous_close: 40.12, time: Some(CLOSE), session: Some("closed"), ..Default::default() };
    let night = CLOSE + 5.5 * 3600.0;
    let mut e = Quote { price: 39.38, previous_close: 40.12, time: Some(CLOSE), ext: Some(39.09), ext_time: Some(night), ext_label: Some("night"), session: Some("overnight") };
    settle(&mut e, &yahoo, no);
    assert_eq!((e.price, e.previous_close, e.ext, e.ext_label), (39.5, 40.12, Some(39.09), Some("night")));

    // One last price: after hours, overnight and before the open it is the extended trade.
    let one = |t: f64| Quote { price: 39.2, previous_close: 40.12, time: Some(t), ..Default::default() };
    for (t, label, session) in [(CLOSE + 7200.0, "post", "post"), (night, "night", "overnight"), (CLOSE + 9.5 * 3600.0, "night", "overnight"), (CLOSE + 14.0 * 3600.0, "pre", "pre")] {
        let mut x = one(t);
        settle(&mut x, &yahoo, no);
        assert_eq!((x.price, x.ext, x.ext_time, x.ext_label, x.session), (39.5, Some(39.2), Some(t), Some(label), Some(session)));
    }

    // The regular session, by either's word or the symbol's hours: the broker's price stands.
    let mut live = Quote { session: Some("regular"), ..one(CLOSE + 7200.0) };
    settle(&mut live, &yahoo, no);
    assert_eq!((live.price, live.ext), (39.2, None));
    let mut open = one(CLOSE + 17.6 * 3600.0);
    settle(&mut open, &yahoo, |_| true);
    assert_eq!((open.price, open.ext), (39.2, None), "Yahoo's answer is from just before the open");
    let mut day = one(CLOSE - 60.0);
    settle(&mut day, &Quote { session: Some("regular"), ..yahoo }, no);
    assert_eq!(day.price, 39.2);
    // A broker still on an older day's trade keeps it.
    let mut old = one(CLOSE - 86_400.0);
    settle(&mut old, &yahoo, no);
    assert_eq!(old.price, 39.2);
}
