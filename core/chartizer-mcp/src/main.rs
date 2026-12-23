//! chartizer-mcp: MCP server (JSON-RPC 2.0 over stdio, one message per line) that forwards tool calls to a running
//! Chartizer (Mac, Linux or Windows) through its local control channel. Turn on Settings > "Allow AI control (MCP)" in
//! the app first. The tool list comes from the app, so every app command is available without changes here. To the
//! app: one JSON line `{"command","args"}` out, one line `{"ok","result"|"error"}` back.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};

mod channel;

#[cfg(target_os = "macos")]
const INSTRUCTIONS: &str = "Controls the Chartizer charting app on this Mac. Start with get_state to see what's on screen; every change shows a toast in the app and can be reverted with undo.";
#[cfg(not(target_os = "macos"))]
const INSTRUCTIONS: &str = "Controls the Chartizer charting app on this computer. Start with get_state to see what's on screen; every change shows a notice in the app and can be reverted with undo.";

const UNREACHABLE: &str = "Chartizer isn't reachable. Open Chartizer and turn on Settings > \"Allow AI control (MCP)\".";

#[cfg(unix)]
fn connect() -> Result<impl Read + Write, String> {
    std::os::unix::net::UnixStream::connect(channel::path()).map_err(|_| UNREACHABLE.to_string())
}

#[cfg(windows)]
fn connect() -> Result<impl Read + Write, String> {
    std::fs::OpenOptions::new().read(true).write(true).open(channel::path()).map_err(|_| UNREACHABLE.to_string())
}

/// One request to the app: a JSON line out, a JSON line back.
fn call_app(req: &Value) -> Result<Value, String> {
    let mut conn = connect()?;
    let mut line = req.to_string();
    line.push('\n');
    conn.write_all(line.as_bytes()).map_err(|_| "Write to Chartizer failed".to_string())?;
    conn.flush().ok();
    let mut answer = String::new();
    BufReader::new(conn).read_line(&mut answer).map_err(|e| format!("Read from Chartizer failed: {e}"))?;
    serde_json::from_str(answer.trim()).map_err(|_| "No answer from Chartizer".to_string())
}

fn tool_text(text: &str, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// The answer to one JSON-RPC message, or None for notifications.
fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id").filter(|v| !v.is_null())?.clone();
    let method = msg["method"].as_str().unwrap_or("");
    let params = &msg["params"];
    let reply = |result: Value| Some(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    match method {
        "initialize" => reply(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "chartizer", "version": env!("CARGO_PKG_VERSION")},
            "instructions": INSTRUCTIONS,
        })),
        "ping" => reply(json!({})),
        "tools/list" => match call_app(&json!({"command": "list"})) {
            Ok(r) => {
                let tools: Vec<Value> = r["result"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| {
                        json!({"name": t["name"], "description": t["description"],
                               "inputSchema": if t["inputSchema"].is_object() { t["inputSchema"].clone() } else { json!({"type": "object"}) },
                               "annotations": {"readOnlyHint": !t["mutates"].as_bool().unwrap_or(true)}})
                    })
                    .collect();
                reply(json!({"tools": tools}))
            }
            Err(e) => {
                // Keep the client working when the app is closed: no tools until it's reachable.
                eprintln!("{e}");
                reply(json!({"tools": []}))
            }
        },
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
            match call_app(&json!({"command": name, "args": args})) {
                Ok(r) if r["ok"] == true => {
                    let result = &r["result"];
                    if let Some(png) = result["image_png_base64"].as_str() {
                        return reply(json!({"content": [{"type": "image", "data": png, "mimeType": "image/png"}]}));
                    }
                    reply(tool_text(&result.to_string(), false))
                }
                Ok(r) => reply(tool_text(r["error"].as_str().unwrap_or("Failed"), true)),
                Err(e) => reply(tool_text(&e, true)),
            }
        }
        _ => Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Method not found: {method}")}})),
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let answers: Vec<Value> = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => batch.iter().filter_map(handle).collect(),
            Ok(m) => handle(&m).into_iter().collect(),
            Err(_) => vec![json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})],
        };
        for a in answers {
            let _ = writeln!(out, "{a}");
            let _ = out.flush();
        }
    }
}
