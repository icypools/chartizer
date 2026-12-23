//! CNBC's answers read as the Swift app read them (CNBCProvider, recorded in tests/fixtures/cnbc/swift-answers.json
//! from saved bars and quote answers and a few odd ones: numbers as strings or booleans, NaN, a missing field, a list
//! with a non-object, a single quote object).

mod common;
use common::{fixture, hex, hexes, json};
use serde_json::Value;
use std::collections::BTreeMap;

#[test]
fn reads_as_swift_did() {
    let answers: Value = serde_json::from_slice(&fixture("cnbc", "swift-answers.json")).unwrap();
    for name in ["1d.json", "5m.json", "edge-bars.json", "edge-bars-mixed.json"] {
        let want: Vec<Vec<String>> = serde_json::from_value(answers[name].clone()).unwrap();
        assert_eq!(hexes(&chartizer_data::cnbc::parse_bars(&json("cnbc", name))), want, "{name}");
    }
    let pairs: Vec<(String, String)> = [("US10Y", "US10Y"), ("TVC:US10Y", "US10Y"), ("DE10Y", "DE10Y-DE"), ("US02Y", "US2Y"), ("US05Y", "US5Y"), ("US07Y", "US7Y"), ("US30Y", "US30Y")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    for name in ["quote.json", "edge-quote.json", "edge-quote-single.json"] {
        let want: BTreeMap<String, Vec<String>> = serde_json::from_value(answers[name].clone()).unwrap();
        let got: BTreeMap<String, Vec<String>> = chartizer_data::cnbc::parse_quotes(&json("cnbc", name), &pairs)
            .into_iter()
            .map(|(k, q)| (k, vec![hex(q.price), hex(q.previous_close)]))
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

/// Live: `cargo test -p chartizer-data --test cnbc -- --ignored`.
#[test]
#[ignore]
fn live() {
    use chartizer_core::Interval;
    assert!(chartizer_data::cnbc::bars("US10Y", Interval::D1).unwrap().len() > 5000);
    assert!(!chartizer_data::cnbc::bars("DE10Y", Interval::M15).unwrap().is_empty());
    assert!(chartizer_data::cnbc::quotes(&["US10Y".into()]).contains_key("US10Y"));
}
