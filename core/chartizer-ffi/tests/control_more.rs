//! The commands ported from the Mac app (control/more.rs): the tool list against the Swift one
//! (fixtures/swift-tools.json, recorded from AppCommands.all by ControlToolsTests), each command's parameters and
//! answers, the shell interface, and undo_edit / redo_edit. The stateful part is one test: the histories are shared.

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use chartizer_ffi::control::{self, run, tools, validate};
use serde_json::{json, Map, Value};

fn swift_tools() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!("fixtures/swift-tools.json")).unwrap().as_array().unwrap().clone()
}

const PORTED: &str = "add_option_leg apply_preset build_strategy clear_pane_interval close_tab close_window collapse_section delete_strategy \
    disconnect_broker export_settings get_perp_stats get_portfolio_series get_settings get_visual_order import_settings list_crypto_feeds \
    list_data_sources list_index_feeds list_panes list_strategies list_tabs list_windows load_strategy move_indicator_pane move_pane new_tab \
    new_window open_settings redo_edit remove_option_leg save_strategy select_tab set_crypto_feed set_data_sources set_index_feed \
    set_option_columns set_option_strikes set_pane_interval set_pane_symbol set_payoff_range set_setting set_shared_timeframe \
    set_visual_order show_event_card show_watchlist undo_edit";

fn sorted_required(t: &Value) -> Vec<String> {
    let mut r: Vec<String> = t["inputSchema"]["required"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    r.sort();
    r
}

/// Every Swift tool exists here; the ported ones are identical (name, description, parameters, mutates). The tools both
/// had before keep a few platform wordings (the grid without window numbers): listed so a
/// new difference fails.
/// The tests here share the process-wide agent undo stack and edit history (control.rs `UNDO`, more.rs `HISTORY`):
/// run in parallel, one test's `undo` could pop another's snapshot. They take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn swift_parity() {
    let _serial = serial();
    let swift = swift_tools();
    assert_eq!(swift.len(), 147);
    assert_eq!(tools().as_array().unwrap().len(), 147);
    let ours: Map<String, Value> = tools().as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap().to_string(), t.clone())).collect();
    let ported: Vec<&str> = PORTED.split_whitespace().collect();
    assert_eq!(ported.len(), 46);
    let mut differ = vec![];
    for t in &swift {
        let n = t["name"].as_str().unwrap();
        let o = ours.get(n).unwrap_or_else(|| panic!("{n}: in the Mac app's tools, not in the core's"));
        // Required ones in the Mac's order too: the "it takes" message lists the parameters in that order.
        let same = o == t;
        if ported.contains(&n) {
            assert_eq!(o["description"], t["description"], "{n}");
            assert_eq!(o["inputSchema"]["properties"], t["inputSchema"]["properties"], "{n}");
            assert_eq!(sorted_required(o), sorted_required(t), "{n}");
            assert_eq!(o["mutates"], t["mutates"], "{n}");
        } else if !same {
            differ.push(n.to_string());
        }
    }
    // Every Swift tool is the same in the core (the Mac serves the core's list). Off the Mac, a few descriptions name
    // that platform's own things instead ("this computer", no ⌘): only their wording may differ.
    let platform_wording = ["set_time_zone", "get_zoom", "set_magnet_mode"];
    if !cfg!(target_os = "macos") {
        differ.retain(|n| {
            let (o, t) = (&ours[n.as_str()], swift.iter().find(|t| t["name"] == n.as_str()).unwrap());
            !(platform_wording.contains(&n.as_str()) && o["inputSchema"] == t["inputSchema"] && o["mutates"] == t["mutates"])
        });
    }
    assert!(differ.is_empty(), "differences from the Swift tools: {differ:?}");
}

#[test]
fn validation() {
    let _serial = serial();
    assert!(validate("close_tab", &json!({}), None).unwrap_err().contains("Missing parameter window"));
    assert_eq!(validate("close_window", &json!({"window": "3"}), None).unwrap(), json!({"window": 3}));
    assert_eq!(validate("set_pane_interval", &json!({"chart": 2, "timeframe": "daily"}), None).unwrap(), json!({"chart": 2, "timeframe": "D"}));
    assert_eq!(validate("set_pane_symbol", &json!({"chart": 1, "symbol": " aapl "}), None).unwrap()["symbol"], "AAPL");
    assert!(validate("set_pane_symbol", &json!({"chart": 0, "symbol": "X"}), None).is_err());
    assert!(validate("open_settings", &json!({"section": "keys"}), None).unwrap_err().contains("one of general"));
    assert!(validate("new_window", &json!({"foo": 1}), None).unwrap_err().contains("takes no parameters"));
    assert!(validate("show_event_card", &json!({}), None).unwrap_err().contains("Give a date"));
    assert!(validate("show_event_card", &json!({"type": "next_earnings"}), None).is_ok());
    assert!(validate("show_event_card", &json!({"date": "13/12/2026"}), None).is_err());

    // Without a shell: the core says who runs it and hands back the checked arguments.
    let r = run(None, &json!({"command": "set_shared_timeframe", "args": {"timeframe": "1w"}}));
    assert_eq!(r["shell"], true, "{r}");
    assert_eq!(r["args"]["timeframe"], "W");

    // The number of windows open comes with the request; a panel's symbol and search are upper-cased, an empty one dropped.
    let r = run(None, &json!({"command": "select_tab", "args": {"window": 3}, "state": {"windows": 2}}));
    assert_eq!(r["error"], "No window 3; there are 2");
    assert_eq!(validate("open_panel", &json!({"panel": "search", "query": "aap", "symbol": " "}), None).unwrap(), json!({"panel": "search", "query": "AAP"}));
    assert_eq!(control::other_chart("set_zoom", &json!({"chart": 2}), 0, 4), Some(1));
    assert_eq!(control::other_chart("set_zoom", &json!({"chart": 1}), 0, 4), None);
}

fn go(s: &mut Session, state: &Value, cmd: &str, args: Value) -> Value {
    run(Some(s), &json!({"command": cmd, "args": args, "state": state}))
}

#[test]
fn ported_commands() {
    let _serial = serial();
    control::clear_undo();
    control::clear_history();
    let dir = std::env::temp_dir().join(format!("chartizer-control-more-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new(false);
    s.size = (1000.0, 700.0);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 5, Interval::D1));
    let mut state = json!({"demo": true, "prefsFile": "{}", "strategies": "", "portfolios": "", "watchlists": "", "layouts": ""});
    let keep = |state: &mut Value, r: &Value| {
        for k in ["prefsFile", "strategies", "portfolios"] {
            if r["changes"][k].is_string() {
                state[k] = r["changes"][k].clone();
            }
        }
    };

    // Panes: the price chart moves among the indicator panes; heights clamp.
    let rsi = go(&mut s, &state, "add_indicator", json!({"name": "RSI"}))["result"]["id"].as_str().unwrap().to_string();
    let macd = go(&mut s, &state, "add_indicator", json!({"name": "MACD"}))["result"]["id"].as_str().unwrap().to_string();
    let p = go(&mut s, &state, "list_panes", json!({}));
    let ids: Vec<&str> = p["result"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["price", rsi.as_str(), macd.as_str()], "{p}");
    let p = go(&mut s, &state, "move_pane", json!({"id": "price", "index": 2}));
    let ids: Vec<&str> = p["result"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [rsi.as_str(), macd.as_str(), "price"], "{p}");
    assert_eq!(p["mutates"], true);
    let p = go(&mut s, &state, "move_indicator_pane", json!({"id": "MACD", "direction": "down", "height": 5000}));
    assert_eq!(p["result"][2]["id"], macd.as_str(), "{p}");
    assert_eq!(p["result"][2]["height"], 600.0);
    assert!(go(&mut s, &state, "move_pane", json!({"id": "nope"}))["error"].as_str().unwrap().contains("No indicator"));

    // Visual order in prefs.json "chart.layers".
    go(&mut s, &state, "add_indicator", json!({"name": "Bollinger Bands"}));
    let v = go(&mut s, &state, "get_visual_order", json!({}));
    let names: Vec<&str> = v["result"]["back_to_front"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names.first(), Some(&"Volume"), "{v}");
    assert_eq!(names.last(), Some(&"Drawings"));
    assert_eq!(v["result"]["custom"], false);
    let v = go(&mut s, &state, "set_visual_order", json!({"item": "volume", "move": "front"}));
    assert_eq!(v["result"]["back_to_front"].as_array().unwrap().last().unwrap()["item"], "volume", "{v}");
    assert_eq!(v["result"]["custom"], true);
    assert!(v["changes"]["prefsFile"].as_str().unwrap().contains("chart.layers"));
    // The chart draws in that order (Chart::layers).
    assert_eq!(s.chart.layers.last().map(String::as_str), Some("volume"));
    keep(&mut state, &v);
    let v = go(&mut s, &state, "set_visual_order", json!({"item": "volume", "move": "forward"}));
    assert_eq!(v["error"], "Volume is already at the front", "{v}");
    let v = go(&mut s, &state, "set_visual_order", json!({"reset": true}));
    assert_eq!(v["result"]["custom"], false);
    assert!(!v["changes"]["prefsFile"].as_str().unwrap().contains("chart.layers"));
    assert_eq!(s.chart.layers.first().map(String::as_str), Some("volume"));
    keep(&mut state, &v);

    // Watchlist sections.
    let r = go(&mut s, &state, "collapse_section", json!({"name": "stocks", "collapsed": true}));
    assert_eq!(r["result"], "ok");
    assert!(r["changes"]["prefsFile"].as_str().unwrap().contains("STOCKS"));
    keep(&mut state, &r);

    // Settings: sections, read-only keys, values.
    let g = go(&mut s, &state, "get_settings", json!({}));
    for sec in control::SECTIONS {
        assert!(g["result"][sec]["settings"].is_object(), "{sec}: {g}");
    }
    assert_eq!(g["result"]["ai"]["settings"]["ai_control"]["settable"], false);
    assert!(!g.to_string().contains("secContact\""), "no key or email values");
    let r = go(&mut s, &state, "set_setting", json!({"section": "ai", "key": "ai_control", "value": "false"}));
    assert_eq!(r["error"], "ai_control can only be changed by the person in Settings");
    let r = go(&mut s, &state, "set_setting", json!({"section": "data", "key": "broker_status", "value": "x"}));
    assert!(r["error"].as_str().unwrap().contains("only be changed by the person"));
    let r = go(&mut s, &state, "set_setting", json!({"section": "chart", "key": "right_margin", "value": "12"}));
    assert_eq!(r["result"]["chart"]["settings"]["right_margin"]["value"], 12, "{r}");
    assert_eq!(s.prefs.right_margin, 12);
    let r = go(&mut s, &state, "set_setting", json!({"section": "appearance", "key": "mode", "value": "purple"}));
    assert_eq!(r["error"], "value: system, light or dark");
    let flash = s.prefs.flash_ticks;
    let r = go(&mut s, &state, "set_setting", json!({"section": "general", "key": "flash_ticks", "value": if flash { "off" } else { "on" }}));
    assert_eq!(r["result"]["general"]["settings"]["flash_ticks"]["value"], !flash, "{r}");
    let r = go(&mut s, &state, "get_settings", json!({"section": "Data Sources"}));
    assert_eq!(r["result"].as_object().unwrap().len(), 1, "{r}");
    // The FRED API key: AI control sees only whether one is set, and can neither read nor set it.
    chartizer_data::fred::set_key(Some("fakefredkey0123456789abcdef012345"));
    let g = go(&mut s, &state, "get_settings", json!({}));
    assert!(!g.to_string().contains("fakefredkey"), "no FRED key value: {g}");
    assert_eq!(g["result"]["data"]["settings"]["fred_key_set"]["value"], true, "{g}");
    assert_eq!(g["result"]["data"]["settings"]["fred_key_set"]["settable"], false);
    let r = go(&mut s, &state, "set_setting", json!({"section": "data", "key": "fred_key_set", "value": "false"}));
    assert!(r["error"].as_str().unwrap().contains("only be changed by the person"), "{r}");
    for key in ["fred_key", "fred_api_key", "fredKey"] {
        let r = go(&mut s, &state, "set_setting", json!({"section": "data", "key": key, "value": "otherkey"}));
        assert!(r["error"].is_string(), "{key}: {r}");
    }
    for cmd in ["fredSetKey", "fredStatus", "set_fred_key"] {
        let r = go(&mut s, &state, cmd, json!({"key": "otherkey"}));
        assert!(r["error"].is_string(), "{cmd}: {r}");
    }
    assert!(!tools().to_string().to_lowercase().contains("fred_key\""), "no FRED key tool");
    assert!(chartizer_data::fred::has_key(), "still the person's key");
    let st = chartizer_ffi::fred_call::call("fredStatus", &json!({}));
    assert!(st["hasKey"] == true && !st.to_string().contains("fakefredkey"), "the shells' status never hands the key back: {st}");
    chartizer_data::fred::set_key(None);

    // undo_edit / redo_edit walk the same history as ⌘Z, agents' changes included.
    let r = go(&mut s, &state, "undo_edit", json!({}));
    assert_eq!(r["result"], json!({"can_undo": true, "can_redo": true}), "{r}");
    assert_eq!(s.prefs.flash_ticks, flash, "{r}");
    let r = go(&mut s, &state, "redo_edit", json!({}));
    assert_eq!(s.prefs.flash_ticks, !flash, "{r}");
    assert_eq!(r["result"]["can_redo"], false);
    assert_eq!(go(&mut s, &state, "redo_edit", json!({}))["error"], "Nothing to redo");
    // A person's change is undone too: the shell says where it starts from and that something was saved.
    let edit = |s: &mut Session, state: &Value, cmd: &str| run(Some(s), &json!({"command": cmd, "state": state}))["result"].clone();
    edit(&mut s, &state, "edit_base");
    s.prefs.right_margin = 30;
    let view = (s.chart.visible_count, s.chart.right_offset);
    assert_eq!(edit(&mut s, &state, "edit_changed"), json!({"can_undo": true, "can_redo": false}));
    s.chart.right_offset += 5.0;
    go(&mut s, &state, "undo_edit", json!({}));
    assert_eq!(s.prefs.right_margin, 12);
    assert_eq!(s.chart.right_offset, view.1 + 5.0, "where the chart is scrolled to stays");
    go(&mut s, &state, "redo_edit", json!({}));
    assert_eq!(s.prefs.right_margin, 30);
    // One not said yet is noted by the undo itself; scrolling, or another chart of the grid, is no step.
    edit(&mut s, &state, "edit_base");
    s.prefs.right_margin = 40;
    go(&mut s, &state, "undo_edit", json!({}));
    assert_eq!(s.prefs.right_margin, 30);
    let depth = |s: &mut Session, state: &Value| run(Some(s), &json!({"command": "edit_changed", "state": state}))["result"]["can_redo"].clone();
    edit(&mut s, &state, "edit_base");
    s.chart.right_offset += 5.0;
    assert_eq!(depth(&mut s, &state), true, "a scroll keeps the redo side");
    let mut other = state.clone();
    other["grid"] = json!({"active": 1, "cells": 2});
    s.prefs.right_margin = 50;
    assert_eq!(depth(&mut s, &other), true, "another chart came to the front");
    s.prefs.right_margin = 12;
    edit(&mut s, &state, "edit_base");
    // An applied layout is a step also when it makes another chart the active one: undo and redo hand back the window.
    let chart = |sym: &str| json!({"symbol": sym, "interval": "1 day", "studies": []});
    let (mut win, mut cells) = (chartizer_core::window::Window::default(), vec![chart("AAPL")]);
    win.run(&mut cells, &json!({"op": "preset", "preset": {"groups": [2]}})).unwrap();
    win.run(&mut cells, &json!({"op": "activate", "cell": 1})).unwrap();
    let before = win.snapshot(&cells);
    win.run(&mut cells, &json!({"op": "layout", "layout": chart("NVDA")})).unwrap();
    let after = win.snapshot(&cells);
    assert_eq!((cells.len(), before["cells"].as_array().unwrap().len()), (1, 2));
    edit(&mut s, &other, "edit_changed");
    let mut now = state.clone();
    now["window"] = after.clone();
    let r = go(&mut s, &now, "undo_edit", json!({}));
    assert_eq!(r["changes"]["window"], before, "{r}");
    now["window"] = before;
    assert_eq!(go(&mut s, &now, "redo_edit", json!({}))["changes"]["window"], after);
    // An agent's, applied by the app after the command made its step.
    s.prefs.right_margin = 20;
    edit(&mut s, &state, "edit_changed");
    win.run(&mut cells, &json!({"op": "layout", "layout": chart("AMD")})).unwrap();
    edit(&mut s, &state, "edit_base");
    assert_eq!(go(&mut s, &now, "undo_edit", json!({}))["changes"]["window"], after);
    edit(&mut s, &state, "edit_base");
    // Undoing a visual-order change puts the live chart's order back too (it lives in prefs.json).
    let v = go(&mut s, &state, "set_visual_order", json!({"item": "volume", "move": "front"}));
    keep(&mut state, &v);
    assert_eq!(s.chart.layers.last().map(String::as_str), Some("volume"));
    let r = go(&mut s, &state, "undo_edit", json!({}));
    assert!(!r["changes"]["prefsFile"].as_str().unwrap().contains("chart.layers"), "{r}");
    keep(&mut state, &r);
    assert!(s.prefs.layers.is_empty());
    assert_eq!(s.chart.layers.first().map(String::as_str), Some("volume"));
    let r = go(&mut s, &state, "redo_edit", json!({}));
    keep(&mut state, &r);
    assert_eq!(s.chart.layers.last().map(String::as_str), Some("volume"), "{r}");
    let r = go(&mut s, &state, "set_visual_order", json!({"reset": true}));
    keep(&mut state, &r);

    // Options builder (demo chains).
    let b = run(None, &json!({"command": "build_strategy", "args": {"symbol": "SPY", "preset": "Iron Condor"}, "state": state}));
    assert_eq!(b["ok"], true, "{b}");
    assert_eq!(b["result"]["legs"].as_array().unwrap().len(), 4);
    assert!(b["result"]["net"].as_str().unwrap().starts_with("credit"), "{b}");
    assert_eq!(b["result"]["model"], "Black-Scholes");
    assert!(b["result"]["payoff"].as_array().unwrap().len() >= 20);
    assert_eq!(b["changes"]["panel"], "options");
    assert_eq!(b["mutates"], true);
    // The window shows the strategy the agent built (it is the same one), and the agent what the person changed.
    assert_eq!(b["changes"]["options"], true);
    let w = chartizer_ffi::call(&json!({"fn": "optionsDo", "op": "open", "symbol": "QQQ", "builder": true, "demo": true}));
    assert_eq!((w["strategy"]["legs"].as_array().unwrap().len(), w["symbol"].as_str(), w["load"].as_bool()), (4, Some("SPY"), Some(false)), "{w}");
    let undo = chartizer_ffi::call(&json!({"fn": "optionsState"}));
    let w = chartizer_ffi::call(&json!({"fn": "optionsDo", "op": "remove", "i": 0, "have": w["table"]}));
    assert_eq!(w["strategy"]["legs"].as_array().unwrap().len(), 3);
    let p = run(None, &json!({"command": "get_payoff", "args": {}, "state": state}));
    assert_eq!(p["result"]["legs"].as_array().unwrap().len(), 3, "{p}");
    chartizer_ffi::call(&json!({"fn": "optionsState", "set": undo}));
    let b = run(None, &json!({"command": "add_option_leg", "args": {"type": "shares", "quantity": 100, "strike": 500}, "state": state}));
    assert_eq!(b["result"]["legs"][4]["type"], "shares", "{b}");
    assert_eq!(b["result"]["legs"][4]["strike"], Value::Null);
    let b = run(None, &json!({"command": "remove_option_leg", "args": {"leg": 5}, "state": state}));
    assert_eq!(b["result"]["legs"].as_array().unwrap().len(), 4);
    assert_eq!(run(None, &json!({"command": "remove_option_leg", "args": {"leg": 9}, "state": state}))["error"], "No such leg");
    let r = run(None, &json!({"command": "set_payoff_range", "args": {"min": 400, "max": 300}, "state": state}));
    assert_eq!(r["error"], "max must be above min");
    let r = run(None, &json!({"command": "set_payoff_range", "args": {"min": 400, "max": 600, "pnl_min": -500}, "state": state}));
    assert_eq!(r["result"]["min"], 400.0, "{r}");
    assert!(r["result"]["pnl_max"].is_number());
    let r = run(None, &json!({"command": "save_strategy", "args": {"name": "Condor"}, "state": state}));
    assert_eq!(r["result"], json!(["Condor"]), "{r}");
    keep(&mut state, &r);
    let l = run(None, &json!({"command": "list_strategies", "state": state}));
    assert_eq!(l["result"][0]["symbol"], "SPY", "{l}");
    run(None, &json!({"command": "remove_option_leg", "args": {"all": true}, "state": state}));
    // An empty strategy isn't saved (the Mac's save_strategy answers the same).
    let r = run(None, &json!({"command": "save_strategy", "args": {"name": "Empty"}, "state": state}));
    assert_eq!(r["error"], "No strategy: add legs first.", "{r}");
    let l = go(&mut s, &state, "load_strategy", json!({"name": "condor"}));
    assert_eq!(l["result"]["legs"].as_array().unwrap().len(), 4, "{l}");
    assert_eq!(l["result"]["payoff_range"]["min"], 400.0);
    assert_eq!(s.symbol, "SPY");
    let d = run(None, &json!({"command": "delete_strategy", "args": {"name": "Condor"}, "state": state}));
    assert_eq!(d["result"], json!([]), "{d}");
    keep(&mut state, &d);
    let c = run(None, &json!({"command": "set_option_columns", "args": {"columns": ["bid", "ask", "iv"]}, "state": state}));
    assert_eq!(c["result"], json!(["bid", "ask", "iv"]), "{c}");
    keep(&mut state, &c);
    assert!(run(None, &json!({"command": "set_option_columns", "args": {"columns": ["nope"]}, "state": state}))["error"].as_str().unwrap().contains("Unknown column"));
    let c = run(None, &json!({"command": "set_option_columns", "args": {"reset": true}, "state": state}));
    assert!(c["result"].as_array().unwrap().len() > 3, "{c}");
    let k = run(None, &json!({"command": "set_option_strikes", "args": {"count": 100}, "state": state}));
    assert_eq!(k["result"], json!({"count": 60, "all": false}), "{k}");
    keep(&mut state, &k);
    let k = run(None, &json!({"command": "set_option_strikes", "args": {"reset": true}, "state": state}));
    assert_eq!(k["result"], json!({"count": 15, "all": false}), "{k}");

    // Agent undo walks back the builder too.
    let before = run(None, &json!({"command": "get_payoff", "args": {}, "state": state}));
    assert_eq!(before["ok"], true);

    // Portfolio series (demo bars).
    let p = go(&mut s, &state, "create_portfolio", json!({"name": "Mix", "holdings": [{"symbol": "SPY", "weight": 60}, {"symbol": "TLT", "weight": 40}], "start": "2025-01-02"}));
    keep(&mut state, &p);
    let r = run(None, &json!({"command": "get_portfolio_series", "args": {"name": "mix", "count": 5}, "state": state}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["bars"].as_array().unwrap().len(), 5);
    assert_eq!(r["result"]["holdings"][0]["side"], "long");
    assert!(r["result"]["bars"][0]["weights"]["SPY"].is_number(), "{r}");
    assert!(run(None, &json!({"command": "get_portfolio_series", "args": {"name": "nope"}, "state": state}))["error"].as_str().unwrap().contains("No portfolio"));

    // Index names' sources and a perpetual's stats (demo: canned stats, no network).
    let r = run(None, &json!({"command": "list_index_feeds", "args": {"symbol": "NAS100"}, "state": state}));
    assert_eq!(r["result"]["index"], "Nasdaq 100", "{r}");
    assert_eq!(r["result"]["feeds"].as_array().unwrap().len(), 3, "{r}");
    let r = run(None, &json!({"command": "get_perp_stats", "args": {"symbol": "HYPERLIQUID:BTCUSD.P"}, "state": state}));
    assert_eq!(r["result"]["funding_period"], "1h", "{r}");
    assert!(r["result"]["line"].as_str().unwrap().starts_with("funding "), "{r}");
    assert!(run(None, &json!({"command": "get_perp_stats", "args": {"symbol": "AAPL"}, "state": state}))["error"].as_str().unwrap().contains("isn't a perpetual"));
    assert!(run(None, &json!({"command": "list_index_feeds", "args": {"symbol": "AAPL"}, "state": state}))["error"].as_str().unwrap().contains("isn't an index or commodity name"));
    assert!(run(None, &json!({"command": "list_crypto_feeds", "args": {"symbol": "AAPL"}, "state": state}))["error"].as_str().unwrap().contains("isn't a crypto symbol"));

    // Export / import through a scratch settings folder.
    let local = json!({"localDir": dir.display().to_string(), "demo": true});
    std::fs::write(dir.join("watchlists.json"), r#"{"version":1,"watchlists":[]}"#).unwrap();
    let out = dir.join("bundle.json");
    let r = run(None, &json!({"command": "export_settings", "args": {"path": out.display().to_string()}, "state": local}));
    assert_eq!(r["ok"], true, "{r}");
    assert!(std::fs::read_to_string(&out).unwrap().contains("watchlists.json"));
    std::fs::remove_file(dir.join("watchlists.json")).unwrap();
    let r = run(None, &json!({"command": "import_settings", "args": {"path": out.display().to_string()}, "state": local}));
    assert_eq!(r["result"]["changed"], json!(["watchlists.json"]), "{r}");
    assert!(dir.join("watchlists.json").exists());
    // prefs.json in the folder when the shell passes no text.
    let r = go(&mut s, &local, "collapse_section", json!({"name": "crypto", "collapsed": true}));
    assert_eq!(r["ok"], true);
    assert!(std::fs::read_to_string(dir.join("prefs.json")).unwrap().contains("CRYPTO"));
    let _ = std::fs::remove_dir_all(&dir);

    // Agent undo of a prefs.json change hands the old text back.
    let st = json!({"demo": true, "prefsFile": "{}"});
    let r = go(&mut s, &st, "collapse_section", json!({"name": "etfs", "collapsed": true}));
    assert_eq!(r["mutates"], true);
    let st2 = json!({"demo": true, "prefsFile": r["changes"]["prefsFile"]});
    let u = go(&mut s, &st2, "undo", json!({}));
    assert_eq!(u["changes"]["prefsFile"], "{}", "{u}");
    control::clear_history();
    control::clear_undo();
}

/// The Mac hands its prefs.json to the commands the core runs for it (the feed picks): none of them answers with
/// what's in it beyond what it asked (no AI-control switch, contact email or other values), and none changes it.
#[test]
fn data_commands_keep_prefs_private() {
    let _serial = serial();
    let prefs = r#"{"aiControl":true,"secContact":"someone@example.com","zzPrivate":"fakeprivatevalue123"}"#;
    let st = json!({"demo": true, "symbol": "SPY", "interval": "D", "prefsFile": prefs});
    for (cmd, args) in [
        ("describe_symbol", json!({"symbol": "COINBASE:BTCUSD"})),
        ("get_events", json!({})),
        ("get_greeks", json!({"type": "call", "strike": 100, "spot": 100, "days": 30, "iv": 20})),
        ("list_crypto_feeds", json!({"symbol": "BTCUSD"})),
        ("list_strategy_presets", json!({})),
        ("search", json!({"query": "spy"})),
    ] {
        let r = run(None, &json!({"command": cmd, "args": args, "state": st}));
        let text = r.to_string();
        for secret in ["fakeprivatevalue123", "someone@example.com", "aiControl"] {
            assert!(!text.contains(secret), "{cmd} answered with {secret}: {text}");
        }
        assert!(r["changes"].as_object().map_or(true, |c| c.is_empty()), "{cmd} changed something: {r}");
    }
    // The checks the Mac asks for answer only with the arguments given.
    let r = run(None, &json!({"command": "set_setting", "args": {"section": "ai", "key": "ai_control", "value": "true"}, "check": true, "state": st}));
    assert!(!r.to_string().contains("fakeprivatevalue123"), "{r}");
}

/// The date fields' quick dates in a given zone.
#[test]
fn date_presets_call() {
    let _serial = serial();
    // 2026-06-15 12:00 UTC.
    let r = chartizer_ffi::call(&serde_json::json!({"fn": "datePresets", "zone": "America/New_York", "now": 1_781_524_800}));
    let a = r.as_array().unwrap();
    assert_eq!(a.len(), 5, "{r}");
    assert_eq!(a[0]["title"], "Start of this year");
    // 2026-01-01 00:00 in New York.
    assert_eq!(a[0]["date"], 1_767_243_600);
    let f = chartizer_ffi::call(&serde_json::json!({"fn": "datePresets", "offset": 0, "now": 1_781_524_800}));
    assert_eq!(f[1]["short"], "1Y");
}

/// A future's contract choices and a watchlist row switched to another contract, in place.
#[test]
fn futures_contracts() {
    let _serial = serial();
    let state = json!({"demo": true, "prefsFile": "{}", "watchlists": "", "symbol": "GC1!"});
    let r = run(None, &json!({"command": "list_contracts", "args": {}, "state": state}));
    let c = r["result"]["choices"].as_array().unwrap_or_else(|| panic!("{r}"));
    assert_eq!((r["result"]["root"].as_str(), c[0]["symbol"].as_str(), c[0]["current"].as_bool()), (Some("GC"), Some("GC1!"), Some(true)));
    assert_eq!((c[1]["symbol"].as_str(), c[1]["label"].as_str()), (Some("GC2!"), Some("Next Month")));
    let dated = c[3]["symbol"].as_str().unwrap().to_string();
    assert!(dated.starts_with("GC") && dated.len() == 5 && c[3]["continuous"] == false, "{r}");
    let r = run(None, &json!({"command": "list_contracts", "args": {"symbol": "usoil"}, "state": state}));
    assert_eq!(r["result"]["choices"][0], json!({"symbol": "CL1!", "label": "Front Month", "detail": null, "continuous": true, "current": true}), "{r}");
    assert!(run(None, &json!({"command": "list_contracts", "args": {"symbol": "AAPL"}, "state": state}))["error"].as_str().unwrap().contains("isn't a future"));

    let r = run(None, &json!({"command": "create_watchlist", "args": {"name": "Fut", "symbols": ["AAPL", "GC1!", "CL1!"]}, "state": state}));
    let lists = r["changes"]["watchlists"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
    let state = json!({"demo": true, "prefsFile": "{}", "watchlists": lists});
    let set = |sym: &str, to: &str| run(None, &json!({"command": "watchlist_set_contract", "args": {"list": "Fut", "symbol": sym, "contract": to}, "state": state}));
    let r = set("gc1!", &dated.to_lowercase());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["sections"][0]["symbols"], json!(["AAPL", dated, "CL1!"]), "in place: {r}");
    assert!(r["changes"]["watchlists"].is_string(), "{r}");
    let r = set("CL1!", "CL2!");
    assert_eq!(r["result"]["sections"][0]["symbols"], json!(["AAPL", "GC1!", "CL2!"]), "{r}");
    assert!(set("GC1!", "CL2!")["error"].as_str().unwrap().starts_with("contract: one of GC1!, GC2!, GC3!"));
    assert!(set("AAPL", "GC2!")["error"].as_str().unwrap().contains("isn't a future"));
    assert!(set("ZZZ", "GC2!")["error"].as_str().unwrap().contains("isn't in Fut"));
    assert_eq!(control::info("watchlist_set_contract")["mutates"], true);
}
