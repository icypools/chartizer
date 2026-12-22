//! cz_call's custom-theme functions (one test: they share the loaded themes).

use chartizer_ffi::call;
use serde_json::json;

#[test]
fn theme_calls() {
    let r = call(&json!({"fn":"themesLoad","file":"[]"}));
    assert_eq!(r["themes"].as_array().unwrap().len(), 0);
    assert_eq!(r["colorKeys"].as_array().unwrap().len(), 6);
    let r = call(&json!({"fn":"themeCreate","name":"Mine","from":"solar"}));
    let id = r["theme"]["id"].as_str().unwrap().to_string();
    assert_eq!(r["theme"]["base"], "solar");
    let r = call(&json!({"fn":"themeSetColor","id": id,"dark":true,"key":"background","color":"#102030"}));
    assert_eq!(r["theme"]["dark"]["colors"]["background"], "#102030");
    assert!(r["file"].as_str().unwrap().contains("#102030"));
    assert!(call(&json!({"fn":"themeSetColor","id": id,"key":"background","color":"blue"}))["error"].is_string());
    assert_eq!(call(&json!({"fn":"themeRename","id": id,"name":"Desk"}))["theme"]["name"], "Desk");
    assert_eq!(call(&json!({"fn":"themeSetMonospaced","id": id,"dark":false,"on":true}))["theme"]["light"]["monospaced"], true);
    let dup = call(&json!({"fn":"themeDuplicate","id": id}));
    assert_eq!(dup["theme"]["name"], "Desk 2");
    assert_eq!(dup["prefs"], json!({"lightTheme": dup["theme"]["light"]["id"], "darkTheme": dup["theme"]["dark"]["id"]}), "picked at once");
    let ex = call(&json!({"fn":"themeExport","id": id}));
    assert_eq!(ex["name"], "Desk");
    let im = call(&json!({"fn":"themeImport","text": ex["text"]}));
    assert_eq!(im["theme"]["name"], "Desk 3");
    assert_eq!(im["theme"]["dark"]["colors"]["background"], "#102030");
    assert!(call(&json!({"fn":"themeImport","text":"{}"}))["error"].is_string());
    let reset = call(&json!({"fn":"themeReset","id": id}));
    assert_ne!(reset["theme"]["dark"]["colors"]["background"], "#102030");
    let del = call(&json!({"fn":"themeDelete","id": id}));
    assert_eq!(del["themes"].as_array().unwrap().len(), 2);
    assert!(call(&json!({"fn":"themeDelete","id": id}))["error"].is_string());
    let demo = call(&json!({"fn":"themeDemo"}));
    assert_eq!(demo["theme"]["name"], "Sunset");
    assert_eq!(call(&json!({"fn":"themeDemo"}))["theme"]["id"], demo["theme"]["id"], "made once");
    // Reloading the saved file gives the same themes.
    let file = demo["file"].as_str().unwrap().to_string();
    assert_eq!(call(&json!({"fn":"themesLoad","file": file}))["themes"], demo["themes"]);
}
