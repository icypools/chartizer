//! The Swift apps' saved files (`cz_swift_call`, `{"fn":"swift.<name>", …}`): the models of watchlists.json,
//! layouts.json, portfolios.json, themes.json and strategies.json, their edits, and the sync folder's merge. Swift reads
//! and writes the bytes (and keeps bookmarks, NSFileCoordinator and the iCloud container); the text comes from here,
//! byte for byte what the Swift app wrote before (chartizer_core::swift_json).

use crate::swift_call::{st, R};
use chartizer_core::layouts as ly;
use chartizer_core::sync;
use chartizer_core::theme;
use chartizer_core::watchlist::{self as wl, Lists};
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    known(f).then(|| run(f, v))
}

const FNS: &[&str] = &[
    "wlLoad", "wlSave", "wlDefaults", "wlApply", "syncMerge", "syncFiles",
    "window", "gridNormalized", "gridMoved", 
    "themesLoad", "themeCreate", "themeDuplicate", "themeRename", "themeSetColor", "themeSetMonospaced", "themeReset", "themeDelete", "themeExport",
    "themeImport", "themePreview", "themePicker", "themeBuiltins", "themeUi",
    "flags", "flagEdit", "tfEdit", "tfView",
    "userFileRead", "userFileRestore", "userFileSave", "userFilesAside", "userFilesAsideRemove",
];

fn known(f: &str) -> bool {
    FNS.contains(&f)
}

fn run(f: &str, v: &Value) -> R {
    use chartizer_core::userfile;
    match f {
        // Every app's own files go through these (userfile.rs): a file that doesn't read is moved aside, never
        // written over, and a notice is kept for `syncWait`; saves are whole (temp file + rename).
        // With "shellRestore": the app reads its sync folder itself (iCloud Drive, Android's picked folder): a damaged
        // synced file answers {"restore": <the folder's file name>}, for the app to read and hand to userFileRestore.
        "userFileRead" => Ok(match userfile::load_for_shell(std::path::Path::new(st(&v["path"])), v["shellRestore"].as_bool().unwrap_or(false)) {
            (userfile::Loaded::Text(t), _) => json!({ "text": t }),
            (_, Some(name)) => json!({ "restore": name }),
            _ => json!({}),
        }),
        // The sync folder's copy (null: none, sync off or unreadable) for a file userFileRead asked about.
        "userFileRestore" => Ok(match userfile::restore(std::path::Path::new(st(&v["path"])), v["text"].as_str()) {
            userfile::Loaded::Text(t) => json!({ "text": t }),
            _ => json!({}),
        }),
        "userFileSave" => Ok(match userfile::save(std::path::Path::new(st(&v["path"])), st(&v["text"])) {
            Ok(()) => json!({}),
            Err(e) => json!({ "error": e.to_string() }),
        }),
        // Damaged files kept aside in the app's folder ("dir"): Settings' line ("1 damaged file kept aside") and its
        // Remove (after the person confirms). Not in AI control: removing them is destructive, like clearing the cache.
        "userFilesAside" | "userFilesAsideRemove" => {
            let dir = std::path::Path::new(st(&v["dir"]));
            let removed = if f == "userFilesAsideRemove" { userfile::remove_set_asides(dir) } else { 0 };
            let files: Vec<String> = userfile::set_asides(dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            Ok(json!({ "count": files.len(), "text": userfile::set_asides_text(files.len()), "files": files, "removed": removed }))
        }
        "wlLoad" => Ok(match wl::parse_swift(st(&v["text"])) {
            Some((lists, selected)) => Lists { lists, selected }.to_json(),
            None => json!({"lists": null}),
        }),
        "wlSave" => Lists::from_json(v).ok_or_else(|| "lists".to_string()).map(|l| json!({"text": wl::file_text(&l.lists, l.selected.as_deref())})),
        "wlDefaults" => Ok(Lists { lists: wl::defaults(wl::swift_uuid(st(&v["id"])).unwrap_or_else(wl::new_id)), selected: None }.to_json()),
        "wlApply" => Lists::from_json(v).ok_or_else(|| "lists".to_string()).map(|mut l| {
            l.apply(&v["op"]);
            l.to_json()
        }),
        "syncFiles" => Ok(json!({"files": sync::FILES.iter().map(|(n, lo)| json!([n, lo])).collect::<Vec<_>>()})),
        // A window's edit or read (window.rs `Window::call`) on the Apple apps' charts, saved setups in `cells`; what the
        // app decodes comes back as text.
        "window" => {
            let mut cells = parsed(&v["cells"])?.as_array().cloned().unwrap_or_default();
            let mut q = v.clone();
            for k in ["grid", "snapshot"] {
                if q[k].is_string() {
                    q[k] = parsed(&q[k])?;
                }
            }
            let mut r = chartizer_core::window::Window::call(&mut cells, &q);
            if r["error"].is_string() {
                return Ok(json!({"refused": r["error"]}));
            }
            if r["grid"].is_object() {
                r["grid"] = json!(r["grid"].to_string());
                r["cells"] = json!(Value::Array(cells).to_string());
            }
            Ok(r)
        }
        "gridNormalized" => Ok(json!({"r": hexes(&ly::normalized(&nums(&v["v"]), v["n"].as_u64().unwrap_or(0) as usize))})),
        "gridMoved" => Ok(json!({"r": hexes(&ly::moved(&nums(&v["v"]), v["k"].as_u64().unwrap_or(0) as usize, crate::swift_call::num(&v["d"])?))})),
        // Each theme with its `extended` color, which ChartTheme reads but doesn't write (BuiltInThemes.extended).
        "themeBuiltins" => Ok(json!({"text": json!({
            "themes": theme::builtin().iter().map(|t| {
                let mut o = serde_json::to_value(t).unwrap_or_default();
                o["extended"] = json!(t.extended);
                o
            }).collect::<Vec<_>>(),
        }).to_string()})),
        "themePicker" => Ok(theme::picker(st(&v["light"]), st(&v["dark"]), st(&v["showing"]), st(&v["appearance"]))),
        // The theme list's and editor's words, and the editor's color groups.
        "themeUi" => Ok(json!({"words": chartizer_core::theme::ui_words(), "groups": chartizer_core::theme::color_keys_json()})),
        // The custom themes: every app's functions (lib.rs `themes_call`).
        f if f.starts_with("theme") => {
            let mut v = v.clone();
            v["fn"] = json!(f);
            Ok(crate::themes_call(&v))
        }
        // The timeframe picker's edits (chartizer_core::timeframes) and symbol flags (chartizer_core::flags):
        // `{"prefs": text of the keys}` → the flags' view; `{"prefs", "op"}` → `{"prefs"}` (the new text), or
        // `{"refused"}` with the sentence for the person (not "error": RustCore.call drops an answer that has one).
        // The picker (timeframes.rs `view`): groups, chips, units, from prefs.json's text and the chart's timeframe.
        "tfView" => Ok(chartizer_core::timeframes::view(st(&v["prefs"]), st(&v["current"]))),
        "tfEdit" => Ok(match chartizer_core::timeframes::edit(st(&v["prefs"]), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"refused": e}),
        }),
        "flags" => Ok(chartizer_core::flags::view(st(&v["prefs"]))),
        "flagEdit" => Ok(match chartizer_core::flags::edit(st(&v["prefs"]), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"refused": e}),
        }),
        other => Err(format!("unknown fn swift.{other}")),
    }
}

/// Numbers that crossed as 16 hex digits (their bits) or plain JSON numbers.
fn nums(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().filter_map(|x| crate::swift_call::num(x).ok()).collect()).unwrap_or_default()
}

fn hexes(x: &[f64]) -> Vec<Value> {
    x.iter().map(|f| crate::swift_call::hex(*f)).collect()
}

/// A value Swift's encoder wrote, sent as its JSON text (so numbers aren't read by Foundation on the way).
fn parsed(v: &Value) -> Result<Value, String> {
    match v.as_str() {
        Some(t) => serde_json::from_str(t).map_err(|e| e.to_string()),
        None => Ok(v.clone()),
    }
}

