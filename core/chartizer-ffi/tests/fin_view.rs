//! finView's new tabs through the JSON entry point, on offline demo data.
use serde_json::json;

#[test]
fn fin_view_tabs_demo() {
    let call = |extra: serde_json::Value| {
        let mut o = json!({"fn": "finView", "symbol": "DEMO", "demo": true, "w": 700});
        o.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        chartizer_ffi::call(&o)
    };
    let e = call(json!({"tab": "estimates", "metric": "revenue", "annual": false, "hover": 2}));
    assert_eq!(e["metric"], "revenue");
    assert!(!e["ops"].as_str().unwrap().is_empty());
    assert_eq!(e["name"], "Demo Corp");
    let d = call(json!({"tab": "dividends", "basis": 1}));
    assert_eq!(d["basis"], 1);
    assert_eq!(d["title"], "Dividends per Share");
    assert!(d["ops"].as_str().unwrap().starts_with('['));
    let s = call(json!({"tab": "statements", "annual": true}));
    assert_eq!(s["title"], "Income Statement");
    assert!(s["footnote"].as_str().unwrap().starts_with("Source: SEC EDGAR"));
    assert_eq!(s["rows"][0]["cells"].as_array().unwrap().len(), s["columns"].as_array().unwrap().len());
}
