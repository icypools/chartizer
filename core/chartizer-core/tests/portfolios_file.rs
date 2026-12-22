//! portfolios.json in the Swift app's shape, the editor's edits and its view.
use chartizer_core::portfolio::{build, Input, Rebalance};
use chartizer_core::portfolios::*;
use chartizer_core::watchlist::{Watchlist, WatchlistFile, PORTFOLIOS_ID};
use chartizer_core::{Bar, Interval};
use serde_json::json;

/// Written by Swift's JSONEncoder (.prettyPrinted, .sortedKeys, .iso8601) from the app's Portfolio model.
const SWIFT: &str = include_str!("portfolios_swift.json");

#[test]
fn reads_and_writes_the_swift_file() {
    let f = PortfoliosFile::parse(SWIFT);
    assert_eq!(f.portfolios.len(), 2);
    let p = &f.portfolios[0];
    assert_eq!(p.id, "6B1D3C1E-8E0B-4F7A-9C55-0D2E6B0A1F01");
    assert_eq!(p.name, "Income/Growth");
    assert_eq!(p.start, 1_704_205_800.0);
    assert_eq!((p.start_value, p.rebalance, p.dividends, p.base.as_str()), (25000.5, Rebalance::Quarterly, true, "EUR"));
    assert_eq!(p.holdings.len(), 3);
    assert_eq!(p.holdings[2].holding.currency.as_deref(), Some("GBp"));
    assert!(p.holdings[2].holding.short && !p.holdings[0].holding.short);
    assert_eq!(p.symbol(), "PF:INCOME_GROWTH");
    assert!(f.portfolios[1].holdings.is_empty());
    // Byte for byte what Swift writes, so either app can read what the other saved.
    assert_eq!(f.to_json(), SWIFT);
    assert_eq!(PortfoliosFile::parse(&f.to_json()), f);
    // Fractional seconds and offsets are read too.
    let g = PortfoliosFile::parse(&SWIFT.replace("2024-01-02T14:30:00Z", "2024-01-02T15:30:00.250+01:00"));
    assert_eq!(g.portfolios[0].start, 1_704_205_800.25);
    assert_eq!(iso8601(g.portfolios[0].start), "2024-01-02T14:30:00Z");
    // Nothing, junk or an empty file: no portfolios. An empty list writes as Swift does.
    assert!(PortfoliosFile::parse("").portfolios.is_empty());
    assert!(PortfoliosFile::parse("{oops").portfolios.is_empty());
    assert_eq!(PortfoliosFile::default().to_json(), "[\n\n]");
}

#[test]
fn lookup_and_names() {
    let f = PortfoliosFile::parse(SWIFT);
    let id = "6B1D3C1E-8E0B-4F7A-9C55-0D2E6B0A1F01";
    for q in ["PF:INCOME_GROWTH", "pfgeo:income_growth", "Income/Growth", "income growth", &id.to_lowercase()] {
        assert_eq!(f.find(q).map(|p| p.id.as_str()), Some(id), "{q}");
    }
    assert!(f.find("PF:NOPE").is_none());
    assert_eq!(f.new_name("Portfolio"), "Portfolio");
    assert_eq!(f.new_name("Café"), "Café");
    assert_eq!(f.new_name("café 2"), "café 2 2");
    assert_eq!(f.copy_name("Income/Growth"), "Income/Growth Copy");
    assert_eq!(g4(60.0), "60");
    assert_eq!(g4(33.33333), "33.33");
    assert_eq!(g4(100.0), "100");
    assert_eq!(g4(0.0), "0");
    assert_eq!(g4(12345.0), "1.234e+04");
}

#[test]
fn portfolios_watchlist_follows() {
    let old = PortfoliosFile::parse(SWIFT);
    let mut wl = WatchlistFile {
        version: 1,
        watchlists: vec![Watchlist { id: "L1".into(), name: "Watchlist".into(), symbols: vec!["SPY".into(), "PF:INCOME_GROWTH".into()] }],
        selected_list_id: Some("L1".into()),
    };
    // Created once a portfolio exists.
    assert!(sync_watchlists(&PortfoliosFile::default(), &old, &mut wl));
    assert_eq!(wl.watchlists[1].id, PORTFOLIOS_ID);
    assert_eq!(wl.watchlists[1].symbols, ["PF:INCOME_GROWTH", "PF:CAFÉ_2"]);
    assert!(!sync_watchlists(&old, &old, &mut wl), "unchanged");
    // A rename follows into other lists.
    let mut new = old.clone();
    new.portfolios[0].name = "Core".into();
    let layouts = r#"{"symbol" : "PF:INCOME_GROWTH","compares":["PFGEO:INCOME_GROWTH","PF:INCOME_GROWTH_2"]}"#;
    assert_eq!(follow(&old, &new, layouts)["layouts"], r#"{"symbol" : "PF:CORE","compares":["PFGEO:CORE","PF:INCOME_GROWTH_2"]}"#);
    assert!(sync_watchlists(&old, &new, &mut wl));
    assert_eq!(wl.watchlists[0].symbols, ["SPY", "PF:CORE"]);
    assert_eq!(wl.watchlists[1].symbols, ["PF:CORE", "PF:CAFÉ_2"]);
    // Gone with the last portfolio (and the selection moves off it).
    wl.selected_list_id = Some(PORTFOLIOS_ID.into());
    assert!(sync_watchlists(&new, &PortfoliosFile::default(), &mut wl));
    assert_eq!(wl.watchlists.len(), 1);
    assert_eq!(wl.selected_list_id.as_deref(), Some("L1"));
}

fn walk(n: usize, start: f64, drift: f64) -> Vec<Bar> {
    (0..n)
        .map(|i| {
            let c = start * (1.0 + drift).powi(i as i32);
            Bar { time: 1_704_205_800.0 + i as f64 * 86_400.0, open: c, high: c * 1.01, low: c * 0.99, close: c, volume: 1000.0 }
        })
        .collect()
}

#[test]
fn editor_view() {
    let f = PortfoliosFile::parse(SWIFT);
    let p = &f.portfolios[0];
    let inp = Input { bars: vec![walk(30, 100.0, 0.01), walk(30, 50.0, -0.005), walk(30, 200.0, 0.0)], fx: vec![None, None, None], dividends: vec![vec![]; 3] };
    let r = build(&p.engine(), &inp, Interval::D1, chrono_tz::America::New_York, None);
    assert_eq!(r.bars.len(), 30);
    let cur = |s: &str| match s {
        "SPY" | "TLT" => Some("USD".to_string()),
        _ => None,
    };
    let v = view(&f, p, Some(&r), &cur, &|id| (id == p.id).then_some(4.2));
    assert_eq!(v["symbol"], "PF:INCOME_GROWTH");
    assert_eq!(v["base"], "EUR");
    assert_eq!(v["weightSummary"], "Long 92.5 % · Short 7.5 % · Cash 15 %");
    assert_eq!(v["cashWeight"], 15.0);
    assert_eq!(v["problems"], json!([]));
    assert_eq!(v["chartable"], true);
    let h = &v["holdings"];
    assert_eq!(h[0]["detected"], "USD");
    assert_eq!(h[0]["foreign"], true, "USD in a EUR portfolio");
    assert_eq!(h[2]["shown"], "GBp");
    assert_eq!(h[2]["pinned"], true);
    assert_eq!(h[2]["side"], "short");
    let wsum: f64 = (0..3).map(|k| h[k]["weightNow"].as_f64().unwrap()).sum::<f64>() + r.cash / r.bars.last().unwrap().close * 100.0;
    assert!((wsum - 100.0).abs() < 1e-9, "{wsum}");
    assert!(h[0]["pnl"].as_f64().unwrap() > 0.0 && h[1]["pnl"].as_f64().unwrap() < 0.0);
    let now = &v["now"];
    assert_eq!(now["value"].as_f64().unwrap(), r.bars.last().unwrap().close);
    assert!(now["note"].as_str().unwrap().starts_with("Started Jan 2, 2024"));
    assert_eq!(v["portfolios"][0]["gain"], 4.2);
    assert_eq!(v["portfolios"][0]["summary"], "SPY, TLT, VOD.L");
    assert!(v["portfolios"][1]["gain"].is_null());
    assert_eq!(v["currencies"].as_array().unwrap().len(), 23);
    // The other one: problems, no series.
    let e = view(&f, &f.portfolios[1], None, &cur, &|_| None);
    assert_eq!(e["problems"], json!(["Add at least one holding."]));
    assert!(e["now"].is_null());
    // A clash of names (a draft not saved yet).
    let mut d = f.portfolios[1].clone();
    d.id = "44444444-4444-4444-8444-444444444444".into();
    let e = view(&f, &d, None, &cur, &|_| None);
    assert_eq!(e["saved"], false);
    assert_eq!(e["problems"][1], "Another portfolio already has this name.");
}

/// "Bought on": a start is a calendar day. "YYYY-MM-DD" (every editor, AI control) is that day's midnight UTC, shown as
/// that day in every zone, New York included (it showed Jan 1 for 2025-01-02); an older start saved as a device's
/// midnight is the day it was picked in that device's zone.
#[test]
fn start_is_the_day_picked_in_every_zone() {
    use chartizer_core::portfolios::{parse_date, start_day};
    use chrono_tz::{America::Los_Angeles, America::New_York, Asia::Tokyo, Pacific::Auckland};
    let t = parse_date(&json!("2025-01-02")).unwrap();
    assert_eq!(t, 1_735_776_000.0, "midnight UTC");
    for tz in [New_York, Los_Angeles, Tokyo, Auckland, chrono_tz::UTC] {
        assert_eq!(start_day(t, tz), "2025-01-02", "{tz}");
    }
    // Saved by an older editor: midnight in Tokyo (Jan 1 15:00 UTC), in New York (Jan 2 05:00 UTC).
    assert_eq!(start_day(1_735_776_000.0 - 9.0 * 3600.0, Tokyo), "2025-01-02");
    assert_eq!(start_day(1_735_776_000.0 + 5.0 * 3600.0, New_York), "2025-01-02");
    // The editor's view carries the day.
    let mut f = PortfoliosFile::default();
    let n = "11111111-1111-4111-8111-111111111111".to_string();
    f.portfolios.push(SavedPortfolio::new(n.clone(), "Days", 0.0));
    f.portfolios.last_mut().unwrap().start = parse_date(&json!("2025-01-02")).unwrap();
    assert_eq!(f.by_id(&n).unwrap().start, t);
}
