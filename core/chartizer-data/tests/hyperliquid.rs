//! Hyperliquid as the Swift app read it (CryptoVenues.swift, recorded in tests/fixtures/hyperliquid/
//! swift-answers.json): the market list from spotMeta + meta (saved answers, plus odd rows: whole-number floats and
//! booleans as token indexes, delisted flags as numbers), candles, and the market contexts behind quotes and
//! perpetual stats (perpetuals by position, the xyz deployer's merged in; spot matched on "coin").

mod common;
use chartizer_core::crypto::{Directory, Pair, Venue};
use chartizer_data::hyperliquid as hl;
use common::{fixture, hex, hexes};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

fn v(n: &str) -> Option<Value> {
    chartizer_data::net::json(&fixture("hyperliquid", n))
}

fn ctx_answers(c: &HashMap<String, Map<String, Value>>) -> Value {
    let m: Map<String, Value> = c
        .iter()
        .map(|(k, c)| {
            let q = hl::quote_from(c).map(|q| json!([hex(q.price), hex(q.previous_close)])).unwrap_or(Value::Null);
            let s = hl::stats_from(c);
            let f = |k: &str| hex(s[k].as_f64().unwrap());
            (k.clone(), json!({"quote": q, "stats": [f("funding_rate"), f("open_interest_usd"), f("mark")]}))
        })
        .collect();
    Value::Object(m)
}

#[test]
fn as_swift_did() {
    let a = v("swift-answers.json").unwrap();
    for (s, m) in [("spotMeta.json", "meta.json"), ("spotMeta-edge.json", "meta-edge.json"), ("meta.json", "spotMeta.json")] {
        let got: Map<String, Value> = hl::parse_markets(v(s).as_ref(), v(m).as_ref()).into_iter().map(|(k, id)| (k, json!([id, id]))).collect();
        // Added after the recording: the Nikkei 225 and KOSPI 200 perpetuals and the commodity ones (HIP3_PERPS),
        // listed whatever the answers.
        let mut want = a[format!("markets:{s}+{m}")].as_object().unwrap().clone();
        for (id, base) in &chartizer_core::symbols::HIP3_PERPS[2..] {
            let k = format!("{base}/USD.P");
            assert!(want.insert(k.clone(), json!([id, id])).is_none(), "{k} recorded");
        }
        assert_eq!(Value::Object(got), Value::Object(want), "{s}+{m}");
    }
    for n in ["candles-1h.json", "candles-1d.json", "candles-edge.json", "candles-bad.json", "meta.json"] {
        let got = hl::parse_candles(&v(n).unwrap()).map(|b| json!(hexes(&b))).unwrap_or(Value::Null);
        assert_eq!(got, a[format!("candles:{n}")], "{n}");
    }
    let mut perp = hl::parse_contexts(&v("ctx.json").unwrap());
    for (k, c) in hl::parse_contexts(&v("ctx-xyz.json").unwrap()) {
        perp.entry(k).or_insert(c);
    }
    assert!(perp.contains_key("xyz:XYZ100"));
    assert_eq!(ctx_answers(&perp), a["ctx:perp"]);
    for (name, file) in [("spot", "spotctx.json"), ("spotedge", "spotctx-edge.json"), ("perpedge", "ctx-edge.json"), ("bad", "meta.json")] {
        assert_eq!(ctx_answers(&hl::parse_contexts(&v(file).unwrap())), a[format!("ctx:{name}")], "{name}");
    }
}

#[test]
fn routing_and_requests() {
    let mut d = Directory::default();
    d.markets.insert(Venue::Hyperliquid, hl::parse_markets(v("spotMeta.json").as_ref(), v("meta.json").as_ref()));
    d.markets.insert(Venue::Okx, [("BTC/USDT.P".to_string(), "BTC-USDT-SWAP".to_string())].into());
    // Perpetuals go to Hyperliquid first, OKX when named.
    let p = d.resolve("CRYPTO:BTCUSD.P").unwrap();
    assert_eq!((p.venue, p.rest.as_str(), p.symbol()), (Venue::Hyperliquid, "BTC", "HYPERLIQUID:BTCUSD.P".to_string()));
    assert_eq!(d.resolve("OKX:BTCUSDT.P").unwrap().rest, "BTC-USDT-SWAP");
    assert_eq!(d.resolve("HYPERLIQUID:XYZ100USD.P").unwrap().rest, "xyz:XYZ100");
    assert_eq!(d.resolve("HYPERLIQUID:HYPEUSDC").unwrap().rest, "@107");
    assert_eq!(d.search("HYPE").iter().map(Pair::symbol).collect::<Vec<_>>(), ["HYPERLIQUID:HYPEUSDT", "HYPERLIQUID:HYPEUSD.P"]);
    let r = hl::candle_request("BTC", chartizer_core::Interval::H2, 1_700_000_000_000);
    assert_eq!(r, json!({"type": "candleSnapshot", "req": {"coin": "BTC", "interval": "1h", "startTime": 1_700_000_060_000i64 - 3_600_000 * 5000, "endTime": 1_700_000_060_000i64}}));
    assert_eq!(hl::candle_request("BTC", chartizer_core::Interval::W1, 0)["req"]["interval"], "1d");
}

/// Live: `cargo test -p chartizer-data --test hyperliquid -- --ignored`.
#[test]
#[ignore]
fn live() {
    let m = hl::markets();
    assert!(m.len() > 300 && m.contains_key("HYPE/USDC") && m.contains_key("BTC/USD.P"));
    let p = Pair { venue: Venue::Hyperliquid, base: "BTC".into(), quote: "USD".into(), rest: "BTC".into(), perp: true };
    assert!(hl::bars(&p, chartizer_core::Interval::H1).unwrap().len() > 4000);
    assert!(hl::quote(&p).unwrap().price > 1000.0);
    let s = hl::stats_from(&hl::context(&p).unwrap());
    assert!(s["open_interest_usd"].as_f64().unwrap() > 1e6);
    let x = Pair { rest: "xyz:XYZ100".into(), base: "XYZ100".into(), ..p.clone() };
    assert!(hl::quote(&x).unwrap().price > 1000.0);
    let spot = Pair { rest: "@107".into(), base: "HYPE".into(), quote: "USDC".into(), perp: false, ..p };
    assert!(hl::quote(&spot).unwrap().price > 0.5);
}
