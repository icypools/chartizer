//! The Settings window's sections and the rows of its General, Appearance and Chart pages, as every app shows them:
//! the Mac's labels, order and help text. Each shell draws the rows its own way (a grouped form on Apple, libadwaita
//! rows on Linux, WinUI controls on Windows, Material list items on Android) and binds each to its prefs key.
//!
//! A section: {id, title}. A page: {title, rows, footer}. A row: {key, kind, label, help}, where kind is
//! "toggle", "choice" (with choices [[id, label]]; "refills": true when it decides other rows' enabled), "stepper"
//! (min, max, unit) or "timeZone" (the zone picker), plus enabled: false when another setting rules it out. `reset_confirm` is the question Reset to Defaults asks first.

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

/// The light or the dark themes, built-in and the person's own.
fn theme_choices(dark: bool) -> Vec<[String; 2]> {
    crate::theme::all_themes().into_iter().filter(|t| t.dark == dark).map(|t| [t.id, t.name]).collect()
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
                {"key": "appearance", "kind": "choice", "label": "Appearance", "choices": appearance_choices(), "refills": true},
                {"key": "lightTheme", "kind": "choice", "choices": theme_choices(false), "label": "Light Theme", "enabled": appearance != "dark"},
                {"key": "darkTheme", "kind": "choice", "choices": theme_choices(true), "label": "Dark Theme", "enabled": appearance != "light"},
            ],
            "footer": "Each light theme has a matching dark one. Match System follows the system's appearance.",
        }),
        "chart" => json!({
            "title": "Chart",
            "rows": [
                {"key": "chart.timeZone", "kind": "timeZone", "label": "Time Zone",
                 "help": "The zone the chart's times are in: the exchange's, UTC, this device's or any other"},
                {"key": "chart.showLocalTime", "kind": "toggle", "label": crate::timezones::also_mine(),
                 "help": "A second row on the time axis and crosshair with the same times in this device's zone (intraday)"},
                {"key": "chart.rightMargin", "kind": "stepper", "label": "Right Margin", "min": 0, "max": 50, "unit": "bars",
                 "help": "Empty space between the last candle and the price axis when a chart opens or goes back to the latest bar. Scrolling the chart sets it too"},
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
    let unit = row["unit"].as_str().unwrap_or("");
    let unit = if value == 1 { unit.strip_suffix('s').unwrap_or(unit) } else { unit };
    format!("{}: {value} {unit}", row["label"].as_str().unwrap_or("")).trim_end().to_string()
}

/// Where this platform keeps keys and sign-ins.
fn secure_store(platform: &str) -> &'static str {
    match platform {
        "mac" | "ios" => "this device's Keychain",
        "linux" => "this computer's keyring",
        "windows" => "Windows' Credential Manager",
        _ => "this device's encrypted store",
    }
}

/// The Data Sources page's words: the brokers (each broker's own are in `brokerList`), the free sources, the FRED key,
/// the cache and the damaged files kept aside.
pub fn data_words(platform: &str) -> Value {
    let store = secure_store(platform);
    let phone = matches!(platform, "ios" | "android");
    json!({
        "title": "Data Sources",
        "entry": "Brokerage accounts for real-time quotes, charts and option chains (read-only), and the FRED API key",
        "brokers": "Brokers", "resetOrder": "Reset Order",
        "footer": format!("Connected brokers serve quotes, charts and option chains for stocks, ETFs and indices, first to last; Yahoo fills in whatever they don't have. Read-only: Chartizer never places orders. Keys and sign-ins stay in {store}.{}",
            if phone { " Interactive Brokers and moomoo are desktop only: their gateway programs run on a computer." } else { "" }),
        "helpFooter": format!("Market data only: Chartizer never places orders. Keys stay in {store}."),
        "untested": "Not yet tested with a live account.", "reportIssues": "Report Issues on GitHub",
        "up": "Use before the one above", "down": "Use after the one below",
        "finish": "Finish", "test": "Test Connection", "working": "Working…", "testing": "Testing…", "close": "Close", "done": "Done",
        "saveFailed": format!("Couldn't save to {store}"),
        "freeTitle": "Free Sources",
        "free": "Stocks: your connected brokers first (above), then Yahoo, which is free and usually within a few seconds of live. Crypto streams live from the first exchange that lists the pair: Coinbase, Kraken, Binance (public data), then OKX; USD markets before USDT. An exchange prefix such as KRAKEN:BTCUSD picks one. Earnings dates come from Nasdaq and SEC filings. Economic series come from FRED, DVOL from Deribit.",
        "fred": "FRED", "fredSaved": format!("A key is saved in {store}."), "fredNone": "No key saved.",
        "fredGet": "Get a Free Key from FRED", "save": "Save", "remove": "Remove",
        "cache": "Cache", "cached": "Cached Data", "clearCache": "Clear Cache",
        "clearCacheTip": "Removes downloaded financials, chart events, SEC filings, logos and market lists; they load again when needed",
        "cacheFooter": "Financials, chart events, SEC filings, logos and market lists are kept to load faster. The cache is capped in size; the least recently used go first.",
        "asideRemove": "Remove…", "asideTip": "Deletes the damaged copies of your files that Chartizer kept aside",
        "cancel": "Cancel", "noPage": "The sign-in page couldn't be opened.",
    })
}

/// The Sync page's words. A computer syncs through a folder of any service, a phone through a folder or the one file
/// in it (`sync::BUNDLE`).
pub fn sync_words(platform: &str) -> Value {
    let phone = matches!(platform, "ios" | "android");
    let synced = "watchlists, layouts, portfolios, option strategies, themes and settings";
    let stays = "What each screen shows (symbol, timeframe, window sizes) stays on each device.";
    json!({
        "title": "Sync",
        "on": "Sync Between Devices",
        "footer": format!("Keeps {synced} the same on your devices through a folder they share: iCloud Drive, Dropbox, OneDrive, Google Drive or any other. On each device, turn it on and choose the same Chartizer folder. {}{stays}",
            if phone { format!("If your cloud app only lets you pick files, choose “{}” in that folder instead; the first device to sync makes it. ", crate::sync::BUNDLE) } else { String::new() }),
        "folder": if phone { "Folder or File" } else { "Folder" }, "noFolder": NO_FOLDER, "choose": "Choose…",
        "pickTitle": "Folder to Sync With", "chooseFolder": "Choose Folder…", "otherFolder": "Other Folder…",
        "chooseFile": "Choose Sync File…", "newFile": "New Sync File…", "bundle": crate::sync::BUNDLE,
        "envFolder": "Set by CHARTIZER_SYNC_DIR", "status": "Status", "now": "Sync Now",
        "fileTitle": "Export and Import", "file": "Settings File",
        "fileFooter": format!("{}{} in one file. Importing merges it in item by item; nothing here is dropped.", synced[..1].to_uppercase(), &synced[1..]),
        "export": "Export Settings…", "import": "Import…", "exportTitle": "Export Settings", "importTitle": "Import Settings",
        "fileName": "Chartizer settings", "exported": "Exported", "exportFailed": "Export failed", "importFailed": "Import failed",
    })
}

/// The Sync page's status line. `state` is the engine's ("off", "needsFolder", "error", "syncing", "idle"); "{time}" in
/// the answer is for the shell to fill in with `lastSync` as this device writes a time.
pub fn sync_status(state: &str, last_sync: bool, changes: &[String], error: Option<&str>) -> String {
    match state {
        "off" => "Off".into(),
        "needsFolder" => "Choose what to sync with.".into(),
        "error" => format!("Sync error: {}", error.filter(|e| !e.is_empty()).unwrap_or("unknown")),
        _ if !last_sync => if state == "syncing" { "Syncing…" } else { "Not synced yet" }.into(),
        _ if changes.is_empty() => "Synced {time}".into(),
        _ => format!("Synced {{time}} · last: {}", changes.join(", ")),
    }
}

const NO_FOLDER: &str = "None chosen";

/// The sync's place as the page names it: iCloud's own folder by its name, the person's own as "~".
pub fn folder_text(folder: Option<&str>, home: &str) -> String {
    let Some(f) = folder else { return NO_FOLDER.into() };
    if let Some((_, rest)) = f.split_once("com~apple~CloudDocs") {
        return format!("iCloud Drive{rest}");
    }
    match f.strip_prefix(home) {
        Some(rest) if !home.is_empty() && rest.starts_with('/') => format!("~{rest}"),
        _ => f.into(),
    }
}

const NOTHING_NEW: &str = "Nothing new to import";
const IMPORTED: &str = "Imported: ";

/// What an import brought in, as the status line says it.
pub fn import_status(changed: &[String]) -> String {
    if changed.is_empty() { NOTHING_NEW.into() } else { format!("{IMPORTED}{}", changed.join(", ")) }
}

/// The AI Control page's words (the desktops).
pub fn ai_words(platform: &str) -> Value {
    let (place, local) = match platform {
        "mac" => ("on this Mac", "Local only: a socket in Application Support/Chartizer that only your user can open."),
        "windows" => ("on this computer", "Local only: a named pipe that only your user can open."),
        _ => ("on this computer", "Local only: a socket in your runtime folder that only your user can open."),
    };
    json!({
        "title": "AI Control", "on": "Allow AI Control (MCP)",
        "footer": format!("Lets an AI agent {place} (Claude Code, Claude Desktop…) use every Chartizer feature through the chartizer-mcp tool. {local}"),
    })
}

/// The question Reset to Defaults asks first.
pub fn reset_confirm(platform: &str) -> Value {
    let off = if matches!(platform, "ios" | "android") { "Sync and the brokers are" } else { "Sync, the brokers and AI control are" };
    json!({
        "title": "Reset all settings to defaults?",
        "message": format!("Chart options, indicators, moving averages, timeframe, theme and app preferences go back to their defaults. {off} switched off; the sign-ins and the sync folder stay. Watchlists, drawings and saved layouts are kept."),
        "button": "Reset",
    })
}

/// Everything Settings shows from the core in one answer: {sections, pages: {general, appearance, chart}, data, sync,
/// ai (each a map of words), reset}.
pub fn all(platform: &str, prefs: &Value) -> Value {
    json!({
        "sections": sections(platform),
        "pages": {
            "general": page("general", platform, prefs),
            "appearance": page("appearance", platform, prefs),
            "chart": page("chart", platform, prefs),
        },
        "data": data_words(platform),
        "sync": sync_words(platform),
        "ai": ai_words(platform),
        "reset": reset_confirm(platform),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_reads_as_a_person_names_it() {
        let t = |f| folder_text(f, "/Users/a");
        assert_eq!(t(Some("/Users/a/Library/Mobile Documents/com~apple~CloudDocs/Chartizer")), "iCloud Drive/Chartizer");
        assert_eq!((t(Some("/Users/a/Dropbox/C")), t(Some("/Users/ab/C")), t(None)), ("~/Dropbox/C".into(), "/Users/ab/C".into(), NO_FOLDER.into()));
        assert_eq!(folder_text(Some("/data/x"), ""), "/data/x");
    }

    #[test]
    fn data_sync_and_ai_words() {
        assert!(data_words("mac")["footer"].as_str().unwrap().ends_with("this device's Keychain."));
        assert!(data_words("android")["footer"].as_str().unwrap().contains("desktop only"));
        assert!(sync_words("linux")["fileFooter"].as_str().unwrap().starts_with("Watchlists, layouts"));
        let c = ["watchlists.json ← folder".to_string()];
        assert_eq!(sync_status("idle", true, &c, None), "Synced {time} · last: watchlists.json ← folder");
        assert_eq!(sync_status("idle", false, &[], None), "Not synced yet");
        assert_eq!(sync_status("error", true, &c, Some("full")), "Sync error: full");
        assert_eq!(import_status(&[]), "Nothing new to import");
        assert!(ai_words("windows")["footer"].as_str().unwrap().contains("pipe"));
    }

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
        assert_eq!(stepper_label(&c["rows"][2], 1), "Right Margin: 1 bar");
        assert!(page("general", "windows", &json!({}))["footer"].as_str().unwrap().contains("AppData"));
        assert!(page("data", "mac", &json!({})).is_null());
    }
}
