//! The chart's source label (source.rs): one rule for every symbol, shown whether or not a broker is connected.
//! Offline: the served-by record is set as the router sets it (broker::note_quote / note_bars).

use chartizer_core::crypto::{Directory, Venue};
use chartizer_data::broker::{note_bars, note_quote};
use chartizer_data::source::{crypto_text, index_text, label};
use serde_json::json;
use std::collections::HashMap;

/// No broker: Yahoo and the session its own answer gives.
#[test]
fn no_broker_yahoo_and_its_session() {
    assert_eq!(label("ZZSRCA").as_deref(), Some("Yahoo"), "nothing served yet: the free feed");
    note_quote("ZZSRCA", "Yahoo", Some("pre"));
    assert_eq!(label("ZZSRCA").as_deref(), Some("Yahoo · pre-market"));
    note_bars("ZZSRCA", "Yahoo");
    assert_eq!(label("ZZSRCA").as_deref(), Some("Yahoo · pre-market"), "Yahoo history too: named once");
    note_quote("ZZSRCA", "Yahoo", Some("overnight"));
    assert_eq!(label("ZZSRCA").as_deref(), Some("Yahoo · overnight"));
}

/// A broker's quote with Yahoo's history.
#[test]
fn broker_quotes_yahoo_history() {
    note_quote("ZZSRCB", "E*TRADE", Some("post"));
    assert_eq!(label("ZZSRCB").as_deref(), Some("E*TRADE · after hours · Yahoo history"));
    note_bars("ZZSRCB", "Yahoo");
    assert_eq!(label("ZZSRCB").as_deref(), Some("E*TRADE · after hours · Yahoo history"));
}

/// The broker's quote went stale (the freshest rule picked Yahoo's): Yahoo and Yahoo's session.
#[test]
fn broker_stale_yahoo() {
    note_quote("ZZSRCC", "E*TRADE", Some("regular"));
    assert_eq!(label("ZZSRCC").as_deref(), Some("E*TRADE · market hours · Yahoo history"));
    note_quote("ZZSRCC", "Yahoo", Some("post"));
    assert_eq!(label("ZZSRCC").as_deref(), Some("Yahoo · after hours"));
}

/// A source that doesn't say its session: no session text.
#[test]
fn unknown_session_no_text() {
    note_quote("ZZSRCD", "Yahoo", Some("pre"));
    note_quote("ZZSRCD", "Yahoo", None);
    assert_eq!(label("ZZSRCD").as_deref(), Some("Yahoo"));
    note_quote("ZZSRCD", "Schwab", None);
    assert_eq!(label("ZZSRCD").as_deref(), Some("Schwab · Yahoo history"));
}

fn markets(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// Crypto: the exchange market the chart reads (the Feed pick, else its own exchange), live.
#[test]
fn crypto() {
    let mut d = Directory::default();
    assert_eq!(crypto_text("BTC-USD", &d, None), "Coinbase · BTC/USD · spot · live", "before the lists load: Coinbase");
    // A perpetual before the lists load (or with its exchange's list missing): its own exchange and market, not "No
    // exchange lists BTCUSD.P".
    assert_eq!(crypto_text("HYPERLIQUID:BTCUSD.P", &d, None), "Hyperliquid · BTC/USD · perp");
    assert_eq!(crypto_text("BTC-USDT.P", &d, None), "BTC/USDT · perp", "no exchange named");
    d.markets.insert(Venue::Coinbase, markets(&[("BTC/USD", "BTC-USD")]));
    d.markets.insert(Venue::Kraken, markets(&[("BTC/USD", "XXBTZUSD")]));
    assert_eq!(crypto_text("BTC-USD", &d, None), "Coinbase · BTC/USD · spot · live");
    assert_eq!(crypto_text("BTC-USD", &d, Some("KRAKEN:BTCUSD")), "Kraken · BTC/USD · spot · live", "the Feed pick");
    assert_eq!(crypto_text("COINBASE:ZZZUSD", &d, None), "Binance, OKX and Hyperliquid can't be reached");
    let mut all = d.clone();
    Venue::ALL.iter().for_each(|v| _ = all.markets.entry(*v).or_insert_with(|| markets(&[("BTC/USD", "x")])));
    assert_eq!(crypto_text("COINBASE:ZZZUSD", &all, None), "No exchange lists ZZZUSD");
    assert_eq!(crypto_text("HYPERLIQUID:BTCUSD.P", &d, None), "Hyperliquid · BTC/USD · perp", "Hyperliquid's list not in");
    d.markets.insert(Venue::Hyperliquid, markets(&[("BTC/USD.P", "BTC")]));
    assert_eq!(crypto_text("HYPERLIQUID:BTCUSD.P", &d, None), "Hyperliquid · BTC/USD · perp · live");
    assert_eq!(crypto_text("HYPERLIQUID:ZZZUSD.P", &d, None), "No exchange lists ZZZUSD.P");
    let l = label("BTC-USD").unwrap();
    assert!(l.contains("BTC/") && l.ends_with(" · live"), "{l}");
}

/// Index names: the market in use and how fresh it is, as the index Feed menu says.
#[test]
fn index() {
    let i = json!({"in_use_source": "Hyperliquid perp (trade.xyz XYZ100)", "in_use_freshness": "live"});
    assert_eq!(index_text(&i).as_deref(), Some("Hyperliquid perp (trade.xyz XYZ100) · live"));
    assert_eq!(index_text(&json!({"in_use_source": "Nasdaq 100 cash index", "in_use_freshness": ""})).as_deref(), Some("Nasdaq 100 cash index"));
    let info = chartizer_data::index::info("NAS100").unwrap();
    assert_eq!(label("NAS100"), index_text(&info));
    assert!(label("NAS100").unwrap().starts_with(info["in_use_source"].as_str().unwrap()));
}

/// The other free feeds by name; formulas and portfolios name theirs (formulas_and_portfolios below).
#[test]
fn other_feeds_and_none() {
    assert_eq!(label("FRED:SOFR").as_deref(), Some("FRED"));
    for s in ["/ESZ6", "ES1!", "BRK.B", "^SPX", "EURUSD=X"] {
        assert!(label(s).is_some(), "{s} is routed, not a formula");
    }
    assert!(label("AAPL/MSFT").is_some());
    assert!(label("(NVDA+AMD)/2").is_some());
    assert_eq!(label("PF:Mine").as_deref(), Some(chartizer_data::source::PORTFOLIO));
    assert_eq!(label(""), None);
}

/// Formula and portfolio charts have a label too:
/// a formula names its symbols' sources, each once; a portfolio says it is worked out from its holdings.
#[test]
fn formulas_and_portfolios() {
    note_quote("ZZFRMA", "Yahoo", Some("post"));
    note_quote("ZZFRMB", "Yahoo", Some("post"));
    assert_eq!(label("(ZZFRMA+ZZFRMB)/2").as_deref(), Some("Yahoo · after hours"), "one source: named once");
    assert_eq!(label("zzfrma/zzfrmb").as_deref(), Some("Yahoo · after hours"));
    assert_eq!(label("ZZFRMA/DERIBIT:DVOL").as_deref(), Some("Deribit + Yahoo · after hours"));
    assert_eq!(label("FRED:UNRATE - FRED:CPIAUCSL").as_deref(), Some("FRED"));
    assert_eq!(label("PF:SIXTY_FORTY").as_deref(), Some(chartizer_data::source::PORTFOLIO));
    assert_eq!(label(" ").as_deref(), None);
}
