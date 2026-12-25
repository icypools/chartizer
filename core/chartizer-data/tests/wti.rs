//! The WTI roll fix as the Swift app did it (recorded in tests/fixtures/wti/swift-answers.json): EIA's page
//! read (a trimmed copy of the saved page plus odd rows), the days near expiry from late 2017 to 2027 every 6 hours,
//! and the fix on three years of made-up CL=F days.

/// They share the cache folder (net.rs set_cache_dir).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

mod common;
use common::{fixture, hex, hexes};
use chartizer_core::Bar;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

fn bar(r: &Value) -> Bar {
    let x: Vec<f64> = r.as_array().unwrap().iter().map(|h| f64::from_bits(u64::from_str_radix(h.as_str().unwrap(), 16).unwrap())).collect();
    Bar { time: x[0], open: x[1], high: x[2], low: x[3], close: x[4], volume: x[5] }
}

#[test]
fn as_swift_did() {
    let _serial = serial();
    let a: Value = serde_json::from_slice(&fixture("wti", "swift-answers.json")).unwrap();
    let c2 = chartizer_data::wti::parse_page(&fixture("wti", "RCLC2D.htm"));
    let got: BTreeMap<String, String> = c2.iter().map(|(k, v)| (k.clone(), hex(*v))).collect();
    let want: BTreeMap<String, String> = serde_json::from_value(a["c2"].clone()).unwrap();
    assert_eq!(got, want);

    let mut near = Vec::new();
    let mut t = 1546318800.0 - 86400.0 * 400.0;
    while t < 1830297600.0 {
        if chartizer_data::wti::near_expiry(t) {
            near.push(hex(t));
        }
        t += 6.0 * 3600.0;
    }
    let want: Vec<String> = serde_json::from_value(a["near"].clone()).unwrap();
    assert_eq!(near, want);

    let input: Vec<Bar> = a["input"].as_array().unwrap().iter().map(bar).collect();
    let fixed = hexes(&chartizer_data::wti::fix_with(&input, &c2));
    let before = hexes(&input);
    let changed: HashMap<String, Vec<String>> =
        (0..fixed.len()).filter(|i| fixed[*i] != before[*i]).map(|i| (i.to_string(), fixed[i].clone())).collect();
    let want: HashMap<String, Vec<String>> = serde_json::from_value(a["changed"].clone()).unwrap();
    assert_eq!(changed, want);
    assert_eq!(hexes(&chartizer_data::wti::fix_with(&input, &HashMap::new())), before);
}

/// Live: `cargo test -p chartizer-data --test wti -- --ignored` (downloads EIA's page into a scratch cache folder).
#[test]
#[ignore]
fn live() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("chartizer-wti-test-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(dir.to_str().unwrap());
    let b = vec![Bar { time: 1587355200.0, open: 18.0, high: 18.0, low: -40.0, close: -37.63, volume: 1.0 }; 2];
    let f = chartizer_data::wti::fix(&b);
    assert!(f[1].close > 0.0, "{:?}", f[1]);
    let _ = std::fs::remove_dir_all(dir);
}
