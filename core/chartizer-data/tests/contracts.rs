//! A future's contracts as Yahoo lists them (fixtures/yahoo/contracts.json, recorded Dec 23 2026, a day after crude's
//! roll): which one is the front month, which months trade, the contract menu, what CL2! charts, the curve.

mod common;
use chartizer_core::futures::{self, contract_choices, contract_choices_json, yahoo_contract, Contracts, CurveSpec, Now};
use chartizer_core::symbols;
use chartizer_data::contracts::read;
use serde_json::json;

const NOW: Now = Now { t: 1_798_075_700.0, tz: chrono_tz::America::New_York };

/// The recorded roots, known to the core.
fn known() -> Now {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for (root, v) in common::json("yahoo", "contracts.json").as_object().unwrap() {
            futures::note_contracts(root, read(root, v).unwrap());
        }
    });
    NOW
}

fn syms(raw: &str) -> Vec<String> {
    contract_choices(raw, known()).into_iter().map(|c| c.symbol).collect()
}

fn current(raw: &str) -> Vec<String> {
    contract_choices(raw, known()).into_iter().filter(|c| c.current).map(|c| c.symbol).collect()
}

#[test]
fn the_months_that_trade() {
    known();
    let traded = |root: &str| futures::contracts(root).unwrap().traded().into_iter().take(6).map(|m| futures::code("", m, 2)).collect::<Vec<_>>().join(" ");
    // Yahoo's front month leads: crude's January has expired and gold's December and January hardly trade.
    assert_eq!(traded("CL"), "G27 H27 J27 K27 M27 N27");
    assert_eq!(traded("GC"), "G27 J27 M27 Q27 V27 Z27", "gold's months between the ones people hold are left out");
    assert_eq!(traded("ZC"), "H27 K27 N27 U27 Z27 H28");
    assert_eq!(traded("ES"), "H27 M27 U27 Z27");
    // The dollar index's front month names no contract: the nearest one that trades.
    assert_eq!(traded("DX").split(' ').next(), Some("H27"));
    // Not an answer.
    assert!(read("CL", &json!({"finance": {"error": "Unauthorized"}})).is_none());
    // As the cache keeps them.
    let c = futures::contracts("GC").unwrap();
    assert_eq!(Contracts::from_json(&c.to_json()).as_ref(), Some(&*c));
}

#[test]
fn the_menu() {
    let c = contract_choices("GC1!", known());
    assert_eq!(c.iter().map(|c| c.symbol.as_str()).collect::<Vec<_>>()[..8], ["GC1!", "GC2!", "GC3!", "GCG27", "GCJ27", "GCM27", "GCQ27", "GCV27"]);
    assert_eq!(c.iter().take(4).map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Front Month", "Next Month", "3rd Month", "Feb 2027"]);
    assert_eq!(c.iter().take(4).map(|c| c.detail.as_deref()).collect::<Vec<_>>(), [None, Some("Apr 2027"), Some("Jun 2027"), None]);
    assert_eq!(c.iter().map(|c| c.continuous).take(4).collect::<Vec<_>>(), [true, true, true, false]);
    for (raw, on) in [("GC1!", "GC1!"), ("GC=F", "GC1!"), ("COMEX:GC2!", "GC2!"), ("GCG27", "GCG27"), ("GCG7", "GCG27"), ("GCZ2027", "GCZ27"), ("GCZ27.CMX", "GCZ27"), ("USOIL", "CL1!"), ("TVC:USOIL", "CL1!")] {
        assert_eq!(current(raw), [on], "{raw}");
    }
    // A listed month that hardly trades is in the menu of its own chart only, an expired one in none.
    assert_eq!(current("GCH27"), ["GCH27"]);
    assert!(!syms("GC1!").contains(&"GCH27".to_string()));
    assert!(current("GCX26").is_empty() && syms("GCX26") == syms("GCG27"));
    // One counted past the third gets its own entry; crude's years of months are cut to 8.
    let c = contract_choices("CL5!", known());
    assert_eq!(c.iter().take(5).map(|c| c.symbol.as_str()).collect::<Vec<_>>(), ["CL1!", "CL2!", "CL3!", "CL5!", "CLG27"]);
    assert_eq!((c[3].label.as_str(), c[3].detail.as_deref(), c[3].current, c.len()), ("5th Month", Some("Jun 2027"), true, 12));
    assert_eq!(syms("ES1!"), ["ES1!", "ES2!", "ES3!", "ESH27", "ESM27", "ESU27", "ESZ27"]);
    let j = contract_choices_json(" GC2! ", NOW);
    assert_eq!((j["symbol"].as_str(), j["root"].as_str(), j["name"].as_str()), (Some("GC2!"), Some("GC"), Some("Gold")));
    assert_eq!(j["choices"][1], json!({"symbol": "GC2!", "label": "Next Month", "detail": "Apr 2027", "continuous": true, "current": true}));
}

#[test]
fn a_choice_charts_what_it_says() {
    known();
    for (root, sfx) in [("GC", "CMX"), ("CL", "NYM"), ("ZC", "CBT"), ("ES", "CME"), ("NG", "NYM")] {
        let c = contract_choices(&format!("{root}1!"), NOW);
        let dated: Vec<&str> = c.iter().filter(|c| !c.continuous).map(|c| c.symbol.as_str()).collect();
        for n in 2..=3 {
            assert_eq!(yahoo_contract(&format!("{root}{n}!"), NOW).unwrap(), format!("{}.{sfx}", dated[n - 1]), "{root}{n}!");
            assert_eq!(c[n - 1].detail.as_deref(), Some(c[2 + n].label.as_str()));
        }
        for d in &dated {
            assert_eq!((yahoo_contract(d, NOW).unwrap(), current(d)), (format!("{d}.{sfx}"), vec![d.to_string()]));
        }
        // The curve's contracts are the ones the menu counts through.
        let spec = CurveSpec::of(&format!("{root}1!"), NOW).unwrap();
        let curve = spec.contracts(&futures::contracts(root).unwrap());
        assert!(curve.len() > 3 && curve.windows(2).all(|w| w[0].1 < w[1].1));
        assert!(curve.iter().zip(&dated).all(|(c, d)| c.0 == format!("{d}.{sfx}")), "{root}: {curve:?} {dated:?}");
    }
}

#[test]
fn before_a_root_is_known() {
    known();
    // The counted ones, without their months; a curve as far as anyone can tell.
    let c = contract_choices("KC2!", NOW);
    assert_eq!(c.iter().map(|c| (c.symbol.as_str(), c.detail.is_some(), c.current)).collect::<Vec<_>>(), [("KC1!", false, false), ("KC2!", false, true), ("KC3!", false, false)]);
    assert!(CurveSpec::of("KC1!", NOW).is_some());
    assert_eq!((futures::counted_root("KC2!", NOW), futures::counted_root("KC1!", NOW), futures::root_of("NATURALGAS", NOW)), (Some("KC"), None, Some("NG")));
    assert_eq!((yahoo_contract("KC2!", NOW), symbols::yahoo("KC2!", NOW).as_str()), (None, "KC2!.NYB"));
    assert_eq!(yahoo_contract("KCH27", NOW).as_deref(), Some("KCH27.NYB"), "a dated one needs no list");
}

#[test]
fn nothing_where_it_does_not_apply() {
    for s in ["AAPL", "BTC-USD", "BTCUSD", "EURUSD", "XAUUSD", "NAS100", "GC", "CL", "", "PF:Main", "###Metals", "^GSPC", "FDAX1!", "FGBL1!", "VX1!"] {
        assert!(contract_choices(s, known()).is_empty(), "{s}");
    }
    assert!(CurveSpec::of("AAPL", NOW).is_none() && CurveSpec::of("VX1!", NOW).is_none());
    assert_eq!(contract_choices_json("AAPL", NOW)["choices"], json!([]));
}

/// Every contract the menu offers gives bars and a quote: `cargo test -p chartizer-data --test contracts -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn live() {
    use chartizer_core::Interval;
    let dir = std::env::temp_dir().join(format!("cz-contracts-live-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(&dir.display().to_string());
    let now = Now::new(chartizer_data::net::now(), chrono_tz::America::New_York);
    let mut bad = vec![];
    for root in ["GC", "CL", "ZC", "ES", "NG", "MGC"] {
        chartizer_data::contracts::know(&format!("{root}1!"));
        let choices = contract_choices(&format!("{root}1!"), now);
        assert!(choices.len() >= 4, "{root}");
        for c in &choices {
            let d = chartizer_data::bars(&c.symbol, Interval::D1, false).map(|b| b.len());
            let q = chartizer_data::quote(&c.symbol).map(|q| q.price);
            println!("{:8} {:12} {:?} daily {:?} quote {:?}", c.symbol, c.label, c.detail, d, q);
            if !matches!(d, Ok(n) if n > 0) || !matches!(q, Ok(p) if p > 0.0) {
                bad.push(c.symbol.clone());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "no data for {bad:?}");
}
