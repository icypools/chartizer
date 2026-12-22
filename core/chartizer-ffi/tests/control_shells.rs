//! The shells' side of AI control (Linux, Windows): which window / tab commands each answers, the grid's shared and
//! own timeframes and the event card they share through the core, and their settings path (prefs.json in the folder
//! they name as `localDir`, no `prefsFile`) kept private: the AI-control switch, keys and sign-ins stay out of reach.

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use chartizer_ffi::control::{self, event_card, registry, run, shell_supports, SHELL_SUPPORT};
use serde_json::{json, Value};

/// The tests here share the process-wide agent undo stack and edit history (control.rs `UNDO`, more.rs `HISTORY`):
/// run in parallel, one test's `undo` could pop another's snapshot. They take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn every_shell_command_has_an_answer_on_each_desktop_port() {
    let _serial = serial();
    // Every shell command is either answered on Linux and Windows or listed as not available there; Android has no
    // AI-control transport and answers none.
    let shell: Vec<&str> = registry().iter().filter(|c| c.kind == control::Kind::Shell).map(|c| c.name).collect();
    assert_eq!(shell.len(), SHELL_SUPPORT.len());
    let missing: Vec<&str> = shell.iter().copied().filter(|n| !shell_supports(n, "linux")).collect();
    assert!(missing.is_empty(), "several windows and window tabs on Linux: {missing:?}");
    for n in &shell {
        {
            assert_eq!(shell_supports(n, "linux"), shell_supports(n, "windows"), "{n}: Linux and Windows answer the same");
        }
        assert!(shell_supports(n, "mac"), "{n}");
        assert!(!shell_supports(n, "android"), "{n}");
    }
    // new_window / new_tab: both desktops open one (several windows and window tabs on each).
    for n in ["new_window", "new_tab"] {
        assert!(shell_supports(n, "linux") && shell_supports(n, "windows"), "{n}");
    }
    // What the Windows app asks over cz_call.
    let call = |v: Value| chartizer_ffi::call(&v);
    assert_eq!(call(json!({"fn": "controlShellSupports", "command": "set_pane_symbol", "platform": "windows"}))["supported"], true);
    assert_eq!(call(json!({"fn": "controlShellSupports", "command": "new_window", "platform": "windows"}))["supported"], true);
    assert_eq!(call(json!({"fn": "controlShellSupports", "command": "new_tab", "platform": "windows"}))["supported"], true);
}

/// An agent's window changes undo in the order they were made, among the chart's own steps.
#[test]
fn window_steps() {
    let _serial = serial();
    let grid = |sym: &str, active: usize| json!({"preset": {"groups": [1]}, "active": active, "cells": [{"symbol": sym, "interval": "D", "studies": []}]});
    let steps = |v: Value| { let mut v = v; v["fn"] = json!("windowSteps"); chartizer_ffi::call(&v) };
    let mark = steps(json!({}))["mark"].clone();
    let note = |before: Value, after: Value| steps(json!({"op": "note", "window": "a", "mark": mark, "before": before, "after": after}));
    let left = steps(json!({}))["left"].as_u64().unwrap();
    // Nothing that counts changed: no step. A symbol, then a window opened (the other grid's move is not a step).
    note(json!({"a": grid("SPY", 0)}), json!({"a": grid("SPY", 0)}));
    note(json!({"a": grid("SPY", 0)}), json!({"a": grid("QQQ", 0)}));
    assert_eq!(note(json!({"a": grid("QQQ", 0)}), json!({"a": grid("QQQ", 1), "b": grid("SPY", 0)}))["left"], left + 2);
    assert_eq!(steps(json!({"op": "take"})), json!({"steps": [{"kind": "close", "id": "b"}], "core": false}));
    let r = steps(json!({"op": "take"}));
    assert_eq!((r["steps"][0]["kind"].clone(), r["steps"][0]["grid"]["cells"][0]["symbol"].clone()), (json!("grid"), json!("SPY")));
    assert_eq!(steps(json!({"op": "take"})), json!({"steps": [], "core": true}), "then the chart's own undo");
}

/// The C call the Windows and Android apps make: the core makes and frees the charts.
#[test]
fn window_call_on_handles() {
    let _serial = serial();
    let mut charts = [std::ptr::null_mut(); 32];
    charts[0] = chartizer_ffi::cz_chart_new(0);
    let mut n = 1;
    let mut go = |q: Value| -> (Value, i32) {
        let q = std::ffi::CString::new(q.to_string()).unwrap();
        let r = unsafe { chartizer_ffi::cz_window(charts.as_mut_ptr(), &mut n, q.as_ptr()) };
        let v = serde_json::from_str(unsafe { std::ffi::CStr::from_ptr(r) }.to_str().unwrap()).unwrap();
        chartizer_ffi::cz_free(r);
        (v, n)
    };
    let (r, k) = go(json!({"op": "preset", "preset": {"groups": [2, 1]}}));
    assert_eq!((r["load"].clone(), k), (json!([1, 2]), 3), "{r}");
    let (r, _) = go(json!({"grid": r["grid"], "op": "command", "name": "set_pane_symbol", "args": {"chart": 2, "symbol": "QQQ"}, "window": 1}));
    assert_eq!((r["load"].clone(), r["result"]["charts"][1]["symbol"].clone()), (json!([1]), json!("QQQ")), "{r}");
    assert_eq!(go(json!({"grid": r["grid"], "op": "command", "name": "select_chart", "args": {"chart": 4}})).0["error"], "No chart 4; the window has 3");
    assert_eq!(go(json!({"grid": r["grid"], "op": "reset"})).1, 1);
    chartizer_ffi::cz_chart_free(charts[0]);
}

#[test]
fn event_card_picks_the_bubble_the_mac_would() {
    let _serial = serial();
    let day = 86_400.0;
    let t0 = 1_767_225_600.0; // 2026-01-01 00:00 UTC
    let spots = json!([
        {"kind": "earnings", "time": t0 + 20.0 * day + 72_000.0, "x": 100.0, "y": 50.0},
        {"kind": "dividend", "time": t0 + 22.0 * day + 72_000.0, "x": 110.0, "y": 50.0},
        {"kind": "upcoming", "time": t0 + 110.0 * day + 72_000.0, "x": 400.0, "y": 50.0},
    ]);
    let r = event_card(&spots, &json!({"date": "2026-01-22"}), t0);
    assert_eq!(r["shown"], "earnings 2026-01-21", "the nearest: {r}");
    let r = event_card(&spots, &json!({"date": "2026-01-22", "type": "dividend"}), t0);
    assert_eq!(r["shown"], "dividend 2026-01-23");
    let r = event_card(&spots, &json!({"date": "2026-01-23", "type": "earnings"}), t0);
    assert_eq!(r["spot"]["x"], 100.0);
    let r = event_card(&spots, &json!({"date": "2026-03-01"}), t0);
    assert_eq!(r["spot"], Value::Null);
    assert_eq!(
        r["missing"],
        "No earnings or dividend bubble in view within 4 days of 2026-03-01; in view: earnings 2026-01-21, dividend 2026-01-23, next earnings 2026-04-21"
    );
    let r = event_card(&spots, &json!({"date": "2026-01-26", "type": "earnings"}), t0);
    assert_eq!(r["missing"], "No earnings bubble in view within 4 days of 2026-01-26; in view: earnings 2026-01-21, dividend 2026-01-23, next earnings 2026-04-21");
    let r = event_card(&spots, &json!({"type": "next_earnings"}), t0 + 109.0 * day);
    assert_eq!(r["shown"], "next earnings 2026-04-21");
    // The next-earnings bubble anywhere in view, however far ahead it is.
    let r = event_card(&spots, &json!({"type": "next_earnings"}), t0);
    assert_eq!(r["shown"], "next earnings 2026-04-21", "{r}");
    let r = event_card(&json!([]), &json!({"type": "next_earnings"}), t0);
    assert_eq!(r["missing"], "No next earnings bubble in view; none is in view (scroll or zoom the chart, or check get_events)");
    // On a live chart's bubbles (the session's own eventSpots).
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 7, Interval::D1));
    s.render(1000.0, 700.0);
    s.command(&json!({"cmd": "demoEvents"}));
    let spots = s.command(&json!({"cmd": "eventSpots"}));
    let last = spots.as_array().unwrap().iter().rev().find(|x| x["kind"] == "earnings").expect("an earnings bubble on screen").clone();
    let iso = utc_day(last["time"].as_f64().unwrap());
    let r = event_card(&spots, &json!({"date": iso, "type": "earnings"}), 0.0);
    assert_eq!(r["spot"]["time"], last["time"], "{r}");
}

/// YYYY-MM-DD of a time in UTC (Howard Hinnant's civil date).
fn utc_day(t: f64) -> String {
    let days = (t / 86_400.0).floor() as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The Linux and Windows apps hand the core no prefs.json text: they name their settings folder (`localDir`) and the
/// core reads / writes prefs.json there. Through that path too, the AI-control switch can't be changed (set_setting,
/// reset_to_defaults, import_settings, set_data_sources, the visual order), and no answer carries what the file holds
/// beyond the settings asked for. Keys and sign-ins are never in that folder (the OS secure store holds them).
#[test]
fn shell_settings_path_keeps_the_switch_and_secrets_private() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("cz-shell-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let prefs = r#"{"aiControl":true,"secContact":"someone@example.com","zzPrivate":"fakeprivatevalue123"}"#;
    std::fs::write(dir.join("prefs.json"), prefs).unwrap();
    let local = dir.display().to_string();
    // The state each shell sends (control.rs state_json on Linux, ControlState on Windows).
    let linux = json!({"demo": true, "symbol": "SPY", "interval": "D", "localDir": local, "strategies": "",
                       "grid": {"preset": {"groups": [1], "columns": false}, "active": 0}});
    let windows = json!({"demo": true, "symbol": "SPY", "interval": "D", "localDir": local, "strategies": "",
                         "grid": {"preset": {"groups": [1], "columns": false}, "active": 0}});
    let bundle = dir.join("import.json");
    std::fs::write(&bundle, r#"{"chartizer":1,"files":{"prefs.json":{"aiControl":false,"zzPrivate":"other"}}}"#).unwrap();
    let ai_on = || {
        let t = std::fs::read_to_string(dir.join("prefs.json")).unwrap();
        serde_json::from_str::<Value>(&t).unwrap()["aiControl"] == true
    };
    for (shell, st) in [("linux", &linux), ("windows", &windows)] {
        control::clear_undo();
        control::clear_history();
        let mut s = Session::new(false);
        s.set_bars(demo_bars(200, 3, Interval::D1));
        let mut go = |cmd: &str, args: Value| -> Value {
            let kind = control::info(cmd)["kind"].as_str().unwrap_or("").to_string();
            let q = json!({"command": cmd, "args": args, "state": st});
            if kind == "data" {
                run(None, &q)
            } else {
                run(Some(&mut s), &q)
            }
        };
        for (cmd, args) in [
            ("get_settings", json!({})),
            ("list_data_sources", json!({})),
            ("get_visual_order", json!({})),
            ("list_crypto_feeds", json!({"symbol": "BTCUSD"})),
            ("set_setting", json!({"section": "chart", "key": "right_margin", "value": "9"})),
            ("set_data_sources", json!({"order": ["alpaca", "tradier"]})),
            ("set_visual_order", json!({"order": ["volume", "price"]})),
            ("collapse_section", json!({"name": "stocks", "collapsed": true})),
            ("import_settings", json!({"path": bundle.display().to_string()})),
            ("reset_to_defaults", json!({})),
            ("undo", json!({})),
            ("undo_edit", json!({})),
            ("set_setting", json!({"section": "ai", "key": "ai_control", "value": "false"})),
        ] {
            let r = go(cmd, args.clone());
            let answer = json!({"ok": r["ok"], "result": r["result"], "error": r["error"]}).to_string();
            for secret in ["fakeprivatevalue123", "someone@example.com", "aiControl"] {
                assert!(!answer.contains(secret), "{shell} {cmd} answered with {secret}: {answer}");
            }
            assert!(ai_on(), "{shell} {cmd} {args} turned AI control off");
        }
        let r = go("set_setting", json!({"section": "ai", "key": "ai_control", "value": "false"}));
        assert_eq!(r["error"], "ai_control can only be changed by the person in Settings", "{shell}");
        // No tool reaches a key or sign-in.
        for (cmd, args) in [("set_setting", json!({"section": "data", "key": "broker_key", "value": "x"})), ("set_setting", json!({"section": "data", "key": "fred_key", "value": "x"}))] {
            assert!(go(cmd, args).error_or_none().is_some(), "{shell} {cmd}");
        }
    }
    let names = control::tools().to_string().to_lowercase();
    for word in ["password", "secret", "api_key\"", "token\"", "ai_control\""] {
        assert!(!names.contains(word), "a tool parameter named {word}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// AI control can't switch on a broker that isn't connected (connecting needs the person's keys or sign-in, in
/// Settings): set_data_sources refuses it, the off list it can set changes nothing for one, and the answers say it's off.
#[test]
fn ai_control_cannot_switch_on_an_unconnected_broker() {
    use chartizer_data::broker::{self, BrokerId};
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("cz-shell-brokers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("prefs.json"), r#"{"data.sources.off":["alpaca"]}"#).unwrap();
    for b in BrokerId::ALL {
        broker::disconnect(b);
    }
    let st = json!({"demo": true, "symbol": "SPY", "interval": "D", "localDir": dir.display().to_string(), "strategies": "",
                    "grid": {"preset": {"groups": [1], "columns": false}, "active": 0}});
    let go = |cmd: &str, args: Value| run(None, &json!({"command": cmd, "args": args, "state": st}));
    let r = go("set_data_sources", json!({"on": ["tradier"]}));
    assert_eq!(r["error"], "Tradier isn't connected: connect it in Settings → Data Sources first", "{r}");
    let r = go("list_data_sources", json!({}));
    for s in r["result"]["sources"].as_array().unwrap() {
        assert_eq!(s["on"], false, "{s}");
    }
    let mut s = Session::new(false);
    let r = run(Some(&mut s), &json!({"command": "set_setting", "args": {"section": "data", "key": "brokers_off", "value": []}, "state": st}));
    assert!(r["error"].is_null(), "{r}");
    assert!(BrokerId::ALL.iter().all(|b| !broker::is_on(*b)), "an empty off list switches nothing on");
    let r = run(Some(&mut s), &json!({"command": "get_settings", "args": {"section": "data"}, "state": st}));
    assert_eq!(r["result"]["data"]["settings"]["brokers_off"]["value"].as_array().map(|a| a.len()), Some(BrokerId::ALL.len()), "{r}");
    // A connected broker can be switched off and on.
    broker::set_credential(BrokerId::Tradier, Some(broker::Creds::default().with("token", "dummy")));
    assert!(go("set_data_sources", json!({"off": ["tradier"]}))["error"].is_null());
    assert!(!broker::is_on(BrokerId::Tradier));
    let r = go("set_data_sources", json!({"on": ["tradier"]}));
    assert!(r["error"].is_null(), "{r}");
    assert!(broker::is_on(BrokerId::Tradier));
    broker::disconnect(BrokerId::Tradier);
    broker::set_order(broker::DEFAULT_ORDER.to_vec(), Default::default());
    let _ = std::fs::remove_dir_all(&dir);
}

trait ErrorOrNone {
    fn error_or_none(&self) -> Option<String>;
}

impl ErrorOrNone for Value {
    fn error_or_none(&self) -> Option<String> {
        self["error"].as_str().map(String::from)
    }
}

/// AI control sees whether a broker needs reconnecting (list_data_sources, read-only) but has no way to connect or
/// reconnect one: no such tool, and the cz_call reconnect functions aren't commands.
#[test]
fn ai_control_cannot_reconnect_a_broker() {
    let _serial = serial();
    use chartizer_data::broker::{self, BrokerId, Creds};
    let names: Vec<&str> = registry().iter().map(|c| c.name).collect();
    for n in &names {
        let n = n.to_lowercase();
        assert!(!(n.contains("connect") && n != "disconnect_broker") && !n.contains("sign_in") && !n.contains("oauth"), "{n}");
    }
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ai-reconnect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for b in BrokerId::ALL {
        broker::disconnect(b);
    }
    broker::set_credential(BrokerId::Tradier, Some(Creds::default().with("token", "dummy").with(broker::reconnect::ENDED, "1")));
    broker::set_credential(BrokerId::Alpaca, Some(Creds::default().with("keyID", "k").with("secret", "dummy")));
    let st = json!({"demo": true, "symbol": "SPY", "interval": "D", "localDir": dir.display().to_string(), "strategies": "",
                    "grid": {"preset": {"groups": [1], "columns": false}, "active": 0}});
    let go = |cmd: &str, args: Value| run(None, &json!({"command": cmd, "args": args, "state": st}));
    let r = go("list_data_sources", json!({}));
    let sign_in = |id: &str| r["result"]["sources"].as_array().unwrap().iter().find(|s| s["broker"] == id).unwrap()["sign_in"].clone();
    assert_eq!(sign_in("tradier"), "needs_reconnect", "{r}");
    assert_eq!(sign_in("alpaca"), "connected");
    assert_eq!(sign_in("schwab"), "never_connected");
    assert!(!r.to_string().contains("dummy"), "no secret in the answer");
    for cmd in ["reconnect_broker", "connect_broker", "brokerReconnect", "brokerFinishOAuth", "brokerDismissPrompt"] {
        assert!(go(cmd, json!({"broker": "tradier"}))["error"].is_string(), "{cmd}");
    }
    // Switching it on is refused while its sign-in has ended.
    assert!(go("set_data_sources", json!({"on": ["tradier"]}))["error"].as_str().unwrap().contains("needs reconnecting"));
    assert_eq!(broker::sign_in_state(BrokerId::Tradier), broker::SignIn::NeedsReconnect);
    for b in BrokerId::ALL {
        broker::disconnect(b);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
