//! Kraken, Binance, OKX and Coinbase as the Swift app read and routed them (CryptoVenues.swift: CryptoDirectory and
//! MultiCryptoProvider; recorded in tests/fixtures/crypto-swift/swift-answers.json from verbatim copies of that code):
//! the market lists (trimmed live answers plus odd entries), resolve / feeds / search over them (and before any list
//! has loaded, and with one venue's list missing), and the bar, quote and perpetual-stats answers.

mod common;
use chartizer_core::crypto::{Directory, Pair, Venue};
use chartizer_data::crypto::*;
use chartizer_data::net::json as swift_json;
use chartizer_data::stream::ws_id;
use common::{fixture, hex, hexes};
use serde_json::{json, Value};

fn fx(name: &str) -> Value {
    swift_json(&fixture("crypto-swift", name)).unwrap()
}

fn pj(p: &Pair) -> Value {
    json!([p.venue.code(), p.base, p.quote, p.rest, ws_id(p), if p.perp { "perp" } else { "spot" }])
}

fn qj(q: Option<chartizer_data::Quote>) -> Value {
    q.map(|q| json!([hex(q.price), hex(q.previous_close)])).unwrap_or(Value::Null)
}

#[test]
fn as_swift_did() {
    let a: Value = serde_json::from_slice(&fixture("crypto-swift", "swift-answers.json")).unwrap();
    let mut d = Directory::default();
    d.markets.insert(Venue::Coinbase, parse_coinbase_products(&fx("coinbase_products.json")));
    d.markets.insert(Venue::Kraken, parse_kraken_pairs(&fx("kraken_asset_pairs.json")));
    d.markets.insert(Venue::Binance, parse_binance_exchange_info(&fx("binance_exchange_info.json")));
    d.markets.insert(Venue::Okx, parse_okx_instruments(&fx("okx_instruments_spot.json"), &fx("okx_instruments_swap.json")));
    // The lists: venue → "BASE/QUOTE" → [rest id, websocket id].
    for (v, m) in &d.markets {
        let want = a["lists"][v.code()].as_object().unwrap();
        assert_eq!(m.len(), want.len(), "{v:?}");
        for (k, rest) in m {
            let (b, q) = k.trim_end_matches(".P").split_once('/').unwrap();
            let p = Pair { venue: *v, base: b.into(), quote: q.into(), rest: rest.clone(), perp: k.ends_with(".P") };
            assert_eq!(json!([rest, ws_id(&p)]), want[k], "{v:?} {k}");
        }
    }
    let hl: std::collections::HashMap<String, String> = serde_json::from_value(fx("hyperliquid_markets.json")).unwrap();
    d.markets.insert(Venue::Hyperliquid, hl);
    let empty = Directory::default();
    let mut nokraken = d.clone();
    nokraken.markets.insert(Venue::Kraken, Default::default());
    for (raw, want) in a["resolve"].as_object().unwrap() {
        let (raw, dir) = match raw.strip_suffix("|nokraken") {
            Some(r) => (r, &nokraken),
            None => (raw.as_str(), &d),
        };
        assert_eq!(dir.resolve(raw).as_ref().map(pj).unwrap_or(Value::Null), *want, "resolve {raw}");
    }
    for (raw, want) in a["resolveUnloaded"].as_object().unwrap() {
        assert_eq!(empty.resolve(raw).as_ref().map(pj).unwrap_or(Value::Null), *want, "unloaded {raw}");
    }
    for (raw, want) in a["feeds"].as_object().unwrap() {
        let (raw, dir) = match raw.strip_suffix("|unloaded") {
            Some(r) => (r, &empty),
            None => (raw.as_str(), &d),
        };
        assert_eq!(Value::Array(dir.feeds(raw).iter().map(pj).collect()), *want, "feeds {raw}");
    }
    for (q, want) in a["search"].as_object().unwrap() {
        assert_eq!(Value::Array(d.search(q).iter().map(pj).collect()), *want, "search {q}");
    }
    // Bars, quotes and perpetual stats.
    let bars = |b: Vec<chartizer_core::Bar>| serde_json::to_value(hexes(&b)).unwrap();
    assert_eq!(bars(parse_kraken_ohlc(&fx("kraken_ohlc.json"))), a["kraken_ohlc"]);
    assert_eq!(bars(parse_kraken_ohlc(&fx("kraken_ohlc_lastfirst.json"))), a["kraken_ohlc_lastfirst"]);
    assert_eq!(bars(parse_kraken_ohlc(&fx("kraken_error.json"))), a["kraken_error"]);
    assert_eq!(bars(parse_binance_klines(&fx("binance_klines.json"))), a["binance_klines"]);
    assert_eq!(bars(parse_okx_candles(&fx("okx_candles.json"))), a["okx_candles"]);
    let cb = fx("coinbase_candles.json");
    assert_eq!(bars(chartizer_data::coinbase::parse(cb.as_array().unwrap())), a["coinbase_candles"]);
    assert_eq!(qj(parse_kraken_ticker(&fx("kraken_ticker.json"))), a["kraken_ticker"]);
    assert_eq!(qj(parse_kraken_ticker(&fx("kraken_ticker_edge.json"))), a["kraken_ticker_edge"]);
    assert_eq!(qj(parse_okx_ticker(&fx("okx_ticker.json"))), a["okx_ticker"]);
    assert_eq!(qj(parse_okx_ticker(&fx("okx_ticker_edge.json"))), a["okx_ticker_edge"]);
    assert_eq!(qj(parse_binance_quote(&fx("binance_klines.json"))), a["binance_quote"]);
    let st = okx_perp_stats(&fx("okx_funding.json"), &fx("okx_oi.json")).unwrap();
    let st = json!({"funding_rate": hex(st["funding_rate"].as_f64().unwrap()), "funding_period": st["funding_period"],
                    "open_interest_usd": hex(st["open_interest_usd"].as_f64().unwrap())});
    assert_eq!(st, a["okx_perp"]);
}

/// The Mac app's own cache file (`{"fetched", "markets": {venue: {pair: [rest id, websocket id]}}}`, before the lists
/// moved to the core) reads as lists, so an update doesn't start with an empty directory.
#[test]
fn reads_the_swift_cache_file() {
    let d = Directory::from_json(&json!({"KRAKEN": {"BTC/USD": ["XXBTZUSD", "BTC/USD"]}, "OKX": {"BTC/USDT": "BTC-USDT"}}));
    assert_eq!(d.markets[&Venue::Kraken]["BTC/USD"], "XXBTZUSD");
    assert_eq!(d.markets[&Venue::Okx]["BTC/USDT"], "BTC-USDT");
}
