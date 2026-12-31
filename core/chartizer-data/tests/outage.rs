//! A source that is down isn't one that says no: "isn't listed" and "no data" are said only when every source that could
//! have the symbol answered. In a process of its own (the exchanges' lists are read once per process).

use chartizer_core::crypto::{Directory, Venue};
use chartizer_core::Interval::D1;
use chartizer_data::{crypto, net, DataError};
use serde_json::{json, Value};
use std::sync::Mutex;

/// The lists of a day `down` gave none.
fn lists(down: &[Venue]) -> Directory {
    let mut d = Directory::default();
    for v in Venue::ALL.into_iter().filter(|v| !down.contains(v)) {
        d.markets.insert(v, [("BTC/USD", "BTC"), ("BTC/USD.P", "BTC")].map(|(k, id)| (k.into(), id.into())).into());
    }
    d.down.extend(down);
    d
}

fn said(raw: &str, down: &[Venue]) -> String {
    let d = lists(down);
    assert!(d.resolve(raw).is_none() || !d.is_loaded(), "{raw}");
    crypto::unlisted(raw, &d, None).to_string()
}

#[test]
fn who_was_asked() {
    use Venue::*;
    // All answered no.
    assert_eq!(said("COINBASE:ZZZUSD", &[]), "ZZZUSD isn't listed on Coinbase, Kraken, Binance, OKX or Hyperliquid");
    assert_eq!(said("ZZZ-USD.P", &[]), "ZZZ-USD.P isn't listed on Hyperliquid or OKX");
    assert_eq!(said("OKX:ZZZUSD.P", &[]), "ZZZUSD.P isn't listed on OKX");
    // One or two down, the others no.
    assert_eq!(said("COINBASE:ZZZUSD", &[Kraken]), "Kraken can't be reached, so ZZZUSD couldn't be checked there");
    assert_eq!(said("COINBASE:ZZZUSD", &[Kraken, Okx]), "Kraken and OKX can't be reached, so ZZZUSD couldn't be checked there");
    // One that couldn't have it is no matter.
    assert_eq!(said("OKX:ZZZUSD.P", &[Kraken]), "ZZZUSD.P isn't listed on OKX");
    // One down and another has it: shown.
    assert_eq!(lists(&[Kraken]).resolve("BTC-USD").map(|p| p.venue), Some(Coinbase));
    // All down.
    assert_eq!(said("COINBASE:ZZZUSD", &Venue::ALL), "Coinbase, Kraken, Binance, OKX and Hyperliquid can't be reached, so ZZZUSD couldn't be checked there");
    // A list of yesterday's doesn't speak for a venue that is down today.
    let mut old = lists(&[]);
    old.down.insert(Kraken);
    assert!(crypto::unlisted("COINBASE:ZZZUSD", &old, None).is_outage());
}

#[test]
fn what_an_outage_is() {
    let http = |c| DataError::Http(c, "api.kraken.com".into());
    assert!([429, 500, 503].into_iter().all(|c| http(c).is_outage()));
    assert!([400, 401, 403, 404, 451].into_iter().all(|c| !http(c).is_outage()));
    assert!(DataError::Network("timeout".into(), "x".into()).is_outage());
    let no = || DataError::BadResponse("No data".into());
    assert_eq!(no().or_outage(http(503)).to_string(), "HTTP 503 from api.kraken.com");
    assert_eq!(http(503).or_outage(no()).to_string(), "HTTP 503 from api.kraken.com");
    assert_eq!(no().or_outage(http(404)).to_string(), "No data");
    assert_eq!(http(404).checking("BTCUSD").to_string(), "HTTP 404 from api.kraken.com");
}

/// The requests, with Kraken and (while `YAHOO` says so) Yahoo down.
#[test]
fn through_the_feeds() {
    static YAHOO: Mutex<u16> = Mutex::new(503);
    let dir = std::env::temp_dir().join(format!("chartizer-outage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    net::set_cache_dir(dir.to_str().unwrap());
    net::set_transport(Some(Box::new(|r: &net::Request| {
        let answer = |v: Value| Ok((200, v.to_string().into_bytes()).into());
        let u = r.url;
        if u.contains("exchange.coinbase.com/products/BTC-USD/candles") {
            return answer(json!([[1.7e9, 9.0, 12.0, 10.0, 11.0, 5.0]]));
        }
        if u.ends_with("exchange.coinbase.com/products") {
            return answer(json!([{"id": "BTC-USD", "base_currency": "BTC", "quote_currency": "USD", "status": "online"}]));
        }
        if u.contains("exchangeInfo") {
            return answer(json!({"symbols": [{"symbol": "BTCUSDT", "baseAsset": "BTC", "quoteAsset": "USDT"}]}));
        }
        if u.contains("okx.com") && u.contains("instruments") {
            return answer(json!({"code": "0", "data": [{"instId": "BTC-USDT", "baseCcy": "BTC", "quoteCcy": "USDT", "state": "live"}]}));
        }
        if u.contains("hyperliquid") {
            let kind = String::from_utf8_lossy(r.body.as_deref().unwrap_or_default()).into_owned();
            return answer(match kind.as_str() {
                k if k.contains("spotMeta") => json!({"tokens": [], "universe": []}),
                k if k.contains("dex") => json!([{"universe": []}, []]),
                _ => json!({"universe": [{"name": "BTC"}]}),
            });
        }
        if u.contains("yahoo.com") {
            let said = json!({"chart": {"result": null, "error": {"description": "No data found, symbol may be delisted"}}});
            return Ok((*YAHOO.lock().unwrap(), said.to_string().into_bytes()).into());
        }
        Err("no connection".into())
    })));
    let bars = |s: &str| chartizer_data::bars(s, D1, false).map(|b| b.len()).map_err(|e| e.to_string());
    let kraken = || Err("Kraken can't be reached, so ZZZUSD couldn't be checked there".to_string());
    assert_eq!((bars("COINBASE:ZZZUSD"), bars("KRAKEN:ZZZUSD")), (kraken(), kraken()));
    assert_eq!(bars("COINBASE:BTCUSD"), Ok(1), "another has it");
    // The lists that came are kept; Kraken's is due again, not kept as one without the symbol.
    let kept: Value = serde_json::from_slice(&std::fs::read(dir.join("crypto-markets.json")).unwrap()).unwrap();
    assert!(kept["fetched"]["COINBASE"].is_f64() && kept["fetched"]["KRAKEN"].is_null(), "{}", kept["fetched"]);

    // Yahoo: down, then answering that there is no such symbol.
    let down = "Yahoo can't be reached, so ZZOUT couldn't be checked there";
    let text = |e: Option<DataError>| e.map(|e| e.to_string());
    assert_eq!(bars("ZZOUT"), Err(down.into()));
    assert_eq!(text(chartizer_data::dividends("ZZOUT").err()).as_deref(), Some(down));
    assert_eq!(text(chartizer_data::events("ZZOUT").err()).as_deref(), Some(down));
    assert_eq!(text(chartizer_data::financials("ZZOUT").err()).as_deref(), Some(down));
    let (hits, why) = chartizer_data::search("ZZOUT", &[], true);
    assert_eq!((hits.len(), text(why).as_deref()), (0, Some("Yahoo and Kraken can't be reached, so ZZOUT couldn't be checked there")));
    *YAHOO.lock().unwrap() = 404;
    assert_eq!(bars("ZZOUT"), Err("No data found, symbol may be delisted".into()));
    assert!(chartizer_data::dividends("ZZOUT").is_ok_and(|d| d.0.is_empty()), "the outage wasn't kept");
    net::set_transport(None);
    let _ = std::fs::remove_dir_all(dir);
}
