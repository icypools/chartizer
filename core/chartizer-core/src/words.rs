//! The words the apps' own controls show (labels, tooltips, prompts, empty states), once for every app: the Mac's are
//! the reference. Longer screens have a module of their own that gives rows with their words (settings_ui.rs,
//! study_ui.rs, fin_view.rs, options_view.rs, …); this table holds the rest. Labels, menus and headers are in Title
//! Case; tooltips, prompts and sentences in sentence case.
//!
//! `{cmd}` in a text is the platform's command key with its joiner ("⌘", "Ctrl+"), `{shift}` its shift key.

use serde_json::{Map, Value};

const TABLE: &[(&str, &str)] = &[
    // Indicator settings
    ("color", "Color"),
    ("width", "Width"),
    ("dashed", "Dashed"),
    ("shown", "Shown"),
    ("removeIndicator", "Remove Indicator"),
    ("noIndicators", "No indicators on the chart. Add them from the Indicators menu; their inputs, colors and sources are set here."),
    ("indicators", "Indicators"),
    ("movingAverages", "Moving Averages"),
    ("chartSettings", "Chart Settings"),
    ("theme", "Theme"),
    ("done", "Done"),
    ("notADate", "Not a date: try 1/15/2024, 2024-01-15 or Jan 15 2024"),
];

/// The text for `key`, for the shells written in Rust; an unknown key shows itself (and fails the test below).
pub fn w(key: &str) -> &'static str {
    TABLE.iter().find(|(k, _)| *k == key).map(|(_, t)| *t).unwrap_or_else(|| {
        debug_assert!(false, "no words for {key}");
        ""
    })
}

/// Every text with the platform's keys in place, for the shells that ask once and keep them.
pub fn all(platform: &str) -> Value {
    Value::Object(TABLE.iter().map(|(k, t)| (k.to_string(), Value::String(keyed(t, platform)))).collect::<Map<_, _>>())
}

/// `{cmd}` and `{shift}` as `platform` writes them.
pub fn keyed(t: &str, platform: &str) -> String {
    let apple = matches!(platform, "mac" | "ios");
    t.replace("{cmd}", if apple { "⌘" } else { "Ctrl+" }).replace("{shift}", if apple { "⇧" } else { "Shift+" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_texts_plain() {
        let mut seen = std::collections::HashSet::new();
        for (k, t) in TABLE {
            assert!(seen.insert(k), "{k} twice");
            assert!(!t.is_empty() && !t.contains('—') && t.trim() == *t, "{k}: {t}");
        }
        assert_eq!(all("mac")["color"], "Color");
        assert_eq!(keyed("Reload ({cmd}R)", "linux"), "Reload (Ctrl+R)");
        assert_eq!(keyed("Redo ({shift}{cmd}Z)", "mac"), "Redo (⇧⌘Z)");
    }
}
