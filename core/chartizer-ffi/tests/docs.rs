//! The person's files held by the core: an app says where they are once and then asks and edits without passing any.
//! (One test: the files are the process's own.)

use chartizer_ffi::call;
use serde_json::{json, Value};

#[test]
fn an_app_asks_and_edits_without_passing_a_file() {
    let dir = std::env::temp_dir().join(format!("chartizer-docs-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("prefs.json"), r#"{"mine": 1, "watchlist.flags": {"SPY": "red"}}"#).unwrap();
    let file = |n: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(dir.join(n)).unwrap()).unwrap() };
    let changed = || call(&json!({"fn": "changed"}))["changed"].take();

    assert_eq!(call(&json!({"fn": "open", "dir": dir, "cacheDir": dir.join("cache")})), json!({}));
    let first = call(&json!({"fn": "listView", "platform": "linux"}));
    assert_eq!(file("watchlists.json")["watchlists"][0]["id"], first["id"], "a first start's lists are kept");
    assert_eq!(changed(), json!([]));

    // An edit is saved, told once, and there for the next question.
    assert_eq!(call(&json!({"fn": "listApply", "op": {"op": "add", "symbol": "ZZZ"}})), json!({}));
    assert_eq!((changed(), changed()), (json!(["watchlists"]), json!([])));
    assert!(call(&json!({"fn": "listView", "platform": "linux"}))["rows"].as_array().unwrap().iter().any(|r| r["symbol"] == "ZZZ"));
    assert!(file("watchlists.json").to_string().contains("ZZZ"));

    // Preferences: the keys set, the rest kept.
    call(&json!({"fn": "prefsEdit", "set": {"curve.overlays": "1W"}}));
    assert_eq!(file("prefs.json"), json!({"mine": 1, "watchlist.flags": {"SPY": "red"}, "curve.overlays": "1W"}));
    assert_eq!(call(&json!({"fn": "prefsValues", "keys": ["curve.overlays"]})), json!({"curve.overlays": "1W"}));
    assert_eq!(call(&json!({"fn": "flags"}))["count"], 1);
    call(&json!({"fn": "flagEdit", "op": {"op": "clearAll"}}));
    assert_eq!(call(&json!({"fn": "flags"}))["count"], 0);

    // The windows' desks read and save their own.
    let r = call(&json!({"fn": "portfolioDo", "desk": "t", "op": "new", "demo": true}));
    assert!(r["error"].is_null() && r["file"].is_null(), "{r}");
    call(&json!({"fn": "themeCreate", "name": "Mine", "from": "paper"}));
    assert_eq!(file("themes.json")[0]["name"], "Mine");
    assert_eq!(changed(), json!(["themes", "prefs"]));

    // Every chart has the one set of preferences: a change on one is saved, and the other has it when it is next asked or drawn.
    let (mut a, mut b) = (chartizer_core::session::Session::default(), chartizer_core::session::Session::default());
    a.command(&json!({"cmd": "magnet", "on": true}));
    a.command(&json!({"cmd": "runMenu", "id": "toggleHidden", "key": "volume"}));
    assert_eq!((&file("prefs.json")["draw.magnet"], &file("prefs.json")["chart.hidden"]), (&json!(true), &json!(["volume"])));
    b.command(&json!({"cmd": "studies"}));
    a.command(&json!({"cmd": "runMenu", "id": "toggleHidden", "key": "ma"}));
    a.command(&json!({"cmd": "toggleFavorite", "interval": "3m"}));
    b.render(400.0, 300.0);
    assert!(b.prefs.magnet && b.prefs.favorite_intervals.contains(&"3m".to_string()));
    assert_eq!(b.prefs.hidden, ["volume"], "what is hidden is each chart's own");
    call(&json!({"fn": "prefsEdit", "set": {"draw.magnet": null, "chart.hidden": null}}));
    assert!(!a.command(&json!({"cmd": "prefs"}))["draw.magnet"].as_bool().unwrap());
    assert_eq!(a.prefs.hidden, ["volume", "ma"]);
    assert_eq!(changed(), json!(["prefs"]));

    // AI control and undo: an agent's edit is saved, and undone in the file.
    let mut s = chartizer_core::session::Session::default();
    let mut agent = |command: &str, args: Value| chartizer_ffi::control::run(Some(&mut s), &json!({"command": command, "args": args, "state": {"demo": true}}));
    let lists = file("watchlists.json");
    let r = agent("create_watchlist", json!({"name": "Agent"}));
    assert_eq!((&r["ok"], &r["changes"]["files"], &r["changes"]["watchlists"]), (&json!(true), &json!(["watchlists"]), &Value::Null), "{r}");
    assert!(file("watchlists.json").to_string().contains("Agent"));
    assert_eq!(agent("undo_edit", json!({}))["ok"], true);
    assert_eq!(file("watchlists.json"), lists);
    assert_eq!(changed(), json!(["watchlists"]));

    // What another device's sync writes is taken, and told.
    let was = std::fs::read_to_string(dir.join("prefs.json")).unwrap();
    assert!(chartizer_core::userfile::replace(&dir.join("prefs.json"), Some(&was), r#"{"mine": 2}"#).unwrap());
    assert_eq!(changed(), json!(["prefs"]));
    assert_eq!(call(&json!({"fn": "prefsValues", "keys": ["curve.overlays"]})), json!({"curve.overlays": "1M"}));
    let _ = std::fs::remove_dir_all(&dir);
}
