//! The Swift apps' saved files (`cz_swift_call`, `{"fn":"swift.<name>", …}`): the models of watchlists.json,
//! layouts.json, portfolios.json, themes.json and strategies.json, their edits, and the sync folder's merge. Swift reads
//! and writes the bytes (and keeps bookmarks, NSFileCoordinator and the iCloud container); the text comes from here,
//! byte for byte what the Swift app wrote before (chartizer_core::swift_json).

use crate::swift_call::{st, R};
use chartizer_core::sync;
use chartizer_core::theme;
use chartizer_core::watchlist::{self as wl, Lists};
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    use chartizer_core::userfile;
    Some(match f {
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
        // Damaged files kept aside in the app's folder ("dir"): Settings' line ("1 damaged file kept aside"), what to "ask" first, and its
        // Remove (after the person confirms). Not in AI control: removing them is destructive, like clearing the cache.
        "userFilesAside" | "userFilesAsideRemove" => {
            let dir = v["dir"].as_str().map(Into::into).or_else(chartizer_core::docs::dir).unwrap_or_default();
            let dir = dir.as_path();
            let removed = if f == "userFilesAsideRemove" { userfile::remove_set_asides(dir) } else { 0 };
            let files: Vec<String> = userfile::set_asides(dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            Ok(json!({ "count": files.len(), "text": userfile::set_asides_text(files.len()), "files": files, "removed": removed,
                "ask": {"title": "Remove the damaged files kept aside?", "message": "They are copies of files that couldn't be read. This can't be undone.", "button": "Remove"} }))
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
        "syncFiles" => Ok(json!({"files": sync::FILES.iter().map(|f| f.0).collect::<Vec<_>>()})),
        "window" => window(v),
        // The theme to draw with, by the picks and the system's mode: {"appearance", "lightTheme", "darkTheme",
        // "systemDark"} → the colors the app's own views take, whether it shows dark, and the picks (a deleted theme's: Paper's).
        "themeNow" => {
            let mut p = chartizer_core::prefs::Prefs::default();
            p.apply(v);
            let sys = v["systemDark"] == true;
            let t = p.theme(sys);
            Ok(json!({"theme": {"id": t.id, "dark": t.dark, "background": t.background, "text": t.text, "hover": t.hover},
                      "showsDark": p.is_dark(sys), "lightTheme": p.light_theme, "darkTheme": p.dark_theme}))
        }
        "themePicker" => Ok(theme::picker(st(&v["light"]), st(&v["dark"]), st(&v["showing"]), st(&v["appearance"]))),
        // The symbol flags (chartizer_core::flags):
        // `{"prefs": text of the keys}` → the flags' view; `{"prefs", "op"}` → `{"prefs"}` (the new text), or
        // `{"refused"}` with the sentence for the person (not "error": RustCore.call drops an answer that has one).
        "flagEdit" => Ok(match chartizer_core::flags::edit(st(&v["prefs"]), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"refused": e}),
        }),
        _ => return None,
    })
}

/// A window's edit or read (window.rs `Window::call`) on the Apple apps' charts, saved setups in `cells`; what the app
/// decodes comes back as text.
fn window(v: &Value) -> R {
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

/// A value Swift's encoder wrote, sent as its JSON text (so numbers aren't read by Foundation on the way).
fn parsed(v: &Value) -> Result<Value, String> {
    match v.as_str() {
        Some(t) => serde_json::from_str(t).map_err(|e| e.to_string()),
        None => Ok(v.clone()),
    }
}

