//! The sync functions of `cz_call` (sync_call.rs): switch, folder, a pass, status, reset; and the `remote` flow the
//! Android app uses for picked folders.
use chartizer_ffi::call;
use serde_json::{json, Value};
use std::path::PathBuf;

/// They share the pending folder pass (sync_call.rs PENDING).
/// Run in parallel they would change it under each other, so the tests here take turns.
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
    let d = std::env::temp_dir().join(format!("cz-synccall-{tag}-{}-{:?}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&d).unwrap();
    Temp(d)
}

fn c(v: Value) -> Value {
    let r = call(&v);
    assert!(r.get("error").is_none_or(Value::is_null) || v["fn"] == "syncCommit", "{v} → {r}");
    r
}

#[test]
fn switch_folder_pass_and_reset() {
    let _serial = serial();
    let (dev, folder) = (temp("dev"), temp("folder"));
    let d = dev.to_str().unwrap();
    std::fs::write(dev.join("watchlists.json"), r#"{"version":1,"watchlists":[{"id":"A","name":"Watchlist","symbols":["SPY"]}]}"#).unwrap();
    let s = c(json!({"fn":"syncStatus","localDir": d}));
    assert_eq!(s["state"], "off");
    assert_eq!(s["enabled"], false);
    assert_eq!(s["files"].as_array().unwrap().len(), 7);
    // Off: a pass does nothing.
    let r = c(json!({"fn":"syncNow","localDir": d}));
    assert_eq!(r["changes"], json!([]));
    assert!(!folder.join("watchlists.json").exists());
    let s = c(json!({"fn":"syncSet","localDir": d, "enabled": true}));
    if s["envFolder"] == false {
        assert_eq!(s["state"], "needsFolder");
    }
    let s = c(json!({"fn":"syncSet","localDir": d, "folder": folder.to_str().unwrap()}));
    assert_eq!(s["pickedFolder"], folder.to_str().unwrap());
    let stamp = c(json!({"fn":"syncStamp","localDir": d}))["stamp"].clone();
    let r = c(json!({"fn":"syncNow","localDir": d, "dir": folder.to_str().unwrap()}));
    assert_eq!(r["changes"], json!(["watchlists.json → folder"]));
    assert_eq!(r["state"], "idle");
    assert!(r["lastSync"].as_f64().unwrap() > 0.0);
    assert_eq!(r["stamp"], stamp);
    assert!(folder.join("watchlists.json").exists());
    // The other device's change comes back as a reload.
    std::fs::write(folder.join("watchlists.json"), r#"{"version":1,"watchlists":[{"id":"A","name":"Watchlist","symbols":["SPY","QQQ"]}]}"#).unwrap();
    let r = c(json!({"fn":"syncNow","localDir": d, "dir": folder.to_str().unwrap()}));
    assert_eq!(r["reload"], json!(["watchlists.json"]));
    assert_ne!(r["stamp"], stamp);
    assert!(std::fs::read_to_string(dev.join("watchlists.json")).unwrap().contains("QQQ"));
    // Saved in sync.json, which never syncs.
    assert!(dev.join("sync.json").exists() && !folder.join("sync.json").exists());
    let s = c(json!({"fn":"syncStatus","localDir": d}));
    assert_eq!(s["lastChanges"], json!(["watchlists.json ← folder"]));
    let s = c(json!({"fn":"syncSet","localDir": d, "reset": true}));
    assert_eq!(s["enabled"], false);
    assert_eq!(s["state"], "off");
    assert_eq!(s["pickedFolder"], folder.to_str().unwrap());
}

#[test]
fn remote_flow() {
    let _serial = serial();
    let dev = temp("saf");
    let d = dev.to_str().unwrap();
    std::fs::write(dev.join("prefs.json"), r#"{"chart.rightMargin": 6}"#).unwrap();
    c(json!({"fn":"syncSet","localDir": d, "enabled": true, "folder": "content://tree/x"}));
    let r = c(json!({"fn":"syncNow","localDir": d, "remote": {"prefs.json": {"text": null, "modified": 0}}}));
    assert_eq!(r["writeRemote"]["prefs.json"].as_str().map(|t| t.contains("rightMargin")), Some(true));
    // The write failed: the error shows and the next pass writes again.
    let s = call(&json!({"fn":"syncCommit","localDir": d, "error": "Permission denied"}));
    assert_eq!(s["state"], "error");
    assert_eq!(s["error"], "Permission denied");
    // (the last error shows until a pass succeeds)
    let r = call(&json!({"fn":"syncNow","localDir": d, "remote": {}}));
    let text = r["writeRemote"]["prefs.json"].as_str().unwrap().to_string();
    let bundle = r["writeRemote"][s["bundle"].as_str().unwrap()].as_str().unwrap().to_string();
    let s = c(json!({"fn":"syncCommit","localDir": d}));
    assert_eq!(s["state"], "idle");
    let r = c(json!({"fn":"syncNow","localDir": d, "remote": {"prefs.json": {"text": text, "modified": 1}, "Chartizer Sync.json": {"text": bundle, "modified": 1}}}));
    assert_eq!(r["writeRemote"], json!({}));
    assert_eq!(r["changes"], json!([]));
    c(json!({"fn":"syncCommit","localDir": d}));
}

#[test]
fn overlay() {
    let _serial = serial();
    let r = c(json!({"fn":"syncOverlay","file": r#"{"chartStyle":{"x":1},"studies":[1]}"#, "value": {"studies": []}}));
    let v: Value = serde_json::from_str(r["text"].as_str().unwrap()).unwrap();
    // Another device's keys are kept, and the keys the Mac's settings.json needs are added.
    assert_eq!(v["chartStyle"], json!({"x":1}));
    assert_eq!(v["studies"], json!([]));
    assert_eq!(v["locked"], json!(false));
    assert_eq!(v["drawings"], json!({}));
}

#[test]
fn export_and_import_settings_files() {
    let _serial = serial();
    let (a, b) = (temp("exp-a"), temp("exp-b"));
    std::fs::write(a.join("watchlists.json"), r#"{"version":1,"watchlists":[{"id":"A","name":"Watchlist","symbols":["SPY","QQQ"]}],"selectedListID":"A"}"#).unwrap();
    std::fs::write(a.join("chart.json"), r#"{"magnet":true,"symbol":"AAPL"}"#).unwrap();
    std::fs::write(a.join("prefs.json"), r#"{"chart.rightMargin":9,"aiControl":true}"#).unwrap();
    let text = c(json!({"fn":"syncExport","localDir": a.to_str().unwrap()}))["text"].as_str().unwrap().to_string();
    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["chartizer"], 1);
    // chart.json goes out as the Mac's settings.json.
    assert_eq!(doc["files"]["settings.json"]["magnet"], true);
    assert!(doc["files"].get("chart.json").is_none());
    // Into another device: new files taken as they are, existing ones merged with their device-only keys kept.
    std::fs::write(b.join("prefs.json"), r#"{"chart.rightMargin":2,"aiControl":false}"#).unwrap();
    let r = c(json!({"fn":"syncImport","localDir": b.to_str().unwrap(), "text": text}));
    let changed: Vec<String> = r["changed"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    assert!(changed.contains(&"settings.json".to_string()) && changed.contains(&"prefs.json".to_string()));
    assert!(r["reload"].as_array().unwrap().contains(&json!("chart.json")));
    let p: Value = serde_json::from_str(&std::fs::read_to_string(b.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(p["chart.rightMargin"], 9);
    assert_eq!(p["aiControl"], false);
    assert_eq!(std::fs::read_to_string(b.join("watchlists.json")).unwrap().contains("QQQ"), true);
    // The same document again changes nothing; a file that isn't an export is an error.
    assert_eq!(c(json!({"fn":"syncImport","localDir": b.to_str().unwrap(), "text": text}))["changed"], json!([]));
    assert!(call(&json!({"fn":"syncImport","localDir": b.to_str().unwrap(), "text": "{}"}))["error"].is_string());
}

/// Settings' "damaged files kept aside" line and its Remove, over cz_call (every shell: `swift.userFilesAside`,
/// `swift.userFilesAsideRemove`; the Mac and iPhone through cz_swift_call). Not an AI-control tool.
#[test]
fn damaged_files_kept_aside_line_and_remove() {
    let d = temp("aside");
    let dir = d.display().to_string();
    let r = c(json!({"fn": "swift.userFilesAside", "dir": dir}));
    assert_eq!((r["count"].clone(), r["text"].clone()), (json!(0), json!("")));
    std::fs::write(d.join("layouts.json"), "{}").unwrap();
    std::fs::write(d.join("layouts-damaged-2026-12-14-101010.json"), "x").unwrap();
    std::fs::write(d.join("prefs-damaged-2026-12-13-101010-2.json"), "x").unwrap();
    let r = c(json!({"fn": "swift.userFilesAside", "dir": dir}));
    assert_eq!(r["text"], "2 damaged files kept aside");
    assert_eq!(r["files"], json!(["layouts-damaged-2026-12-14-101010.json", "prefs-damaged-2026-12-13-101010-2.json"]));
    let r = c(json!({"fn": "swift.userFilesAsideRemove", "dir": dir}));
    assert_eq!((r["removed"].clone(), r["count"].clone()), (json!(2), json!(0)));
    assert!(d.join("layouts.json").exists());
    let tools = chartizer_ffi::control::tools().to_string();
    assert!(!tools.contains("damaged") && !tools.contains("set_aside"), "not in AI control");
}
