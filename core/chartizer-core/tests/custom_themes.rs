//! Custom themes (Theme.swift CustomTheme / CustomThemes): editing, export / import, and themes.json in the Swift
//! app's shape.

use chartizer_core::session::Session;
use chartizer_core::theme::{self, normalized_hex, CustomThemes, COLOR_KEYS};
use serde_json::{json, Map, Value};

/// They share the process-wide custom themes (theme.rs CUSTOM).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn golden_themes() -> Vec<Value> {
    let d: Value = serde_json::from_str(include_str!("../../golden/themes.json")).unwrap();
    d["themes"].as_array().unwrap().clone()
}

fn colors(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect()
}

#[test]
fn hex_normalization() {
    let _serial = serial();
    assert_eq!(normalized_hex("#abc").as_deref(), Some("#AABBCC"));
    assert_eq!(normalized_hex(" 12ab3F ").as_deref(), Some("#12AB3F"));
    assert_eq!(normalized_hex("#12345"), None);
    assert_eq!(normalized_hex("#GGGGGG"), None);
    assert_eq!(normalized_hex(""), None);
}

#[test]
fn create_from_family_copies_both_variants() {
    let _serial = serial();
    let mut c = CustomThemes::default();
    let t = c.create("My theme", "midnight");
    assert!(t.id.starts_with("custom-") && t.id.len() == "custom-".len() + 8);
    assert_eq!(t.light.id, format!("{}-light", t.id));
    assert_eq!(t.dark.id, format!("{}-dark", t.id));
    assert!(!t.light.dark && t.dark.dark);
    assert_eq!(t.light.name, "My theme Light");
    assert_eq!(t.dark.background, theme::named("midnight").background);
    assert_eq!(t.light.background, theme::named("midnight-light").background);
    assert_eq!(t.base.as_deref(), Some("midnight"));
    // A variant's id names its family too.
    assert_eq!(c.create("x", "solar-dark").dark.background, theme::named("solar-dark").background);
    // Unknown family: Paper.
    assert_eq!(c.create("y", "nope").light.background, theme::named("paper").background);
}

#[test]
fn names_are_unique() {
    let _serial = serial();
    let mut c = CustomThemes::default();
    assert_eq!(c.create("My theme", "paper").name, "My theme");
    assert_eq!(c.create("My theme", "paper").name, "My theme 2");
    assert_eq!(c.create("Paper", "paper").name, "Paper 2", "unlike the built-in families");
    let d = c.duplicate("My theme").unwrap();
    assert_eq!(d.name, "My theme 3");
    let r = c.rename(&d.id, "Mine").unwrap();
    assert_eq!((r.name.as_str(), r.dark.name.as_str()), ("Mine", "Mine Dark"));
    assert_eq!(c.rename(&d.id, "My theme").unwrap().name, "My theme 3", "its old name is free again");
    assert_eq!(c.rename(&d.id, "  ").unwrap().name, "My theme 3", "empty names are ignored");
    assert_eq!(c.rename(&d.id, "My theme 3").unwrap().name, "My theme 3", "its own name isn't taken");
}

#[test]
fn edit_colors_validate_and_reset() {
    let _serial = serial();
    let mut c = CustomThemes::default();
    let t = c.create("T", "classic");
    let e = c.set_colors(&t.id, true, &colors(&[("background", "#123"), ("upBody", "abcdef"), ("ma3", "#010203"), ("series15", "#0A0B0C")])).unwrap();
    assert_eq!(e.dark.background, "#112233");
    assert_eq!(e.dark.up_body, "#ABCDEF");
    assert_eq!(e.dark.moving_averages[2], "#010203");
    assert_eq!(e.dark.series[14], "#0A0B0C");
    assert_eq!(e.light.background, theme::named("classic").background, "the other variant is untouched");
    // Every key the editor lists is settable, case-insensitively.
    for (k, _, _) in COLOR_KEYS {
        let e = c.set_colors(&t.id, false, &colors(&[(&k.to_uppercase(), "#FEDCBA")])).unwrap();
        assert_eq!(e.light.colors()[k], "#FEDCBA", "{k}");
    }
    assert!(c.set_colors(&t.id, false, &colors(&[("background", "red")])).is_err());
    assert!(c.set_colors(&t.id, false, &colors(&[("nope", "#000000")])).is_err());
    assert!(c.set_colors(&t.id, false, &colors(&[("ma9", "#000000")])).is_err());
    assert!(c.set_colors("custom-missing", false, &colors(&[("background", "#000000")])).is_err());
    assert!(c.set_monospaced(&t.id, true, true).unwrap().dark.monospaced);
    let r = c.reset(&t.id).unwrap();
    assert_eq!(r.dark.background, theme::named("classic-dark").background);
    assert_eq!(r.dark.id, format!("{}-dark", t.id));
    assert_eq!(r.name, "T");
    assert!(c.delete(&t.id));
    assert!(!c.delete(&t.id));
    assert!(c.theme(&t.id).is_none());
}

#[test]
fn export_import_round_trip() {
    let _serial = serial();
    let mut c = CustomThemes::default();
    let t = c.create("Night shift", "terminal");
    c.set_colors(&t.id, true, &colors(&[("background", "#010101"), ("ma1", "#020202")])).unwrap();
    c.set_monospaced(&t.id, false, true);
    let text = c.export(&t.id).unwrap();
    let o: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(o["chartizerTheme"], 1);
    assert_eq!(o["name"], "Night shift");
    assert_eq!(o["monospaced"], true);
    assert_eq!(o["light"].as_object().unwrap().len(), COLOR_KEYS.len() + 8 + 15);

    let mut other = CustomThemes::default();
    let i = other.import(&text).unwrap();
    assert_eq!(i.name, "Night shift");
    assert_ne!(i.id, "");
    assert_eq!(i.dark.background, "#010101");
    assert_eq!(i.dark.moving_averages[0], "#020202");
    assert_eq!(i.light.colors(), c.theme(&t.id).unwrap().light.colors());
    assert!(i.light.monospaced && i.dark.monospaced);
    // Importing again here keeps both, under unique names.
    assert_eq!(other.import(&text).unwrap().name, "Night shift 2");
    // Missing colors come from Paper.
    let partial = other.import(r##"{"name":"Bare","light":{"background":"#FFFFFF"},"dark":{}}"##).unwrap();
    assert_eq!(partial.dark.up_body, theme::named("paper-dark").up_body);
    for bad in ["", "[]", "{}", r#"{"light":{}}"#, r#"{"light":{"background":1},"dark":{}}"#] {
        assert!(other.import(bad).is_err(), "{bad}");
    }
}

/// themes.json as the Swift app writes it ([CustomTheme] with JSONEncoder): reads, and writes back the same keys.
#[test]
fn themes_file_matches_swift_shape() {
    let _serial = serial();
    let g = golden_themes();
    let mut light = g.iter().find(|t| t["id"] == "synthwave-light").unwrap().clone();
    let mut dark = g.iter().find(|t| t["id"] == "synthwave").unwrap().clone();
    // Swift's ChartTheme has no `extended` (themes.json's built-ins do; the core keeps it beside the theme).
    light.as_object_mut().unwrap().remove("extended");
    dark.as_object_mut().unwrap().remove("extended");
    light["id"] = json!("custom-1a2b3c4d-light");
    light["name"] = json!("Neon Light");
    light["background"] = json!("#FAFAFA");
    dark["id"] = json!("custom-1a2b3c4d-dark");
    dark["name"] = json!("Neon Dark");
    dark["monospaced"] = json!(true);
    let swift = json!([{"dark": dark, "id": "custom-1a2b3c4d", "light": light, "name": "Neon"}]);
    let text = serde_json::to_string_pretty(&swift).unwrap();

    let c = CustomThemes::parse(&text);
    assert_eq!(c.themes.len(), 1);
    let t = &c.themes[0];
    assert_eq!((t.id.as_str(), t.name.as_str()), ("custom-1a2b3c4d", "Neon"));
    assert_eq!(t.light.background, "#FAFAFA");
    assert!(t.dark.monospaced);
    assert_eq!(c.theme("neon").map(|t| t.id.as_str()), Some("custom-1a2b3c4d"));
    assert_eq!(c.theme("custom-1a2b3c4d-dark").map(|t| t.id.as_str()), Some("custom-1a2b3c4d"));

    // Written back: the same keys and values as Swift's (so the Mac app decodes it), nothing extra.
    let back: Value = serde_json::from_str(&c.to_json()).unwrap();
    assert_eq!(back, swift);
    // A theme made here has the same shape (plus "base", which Swift ignores).
    let mut c2 = c.clone();
    c2.create("New", "ocean");
    let back: Value = serde_json::from_str(&c2.to_json()).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&back[1]["light"]), keys(&swift[0]["light"]));
    assert_eq!(keys(&back[1]), ["base", "dark", "id", "light", "name"]);
    // Bad files or entries are skipped.
    assert!(CustomThemes::parse("not json").themes.is_empty());
    assert_eq!(CustomThemes::parse(&format!("[{{\"id\":\"custom-x\"}},{}]", &text[1..text.len() - 1])).themes.len(), 1);
}

/// The settings (prefs.json / settings.json keys "lightTheme" / "darkTheme") pick custom variants and survive a round
/// trip; a deleted theme falls back to Paper. The only test here that touches the shared registry.
#[test]
fn settings_round_trip_with_custom_theme() {
    let _serial = serial();
    let mut c = CustomThemes::default();
    let t = c.create("Desk", "ocean");
    c.set_colors(&t.id, true, &colors(&[("background", "#0B0C0D")])).unwrap();
    theme::set_custom(CustomThemes::parse(&c.to_json()));

    let mut s = Session::new(false);
    let ch = s.command(&json!({"cmd":"choices"}));
    let fam = ch["families"].as_array().unwrap().iter().find(|f| f["id"] == t.id.as_str()).unwrap();
    assert_eq!(fam["custom"], true);
    assert_eq!(fam["dark"], t.dark.id.as_str());
    let page = chartizer_core::settings_ui::page("appearance", "mac", &json!({}));
    assert!(page["rows"][1]["choices"].as_array().unwrap().contains(&json!([t.light.id, t.light.name])));
    assert_eq!(theme::family_ids(&t.dark.id), Some((t.light.id.clone(), t.dark.id.clone())));

    s.command(&json!({"cmd":"applyPrefs","prefs":{"appearance":"dark","lightTheme": t.light.id, "darkTheme": t.dark.id}}));
    assert_eq!(s.chart.theme.background, "#0B0C0D");
    let saved = s.prefs.merge_into(r#"{"someMacKey": 1}"#);
    let v: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(v["darkTheme"], t.dark.id.as_str());
    assert_eq!(v["lightTheme"], t.light.id.as_str());
    assert_eq!(v["someMacKey"], 1);

    let mut s2 = Session::new(false);
    s2.command(&json!({"cmd":"applyPrefs","prefs": v}));
    assert_eq!(s2.prefs.dark_theme, t.dark.id);
    assert_eq!(s2.chart.theme.id, t.dark.id);

    // Deleted: the setting goes back to Paper's variants.
    theme::edit_custom(|c| c.delete(&t.id));
    s2.command(&json!({"cmd":"applyPrefs","prefs":{}}));
    assert_eq!(s2.prefs.dark_theme, "paper-dark");
    assert_eq!(s2.prefs.light_theme, "paper");
    assert_eq!(s2.chart.theme.id, "paper-dark");
}
