//! AI control's socket, as the bridge and an app use it (one test: the switch and the socket are the process's own).
#![cfg(unix)]

use chartizer_ffi::call;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;

#[test]
fn the_socket_follows_the_switch() {
    let dir = std::env::temp_dir().join(format!("cz-serve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("CHARTIZER_DATA_DIR", &dir);
    std::env::set_var("XDG_RUNTIME_DIR", &dir);
    let socket = if cfg!(target_os = "macos") { dir.join("control.sock") } else { dir.join("chartizer/control.sock") };
    call(&json!({"fn": "open", "dir": dir, "cacheDir": dir.join("cache"), "demo": true}));
    let main = call(&json!({"fn": "windowSaved"}))["windows"][0]["id"].clone();
    call(&json!({"fn": "windowOpen", "window": main}));
    assert!(!socket.exists(), "off by default");

    let switch = |on: bool| call(&json!({"fn": "prefsEdit", "set": {"aiControl": on}}));
    switch(true);
    assert_eq!(std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777, 0o600);
    let send = |line: &str| -> Value {
        let mut s = UnixStream::connect(&socket).unwrap();
        writeln!(s, "{line}").unwrap();
        let mut a = String::new();
        BufReader::new(s).read_line(&mut a).unwrap();
        serde_json::from_str(&a).unwrap_or_default()
    };
    assert!(send(r#"{"command": "list"}"#)["result"].as_array().unwrap().len() > 100);
    assert_eq!(send("nonsense")["ok"], false);
    assert_eq!(send(r#"{"command": "get_state"}"#)["result"]["symbol"], "SPY");

    // What only the app can do is asked of it, and its answer is the command's.
    let app = std::thread::spawn(move || {
        for (command, does) in [("screenshot", json!({"result": {"image_png_base64": "cG5n"}})), ("open_settings", json!({})), ("screenshot", json!({"error": "No window"}))] {
            let ask = loop {
                let r = call(&json!({"fn": "wait", "ms": 5000}));
                if r["asks"].is_array() {
                    break r["asks"][0].clone();
                }
            };
            assert_eq!((&ask["command"], &ask["window"]), (&json!(command), &main));
            let mut done = does.clone();
            (done["fn"], done["id"]) = (json!("controlDone"), ask["id"].clone());
            call(&done);
        }
    });
    assert_eq!(send(r#"{"command": "screenshot"}"#), json!({"ok": true, "result": {"image_png_base64": "cG5n"}}));
    let r = send(r#"{"command": "open_settings", "args": {"section": "sync"}}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(call(&json!({"fn": "prefsValues", "keys": ["settings.section"]}))["settings.section"], "sync");
    assert_eq!(send(r#"{"command": "screenshot"}"#), json!({"ok": false, "error": "No window"}));
    app.join().unwrap();

    // The person's Reset turns it off; an agent's leaves the switch alone.
    assert_eq!(send(r#"{"command": "reset_to_defaults"}"#)["ok"], true);
    assert!(socket.exists());
    call(&json!({"fn": "reset", "window": ""}));
    assert!(!socket.exists() && UnixStream::connect(&socket).is_err());
    switch(true);
    assert_eq!(send(r#"{"command": "get_state"}"#)["ok"], true);
    switch(false);
    assert!(!socket.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
