//! Deribit's DVOL pages read as the Swift app read them (DeribitDVOLProvider, recorded in
//! tests/fixtures/dvol/swift-answers.json from saved daily and minute pages and a few odd ones).

mod common;
use common::{fixture, hex, hexes, json};
use serde_json::Value;

#[test]
fn reads_as_swift_did() {
    let answers: Value = serde_json::from_slice(&fixture("dvol", "swift-answers.json")).unwrap();
    for name in ["1d.json", "60.json", "edge.json", "edge-mixed.json", "edge-nores.json"] {
        let (bars, cont) = chartizer_data::dvol::parse_page(&json("dvol", name));
        let want: Vec<Vec<String>> = serde_json::from_value(answers[name]["bars"].clone()).unwrap();
        assert_eq!(hexes(&bars), want, "{name}");
        assert_eq!(cont.map(hex), answers[name]["continuation"].as_str().map(String::from), "{name}");
    }
}

/// Live: `cargo test -p chartizer-data --test dvol -- --ignored`.
#[test]
#[ignore]
fn live() {
    use chartizer_core::Interval;
    assert!(chartizer_data::dvol::bars("DVOL", Interval::D1).unwrap().len() > 1000);
    assert!(chartizer_data::dvol::bars("ETHDVOL", Interval::M5).unwrap().len() > 1000);
    assert!(chartizer_data::dvol::quote("DERIBIT:DVOL").unwrap().price > 0.0);
}
