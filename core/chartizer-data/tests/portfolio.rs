//! Portfolio symbols through the data layer, offline: generated bars stand in for the feeds.
use chartizer_core::bars::resample;
use chartizer_core::portfolio::Dividend;
use chartizer_core::portfolios::PortfoliosFile;
use chartizer_core::{Bar, Interval};
use chartizer_data::portfolio::{self, Leaf};
use chartizer_data::{DataError, Quote};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// They share the portfolio book (portfolio.rs).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

const T0: f64 = 1_704_205_800.0; // 2024-01-02 14:30 UTC

/// Hourly bars (6.5 a day, weekdays) growing by `drift` per hour.
fn hourly(start: f64, drift: f64) -> Vec<Bar> {
    let mut out = vec![];
    let mut c = start;
    for day in 0..60 {
        let d0 = T0 + day as f64 * 86_400.0;
        let wd = (day + 2) % 7; // Jan 2 2024 is a Tuesday
        if wd == 6 || wd == 0 {
            continue;
        }
        for h in 0..7 {
            let o = c;
            c *= 1.0 + drift;
            out.push(Bar { time: d0 + h as f64 * 3600.0, open: o, high: o.max(c) * 1.001, low: o.min(c) * 0.999, close: c, volume: 100.0 });
        }
    }
    out
}

struct Fake {
    series: HashMap<String, Vec<Bar>>,
    currencies: HashMap<String, String>,
    dividends: HashMap<String, Vec<Dividend>>,
    calls: AtomicUsize,
}

impl Leaf for Fake {
    fn bars(&self, symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let h = self.series.get(symbol).ok_or_else(|| DataError::BadResponse(format!("unknown {symbol}")))?;
        Ok(if interval == Interval::H1 { h.clone() } else { resample(h, interval, chrono_tz::America::New_York) })
    }
    fn currency(&self, symbol: &str) -> Option<String> {
        self.currencies.get(symbol).cloned()
    }
    fn dividends(&self, symbol: &str) -> Vec<Dividend> {
        self.dividends.get(symbol).cloned().unwrap_or_default()
    }
    // A device in New York, whatever zone the test machine is in.
    fn zone(&self) -> chrono_tz::Tz {
        chrono_tz::America::New_York
    }
}

fn fake() -> Fake {
    let mut series = HashMap::new();
    series.insert("AAA".to_string(), hourly(100.0, 0.001));
    series.insert("BBB".to_string(), hourly(50.0, -0.0005));
    series.insert("EUX".to_string(), hourly(20.0, 0.0));
    series.insert("FX:EURUSD".to_string(), hourly(1.10, 0.0));
    series.insert("LSE".to_string(), hourly(250.0, 0.0)); // pence
    let currencies = [("AAA", "USD"), ("BBB", "USD"), ("EUX", "EUR"), ("LSE", "GBp")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let mut dividends = HashMap::new();
    dividends.insert("AAA".to_string(), vec![Dividend { time: T0 + 10.0 * 86_400.0, value: Some(1.0) }]);
    Fake { series, currencies, dividends, calls: AtomicUsize::new(0) }
}

fn file(id: &str, name: &str, holdings: serde_json::Value, extra: serde_json::Value) -> PortfoliosFile {
    let mut p = json!({"id": id, "name": name, "holdings": holdings, "start": "2024-01-01T00:00:00Z", "startValue": 10000,
        "rebalance": "never", "dividends": false, "base": "USD"});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    PortfoliosFile::parse(&json!([p]).to_string())
}

fn h(sym: &str, w: f64, short: bool) -> serde_json::Value {
    json!({"id": format!("00000000-0000-4000-8000-{:012}", w as u64), "symbol": sym, "weight": w, "short": short})
}

#[test]
fn daily_longer_and_intraday_agree() {
    let _serial = serial();
    let f = file("A0000000-0000-4000-8000-000000000001", "Sixty Forty", json!([h("AAA", 60.0, false), h("BBB", 40.0, false)]), json!({}));
    let p = &f.portfolios[0];
    let leaf = fake();
    let d = portfolio::series(p, Interval::D1, &leaf).unwrap();
    assert!(d.bars.len() > 30);
    assert_eq!(d.bars[0].open, 10_000.0);
    // Cached: no new fetches for the same portfolio within a minute.
    let n = leaf.calls.load(Ordering::SeqCst);
    let d2 = portfolio::series(p, Interval::D1, &leaf).unwrap();
    assert_eq!((d2.bars.len(), leaf.calls.load(Ordering::SeqCst)), (d.bars.len(), n));
    assert_eq!(portfolio::result(p).map(|r| r.bars.len()), Some(d.bars.len()));
    // Weekly from the daily series: same last close.
    let w = portfolio::series(p, Interval::W1, &leaf).unwrap();
    assert!(w.bars.len() < d.bars.len());
    assert_eq!(w.bars.last().unwrap().close, d.bars.last().unwrap().close);
    // Hourly resumes from the day before: each day's last hour closes where the daily bar does.
    let hr = portfolio::series(p, Interval::H1, &leaf).unwrap();
    assert!(hr.bars.len() > d.bars.len() * 5);
    let tz = chrono_tz::America::New_York;
    let day = |t: f64| chartizer_core::expr::bucket(t, Interval::D1, tz);
    let mut checked = 0;
    for db in d.bars.iter().skip(1) {
        if let Some(last) = hr.bars.iter().rev().find(|b| day(b.time) == day(db.time)) {
            assert!((last.close - db.close).abs() < 1e-6 * db.close, "{} vs {}", last.close, db.close);
            checked += 1;
        }
    }
    assert!(checked > 30);
    // A change to the portfolio is a new series.
    let mut g = f.clone();
    g.portfolios[0].start_value = 20_000.0;
    assert!(portfolio::result(&g.portfolios[0]).is_none());
    assert_eq!(portfolio::series(&g.portfolios[0], Interval::D1, &leaf).unwrap().bars[0].open, 20_000.0);
}

#[test]
fn currencies_dividends_and_shorts() {
    let _serial = serial();
    let leaf = fake();
    // A EUR holding in a USD portfolio is converted at the FX rate (1.10): its shares are bought at 22 USD.
    let f = file("A0000000-0000-4000-8000-000000000002", "Euro", json!([h("EUX", 50.0, false)]), json!({}));
    let r = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap();
    assert!((r.shares[0] - 5000.0 / 22.0).abs() < 1e-9);
    assert_eq!(r.fx_rates[0], 1.10);
    // Pence in a GBP portfolio: 250p = 2.50 GBP.
    let f = file("A0000000-0000-4000-8000-000000000003", "Pence", json!([h("LSE", 100.0, false)]), json!({"base": "GBP"}));
    let r = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap();
    assert!((r.shares[0] - 10_000.0 / 2.5).abs() < 1e-9);
    // A short gains what its price loses; dividends are paid into cash.
    let f = file("A0000000-0000-4000-8000-000000000004", "Hedged", json!([h("AAA", 80.0, false), h("BBB", 20.0, true)]), json!({"dividends": true}));
    let r = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap();
    assert!(r.pnl[1] > 0.0, "BBB fell");
    let no_div = file("A0000000-0000-4000-8000-000000000005", "Hedged2", json!([h("AAA", 80.0, false), h("BBB", 20.0, true)]), json!({}));
    let r0 = portfolio::series(&no_div.portfolios[0], Interval::D1, &leaf).unwrap();
    let paid = r.cash - r0.cash;
    assert!((paid - r.shares[0] * 1.0).abs() < 1e-9, "{paid}");
}

#[test]
fn errors() {
    let _serial = serial();
    let leaf = fake();
    let f = file("A0000000-0000-4000-8000-000000000006", "Broken", json!([h("AAA", 120.0, false)]), json!({}));
    let e = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap_err();
    assert_eq!(e.to_string(), "Longs add up to more than 100 % (no leverage).");
    let f = file("A0000000-0000-4000-8000-000000000007", "Missing", json!([h("ZZZ", 50.0, false)]), json!({}));
    let e = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap_err();
    assert!(e.to_string().starts_with("No data for ZZZ in Missing"), "{e}");
    // Unknown portfolio symbols fail without touching the network.
    assert_eq!(chartizer_data::bars("PF:NOT_SAVED_ANYWHERE", Interval::D1, false).unwrap_err().to_string(), "No portfolio called NOT_SAVED_ANYWHERE");
}

#[test]
fn book_and_quotes() {
    let _serial = serial();
    let leaf = fake();
    let f = file("A0000000-0000-4000-8000-000000000008", "Quoted", json!([h("AAA", 60.0, false), h("BBB", 30.0, true)]), json!({}));
    chartizer_data::set_portfolios(&f);
    assert_eq!(portfolio::portfolio("pf:quoted").map(|p| p.id), Some("A0000000-0000-4000-8000-000000000008".into()));
    assert!(portfolio::portfolio("PFGEO:QUOTED").is_some());
    let r = portfolio::series(&f.portfolios[0], Interval::D1, &leaf).unwrap();
    let last = |s: &str| *leaf.series[s].last().unwrap();
    let q: HashMap<String, Quote> = [("AAA", 1.0), ("BBB", 1.0)]
        .iter()
        .map(|(s, _)| (s.to_string(), Quote { price: last(s).close, previous_close: last(s).open, ..Default::default() }))
        .collect();
    let v = portfolio::quote("PF:QUOTED", &q, &leaf).unwrap();
    assert!((v.price - r.bars.last().unwrap().close).abs() < 1e-6);
    assert!(portfolio::quote("PFGEO:QUOTED", &q, &leaf).is_none());
    // Missing a holding's quote: no value.
    assert!(portfolio::quote("PF:QUOTED", &HashMap::new(), &leaf).is_none());
}
