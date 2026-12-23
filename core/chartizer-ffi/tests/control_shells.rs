//! AI control's window side: which window / tab commands there are, the grid's shared and own timeframes, the event card,
//! and that a broker can't be connected through it.

use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use chartizer_ffi::control::{self, event_card, registry, run};
use serde_json::{json, Value};

/// The tests here share the process-wide agent undo stack and edit history (control.rs `UNDO`, more.rs `HISTORY`):
/// run in parallel, one test's `undo` could pop another's snapshot. They take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// An agent's window changes undo in the order they were made, among the chart's own steps.
#[test]
fn window_steps() {
    let _serial = serial();
    let grid = |sym: &str, active: usize| json!({"preset": {"groups": [1]}, "active": active, "cells": [{"symbol": sym, "interval": "D", "studies": []}]});
    let (mark, left) = (control::undo_mark(), control::steps_left());
    let note = |before: Value, after: Value| control::note_windows(&before, &after, "a", mark);
    // Nothing that counts changed: no step. A symbol, then a window opened (the other grid's move is not a step).
    note(json!({"a": grid("SPY", 0)}), json!({"a": grid("SPY", 0)}));
    note(json!({"a": grid("SPY", 0)}), json!({"a": grid("QQQ", 0)}));
    note(json!({"a": grid("QQQ", 0)}), json!({"a": grid("QQQ", 1), "b": grid("SPY", 0)}));
    assert_eq!(control::steps_left(), left + 2);
    assert_eq!(control::take_windows(), json!({"steps": [{"kind": "close", "id": "b"}], "core": false}));
    let r = control::take_windows();
    assert_eq!((r["steps"][0]["kind"].clone(), r["steps"][0]["grid"]["cells"][0]["symbol"].clone()), (json!("grid"), json!("SPY")));
    assert_eq!(control::take_windows(), json!({"steps": [], "core": true}), "then the chart's own undo");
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
    let iso = chrono::DateTime::from_timestamp(last["time"].as_f64().unwrap() as i64, 0).unwrap().format("%F").to_string();
    let r = event_card(&spots, &json!({"date": iso, "type": "earnings"}), 0.0);
    assert_eq!(r["spot"]["time"], last["time"], "{r}");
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
    let st = json!({"demo": true, "symbol": "SPY", "interval": "D", "strategies": "",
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
