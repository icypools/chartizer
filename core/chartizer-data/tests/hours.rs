//! A future's hours from its own bars (fixtures/yahoo/futures-hours.json: the 15-minute bars that traded in the month to
//! Dec 24 2026, as [the first one, how many in a row]).

mod common;
use chartizer_data::hours::{self, Week};

fn week(root: &str) -> Option<Week> {
    Week::of(common::quarter_hours(root).into_iter())
}

/// "Mon 04:15-13:30", in New York.
fn text(w: &Week) -> Vec<String> {
    let clock = |q: usize| format!("{:02}:{:02}", q % 96 / 4, q % 4 * 15);
    w.0.iter().map(|(a, b)| format!("{} {}-{}", ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][a / 96], clock(*a), clock(*b))).collect()
}

#[test]
fn each_product_has_its_own_week() {
    assert_eq!(text(&week("ES").unwrap()), ["Mon 18:00-17:00", "Tue 18:00-17:00", "Wed 18:00-17:00", "Thu 18:00-17:00", "Sun 18:00-17:00"]);
    let corn = text(&week("ZC").unwrap());
    assert_eq!((corn.len(), corn[0].as_str(), corn[1].as_str(), corn.last().unwrap().as_str()), (10, "Mon 09:30-14:30", "Mon 20:00-08:45", "Sun 20:00-08:45"));
    let coffee = text(&week("KC").unwrap());
    assert!(coffee.len() == 5 && coffee[0] == "Mon 04:15-13:30" && coffee[4] == "Fri 04:15-13:30", "{coffee:?}");
    // Cotton is thin at night, and still open.
    assert_eq!(text(&week("CT").unwrap())[0], "Mon 21:00-14:30");
    // Bitcoin's trades from Sunday's midnight to Friday's without a break.
    assert_eq!(week("BTC").unwrap().0, [(6 * 96, 12 * 96)]);
    assert_eq!(Week::of(std::iter::empty()), None);
}

#[test]
fn a_week_around_a_moment() {
    let at = |d: u32, h: u32, m: u32| chrono::TimeZone::with_ymd_and_hms(&chrono_tz::America::New_York, 2026, 12, d, h, m, 0).unwrap().timestamp() as f64;
    // The weekend: closed from Friday 5 PM to Sunday 6 PM, open on Sunday evening and after midnight.
    let es = week("ES").unwrap().around(at(19, 12, 0));
    assert!(es.periods.contains(&(at(17, 18, 0), at(18, 17, 0))) && es.periods.contains(&(at(20, 18, 0), at(21, 17, 0))));
    assert!(!es.open_at(at(19, 12, 0)) && !es.open_at(at(20, 17, 0)) && es.open_at(at(20, 19, 0)) && es.open_at(at(21, 2, 0)));
    assert_eq!(es.next_start(at(19, 12, 0)), Some(at(20, 18, 0)));
    // Coffee is closed while the index futures trade.
    let kc = week("KC").unwrap().around(at(21, 20, 0));
    assert!(!kc.open_at(at(21, 20, 0)) && kc.open_at(at(21, 9, 0)));
    assert_eq!(kc.next_start(at(21, 20, 0)), Some(at(22, 4, 15)));
}

/// Every contract Yahoo has is a future, whatever its exchange; its hours are asked for behind the caller.
#[test]
fn a_dated_contract_is_a_future() {
    for s in ["ZCH27", "KCH27", "SBH27", "CCH27", "CTH27", "DXH27", "MWEH27", "KC1!", "USOIL"] {
        assert!(chartizer_core::futures::root_of(s, chartizer_core::names::now()).is_some(), "{s}");
    }
    assert!(hours::of("AAPL", 0.0).is_none() && hours::of("EURUSD", 0.0).is_none());
}

/// Real requests: a front month, and a root Yahoo has only dated contracts of.
#[test]
#[ignore]
fn live() {
    let t = chartizer_data::net::now();
    for s in ["ES1!", "KC1!", "DXH27"] {
        let open = hours::session_open(s, t).unwrap_or_else(|| panic!("{s}"));
        assert!(t - open < 5.0 * 86_400.0, "{s}");
        println!("{s} {} {:?}", (t - open) / 3600.0, hours::of(s, t).unwrap().next_start(t));
    }
}

/// Real requests: a bond of a country and term in no list, how late the market caps are, and the screener's sectors.
#[test]
#[ignore]
fn live_lists() {
    let t = chartizer_core::names::now();
    let q = chartizer_data::quotes(&["ES10Y".into(), "DE02Y".into(), "TOTAL".into(), "USDT.D".into()]);
    println!("{q:?} {:?}", chartizer_core::names::describe("ES10Y", t));
    assert!(q.len() == 4 && chartizer_data::bars("ES10Y", chartizer_core::Interval::D1, false).unwrap().len() > 1000);
    for s in ["TOTAL", "USDT.D"] {
        println!("{:?}", chartizer_core::feeds::feed_delay(s, None, t).unwrap());
    }
    chartizer_data::screener::know_sectors();
    assert_eq!(chartizer_core::screener::field("sector").unwrap().choices().len(), 11);
}
