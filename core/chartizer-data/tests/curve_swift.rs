//! A futures contract's daily closes for the curve as the Swift app read them (recorded in
//! tests/fixtures/curve/swift-answers.json from a verbatim copy, at the time in now.txt): a saved CLF27 answer and odd
//! ones (null and boolean closes, a time that isn't a number, no meta, only a price, expired, a price as text, a bad
//! quote list, no result).

mod common;
use chartizer_data::parse_curve_contract;
use common::{fixture, hex};
use serde_json::{json, Value};

#[test]
fn as_swift_did() {
    let a: Value = serde_json::from_slice(&fixture("curve", "swift-answers.json")).unwrap();
    let now: f64 = String::from_utf8(fixture("curve", "now.txt")).unwrap().trim().parse().unwrap();
    for n in ["live", "nulls", "nometa", "onlymeta", "expired", "strprice", "badquote", "empty"] {
        let v = chartizer_data::net::json(&fixture("curve", &format!("{n}.json"))).unwrap();
        let got = parse_curve_contract(&v, "X", 0.0, now)
            .map(|c| json!({"last": hex(c.last), "closes": c.closes.iter().map(|(t, x)| json!([hex(*t), hex(*x)])).collect::<Vec<_>>()}));
        assert_eq!(got.unwrap_or(Value::Null), a[n], "{n}");
    }
}
