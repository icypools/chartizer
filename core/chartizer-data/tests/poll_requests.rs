//! How many requests a quote poll and a bar load send (a fake transport counts them): Hyperliquid's market contexts
//! once per list however many of its markets one poll asks for, an index name's session reference not asked again on
//! every poll while it fails, and a commodity's perpetual asked once when neither its future nor it answers.

mod common;
use chartizer_core::Interval;
use chartizer_data::net;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[test]
fn one_request_for_one_thing() {
    let dir = std::env::temp_dir().join(format!("chartizer-poll-requests-{}", std::process::id()));
    net::set_cache_dir(dir.to_str().unwrap());
    let (contexts, candles) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (c1, c2) = (contexts.clone(), candles.clone());
    net::set_transport(Some(Box::new(move |r: &net::Request| {
        if r.url.contains("NQ=F") && r.url.contains("interval=15m") {
            // The future whose session an index name's day starts with.
            let t = common::quarter_hours("ES");
            let ones = vec![1.0; t.len()];
            let quote = serde_json::json!({"open": ones, "high": ones, "low": ones, "close": ones});
            let v = serde_json::json!({"chart": {"result": [{"meta": {}, "timestamp": t, "indicators": {"quote": [quote]}}]}});
            return Ok((200, v.to_string().into_bytes()).into());
        }
        if !r.url.contains("api.hyperliquid.xyz") {
            return Ok((500, b"down".to_vec()).into());
        }
        let body: serde_json::Value = r.body.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
        let file = match (body["type"].as_str().unwrap_or(""), body["dex"].as_str()) {
            ("spotMeta", _) => "spotMeta.json",
            ("meta", _) => "meta.json",
            ("metaAndAssetCtxs", dex) => {
                c1.fetch_add(1, Ordering::SeqCst);
                // As long as a real answer takes: the markets of one poll are asked side by side.
                std::thread::sleep(std::time::Duration::from_millis(60));
                if dex.is_some() { "ctx-xyz.json" } else { "ctx.json" }
            }
            ("candleSnapshot", _) => {
                c2.fetch_add(1, Ordering::SeqCst);
                return Ok((500, b"down".to_vec()).into());
            }
            _ => return Ok((500, b"down".to_vec()).into()),
        };
        Ok((200, common::fixture("hyperliquid", file)).into())
    })));
    let _ = chartizer_data::crypto::directory();
    contexts.store(0, Ordering::SeqCst);
    let syms = |s: &[&str]| -> Vec<String> { s.iter().map(|x| x.to_string()).collect() };

    // Three perpetuals in one poll: the perpetuals' contexts (the main list and the xyz deployer's) downloaded once.
    let q = chartizer_data::quotes(&syms(&["HYPERLIQUID:BTCUSD.P", "HYPERLIQUID:ETHUSD.P", "HYPERLIQUID:XYZ100USD.P"]));
    assert_eq!(q.len(), 3, "{q:?}");
    assert_eq!(contexts.load(Ordering::SeqCst), 2);

    // An index name on its perpetual, polled three times while the hourly bars behind its session reference fail.
    for _ in 0..3 {
        assert_eq!(chartizer_data::quotes(&syms(&["NAS100"])).len(), 1);
    }
    assert_eq!(candles.load(Ordering::SeqCst), 1);

    // A commodity whose future (Yahoo) and perpetual both fail: the perpetual's bars asked once.
    assert!(chartizer_data::bars("USOIL", Interval::D1, false).is_err());
    assert_eq!(candles.load(Ordering::SeqCst), 2);

    net::set_transport(None);
    let _ = std::fs::remove_dir_all(&dir);
}
