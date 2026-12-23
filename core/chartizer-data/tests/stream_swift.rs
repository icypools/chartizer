//! Websocket subscriptions and trade messages as CryptoStream.swift built and read them (recorded in
//! tests/fixtures/stream/swift-answers.json from verbatim copies of VenueSocket's code): every venue's trade shapes,
//! odd messages (no time, a time without fractional seconds, Feb 30, numbers as strings or booleans, bad rows), and
//! subscribe / unsubscribe messages in chunks of 50.

mod common;
use chartizer_core::crypto::Venue;
use chartizer_data::stream::{parse_trades, subscribe_messages};
use common::{fixture, hex};
use serde_json::{json, Value};

#[test]
fn as_swift_did() {
    let a: Value = serde_json::from_slice(&fixture("stream", "swift-answers.json")).unwrap();
    let msgs: Value = serde_json::from_slice(&fixture("stream", "messages.json")).unwrap();
    for v in Venue::ALL {
        let got: Vec<Value> = msgs[v.code()]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let t = parse_trades(v, m.as_str().unwrap());
                json!(t.iter().map(|t| json!([format!("{}:{}", v.code(), t.id), hex(t.price), hex(t.size), t.time.map(hex).unwrap_or_else(|| "now".into())])).collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(Value::Array(got), a[format!("ticks.{}", v.code())], "{v:?}");
        let ids: Vec<String> = (0..57).map(|i| format!("M{i}")).collect();
        let mut next = 1u64;
        let mut sent: Vec<Value> = subscribe_messages(v, &ids, true, &mut next).iter().map(|m| serde_json::from_str(m).unwrap()).collect();
        sent.extend(subscribe_messages(v, &["A".into(), "B".into()], false, &mut next).iter().map(|m| serde_json::from_str::<Value>(m).unwrap()));
        assert_eq!(Value::Array(sent), a[format!("sub.{}", v.code())], "{v:?}");
        assert_eq!(json!(next), a[format!("nextID.{}", v.code())]);
    }
}

/// The bad-tick guard as Store.acceptPrice decided (tests/fixtures/stream/guard-swift-answers.json, from a verbatim
/// copy of it): per price, taken or not and how many are held back. The reference is the chart's last close for the
/// charted symbol ("C:BTC" there), else the symbol's quote; "C:" symbols count as crypto.
#[test]
fn tick_guard_as_swift_did() {
    let a: Value = serde_json::from_slice(&fixture("stream", "guard-swift-answers.json")).unwrap();
    let seqs: [(&str, Option<f64>, Option<f64>, Vec<f64>); 6] = [
        ("C:BTC", Some(100.0), None, vec![100.0, 119.0, 121.0, 150.0, 151.0, 152.0, 150.0, 0.0, -1.0, f64::INFINITY, f64::NAN, 125.0, 126.5, 124.0, 125.0, 125.1]),
        ("AAPL", None, Some(200.0), vec![200.0, 223.0, 225.0, 300.0, 305.0, 300.5, 301.0, 200.0, 176.0, 175.0]),
        ("C:ETH", None, None, vec![5.0, 50.0]),
        ("X", None, Some(0.0), vec![7.0]),
        ("Y", None, Some(f64::NAN), vec![7.0]),
        ("C:BTC", Some(50.0), Some(999.0), vec![61.0, 59.0, 61.1, 61.2]),
    ];
    for (k, (s, bar_close, quote, ps)) in seqs.into_iter().enumerate() {
        let reference = if s == "C:BTC" { bar_close.or(quote) } else { quote };
        let mut held = vec![];
        let mut row = vec![json!(s)];
        for p in ps {
            let ok = chartizer_data::stream::tick_guard(p, reference, s.starts_with("C:"), &mut held);
            row.push(json!([ok, held.len()]));
        }
        assert_eq!(Value::Array(row), a[k], "{s}");
    }
}
