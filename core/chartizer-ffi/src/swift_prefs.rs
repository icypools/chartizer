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
        "uiAppearance" => {
            let o = |k: &str| v[k].as_str();
            // Before light and dark themes there was one: both variants of its family.
            let old = o("theme").and_then(chartizer_core::theme::family_ids);
            let (l, d, m) = ui_state::resolved_appearance(o("lightTheme"), o("darkTheme"), old.as_ref().map(|(l, d)| (l.as_str(), d.as_str())), o("appearance"), v["families"].as_bool().unwrap_or(false));
            Ok(json!({"light": l, "dark": d, "mode": m}))
        }
        "listWidth" => {
            let total = v["total"].as_f64().unwrap_or(0.0);
            let (min, max) = ui_state::list_limits(total);
            Ok(json!({"min": min, "max": max, "width": ui_state::list_width(total, v["saved"].as_f64())}))
        }
        "uiSavedWidth" => Ok(json!({"width": ui_state::saved_width(v["width"].as_u64().map(f64::from_bits)).map(f64::to_bits)})),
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
