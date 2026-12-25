use chartizer_core::model::Interval;
use chartizer_core::prefs::Prefs;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::timezones as tz;
use serde_json::json;

/// A daily candle is named by the day its source means: Yahoo stamps a future's at midnight in New York (11 PM in Chicago,
/// the day before) and a currency's at midnight in London.
#[test]
fn days_keep_their_names() {
    let label = |symbol: &str, t: f64| {
        let mut s = Session::new(false);
        s.symbol = symbol.into();
        s.interval = Interval::D1;
        s.set_bars(vec![chartizer_core::Bar { time: t, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 }]);
        s.apply_prefs(&json!({"chart.timeZone": "exchange"}));
        s.chart.date_label(t)
    };
    // Wed Dec 23 2026 and Fri Jul 10 2026, as each source stamps them.
    for (symbol, t, want) in [
        ("CL1!", 1798002000.0, "Wed, Dec 23, 26"), ("CLH27", 1798002000.0, "Wed, Dec 23, 26"), ("ES1!-NQ1!", 1798002000.0, "Wed, Dec 23, 26"), ("AAPL", 1798036200.0, "Wed, Dec 23, 26"),
        ("EURUSD", 1783638000.0, "Fri, Jul 10, 26"), ("EURUSD", 1797984000.0, "Wed, Dec 23, 26"), ("7203.T", 1797984000.0, "Wed, Dec 23, 26"), ("BTC-USD", 1797984000.0, "Wed, Dec 23, 26"),
    ] {
        assert_eq!(label(symbol, t), want, "{symbol}");
    }
}

/// A week starts with Monday's candle wherever the exchange is: Tokyo's Monday is still Sunday in New York.
#[test]
fn weeks_start_on_the_exchanges_monday() {
    use chartizer_core::{calendar::period_start, timezones::day_zone};
    chartizer_core::exchanges::note_zone("7203.T", chrono_tz::Asia::Tokyo, chartizer_core::names::now());
    let (friday, monday) = (1797552000.0, 1797811200.0);
    let week = |t: f64| period_start(t, Interval::W1, day_zone("7203.T"));
    assert_eq!((week(monday), week(friday) < week(monday), week(monday + 4.0 * 86_400.0)), (monday - 9.0 * 3600.0, true, week(monday)));
}

#[test]
fn exchange_zones() {
    let now = chartizer_core::names::now();
    chartizer_core::exchanges::note_zone("7203.T", chrono_tz::Asia::Tokyo, now);
    chartizer_core::exchanges::note_zone("VOD.L", chrono_tz::Europe::London, now);
    assert_eq!(tz::exchange_zone("SPY").name(), "America/New_York");
    assert_eq!(tz::exchange_zone("7203.T").name(), "Asia/Tokyo");
    assert_eq!(tz::exchange_zone("BTC-USD").name(), "UTC");
    assert_eq!(tz::exchange_zone("EURUSD=X").name(), "UTC");
    assert_eq!(tz::exchange_zone("ES1!").name(), "America/Chicago");
    assert_eq!(tz::exchange_zone("VOD.L").name(), "Europe/London");
    assert_eq!(tz::exchange_zone("(NVDA+AMD)/2").name(), "America/New_York");
    assert_eq!(tz::city("America/New_York"), "New York");
    assert_eq!(tz::offset("Asia/Kolkata".parse().unwrap(), 1.7e9), "UTC+5:30");
    assert_eq!(tz::offset("America/New_York".parse().unwrap(), 1.7e9), "UTC−5");
    assert!(tz::search("tokyo").contains(&"Asia/Tokyo".to_string()));
    assert_eq!(tz::note_recent(&["A/B".into(), "Asia/Tokyo".into()], "Asia/Tokyo"), vec!["Asia/Tokyo".to_string(), "A/B".into()]);
}

#[test]
fn prefs_apply_clamp_and_merge() {
    let mut p = Prefs::default();
    p.apply(&json!({"chart.rightMargin": 99, "chart.timeZone": "Not/AZone", "appearance": "dark", "lightTheme": "nope", "chart.eth": false}));
    assert_eq!(p.right_margin, 50);
    assert_eq!(p.time_zone, "exchange");
    assert_eq!(p.appearance, "dark");
    assert_eq!(p.light_theme, "paper");
    assert!(!p.extended_hours);
    let merged: serde_json::Value = serde_json::from_str(&chartizer_core::prefs::edit(r#"{"crypto.feeds":{"BTC":"kraken"},"chart.rightMargin":3}"#, &p.to_json())).unwrap();
    assert_eq!(merged["crypto.feeds"]["BTC"], "kraken");
    assert_eq!(merged["chart.rightMargin"], 50);
}

#[test]
fn session_follows_prefs() {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(100, 1, Interval::D1));
    assert_eq!(s.chart.theme.id, "paper");
    let fams = chartizer_core::theme::picker(&s.prefs, false);
    let f = &fams["families"][1];
    s.command(&json!({"cmd":"applyPrefs","prefs":{"appearance":"dark","darkTheme": f["dark"], "chart.timeZone":"Asia/Tokyo","chart.rightMargin":12}}));
    assert_eq!(s.chart.theme.id, f["dark"].as_str().unwrap());
    assert_eq!(s.chart.tz.name(), "America/New_York", "daily bars keep their session's date");
    s.interval = Interval::M15;
    s.set_bars(demo_bars(100, 1, Interval::M15));
    assert_eq!(s.chart.tz.name(), "Asia/Tokyo");
    assert_eq!(s.chart.right_offset, -12.0);
    assert_eq!(s.prefs.time_zone_recents, vec!["Asia/Tokyo".to_string()]);
    // Light system, appearance "dark": still dark.
    s.set_dark(false);
    assert!(s.is_dark());
    s.reset_to_defaults();
    let p = s.command(&json!({"cmd":"prefs"}));
    assert_eq!(p["appearance"], "system");
    assert_eq!(s.chart.theme.id, "paper");
    assert_eq!(s.chart.tz.name(), "America/New_York");
    assert_eq!(s.chart.right_offset, -6.0);
    let zones = |s: &mut Session, q: &str| s.command(&json!({"cmd": "timeZones", "query": q}))["sections"].clone();
    assert_eq!(zones(&mut s, "kolkata")[0]["rows"][0]["id"], "timeZone:Asia/Kolkata");
    let z = zones(&mut s, "");
    assert_eq!((&z[0]["rows"][0]["id"], &z[0]["rows"][0]["on"], &z[0]["rows"][1]["on"]), (&json!("timeZone:exchange"), &json!(true), &json!(false)));
}

#[test]
fn prefs_keys_read_as_the_mac_does() {
    use chartizer_core::prefs::{self as p, Kind};
    let m = |s: &str| p::parse_file(s).unwrap();
    // Foundation's casts: `as? Bool` takes 0 / 1 only, `as? Int` whole numbers, `as? Double` exact values.
    assert_eq!(p::read(&m(r#"{"flashTicks": 0}"#), "flashTicks"), json!(false));
    assert_eq!(p::read(&m(r#"{"flashTicks": 2}"#), "flashTicks"), json!(true));
    assert_eq!(p::read(&m(r#"{"chart.rightMargin": 6.0}"#), "chart.rightMargin"), json!(6));
    assert_eq!(p::read(&m(r#"{"chart.rightMargin": 7.5}"#), "chart.rightMargin"), json!(6));
    assert_eq!(p::read(&m(r#"{"chart.rightMargin": true}"#), "chart.rightMargin"), json!(1));
    assert_eq!(p::read(&m(r#"{"options.strategyWidth": 9007199254740993}"#), "options.strategyWidth"), json!(430.0));
    assert_eq!(p::read(&m(r#"{"watchlist.colWidths": [1, 2]}"#), "watchlist.colWidths"), json!([130.0, 84.0, 66.0]));
    assert_eq!(p::read(&m(r#"{"tf.favorites": ["D", "5m", "x"]}"#), "tf.favorites"), json!(["5m", "D"]));
    assert_eq!(p::read(&m(r#"{"data.sources": ["etrade","tastytrade","schwab","tradier","alpaca"]}"#), "data.sources"), json!(p::defaults::DATA_SOURCES));
    assert_eq!(p::read(&m(r#"{"themes.families": null}"#), "themes.families"), json!(true));
    assert_eq!(p::read(&m("{}"), "sync.bookmark"), json!(null));
    assert!(p::parse_file("[]").is_none() && p::parse_file("not json").is_none());
    // Every key has a default of its type, and a chart starts from the same ones.
    let start = p::Prefs::default().saved();
    for (k, kind, d) in p::KEYS.iter() {
        assert!(d.is_null() == (*kind == Kind::OptStr), "{k}");
        assert!(*kind == Kind::Present || p::read(&[(k.to_string(), d.clone())].into_iter().collect(), k) == *d, "{k} reads as it ships");
        assert!(start[*k].is_null() || start[*k] == *d, "{k}: {}", start[*k]);
    }
    // The file as JSONSerialization writes it: sorted, two-space indents, %.17g doubles.
    assert_eq!(p::file_text(&m(r#"{"b": 0.1, "a": [], "A": true}"#)), "{\n  \"a\" : [\n\n  ],\n  \"A\" : true,\n  \"b\" : 0.10000000000000001\n}");
    assert!(p::parse_file("{,}").is_none() && p::parse_file(r#"{"a":01}"#).is_none() && p::parse_file(r#"{"a":1e400}"#).is_none());
}

#[test]
fn extended_hours_shading_follows_its_prefs() {
    let mut s = Session::new(false);
    s.symbol = "AAPL".into();
    s.interval = Interval::M15;
    s.set_bars(demo_bars(200, 1, Interval::M15));
    let (_, o, n) = s.chart.ext_session.expect("intraday stock chart shades extended hours");
    assert!((o - 0.08).abs() < 1e-12);
    assert!((n - 0.12).abs() < 1e-12, "overnight: half again the extended default, as before the setting");
    s.command(&json!({"cmd": "applyPrefs", "prefs": {"chart.extHoursColor": "#2962FF", "chart.extHoursOpacity": 30, "chart.overnightOpacity": 0}}));
    let (c, o, n) = s.chart.ext_session.unwrap();
    assert!((o - 0.30).abs() < 1e-12);
    assert_eq!(n, 0.0, "0 turns the overnight shading off");
    assert_eq!(c, chartizer_core::chart::Rgba::hex("#2962FF"));
}
