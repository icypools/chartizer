//! "Save as my default" on the Linux, Windows and Android shells: the session commands behind each indicator's three
//! actions (studyDefault, saveStudyDefault, resetStudy) and new indicators starting from the saved default, read from
//! prefs.json's "indicator.defaults" in the Mac's encoding (kind name → the study's template as JSON text).

use chartizer_core::indicators::StudyKind;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use serde_json::{json, Value};

fn session() -> Session {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.size = (1000.0, 700.0);
    s.set_bars(demo_bars(300, 3, Interval::D1));
    s
}

fn study(s: &Session, id: &str) -> Value {
    s.studies_json().as_array().unwrap().iter().find(|x| x["id"] == id).cloned().unwrap()
}

fn values(s: &Session, id: &str) -> Vec<f64> {
    study(s, id)["params"].as_array().unwrap().iter().map(|p| p["value"].as_f64().unwrap()).collect()
}

#[test]
fn save_then_new_indicators_start_from_it() {
    let mut s = session();
    let id = s.command(&json!({"cmd": "addStudy", "kind": "RSI"}))["id"].as_str().unwrap().to_string();
    let page = |s: &mut Session| s.command(&json!({"cmd": "studyPage", "id": id}))["defaults"].clone();
    assert_eq!((page(&mut s)["save"].as_str(), page(&mut s)["resets"][0]["id"].as_str()), (Some("Save as My Default"), Some("shipped")));
    s.update_study(&id, &json!({"params": [21.0], "color": "#112233"}));
    s.command(&json!({"cmd": "saveStudyDefault", "id": id}));
    let defaults = s.prefs.saved()["indicator.defaults"].clone();
    let t = defaults["RSI"].as_str().expect("the template as JSON text");
    let tv: Value = serde_json::from_str(t).unwrap();
    assert_ne!(tv["id"], json!(id), "a template keeps no chart's id");
    assert_eq!((page(&mut s)["save"].as_str(), page(&mut s)["canSave"] == false, page(&mut s)["resets"][0]["id"].as_str()), (Some("Saved"), true, Some("mine")));
    // Changed since: there is something to save again.
    s.command(&json!({"cmd": "studyEdit", "id": id, "row": "param:0", "value": 33}));
    assert_eq!(page(&mut s)["save"], "Save as My Default");
    s.command(&json!({"cmd": "resetStudy", "id": id, "to": "mine"}));
    assert_eq!(page(&mut s)["save"], "Saved");

    // A new one, by command or by the picker's toggle, starts from it.
    let id2 = s.command(&json!({"cmd": "addStudy", "kind": "RSI"}))["id"].as_str().unwrap().to_string();
    assert_ne!(id2, id);
    assert_eq!(values(&s, &id2), vec![21.0]);
    assert_eq!(study(&s, &id2)["color"], "#112233");

    // Another session (a grid cell, the next launch) takes it from prefs.json.
    let mut other = session();
    other.apply_prefs(&json!({"indicator.defaults": defaults}));
    other.toggle_study(StudyKind::Rsi, true);
    let id3 = other.studies[0].id.clone();
    assert_eq!(values(&other, &id3), vec![21.0]);
    // Other kinds stay as shipped.
    let m = other.command(&json!({"cmd": "addStudy", "kind": "MACD"}))["id"].as_str().unwrap().to_string();
    assert_eq!(values(&other, &m), vec![12.0, 26.0, 9.0]);
}

#[test]
fn reset_to_mine_and_to_shipped() {
    let mut s = session();
    let id = s.command(&json!({"cmd": "addStudy", "kind": "RSI"}))["id"].as_str().unwrap().to_string();
    // No saved default: "mine" is the shipped settings.
    s.update_study(&id, &json!({"params": [30.0]}));
    s.command(&json!({"cmd": "resetStudy", "id": id, "to": "mine"}));
    assert_eq!(s.prefs.saved()["indicator.defaults"], Value::Null);
    assert_eq!(values(&s, &id), vec![14.0]);

    s.update_study(&id, &json!({"params": [9.0]}));
    s.command(&json!({"cmd": "saveStudyDefault", "id": id}));
    s.update_study(&id, &json!({"params": [50.0]}));
    s.command(&json!({"cmd": "resetStudy", "id": id, "to": "mine"}));
    assert_eq!(values(&s, &id), vec![9.0]);

    // Shipped: the shipped settings, and the saved default is forgotten (the key goes: null).
    s.command(&json!({"cmd": "resetStudy", "id": id, "to": "shipped"}));
    assert_eq!(s.prefs.saved()["indicator.defaults"], Value::Null);
    assert_eq!(values(&s, &id), vec![14.0]);
    let id2 = s.command(&json!({"cmd": "addStudy", "kind": "RSI"}))["id"].as_str().unwrap().to_string();
    assert_eq!(values(&s, &id2), vec![14.0]);
}

#[test]
fn prefs_read_and_reset() {
    let mut s = session();
    // The Mac's own encoding of a saved default (IndicatorDefaults.save).
    let t = r##"{"colorHex":"#FF0000","id":"8C1E2F7A-0000-4000-8000-000000000000","kind":"Bollinger Bands","params":[30,2.5]}"##;
    s.apply_prefs(&json!({"indicator.defaults": {"Bollinger Bands": t, "junk": 3}}));
    assert_eq!(s.prefs.indicator_defaults.len(), 1, "only text entries are read");
    let id = s.command(&json!({"cmd": "addStudy", "kind": "BB"}))["id"].as_str().unwrap().to_string();
    assert_eq!(values(&s, &id), vec![30.0, 2.5]);
    // The other keys' partial applies keep them; null forgets them; Reset to defaults too.
    s.apply_prefs(&json!({"chart.eth": true}));
    assert_eq!(s.prefs.indicator_defaults.len(), 1);
    assert!(s.prefs.to_json().get("indicator.defaults").is_none(), "the shells write the key themselves");
    s.reset_to_defaults();
    assert!(s.prefs.indicator_defaults.is_empty());
    s.apply_prefs(&json!({"indicator.defaults": {"Bollinger Bands": t}}));
    s.apply_prefs(&json!({"indicator.defaults": null}));
    assert!(s.prefs.indicator_defaults.is_empty());
}
