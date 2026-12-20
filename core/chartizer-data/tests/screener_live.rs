//! The screener against Yahoo, live: `cargo test -p chartizer-data --test screener_live -- --ignored --nocapture`.
use chartizer_core::screener::{builtin, Screen};
use serde_json::json;

fn show(s: &Screen, list: Option<&[String]>) -> serde_json::Value {
    let t0 = std::time::Instant::now();
    let t = chartizer_data::screener::run(s, list, 8).unwrap_or_else(|e| panic!("{}: {e:?}", s.name));
    println!("\n== {} ({}) {:.1}s matched {} notes {:?}", s.name, s.summary(), t0.elapsed().as_secs_f64(), t["matched"], t["notes"]);
    println!("   {:?}", t["columns"].as_array().unwrap().iter().map(|c| c["label"].as_str().unwrap()).collect::<Vec<_>>());
    for r in t["rows"].as_array().unwrap() {
        println!("   {:8} {:28.28} {:?}", r["symbol"].as_str().unwrap(), r["name"].as_str().unwrap(), r["cells"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()).collect::<Vec<_>>());
    }
    t
}

#[test]
#[ignore]
fn screens_live() {
    for s in builtin() {
        let t = show(&s, None);
        assert!(t["rows"].as_array().is_some());
    }
    let etf = Screen::parse(&json!({"name": "ETFs", "universe": "us_etfs", "filters": [{"field": "volume", "min": "5M"}], "sort": "change"})).unwrap();
    assert!(show(&etf, None)["count"].as_u64().unwrap() > 0);
    let list: Vec<String> = ["AAPL", "###TECH", "MSFT", "BTCUSD", "ES1!", "PF:MINE", "NVDA", "^GSPC"].iter().map(|s| s.to_string()).collect();
    let wl = Screen::parse(&json!({"name": "List", "universe": "watchlist:Main", "filters": [{"field": "price", "min": 1}, {"field": "rsi", "min": 0}], "sort": "rsi"})).unwrap();
    let t = show(&wl, Some(&list));
    assert!(t["symbols"].as_array().unwrap().iter().any(|s| s == "AAPL"));
}
