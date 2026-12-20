//! AI control tools added with the scale switches, timeframes, futures names, volume profiles, net dollar volume, custom
//! themes, folder sync and the grid (the tests take turns: the undo history is shared).

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use chartizer_ffi::control::{registry, run};
use serde_json::{json, Value};

fn go(s: &mut Session, cmd: &str, args: Value, state: Value) -> Value {
    run(Some(s), &json!({"command": cmd, "args": args, "state": state}))
}

/// The tests here share the process-wide agent undo stack and edit history (control.rs `UNDO`, more.rs `HISTORY`):
/// run in parallel, one test's `undo` could pop another's snapshot. They take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn new_tools() {
    let _serial = serial();
    let names: Vec<&str> = registry().iter().map(|c| c.name).collect();
    for n in ["get_price_scale", "set_price_scale", "set_visibility", "get_timeframes", "describe_symbol", "get_volume_profile", "get_net_volume",
              "get_theme", "create_theme", "update_theme", "delete_theme", "export_theme", "import_theme", "sync_status", "sync_now",
              "set_sync_enabled", "set_grid", "select_chart", "set_chart_sync"] {
        assert!(names.contains(&n), "{n} missing");
    }
    // Keys, sign-ins and the AI switch stay out of reach.
    // (disconnect_broker only forgets a sign-in; nothing can set one.)
    assert!(!names.iter().any(|n| (n.contains("broker") && *n != "disconnect_broker") || n.contains("ai_control") || n.contains("key")));

    let mut s = Session::new(false);
    s.size = (1000.0, 700.0);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 3, Interval::D1));
    let st = json!({"demo": true});

    // Price scale: stretch 2 doubles the fitted span; undo puts auto back.
    let r = go(&mut s, "set_price_scale", json!({"stretch": 2}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["mutates"], true);
    assert!((r["result"]["stretch"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    assert!(!s.chart.options.auto_scale);
    assert_eq!(go(&mut s, "undo", json!({}), st.clone())["ok"], true);
    assert!(s.chart.options.auto_scale && s.chart.manual_range.is_none());
    assert_eq!(go(&mut s, "get_price_scale", json!({}), st.clone())["result"]["auto"], true);
    // Scale toggles (existing set_toggles) and visibility.
    assert_eq!(go(&mut s, "set_toggles", json!({"invert": true}), st.clone())["result"]["invert"], true);
    let r = go(&mut s, "set_visibility", json!({"key": "volume", "visible": false}), st.clone());
    assert_eq!(r["changes"]["prefs"], true);
    assert!(!s.chart.show_volume);
    assert_eq!(go(&mut s, "set_visibility", json!({"key": "bogus", "visible": false}), st.clone())["ok"], false);
    // Timeframes: starred through set_preferences, read with get_timeframes.
    let r = go(&mut s, "set_preferences", json!({"favorite_timeframes": ["1h", "D", "2W"], "show_futures_names": false}), st.clone());
    assert_eq!(r["result"]["favorite_timeframes"], json!(["1h", "D", "2W"]), "{r}");
    assert!(!s.prefs.show_futures_names);
    assert_eq!(go(&mut s, "get_timeframes", json!({}), st.clone())["result"]["favorites"], json!(["1h", "D", "2W"]));
    // A timeframe of the person's own: added, charted, folded away and removed.
    let r = go(&mut s, "add_timeframe", json!({"timeframe": "90m"}), st.clone());
    assert_eq!(r["result"]["custom"], json!(["90m"]), "{r}");
    assert_eq!(r["changes"]["prefs"], true);
    assert_eq!(s.prefs.custom_intervals, ["90m"]);
    assert_eq!(go(&mut s, "add_timeframe", json!({"timeframe": "15m"}), st.clone())["ok"], false);
    assert_eq!(go(&mut s, "add_timeframe", json!({"timeframe": "30s"}), st.clone())["ok"], false);
    let r = go(&mut s, "set_timeframe", json!({"timeframe": "90m"}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(s.interval.name(), "90m");
    let r = go(&mut s, "fold_timeframe_group", json!({"group": "Minutes"}), st.clone());
    assert_eq!(r["result"]["collapsed"], json!(["Minutes"]), "{r}");
    assert_eq!(r["result"]["current"], "90m");
    let r = go(&mut s, "remove_timeframe", json!({"timeframe": "90m"}), st.clone());
    assert_eq!(r["result"]["custom"], json!([]), "{r}");
    assert_eq!(go(&mut s, "remove_timeframe", json!({"timeframe": "90m"}), st.clone())["ok"], false);
    assert_eq!(go(&mut s, "fold_timeframe_group", json!({"group": "Minutes", "folded": false}), st.clone())["result"]["collapsed"], json!([]));
    assert_eq!(go(&mut s, "set_timeframe", json!({"timeframe": "D"}), st.clone())["ok"], true);
    // Futures names.
    let d = run(None, &json!({"command": "describe_symbol", "args": {"symbol": "ZCZ26"}, "state": st}));
    assert_eq!(d["result"]["futures_root"], "ZC");
    assert_eq!(d["result"]["name"], "Corn Futures");
    // Volume profile with its options; the shell is told to load the finer bars.
    let r = go(&mut s, "add_indicator", json!({"name": "Volume Profile (Fixed Period)", "period": "W", "placement": "left", "prior_levels": true}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["changes"]["extras"], true);
    let id = r["result"]["id"].as_str().unwrap().to_string();
    assert_eq!(s.studies[0].vp_options().left, true);
    assert_eq!(s.studies[0].profile_period(Interval::D1), Interval::W1);
    let v = go(&mut s, "get_volume_profile", json!({"id": id, "count": 2, "rows": false}), st.clone());
    assert_eq!(v["result"]["profiles"].as_array().unwrap().len(), 2, "{v}");
    assert!(v["result"]["profiles"][0]["poc"].is_number());
    assert!(v["result"]["profiles"][0].get("rows").is_none());
    // Net dollar volume (demo data).
    let n = run(None, &json!({"command": "get_net_volume", "args": {"symbol": "SPY", "count": 5}, "state": st}));
    assert_eq!(n["result"]["bars"].as_array().unwrap().len(), 5, "{n}");
    let r = go(&mut s, "add_indicator", json!({"name": "Net Dollar Volume", "mode": "gross"}), st.clone());
    assert_eq!(s.studies[1].net_volume_options().mode, chartizer_core::net_volume::Mode::Gross, "{r}");
    // Custom themes: create (picked), update, export / import, delete; undo restores.
    chartizer_ffi::call(&json!({"fn": "themesLoad", "file": "[]"}));
    let r = go(&mut s, "create_theme", json!({"name": "Agent", "from": "solar", "dark": {"background": "#101010"}}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["changes"]["themes"].as_str().unwrap().contains("#101010"));
    assert!(s.prefs.dark_theme.starts_with("custom-"));
    let r = go(&mut s, "update_theme", json!({"theme": "Agent", "name": "Agent 2", "light": {"background": "#fafafa"}}), st.clone());
    assert_eq!(r["result"]["name"], "Agent 2");
    let ex = go(&mut s, "export_theme", json!({"theme": "Agent 2"}), st.clone());
    let im = go(&mut s, "import_theme", json!({"json": ex["result"]}), st.clone());
    assert_eq!(im["ok"], true, "{im}");
    assert_eq!(go(&mut s, "delete_theme", json!({"theme": "Agent 2"}), st.clone())["ok"], true);
    let u = go(&mut s, "undo", json!({}), st.clone());
    assert!(u["changes"]["themes"].as_str().unwrap().contains("Agent 2"));
    // Sync needs the app's folder; with it, status and the switch work (scratch folder).
    assert_eq!(go(&mut s, "sync_status", json!({}), st.clone())["ok"], false);
    let dir = std::env::temp_dir().join(format!("cz-sync-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sst = json!({"demo": true, "localDir": dir.display().to_string()});
    assert_eq!(go(&mut s, "sync_status", json!({}), sst.clone())["result"]["enabled"], false);
    assert_eq!(go(&mut s, "sync_now", json!({}), sst.clone())["ok"], false);
    let r = go(&mut s, "set_sync_enabled", json!({"enabled": true}), sst.clone());
    assert_eq!(r["result"]["enabled"], true);
    assert_eq!(r["changes"]["sync"]["enabled"], true);
    let _ = std::fs::remove_dir_all(&dir);
    // Grid: the shell applies the change.
    let r = go(&mut s, "set_grid", json!({"groups": [1, 2]}), st.clone());
    assert_eq!(r["result"]["charts"], 3);
    assert!(r["changes"]["grid"]["preset"].is_object());
    let gst = json!({"demo": true, "grid": {"preset": r["changes"]["grid"]["preset"]}});
    assert_eq!(go(&mut s, "select_chart", json!({"chart": 3}), gst.clone())["changes"]["grid"]["select"], 2);
    assert_eq!(go(&mut s, "select_chart", json!({"chart": 4}), gst.clone())["ok"], false);
    assert_eq!(go(&mut s, "set_chart_sync", json!({"symbol": true}), gst)["changes"]["grid"]["sync"]["symbol"], true);
}

#[test]
fn mac_arguments() {
    let _serial = serial();
    let st = json!({"demo": true});
    let mut s = Session::new(true);
    // Unknown parameters are refused with the list of known ones; a shell's own "_" keys pass.
    let r = go(&mut s, "get_zoom", json!({"bogus": 1}), st.clone());
    assert_eq!(r["ok"], false);
    assert!(r["error"].as_str().unwrap().starts_with("get_zoom doesn't take bogus; it takes"), "{r}");
    assert_eq!(go(&mut s, "get_zoom", json!({"_id": 1}), st.clone())["ok"], true);
    // Charts and windows: the active one only.
    let g = json!({"demo": true, "grid": {"cells": 2, "active": 0}});
    let r = go(&mut s, "get_zoom", json!({"chart": 1}), g.clone());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(go(&mut s, "get_zoom", json!({"chart": 3}), g.clone())["error"], "No chart 3; the window has 2");
    assert!(go(&mut s, "get_zoom", json!({"chart": 2}), g.clone())["error"].as_str().unwrap().contains("select_chart 2"));
    assert_eq!(go(&mut s, "select_chart", json!({"chart": 1, "window": 2}), g.clone())["error"], "No window 2; there are 1");
    // A shell with several windows (Windows) says how many.
    let mut g3 = g.clone();
    g3["window_count"] = json!(3);
    assert_ne!(go(&mut s, "select_chart", json!({"chart": 1, "window": 2}), g3.clone())["error"], "No window 2; there are 1");
    assert_eq!(go(&mut s, "select_chart", json!({"chart": 1, "window": 4}), g3)["error"], "No window 4; there are 3");
    // VWAP anchor and bands.
    let r = go(&mut s, "add_indicator", json!({"name": "VWAP", "anchor": "week", "bands": [1], "band_fill": false}), st.clone());
    assert_eq!(r["ok"], true, "{r}");
    let o = s.studies[0].study.vwap.clone().unwrap();
    assert_eq!((o.anchor.as_deref(), o.bands.clone(), o.fill), (Some("W"), vec![true, false, false], false));
    let id = r["result"]["id"].as_str().unwrap().to_string();
    assert_eq!(go(&mut s, "update_indicator", json!({"id": id, "anchor": "nowhere"}), st.clone())["ok"], false);
    // Saved as the default for VWAP: the next one starts from it.
    let ps = json!({"demo": true, "prefsFile": "{}"});
    let r = go(&mut s, "update_indicator", json!({"id": id, "anchor": "month", "save_as_default": true}), ps);
    let file = r["changes"]["prefsFile"].as_str().unwrap_or_default().to_string();
    assert!(file.contains("indicator.defaults") && file.contains("VWAP"), "{r}");
    let r = go(&mut s, "add_indicator", json!({"name": "VWAP"}), json!({"demo": true, "prefsFile": file}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(s.studies[1].study.vwap.clone().unwrap().anchor.as_deref(), Some("M"));
    // Time zone: no zone reads it.
    let z = go(&mut s, "set_time_zone", json!({}), st.clone());
    assert!(z["result"]["zone"].is_string(), "{z}");
    // save_layout without a name on the built-in Default is refused.
    let l = go(&mut s, "save_layout", json!({}), st.clone());
    assert!(l["error"].as_str().unwrap_or("").contains("Default"), "{l}");
}

/// The edit history for a shell that keeps its own state (the Mac): the core keeps its snapshots, makes bursts one
/// step, keeps redo and the agent's stack, and hands back the snapshot to restore.
#[test]
fn token_history() {
    let _serial = serial();
    let h = |args: Value| run(None, &json!({"command": "history", "args": args}))["result"].clone();
    h(json!({"op": "clear"}));
    assert_eq!(h(json!({"op": "note", "snap": {"n": 1}}))["pushed"], true);
    // Within a second: the same step.
    let r = h(json!({"op": "note", "snap": {"n": 2}}));
    assert_eq!(r["pushed"], false);
    assert_eq!(r["can_undo"], true);
    // Undo puts snapshot 1 back and keeps the state now for redo.
    let r = h(json!({"op": "undo", "snap": {"n": 3}}));
    assert_eq!(r["restore"], json!({"n": 1}));
    assert_eq!((r["can_undo"].clone(), r["can_redo"].clone()), (json!(false), json!(true)));
    let r = h(json!({"op": "undo", "snap": {"n": 4}}));
    assert_eq!(r["restore"], Value::Null);
    let r = h(json!({"op": "redo", "snap": {"n": 5}}));
    assert_eq!(r["restore"], json!({"n": 3}));
    assert_eq!(r["can_undo"], true);
    // A new change after an undo starts a step at once and forgets the redo side.
    h(json!({"op": "undo", "snap": {"n": 6}}));
    let r = h(json!({"op": "note"}));
    assert_eq!(r["pushed"], true);
    assert_eq!(r["can_redo"], false);
    // A note without its snapshot asks for it (built only when a step starts).
    h(json!({"op": "keep", "snap": {"n": 7}}));
    assert_eq!(h(json!({"op": "undo", "snap": {"n": 8}}))["restore"], json!({"n": 7}));
    // The agent's stack: 30 deep.
    for t in 100..135 {
        h(json!({"op": "agent", "snap": {"n": t}}));
    }
    let r = h(json!({"op": "state"}));
    assert_eq!(r["agent_depth"], 30);
    assert_eq!(h(json!({"op": "agent_undo"}))["restore"], json!({"n": 134}));
    assert_eq!(h(json!({"op": "bogus"})), Value::Null);
    // The undo tools on that history.
    h(json!({"op": "note", "snap": {"n": 1}}));
    let st = json!({"shellHistory": true, "shellSnap": {"n": 9}});
    let r = run(None, &json!({"command": "undo", "args": {}, "state": st}));
    assert_eq!((r["result"].clone(), r["changes"]["restore"].clone()), (json!("undone"), json!({"n": 133})));
    let r = run(None, &json!({"command": "undo_edit", "args": {}, "state": st}));
    assert_eq!(r["changes"]["restore"], json!({"n": 1}), "{r}");
    assert_eq!(r["result"], json!({"can_undo": false, "can_redo": true}));
    let r = run(None, &json!({"command": "redo_edit", "args": {}, "state": st}));
    assert_eq!(r["changes"]["restore"], json!({"n": 9}));
    h(json!({"op": "clear"}));
    assert_eq!(h(json!({"op": "agent_undo"}))["restore"], Value::Null);
    let r = run(None, &json!({"command": "undo", "args": {}, "state": st}));
    assert_eq!(r["error"], "Nothing to undo");
    assert_eq!(run(None, &json!({"command": "redo_edit", "args": {}, "state": st}))["error"], "Nothing to redo");
}
