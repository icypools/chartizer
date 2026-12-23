mod common;
use chartizer_core::expr::{self, Expr};
use chartizer_core::{bars as b, Bar, Interval};
use common::*;
use std::collections::HashMap;

fn same_bars(tag: &str, got: &[Bar], want: &[Bar]) {
    assert_eq!(got.len(), want.len(), "{tag}: count");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let eq = |a: f64, b: f64| (a.is_nan() && b.is_nan()) || a == b;
        assert!(
            eq(g.time, w.time) && eq(g.open, w.open) && eq(g.high, w.high) && eq(g.low, w.low) && eq(g.close, w.close) && eq(g.volume, w.volume),
            "{tag}[{i}]: got {g:?}, Swift {w:?}"
        );
    }
}

/// "(/ AAPL COST)".
fn tree(e: &Expr, num: &dyn Fn(f64) -> String) -> String {
    match e {
        Expr::Num(n) => num(*n),
        Expr::Sym(s) => s.clone(),
        Expr::Neg(e) => format!("(- {})", tree(e, num)),
        Expr::Bin(c, a, b) => format!("({c} {} {})", tree(a, num), tree(b, num)),
    }
}

#[test]
fn bars_and_formulas_match_swift() {
    let g = golden("bars.json");
    let series = |n: &str| bars(&g["series"][n]);
    let inputs: HashMap<&str, Vec<Bar>> = [
        ("messy", bars(&g["messy"])),
        ("flat", bars(&g["flat"])),
        ("short", bars(&g["messy"]).into_iter().take(15).collect()),
        ("main", bars(&golden("studies.json")["series"]["main"])),
    ]
    .into_iter()
    .collect();
    for c in g["cleans"].as_array().unwrap() {
        let name = c["input"].as_str().unwrap();
        let (d, s) = (c["despike"].as_bool().unwrap(), c["snapshots"].as_bool().unwrap());
        same_bars(&format!("clean {name} despike {d} snapshots {s}"), &b::clean(&inputs[name], d, s), &bars(&c["out"]));
    }
    for r in g["resamples"].as_array().unwrap() {
        let name = r["series"].as_str().unwrap();
        let iv = Interval::from_name(r["interval"].as_str().unwrap()).unwrap();
        let tz: chrono_tz::Tz = r["tz"].as_str().unwrap().parse().unwrap();
        same_bars(&format!("resample {name} {} {tz}", iv.name()), &b::resample(&series(name), iv, tz), &bars(&r["out"]));
    }
    let samples: Vec<(f64, f64)> = g["samples"].as_array().unwrap().iter().map(|p| (num(&p[0]), num(&p[1]))).collect();
    same_bars("candles_from_samples", &b::candles_from_samples(&samples), &bars(&g["from_samples"]));
    for a in g["aggregates"].as_array().unwrap() {
        let size = a["size"].as_u64().unwrap() as usize;
        same_bars(&format!("aggregate {size}"), &b::aggregate(&series("hourly"), size), &bars(&a["out"]));
    }

    let values: HashMap<&str, f64> = [
        ("AAPL", 200.0), ("COST", 800.0), ("NVDA", 130.0), ("AMD", 110.0), ("SPY", 600.0), ("QQQ", 500.0), ("BTC-USD", 60000.0),
        ("ETH-USD", 3000.0), ("BRK-B", 450.0), ("ES1!", 6000.0), ("NQ1!", 21000.0), ("^GSPC", 6000.0), ("^IXIC", 19000.0),
        ("EURUSD=X", 1.08), ("COINBASE:BTCUSD", 61000.0), ("COINBASE:ETHUSD", 3100.0), ("A", 3.0), ("B", 5.0), ("C", 7.0),
        ("D", 11.0), ("E", 13.0), ("X", 2.0), ("X_Y", 9.0), ("Z", 4.0),
    ]
    .into_iter()
    .collect();
    let hex = |x: f64| format!("{:016x}", x.to_bits());
    for e in g["exprs"].as_array().unwrap() {
        let text = e["text"].as_str().unwrap();
        let parsed = Expr::parse(text);
        if e["tree"].is_null() {
            assert!(parsed.is_none(), "{text:?}: Swift doesn't parse it, got {parsed:?}");
            continue;
        }
        let p = parsed.unwrap_or_else(|| panic!("{text:?}: no parse"));
        assert_eq!(tree(&p, &hex), e["tree"].as_str().unwrap(), "{text:?}: tree");
        let syms: Vec<String> = e["symbols"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(p.symbols(), syms, "{text:?}: symbols");
        let v = p.eval(&|s| values.get(s).copied());
        assert_eq!(v.map(hex), e["value"].as_str().map(String::from), "{text:?}: value");
    }

    let ny: chrono_tz::Tz = "America/New_York".parse().unwrap();
    for c in g["combos"].as_array().unwrap() {
        let text = c["text"].as_str().unwrap();
        let e = Expr::parse(text).unwrap();
        let iv = Interval::from_name(c["interval"].as_str().unwrap()).unwrap();
        let names: Vec<&str> = c["series"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
        let leaves: Vec<&str> = c["leaves"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
        let mut map: HashMap<String, HashMap<u64, Bar>> = HashMap::new();
        let mut times: Option<std::collections::HashSet<u64>> = None;
        for (k, sym) in leaves.iter().enumerate() {
            let m = (k + 1) as f64;
            let src: Vec<Bar> = series(names[k])
                .into_iter()
                .map(|x| Bar { open: x.open * m, high: x.high * m, low: x.low * m, close: x.close * m, ..x })
                .skip(if k == 1 { 5 } else { 0 })
                .collect();
            let mut mm = HashMap::new();
            for bar in src {
                mm.insert(expr::bucket(bar.time, iv, ny).to_bits(), bar);
            }
            let keys: std::collections::HashSet<u64> = mm.keys().copied().collect();
            times = Some(match times { Some(t) => t.intersection(&keys).copied().collect(), None => keys });
            map.insert(sym.to_string(), mm);
        }
        let ts: Vec<f64> = times.unwrap().into_iter().map(f64::from_bits).collect();
        same_bars(&format!("combine {text}"), &expr::combine(&e, &map, &ts), &bars(&c["out"]));
    }
}

/// Yahoo's after-hours minutes: prices far off for one to three bars, without volume, are pulled back into line, the last
/// bar's open and low too; a move that stays is kept.
#[test]
fn stray_prints_are_pulled_back_into_line() {
    let bar = |i: usize, open: f64, low: f64, close: f64| Bar { time: i as f64 * 60.0, open, high: 735.6, low, close, volume: 0.0 };
    let price = |i: usize| 735.4 + 0.05 * (i % 3) as f64;
    let mut bars: Vec<Bar> = (0..60).map(|i| bar(i, price(i), 735.4, price(i))).collect();
    bars[20] = bar(20, 735.4, 711.46, 711.46);
    bars[21] = bar(21, 711.46, 711.46, 711.46);
    bars[22] = bar(22, 695.24, 695.24, 735.5);
    bars[40] = bar(40, 735.4, 728.58, 728.58);
    bars[59] = bar(59, 728.67, 714.12, 735.5);
    let clean = b::clean(&bars, true, false);
    assert!(clean.iter().all(|b| b.low > 735.0 && b.open > 735.0 && b.close > 735.0), "{clean:?}");
    for (i, b) in bars.iter_mut().enumerate().skip(30) {
        *b = bar(i, 711.4, 711.3, 711.4 + 0.05 * (i % 3) as f64);
    }
    assert_eq!(b::clean(&bars, true, false)[30].close, 711.4);
}
