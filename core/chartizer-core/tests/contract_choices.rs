//! The futures contract menu (futures.rs `contract_choices`): front, next and third month, then the live dated
//! contracts, for continuous and dated symbols and commodity names; nothing where it doesn't apply.

use chartizer_core::futures::{contract_choices, contract_choices_json, yahoo_contract, Now};
use chrono::{TimeZone, Utc};

fn at(y: i32, m: u32, d: u32) -> Now {
    Now::new(Utc.with_ymd_and_hms(y, m, d, 15, 0, 0).unwrap().timestamp() as f64, chrono_tz::America::New_York)
}

fn syms(raw: &str, now: Now) -> Vec<String> {
    contract_choices(raw, now).into_iter().map(|c| c.symbol).collect()
}

fn current(raw: &str, now: Now) -> Vec<String> {
    contract_choices(raw, now).into_iter().filter(|c| c.current).map(|c| c.symbol).collect()
}

#[test]
fn gold_front_month() {
    let now = at(2026, 12, 21);
    let c = contract_choices("GC1!", now);
    // December has rolled: February is the front month.
    assert_eq!(
        c.iter().map(|c| c.symbol.as_str()).collect::<Vec<_>>(),
        ["GC1!", "GC2!", "GC3!", "GCG27", "GCJ27", "GCM27", "GCQ27", "GCV27", "GCZ27", "GCG28", "GCJ28"]
    );
    assert_eq!(c.iter().take(4).map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Front Month", "Next Month", "3rd Month", "Feb 2027"]);
    assert_eq!(c.iter().take(4).map(|c| c.detail.as_deref()).collect::<Vec<_>>(), [None, Some("Apr 2027"), Some("Jun 2027"), None]);
    assert_eq!(c.iter().map(|c| c.continuous).take(4).collect::<Vec<_>>(), [true, true, true, false]);
    assert_eq!(current("GC1!", now), ["GC1!"]);
    assert_eq!(current("GC=F", now), ["GC1!"]);
    assert_eq!(current("COMEX:GC2!", now), ["GC2!"]);
}

#[test]
fn dated_and_far_contracts() {
    let now = at(2026, 12, 21);
    assert_eq!(current("GCG27", now), ["GCG27"]);
    assert_eq!(current("GCG7", now), ["GCG27"]);
    assert_eq!(current("GCZ2027", now), ["GCZ27"]);
    assert_eq!(current("GCZ27.CMX", now), ["GCZ27"]);
    // An expired contract still gets the menu, with nothing marked.
    assert!(current("GCZ26", now).is_empty());
    assert_eq!(syms("GCZ26", now).len(), 11);
    // A continuous contract past the third gets its own entry.
    let c = contract_choices("CL5!", now);
    assert_eq!(c.iter().take(5).map(|c| c.symbol.as_str()).collect::<Vec<_>>(), ["CL1!", "CL2!", "CL3!", "CL5!", "CLG27"]);
    assert_eq!((c[3].label.as_str(), c[3].detail.as_deref(), c[3].current), ("5th Month", Some("Jun 2027"), true));
    assert_eq!(c.len(), 4 + 8, "crude's 24 months are cut to 8");
    assert_eq!(syms("ES1!", now), ["ES1!", "ES2!", "ES3!", "ESH27", "ESM27", "ESU27", "ESZ27"], "quarterly: four");
}

#[test]
fn every_choice_charts_what_it_says() {
    // The continuous entries' months are the ones the data feed resolves them to.
    for (root, sfx) in [("GC", "CMX"), ("CL", "NYM"), ("ZC", "CBT"), ("ES", "CME"), ("NG", "NYM")] {
        for now in [at(2026, 12, 21), at(2027, 3, 16), at(2027, 6, 1)] {
            let c = contract_choices(&format!("{root}1!"), now);
            assert!(c.len() > 5, "{root}");
            let dated: Vec<&str> = c.iter().filter(|c| !c.continuous).map(|c| c.symbol.as_str()).collect();
            for n in 2..=3 {
                assert_eq!(yahoo_contract(&format!("{root}{n}!"), now).unwrap(), format!("{}.{sfx}", dated[n - 1]), "{root}{n}!");
                assert_eq!(c[n - 1].detail.as_deref(), Some(c[2 + n].label.as_str()));
            }
            for d in &dated {
                assert_eq!(yahoo_contract(d, now).unwrap(), format!("{d}.{sfx}"));
                assert_eq!(current(d, now), [d.to_string()]);
            }
        }
    }
}

#[test]
fn rolls() {
    // Crude rolls late in the month before delivery; index futures in the middle of their own month.
    assert_eq!(syms("CL1!", at(2026, 12, 10))[3], "CLF27");
    assert_eq!(syms("CL1!", at(2026, 12, 21))[3], "CLG27");
    assert_eq!(syms("ES1!", at(2026, 12, 10))[3], "ESZ26");
    assert_eq!(syms("ES1!", at(2026, 12, 21))[3..6], ["ESH27", "ESM27", "ESU27"]);
    assert_eq!(syms("ZC1!", at(2026, 12, 21))[3..5], ["ZCH27", "ZCK27"]);
    assert_eq!(syms("NG1!", at(2026, 12, 21))[3], "NGG27");
}

#[test]
fn commodity_names_and_micros() {
    let now = at(2026, 12, 21);
    assert_eq!(syms("USOIL", now)[..4], ["CL1!", "CL2!", "CL3!", "CLG27"]);
    assert_eq!(current("USOIL", now), ["CL1!"]);
    assert_eq!(syms("SILVER", now)[..4], ["SI1!", "SI2!", "SI3!", "SIH27"]);
    assert_eq!(current("TVC:USOIL", now), ["CL1!"]);
    // A micro keeps its own root with the full-size contract's months.
    assert_eq!(syms("MGC1!", now)[..4], ["MGC1!", "MGC2!", "MGC3!", "MGCG27"]);
    assert_eq!(yahoo_contract("MGCG27", now).as_deref(), Some("MGCG27.CMX"));
}

#[test]
fn nothing_where_it_does_not_apply() {
    let now = at(2026, 12, 21);
    for s in ["AAPL", "BTC-USD", "BTCUSD", "EURUSD", "XAUUSD", "SPX", "NAS100", "GC", "CL", "", "PF:Main", "###Metals", "^GSPC"] {
        assert!(contract_choices(s, now).is_empty(), "{s}");
    }
    // Eurex and Cboe futures: Yahoo has no dated contracts. VX, ZQ, DX: no curve.
    for s in ["FDAX1!", "FGBL1!", "VX1!", "ZQ1!", "DX1!", "BTC1!"] {
        assert!(contract_choices(s, now).is_empty(), "{s}");
    }
}

#[test]
fn json() {
    let j = contract_choices_json(" GC2! ", at(2026, 12, 21));
    assert_eq!((j["symbol"].as_str(), j["root"].as_str(), j["name"].as_str()), (Some("GC2!"), Some("GC"), Some("Gold")));
    assert_eq!(j["choices"][1], serde_json::json!({"symbol": "GC2!", "label": "Next Month", "detail": "Apr 2027", "continuous": true, "current": true}));
    assert_eq!(j["choices"][3], serde_json::json!({"symbol": "GCG27", "label": "Feb 2027", "detail": null, "continuous": false, "current": false}));
    let none = contract_choices_json("AAPL", at(2026, 12, 21));
    assert_eq!(none["choices"], serde_json::json!([]));
}
