//! Hyperliquid's answers, read as recorded in tests/fixtures/hyperliquid/swift-answers.json: the market list from
//! spotMeta + meta (saved answers, plus odd rows: whole-number floats and booleans as token indexes, delisted flags as
//! numbers), candles, and the market contexts behind quotes and perpetual stats (perpetuals by position, the xyz
//! deployer's merged in; spot matched on "coin").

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
        assert_eq!(Value::Object(got), a[format!("markets:{s}+{m}")], "{s}+{m}");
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

/// trade.xyz's markets as listed on Dec 23 2026 (cut to the names' own, three others and two delisted ones).
#[test]
fn the_index_perpetuals() {
    let m = hl::parse_hip3(&v("hip3.json").unwrap());
    let quoted = |thin: bool| m.iter().filter(|x| *x.1 == thin).map(|x| x.0.as_str()).collect::<Vec<_>>();
    assert_eq!(quoted(false), ["BRENTOIL", "CL", "COPPER", "GOLD", "NATGAS", "PALLADIUM", "PLATINUM", "SILVER", "SP500", "XYZ100"]);
    assert_eq!(quoted(true), ["HO", "JP225", "KR200"], "under a million dollars a day: at the mark price");
}

/// A bridged coin is the coin it stands for, by the name Hyperliquid's perpetual of it has.
#[test]
fn bridged_coins() {
    let token = |i: i64, name: &str, full: Value| json!({"index": i, "name": name, "fullName": full});
    let spot = json!({"tokens": [token(0, "USDC", Value::Null), token(1, "UBTC", json!("Unit Bitcoin")), token(2, "UFART", json!("Unit Fartcoin")), token(3, "UPUMP", json!("Unit Pump Fun")),
        token(4, "UBONK", json!("Unit Bonk")), token(5, "UP", Value::Null), token(6, "USDT0", json!("USDT0"))],
        "universe": (1..=6).map(|i| json!({"name": format!("@{i}"), "tokens": [i, 0]})).collect::<Vec<_>>()});
    let meta = json!({"universe": [{"name": "BTC"}, {"name": "FARTCOIN"}, {"name": "PUMP"}, {"name": "P"}]});
    let mut got: Vec<String> = hl::parse_markets(Some(&spot), Some(&meta)).into_keys().filter(|k| k.ends_with("/USDC")).collect();
    got.sort();
    assert_eq!(got, ["BTC/USDC", "FARTCOIN/USDC", "PUMP/USDC", "UBONK/USDC", "UP/USDC", "USDT/USDC"]);
}

#[test]
fn routing_and_requests() {
    let mut d = Directory::default();
    let mut m = hl::parse_markets(v("spotMeta.json").as_ref(), v("meta.json").as_ref());
    m.insert("XYZ100/USD.P".into(), "xyz:XYZ100".into());
    d.markets.insert(Venue::Hyperliquid, m);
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
    let (m, hip3) = hl::markets().unwrap();
    assert!(hip3.contains_key("XYZ100") && m["XYZ100/USD.P"] == "xyz:XYZ100");
    assert!(m.len() > 300 && m.contains_key("HYPE/USDC") && m.contains_key("BTC/USD.P"));
    let p = Pair { venue: Venue::Hyperliquid, base: "BTC".into(), quote: "USD".into(), rest: "BTC".into(), perp: true };
    assert!(hl::bars(&p, chartizer_core::Interval::H1).unwrap().len() > 4000);
    assert!(hl::quote(&p).unwrap().price > 1000.0);
    let s = hl::stats_from(&hl::context(&p).unwrap().unwrap());
    assert!(s["open_interest_usd"].as_f64().unwrap() > 1e6);
    let x = Pair { rest: "xyz:XYZ100".into(), base: "XYZ100".into(), ..p.clone() };
    assert!(hl::quote(&x).unwrap().price > 1000.0);
    let spot = Pair { rest: "@107".into(), base: "HYPE".into(), quote: "USDC".into(), perp: false, ..p };
    assert!(hl::quote(&spot).unwrap().price > 0.5);
}
