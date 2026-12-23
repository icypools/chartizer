//! The theme picker and editor through the JSON entry point (one test: the themes are the process's own).

use chartizer_ffi::call;
use serde_json::{json, Value};

#[test]
fn the_themes() {
    let dir = std::env::temp_dir().join(format!("chartizer-themes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    call(&json!({"fn": "open", "dir": dir}));
    let ask = |v: Value| call(&v);
    let prefs = || -> Value { serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap() };
    let editor = |id: &str| ask(json!({"fn": "themeEditor", "id": id}));
    let edit = |op: &str, id: &str, more: Value| {
        let mut v = json!({"fn": "themeDo", "op": op, "id": id});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ask(v)
    };
    let picked = || {
        let v = ask(json!({"fn": "themes"}));
        v["families"].as_array().unwrap().iter().find(|f| f["picked"] == true).map(|f| f["id"].as_str().unwrap().to_string()).unwrap_or_default()
    };
    let color = |id: &str| editor(id)["groups"][0]["keys"].as_array().unwrap().iter().find(|k| k["key"] == "background").unwrap()["color"].clone();
    assert_eq!(picked(), "paper");

    // A new one is in use at once and opens in the editor, on the variant the app shows.
    let id = ask(json!({"fn": "themeDo", "op": "new", "from": "solar"}))["edit"].as_str().unwrap().to_string();
    assert_eq!(picked(), id);
    let e = editor(&id);
    assert_eq!((&e["variant"], e["groups"].as_array().unwrap().len(), &e["groups"][5]["swatches"]), (&json!("light"), 6, &json!(true)));
    let light = color(&id);
    edit("variant", &id, json!({"value": "dark"}));
    assert_eq!(edit("color", &id, json!({"key": "background", "color": "#102030"})), json!({}));
    assert_eq!((editor(&id)["variant"].as_str(), color(&id)), (Some("dark"), json!("#102030")));
    // The charts show that variant; what is saved is the person's own pick.
    let now = ask(json!({"fn": "themeNow"}));
    assert_eq!((&now["background"], &now["appearance"]), (&json!("#102030"), &json!("dark")));
    assert_eq!((prefs()["appearance"].is_null(), ask(json!({"fn": "themes"}))["appearance"].as_str()), (true, Some("system")));
    assert!(edit("color", &id, json!({"key": "background", "color": "blue"}))["error"].is_string());
    assert_eq!(edit("monospaced", &id, json!({"on": true})), json!({}));
    assert_eq!(editor(&id)["monospaced"], true);
    edit("rename", &id, json!({"name": " Desk "}));
    assert_eq!(editor(&id)["name"], "Desk");

    // A copy opens in its place: the editor it came from closes after it opened, which leaves the copy's variant shown.
    let copy = edit("duplicate", &id, json!({}))["edit"].as_str().unwrap().to_string();
    assert_eq!((editor(&copy)["name"].as_str(), editor(&copy)["variant"].as_str(), picked()), (Some("Desk 2"), Some("dark"), copy.clone()));
    ask(json!({"fn": "themeClose", "id": id}));
    assert_eq!(ask(json!({"fn": "themeNow"}))["dark"], true);
    ask(json!({"fn": "themeClose", "id": copy}));
    assert_eq!((ask(json!({"fn": "themeNow"}))["dark"].clone(), color(&id)), (json!(false), light));
    ask(json!({"fn": "themeClose", "id": id}));

    // Out to a file and in again.
    let ex = edit("export", &id, json!({}))["export"].clone();
    assert_eq!(ex["name"], "Desk");
    let im = ask(json!({"fn": "themeDo", "op": "import", "text": ex["text"]}));
    assert_eq!(im["said"], "Imported “Desk 3”.");
    assert_eq!(picked(), im["edit"]);
    assert!(ask(json!({"fn": "themeDo", "op": "import", "text": "{}"}))["error"].is_string());

    // Colors back and deleting ask first.
    assert_eq!(edit("reset", &id, json!({}))["ask"]["button"], "Reset");
    edit("variant", &id, json!({"value": "dark"}));
    assert_eq!(color(&id), "#102030");
    assert_eq!(edit("reset", &id, json!({"sure": true})), json!({}));
    assert_ne!(color(&id), "#102030");
    ask(json!({"fn": "themeClose", "id": id}));
    assert_eq!(edit("delete", &im["edit"].as_str().unwrap(), json!({}))["ask"]["title"], "Delete “Desk 3”?");
    edit("delete", im["edit"].as_str().unwrap(), json!({"sure": true}));
    assert!(editor(im["edit"].as_str().unwrap())["gone"].is_string());
    assert_eq!(ask(json!({"fn": "themeNow"}))["id"], "paper", "a deleted one in use falls back");

    // A built-in one is changed as a copy; picking one half of the appearance ends what the editor showed.
    assert_eq!(edit("use", "solar", json!({})), json!({}));
    assert_eq!(picked(), "solar");
    assert!(edit("delete", "solar", json!({"sure": false}))["error"].is_string());
    ask(json!({"fn": "themeDo", "op": "appearance", "value": "dark"}));
    assert_eq!((prefs()["appearance"].as_str(), ask(json!({"fn": "themeNow"}))["dark"].as_bool()), (Some("dark"), Some(true)));
    let _ = std::fs::remove_dir_all(&dir);
}
