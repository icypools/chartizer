//! Settings > Data sources for the Linux, Windows and Android apps: brokerage accounts as read-only market-data sources
//! (`chartizer_data::broker`). The shell keeps each broker's credential (an opaque JSON string) in the OS's secure
//! store only (libsecret, Credential Manager, Android Keystore) and passes it in at start; calls that create one
//! return it for the shell to store. Nothing here writes a secret to disk or logs it, and the MCP control layer has no
//! broker functions.
//!
//! - `{"fn":"brokerLoad","localDir","mobile"?,"credentials":{id: string}}` → list: order and on / off from prefs.json
//!   in `localDir`, and the stored credentials into memory.
//! - `{"fn":"brokerList","localDir"?,"mobile"?}` → `{"sources":[row…],"footer","helpFooter","untested","issuesUrl",
//!   "version"}`. A row: `{"id","title","position","blurb","steps","setupUrl","capabilities","capabilityText","flow"
//!   ("key"|"oauth1"|"oauth2"|"gateway"),"fields":[{"key","label","kind" ("text"|"secret"|"toggle"),"placeholder"}],
//!   "connectLabel","codeLabel","signingIn","status":{"state","label","until","connected"},"enabled","switchable",
//!   "available","unavailableReason","testedLive"}`. `enabled`: on (connected and not switched off); `switchable`:
//!   connected. A broker that isn't connected is shown off with its switch disabled. `mobile`: desktop-only brokers come last, unavailable, with the reason.
//! - `{"fn":"brokerConnect","broker","values":{key: string|bool},"localDir"?}` → `{"ok":true,"credential","message",
//!   "status"}` or `{"error","status"}`. Key and gateway brokers; blocks (tastytrade and IBKR are checked over the
//!   network). A connection switches the broker on (saved to prefs.json in `localDir`).
//! - `{"fn":"brokerBeginOAuth","broker","values"}` → `{"authorizeUrl","state","pkce","prompt","codeLabel"}` or
//!   `{"error"}`: open `authorizeUrl` in the system browser. E*TRADE blocks (request token).
//! - `{"fn":"brokerFinishOAuth","broker","code"}` → like brokerConnect. `code`: E*TRADE's code, or the address
//!   Schwab's page ended on.
//! - `{"fn":"brokerDisconnect","broker"}` → `{"status","deleteCredential":true}`: delete the secure-store item.
//! - `{"fn":"brokerTest","broker"}` → `{"ok","message","status"}` or `{"error","status"}`. Blocks.
//! - `{"fn":"brokerSetEnabled","localDir","broker","enabled","mobile"?}`, `{"fn":"brokerMove","localDir","broker",
//!   "delta","mobile"?}`, `{"fn":"brokerResetOrder","localDir","mobile"?}` → list (saved to prefs.json). Switching on
//!   a broker that isn't connected is refused (the list with an "error"); Reset: the shipped order, every broker off.
//! - `{"fn":"brokerRoute","symbol"}` → which connected brokers would serve it, per capability, and what served it.
//! - `{"fn":"sourceLabel","symbol"}` → `{"label"}`: the chart's source label (chartizer_data::source), "Yahoo ·
//!   pre-market", "E*TRADE · after hours · Yahoo history", "Coinbase · BTC/USD · spot · live", or null (a formula).
//! - `{"fn":"brokerStoreKey","broker"}` → `{"service","account"}`: the secure-store item's names.
//! - `{"fn":"brokerTick","localDir","mobile"?}` → `{"nextTick": seconds,"prompt","saves":[{"broker","credential",
//!   "store"}],"version"}`: the keep-alive (broker/reconnect.rs: E*TRADE's renewal, IBKR's tickle, a gateway reconnect
//!   noticed). Blocks: call it off the UI thread, at start (after brokerLoad) and again after `nextTick` seconds. Write
//!   each of `saves` to the secure store (a renewal's last use, a sign-in the broker ended, a dismissed prompt).
//! - `{"fn":"brokerPrompt","mobile"?}` → `{"prompt": null | {"broker","title","text","detail","button","finish"
//!   ("paste"|"auto"|"form"),"codeLabel","waiting"},"saves":[…]}`: the one "Reconnect <broker>" prompt to show now
//!   (a sign-in the broker ended, not dismissed). No network.
//! - `{"fn":"brokerDismissPrompt","broker","mobile"?}` → like brokerPrompt: closed until the broker ends a later sign-in.
//!   From then on brokerPrompt's `"warning"` ("E*TRADE not connected", else null) is for the chart's source label: a
//!   red mark that opens Settings → Data Sources.
//! - `{"fn":"brokerReconnect","broker"}` → `{"finish","authorizeUrl"?,"prompt","codeLabel"?}` or `{"error"}`: open
//!   `authorizeUrl` in the system browser; "paste": then brokerFinishOAuth with what the page gave back; "auto": the
//!   keep-alive finishes it (call brokerTick after `nextTick`); "form": open Settings → Data Sources. E*TRADE blocks.
//!   Rows in brokerList carry `signIn` ("connected"|"needsReconnect"|"neverConnected"), `reconnectLabel` and
//!   `reconnectFinish`.

use chartizer_data::broker::{self, BrokerId, Creds};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const STORE_SERVICE: &str = "Chartizer";

fn store_account(b: BrokerId) -> String {
    format!("broker.{}", b.id())
}

fn list(v: &Value) -> Value {
    broker::sources_json(v["mobile"].as_bool().unwrap_or(false))
}

fn save(v: &Value) -> Value {
    let mut out = list(v);
    if let Some(d) = v["localDir"].as_str().filter(|d| !d.is_empty()) {
        if let Err(e) = broker::save_order(Path::new(d)) {
            out["error"] = json!(e.to_string());
        }
    }
    out
}

fn status(b: BrokerId) -> Value {
    broker::status(b).to_json(now())
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn connected(v: &Value, b: BrokerId, r: Result<broker::Connected, broker::BrokerError>) -> Value {
    match r {
        Ok(c) => {
            // The connection switched the broker on: saved with the order.
            broker::take_switched_on();
            if let Some(d) = v["localDir"].as_str().filter(|d| !d.is_empty()) {
                let _ = broker::save_order(Path::new(d));
            }
            json!({"ok": true, "credential": c.creds.to_json_string(), "message": c.message, "status": status(b),
                        "store": {"service": STORE_SERVICE, "account": store_account(b)}})
        }
        Err(e) => json!({"error": e.to_string(), "status": status(b)}),
    }
}

/// The credentials the core changed since the last call, for the shell's secure store.
fn saves() -> Value {
    Value::Array(
        broker::take_saves()
            .into_iter()
            .map(|(b, c)| json!({"broker": b.id(), "credential": c.to_json_string(), "store": {"service": STORE_SERVICE, "account": store_account(b)}}))
            .collect(),
    )
}

fn prompt(v: &Value) -> Value {
    let mobile = v["mobile"].as_bool().unwrap_or(false);
    json!({"prompt": broker::reconnect_prompt(mobile), "warning": broker::disconnected_warning(mobile), "saves": saves(), "version": broker::version()})
}

pub fn call(v: &Value) -> Value {
    let f = v["fn"].as_str().unwrap_or("");
    let dir = v["localDir"].as_str().filter(|d| !d.is_empty());
    let empty = Map::new();
    let values = v["values"].as_object().unwrap_or(&empty);
    let b = v["broker"].as_str().and_then(BrokerId::from_id);
    let need = |f: &dyn Fn(BrokerId) -> Value| match b {
        Some(b) => f(b),
        None => json!({"error": format!("unknown broker {}", v["broker"])}),
    };
    match f {
        "brokerLoad" => {
            if let Some(d) = dir {
                broker::load_order(Path::new(d));
            }
            if let Some(m) = v["credentials"].as_object() {
                for (k, c) in m {
                    if let Some(b) = BrokerId::from_id(k) {
                        broker::set_credential(b, c.as_str().map(Creds::parse));
                    }
                }
            }
            list(v)
        }
        "brokerList" => {
            if let Some(d) = dir {
                broker::load_order(Path::new(d));
            }
            list(v)
        }
        "brokerConnect" => need(&|b| connected(v, b, broker::connect(b, values))),
        "brokerBeginOAuth" => need(&|b| broker::begin_oauth(b, values).unwrap_or_else(|e| json!({"error": e.to_string()}))),
        "brokerFinishOAuth" => need(&|b| connected(v, b, broker::finish_oauth(b, v["code"].as_str().unwrap_or("")))),
        "brokerDisconnect" => need(&|b| {
            broker::disconnect(b);
            json!({"status": status(b), "deleteCredential": true, "store": {"service": STORE_SERVICE, "account": store_account(b)}})
        }),
        "brokerTest" => need(&|b| match broker::test(b) {
            Ok(m) => json!({"ok": true, "message": m, "status": status(b)}),
            Err(e) => json!({"error": e.to_string(), "status": status(b)}),
        }),
        "brokerSetEnabled" => need(&|b| match broker::set_enabled(b, v["enabled"].as_bool().unwrap_or(true)) {
            Ok(()) => save(v),
            Err(e) => {
                let mut out = list(v);
                out["error"] = json!(e);
                out
            }
        }),
        "brokerMove" => need(&|b| {
            let mobile = v["mobile"].as_bool().unwrap_or(false);
            let mut o = broker::order();
            // The neighbour in the "Connected" section (only those are ranked).
            let shown: Vec<BrokerId> = broker::ranked().into_iter().filter(|x| !mobile || x.desktop_only().is_none()).collect();
            let d = v["delta"].as_i64().unwrap_or(0);
            if let Some(i) = shown.iter().position(|x| *x == b) {
                let j = i as i64 + d;
                if j >= 0 && (j as usize) < shown.len() {
                    let (a, c) = (o.iter().position(|x| *x == b), o.iter().position(|x| *x == shown[j as usize]));
                    if let (Some(a), Some(c)) = (a, c) {
                        o.swap(a, c);
                    }
                }
            }
            broker::set_order(o, broker::disabled());
            save(v)
        }),
        "brokerResetOrder" => {
            broker::reset_order();
            save(v)
        }
        "brokerRoute" => broker::route_info(v["symbol"].as_str().unwrap_or("").trim()),
        // The chart's source label (chartizer_data::source): every symbol, broker or not.
        "sourceLabel" => json!({"label": chartizer_data::source::label(v["symbol"].as_str().unwrap_or("").trim())}),
        "brokerTick" => {
            let next = broker::tick();
            // A gateway reconnect switched the broker on again: saved with the order.
            if !broker::take_switched_on().is_empty() {
                if let Some(d) = dir {
                    let _ = broker::save_order(Path::new(d));
                }
            }
            let mut out = prompt(v);
            out["nextTick"] = json!(next);
            out
        }
        "brokerPrompt" => prompt(v),
        "brokerDismissPrompt" => need(&|b| {
            broker::dismiss_prompt(b);
            prompt(v)
        }),
        "brokerReconnect" => need(&|b| broker::begin_reconnect(b).unwrap_or_else(|e| json!({"error": e.to_string()}))),
        "brokerStoreKey" => need(&|b| json!({"service": STORE_SERVICE, "account": store_account(b)})),
        other => json!({"error": format!("unknown fn {other}")}),
    }
}
