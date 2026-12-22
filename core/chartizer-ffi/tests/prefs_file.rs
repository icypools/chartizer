//! prefs.json as every app reads and writes it: `prefsEdit`, `prefsValues`, the session's `readPrefs`, the reset's
//! keys, a source menu's pick and the futures curve's overlays.

use chartizer_ffi::call;
use serde_json::{json, Value};

fn parsed(r: &Value) -> Value {
    serde_json::from_str(r["prefs"].as_str().unwrap()).unwrap()
}

#[test]
fn edits_keep_the_rest_and_leave_defaults_out() {
    let r = call(&json!({"fn": "prefsEdit", "prefs": r#"{"mine": 1, "fin.tab": "x", "watchlist.collapsed": ["a"]}"#,
        "set": {"fin.tab": null, "watchlist.collapsed": [], "chart.eth": true, "dark": true}}));
    assert_eq!(parsed(&r), json!({"mine": 1, "chart.eth": true}));
    let v = call(&json!({"fn": "prefsValues", "prefs": "{}", "keys": ["curve.overlays", "draw.railCollapsed"]}));
    assert_eq!(v, json!({"curve.overlays": "1M", "draw.railCollapsed": false}));
}

#[test]
fn a_chart_takes_the_file_as_it_is() {
    let mut s = chartizer_core::session::Session::default();
    let fresh = s.command(&json!({"cmd": "prefs"}));
    s.command(&json!({"cmd": "readPrefs", "text": r#"{"chart.rightMargin": 12, "chart.eth": true, "tf.favorites": ["D"], "indicator.movingAverages": "9 EMA"}"#}));
    let r = s.command(&json!({"cmd": "prefs"}));
    assert_eq!((&r["chart.rightMargin"], &r["tf.favorites"]), (&json!(12), &json!(["D"])));
    s.command(&json!({"cmd": "readPrefs", "text": "{}"}));
    assert_eq!(s.command(&json!({"cmd": "prefs"})), fresh, "what the file doesn't have is the default again");
    let reset = s.command(&json!({"cmd": "resetPrefs"}));
    assert!(reset["file"].as_object().unwrap().contains_key("screener.screens"));
    assert!(reset["file"].get("watchlist.flags").is_none(), "the watchlists' flags stay");
}

#[test]
fn a_source_pick_gives_the_key_to_save() {
    let pick = |prefs: &str, sym: &str, id: &str| call(&json!({"fn": "swift.feedPick", "prefs": prefs, "symbol": sym, "id": id}));
    let r = pick("{}", "NAS100", "indexFeed:cash");
    assert_eq!(r["prefs"], json!({"index.feeds": {"NAS100": "cash"}}));
    assert_eq!(pick(&r["prefs"].to_string(), "NAS100", "indexFeed:automatic")["prefs"], json!({"index.feeds": null}));
    assert_eq!(pick("{}", "COINBASE:BTCUSD", "feed:KRAKEN:BTCUSD")["prefs"], json!({"crypto.feeds": {"COINBASE:BTCUSD": "KRAKEN:BTCUSD"}}));
    assert_eq!(pick("{}", "COINBASE:BTCUSD", "feed:")["prefs"], json!({"crypto.feeds": null}));
    assert_eq!(pick("{}", "NAS100", "addRow:NQ1!")["listEdit"], json!({"op": "add", "symbol": "NQ1!"}));
    pick("{}", "NAS100", "indexFeed:automatic");
}

#[test]
fn the_curve_window() {
    let v = call(&json!({"fn": "curveView", "symbol": "CL1!", "demo": true, "overlays": "1M,1Y", "hover": 100.0}));
    assert_eq!((&v["count"], &v["today"]["title"]), (&json!(24), &json!("Today")));
    assert!(v["tip"].is_object());
    assert_eq!(call(&json!({"fn": "curveView", "symbol": "AAPL"}))["empty"], "No futures curve for this symbol.");
    assert_eq!(call(&json!({"fn": "curveToggle", "overlays": "1M", "id": "1W"}))["overlays"], "1W,1M");
}
