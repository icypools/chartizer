//! The cached market list (crypto-markets.json, kept a day) and the Hyperliquid perpetuals added since: in a test
//! binary of its own, as the list is read once per process.

use chartizer_core::crypto::{Directory, Venue};

/// A market list cached (a day) before JP225 and KR200 were added still resolves them.
#[test]
fn cached_lists_get_the_new_perps() {
    let dir = std::env::temp_dir().join(format!("chartizer-index-asia-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Directory::default();
    d.markets.insert(Venue::Hyperliquid, [("BTC/USD.P".to_string(), "BTC".to_string()), ("XYZ100/USD.P".to_string(), "xyz:XYZ100".to_string())].into());
    let t = chartizer_data::net::now();
    std::fs::write(dir.join("crypto-markets.json"), serde_json::json!({"fetched": t, "markets": d.to_json()}).to_string()).unwrap();
    chartizer_data::net::set_cache_dir(dir.to_str().unwrap());
    let got = chartizer_data::crypto::directory_cached().unwrap();
    assert_eq!(got.resolve("HYPERLIQUID:JP225USD.P").map(|p| p.rest), Some("xyz:JP225".to_string()));
    assert_eq!(got.resolve("HYPERLIQUID:KR200USD.P").map(|p| p.rest), Some("xyz:KR200".to_string()));
    assert_eq!(got.resolve("HYPERLIQUID:BTCUSD.P").map(|p| p.rest), Some("BTC".to_string()));
    let _ = std::fs::remove_dir_all(dir);
}
