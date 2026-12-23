//! cz_call's broker functions (Settings > Data sources), offline: no credential is set, so nothing touches the network.

use chartizer_ffi::call;
use serde_json::json;

#[test]
fn data_sources_page() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("broker-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    chartizer_core::docs::open(&dir, false);
    // What the app is told to keep in the OS's secure store.
    let secrets = || call(&json!({"fn": "wait", "ms": 0}))["secrets"].take();
    secrets();

    let l = call(&json!({"fn": "brokerLoad", "stored": {}}));
    let rows = l["sources"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[0]["id"], "ibkr");
    assert!(rows.iter().all(|r| r["status"]["state"] == "notSetUp"));
    assert_eq!(l["sources"][0]["switchTip"], "Connect Interactive Brokers to switch it on");
    let schwab = rows.iter().find(|r| r["id"] == "schwab").unwrap();
    assert_eq!(schwab["step"], json!({"message": "", "busy": false, "code": null, "opens": false, "buttons": [{"id": "connect", "label": "Sign In at Schwab…", "look": "main", "folded": false}]}));
    assert!(schwab["steps"][0].as_str().unwrap().starts_with("1. "));
    assert_eq!(schwab["fields"][1]["kind"], "secret");

    // Not connected: no rank, so nothing to move.
    let m = call(&json!({"fn": "brokerMove", "broker": "schwab", "delta": -1}));
    assert_eq!((m["sources"][0]["id"].clone(), m["sources"][0]["position"].clone(), m["ranked"].clone()), (json!("ibkr"), json!(null), json!(0)));
    assert_eq!(m["sources"][0]["heading"], "Not Connected");
    let e = call(&json!({"fn": "brokerSetEnabled", "broker": "alpaca", "enabled": false}));
    assert_eq!(e["sources"][5]["enabled"], false);
    let prefs = std::fs::read_to_string(dir.join("prefs.json")).unwrap();
    assert!(prefs.contains("\"data.sources.off\""));
    let r = call(&json!({"fn": "brokerResetOrder"}));
    assert_eq!(r["sources"][0]["id"], "ibkr");

    // Off until connected: every switch off and disabled; switching on one that isn't connected is refused.
    assert!(rows.iter().all(|r| r["enabled"] == false && r["switchable"] == false));
    let e = call(&json!({"fn": "brokerSetEnabled", "broker": "tradier", "enabled": true}));
    assert!(e["problem"].as_str().unwrap().contains("isn't connected"), "{e}");
    let row = e["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap();
    assert_eq!((&row["step"]["message"], row["step"]["opens"] == true), (&e["problem"], true), "in its row, which opens");
    assert!(e["sources"].as_array().unwrap().iter().all(|r| r["enabled"] == false));
    // Connecting switches it on and saves that (Reset left every broker switched off in prefs.json).
    let c = call(&json!({"fn": "brokerDo", "act": "connect", "broker": "tradier", "values": {"token": "dummy-token"}}));
    assert_eq!((c["message"].clone(), secrets()[0]["account"].clone()), (json!("Saved."), json!("broker.tradier")), "{c}");
    let l = call(&json!({"fn": "brokerList"}));
    assert!(l["sources"].as_array().unwrap().iter().any(|r| r["step"]["message"] == "Saved."), "the answer beside its broker");
    let step = call(&json!({"fn": "brokerStep", "broker": "tradier"}));
    assert_eq!(step["buttons"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap()).collect::<Vec<_>>(), ["connect", "test", "disconnect"]);
    let tr = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap().clone();
    assert_eq!((tr["enabled"].clone(), tr["switchable"].clone(), tr["switchTip"].clone()), (json!(true), json!(true), json!("Use Tradier")));
    let prefs: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(prefs["data.sources.off"], json!(["alpaca", "etrade", "ibkr", "moomoo", "public", "schwab", "tastytrade", "tradestation", "webull"]));
    // Two set up: the "Connected" section, in the person's order (Tradier before Alpaca), and the arrows swap them.
    let alpaca = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "alpaca").unwrap().clone();
    let values: serde_json::Map<String, serde_json::Value> = alpaca["fields"].as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap().to_string(), json!("dummy"))).collect();
    assert_eq!(call(&json!({"fn": "brokerDo", "act": "connect", "broker": "alpaca", "values": values}))["message"], "Saved.");
    let l = call(&json!({"fn": "brokerList"}));
    let top = |l: &serde_json::Value| (l["sources"][0]["id"].clone(), l["sources"][1]["id"].clone(), l["sources"][2]["heading"].clone(), l["ranked"].clone());
    assert_eq!(top(&l), (json!("tradier"), json!("alpaca"), json!("Not Connected"), json!(2)));
    assert_eq!((&l["sources"][0]["name"], &l["sources"][0]["canUp"], &l["sources"][0]["canDown"], &l["sources"][1]["canDown"]), (&json!("1. Tradier"), &json!(false), &json!(true), &json!(false)));
    let m = call(&json!({"fn": "brokerMove", "broker": "alpaca", "delta": -1}));
    assert_eq!(top(&m), (json!("alpaca"), json!("tradier"), json!("Not Connected"), json!(2)));
    assert!(std::fs::read_to_string(dir.join("prefs.json")).unwrap().contains("\"data.sources\""), "the order is saved");
    assert_eq!(call(&json!({"fn": "brokerMove", "broker": "tradier", "delta": 1}))["sources"][1]["id"], "tradier", "the last of the section stays");
    call(&json!({"fn": "brokerDo", "act": "disconnect", "broker": "alpaca"}));
    call(&json!({"fn": "brokerDo", "act": "disconnect", "broker": "tradier"}));
    let l = call(&json!({"fn": "brokerList"}));
    assert!(l["sources"].as_array().unwrap().iter().all(|r| r["enabled"] == false), "disconnected: off");
    call(&json!({"fn": "brokerResetOrder"}));

    let mobile = call(&json!({"fn": "brokerList", "platform": "android"}));
    assert_eq!(mobile["sources"][8]["id"], "ibkr");
    assert_eq!(mobile["sources"][8]["available"], false);
    assert_eq!(mobile["sources"][9]["id"], "moomoo");

    let stores = call(&json!({"fn": "brokerStores"}));
    assert_eq!((stores["service"].as_str(), stores["accounts"].as_array().unwrap().len()), (Some("Chartizer"), 12));
    let go = |act: &str, broker: &str, more: serde_json::Value| {
        let v = json!({"fn": "brokerDo", "act": act, "broker": broker, "values": more["values"], "code": more["code"]});
        let r = call(&v);
        assert_eq!(r["failed"], true, "{r}");
        r["message"].as_str().unwrap().to_string()
    };
    assert!(go("test", "tradier", json!({})).contains("Not connected"));
    assert!(go("connect", "nope", json!({})).contains("Unknown broker"));
    assert!(go("finish", "schwab", json!({"code": "x"})).contains("Start"));
    assert!(go("connect", "schwab", json!({"values": {}})).contains("Enter"));
    let page = call(&json!({"fn": "brokerDo", "act": "connect", "broker": "schwab", "values": {"appKey": "k", "appSecret": "s"}}));
    assert!(page["open"].as_str().unwrap().starts_with("https://") && page["failed"].is_null(), "{page}");
    let step = |b: &str| call(&json!({"fn": "brokerStep", "broker": b}));
    let s = step("schwab");
    assert!(s["message"].as_str().unwrap().starts_with("Approve on Schwab's page") && s["code"].as_str().unwrap().starts_with("Address"), "{s}");
    call(&json!({"fn": "brokerDo", "act": "noPage", "broker": "schwab"}));
    assert_eq!(step("schwab")["message"], "The sign-in page couldn't be opened.");
    secrets();
    call(&json!({"fn": "brokerDo", "act": "disconnect", "broker": "tradier"}));
    assert_eq!(secrets()[0], json!({"account": "broker.tradier", "secret": null}));
    // No broker: the chart's source label still says where the prices come from.
    assert!(chartizer_data::source::label("AAPL").unwrap().starts_with("Yahoo"));
    assert!(chartizer_data::source::label("AAPL/MSFT").unwrap().starts_with("Yahoo"), "a formula names its symbols' source");

    // A sign-in the broker ended (kept in the stored credential): one prompt, dismissed until the next end (saved back
    // for the secure store), the keep-alive asks nothing of it, Reconnect for a key broker is Settings' form.
    let ended = r#"{"token":"dummy-token","signInEnded":"1"}"#;
    // (Reset above switched every broker off, and a broker switched off gets no prompt: start from the shipped prefs.)
    call(&json!({"fn": "prefsEdit", "set": {"data.sources.off": null}}));
    let l = call(&json!({"fn": "brokerLoad", "stored": {"broker.tradier": ended}}));
    let row = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap().clone();
    assert_eq!((&row["step"]["buttons"][0]["id"], &row["step"]["buttons"][0]["folded"], &row["enabled"]), (&json!("reconnect"), &json!(true), &json!(false)));
    let p = call(&json!({"fn": "brokerPrompt"}));
    assert_eq!(p["prompt"]["broker"], "tradier", "{p}");
    secrets();
    assert_eq!(call(&json!({"fn": "brokerDo", "act": "reconnect", "broker": "tradier"}))["form"], true);
    let p = call(&json!({"fn": "brokerDismissPrompt", "broker": "tradier"}));
    assert!(p["prompt"].is_null(), "{p}");
    let saved = secrets()[0].take();
    assert_eq!(saved["account"], "broker.tradier");
    let c: serde_json::Value = serde_json::from_str(saved["secret"].as_str().unwrap()).unwrap();
    assert_eq!((c["signInEnded"].as_str(), c["reconnectDismissed"].as_str()), (Some("1"), Some("1")));
    assert!(call(&json!({"fn": "brokerPrompt"}))["prompt"].is_null());
    assert!(go("test", "tradier", json!({})).contains("reconnect Tradier"));
    call(&json!({"fn": "brokerDo", "act": "disconnect", "broker": "tradier"}));
    assert!(go("reconnect", "tradier", json!({})).contains("Not connected"));
    // Refused by the store: said in its row.
    call(&json!({"fn": "secretFailed", "account": "broker.tradier", "reason": "locked"}));
    let l = call(&json!({"fn": "brokerList"}));
    let row = l["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap();
    assert!(row["step"]["message"].as_str().unwrap().ends_with(": locked"), "{row}");
    // The debug hook's sign-in that ended, its prompt open or closed.
    std::env::set_var("CHARTIZER_FAKE_ENDED", "etrade");
    call(&json!({"fn": "brokerLoad", "stored": {}}));
    assert_eq!(call(&json!({"fn": "brokerPrompt"}))["prompt"]["button"], "Reconnect E*TRADE");
    std::env::set_var("CHARTIZER_FAKE_ENDED", "etrade:dismissed");
    call(&json!({"fn": "brokerLoad", "stored": {}}));
    assert!(call(&json!({"fn": "brokerPrompt"}))["prompt"].is_null());
    let w = call(&json!({"fn": "windowOpen", "start": {"symbol": "BTC-USD", "grid": "2"}}));
    let source = |k: usize| call(&json!({"fn": "chartSource", "chart": w["charts"][k]["chart"]}));
    assert_eq!((source(0)["warning"].as_str(), source(0)["menu"] == true, source(1)["warning"].is_null()), (Some("E*TRADE not connected"), true, true));
    std::env::remove_var("CHARTIZER_FAKE_ENDED");
    call(&json!({"fn": "brokerLoad", "stored": {}}));
    let _ = std::fs::remove_dir_all(&dir);
}
