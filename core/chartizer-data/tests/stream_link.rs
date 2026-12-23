//! The rules of a venue's live connection (stream::Link), without a socket.

use chartizer_core::crypto::Venue;
use chartizer_data::stream::{Act, Link};
use std::collections::HashSet;

fn want(v: &[&str]) -> HashSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn opens(a: &[Act]) -> usize {
    a.iter().filter(|a| matches!(a, Act::Open(..))).count()
}

#[test]
fn follows_the_markets() {
    let mut l = Link::new(Venue::Kraken);
    assert_eq!(l.step(&want(&[]), 100.0), (vec![], None), "nothing wanted, nothing opened");
    let (a, next) = l.step(&want(&["BTC/USD"]), 100.0);
    assert!(matches!(a[0], Act::Open("wss://ws.kraken.com/v2")));
    assert!(matches!(&a[1], Act::Send(m) if m.contains("BTC/USD") && m.contains("\"subscribe\"")));
    assert_eq!((a.len(), next), (2, Some(115.0)));
    // Only what changed is sent.
    let (a, _) = l.step(&want(&["ETH/USD"]), 101.0);
    assert!(matches!(&a[0], Act::Send(m) if m.contains("ETH/USD") && m.contains("\"subscribe\"")));
    assert!(matches!(&a[1], Act::Send(m) if m.contains("BTC/USD") && m.contains("\"unsubscribe\"")));
    assert!(l.step(&want(&["ETH/USD"]), 102.0).0.is_empty());
    assert_eq!(l.step(&want(&[]), 103.0), (vec![Act::Close], None));
    // Wanted again: a new socket at once, everything subscribed on it.
    let (a, _) = l.step(&want(&["ETH/USD"]), 104.0);
    assert!(matches!(a[0], Act::Open(_)) && a.len() == 2);
}

#[test]
fn pings_and_drops_a_silent_socket() {
    for (v, ping) in [
        (Venue::Kraken, Some(Act::Ping)),
        (Venue::Binance, Some(Act::Ping)),
        (Venue::Okx, Some(Act::Send("ping".into()))),
        (Venue::Hyperliquid, Some(Act::Send(r#"{"method":"ping"}"#.into()))),
        (Venue::Coinbase, None),
    ] {
        let mut l = Link::new(v);
        let w = want(&["X"]);
        l.step(&w, 0.0);
        assert!(l.step(&w, 14.0).0.is_empty());
        assert_eq!(l.step(&w, 15.0).0, ping.into_iter().collect::<Vec<_>>());
        l.heard(20.0);
        l.step(&w, 45.0);
        assert_eq!(opens(&l.step(&w, 60.0).0), 0, "heard 40 s ago");
        let (a, _) = l.step(&w, 61.0);
        assert_eq!(a[0], Act::Close);
        assert_eq!(opens(&a), 1, "a silent socket is replaced at once");
    }
}

#[test]
fn backs_off() {
    let mut l = Link::new(Venue::Okx);
    let w = want(&["BTC-USDT"]);
    let mut t = 0.0;
    for pause in [1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0] {
        assert_eq!(opens(&l.step(&w, t).0), 1);
        l.failed(t);
        let (a, next) = l.step(&w, t + pause - 0.5);
        assert!(a.is_empty());
        assert_eq!(next, Some(t + pause));
        t += pause;
    }
    // Hearing anything resets the pause.
    l.step(&w, t);
    l.heard(t);
    l.failed(t);
    assert_eq!(l.step(&w, t).1, Some(t + 1.0));
    // Waking up: a new socket now, without the pause.
    l.step(&w, t + 1.0);
    l.drop_socket();
    let (a, _) = l.step(&w, t + 1.1);
    assert_eq!((a[0].clone(), opens(&a)), (Act::Close, 1));
}

/// Live: `cargo test -p chartizer-data --test stream_link -- --ignored`: every venue's socket opens and answers.
#[test]
#[ignore]
fn live() {
    use chartizer_data::socket::{Heard, Socket};
    use chartizer_data::stream::{parse_trades, subscribe_messages, ws_url};
    for (v, id) in [(Venue::Coinbase, "BTC-USD"), (Venue::Kraken, "BTC/USD"), (Venue::Binance, "btcusdt"), (Venue::Okx, "BTC-USDT"), (Venue::Hyperliquid, "BTC")] {
        let mut s = Socket::open(ws_url(v)).unwrap_or_else(|e| panic!("{v:?}: {e}"));
        subscribe_messages(v, &[id.to_string()], true, &mut 0).iter().for_each(|m| s.send(m).unwrap());
        let t = std::time::Instant::now();
        let traded = |h: Heard| matches!(h, Heard::Text(t) if !parse_trades(v, &t).is_empty());
        while !traded(s.read(std::time::Duration::from_secs(1)).unwrap()) {
            assert!(t.elapsed().as_secs() < 30, "{v:?}: no trade");
        }
    }
}
