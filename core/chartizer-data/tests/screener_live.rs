//! The screener against Yahoo, live: `cargo test -p chartizer-data --test screener_live -- --ignored --nocapture`.
use chartizer_core::screener::{builtin, Screen};
use serde_json::json;

fn show(s: &Screen, list: Option<&[String]>) -> serde_json::Value {
    let t0 = std::time::Instant::now();
    let t = chartizer_data::screener::run(s, list, 8, false).unwrap_or_else(|e| panic!("{}: {e:?}", s.name));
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
    // Baskets: every member quoted (BRK.B among them), the technical filters on weekly and hourly bars.
    let sp = Screen::parse(&json!({"name": "S&P", "universe": "sp500", "filters": [{"field": "market_cap", "min": "1B"}], "sort": "market_cap"})).unwrap();
    let t = show(&sp, None);
    assert!(t["matched"].as_u64().unwrap() > 480, "{}", t["matched"]);
    let fin = Screen::parse(&json!({"name": "Financials", "universe": "XLF", "filters": [{"field": "price", "min": 1}], "sort": "market_cap"})).unwrap();
    assert!(show(&fin, None)["symbols"].as_array().unwrap().iter().any(|s| s == "BRK.B"));
    for tf in ["1w", "1h"] {
        let s = Screen::parse(&json!({"name": tf, "universe": "nasdaq100", "timeframe": tf, "filters": [{"field": "vs_sma50", "min": 0}, {"field": "rsi", "min": 50}, {"field": "perf_1m", "min": -50}], "sort": "rsi"})).unwrap();
        let t = show(&s, None);
        assert!(t["count"].as_u64().unwrap() > 0);
    }
    // Quarterly and yearly bars: long averages exist only for the stocks listed long enough.
    for (tf, avg) in [("1q", "vs_sma50"), ("1y", "vs_sma20")] {
        let s = Screen::parse(&json!({"name": tf, "universe": "nasdaq100", "timeframe": tf, "filters": [{"field": avg, "min": -90}, {"field": "rsi", "min": 1}], "sort": avg})).unwrap();
        let t = show(&s, None);
        let n = t["matched"].as_u64().unwrap();
        assert!(n > 20 && n < 101, "{tf}: {n}");
    }
    let h = chartizer_data::screener::basket_holdings("xle", false).unwrap();
    let hs = h["holdings"].as_array().unwrap();
    println!("\n== {} {:?}", h["name"], hs.iter().take(5).collect::<Vec<_>>());
    let total: f64 = hs.iter().map(|x| x["weight"].as_f64().unwrap()).sum();
    assert!(hs.len() > 15 && total > 99.0 && total <= 100.0 && hs[0]["symbol"] == "XOM", "{total}");
}
