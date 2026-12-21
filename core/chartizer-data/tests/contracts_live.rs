//! The futures contract menu's choices against the live feed: every continuous and dated contract it offers gives
//! daily and hourly bars and a quote. `cargo test -p chartizer-data --test contracts_live -- --ignored --nocapture`.

use chartizer_core::futures::{contract_choices, Now};
use chartizer_core::Interval;

#[test]
#[ignore]
fn every_choice_loads_live() {
    let dir = std::env::temp_dir().join(format!("cz-contracts-live-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(&dir.display().to_string());
    let now = Now::new(chartizer_data::net::now(), chrono_tz::America::New_York);
    let mut bad = vec![];
    for root in ["GC", "CL", "ZC", "ES", "NG", "MGC"] {
        let choices = contract_choices(&format!("{root}1!"), now);
        assert!(choices.len() > 5, "{root}");
        for c in &choices {
            let d = chartizer_data::bars(&c.symbol, Interval::D1, false).map(|b| b.len());
            let h = chartizer_data::bars(&c.symbol, Interval::H1, false).map(|b| b.len());
            let q = chartizer_data::quote(&c.symbol).map(|q| q.price);
            println!("{:8} {:12} daily {:?}  1h {:?}  quote {:?}", c.symbol, c.label, d, h, q);
            if !matches!(d, Ok(n) if n > 0) || !matches!(h, Ok(n) if n > 0) || !matches!(q, Ok(p) if p > 0.0) {
                bad.push(c.symbol.clone());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "no data for {bad:?}");
}

/// Which dated contract Yahoo's front month (=F) is, against the menu's first dated entry, for every curve root:
/// prints each, and fails when more than a third disagree. The roll rule in futures.rs `expired` is a calendar
/// approximation: Yahoo rolls some roots earlier (the soybean complex, Brent) or later (natural gas), and there N!
/// is a contract off for those days.
#[test]
#[ignore]
fn front_month_is_yahoos_live() {
    let dir = std::env::temp_dir().join(format!("cz-front-live-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(&dir.display().to_string());
    let now = Now::new(chartizer_data::net::now(), chrono_tz::America::New_York);
    let (mut same, mut all) = (0, 0);
    for spec in chartizer_core::futures::CURVES {
        let choices = contract_choices(&format!("{}1!", spec.root), now);
        let Ok(front) = chartizer_data::quote(&format!("{}1!", spec.root)) else { continue };
        let hit = choices.iter().filter(|c| !c.continuous).find(|c| chartizer_data::quote(&c.symbol).is_ok_and(|q| q.price == front.price && q.time == front.time));
        let first = choices.iter().find(|c| !c.continuous).map(|c| c.symbol.clone()).unwrap_or_default();
        let found = hit.map(|c| c.symbol.clone()).unwrap_or("?".into());
        all += 1;
        same += (found == first) as usize;
        println!("{:4} menu's first {first:7} Yahoo's front {found:7} {}", spec.root, if found == first { "" } else { "DIFFERENT" });
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(same * 3 >= all * 2, "{same} of {all} front months match Yahoo's");
}
