//! The Settings window's sections and the rows of its General, Appearance and Chart pages, as every app shows them:
//! the Mac's labels, order and help text. Each shell draws the rows its own way (a grouped form on Apple, libadwaita
//! rows on Linux, WinUI controls on Windows, Material list items on Android) and binds each to its prefs key.
//!
//! A section: {id, title}, and for those that are nothing but settings {rows, footer}; the others are each app's own
//! screens. A row: {key, kind, label, help, value, text}, where kind is "toggle", "choice" (with choices [[id, label]], `text` the
//! picked one's), "stepper" (min, max; `text` the label with the value) or "timeZone" (the zone picker; `text` the zone's name), plus enabled: false when another setting rules it out.
//! `reset_confirm` is the question Reset to Defaults asks first.

use serde_json::{json, Value};

/// The sections, id and title.
pub const SECTIONS: [(&str, &str); 6] =
    [("general", "General"), ("appearance", "Appearance"), ("chart", "Chart"), ("data", "Data Sources"), ("sync", "Sync"), ("ai", "AI Control")];

/// Every section in the Mac's order, its rows with what they are set to (`prefs`: prefs.json's text; `zone`: the chart's time
/// zone by name). The phones have no AI control (no MCP server there).
fn sections(platform: &str, prefs: &str, zone: &str) -> Vec<Value> {
    let phone = matches!(platform, "ios" | "android");
    SECTIONS
        .into_iter()
        .filter(|(id, _)| *id != "ai" || !phone)
        .map(|(id, title)| {
            let mut v = page(id, platform);
            v["id"] = json!(id);
            v["title"] = json!(title);
            let keys: Vec<String> = v["rows"].as_array().into_iter().flatten().filter_map(|r| r["key"].as_str().map(String::from)).chain(["appearance".to_string()]).collect();
            let set = crate::prefs::values(prefs, &keys.iter().map(String::as_str).collect::<Vec<_>>());
            for r in v["rows"].as_array_mut().into_iter().flatten() {
                fill(r, &set, zone);
            }
            v
        })
        .collect()
}

/// A row with its value.
fn fill(r: &mut Value, set: &Value, zone: &str) {
    let key = r["key"].as_str().unwrap_or("").to_string();
    let value = set[&key].clone();
    match r["kind"].as_str().unwrap_or("") {
        "choice" => r["text"] = r["choices"].as_array().into_iter().flatten().find(|c| c[0] == value).map(|c| c[1].clone()).unwrap_or_default(),
        "stepper" => r["text"] = json!(stepper_label(r, value.as_i64().unwrap_or(0))),
        "timeZone" => r["text"] = json!(zone),
        _ => {}
    }
    // The appearance rules out one theme or the other.
    r["enabled"] = json!(!matches!((key.as_str(), set["appearance"].as_str()), ("lightTheme", Some("dark")) | ("darkTheme", Some("light"))));
    r["value"] = value;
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

/// The rows and the footer of a section that is nothing but settings.
fn page(section: &str, platform: &str) -> Value {
    match section {
        "general" => json!({
            "rows": [
                {"key": "flashTicks", "kind": "toggle", "label": "Flash Price Changes",
                 "help": "Briefly flash prices green or red when they tick up or down"},
                {"key": "watchlist.futuresNames", "kind": "toggle", "label": "Show Futures Names in the Watchlist",
                 "help": "A line under futures symbols with what the contract is, e.g. Corn · Dec 2026"},
            ],
            "footer": saved_where(platform),
        }),
        "appearance" => json!({
            "rows": [
                {"key": "appearance", "kind": "choice", "label": "Appearance", "choices": appearance_choices()},
                {"key": "lightTheme", "kind": "choice", "choices": theme_choices(false), "label": "Light Theme"},
                {"key": "darkTheme", "kind": "choice", "choices": theme_choices(true), "label": "Dark Theme"},
            ],
            "footer": "Each light theme has a matching dark one. Match System follows the system's appearance.",
        }),
        "chart" => json!({
            "rows": [
                {"key": "chart.timeZone", "kind": "timeZone", "label": "Time Zone",
                 "help": "The zone the chart's times are in: the exchange's, UTC, this device's or any other"},
                {"key": "chart.showLocalTime", "kind": "toggle", "label": crate::timezones::also_mine(),
                 "help": "A second row on the time axis and crosshair with the same times in this device's zone (intraday)"},
                {"key": "clock", "kind": "choice", "label": "Time Format", "choices": [["24", "24-Hour"], ["12", "AM/PM"]],
                 "help": "How times read on the chart and everywhere else: 14:30 or 2:30 PM"},
                {"key": "chart.rightMargin", "kind": "stepper", "label": "Right Margin", "min": 0, "max": 50, "unit": "bars",
                 "help": "Empty space between the last candle and the price axis when a chart opens or goes back to the latest bar. Scrolling the chart sets it too"},
                {"key": "chart.events", "kind": "toggle", "label": "Earnings and Dividend Bubbles",
                 "help": "The E and D bubbles along the bottom of the chart; also in the indicator picker"},
                {"key": "chart.extPriceLine", "kind": "toggle", "label": "Extended-Hours Price Line",
                 "help": "On daily and longer charts, the pre-market, after-hours or overnight price as a dotted line with its own tag"},
            ],
        }),
        "ai" => {
            let (place, local) = match platform {
                "mac" => ("on this Mac", "Local only: a socket in Application Support/Chartizer that only your user can open."),
                "windows" => ("on this computer", "Local only: a named pipe that only your user can open."),
                _ => ("on this computer", "Local only: a socket in your runtime folder that only your user can open."),
            };
            json!({
                "rows": [{"key": "aiControl", "kind": "toggle", "label": "Allow AI Control (MCP)"}],
                "footer": format!("Lets an AI agent {place} (Claude Code, Claude Desktop…) use every Chartizer feature through the chartizer-mcp tool. {local}"),
            })
        }
        _ => json!({}),
    }
}

/// "Right Margin: 6 bars", a stepper row's label with its value.
fn stepper_label(row: &Value, value: i64) -> String {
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
        "brokers": "Brokers",
        "footer": format!("Connected brokers serve quotes, charts and option chains for stocks, ETFs and indices, first to last; Yahoo fills in whatever they don't have. Read-only: Chartizer never places orders. Keys and sign-ins stay in {store}.{}",
            if phone { " Interactive Brokers and moomoo are desktop only: their gateway programs run on a computer." } else { "" }),
        "helpFooter": format!("Market data only: Chartizer never places orders. Keys stay in {store}."),
        "untested": "Not yet tested with a live account.", "reportIssues": "Report Issues on GitHub",
        "up": "Use before the one above", "down": "Use after the one below",
        "finish": "Finish", "test": "Test Connection", "working": "Working…", "testing": "Testing…",
        "saveFailed": format!("Couldn't save to {store}"),
        "freeTitle": "Free Sources",
        "free": "Stocks: your connected brokers first (above), then Yahoo, which is free and usually within a few seconds of live. Crypto streams live from the first exchange that lists the pair: Coinbase, Kraken, Binance (public data), then OKX; USD markets before USDT. An exchange prefix such as KRAKEN:BTCUSD picks one. Earnings dates come from Nasdaq and SEC filings. Economic series come from FRED, DVOL from Deribit.",
        "fred": "FRED", "fredSaved": format!("A key is saved in {store}."), "fredNone": "No key saved.",
        "fredGet": "Get a Free Key from FRED",
        "cache": "Cache", "cached": "Cached Data", "clearCache": "Clear Cache",
        "clearCacheTip": "Removes downloaded financials, chart events, SEC filings, logos and market lists; they load again when needed",
        "cacheFooter": "Financials, chart events, SEC filings, logos and market lists are kept to load faster. The cache is capped in size; the least recently used go first.",
        "asideRemove": "Remove…", "asideTip": "Deletes the damaged copies of your files that Chartizer kept aside",
        "noPage": "The sign-in page couldn't be opened.",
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
        "folder": if phone { "Folder or File" } else { "Folder" }, "choose": "Choose…",
        "pickTitle": "Folder to Sync With", "chooseFolder": "Choose Folder…", "otherFolder": "Other Folder…",
        "chooseFile": "Choose Sync File…", "newFile": "New Sync File…",
        "envFolder": "Set by CHARTIZER_SYNC_DIR", "status": "Status", "now": "Sync Now",
        "fileTitle": "Export and Import", "file": "Settings File",
        "fileFooter": format!("{}{} in one file. Importing merges it in item by item; nothing here is dropped.", synced[..1].to_uppercase(), &synced[1..]),
        "export": "Export Settings…", "import": "Import…", "exportTitle": "Export Settings", "importTitle": "Import Settings",
        "fileName": "Chartizer settings", "exported": "Exported", "exportFailed": "Export failed", "importFailed": "Import failed",
    })
}

/// The Sync page's status line. `state` is the engine's ("off", "needsFolder", "error", "syncing", "idle"); `last`: the
/// time of day of the last pass.
pub fn sync_status(state: &str, last: Option<&str>, changes: &[String], error: Option<&str>) -> String {
    match (state, last, changes) {
        ("off", ..) => "Off".into(),
        ("needsFolder", ..) => "Choose what to sync with.".into(),
        ("error", ..) => format!("Sync error: {}", error.filter(|e| !e.is_empty()).unwrap_or("unknown")),
        ("syncing", None, _) => "Syncing…".into(),
        (_, None, _) => "Not synced yet".into(),
        (_, Some(t), []) => format!("Synced {t}"),
        (_, Some(t), l) => format!("Synced {t} · last: {}", l.join(", ")),
    }
}

/// What the Sync page's Choose menu offers: `places`, the cloud services' folders on this computer (sync.rs `cloud_places`),
/// then any other; on a phone a folder, the one file, or a new one. Ids: "place:<path>" (used as it is), "pick:<path>" (the
/// folder window opens there), "folder", "file", "newFile".
pub fn sync_choices(platform: &str, places: &[crate::sync::CloudPlace]) -> Value {
    let words = sync_words(platform);
    let item = |id: &str, word: &str| json!({"id": id, "label": words[word]});
    if matches!(platform, "ios" | "android") {
        return json!([item("folder", "chooseFolder"), item("file", "chooseFile"), item("newFile", "newFile")]);
    }
    let mut out: Vec<Value> = places
        .iter()
        .map(|p| json!({"id": format!("{}:{}", if p.pick { "pick" } else { "place" }, p.path.display()), "label": if p.pick { format!("{}…", p.title) } else { p.title.clone() }}))
        .collect();
    if !out.is_empty() {
        out.push(json!({"separator": true}));
    }
    out.push(item("folder", "otherFolder"));
    json!(out)
}

const NO_FOLDER: &str = "None chosen";

/// The sync's place as the page names it: iCloud's own folder by its name, the person's own as "~", what a phone's system
/// gave by its name ("content://…/tree/primary%3ADocuments%2FChartizer", decoded, is a folder; without "tree" the one file).
pub fn folder_text(folder: Option<&str>, home: &str) -> String {
    let Some(f) = folder else { return NO_FOLDER.into() };
    if f.starts_with("content://") {
        let Some((_, id)) = f.split_once("/tree/") else { return crate::sync::BUNDLE.into() };
        return id.split_once(':').map_or(id, |x| x.1).into();
    }
    if f.starts_with("bookmark:") {
        return "Chosen".into();
    }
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

/// The question Reset to Defaults asks first.
pub fn reset_confirm(platform: &str) -> Value {
    let off = if matches!(platform, "ios" | "android") { "Sync and the brokers are" } else { "Sync, the brokers and AI control are" };
    json!({
        "title": "Reset all settings to defaults?",
        "message": format!("Chart options, indicators, moving averages, timeframe, theme and app preferences go back to their defaults. {off} switched off; the sign-ins and the sync folder stay. Watchlists, drawings and saved layouts are kept."),
        "button": "Reset",
    })
}

/// Settings: {"sections","section": the one shown last,"reset"}.
pub fn all(platform: &str, prefs: &str, zone: &str) -> Value {
    let last = crate::prefs::value(prefs, "settings.section");
    json!({"sections": sections(platform, prefs, zone), "section": last, "reset": reset_confirm(platform)})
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
        assert_eq!(t(Some("content://com.android.externalstorage.documents/tree/primary:Documents/Chartizer")), "Documents/Chartizer");
        assert_eq!(t(Some("content://com.android.providers.downloads.documents/document/12")), crate::sync::BUNDLE);
    }

    #[test]
    fn what_to_sync_with() {
        let ids = |platform: &str, places: &[crate::sync::CloudPlace]| sync_choices(platform, places).as_array().unwrap().iter().filter_map(|i| i["id"].as_str().map(String::from)).collect::<Vec<_>>();
        let at = |title: &str, path: &str, pick| crate::sync::CloudPlace { title: title.into(), path: path.into(), pick };
        assert_eq!(ids("linux", &[at("Dropbox", "/d/Chartizer", false), at("Google Drive", "/g", true)]), ["place:/d/Chartizer", "pick:/g", "folder"]);
        assert_eq!((ids("mac", &[]), ids("ios", &[])), (vec!["folder".to_string()], ["folder", "file", "newFile"].map(String::from).to_vec()));
    }

    #[test]
    fn data_sync_and_ai_words() {
        assert!(data_words("mac")["footer"].as_str().unwrap().ends_with("this device's Keychain."));
        assert!(data_words("android")["footer"].as_str().unwrap().contains("desktop only"));
        assert!(sync_words("linux")["fileFooter"].as_str().unwrap().starts_with("Watchlists, layouts"));
        let c = ["watchlists.json ← folder".to_string()];
        assert_eq!(sync_status("idle", Some("14:05"), &c, None), "Synced 14:05 · last: watchlists.json ← folder");
        assert_eq!(sync_status("idle", None, &[], None), "Not synced yet");
        assert_eq!(sync_status("error", Some("14:05"), &c, Some("full")), "Sync error: full");
        assert_eq!(import_status(&[]), "Nothing new to import");
    }

    #[test]
    fn pages() {
        let of = |platform: &str, prefs: &str| all(platform, prefs, "New York")["sections"].as_array().unwrap().clone();
        assert_eq!((of("android", "{}").len(), of("linux", "{}")[5]["title"].clone()), (5, json!("AI Control")));
        assert!(of("windows", "{}")[5]["footer"].as_str().unwrap().contains("pipe"));
        assert_eq!(of("mac", r#"{"aiControl": true}"#)[5]["rows"][0]["value"], true);
        let a = &of("mac", r#"{"appearance": "dark"}"#)[1]["rows"];
        assert_eq!((a[0]["value"].clone(), a[0]["text"].clone()), (json!("dark"), json!("Always Dark")));
        assert_eq!((a[1]["enabled"].clone(), a[2]["enabled"].clone()), (json!(false), json!(true)));
        let c = &of("linux", r#"{"chart.rightMargin": 6}"#)[2]["rows"];
        assert_eq!((c[0]["text"].clone(), c[2]["text"].clone(), c[3]["value"].clone()), (json!("New York"), json!("24-Hour"), json!(6)));
        assert_eq!((c[3]["text"].clone(), stepper_label(&c[3], 1)), (json!("Right Margin: 6 bars"), "Right Margin: 1 bar".to_string()));
        let w = of("windows", "{}");
        assert!(w[0]["footer"].as_str().unwrap().contains("AppData") && w[3]["rows"].is_null());
    }
}
