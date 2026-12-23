//! Live quotes: websocket messages per venue, subscriptions, the bad-tick guard and tick flashes (no network).

use chartizer_core::crypto::{Pair, Venue};
use chartizer_data::stream::{self, parse_trades, subscribe_messages, ws_id, Board};
use chartizer_data::Quote;
use std::time::{Duration, Instant};

fn pair(v: Venue, base: &str, quote: &str, rest: &str) -> Pair {
    Pair { venue: v, base: base.into(), quote: quote.into(), rest: rest.into(), perp: false }
}

#[test]
fn venue_ids_and_messages() {
    assert_eq!(ws_id(&pair(Venue::Coinbase, "BTC", "USD", "BTC-USD")), "BTC-USD");
    assert_eq!(ws_id(&pair(Venue::Kraken, "BTC", "USD", "XXBTZUSD")), "BTC/USD");
    assert_eq!(ws_id(&pair(Venue::Binance, "BTC", "USDT", "BTCUSDT")), "btcusdt");
    assert_eq!(ws_id(&pair(Venue::Okx, "BTC", "USDT", "BTC-USDT")), "BTC-USDT");
    let mut id = 1;
    let m = subscribe_messages(Venue::Binance, &["btcusdt".into()], true, &mut id);
    assert_eq!(m, vec![r#"{"id":2,"method":"SUBSCRIBE","params":["btcusdt@trade"]}"#.to_string()]);
    let many: Vec<String> = (0..120).map(|i| format!("C{i}-USD")).collect();
    assert_eq!(subscribe_messages(Venue::Coinbase, &many, true, &mut id).len(), 3);
    assert!(subscribe_messages(Venue::Okx, &["BTC-USDT".into()], false, &mut id)[0].contains("unsubscribe"));

    let ticks = |v: Venue, t: &str| parse_trades(v, t).into_iter().map(|t| (t.id, t.price, t.size)).collect::<Vec<(String, f64, f64)>>();
    assert_eq!(ticks(Venue::Coinbase, r#"{"type":"ticker","product_id":"BTC-USD","price":"64000.5","last_size":"0.01"}"#), vec![("BTC-USD".into(), 64000.5, 0.01)]);
    assert!(ticks(Venue::Coinbase, r#"{"type":"heartbeat","product_id":"BTC-USD"}"#).is_empty());
    assert_eq!(ticks(Venue::Kraken, r#"{"channel":"trade","data":[{"symbol":"BTC/USD","price":64001.1,"qty":0.5}]}"#)[0].1, 64001.1);
    assert_eq!(ticks(Venue::Binance, r#"{"e":"trade","s":"BTCUSDT","p":"64002","q":"1"}"#)[0].0, "btcusdt");
    assert_eq!(ticks(Venue::Okx, r#"{"arg":{},"data":[{"instId":"BTC-USDT","px":"64003","sz":"2"}]}"#)[0].2, 2.0);
    assert!(ticks(Venue::Okx, "pong").is_empty());
    assert!(ticks(Venue::Coinbase, r#"{"type":"ticker","product_id":"BTC-USD","price":"0"}"#).is_empty());
}

#[test]
fn flashes_and_the_bad_tick_guard() {
    let mut b = Board::new();
    let t0 = Instant::now();
    b.set("SPY", Quote { price: 500.0, previous_close: 490.0, ..Default::default() }, t0);
    assert!(b.take_flashes().is_empty(), "the first quote doesn't flash");
    b.set("SPY", Quote { price: 501.0, previous_close: 490.0, ..Default::default() }, t0 + Duration::from_millis(10));
    assert_eq!(b.take_flashes().get("SPY"), Some(&true));
    // At most one per 250 ms.
    b.set("SPY", Quote { price: 500.5, previous_close: 490.0, ..Default::default() }, t0 + Duration::from_millis(100));
    assert!(b.take_flashes().is_empty());
    b.set("SPY", Quote { price: 500.0, previous_close: 490.0, ..Default::default() }, t0 + Duration::from_millis(400));
    assert_eq!(b.take_flashes().get("SPY"), Some(&false));
    // The guard: 12 % for stocks; three agreeing prices in a row get through.
    assert!(b.accept("SPY", 520.0));
    assert!(!b.accept("SPY", 600.0));
    assert!(!b.accept("SPY", 601.0));
    assert!(b.accept("SPY", 600.5));
    // Crypto gets 20 %.
    b.set("COINBASE:BTCUSD", Quote { price: 100.0, previous_close: 100.0, ..Default::default() }, t0);
    assert!(b.accept("COINBASE:BTCUSD", 118.0));
    // Off in settings: no flashes.
    b.flash_enabled = false;
    b.set("SPY", Quote { price: 510.0, previous_close: 490.0, ..Default::default() }, t0 + Duration::from_secs(5));
    assert!(b.take_flashes().is_empty());
}

#[test]
fn demo_ticks_through_poll() {
    stream::set_symbols("", &["DEMO1".into(), "###HEADER".into()], &[], true, true, true);
    stream::inject("DEMO1", 10.0, Some(9.0));
    stream::inject("DEMO1", 10.5, None);
    let p = stream::poll();
    assert_eq!(p["quotes"]["DEMO1"][0], 10.5);
    assert_eq!(p["quotes"]["DEMO1"][1], 9.0);
    assert_eq!(p["flash"]["DEMO1"], "up");
    assert_eq!(p["style"]["up"], "#089981");
    assert!(stream::poll()["flash"].as_object().unwrap().is_empty(), "flashes are read once");
    stream::force_flash("DEMO1", false);
    assert_eq!(stream::poll()["flash"]["DEMO1"], "down");
    // Each window keeps its own symbols live; a minimised one needs none, a closed one is forgotten.
    stream::set_symbols("b", &["DEMO2".into()], &["DEMO3".into()], false, true, true);
    stream::inject("DEMO2", 5.0, None);
    let has = |s: &str| stream::poll()["quotes"][s].is_array();
    assert!(has("DEMO1") && has("DEMO2"));
    stream::set_symbols("b", &["DEMO2".into()], &[], false, false, true);
    assert!(has("DEMO1") && !has("DEMO2"));
    stream::close_window("b");
    assert!(has("DEMO1") && !has("DEMO2"));
}
