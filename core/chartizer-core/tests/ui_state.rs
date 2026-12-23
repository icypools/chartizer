//! settings.json and the first-run check (ui_state.rs).
use chartizer_core::ui_state as u;
use chartizer_core::watchlist;
use serde_json::json;

#[test]
fn settings_text_and_rules() {
    let t = u::settings_text(&json!({"locked": false, "compareSymbols": [], "zoom": {"b|w": 7.5, "a|ps": 1e20}}));
    assert_eq!(t, "{\n  \"compareSymbols\" : [\n\n  ],\n  \"locked\" : false,\n  \"zoom\" : {\n    \"a|ps\" : 1e+20,\n    \"b|w\" : 7.5\n  }\n}");
    let mas = [json!({"id": "A", "kind": "EMA", "length": 20, "colorHex": "#1"}), json!({"id": "B", "kind": "EMA", "length": 20, "colorHex": "#1"}),
               json!({"id": "C", "kind": "EMA", "length": 20, "colorHex": "#1", "width": 2})];
    assert_eq!(u::deduped_averages(&mas), vec![0, 2]);
    assert_eq!(u::price_scale(25.0, 0.00049), (20.0, 0.0));
    assert!(u::price_scale(f64::NAN, 1.0).0.is_nan());
    assert_eq!(u::price_scale(f64::NEG_INFINITY, f64::INFINITY), (0.05, 20.0));
    assert_eq!((u::saved_width(Some(149.9)), u::saved_width(Some(150.0))), (None, Some(150.0)));
    let t = u::indicator_template(&json!({"id": "X", "paneHeight": 3, "abovePrice": true, "vw": {"anchor": "t:1", "fill": true}, "params": [1.5]}), "N");
    assert_eq!(t, "{\"id\":\"N\",\"params\":[1.5],\"vw\":{\"fill\":true}}");
}

#[test]
fn first_run_report() {
    let lists: Vec<Vec<String>> = watchlist::defaults(String::new()).into_iter().map(|w| std::iter::once(w.name).chain(w.symbols).collect()).collect();
    let mut s = chartizer_core::session::Session::new(false).capture_layout("", true);
    s["watchlists"] = json!(lists);
    let r = u::first_run_report(&s, r#"{"chart.rightMargin": 6}"#, &lists);
    assert_eq!(r["ok"], true, "{r}");
    (s["volume"], s["layers"]) = (json!(false), json!(["a"]));
    let r = u::first_run_report(&s, r#"{"chart.rightMargin": 0}"#, &lists);
    assert_eq!(r["differences"], json!(["volume: false", "layers: [\"a\"]", "chart.rightMargin: 0"]));
}

#[test]
fn settings_go_out_and_come_back() {
    use chartizer_core::session::{demo_bars, Session};
    use chartizer_core::Interval;
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 1, Interval::D1));
    s.command(&json!({"cmd": "addStudy", "kind": "RSI"}));
    s.command(&json!({"cmd": "addStudy", "kind": "VWAP"}));
    s.add_compare("QQQ");
    let text = chartizer_core::ui_state::overlay_settings("", &s.settings_json());
    let state = serde_json::from_str::<serde_json::Value>(&text).unwrap();
    assert_eq!(state["studies"].as_array().unwrap().len(), 2);
    assert_eq!(state["compareSymbols"], json!(["QQQ"]));
    // Written again it has the same bytes.
    assert_eq!(chartizer_core::ui_state::overlay_settings(&text, &state), text);
    // The lock is the shells' too: another device's lock comes in with the settings, and this device's goes out.
    let theirs: serde_json::Value = serde_json::from_str(&text.replace("\"locked\" : false", "\"locked\" : true")).unwrap();
    s.apply_settings(&theirs);
    assert!(s.locked);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&chartizer_core::ui_state::overlay_settings(&text, &s.settings_json())).unwrap()["locked"], true);
}
