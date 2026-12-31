//! What Yahoo's quotes say of an exchange (fixtures/yahoo/exchanges.json, recorded Dec 24 2026).

mod common;
use chartizer_core::exchanges::{key, note};
use chartizer_core::feeds::{delay_known, feed_delay};
use chartizer_core::{futures::Now, timezones};
use chartizer_data::exchanges::read;

#[test]
fn a_badge_is_what_yahoo_says() {
    let now = Now::new(1_798_075_700.0, chrono_tz::America::New_York);
    let v = common::json("yahoo", "exchanges.json");
    let badge = |s: &str| feed_delay(s, None, now).map(|d| d.tooltip());
    // Nothing is claimed before it is known.
    assert!(badge("TSE:7203").is_none() && !delay_known("TSE:7203", now));
    for q in v["quoteResponse"]["result"].as_array().unwrap() {
        if let (Some((k, _)), Some(m)) = (key(q["symbol"].as_str().unwrap(), now), read(q)) {
            note(&k, m);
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
    assert_eq!(key("AAPL", now), None);
    // The zone its axis, days and weeks are in, and its flag: a share's by its exchange, an index's by itself.
    for (s, zone, flag) in [
        ("^IBEX", "Europe/Madrid", "🇪🇸"), ("^MXX", "America/Mexico_City", "🇲🇽"), ("GARAN.IS", "Europe/Istanbul", "🇹🇷"), ("CDR.WA", "Europe/Warsaw", "🇵🇱"),
        ("AOT.BK", "Asia/Bangkok", "🇹🇭"), ("TLKM.JK", "Asia/Jakarta", "🇮🇩"), ("1120.SR", "Asia/Riyadh", "🇸🇦"), ("BMW.F", "Europe/Berlin", "🇩🇪"),
        ("^VIX", "America/New_York", "🇺🇸"), ("AAPL", "America/New_York", "🇺🇸"),
    ] {
        assert_eq!((timezones::exchange_zone(s).name(), timezones::day_zone(s).name()), (zone, zone), "{s}");
        let place = chartizer_core::search::exchange_name(s, Some("NMS").filter(|_| s == "AAPL"), None, now);
        assert!(place.starts_with(flag), "{s}: {place}");
    }
    assert_eq!(timezones::exchange_zone("KC1!").name(), "America/Chicago", "futures are shown by Chicago's clock");
}

/// Real requests: a chart says its zone before Yahoo's quotes were asked, and a search says where each one trades.
#[test]
#[ignore]
fn live() {
    let zone = |s: &str| timezones::exchange_zone(s).name();
    assert_eq!(zone("OMV.VI"), "America/New_York");
    assert!(!chartizer_data::bars("OMV.VI", chartizer_core::Interval::D1, false).unwrap().is_empty());
    assert!(zone("OMV.VI").starts_with("Europe/"), "{}", zone("OMV.VI"));
    let hits = chartizer_data::search("garanti", &[], true).0;
    assert!(hits.iter().any(|h| h.symbol == "GARAN.IS" && h.exchange == "🇹🇷 Istanbul"), "{hits:?}");
}
