//! How late a market's prices are, as Yahoo's quotes say (fixtures/yahoo/delays.json, recorded Dec 23 2026).

mod common;
use chartizer_core::feeds::{delay_key, delay_known, feed_delay, note_delay};
use chartizer_core::futures::Now;
use chartizer_data::delays::read;

#[test]
fn a_badge_is_what_yahoo_says() {
    let now = Now::new(1_798_075_700.0, chrono_tz::America::New_York);
    let v = common::json("yahoo", "delays.json");
    let badge = |s: &str| feed_delay(s, None, now).map(|d| d.tooltip());
    // Nothing is claimed before it is known.
    assert!(badge("TSE:7203").is_none() && !delay_known("TSE:7203", now));
    for q in v["quoteResponse"]["result"].as_array().unwrap() {
        if let (Some((key, _)), Some(d)) = (delay_key(q["symbol"].as_str().unwrap(), now), read(q)) {
            note_delay(&key, d);
        }
    }
    // One ticker answers for its exchange.
    for (s, want) in [
        ("TSE:7203", "Delayed 20 min (Yahoo/Tokyo)"), ("6758.T", "Delayed 20 min (Yahoo/Tokyo)"), ("TSX:ABX", "Delayed 15 min (Yahoo/Toronto)"), ("CL1!", "Delayed 10 min (Yahoo/NY Mercantile)"),
        ("CLZ27", "Delayed 10 min (Yahoo/NY Mercantile)"), ("USOIL", "Delayed 10 min (Yahoo/NY Mercantile)"), ("SB1!", "Delayed 10 min (Yahoo/ICE Futures)"), ("NIKKEI", "Delayed 20 min (Yahoo/Osaka)"), ("RUT", "Delayed 15 min (Yahoo/Chicago Options)"),
    ] {
        assert_eq!(badge(s).as_deref(), Some(want), "{s}");
    }
    // Live there: Amsterdam, the S&P 500, a US stock whatever its exchange's delay, currencies.
    for s in ["ASML.AS", "SPX", "^STOXX50E", "AAPL", "BRK.B", "EURUSD", "BTC-USD"] {
        assert!(badge(s).is_none() && delay_known(s, now), "{s}");
    }
    assert_eq!(delay_key("AAPL", now), None);
}
