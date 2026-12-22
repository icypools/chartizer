//! A save made while a sync's changes haven't been read in yet doesn't undo them (userfile.rs `replace`).

use chartizer_core::{sync, userfile};
use serde_json::{json, Value};

/// What the app has shown is one list for the whole process: one of these tests at a time.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lists(symbols: &[&str]) -> String {
    json!({"version": 1, "watchlists": [{"id": "A", "name": "Tech", "symbols": symbols}], "selectedListID": "A"}).to_string()
}

fn symbols(text: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(text).unwrap();
    v["watchlists"][0]["symbols"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn a_save_from_older_memory_keeps_what_a_sync_brought() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    userfile::shown(None);
    let dir = std::env::temp_dir().join(format!("chartizer-unread-{}", std::process::id()));
    let (here, folder) = (dir.join("here"), dir.join("folder"));
    std::fs::create_dir_all(&here).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let file = here.join("watchlists.json");
    let dev = sync::Device::new(&here);
    userfile::save(&file, &lists(&["AAPL"])).unwrap();
    assert!(sync::sync_folder(&dev, &folder).error.is_none());

    // Another device adds NVDA; it arrives, and the app adds AMD to the list it still has in memory.
    std::fs::write(folder.join("watchlists.json"), lists(&["AAPL", "NVDA"])).unwrap();
    let r = sync::sync_folder(&dev, &folder);
    assert_eq!(r.reload, ["watchlists.json"]);
    userfile::save(&file, &lists(&["AAPL", "AMD"])).unwrap();
    let mut now = symbols(&std::fs::read_to_string(&file).unwrap());
    now.sort();
    assert_eq!(now, ["AAPL", "AMD", "NVDA"]);

    // The next pass takes it there too, and once the app has read the file, what it removes is removed.
    sync::sync_folder(&dev, &folder);
    assert_eq!(symbols(&std::fs::read_to_string(folder.join("watchlists.json")).unwrap()).len(), 3);
    assert_eq!(userfile::shown(None).len(), 1);
    userfile::save(&file, &lists(&["AAPL"])).unwrap();
    sync::sync_folder(&dev, &folder);
    assert_eq!(symbols(&std::fs::read_to_string(folder.join("watchlists.json")).unwrap()), ["AAPL"]);

    // A pass doesn't write over a save made since it read the file.
    assert!(!userfile::replace(&file, Some("older"), "{}").unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The apps read prefs.json just before they save it and write the charts' own values over it.
#[test]
fn a_settings_save_from_older_values_keeps_what_a_sync_brought() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    userfile::shown(None);
    let dir = std::env::temp_dir().join(format!("chartizer-unread-prefs-{}", std::process::id()));
    let (here, folder) = (dir.join("here"), dir.join("folder"));
    std::fs::create_dir_all(&here).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let file = here.join("prefs.json");
    let read = || serde_json::from_str::<Value>(&userfile::read(&file).unwrap()).unwrap();
    let dev = sync::Device::new(&here);
    userfile::save(&file, r#"{"chart.eth":false,"chart.magnet":false}"#).unwrap();
    sync::sync_folder(&dev, &folder);
    std::fs::write(folder.join("prefs.json"), r#"{"chart.eth":true,"chart.magnet":false}"#).unwrap();
    sync::sync_folder(&dev, &folder);
    let mut v = read();
    assert_eq!(v["chart.eth"], true);
    v["chart.eth"] = json!(false);
    v["chart.magnet"] = json!(true);
    userfile::save(&file, &v.to_string()).unwrap();
    assert_eq!((&read()["chart.eth"], &read()["chart.magnet"]), (&json!(true), &json!(true)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_older_export_brings_its_theme() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("chartizer-oldexport-{}", std::process::id()));
    let export = json!({"chartizer": 1, "files": {"settings.json": {"locked": false, "appearance": "dark", "darkTheme": "midnight"}}}).to_string();
    sync::import_dir(&dir, &export, true).unwrap();
    let prefs: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert_eq!((&prefs["appearance"], &prefs["darkTheme"]), (&json!("dark"), &json!("midnight")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app writes the file it has just read back, before it says that it shows it; and it says so only of what it read.
#[test]
fn what_a_sync_brought_outlives_a_save_and_another_files_reload() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    userfile::shown(None);
    let dir = std::env::temp_dir().join(format!("chartizer-unread-shown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("portfolios.json");
    userfile::save(&file, "[]").unwrap();
    assert!(userfile::replace(&file, Some("[]"), r#"[{"id":"P"}]"#).unwrap());
    userfile::save(&file, r#"[{"id":"P"}]"#).unwrap();
    assert!(userfile::shown(Some(&["prefs.json".into()])).is_empty());
    assert_eq!(userfile::shown(Some(&["portfolios.json".into()])), [("portfolios.json", Some("[]".to_string()), r#"[{"id":"P"}]"#.to_string())]);
    assert!(userfile::shown(None).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A shared file that is there but doesn't open (here: a folder of that name) isn't missing.
#[test]
fn a_shared_file_that_cant_be_read_is_left_alone() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("chartizer-unread-locked-{}", std::process::id()));
    let (here, folder) = (dir.join("here"), dir.join("folder"));
    std::fs::create_dir_all(&here).unwrap();
    std::fs::create_dir_all(folder.join("portfolios.json")).unwrap();
    userfile::save(&here.join("portfolios.json"), r#"[{"id":"P"}]"#).unwrap();
    let rep = sync::sync_folder(&sync::Device::new(&here), &folder);
    assert!(rep.error.unwrap().contains("portfolios.json"));
    assert!(folder.join("portfolios.json").is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_step_follows_an_item_the_first_sync_gave_another_id() {
    let list = |id: &str, s: Value| json!({"watchlists": [{"id": id, "name": "Watchlist", "symbols": s}]}).to_string();
    let t = sync::rebased("watchlists.json", Some(&list("MINE", json!(["AAPL", "AMD"]))), &list("THEIRS", json!(["AAPL", "AMD", "NVDA"])), &list("MINE", json!(["AAPL"]))).unwrap();
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["watchlists"].as_array().unwrap().len(), 1);
    assert_eq!((&v["watchlists"][0]["id"], &v["watchlists"][0]["symbols"]), (&json!("THEIRS"), &json!(["AAPL", "NVDA"])));
}
