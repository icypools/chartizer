//! Crypto market caps as the Swift app computed them (recorded in tests/fixtures/cap/
//! swift-answers.json): CoinMarketCap's history and latest answers (saved, trimmed, plus odd rows: ISO dates with
//! offsets, rolled-over days, numbers as strings and booleans), DefiLlama's supply, CoinGecko's top coins, and every
//! series' points and quote from them, with and without the live inputs.

/// They share the cache folder (net.rs set_cache_dir).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

mod common;
use chartizer_data::cap::{self, Inputs, G, P};
use common::{fixture, hex};
use serde_json::Value;

fn f(dir: &str) -> Vec<u8> {
    fixture("cap", dir)
}

fn gs(g: &[G]) -> Vec<Vec<String>> {
    g.iter().map(|x| [x.t, x.total, x.btc_d, x.eth_d].iter().map(|v| hex(*v)).collect()).collect()
}

fn ps(p: &[P]) -> Vec<Vec<String>> {
    p.iter().map(|x| vec![hex(x.t), hex(x.v)]).collect()
}

fn want(a: &Value, k: &str) -> Value {
    assert!(!a[k].is_null() || k.starts_with("gecko"), "no answer {k}");
    a[k].clone()
}

#[test]
fn as_swift_did() {
    let _serial = serial();
    let a: Value = serde_json::from_slice(&f("swift-answers.json")).unwrap();
    let now = f64::from_bits(u64::from_str_radix(a["now"].as_str().unwrap(), 16).unwrap());
    for n in ["cmc-1d.json", "cmc-5m.json", "cmc-edge.json"] {
        assert_eq!(serde_json::json!(gs(&cap::parse_cmc(&f(n)))), want(&a, &format!("cmc:{n}")), "{n}");
    }
    for n in ["cmc-latest.json", "latest-edge.json"] {
        let l = cap::parse_latest(&f(n), now).unwrap();
        let prev: Vec<String> = [l.prev_total, l.prev_btc_d, l.prev_eth_d].iter().map(|x| x.map(hex).unwrap_or("none".into())).collect();
        assert_eq!(serde_json::json!([gs(&[l.g])[0].clone(), prev]), want(&a, &format!("latest:{n}")), "{n}");
    }
    for n in ["llama-1.json", "llama-edge.json"] {
        assert_eq!(serde_json::json!(ps(&cap::parse_stable(&f(n)))), want(&a, &format!("stable:{n}")), "{n}");
    }
    for (m, g) in [("cg-markets.json", "cg-global.json"), ("cg-markets-edge.json", "cg-global.json"), ("cg-markets-edge.json", "latest-edge.json")] {
        let got = cap::parse_gecko(&f(m), &f(g)).map(|x| {
            serde_json::json!({"top": x.top.iter().map(|(s, c)| vec![s.clone(), hex(*c)]).collect::<Vec<_>>(), "total": hex(x.total)})
        });
        assert_eq!(got.unwrap_or(Value::Null), a[format!("gecko:{m}+{g}")], "{m}+{g}");
    }

    let daily = cap::dedupe([cap::parse_cmc(&f("cmc-1d.json")), cap::parse_cmc(&f("cmc-edge.json"))].concat());
    let intra = cap::dedupe(cap::parse_cmc(&f("cmc-5m.json")));
    let latest = cap::parse_latest(&f("cmc-latest.json"), now);
    let usdt = cap::parse_stable(&f("llama-1.json"));
    let usdc = cap::parse_stable(&f("llama-edge.json"));
    let gecko = cap::parse_gecko(&f("cg-markets.json"), &f("cg-global.json"));
    let recorded = cap::parse_recorded(&serde_json::from_slice(&f("others-recorded.json")).unwrap());
    let series = want(&a, "series");
    let mut checked = 0;
    for full in [true, false] {
        for s in ["TOTAL", "TOTAL2", "TOTAL3", "OTHERS", "BTC.D", "ETH.D", "USDT.D", "USDC.D", "OTHERS.D", "BTC", "ETH", "USDT", "USDC"] {
            let gk = if full { gecko.clone() } else { None };
            let inputs = |intraday: bool| Inputs {
                global: if intraday { intra.clone() } else { daily.clone() },
                daily: daily.clone(),
                latest: if full { latest } else { None },
                stable: if s.starts_with("USDT") { usdt.clone() } else { usdc.clone() },
                others: cap::others_with(if full { recorded.clone() } else { vec![] }, gk.as_ref().map(|g| cap::others_now(g).0), now),
                gecko: gk.clone(),
            };
            let name = if full { "full" } else { "bare" };
            for (m, intraday) in [("d", false), ("5", true)] {
                let got = ps(&cap::points_from(s, &inputs(intraday), now));
                assert_eq!(serde_json::json!(got), series[&format!("{name}|{s}|{m}")], "{name} {s} {m}");
                checked += 1;
            }
            let q = cap::quote_from(s, &inputs(false), now).map(|q| serde_json::json!([hex(q.price), hex(q.previous_close)]));
            assert_eq!(q.unwrap_or(Value::Null), series[&format!("{name}|{s}|quote")], "{name} {s} quote");
        }
    }
    assert_eq!(checked, 52);
}

#[test]
fn iso_dates() {
    let _serial = serial();
    use chartizer_data::net::iso8601_ms;
    assert_eq!(iso8601_ms("2020-01-01T00:00:00.000Z"), Some(1577836800.0));
    assert_eq!(iso8601_ms("2020-01-01T00:00:00Z"), None);
    assert_eq!(iso8601_ms("2020-01-01T00:00:00.000"), None);
    assert_eq!(iso8601_ms("2020-01-01 00:00:00.000Z"), None);
}

/// Live: `cargo test -p chartizer-data --test cap -- --ignored` (CoinMarketCap, DefiLlama and CoinGecko).
#[test]
#[ignore]
fn live() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("cz-cap-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(dir.to_str().unwrap());
    let t = chartizer_data::cap::bars("CRYPTOCAP:TOTAL", chartizer_core::Interval::D1).unwrap();
    assert!(t.len() > 4000, "{}", t.len());
    assert!(chartizer_data::cap::bars("CRYPTOCAP:BTC.D", chartizer_core::Interval::H1).unwrap().len() > 1000);
    assert!(chartizer_data::cap::bars("CRYPTOCAP:USDT.D", chartizer_core::Interval::D1).unwrap().len() > 1500);
    let q = chartizer_data::cap::quote("CRYPTOCAP:OTHERS").unwrap();
    assert!(q.price > 1e10);
    let _ = std::fs::remove_dir_all(dir);
}
