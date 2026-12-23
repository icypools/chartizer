//! Settings > Data sources' FRED API key, for every shell (`chartizer_data::fred`). The shell keeps the key in the OS's
//! secure store only (Keychain, libsecret, Credential Manager, Android Keystore: service "Chartizer", account
//! "fred.key", like the brokers' "broker.<id>") and hands it in at start and whenever the person sets it. Nothing
//! here hands the key back, writes it to disk or logs it, and the MCP control layer has no FRED key functions (only
//! the read-only `fred_key_set`).
//!
//! - `{"fn":"fredSetKey","key": string | null}` → status (null or "" forgets it).
//! - `{"fn":"fredStatus"}` → `{"hasKey","publicDownload","keyPage","title","blurb","placeholder","message"}`.
//!   `publicDownload`: whether FRED's free download is tried first (the Mac and iPhone); elsewhere FRED series need
//!   the key.

use chartizer_data::fred;
use serde_json::{json, Value};

pub const STORE_ACCOUNT: &str = "fred.key";

pub fn status(v: &Value) -> Value {
    let (public, has) = (fred::public_download(), fred::has_key());
    let words = chartizer_core::settings_ui::data_words(crate::broker_call::platform(v));
    json!({
        "hasKey": has,
        "publicDownload": public,
        "keyPage": fred::KEY_PAGE,
        "message": crate::broker_call::refused(STORE_ACCOUNT).map_or_else(|| words[if has { "fredSaved" } else { "fredNone" }].clone(), Value::String),
        "title": "FRED API Key",
        "blurb": if public {
            "Optional. FRED's economic series (FRED:DGS10 and the like) load without one; with your own free key, FRED's official API serves them when the download fails."
        } else {
            "FRED's economic series (FRED:DGS10 and the like) need your own free key from FRED here. It stays in this device's secure store."
        },
        "placeholder": if has { "Key saved" } else { "32-character key" },
    })
}

pub fn call(f: &str, v: &Value) -> Value {
    match f {
        "fredSetKey" => {
            let key = v["key"].as_str().unwrap_or("").trim();
            fred::set_key(Some(key));
            crate::broker_call::refuse(STORE_ACCOUNT, None);
            let mut out = status(v);
            out["saves"] = json!([{"account": STORE_ACCOUNT, "secret": (!key.is_empty()).then_some(key)}]);
            out
        }
        "fredStatus" => status(v),
        _ => json!({"error": format!("unknown function {f}")}),
    }
}
