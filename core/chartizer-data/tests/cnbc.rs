//! CNBC's answers read as the Swift app read them (recorded in tests/fixtures/cnbc/swift-answers.json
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

/// CNBC down: a yield Yahoo has takes Yahoo's quote and bars, one it doesn't have stays without, and the label and the
/// badge say what served. CNBC back: it serves again.
#[test]
fn a_yield_has_its_backup_and_says_so() {
    use chartizer_core::{exchanges, Interval::D1};
    use chartizer_data::{broker, index::feed_delay, net, pace, router, source::label};
    use std::sync::{Arc, Mutex};
    let r = router::Route { extended: false, brokers: true };
    let ny = chrono_tz::America::New_York;
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let answer = |cnbc: bool| {
        let (seen, tnx, quote, days) = (seen.clone(), fixture("yahoo-quotes", "gspc.json"), fixture("cnbc", "quote.json"), fixture("cnbc", "1d.json"));
        net::set_transport(Some(Box::new(move |q: &net::Request| {
            seen.lock().unwrap().push(q.url.to_string());
            match q.url {
                u if u.contains("finance.yahoo.com/v8/finance/chart/%5ETNX") => Ok((200, tnx.clone()).into()),
                u if cnbc && u.contains("quote.cnbc.com") => Ok((200, quote.clone()).into()),
                u if cnbc && u.contains("ts-api.cnbc.com") => Ok((200, days.clone()).into()),
                u if u.contains("cnbc.com") => Ok((403, b"Access Denied".to_vec()).into()),
                u => Err(format!("offline: {u}")),
            }
        })));
    };
    exchanges::note("^TNX", exchanges::Market { minutes: Some(15), name: "Cboe".into(), ..Default::default() });
    let syms = ["US10Y".to_string(), "ES10Y".to_string()];
    let says = |s: &str| label(s).unwrap();
    assert_eq!((says("US10Y"), feed_delay("US10Y")), ("CNBC".into(), None), "nothing served yet");

    answer(false);
    let yahoo = router::quotes(&syms, r, ny);
    assert!(yahoo.contains_key("US10Y") && !yahoo.contains_key("ES10Y"), "{yahoo:?}");
    assert!(says("US10Y").starts_with("Yahoo") && says("US10Y").ends_with("CNBC history"), "{}", says("US10Y"));
    assert!(!router::bars("US10Y", D1, r, ny).unwrap().is_empty());
    assert!(says("US10Y").starts_with("Yahoo") && !says("US10Y").contains("CNBC"), "{}", says("US10Y"));
    assert!(feed_delay("US10Y").unwrap().tooltip().contains("Yahoo"));
    assert!(pace::hours("US10Y").is_none(), "Yahoo's shorter day isn't the yield's: CNBC is asked again at once");
    assert!(router::bars("ES10Y", D1, r, ny).unwrap_err().to_string().contains("403"));
    assert!(!seen.lock().unwrap().iter().any(|u| u.contains("yahoo") && u.contains("ES10Y")), "Yahoo has no such yield");

    answer(true);
    assert_ne!(router::quotes(&syms, r, ny)["US10Y"].price, yahoo["US10Y"].price);
    assert_eq!(says("US10Y"), "CNBC · Yahoo history");
    assert!(!router::bars("US10Y", D1, r, ny).unwrap().is_empty());
    assert_eq!((says("US10Y"), feed_delay("US10Y")), ("CNBC".into(), None));
    assert!(!broker::quoted_by_broker("US10Y"), "asked as often as a free feed");
    net::set_transport(None);
}
