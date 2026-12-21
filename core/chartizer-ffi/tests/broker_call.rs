//! cz_call's broker functions (Settings > Data sources), offline: no credential is set, so nothing touches the network.

use chartizer_ffi::call;
use serde_json::json;

#[test]
fn data_sources_page() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("broker-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.display().to_string();

    let l = call(&json!({"fn": "brokerLoad", "localDir": d, "credentials": {}}));
    let rows = l["sources"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0]["id"], "ibkr");
    assert!(rows.iter().all(|r| r["status"]["state"] == "notSetUp"));
    assert_eq!(l["sources"][0]["texts"]["use"], format!("Use {}", l["sources"][0]["title"].as_str().unwrap()));
    let schwab = rows.iter().find(|r| r["id"] == "schwab").unwrap();
    assert_eq!(schwab["flow"], "oauth2");
    assert_eq!(schwab["fields"][1]["kind"], "secret");

    // Not connected: no rank, so nothing to move.
    let m = call(&json!({"fn": "brokerMove", "localDir": d, "broker": "schwab", "delta": -1}));
    assert_eq!((m["sources"][0]["id"].clone(), m["sources"][0]["position"].clone(), m["ranked"].clone()), (json!("ibkr"), json!(null), json!(0)));
    assert_eq!(m["sources"][0]["heading"], "Not Connected");
    let e = call(&json!({"fn": "brokerSetEnabled", "localDir": d, "broker": "alpaca", "enabled": false}));
    assert_eq!(e["sources"][5]["enabled"], false);
    let prefs = std::fs::read_to_string(dir.join("prefs.json")).unwrap();
    assert!(prefs.contains("\"data.sources.off\""));
    let r = call(&json!({"fn": "brokerResetOrder", "localDir": d}));
    assert_eq!(r["sources"][0]["id"], "ibkr");

    // Off until connected: every switch off and disabled; switching on one that isn't connected is refused.
    assert!(rows.iter().all(|r| r["enabled"] == false && r["switchable"] == false));
    let e = call(&json!({"fn": "brokerSetEnabled", "localDir": d, "broker": "tradier", "enabled": true}));
    assert!(e["error"].as_str().unwrap().contains("isn't connected"), "{e}");
    assert!(e["sources"].as_array().unwrap().iter().all(|r| r["enabled"] == false));
    // Connecting switches it on and saves that (Reset left every broker switched off in prefs.json).
    let c = call(&json!({"fn": "brokerConnect", "localDir": d, "broker": "tradier", "values": {"token": "dummy-token"}}));
    assert_eq!(c["ok"], true, "{c}");
    let l = call(&json!({"fn": "brokerList", "localDir": d}));
    let tr = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap().clone();
    assert_eq!((tr["enabled"].clone(), tr["switchable"].clone()), (json!(true), json!(true)));
    let prefs: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(prefs["data.sources.off"], json!(["alpaca", "etrade", "ibkr", "moomoo", "public", "schwab", "tastytrade", "tradestation", "webull"]));
    // Two set up: the "Connected" section, in the person's order (Tradier before Alpaca), and the arrows swap them.
    let alpaca = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "alpaca").unwrap().clone();
    let values: serde_json::Map<String, serde_json::Value> = alpaca["fields"].as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap().to_string(), json!("dummy"))).collect();
    assert_eq!(call(&json!({"fn": "brokerConnect", "localDir": d, "broker": "alpaca", "values": values}))["ok"], true);
    let l = call(&json!({"fn": "brokerList", "localDir": d}));
    let top = |l: &serde_json::Value| (l["sources"][0]["id"].clone(), l["sources"][1]["id"].clone(), l["sources"][2]["heading"].clone(), l["ranked"].clone());
    assert_eq!(top(&l), (json!("tradier"), json!("alpaca"), json!("Not Connected"), json!(2)));
    let m = call(&json!({"fn": "brokerMove", "localDir": d, "broker": "alpaca", "delta": -1}));
    assert_eq!(top(&m), (json!("alpaca"), json!("tradier"), json!("Not Connected"), json!(2)));
    assert!(std::fs::read_to_string(dir.join("prefs.json")).unwrap().contains("\"data.sources\""), "the order is saved");
    assert_eq!(call(&json!({"fn": "brokerMove", "localDir": d, "broker": "tradier", "delta": 1}))["sources"][1]["id"], "tradier", "the last of the section stays");
    call(&json!({"fn": "brokerDisconnect", "broker": "alpaca"}));
    call(&json!({"fn": "brokerDisconnect", "broker": "tradier"}));
    let l = call(&json!({"fn": "brokerList", "localDir": d}));
    assert!(l["sources"].as_array().unwrap().iter().all(|r| r["enabled"] == false), "disconnected: off");
    call(&json!({"fn": "brokerResetOrder", "localDir": d}));

    let mobile = call(&json!({"fn": "brokerList", "mobile": true}));
    assert_eq!(mobile["sources"][8]["id"], "ibkr");
    assert_eq!(mobile["sources"][8]["available"], false);
    assert_eq!(mobile["sources"][9]["id"], "moomoo");

    assert_eq!(call(&json!({"fn": "brokerStoreKey", "broker": "tradier"})), json!({"service": "Chartizer", "account": "broker.tradier"}));
    assert!(call(&json!({"fn": "brokerTest", "broker": "tradier"}))["error"].as_str().unwrap().contains("Not connected"));
    assert!(call(&json!({"fn": "brokerConnect", "broker": "nope"}))["error"].is_string());
    assert!(call(&json!({"fn": "brokerFinishOAuth", "broker": "schwab", "code": "x"}))["error"].as_str().unwrap().contains("Start"));
    assert!(call(&json!({"fn": "brokerConnect", "broker": "schwab", "values": {}}))["error"].is_string());
    let d2 = call(&json!({"fn": "brokerDisconnect", "broker": "tradier"}));
    assert_eq!(d2["deleteCredential"], true);
    // No broker: the chart's source label still says where the prices come from.
    assert!(call(&json!({"fn": "sourceLabel", "symbol": "AAPL"}))["label"].as_str().unwrap().starts_with("Yahoo"));
    assert!(call(&json!({"fn": "sourceLabel", "symbol": "AAPL/MSFT"}))["label"].as_str().unwrap().starts_with("Yahoo"), "a formula names its symbols' source");
    assert!(call(&json!({"fn": "brokerRoute", "symbol": "AAPL"}))["routes"]["quotes"].as_array().unwrap().is_empty());

    // A sign-in the broker ended (kept in the stored credential): one prompt, dismissed until the next end (saved back
    // for the secure store), the keep-alive asks nothing of it, Reconnect for a key broker is Settings' form.
    let ended = r#"{"token":"dummy-token","signInEnded":"1"}"#;
    // (Reset above switched every broker off, and a broker switched off gets no prompt: start from the shipped prefs.)
    std::fs::write(dir.join("prefs.json"), "{}").unwrap();
    let l = call(&json!({"fn": "brokerLoad", "localDir": d, "credentials": {"tradier": ended}}));
    let row = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap().clone();
    assert_eq!((row["signIn"].as_str(), row["enabled"].as_bool()), (Some("needsReconnect"), Some(false)));
    let p = call(&json!({"fn": "brokerPrompt"}));
    assert_eq!(p["prompt"]["broker"], "tradier", "{p}");
    assert_eq!(p["prompt"]["finish"], "form");
    let t = call(&json!({"fn": "brokerTick", "localDir": d}));
    assert_eq!(t["nextTick"], 60.0);
    assert_eq!(t["prompt"]["broker"], "tradier");
    assert_eq!(call(&json!({"fn": "brokerReconnect", "broker": "tradier"}))["finish"], "form");
    let p = call(&json!({"fn": "brokerDismissPrompt", "broker": "tradier"}));
    assert!(p["prompt"].is_null(), "{p}");
    let saved = &p["saves"][0];
    assert_eq!(saved["broker"], "tradier");
    assert_eq!(saved["store"]["account"], "broker.tradier");
    let c: serde_json::Value = serde_json::from_str(saved["credential"].as_str().unwrap()).unwrap();
    assert_eq!((c["signInEnded"].as_str(), c["reconnectDismissed"].as_str()), (Some("1"), Some("1")));
    assert!(call(&json!({"fn": "brokerPrompt"}))["prompt"].is_null());
    assert!(call(&json!({"fn": "brokerTest", "broker": "tradier"}))["error"].as_str().unwrap().contains("reconnect Tradier"));
    call(&json!({"fn": "brokerDisconnect", "broker": "tradier"}));
    assert!(call(&json!({"fn": "brokerReconnect", "broker": "tradier"}))["error"].as_str().unwrap().contains("Not connected"));
    let _ = std::fs::remove_dir_all(&dir);
}
