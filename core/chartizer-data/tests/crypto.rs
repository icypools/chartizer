//! Kraken, Binance and OKX (with Coinbase) as crypto feeds: market lists, routing, search, bars and quotes parsed
//! offline from fixtures (tests/fixtures/crypto, trimmed copies of the exchanges' public API answers). The live
//! checks are ignored: `cargo test -p chartizer-data --test crypto -- --ignored`.

use chartizer_core::crypto::{set_feed_in_prefs, Directory, Venue};
use chartizer_core::search::crypto_hits;
use chartizer_core::Interval;
use chartizer_data::crypto::*;
use serde_json::Value;

/// They share the crypto feeds and index lists (crypto.rs, index.rs).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fx(name: &str) -> Value {
    let p = format!("{}/tests/fixtures/crypto/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|_| panic!("{p}"))).unwrap()
}

fn directory() -> Directory {
    let mut d = Directory::default();
    d.markets.insert(Venue::Coinbase, parse_coinbase_products(&fx("coinbase_products")));
    d.markets.insert(Venue::Kraken, parse_kraken_pairs(&fx("kraken_asset_pairs")));
    d.markets.insert(Venue::Binance, parse_binance_exchange_info(&fx("binance_exchange_info")));
    d.markets.insert(Venue::Okx, parse_okx_instruments(&fx("okx_instruments_spot"), &fx("okx_instruments_swap")));
    d
}

#[test]
fn market_lists() {
    let _serial = serial();
    let d = directory();
    let k = &d.markets[&Venue::Kraken];
    assert_eq!(k.get("BTC/USD").map(String::as_str), Some("XXBTZUSD"));
    assert_eq!(k.get("DOGE/USD").map(String::as_str), Some("XDGUSD"));
    assert!(!k.contains_key("OLD/USD"));
    let b = &d.markets[&Venue::Binance];
    assert_eq!(b.get("BTC/USDT").map(String::as_str), Some("BTCUSDT"));
    // The request asks for trading pairs only; the answer is taken as it is (as the Swift app did).
    assert!(b.contains_key("OLD/USDT"));
    let o = &d.markets[&Venue::Okx];
    assert_eq!(o.get("BTC/USDT").map(String::as_str), Some("BTC-USDT"));
    assert_eq!(o.get("BTC/USDT.P").map(String::as_str), Some("BTC-USDT-SWAP"));
    assert!(!o.contains_key("BTC/USD.P"), "inverse swaps are left out");
    assert!(!d.markets[&Venue::Coinbase].contains_key("GONE/USD"));
    assert_eq!(Directory::from_json(&d.to_json()), d);
}

#[test]
fn routing() {
    let _serial = serial();
    let d = directory();
    let r = |s: &str| d.resolve(s).map(|p| (p.venue, p.rest));
    assert_eq!(r("KRAKEN:BTCUSD"), Some((Venue::Kraken, "XXBTZUSD".into())));
    assert_eq!(r("KRAKEN:KASUSD"), Some((Venue::Kraken, "KASUSD".into())));
    assert_eq!(r("BINANCE:BTCUSDT"), Some((Venue::Binance, "BTCUSDT".into())));
    // USD-like quotes stand in for each other on an exchange.
    assert_eq!(r("BINANCE:BTCUSD"), Some((Venue::Binance, "BTCUSDT".into())));
    assert_eq!(r("OKX:BTCUSDT"), Some((Venue::Okx, "BTC-USDT".into())));
    assert_eq!(r("OKX:BTC-USDT"), Some((Venue::Okx, "BTC-USDT".into())));
    assert_eq!(r("OKX:BTCUSDT.P"), Some((Venue::Okx, "BTC-USDT-SWAP".into())));
    // Not on that exchange: the first that lists it, USD first.
    assert_eq!(r("COINBASE:KASUSD"), Some((Venue::Kraken, "KASUSD".into())));
    assert_eq!(r("COINBASE:TRXUSD"), Some((Venue::Binance, "TRXUSDT".into())));
    assert_eq!(r("BTC-USD"), Some((Venue::Coinbase, "BTC-USD".into())));
    assert_eq!(r("BINANCE:ETHBTC"), Some((Venue::Binance, "ETHBTC".into())));
    assert_eq!(r("KRAKEN:NOPEUSD"), None);
    assert_eq!(d.resolve("KRAKEN:BTCUSD").unwrap().label(), "Kraken · BTC/USD · spot");
    assert_eq!(d.resolve("OKX:BTCUSDT.P").unwrap().symbol(), "OKX:BTCUSDT.P");
    // Before the lists load, everything goes to Coinbase.
    let empty = Directory::default();
    assert_eq!(empty.resolve("KRAKEN:BTCUSDT").map(|p| (p.venue, p.rest)), Some((Venue::Coinbase, "BTC-USD".into())));
}

#[test]
fn search_and_feeds() {
    let _serial = serial();
    let d = directory();
    let syms: Vec<String> = d.search("btc").iter().map(|p| p.symbol()).collect();
    assert_eq!(syms, ["COINBASE:BTCUSD", "KRAKEN:BTCUSD", "BINANCE:BTCUSDT", "OKX:BTCUSDT", "OKX:BTCUSDT.P"]);
    assert_eq!(d.search("BTCUSDT").len(), 5);
    assert!(d.search("x").is_empty());
    let hits = crypto_hits(&d.search("kas"));
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].symbol.as_str(), hits[0].name.as_str(), hits[0].exchange.as_str(), hits[0].kind.as_str()), ("KRAKEN:KASUSD", "KAS / US Dollar", "🌐 Kraken", "crypto"));
    let perp = crypto_hits(&d.search("btc")).pop().unwrap();
    assert_eq!((perp.name.as_str(), perp.kind.as_str()), ("BTC / USDT perpetual", "perp"));
    let feeds: Vec<String> = d.feeds("COINBASE:BTCUSD").iter().map(|p| p.symbol()).collect();
    assert_eq!(feeds, ["COINBASE:BTCUSD", "COINBASE:BTCEUR", "KRAKEN:BTCUSD", "KRAKEN:BTCEUR", "BINANCE:BTCUSDT", "OKX:BTCUSDC", "OKX:BTCUSDT", "OKX:BTCUSDT.P"]);
}

#[test]
fn feed_choice_in_prefs() {
    let _serial = serial();
    let t = set_feed_in_prefs(r#"{"appearance":"dark"}"#, "coinbase:btcusd", Some("kraken:btcusd")).unwrap();
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["appearance"], "dark");
    assert_eq!(v["crypto.feeds"]["COINBASE:BTCUSD"], "KRAKEN:BTCUSD");
    load_feeds(&t);
    assert_eq!(feed("COINBASE:BTCUSD").as_deref(), Some("KRAKEN:BTCUSD"));
    let back: Value = serde_json::from_str(&set_feed_in_prefs(&t, "COINBASE:BTCUSD", None).unwrap()).unwrap();
    assert!(back.get("crypto.feeds").is_none());
    // Another coin's market, from a menu left open.
    assert_eq!(set_feed_in_prefs(&t, "COINBASE:ETHUSD", Some("KRAKEN:BTCUSD")).unwrap_err(), "KRAKEN:BTCUSD isn't a market of ETHUSD");
    load_feeds("{}");
    assert_eq!(feed("COINBASE:BTCUSD"), None);
}

#[test]
fn bars_from_each_venue() {
    let _serial = serial();
    let k = parse_kraken_ohlc(&fx("kraken_ohlc"));
    assert_eq!(k.len(), 3);
    assert_eq!((k[0].time, k[0].open, k[0].high, k[0].low, k[0].close), (1733961600.0, 100000.0, 101500.5, 99000.0, 101000.0));
    assert_eq!(k[0].volume, 123.45678, "volume, not vwap");
    assert!(parse_kraken_ohlc(&fx("kraken_error")).is_empty());
    let b = parse_binance_klines(&fx("binance_klines"));
    assert_eq!(b.len(), 2);
    assert_eq!((b[1].time, b[1].close, b[1].volume), (1734048000.0, 101790.0, 1987.0));
    let o = parse_okx_candles(&fx("okx_candles"));
    assert_eq!(o.len(), 3);
    assert!(o[0].time < o[2].time, "oldest first");
    assert_eq!((o[2].time, o[2].close), (1734134400.0, 102495.0));
    // Base candles per timeframe.
    assert_eq!(Interval::M45.base(&[1, 5, 15, 30, 60, 240, 1440]), 15);
    assert_eq!(Interval::H6.base(&[1, 5, 15, 60, 240, 1440]), 60);
    assert_eq!(Interval::W1.base(&[1, 5, 15, 60, 240, 1440]), 1440);
    assert_eq!((candle_name(240), candle_name(1440)), ("4h", "1d"));
    assert_eq!((okx_interval(60), okx_interval(1440)), ("1H", "1Dutc"));
}

#[test]
fn quotes_from_each_venue() {
    let _serial = serial();
    let k = parse_kraken_ticker(&fx("kraken_ticker")).unwrap();
    assert_eq!((k.price, k.previous_close), (102505.5, 101800.2));
    let o = parse_okx_ticker(&fx("okx_ticker")).unwrap();
    assert_eq!((o.price, o.previous_close), (102490.1, 101795.0));
}

// MARK: Live (public market data, no keys)

fn live(symbol: &str) {
    for iv in [Interval::H1, Interval::D1, Interval::M15, Interval::W1] {
        let b = chartizer_data::bars(symbol, iv, false).unwrap_or_else(|e| panic!("{symbol} {}: {e}", iv.name()));
        assert!(b.len() > 50, "{symbol} {}: {} bars", iv.name(), b.len());
        assert!(b.windows(2).all(|w| w[0].time < w[1].time));
        assert!(b.last().unwrap().close > 0.0);
    }
    let q = chartizer_data::quote(symbol).unwrap();
    assert!(q.price > 0.0 && q.previous_close > 0.0);
}

#[test]
#[ignore]
fn live_kraken() {
    let _serial = serial();
    chartizer_data::crypto::directory();
    assert_eq!(pair("KRAKEN:BTCUSD").map(|p| p.venue), Some(Venue::Kraken));
    live("KRAKEN:BTCUSD");
}

#[test]
#[ignore]
fn live_binance() {
    let _serial = serial();
    chartizer_data::crypto::directory();
    assert_eq!(pair("BINANCE:BTCUSDT").map(|p| p.venue), Some(Venue::Binance));
    live("BINANCE:BTCUSDT");
}

#[test]
#[ignore]
fn live_okx() {
    let _serial = serial();
    chartizer_data::crypto::directory();
    assert_eq!(pair("OKX:BTCUSDT").map(|p| p.venue), Some(Venue::Okx));
    live("OKX:BTCUSDT");
    let p = chartizer_data::bars("OKX:BTCUSDT.P", Interval::H1, false).unwrap();
    assert!(p.len() > 50);
}

#[test]
#[ignore]
fn live_search_lists_the_venues() {
    let _serial = serial();
    chartizer_data::crypto::directory();
    let hits = chartizer_data::search("BTC", &[], true);
    for v in ["KRAKEN:BTC", "BINANCE:BTC", "OKX:BTC"] {
        assert!(hits.iter().any(|h| h.symbol.starts_with(v) && h.kind == "crypto"), "{v} missing");
    }
}
