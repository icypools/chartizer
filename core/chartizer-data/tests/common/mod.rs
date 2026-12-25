//! Helpers for the tests that compare with recorded Swift answers (tests/fixtures/<source>/swift-answers.json).
#![allow(dead_code)]

use chartizer_core::Bar;

pub fn fixture(dir: &str, name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{dir}/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

pub fn text(dir: &str, name: &str) -> String {
    String::from_utf8(fixture(dir, name)).unwrap()
}

/// A recorded answer read as the feeds read one; null when it isn't JSON.
pub fn json(dir: &str, name: &str) -> serde_json::Value {
    chartizer_data::net::json(&fixture(dir, name)).unwrap_or_default()
}

pub fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

/// Bars as the recorded answers hold them: time, open, high, low, close, volume as bit patterns.
pub fn hexes(b: &[Bar]) -> Vec<Vec<String>> {
    b.iter().map(|b| [b.time, b.open, b.high, b.low, b.close, b.volume].iter().map(|x| hex(*x)).collect()).collect()
}

/// Tells the core what the feeds would have of the index names' markets: the perpetuals Hyperliquid lists (the thin ones
/// quoted at their mark price) and how late the futures and cash indices are at Yahoo.
pub fn note_markets() {
    use chartizer_core::exchanges::{note, Market};
    chartizer_core::symbols::note_hip3(chartizer_data::hyperliquid::parse_hip3(&json("hyperliquid", "hip3.json")));
    for (key, minutes, exchange) in [("^N225", 20, "Osaka"), ("^KS11", 20, "KSE"), ("^KS200", 20, "KSE"), (".CME", 10, "CME")] {
        note(key, Market { minutes: Some(minutes), name: exchange.into(), ..Default::default() });
    }
}

/// When a future's 15-minute bars that traded began (yahoo/futures-hours.json: [the first quarter hour, how many in a
/// row]).
pub fn quarter_hours(root: &str) -> Vec<f64> {
    let runs: Vec<(u64, u64)> = serde_json::from_value(json("yahoo", "futures-hours.json")[root].clone()).unwrap();
    runs.into_iter().flat_map(|(from, n)| from..from + n).map(|q| q as f64 * 900.0).collect()
}
