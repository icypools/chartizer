//! Nikkei 225 and KOSPI 200 index names on every platform: the picks and labels (index.rs, source.rs), Hyperliquid's
//! JP225 / KR200 perpetuals quoted at their mark price (recorded metaAndAssetCtxs and candles, no network), not
//! streamed trade by trade, and the KOSPI 200 cash index from CNBC (recorded answers).

mod common;
use chartizer_core::bars::complete_days;
use chartizer_core::crypto::{Directory, Pair, Venue};
use chartizer_data::{cnbc, hyperliquid as hl, index, source};
use common::{fixture, json};
use serde_json::Value;

fn v(dir: &str, n: &str) -> Value {
    chartizer_data::net::json(&fixture(dir, n)).unwrap()
}

/// One test: the picks are shared state.
#[test]
fn picks_labels_and_undo_text() {
    common::note_markets();
    chartizer_data::crypto::load_feeds("{}");
    assert_eq!(index::effective("JP225"), Some("HYPERLIQUID:JP225USD.P"));
    assert_eq!(index::effective("KR200"), Some("HYPERLIQUID:KR200USD.P"));
    assert_eq!(index::effective("NIKKEI"), None);
    assert_eq!(index::effective("KOSPI"), None);
    assert_eq!(source::label("JP225").as_deref(), Some("Hyperliquid perp (trade.xyz JP225, mark price) · live"));
    assert_eq!(source::label("KR200").as_deref(), Some("Hyperliquid perp (trade.xyz KR200, mark price) · live"));
    let i = index::info("JP225").unwrap();
    assert_eq!((i["index"].as_str(), i["choice"].as_str(), i["automatic"].as_str()), (Some("Nikkei 225"), Some("automatic"), Some("perp")));
    let feeds: Vec<(&str, &str)> = i["feeds"].as_array().unwrap().iter().map(|f| (f["feed"].as_str().unwrap(), f["symbol"].as_str().unwrap())).collect();
    assert_eq!(feeds, [("perp", "HYPERLIQUID:JP225USD.P"), ("futures", "NKD1!"), ("cash", "^N225")]);

    // set_index_feed's prefs text: the pick saved under the name, back to automatic removes it.
    let t = index::set_choice("{}", "jp225", Some("futures")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&t).unwrap()["index.feeds"]["JP225"], "futures");
    assert_eq!(index::effective("JP225"), Some("NKD1!"));
    assert_eq!(source::label("JP225").as_deref(), Some("CME NKD futures · 10-min delayed (Yahoo/CME)"));
    let t = index::set_choice(&t, "JP225", Some("cash")).unwrap();
    assert_eq!(source::label("JP225").as_deref(), Some("Nikkei 225 cash index · 20-min delayed (Yahoo/Osaka)"));
    let t = index::set_choice(&t, "KR200", Some("cash")).unwrap();
    assert_eq!(index::effective("KR200"), Some("^KS200"));
    assert_eq!(source::label("KR200").as_deref(), Some("KOSPI 200 cash index · 20-min delayed (CNBC/KSE)"));
    assert!(index::set_choice(&t, "KR200", Some("futures")).unwrap_err().contains("KOSPI 200 has perp, cash"));
    assert!(index::set_choice(&t, "NIKKEI", Some("perp")).is_err(), "plain NIKKEI has no picker");
    let t = index::set_choice(&t, "JP225", None).unwrap();
    let t = index::set_choice(&t, "KR200", Some("automatic")).unwrap();
    assert!(serde_json::from_str::<Value>(&t).unwrap().get("index.feeds").is_none());
    assert_eq!(index::effective("JP225"), Some("HYPERLIQUID:JP225USD.P"));
    // The plain cash symbols: KOSPI 200 from CNBC, Nikkei and KOSPI Composite from Yahoo as before.
    assert_eq!(source::label("^KS200").as_deref(), Some("CNBC"));
    assert_ne!(source::label("^N225").as_deref(), Some("CNBC"));
    assert_ne!(source::label("KOSPI").as_deref(), Some("CNBC"));
}

#[test]
fn hyperliquid_markets_and_mark_quotes() {
    let mut d = Directory::default();
    common::note_markets();
    d.markets.insert(Venue::Hyperliquid, ["JP225", "KR200", "XYZ100"].map(|b| (format!("{b}/USD.P"), format!("xyz:{b}"))).into());
    let jp = d.resolve("HYPERLIQUID:JP225USD.P").unwrap();
    assert_eq!((jp.rest.as_str(), jp.perp), ("xyz:JP225", true));
    let kr = d.resolve("HYPERLIQUID:KR200USD.P").unwrap();
    assert_eq!(kr.rest, "xyz:KR200");
    // Quoted at the mark price (not the mid of a thin book), polled rather than streamed.
    let ctx = hl::parse_contexts(&v("hyperliquid", "ctx-xyz.json"));
    let q = hl::mark_quote_from(&ctx["xyz:JP225"]).unwrap();
    assert_eq!((q.price, q.previous_close), (58441.0, 58355.0));
    let q = hl::mark_quote_from(&ctx["xyz:KR200"]).unwrap();
    assert_eq!((q.price, q.previous_close), (795.67, 793.3));
    assert_eq!(hl::quote_from(&ctx["xyz:KR200"]).unwrap().price, 795.17, "the mid, as for the other markets");
    let mut no_mark = ctx["xyz:KR200"].clone();
    no_mark.remove("markPx");
    assert_eq!(hl::mark_quote_from(&no_mark).unwrap().price, 795.83, "else the oracle price");
    assert!(!chartizer_data::stream::streams_trades(&jp) && !chartizer_data::stream::streams_trades(&kr));
    let nas = d.resolve("HYPERLIQUID:XYZ100USD.P").unwrap();
    assert!(chartizer_data::stream::streams_trades(&nas));
    let btc = Pair { venue: Venue::Coinbase, base: "BTC".into(), quote: "USD".into(), rest: "BTC-USD".into(), perp: false };
    assert!(chartizer_data::stream::streams_trades(&btc));
    // Bars: Hyperliquid's own candles (last trades; minutes without a trade repeat the last price).
    let b = hl::parse_candles(&v("hyperliquid", "candles-jp225-1h.json")).unwrap();
    assert_eq!(b.len(), 48);
    assert!(b.windows(2).all(|w| w[1].time - w[0].time == 3600.0));
    assert!(b.iter().all(|b| b.low <= b.open.min(b.close) && b.high >= b.open.max(b.close) && b.close > 40_000.0));
}

#[test]
fn kospi200_cash_from_cnbc() {
    let pairs = vec![("^KS200".to_string(), ".KS200".to_string())];
    let q = cnbc::parse_quotes(&json("cnbc", "ks200-quote.json"), &pairs);
    let q = q["^KS200"];
    assert_eq!((q.price, q.previous_close), (761.68, 765.87));
    let (name, exchange, _) = chartizer_core::names::describe("^KS200", chartizer_core::names::now()).unwrap();
    assert_eq!((name.as_str(), exchange.as_deref()), ("KOSPI 200 Index", Some("Korea Stock Exchange")));
    // Thousands separators (KOSPI 200 above 1,000).
    let body = br#"{"FormattedQuoteResult":{"FormattedQuote":[{"symbol":".KS200","last":"1,012.50","previous_day_closing":"1,000.25"}]}}"#;
    let q = cnbc::parse_quotes(&chartizer_data::net::json(body).unwrap(), &pairs)["^KS200"];
    assert_eq!((q.price, q.previous_close), (1012.5, 1000.25));
    let b = cnbc::parse_bars(&json("cnbc", "ks200-1d.json"));
    assert_eq!(b.len(), 30);
    assert!(b.windows(2).all(|w| w[1].time > w[0].time) && b.iter().all(|b| b.close > 500.0 && b.close < 2000.0));
    // The day under way (Seoul's 16 December), which CNBC's daily bars leave out until the close, from its hourly bars.
    let h = cnbc::parse_bars(&json("cnbc", "ks200-1h.json"));
    assert!(h.iter().all(|b| b.time % 3600.0 == 0.0), "on the hour");
    let ny = chrono_tz::America::New_York;
    let d = complete_days(&b, &h, ny);
    assert_eq!(&d[..30], &b[..], "the daily bars as CNBC gives them");
    assert_eq!(d.len(), 31);
    let today = d[30];
    assert_eq!(today.time - b[29].time, 86_400.0, "stamped like CNBC's: midnight New York of the trading day");
    let seoul16: Vec<_> = h.iter().filter(|x| x.time >= 1_797_346_800.0).collect(); // 2026-12-16 00:00 KST
    assert_eq!((today.open, today.close), (seoul16[0].open, seoul16.last().unwrap().close));
    assert_eq!(today.high, seoul16.iter().map(|x| x.high).fold(f64::MIN, f64::max));
    assert_eq!(today.low, seoul16.iter().map(|x| x.low).fold(f64::MAX, f64::min));
    assert_eq!(complete_days(&b, &h[..h.len() - seoul16.len()], ny), b, "nothing after the last day");
}

/// The NKD future is live through a connected broker that carries it, as ES and NQ are (else Yahoo, 10 min late).
#[test]
fn nkd_through_brokers_like_es() {
    use chartizer_data::broker::{broker_symbol, BrokerId};
    let now = chartizer_core::futures::Now::new(1_797_400_000.0, chrono_tz::America::New_York);
    for b in [BrokerId::Etrade, BrokerId::Tastytrade, BrokerId::Schwab, BrokerId::Tradier, BrokerId::Alpaca, BrokerId::Ibkr] {
        assert_eq!(broker_symbol("NKD1!", b, now).is_some(), broker_symbol("ES1!", b, now).is_some(), "{b:?}");
    }
    assert_eq!(broker_symbol("NKD1!", BrokerId::Schwab, now).as_deref(), Some("/NKD"));
}

/// Live: `cargo test -p chartizer-data --test index_asia -- --ignored --nocapture`.
#[test]
#[ignore]
fn live() {
    use chartizer_core::Interval;
    let dir = std::env::temp_dir().join(format!("chartizer-index-asia-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(dir.to_str().unwrap());
    let _ = chartizer_data::crypto::directory();
    for (sym, iv, min) in [
        ("JP225", Interval::H1, 2000),
        ("KR200", Interval::D1, 100),
        ("NKD1!", Interval::D1, 100),
        ("^N225", Interval::D1, 1000),
        ("^KS200", Interval::D1, 1000),
        ("^KS200", Interval::M15, 100),
        ("KOSPI", Interval::D1, 1000),
        ("NIKKEI", Interval::D1, 1000),
    ] {
        let b = chartizer_data::bars(sym, iv, false).unwrap();
        eprintln!("{sym} {iv:?}: {} bars, last {:?}", b.len(), b.last().map(|b| (b.time, b.close)));
        assert!(b.len() >= min, "{sym} {iv:?}");
    }
    let q: std::collections::HashMap<String, chartizer_data::Quote> =
        chartizer_data::quotes(&["JP225".into(), "KR200".into(), "^KS200".into(), "NIKKEI".into(), "KOSPI".into()]).into_iter().collect();
    eprintln!("{q:?}");
    let ctx = hl::context(&Pair { venue: Venue::Hyperliquid, base: "JP225".into(), quote: "USD".into(), rest: "xyz:JP225".into(), perp: true }).unwrap().unwrap();
    assert_eq!(q["JP225"].price, hl::mark_quote_from(&ctx).unwrap().price, "the mark price");
    assert!(q["KR200"].price > 300.0 && q["^KS200"].price > 300.0 && q["NIKKEI"].price > 20_000.0 && q["KOSPI"].price > 1000.0);
    let r = chartizer_data::router::Route { extended: false, brokers: false };
    let q = chartizer_data::router::quotes(&["JP225".into(), "^KS200".into()], r, chrono_tz::America::New_York);
    assert!(q["^KS200"].price > 300.0);
    assert_eq!(chartizer_core::names::describe("^KS200", chartizer_core::names::now()).map(|d| d.0).as_deref(), Some("KOSPI 200 Index"));
    let _ = std::fs::remove_dir_all(dir);
}
