//! What the core reads and saves in the app's folder: the settings sync, export and import, the damaged files kept aside,
//! and AI control's changes to the files.
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::{docs, Interval};
use chartizer_ffi::{call, control};
use serde_json::{json, Value};
use std::path::PathBuf;

/// There is one folder, one edit history and one hub of brokers: the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// A fresh temp folder for one test, removed when the test ends (also when it fails).
struct Temp(PathBuf);
impl std::ops::Deref for Temp {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(tag: &str) -> Temp {
    let d = std::env::temp_dir().join(format!("chartizer-folder-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Temp(d)
}

/// The app's folder from now on, with this prefs.json.
fn open(tag: &str, prefs: &str) -> Temp {
    let d = temp(tag);
    std::fs::write(d.join("prefs.json"), prefs).unwrap();
    docs::open(&d, false);
    d
}

fn read(d: &Temp, name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(d.join(name)).unwrap()).unwrap()
}

/// A command as agent.rs runs it: a chart's on the chart, the others without one.
fn agent(s: &mut Session, cmd: &str, args: Value) -> Value {
    let q = json!({"command": cmd, "args": args, "state": {"demo": true, "symbol": "SPY", "interval": "D", "grid": {"cells": 1, "active": 0}}});
    control::run(Some(s).filter(|_| control::info(cmd)["kind"] != "data"), &q)
}

fn c(v: Value) -> Value {
    let r = call(&v);
    assert!(r.get("error").is_none_or(Value::is_null) || v["fn"] == "syncCommit", "{v} → {r}");
    r
}

#[test]
fn switch_folder_pass_and_reset() {
    let _serial = serial();
    let (dev, folder) = (temp("dev"), temp("place"));
    let lists = |symbols: &str| format!(r#"{{"version":1,"watchlists":[{{"id":"A","name":"Watchlist","symbols":[{symbols}]}}]}}"#);
    std::fs::write(dev.join("watchlists.json"), lists("\"SPY\"")).unwrap();
    docs::open(&dev, false);
    let s = c(json!({"fn": "syncStatus"}));
    assert_eq!((&s["state"], &s["enabled"], &s["canSync"]), (&json!("off"), &json!(false), &json!(false)));
    // Off: a pass does nothing.
    let s = c(json!({"fn": "syncSet", "folder": folder.to_str().unwrap()}));
    assert_eq!(s["folder"], folder.to_str().unwrap());
    assert_eq!(c(json!({"fn": "syncNow"}))["changes"], json!([]));
    assert!(!folder.join("watchlists.json").exists());
    // Where to: a folder used as it is, one to look in, and the window for any other.
    let ask = c(json!({"fn": "syncChoose", "id": "pick:/g"}))["ask"].take();
    assert_eq!((&ask["kind"], &ask["at"], &ask["title"]), (&json!("folder"), &json!("/g"), &json!("Folder to Sync With")));
    assert_eq!(c(json!({"fn": "syncChoose", "id": format!("place:{}", folder.display())}))["folder"], folder.to_str().unwrap());
    assert_eq!(c(json!({"fn": "syncChoices"}))["items"].as_array().unwrap().last().unwrap()["id"], "folder");
    // On: a pass at once.
    assert_eq!(c(json!({"fn": "syncSet", "enabled": true}))["state"], "syncing");
    let t = std::time::Instant::now();
    while c(json!({"fn": "syncStatus"}))["lastSync"].is_null() {
        assert!(t.elapsed().as_secs() < 10, "no pass came");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(c(json!({"fn": "syncStatus"}))["state"], "idle");
    assert!(folder.join("watchlists.json").exists());
    // The other device's change comes back, on the disk and in what the core holds.
    std::fs::write(folder.join("watchlists.json"), lists("\"SPY\",\"QQQ\"")).unwrap();
    assert_eq!(c(json!({"fn": "syncNow"}))["changes"], json!(["watchlists.json ← folder"]));
    assert!(std::fs::read_to_string(dev.join("watchlists.json")).unwrap().contains("QQQ"));
    assert_eq!(call(&json!({"fn": "changed"}))["changed"], json!(["watchlists"]));
    assert!(docs::text(docs::Doc::Watchlists).contains("QQQ"));
    // Saved in sync.json, which never syncs.
    assert!(dev.join("sync.json").exists() && !folder.join("sync.json").exists());
    let s = c(json!({"fn": "syncSet", "reset": true}));
    assert_eq!((&s["enabled"], &s["state"], &s["folder"]), (&json!(false), &json!("off"), &json!(folder.to_str().unwrap())));
}

#[test]
fn remote_flow() {
    let _serial = serial();
    let _dev = open("remote", r#"{"chart.rightMargin": 6}"#);
    c(json!({"fn":"syncSet", "enabled": true, "folder": "content://tree/x"}));
    let r = c(json!({"fn":"syncNow", "remote": {"prefs.json": {"text": null, "modified": 0}}}));
    let written = |r: &Value, name: &str| r["writeRemote"].as_array().unwrap().iter().find(|w| w[0] == name).map(|w| w[1].as_str().unwrap().to_string());
    assert!(written(&r, "prefs.json").unwrap().contains("rightMargin") && written(&r, "prefs.json.bak").is_none());
    // The write failed: the error shows and the next pass writes again.
    let s = call(&json!({"fn":"syncCommit", "error": "Permission denied"}));
    assert_eq!(s["state"], "error");
    assert_eq!(s["error"], "Permission denied");
    // (the last error shows until a pass succeeds)
    let r = call(&json!({"fn":"syncNow", "remote": {}}));
    let (text, bundle) = (written(&r, "prefs.json").unwrap(), written(&r, "Chartizer Sync.json").unwrap());
    let s = c(json!({"fn":"syncCommit"}));
    assert_eq!(s["state"], "idle");
    let r = c(json!({"fn":"syncNow", "remote": {"prefs.json": {"text": text, "modified": 1}, "Chartizer Sync.json": {"text": bundle, "modified": 1}}}));
    assert_eq!(r["writeRemote"], json!([]));
    assert_eq!(r["changes"], json!([]));
    c(json!({"fn":"syncCommit"}));
}

#[test]
fn export_and_import_settings_files() {
    let _serial = serial();
    let (a, b) = (temp("exp-a"), temp("exp-b"));
    std::fs::write(a.join("watchlists.json"), r#"{"version":1,"watchlists":[{"id":"A","name":"Watchlist","symbols":["SPY","QQQ"]}],"selectedListID":"A"}"#).unwrap();
    std::fs::write(a.join("chart.json"), r#"{"magnet":true,"symbol":"AAPL"}"#).unwrap();
    std::fs::write(a.join("prefs.json"), r#"{"chart.rightMargin":9,"aiControl":true}"#).unwrap();
    docs::open(&a, false);
    let text = c(json!({"fn":"syncExport"}))["text"].as_str().unwrap().to_string();
    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["chartizer"], 1);
    // chart.json goes out as the Mac's settings.json.
    assert_eq!(doc["files"]["settings.json"]["magnet"], true);
    assert!(doc["files"].get("chart.json").is_none());
    // Into another device: new files taken as they are, existing ones merged with their device-only keys kept.
    std::fs::write(b.join("prefs.json"), r#"{"chart.rightMargin":2,"aiControl":false}"#).unwrap();
    docs::open(&b, false);
    let r = c(json!({"fn":"syncImport", "text": text}));
    let changed: Vec<String> = r["changed"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    assert!(changed.contains(&"settings.json".to_string()) && changed.contains(&"prefs.json".to_string()));
    assert_eq!(read(&b, "chart.json")["symbol"], "AAPL");
    let p: Value = serde_json::from_str(&std::fs::read_to_string(b.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(p["chart.rightMargin"], 9);
    assert_eq!(p["aiControl"], false);
    assert_eq!(std::fs::read_to_string(b.join("watchlists.json")).unwrap().contains("QQQ"), true);
    // The same document again changes nothing; a file that isn't an export is an error.
    assert_eq!(c(json!({"fn":"syncImport", "text": text}))["changed"], json!([]));
    assert!(call(&json!({"fn":"syncImport", "text": "{}"}))["error"].is_string());
    // The same through AI control, on a device whose files have the Mac's names.
    let file = b.join("export.json");
    std::fs::rename(b.join("chart.json"), b.join("settings.json")).unwrap();
    docs::open(&b, true);
    let mut s = Session::new(false);
    let r = agent(&mut s, "export_settings", json!({"path": file.display().to_string()}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(read(&b, "export.json")["files"]["settings.json"]["symbol"], "AAPL");
    std::fs::remove_file(b.join("settings.json")).unwrap();
    docs::open(&b, true);
    let r = agent(&mut s, "import_settings", json!({"path": file.display().to_string()}));
    assert_eq!(r["result"]["changed"], json!(["settings.json"]), "{r}");
    assert!(b.join("settings.json").exists() && !b.join("chart.json").exists());
    let r = agent(&mut s, "import_settings", json!({"path": b.join("none.json").display().to_string()}));
    assert_eq!(r["ok"], false, "{r}");
}

/// Settings' "damaged files kept aside" line and its Remove. Not an AI-control tool.
#[test]
fn damaged_files_kept_aside_line_and_remove() {
    let _serial = serial();
    let d = temp("aside");
    docs::open(&d, false);
    let r = c(json!({"fn": "userFilesAside"}));
    assert_eq!((r["count"].clone(), r["text"].clone()), (json!(0), json!("")));
    std::fs::write(d.join("layouts.json"), "{}").unwrap();
    std::fs::write(d.join("layouts-damaged-2026-12-14-101010.json"), "x").unwrap();
    std::fs::write(d.join("prefs-damaged-2026-12-13-101010-2.json"), "x").unwrap();
    let r = c(json!({"fn": "userFilesAside"}));
    assert_eq!(r["text"], "2 damaged files kept aside");
    assert_eq!(r["files"], json!(["layouts-damaged-2026-12-14-101010.json", "prefs-damaged-2026-12-13-101010-2.json"]));
    let r = c(json!({"fn": "userFilesAsideRemove"}));
    assert_eq!((r["removed"].clone(), r["count"].clone()), (json!(2), json!(0)));
    assert!(d.join("layouts.json").exists());
    let tools = chartizer_ffi::control::tools().to_string();
    assert!(!tools.contains("damaged") && !tools.contains("set_aside"), "not in AI control");
}

/// Through AI control the AI-control switch can't be changed (set_setting, reset_to_defaults, import_settings,
/// set_data_sources, the visual order), and no answer carries what the files hold beyond the settings asked for. Keys and
/// sign-ins are never in that folder (the OS secure store holds them).
#[test]
fn ai_control_keeps_the_switch_and_secrets_private() {
    let _serial = serial();
    let dir = open("private", r#"{"aiControl":true,"secContact":"someone@example.com","zzPrivate":"fakeprivatevalue123"}"#);
    let bundle = dir.join("import.json");
    std::fs::write(&bundle, r#"{"chartizer":1,"files":{"prefs.json":{"aiControl":false,"zzPrivate":"other"}}}"#).unwrap();
    control::clear_undo();
    control::clear_history();
    let mut s = Session::new(false);
    s.set_bars(demo_bars(200, 3, Interval::D1));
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
        let r = agent(&mut s, cmd, args.clone());
        for secret in ["fakeprivatevalue123", "someone@example.com", "aiControl"] {
            assert!(!r.to_string().contains(secret), "{cmd} answered with {secret}: {r}");
        }
        assert_eq!(read(&dir, "prefs.json")["aiControl"], true, "{cmd} {args} turned AI control off");
    }
    let r = agent(&mut s, "set_setting", json!({"section": "ai", "key": "ai_control", "value": "false"}));
    assert_eq!(r["error"], "ai_control can only be changed by the person in Settings");
    // No tool reaches a key or sign-in.
    for key in ["broker_key", "fred_key"] {
        assert!(agent(&mut s, "set_setting", json!({"section": "data", "key": key, "value": "x"}))["error"].is_string(), "{key}");
    }
    let names = control::tools().to_string().to_lowercase();
    for word in ["password", "secret", "api_key\"", "token\"", "ai_control\""] {
        assert!(!names.contains(word), "a tool parameter named {word}");
    }
}

/// AI control can't switch on a broker that isn't connected (connecting needs the person's keys or sign-in, in
/// Settings): set_data_sources refuses it, the off list it can set changes nothing for one, and the answers say it's off.
#[test]
fn ai_control_cannot_switch_on_an_unconnected_broker() {
    use chartizer_data::broker::{self, BrokerId};
    let _serial = serial();
    let dir = open("brokers", "{}");
    for b in BrokerId::ALL {
        broker::disconnect(b);
    }
    call(&json!({"fn": "prefsEdit", "set": {"data.sources.off": ["alpaca"]}}));
    let mut s = Session::new(false);
    let r = agent(&mut s, "set_data_sources", json!({"on": ["tradier"]}));
    assert_eq!(r["error"], "Tradier isn't connected: connect it in Settings → Data Sources first", "{r}");
    let r = agent(&mut s, "list_data_sources", json!({}));
    assert!(r["result"]["sources"].as_array().unwrap().iter().all(|s| s["on"] == false), "{r}");
    let r = agent(&mut s, "set_setting", json!({"section": "data", "key": "brokers_off", "value": []}));
    assert!(r["error"].is_null(), "{r}");
    assert!(BrokerId::ALL.iter().all(|b| !broker::is_on(*b)), "an empty off list switches nothing on");
    let r = agent(&mut s, "get_settings", json!({"section": "data"}));
    assert_eq!(r["result"]["data"]["settings"]["brokers_off"]["value"].as_array().map(|a| a.len()), Some(BrokerId::ALL.len()), "{r}");
    // A connected broker can be switched off and on, which is saved.
    broker::set_credential(BrokerId::Tradier, Some(broker::Creds::default().with("token", "dummy")));
    assert!(agent(&mut s, "set_data_sources", json!({"off": ["tradier"]}))["error"].is_null());
    assert!(!broker::is_on(BrokerId::Tradier));
    assert_eq!(read(&dir, "prefs.json")["data.sources.off"], json!(["tradier"]));
    let r = agent(&mut s, "set_data_sources", json!({"on": ["tradier"]}));
    assert!(r["error"].is_null(), "{r}");
    assert!(broker::is_on(BrokerId::Tradier));
    broker::disconnect(BrokerId::Tradier);
    broker::set_order(broker::DEFAULT_ORDER.to_vec(), Default::default());
}

#[test]
fn reset_to_defaults_does_what_its_question_says() {
    let _serial = serial();
    let dir = open("reset", r#"{"chart.rightMargin": 12, "screener.screens": ["x"], "watchlist.flags": {"SPY": "red"}}"#);
    let mut s = Session::default();
    s.command(&json!({"cmd": "addStudy", "kind": "RSI"}));
    s.interval = Interval::D1;
    assert_eq!(s.prefs.right_margin, 12);
    let r = agent(&mut s, "reset_settings", json!({}));
    assert_eq!(r["changes"]["files"], json!(["prefs"]), "{r}");
    assert!(s.studies.is_empty() && s.interval == chartizer_core::session::defaults::INTERVAL && s.prefs.right_margin == 6);
    let file = read(&dir, "prefs.json");
    assert!(file.get("screener.screens").is_none() && file["watchlist.flags"]["SPY"] == "red", "the watchlists' flags stay: {file}");
    // One step to undo, the file too.
    agent(&mut s, "undo_edit", json!({}));
    assert!(s.studies.len() == 1 && s.prefs.right_margin == 12);
    assert_eq!(read(&dir, "prefs.json")["screener.screens"], json!(["x"]));
}

#[test]
fn ai_control_switches_the_sync() {
    let _serial = serial();
    let _dir = open("sync", "{}");
    let mut s = Session::new(false);
    assert_eq!(agent(&mut s, "sync_status", json!({}))["result"]["enabled"], false);
    assert_eq!(agent(&mut s, "sync_now", json!({}))["ok"], false);
    assert_eq!(agent(&mut s, "set_sync_enabled", json!({"enabled": true}))["result"]["enabled"], true);
    assert_eq!(agent(&mut s, "get_settings", json!({"section": "sync"}))["ok"], true);
    assert_eq!(agent(&mut s, "sync_now", json!({}))["error"], "No sync folder picked yet (Settings > Sync)");
    assert_eq!(agent(&mut s, "set_sync_enabled", json!({"enabled": false}))["result"]["enabled"], false);
}
