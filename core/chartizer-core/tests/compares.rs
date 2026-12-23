use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use serde_json::json;

#[test]
fn a_hidden_compare_is_shown_when_added_again_and_keeps_its_eye_when_renamed() {
    let mut s = Session::new(false);
    s.set_bars(demo_bars(50, 1, Interval::D1));
    s.add_compare("PORT:A");
    s.prefs.set_hidden("cmp:PORT:A", true);
    s.command(&json!({"cmd": "portfolio", "renames": [["PORT:A", "PORT:B"]]}));
    assert!(s.prefs.is_hidden("cmp:PORT:B") && !s.prefs.is_hidden("cmp:PORT:A"));
    s.remove_compare("PORT:B");
    assert!(!s.prefs.is_hidden("cmp:PORT:B"));
}

#[test]
fn compares_switch_to_percent_and_round_trip() {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 1, Interval::D1));
    assert!(!s.chart.options.percent);
    let r = s.command(&json!({"cmd":"addCompare","symbol":"qqq"}));
    assert_eq!(r["added"], true);
    assert_eq!(r["percent"], true);
    assert_eq!(r["missing"], json!(["QQQ"]));
    assert_eq!(s.command(&json!({"cmd":"addCompare","symbol":"QQQ"}))["added"], false);
    assert_eq!(s.command(&json!({"cmd":"addCompare","symbol":"SPY"}))["added"], false, "the chart's own symbol");
    s.set_compare_bars("QQQ", demo_bars(300, 2, Interval::D1));
    assert_eq!(s.chart.compares.len(), 1);
    assert_eq!(s.chart.compares[0].values.len(), 300);
    let c = s.command(&json!({"cmd":"compares"}));
    assert!(c["compares"][0]["change"].is_number());
    assert_eq!(c["compares"][0]["color"], "#FF6D00");
    assert!(s.render(900.0, 600.0).len() > 10);
    // Saved and restored.
    let saved = s.settings_json();
    assert_eq!(saved["compareSymbols"], json!(["QQQ"]));
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    assert_eq!(t.compare_symbols, vec!["QQQ".to_string()]);
    // The last one going turns % off again, unless the person chose it.
    s.remove_compare("QQQ");
    assert!(!s.chart.options.percent);
    s.add_compare("IWM");
    s.set_scale(false, false);
    s.set_scale(false, true);
    s.remove_compare("IWM");
    assert!(s.chart.options.percent);
    // A new timeframe needs the compare bars again.
    s.add_compare("DIA");
    s.set_compare_bars("DIA", demo_bars(300, 3, Interval::D1));
    s.interval = Interval::W1;
    s.set_bars(demo_bars(200, 1, Interval::W1));
    assert_eq!(s.missing_compares(), vec!["DIA".to_string()]);
}

/// The chip's change and the price axis tag's percent are one number (they disagreed on Windows: the chip counted
/// the bars in view from the right, the tag from the frame's first bar), and a compare that failed to load says so.
#[test]
fn chip_change_matches_axis_tag_and_failures_show() {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(600, 1, Interval::D1));
    s.add_compare("QQQ");
    s.add_compare("NVDA/AMD");
    s.set_compare_bars("QQQ", demo_bars(600, 2, Interval::D1));
    s.render(900.0, 600.0);
    let f = s.chart.frame(s.chart.plot_rect(900.0, 600.0)).unwrap();
    let (_, tag) = chartizer_core::chart::compare_tag(&f, &s.chart.compares[0].values).expect("tag in view");
    let c = s.command(&json!({"cmd":"compares"}));
    let chip = c["compares"][0]["change"].as_f64().unwrap();
    assert!((chip - tag).abs() < 1e-9, "chip {chip} tag {tag}");
    assert_eq!(c["compares"][0]["changeText"], format!("{chip:+.2}%"));
    assert_eq!(c["compares"][1]["changeText"], "loading…");
    s.set_compare_error("NVDA/AMD", "Too many requests");
    let c = s.command(&json!({"cmd":"compares"}));
    assert_eq!((c["compares"][1]["changeText"].as_str(), c["compares"][1]["error"].as_str()), (Some("unavailable"), Some("Too many requests")));
    assert_eq!(s.missing_compares(), vec!["NVDA/AMD".to_string()], "tried again at the next load");
    s.set_compare_bars("NVDA/AMD", demo_bars(600, 3, Interval::D1));
    assert!(s.command(&json!({"cmd":"compares"}))["compares"][1]["error"].is_null());
}
