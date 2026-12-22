//! The Swift apps' preferences (`cz_swift_call`, `{"fn":"swift.<name>", …}`): the shipped defaults (Defaults.swift),
//! prefs.json's keys as the app reads them, and the file's text (chartizer_core::prefs). Swift keeps the file I/O and
//! the dictionary of what was saved; every typed read comes from the `resolved` map returned here.

use crate::swift_call::{st, R};
use chartizer_core::{prefs, ui_state, watchlist};
use serde_json::{json, Map, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    let r = match f {
        "prefsDefaults" => Ok(prefs::shipped()),
        // {text} → {map: the file's contents or null when unreadable, resolved: every key as read}
        "prefsLoad" => {
            let m = prefs::parse_file(st(&v["text"]));
            let resolved = prefs::resolved(m.as_ref().unwrap_or(&Map::new()));
            Ok(json!({"map": m.map(Value::Object), "resolved": resolved}))
        }
        // {map} → {text: prefs.json's text, resolved}
        "prefsSave" => {
            let m = v["map"].as_object().cloned().unwrap_or_default();
            Ok(json!({"text": prefs::file_text(&m), "resolved": prefs::resolved(&m)}))
        }
        // settings.json: {state: the UIState as Swift's encoder writes it (compact text)} → {text}
        "uiText" => serde_json::from_str::<Value>(st(&v["state"])).map(|s| json!({"text": ui_state::settings_text(&s)})).map_err(|e| e.to_string()),
        // {text: settings.json} → {state: the state as Swift's encoder writes it (compact text), or null when unreadable}
        "uiLoad" => Ok(json!({"state": ui_state::settings_load(st(&v["text"])).map(|s| chartizer_core::swift_json::encoder_compact(&s))})),
        "uiEnums" => Ok(ui_state::enum_values()),
        // {averages: [MovingAverage] as encoded text} → {keep: indices}
        "uiDedupe" => serde_json::from_str::<Vec<Value>>(st(&v["averages"])).map(|a| json!({"keep": ui_state::deduped_averages(&a)})).map_err(|e| e.to_string()),
        "uiAppearance" => {
            let o = |k: &str| v[k].as_str();
            let old = o("oldLight").zip(o("oldDark"));
            let (l, d, m) = ui_state::resolved_appearance(o("lightTheme"), o("darkTheme"), old, o("appearance"), v["families"].as_bool().unwrap_or(false));
            Ok(json!({"light": l, "dark": d, "mode": m}))
        }
        "uiZoomWidth" => Ok(json!({"width": ui_state::zoom_width(v["width"].as_f64().unwrap_or(0.0))})),
        // Doubles as their bit patterns (NaN and infinities too).
        "uiPriceScale" => {
            let b = |k: &str| f64::from_bits(v[k].as_u64().unwrap_or(0));
            let (s, c) = ui_state::price_scale(b("stretch"), b("shift"));
            Ok(json!({"stretch": s.to_bits(), "shift": c.to_bits()}))
        }
        "uiSavedWidth" => Ok(json!({"width": ui_state::saved_width(v["width"].as_u64().map(f64::from_bits)).map(f64::to_bits)})),
        // {study: a Study as encoded text, id: its new id} → {json: the template's text}
        "indicatorTemplate" => serde_json::from_str::<Value>(st(&v["study"])).map(|s| json!({"json": ui_state::indicator_template(&s, st(&v["id"]))})).map_err(|e| e.to_string()),
        "firstRunReport" => {
            let lists: Vec<Vec<String>> = watchlist::defaults(String::new())
                .into_iter()
                .map(|w| std::iter::once(w.name).chain(w.symbols).collect())
                .collect();
            Ok(ui_state::first_run_report(&v["state"], &lists))
        }
        _ => return None,
    };
    Some(r)
}
