//! The bridge against a fake app: a Unix socket server that answers like the Linux app does.
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};

/// They share the process-wide agent undo stack, edit history and prefs (control.rs UNDO, more.rs HISTORY, PREFS_MEM).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fake_app(path: std::path::PathBuf) -> std::thread::JoinHandle<Vec<Value>> {
    let listener = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        let mut seen = vec![];
        // One connection per request: list, set_symbol, a failing command, screenshot.
        for stream in listener.incoming().take(4) {
            let stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            let answer = match req["command"].as_str().unwrap() {
                "list" => json!({"ok": true, "result": [
                    {"name": "get_state", "description": "State", "inputSchema": {"type": "object", "properties": {}, "required": []}, "mutates": false},
                    {"name": "set_symbol", "description": "Symbol", "inputSchema": {"type": "object", "properties": {"symbol": {"type": "string"}}, "required": ["symbol"]}, "mutates": true},
                ]}),
                "set_symbol" => json!({"ok": true, "result": req["args"]["symbol"]}),
                "screenshot" => json!({"ok": true, "result": {"image_png_base64": "iVBORw0KGgo="}}),
                _ => json!({"ok": false, "error": "Unknown command"}),
            };
            seen.push(req);
            let mut w = &stream;
            writeln!(w, "{answer}").unwrap();
        }
        seen
    })
}

#[test]
fn initialize_list_call() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("czmcp-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("c.sock");
    let _ = std::fs::remove_file(&sock);
    let app = fake_app(sock.clone());
    let input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "set_symbol", "arguments": {"symbol": "AAPL"}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "nope", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "screenshot"}}),
        json!({"jsonrpc": "2.0", "id": 6, "method": "ping"}),
    ];
    let out = run_bridge(&sock, &input);
    assert_eq!(out.len(), 6, "{out:?}");
    assert_eq!(out[0]["result"]["serverInfo"]["name"], "chartizer");
    assert_eq!(out[0]["result"]["protocolVersion"], "2025-06-18");
    let tools = out[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[1]["annotations"]["readOnlyHint"], false);
    assert!(tools[1].get("mutates").is_none());
    assert_eq!(out[2]["result"]["content"][0]["text"], "\"AAPL\"");
    assert_eq!(out[2]["result"]["isError"], false);
    assert_eq!(out[3]["result"]["isError"], true);
    assert_eq!(out[3]["result"]["content"][0]["text"], "Unknown command");
    assert_eq!(out[4]["result"]["content"][0]["type"], "image");
    assert_eq!(out[5]["id"], 6);
    let seen = app.join().unwrap();
    assert_eq!(seen[1], json!({"command": "set_symbol", "args": {"symbol": "AAPL"}}));
    assert_eq!(seen[3], json!({"command": "screenshot", "args": {}}));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn app_closed() {
    let _serial = serial();
    let sock = std::env::temp_dir().join(format!("czmcp-none-{}.sock", std::process::id()));
    let out = run_bridge(&sock, &[
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "get_state"}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "bogus"}),
    ]);
    assert_eq!(out[0]["result"]["tools"], json!([]), "no tools while the app is closed");
    assert_eq!(out[1]["result"]["isError"], true);
    assert!(out[1]["result"]["content"][0]["text"].as_str().unwrap().contains("Allow AI control"));
    assert_eq!(out[2]["error"]["code"], -32601);
}

fn run_bridge(sock: &std::path::Path, input: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chartizer-mcp"))
        .env("CHARTIZER_SOCKET", sock)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for m in input {
            writeln!(stdin, "{m}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    String::from_utf8(out.stdout).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// The core's real registry and commands behind the bridge: every tool the Mac serves is listed with the same name,
/// description and parameters for the ported ones, and calls reach the core (a demo chart; window commands answer
/// that the app runs them).
#[test]
fn core_commands_through_bridge() {
    let _serial = serial();
    use chartizer_core::session::{demo_bars, Session};
    let dir = std::env::temp_dir().join(format!("czmcp-core-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("c.sock");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    let app = std::thread::spawn(move || {
        let mut s = Session::new(false);
        s.set_bars(demo_bars(300, 1, s.interval));
        for stream in listener.incoming().take(5) {
            let stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let mut req: Value = serde_json::from_str(&line).unwrap();
            req["state"] = json!({"demo": true, "prefsFile": "{}"});
            let kind = chartizer_ffi::control::info(req["command"].as_str().unwrap())["kind"].clone();
            let answer = if kind == "data" { chartizer_ffi::control::run(None, &req) } else { chartizer_ffi::control::run(Some(&mut s), &req) };
            let mut w = &stream;
            writeln!(w, "{answer}").unwrap();
        }
    });
    let out = run_bridge(&sock, &[
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "list_panes", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "build_strategy", "arguments": {"symbol": "SPY", "preset": "Straddle"}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "close_window", "arguments": {"window": 1}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "get_settings", "arguments": {"section": "ai"}}}),
    ]);
    app.join().unwrap();
    let tools = out[0]["result"]["tools"].as_array().unwrap();
    let swift: Vec<Value> = serde_json::from_str(include_str!("../../chartizer-ffi/tests/fixtures/swift-tools.json")).unwrap();
    for t in &swift {
        assert!(tools.iter().any(|x| x["name"] == t["name"]), "{} not served", t["name"]);
    }
    for n in ["undo_edit", "redo_edit", "set_visual_order", "new_window", "get_settings", "apply_preset"] {
        let ours = tools.iter().find(|x| x["name"] == n).unwrap();
        let sw = swift.iter().find(|x| x["name"] == n).unwrap();
        assert_eq!(ours["description"], sw["description"], "{n}");
        assert_eq!(ours["inputSchema"]["properties"], sw["inputSchema"]["properties"], "{n}");
        assert_eq!(ours["annotations"]["readOnlyHint"], json!(sw["mutates"] != true), "{n}");
    }
    let text = |i: usize| out[i]["result"]["content"][0]["text"].as_str().unwrap().to_string();
    assert!(text(1).contains("\"price\""), "{}", text(1));
    assert!(text(2).contains("\"legs\""), "{}", text(2));
    assert_eq!(out[3]["result"]["isError"], true);
    assert_eq!(text(3), "close_window is run by the app");
    assert!(text(4).contains("\"settable\":false"), "{}", text(4));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Mac app's socket: `$CHARTIZER_DATA_DIR/control.sock` for a test copy (CHARTIZER_SOCKET still wins), else the
/// settings folder; the answer's keys come back sorted, as the Swift bridge wrote them.
#[cfg(target_os = "macos")]
#[test]
fn mac_socket_discovery() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("czmcp-mac-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("control.sock");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    let app = std::thread::spawn(move || {
        let stream = listener.incoming().next().unwrap().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let mut w = &stream;
        writeln!(w, r#"{{"ok":true,"result":{{"zeta":1,"alpha":"a/b","mid":[0.5,2]}}}}"#).unwrap();
    });
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "get_state"}});
    let mut child = Command::new(env!("CARGO_BIN_EXE_chartizer-mcp"))
        .env_remove("CHARTIZER_SOCKET")
        .env("CHARTIZER_DATA_DIR", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{call}").unwrap();
    let out = child.wait_with_output().unwrap();
    app.join().unwrap();
    let v: Value = serde_json::from_str(String::from_utf8(out.stdout).unwrap().trim()).unwrap();
    assert_eq!(v["result"]["content"][0]["text"], r#"{"alpha":"a/b","mid":[0.5,2],"zeta":1}"#);
    // Without either variable: the settings folder (nothing listens there in the test: unreachable).
    let mut child = Command::new(env!("CARGO_BIN_EXE_chartizer-mcp"))
        .env_remove("CHARTIZER_SOCKET")
        .env_remove("CHARTIZER_DATA_DIR")
        .env("HOME", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{call}").unwrap();
    let out = child.wait_with_output().unwrap();
    let v: Value = serde_json::from_str(String::from_utf8(out.stdout).unwrap().trim()).unwrap();
    assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("Allow AI control"));
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let out = run_bridge(&sock, &[init]);
    assert!(out[0]["result"]["instructions"].as_str().unwrap().contains("on this Mac"));
    let _ = std::fs::remove_dir_all(&dir);
}
