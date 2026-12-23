//! `open`'s debug hooks (CI's captures): what they set stands for this run and isn't written; edits of the watchlist are.
//! (Alone in its file: the environment and the files are the process's own.)

use chartizer_ffi::call;
use serde_json::json;

#[test]
fn a_captures_settings_stand_without_being_written() {
    let dir = std::env::temp_dir().join(format!("chartizer-start-hooks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mine = r#"{"appearance": "light", "mine": 1}"#;
    std::fs::write(dir.join("prefs.json"), mine).unwrap();
    std::env::set_var("CHARTIZER_PREFS", r#"{"appearance": "dark"}"#);
    std::env::set_var("CHARTIZER_THEME_DEMO", "1");
    std::env::set_var("CHARTIZER_WATCHLIST_OPS", r#"[{"op": "add", "symbol": "ZZZ"}]"#);
    assert_eq!(call(&json!({"fn": "open", "dir": dir, "cacheDir": dir.join("cache"), "demo": true})), json!({}));
    let now = call(&json!({"fn": "prefsValues", "keys": ["appearance", "darkTheme"]}));
    assert_eq!(now["appearance"], "dark");
    assert!(now["darkTheme"].as_str().unwrap().starts_with(chartizer_core::theme::CUSTOM_PREFIX), "the sample theme is picked: {now}");
    assert_eq!(std::fs::read_to_string(dir.join("prefs.json")).unwrap(), mine);
    assert!(!dir.join("themes.json").exists());
    assert!(std::fs::read_to_string(dir.join("watchlists.json")).unwrap().contains("ZZZ"));
    // What the person changes then is.
    call(&json!({"fn": "prefsEdit", "set": {"draw.magnet": true}}));
    assert!(std::fs::read_to_string(dir.join("prefs.json")).unwrap().contains("draw.magnet"));
    let _ = std::fs::remove_dir_all(&dir);
}
