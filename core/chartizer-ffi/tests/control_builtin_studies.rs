//! AI control of the moving-average set and the volume with the ordinary indicator tools (list_indicator_types,
//! add_indicator, update_indicator, remove_indicator; get_state's moving_averages and volume) and undo; reset_to_defaults brings both back.
//! One test: the undo history is process-wide.

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use chartizer_ffi::control::run;
use serde_json::{json, Value};

fn go(s: &mut Session, cmd: &str, args: Value) -> Value {
    run(Some(s), &json!({"command": cmd, "args": args, "state": {"demo": true}}))
}

/// What get_state says is on the chart: "ma" while it lists moving averages, "volume" while `volume` is true, then
/// the other indicators' ids.
fn ids(s: &mut Session) -> Vec<String> {
    let st = go(s, "get_state", json!({}))["result"].clone();
    let mut v = vec![];
    if !st["moving_averages"].as_array().unwrap().is_empty() {
        v.push("ma".to_string());
    }
    if st["volume"] == true {
        v.push("volume".to_string());
    }
    v.extend(st["indicators"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()));
    v
}

#[test]
fn volume_and_averages_through_the_indicator_tools() {
    let mut s = Session::new(false);
    s.size = (1000.0, 700.0);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 3, Interval::D1));
    // A new chart has the volume only; this one has the moving-average set on too.
    assert_eq!(ids(&mut s), ["volume"]);
    s.reset_averages();

    // Listed with the library, and on the chart as indicators.
    let types = go(&mut s, "list_indicator_types", json!({}));
    let names: Vec<&str> = types["result"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(&names[..2], ["Moving averages", "Volume"]);
    assert_eq!(ids(&mut s), ["ma", "volume"]);

    // Remove the volume by name: undoable.
    let r = go(&mut s, "remove_indicator", json!({"id": "Volume"}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["mutates"], true);
    assert_eq!(r["result"]["indicators"], 1);
    assert!(!s.volume && !s.chart.show_volume);
    assert_eq!(go(&mut s, "remove_indicator", json!({"id": "volume"}))["ok"], false, "already off");
    assert_eq!(go(&mut s, "undo", json!({}))["ok"], true);
    assert!(s.volume && s.chart.show_volume);

    // Remove the averages by id, add them back by name (the shipped set), undo both ways.
    go(&mut s, "remove_indicator", json!({"id": "ma"}));
    assert!(s.averages.is_empty());
    assert_eq!(ids(&mut s), ["volume"]);
    let r = go(&mut s, "add_indicator", json!({"name": "Moving averages"}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["id"], "ma");
    assert_eq!(r["result"]["moving_averages"].as_array().unwrap().len(), 1);
    assert_eq!(go(&mut s, "add_indicator", json!({"name": "MA"}))["ok"], false, "one set per chart");
    assert_eq!(go(&mut s, "undo", json!({}))["ok"], true);
    assert!(s.averages.is_empty());
    assert_eq!(go(&mut s, "undo", json!({}))["ok"], true);
    assert_eq!(s.averages.len(), 1);

    // Show / hide with update_indicator; their parameters aren't update_indicator's.
    let r = go(&mut s, "update_indicator", json!({"id": "volume", "visible": false}));
    assert_eq!(r["result"]["visible"], false, "{r}");
    assert!(s.volume && !s.chart.show_volume && s.prefs.is_hidden("volume"));
    assert_eq!(go(&mut s, "update_indicator", json!({"id": "volume", "params": {"Length": 3}}))["ok"], false);
    assert_eq!(go(&mut s, "update_indicator", json!({"id": "ma", "color": "#112233"}))["ok"], false);
    go(&mut s, "update_indicator", json!({"id": "volume", "visible": true}));
    assert!(s.chart.show_volume);

    // 'all' removes every indicator, these too; one undo brings them all back.
    go(&mut s, "add_indicator", json!({"name": "RSI"}));
    let r = go(&mut s, "remove_indicator", json!({"all": true}));
    assert_eq!(r["result"]["indicators"], 0, "{r}");
    assert!(!s.volume && s.averages.is_empty() && s.studies.is_empty());
    go(&mut s, "undo", json!({}));
    assert!(s.volume && s.averages.len() == 1 && s.studies.len() == 1);

    // Volume back by add_indicator after a removal.
    go(&mut s, "remove_indicator", json!({"id": "vol"}));
    let r = go(&mut s, "add_indicator", json!({"name": "volume"}));
    assert_eq!((r["result"]["id"].as_str(), r["result"]["name"].as_str()), (Some("volume"), Some("Volume")), "{r}");
    assert!(s.volume);

    // Reset to defaults brings both back.
    go(&mut s, "remove_indicator", json!({"id": "volume"}));
    go(&mut s, "remove_indicator", json!({"id": "ma"}));
    assert_eq!(go(&mut s, "reset_to_defaults", json!({}))["ok"], true);
    assert!(s.volume && s.averages.len() == 1 && s.studies.is_empty());
    assert_eq!(ids(&mut s), ["ma", "volume"]);
}
