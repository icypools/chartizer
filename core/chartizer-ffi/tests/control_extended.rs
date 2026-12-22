//! AI control of the extended-hours price line: get_state reads the price, set_setting (chart, extended_price_line)
//! toggles the line with undo. And what set_setting never reaches.

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::symbols::LiveQuote;
use chartizer_core::Interval;
use chartizer_ffi::control::run;
use serde_json::{json, Value};

fn go(s: &mut Session, cmd: &str, args: Value, state: Value) -> Value {
    run(Some(s), &json!({"command": cmd, "args": args, "state": state}))
}

#[test]
fn read_and_toggle_with_undo() {
    let mut s = Session::new(false);
    s.size = (1000.0, 700.0);
    s.symbol = "AVGO".into();
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 3, Interval::D1));
    let close = s.chart.bars.last().unwrap().close;
    let ext = (close * 1.01 * 100.0).round() / 100.0;
    s.set_live_quote("AVGO", Some(LiveQuote { price: close, time: Some(1.0), ext: Some(ext), ext_time: Some(2.0), session: Some("post".into()) }));
    let st = json!({"demo": true});

    let r = go(&mut s, "get_state", json!({}), st.clone());
    assert_eq!(r["result"]["extended_price"], json!({"price": ext, "session": "post", "shown": true}), "{r}");
    let r = go(&mut s, "get_settings", json!({"section": "chart"}), st.clone());
    assert_eq!(r["result"]["chart"]["settings"]["extended_price_line"]["value"], json!(true), "{r}");

    let r = go(&mut s, "set_setting", json!({"section": "chart", "key": "extended_price_line", "value": false}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["mutates"], true);
    assert_eq!(r["changes"]["prefs"], true);
    assert!(!s.prefs.ext_price_line);
    assert_eq!(go(&mut s, "get_state", json!({}), st.clone())["result"]["extended_price"]["shown"], json!(false));
    assert_eq!(go(&mut s, "undo", json!({}), st.clone())["ok"], true);
    assert!(s.prefs.ext_price_line, "undo turns it back on");

    // Intraday: none to read.
    s.interval = Interval::H1;
    assert_eq!(go(&mut s, "get_state", json!({}), st.clone())["result"]["extended_price"], Value::Null);
}

/// Whether keys, the FRED key and the AI-control switch are set can be read, never their values, and none can be changed.
#[test]
fn secrets_stay_out_of_reach() {
    let mut s = Session::new(false);
    let st = json!({"demo": true, "shellUndo": true, "prefsFile": "{}"});
    let mut set = |section: &str, key: &str, value: Value| go(&mut s, "set_setting", json!({"section": section, "key": key, "value": value}), st.clone());
    for (section, key) in [("data", "fred_key_set"), ("ai", "ai_control"), ("data", "broker_status")] {
        let r = set(section, key, json!("true"));
        assert_eq!(r["error"], json!(format!("{key} can only be changed by the person in Settings")));
        assert_eq!(r["changes"], json!({}));
    }
    for (section, key) in [("data", "fred_key"), ("data", "secContact"), ("ai", "aiControl"), ("data", "password"), ("data", "api_key")] {
        assert!(set(section, key, json!("x"))["error"].as_str().unwrap_or("").starts_with("No setting"), "{key}");
    }
    assert_eq!(set("chart", "right_margin", json!(51))["error"], "value: 0 to 50");
    assert_eq!(set("appearance", "light_theme", json!("paper-dark"))["error"], "value: a light theme id");
    assert_eq!(set("chart", "time_zone", json!("europe/london"))["result"]["chart"]["settings"]["time_zone"]["value"], "Europe/London");
    let r = go(&mut s, "set_preferences", json!({"extended_hours_opacity": 90, "legend_folded": true, "favorite_timeframes": ["1d", "60m"]}), st.clone());
    assert_eq!((r["result"]["extended_hours_opacity"].clone(), r["result"]["favorite_timeframes"].clone()), (json!(40.0), json!(["1h", "D"])));
    assert!(r["changes"]["prefsFile"].as_str().is_some_and(|t| t.contains("chart.legendFolded")), "{r}");
    let all = go(&mut s, "get_settings", json!({}), st)["result"].clone();
    assert_eq!(all["data"]["settings"]["fred_key_set"]["settable"], false);
    let text = all.to_string().to_lowercase();
    assert!(!["password", "api_key", "secret"].iter().any(|w| text.contains(w)));
}
