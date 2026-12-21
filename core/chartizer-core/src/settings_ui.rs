//! The Settings window's sections and the rows of its General, Appearance and Chart pages, as every app shows them:
//! the Mac's labels, order and help text. Each shell draws the rows its own way (a grouped form on Apple, libadwaita
//! rows on Linux, WinUI controls on Windows, Material list items on Android) and binds each to its prefs key.
//!
//! A section: {id, title}. A page: {title, rows, footer}. A row: {key, kind, label, help}, where kind is
//! "toggle", "choice" (with choices [[id, label]]), "theme" (a theme picker, dark or light, from the shell's theme
//! list), "stepper" (min, max, unit) or "timeZone" (the zone picker), plus enabled: false when another setting rules
//! it out. `reset_confirm` is the question Reset to Defaults asks first.

use serde_json::{json, Value};

/// The sections, in the Mac's order. The phones have no AI control (no MCP server there).
pub fn sections(platform: &str) -> Value {
    let mut v = vec![
        json!({"id": "general", "title": "General"}),
        json!({"id": "appearance", "title": "Appearance"}),
        json!({"id": "chart", "title": "Chart"}),
        json!({"id": "data", "title": "Data Sources"}),
        json!({"id": "sync", "title": "Sync"}),
    ];
    if !matches!(platform, "ios" | "android") {
        v.push(json!({"id": "ai", "title": "AI Control"}));
    }
    Value::Array(v)
}

/// The appearance modes and their labels (also the chart style's theme picker, `choices`).
pub fn appearance_choices() -> Value {
    json!([["system", "Match System"], ["light", "Always Light"], ["dark", "Always Dark"]])
}

/// Where this platform keeps the settings: the General page's footer.
fn saved_where(platform: &str) -> &'static str {
    match platform {
        "mac" => "Settings are saved on this Mac in Application Support/Chartizer.",
        "linux" => "Settings are saved on this computer, in the Chartizer folder of your configuration folder.",
        "windows" => "Settings are saved on this computer, in the Chartizer folder of your AppData\\Roaming folder.",
        _ => "Settings, watchlists and layouts are saved on this device.",
    }
}

/// The page for a section (general, appearance or chart; the others are each shell's own screens).
/// `prefs` holds the current values the rows' enabled state depends on ("appearance").
pub fn page(section: &str, platform: &str, prefs: &Value) -> Value {
    let appearance = prefs["appearance"].as_str().unwrap_or("system");
    match section {
        "general" => json!({
            "title": "General",
            "rows": [
                {"key": "flashTicks", "kind": "toggle", "label": "Flash Price Changes",
                 "help": "Briefly flash prices green or red when they tick up or down"},
                {"key": "watchlist.futuresNames", "kind": "toggle", "label": "Show Futures Names in the Watchlist",
                 "help": "A line under futures symbols with what the contract is, e.g. Corn · Dec 2026"},
            ],
            "footer": saved_where(platform),
        }),
        "appearance" => json!({
            "title": "Appearance",
            "rows": [
                {"key": "appearance", "kind": "choice", "label": "Appearance", "choices": appearance_choices()},
                {"key": "lightTheme", "kind": "theme", "dark": false, "label": "Light Theme", "enabled": appearance != "dark"},
                {"key": "darkTheme", "kind": "theme", "dark": true, "label": "Dark Theme", "enabled": appearance != "light"},
            ],
            "footer": "Each light theme has a matching dark one. Match System follows the system's appearance.",
        }),
        "chart" => json!({
            "title": "Chart",
            "rows": [
                {"key": "chart.timeZone", "kind": "timeZone", "label": "Time Zone",
                 "help": "The zone the chart's times are in: the exchange's, UTC, this device's or any other"},
                {"key": "chart.showLocalTime", "kind": "toggle", "label": "Also Show My Time Zone",
                 "help": "A second row on the time axis and crosshair with the same times in this device's zone (intraday)"},
                {"key": "chart.rightMargin", "kind": "stepper", "label": "Right Margin", "min": 0, "max": 50, "unit": "bars",
                 "help": "Empty space between the last candle and the price axis when a chart opens or goes back to the latest bar"},
                {"key": "chart.events", "kind": "toggle", "label": "Earnings and Dividend Bubbles",
                 "help": "The E and D bubbles along the bottom of the chart; also in the indicator picker"},
                {"key": "chart.extPriceLine", "kind": "toggle", "label": "Extended-Hours Price Line",
                 "help": "On daily and longer charts, the pre-market, after-hours or overnight price as a dotted line with its own tag"},
            ],
            "footer": Value::Null,
        }),
        _ => Value::Null,
    }
}

/// "Right Margin: 6 bars", a stepper row's label with its value.
pub fn stepper_label(row: &Value, value: i64) -> String {
    format!("{}: {} {}", row["label"].as_str().unwrap_or(""), value, row["unit"].as_str().unwrap_or("")).trim_end().to_string()
}

/// The question Reset to Defaults asks first.
pub fn reset_confirm() -> Value {
    json!({
        "title": "Reset all settings to defaults?",
        "message": "Chart options, indicators, moving averages, timeframe and app preferences go back to their defaults. Watchlists, drawings and saved layouts are kept.",
        "button": "Reset",
    })
}

/// Everything Settings shows from the core in one answer: {sections, pages: {general, appearance, chart}, reset}.
pub fn all(platform: &str, prefs: &Value) -> Value {
    json!({
        "sections": sections(platform),
        "pages": {
            "general": page("general", platform, prefs),
            "appearance": page("appearance", platform, prefs),
            "chart": page("chart", platform, prefs),
        },
        "reset": reset_confirm(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages() {
        assert_eq!(sections("android").as_array().unwrap().len(), 5);
        assert_eq!(sections("linux")[5]["title"], "AI Control");
        let a = page("appearance", "mac", &json!({"appearance": "dark"}));
        assert_eq!(a["rows"][0]["choices"][0][1], "Match System");
        assert_eq!(a["rows"][1]["enabled"], false);
        assert_eq!(a["rows"][2]["enabled"], true);
        let c = page("chart", "linux", &json!({}));
        assert_eq!(stepper_label(&c["rows"][2], 6), "Right Margin: 6 bars");
        assert!(page("general", "windows", &json!({}))["footer"].as_str().unwrap().contains("AppData"));
        assert!(page("data", "mac", &json!({})).is_null());
    }
}
