//! Index names on the other platforms: the pick from prefs.json, else automatic (no broker here: the perpetual where
//! there is one, else the cash index), and the delay badge of the market shown.

mod common;
use chartizer_core::feeds::FeedDelay;
use chartizer_data::index;

/// They share the crypto feeds and index lists (crypto.rs, index.rs).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn picks_and_badges() {
    let _serial = serial();
    common::note_markets();
    chartizer_data::crypto::load_feeds(r#"{"index.feeds": {"US500": "cash", "US30": "perp"}}"#);
    assert_eq!(index::effective("NAS100"), Some("HYPERLIQUID:XYZ100USD.P"));
    assert_eq!(index::effective("us500"), Some("SPX"));
    assert_eq!(index::effective("US30"), Some("DJI")); // no perpetual: automatic
    assert_eq!(index::effective("AAPL"), None);
    assert_eq!(index::feed_delay("FRED:SOFR"), Some(FeedDelay::EndOfDay { source: "FRED".into() }));
    assert_eq!(index::feed_delay("NAS100"), None);
    chartizer_data::crypto::load_feeds(r#"{"index.feeds": {"US2000": "futures"}}"#);
    assert_eq!(index::feed_delay("US2000"), Some(FeedDelay::Delayed { minutes: 10, source: "Yahoo/CME".into() }));
}
