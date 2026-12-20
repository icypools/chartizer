//! settings.json and the first-run check (ui_state.rs); the Swift app's answers are checked by SettingsModelTests.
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
    assert_eq!(u::resolved_appearance(None, None, None, None, false), ("paper".into(), "paper-dark".into(), "system".into()));
    assert_eq!(u::resolved_appearance(Some("paper"), None, Some(("x", "midnight")), Some("dark"), false).1, "paper-dark");
    assert_eq!(u::resolved_appearance(Some("paper"), None, Some(("x", "midnight")), None, true).1, "midnight");
    assert_eq!(u::price_scale(25.0, 0.00049), (20.0, 0.0));
    assert!(u::price_scale(f64::NAN, 1.0).0.is_nan());
    assert_eq!(u::price_scale(f64::NEG_INFINITY, f64::INFINITY), (0.05, 20.0));
    assert_eq!(u::saved_width(Some(149.9)), None);
    assert_eq!(u::saved_width(Some(150.0)), Some(150.0));
    let t = u::indicator_template(&json!({"id": "X", "paneHeight": 3, "abovePrice": true, "vw": {"anchor": "date:1", "fill": true}, "params": [1.5]}), "N");
    assert_eq!(t, "{\"id\":\"N\",\"params\":[1.5],\"vw\":{\"fill\":true}}");
}

#[test]
fn first_run_report() {
    let p = chartizer_core::prefs::shipped();
    let lists: Vec<Vec<String>> = watchlist::defaults(String::new()).into_iter().map(|w| std::iter::once(w.name).chain(w.symbols).collect()).collect();
    let mut s = json!({
        "symbol": p["symbol"], "interval": p["interval"], "movingAverages": p["movingAverages"], "studies": [], "watchlists": lists,
        "appearance": p["appearance"], "lightTheme": p["lightTheme"], "darkTheme": p["darkTheme"], "chartStyle": p["chartStyle"],
        "logScale": false, "percentScale": false, "inverted": false, "autoScale": true, "extendedHours": true,
        "chartTimeZone": p["chartTimeZone"], "showLocalTime": true, "rightMargin": 6, "layerOrder": [],
    });
    assert_eq!(u::first_run_report(&s, &lists)["ok"], true);
    s["layerOrder"] = json!(["a'b"]);
    s["rightMargin"] = json!(0);
    let r = u::first_run_report(&s, &lists);
    assert_eq!(r["differences"], json!(["right margin: 0", "visual order: [\"a\\'b\"]"]));
}

#[test]
fn reads_settings_as_swifts_decoder() {
    let base = r#"{"locked":false,"logScale":false,"percentScale":false,"inverted":false,"autoScale":true,"compareSymbols":[],"drawings":{}"#;
    let load = |extra: &str| u::settings_load(&format!("{base}{extra}}}"));
    assert!(load("").is_some());
    assert!(u::settings_load(r#"{"locked":false}"#).is_none(), "a non-optional key missing");
    assert!(load(r#","interval":"bogus""#).is_none(), "an unknown enum value");
    assert_eq!(load(r#","interval":"90m""#).unwrap()["interval"], "90m", "a timeframe the person added");
    assert!(load(r#","watchlistWidth":"x""#).is_none(), "an optional of the wrong type");
    assert!(load(r#","watchlistWidth":1e-400"#).is_none(), "too small for a double");
    assert_eq!(load(r#","watchlistWidth":null,"x":1"#).unwrap().get("watchlistWidth"), None);
    let s = load(r#","chartStyle":{"type":"nope","thickness":0.5,"upBody":3}"#).unwrap();
    assert_eq!(s["chartStyle"]["type"], "Candles");
    assert_eq!(s["chartStyle"]["thickness"], 0.5);
    assert_eq!(s["chartStyle"]["upBody"], "#FFFFFF");
    let m = load(r##","movingAverages":[{"id":"11111111-2222-4333-8444-55555555555a","kind":"EMA","length":20.0,"colorHex":"#1"}]"##).unwrap();
    assert_eq!(m["movingAverages"][0]["id"], "11111111-2222-4333-8444-55555555555A");
    assert_eq!(m["movingAverages"][0]["length"], 20);
    assert!(load(r##","movingAverages":[{"id":"x","kind":"EMA","length":20,"colorHex":"#1"}]"##).is_none());
    assert!(load(r##","movingAverages":[{"id":"11111111-2222-4333-8444-555555555555","kind":"EMA","length":20.5,"colorHex":"#1"}]"##).is_none());
}

#[test]
fn shells_write_a_settings_json_the_mac_reads() {
    use chartizer_core::session::{demo_bars, Session};
    use chartizer_core::Interval;
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 1, Interval::D1));
    s.command(&json!({"cmd": "addStudy", "kind": "RSI"}));
    s.command(&json!({"cmd": "addStudy", "kind": "VWAP"}));
    s.add_compare("QQQ");
    let text = chartizer_core::sync::overlay("", &s.settings_json());
    let state = u::settings_load(&text).expect("the Mac can read what the shells save");
    assert_eq!(state["studies"].as_array().unwrap().len(), 2);
    assert_eq!(state["compareSymbols"], json!(["QQQ"]));
    // Written as the Mac writes it: what the Mac reads back and saves gives the same bytes (but for the shells' own keys).
    let mut mac = state.clone();
    mac["magnet"] = serde_json::from_str::<serde_json::Value>(&text).unwrap()["magnet"].clone();
    assert_eq!(u::settings_text(&mac), text);
    // The lock is the shells' too: another device's lock comes in with the settings, and this device's goes out.
    let theirs: serde_json::Value = serde_json::from_str(&text.replace("\"locked\" : false", "\"locked\" : true")).unwrap();
    s.apply_settings(&theirs);
    assert!(s.locked);
    assert_eq!(u::settings_load(&chartizer_core::sync::overlay(&text, &s.settings_json())).unwrap()["locked"], true);
}
