//! The Financials window through the JSON entry point, on offline demo data.
use serde_json::{json, Value};

#[test]
fn the_financials_window() {
    let dir = std::env::temp_dir().join(format!("chartizer-fin-{}", std::process::id()));
    let ask = |v: Value| chartizer_ffi::call(&v);
    ask(json!({"fn": "open", "dir": dir, "demo": true}));
    let w = ask(json!({"fn": "finView", "symbol": "DEMO"}));
    assert_eq!((w["tab"].as_str(), &w["cards"], &w["refreshing"]), (Some("earnings"), &json!(["eps", "revenue"]), &json!(false)));
    // The tab picked is the one next time.
    let d = ask(json!({"fn": "finView", "symbol": "DEMO", "tab": "Dividends"}));
    assert_eq!((d["tab"].as_str(), &d["cards"]), (Some("dividends"), &json!(["dividends"])));
    assert_eq!(ask(json!({"fn": "finView", "symbol": "DEMO"}))["tab"], "dividends");
    let card = |more: Value| {
        let mut v = json!({"fn": "finCard", "desk": "w", "symbol": "DEMO", "card": "dividends", "w": 700});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ask(v)
    };
    assert_eq!(card(json!({"choice": 1}))["title"], "Dividends per Share");
    let light = card(json!({}));
    assert_eq!(light["choice"]["picked"], 1);
    ask(json!({"fn": "systemDark", "on": true}));
    assert_ne!(card(json!({}))["ops"], light["ops"], "drawn for dark");
    let now = ask(json!({"fn": "themeNow"}));
    assert_eq!((now["appearance"].as_str(), &now["showsDark"]), (Some("system"), &json!(true)));
    ask(json!({"fn": "finClose", "desk": "w"}));
    assert_eq!(card(json!({}))["choice"]["picked"], 0);
    let _ = std::fs::remove_dir_all(dir);
}
