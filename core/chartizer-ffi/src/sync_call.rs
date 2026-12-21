//! Settings sync through a folder the person picks (CloudSync.swift's engine, `chartizer_core::sync`), for the Linux,
//! Windows and Android apps. `localDir` is the app's config folder (where watchlists.json, prefs.json … live).
//!
//! - `{"fn":"syncStatus","localDir"}` → status: `{"enabled","folder","pickedFolder","envFolder","state","lastSync",
//!   "lastChanges","error","files"}`. `state` is "off", "needsFolder", "error" or "idle"; `lastSync` seconds since 1970
//!   or null; `text` the page's status line, "{time}" in it to be filled in with `lastSync`; `folder` the one in use (CHARTIZER_SYNC_DIR first, then the picked one).
//! - `{"fn":"syncSet","localDir","enabled"?,"folder"?,"reset"?}` → status. `reset` puts the switch back to the shipped
//!   default (off); the picked folder is kept.
//! - `{"fn":"syncNow","localDir","dir"?,"remote"?}` → status + `{"changes","reload","stamp"}`: one pass, when on.
//!   `reload` lists the local files that changed (re-read them); `stamp` is `syncStamp` after the pass. `remote`
//!   (`{name: {"text","modified"}}`, modified in ms) stands in for reading the folder (Android's picked folders): the
//!   answer then has `writeRemote` (`{name: text}`) for the caller to write (keeping the old copy as `<name>.bak`),
//!   followed by `syncCommit`.
//! - `{"fn":"syncCommit","localDir","error"?}` → status: after the `writeRemote` writes (or their error).
//! - `{"fn":"syncStamp","localDir"}` → `{"stamp"}`: changes whenever a local synced file is saved.
//! - `{"fn":"syncExport","localDir"}` → `{"text"}`: "Export settings…", the Mac's export document of the files here.
//! - `{"fn":"syncImport","localDir","text"}` → `{"changed","reload"}` (synced and local names of the files merged in;
//!   re-read them) or `{"error"}`: "Import…", the document merged into the files here as the Mac does.
//! - Debug hook: CHARTIZER_SYNC=1 counts as on (not saved), for CI screenshots with CHARTIZER_SYNC_DIR.
//! - `{"fn":"syncOverlay","file","value"}` → `{"text"}`: `value`'s keys written over the JSON object `file`, keeping
//!   the keys another device wrote (used when saving chart.json, which holds part of the Mac's settings.json).

use chartizer_core::sync::{self, Report, SyncState};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// A `remote` pass waiting for `syncCommit`: the bases to save and the report.
static PENDING: Mutex<Option<(PathBuf, Vec<(String, String)>, Report)>> = Mutex::new(None);

fn env_dir() -> Option<String> {
    std::env::var("CHARTIZER_SYNC_DIR").ok().filter(|s| !s.is_empty())
}

fn status(dir: &Path, st: &SyncState) -> Value {
    let folder = st.folder_with(env_dir().as_deref());
    let state = st.state(folder.as_deref());
    json!({
        "enabled": st.enabled,
        "text": chartizer_core::settings_ui::sync_status(state, st.last_sync.is_some(), &st.last_changes, st.error.as_deref()),
        "folder": folder,
        "pickedFolder": st.folder,
        "envFolder": env_dir().is_some(),
        "state": state,
        "lastSync": st.last_sync,
        "lastChanges": st.last_changes,
        "error": st.error,
        "files": sync::FILES.iter().map(|f| f.0).collect::<Vec<_>>(),
        "localDir": dir.display().to_string(),
    })
}

fn save(dir: &Path, st: &SyncState) -> Value {
    match st.save(dir) {
        Ok(()) => status(dir, st),
        Err(e) => {
            let mut s = status(dir, st);
            s["error"] = json!(e.to_string());
            s["text"] = json!(chartizer_core::settings_ui::sync_status("error", true, &[], Some(&e.to_string())));
            s["state"] = json!("error");
            s
        }
    }
}

pub fn call(v: &Value) -> Value {
    let f = v["fn"].as_str().unwrap_or("");
    if f == "syncOverlay" {
        return json!({"text": sync::overlay(v["file"].as_str().unwrap_or(""), &v["value"])});
    }
    let Some(dir) = v["localDir"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from) else {
        return json!({"error": "localDir is missing"});
    };
    let mut st = SyncState::load(&dir);
    // Debug hook: CHARTIZER_SYNC=1 turns sync on for this run without saving it (CI screenshots, with CHARTIZER_SYNC_DIR).
    let saved_enabled = st.enabled;
    let forced = f != "syncSet" && std::env::var("CHARTIZER_SYNC").is_ok_and(|v| v == "1");
    if forced {
        st.enabled = true;
    }
    let keep = |st: &SyncState| SyncState { enabled: if forced { saved_enabled } else { st.enabled }, ..st.clone() };
    match f {
        "syncStatus" => status(&dir, &st),
        "syncExport" => json!({"text": sync::export_dir(&dir)}),
        "syncImport" => match sync::import_dir(&dir, v["text"].as_str().unwrap_or("")) {
            Ok(changed) => json!({"changed": changed, "text": chartizer_core::settings_ui::import_status(&changed), "reload": changed.iter().map(|n| sync::local_name(n)).collect::<Vec<_>>()}),
            Err(e) => json!({"error": e}),
        },
        "syncStamp" => json!({"stamp": sync::local_stamp(&dir)}),
        "syncSet" => {
            if v["reset"].as_bool() == Some(true) {
                st.enabled = sync::DEFAULT_ENABLED;
                st.error = None;
            }
            if let Some(on) = v["enabled"].as_bool() {
                st.enabled = on;
                st.error = None;
            }
            if let Some(f) = v["folder"].as_str() {
                st.folder = Some(f.to_string()).filter(|s| !s.is_empty());
                st.error = None;
            }
            save(&dir, &st)
        }
        "syncNow" => {
            let folder = v["dir"].as_str().filter(|s| !s.is_empty()).map(String::from).or_else(|| st.folder_with(env_dir().as_deref()));
            let remote: Option<HashMap<String, (Option<String>, SystemTime)>> = v["remote"].as_object().map(|m| {
                m.iter()
                    .map(|(k, x)| {
                        let t = SystemTime::UNIX_EPOCH + Duration::from_millis(x["modified"].as_f64().unwrap_or(0.0).max(0.0) as u64);
                        (k.clone(), (x["text"].as_str().map(String::from), t))
                    })
                    .collect()
            });
            if !st.enabled || (folder.is_none() && remote.is_none()) {
                let mut s = status(&dir, &st);
                s["changes"] = json!([]);
                s["reload"] = json!([]);
                s["stamp"] = json!(sync::local_stamp(&dir));
                return s;
            }
            let (rep, writes, bases) = sync::sync_folder(&dir, if remote.is_some() { None } else { folder.as_deref().map(Path::new) }, remote.as_ref());
            let mut out_writes = serde_json::Map::new();
            if remote.is_some() {
                for (k, t) in writes {
                    out_writes.insert(k, json!(t));
                }
                if let Ok(mut p) = PENDING.lock() {
                    *p = Some((dir.clone(), bases, rep.clone()));
                }
                if rep.error.is_some() {
                    st.error = rep.error.clone();
                    let _ = keep(&st).save(&dir);
                }
            } else {
                st.finish(&rep, sync::now_secs());
                let _ = keep(&st).save(&dir);
            }
            let mut s = status(&dir, &st);
            s["changes"] = json!(rep.changes);
            s["reload"] = json!(rep.reload);
            s["stamp"] = json!(sync::local_stamp(&dir));
            if remote.is_some() {
                s["writeRemote"] = Value::Object(out_writes);
            }
            s
        }
        "syncCommit" => {
            let pending = PENDING.lock().ok().and_then(|mut p| p.take()).filter(|p| p.0 == dir);
            let mut rep = pending.as_ref().map(|p| p.2.clone()).unwrap_or_default();
            if let Some(e) = v["error"].as_str() {
                rep.error.get_or_insert(e.to_string());
            } else if let Some((_, bases, _)) = &pending {
                if let Err(e) = sync::save_bases(&dir, bases) {
                    rep.error.get_or_insert(e.to_string());
                }
            }
            st.finish(&rep, sync::now_secs());
            let _ = keep(&st).save(&dir);
            status(&dir, &st)
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}
