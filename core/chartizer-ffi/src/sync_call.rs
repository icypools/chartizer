//! Settings sync through a folder the person picks (CloudSync.swift's engine, `chartizer_core::sync`), for the Linux,
//! Windows and Android apps. `localDir` is the app's config folder (where watchlists.json, prefs.json … live).
//!
//! - `{"fn":"syncStatus","localDir"}` → status: `{"enabled","folder","pickedFolder","envFolder","state","lastSync",
//!   "lastChanges","error","files"}`. `state` is "off", "needsFolder", "error" or "idle"; `lastSync` seconds since 1970
//!   or null; `text` the page's status line, "{time}" in it to be filled in with `lastSync`; `folder` the one in use (CHARTIZER_SYNC_DIR first, then the picked one).
//! - `{"fn":"syncSet","localDir","enabled"?,"folder"?,"reset"?}` → status. `reset` puts the switch back to the shipped
//!   default (off); the picked folder is kept.
//! - `{"fn":"syncNow","localDir","dir"?,"remote"?}` → status + `{"changes","reload"}`: one pass, when on.
//!   `reload` lists the local files that changed (re-read them). `remote`
//!   (`{name: {"text","modified"}}`, modified in ms) stands in for reading the folder (Android's picked folders): the
//!   answer then has `writeRemote` (`{name: text}`) for the caller to write (keeping the old copy as `<name>.bak`),
//!   followed by `syncCommit`. `fileOnly`: the person shares one file (`sync::BUNDLE`, the status's `bundle`) and
//!   `remote` holds just that.
//! - `syncPass` / `syncPassDone` (the Mac and iPhone), `syncPlaces` (the cloud folders on this computer) and
//!   `syncFromFile` are described at their code.
//! - `{"fn":"syncWait","localDir"?,"place"?}` blocks (off the UI thread) until there is something to do: `{"notices"}` of
//!   the user's files to show, or `{"due": "saved" | "changed" | "timed"}`, a pass to run: two seconds after the last
//!   save (a pass's own don't count), when another device's files arrive in the shared place (looked at every 5 seconds
//!   while a window is in front; `place` on the Mac and iPhone, else the picked folder), and every two minutes. The app
//!   asks again after each answer (`{"again"}`: nothing to do yet).
//! - `{"fn":"syncCommit","localDir","error"?}` → status: after the `writeRemote` writes (or their error).
//! - `{"fn":"syncExport","localDir","ownNames"?}` → `{"text"}`: "Export settings…", the files here in one document (ownNames:
//!   the Mac and iPhone, whose settings.json has its own name).
//! - `{"fn":"syncImport","localDir","text"}` → `{"changed","reload"}` (synced and local names of the files merged in;
//!   re-read them) or `{"error"}`: "Import…", the document merged into the files here as the Mac does.
//! - Debug hook: CHARTIZER_SYNC=1 counts as on (not saved), for CI screenshots with CHARTIZER_SYNC_DIR.
//! - `{"fn":"syncOverlay","file","value"}` → `{"text"}`: `value`'s keys written over the JSON object `file`, keeping
//!   the keys another device wrote (used when saving chart.json, which holds part of the Mac's settings.json).

use chartizer_core::sync::{self, SyncState};
use chartizer_core::userfile;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// A `remote` pass waiting for `syncCommit`: the bases to save and the report.
static PENDING: Mutex<Option<(PathBuf, sync::Pass)>> = Mutex::new(None);

/// When the files have been still this long after a save, it is synced.
const SETTLE: Duration = Duration::from_secs(2);
/// A pass this often picks up what other devices saved.
const EVERY: Duration = Duration::from_secs(120);

/// The shared place is looked at this often while a window is in front.
const LOOK: Duration = Duration::from_secs(5);

/// A cloud app answers for its files, so they are looked at less often than a folder on the disk.
const LOOK_CLOUD: Duration = Duration::from_secs(30);

/// The place used until another is picked (`open`'s "syncPlace"), and whether only the app can read places.
static HERE: Mutex<(Option<String>, bool)> = Mutex::new((None, false));

fn here() -> (Option<String>, bool) {
    HERE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The shared place, when sync is on and there is one.
fn place() -> Option<String> {
    let st = SyncState::load(&chartizer_core::docs::dir()?);
    folder(&st).filter(|_| st.enabled || forced())
}

fn folder(st: &SyncState) -> Option<String> {
    st.folder_with(env_dir().as_deref()).or_else(|| here().0)
}

/// Debug hook: CHARTIZER_SYNC=1 turns sync on for this run without saving it (CI screenshots, with CHARTIZER_SYNC_DIR).
fn forced() -> bool {
    std::env::var("CHARTIZER_SYNC").is_ok_and(|v| v == "1")
}

pub(crate) fn on() -> bool {
    place().is_some()
}

/// Whether something changed in the shared folder since the last look.
pub(crate) fn changed() -> bool {
    place().is_some_and(|p| arrived(Path::new(&p)))
}

/// The shared place, when only the app can read it.
pub(crate) fn app_place() -> Option<String> {
    place().filter(|p| env_dir().is_none() && (here().1 || !Path::new(p).is_absolute() && !p.starts_with('/')))
}

/// The files there.
pub(crate) fn names() -> Vec<&'static str> {
    sync::FILES.iter().map(|f| f.0).chain([sync::BUNDLE]).collect()
}

/// `docs_call.rs` `open`: the synced files here that didn't read and the app has to look for in the shared place, else null.
pub(crate) fn open(v: &Value) -> Value {
    use chartizer_core::docs::{self, Doc};
    *HERE.lock().unwrap_or_else(|e| e.into_inner()) = (v["syncPlace"].as_str().map(String::from), v["readsPlace"] == true);
    let Some(dir) = docs::dir() else { return Value::Null };
    if !SyncState::path(&dir).exists() {
        // The Mac and iPhone kept these among their preferences.
        let old = chartizer_core::prefs::values(&docs::text(Doc::Prefs), &["sync.enabled", "sync.folder", "sync.bookmark"]);
        let at = old["sync.folder"].as_str().filter(|s| !s.is_empty()).map(String::from).or_else(|| old["sync.bookmark"].as_str().filter(|s| !s.is_empty()).map(|b| format!("bookmark:{b}")));
        if old["sync.enabled"] == true || at.is_some() {
            let st = SyncState { enabled: old["sync.enabled"] == true, folder: at, ..Default::default() };
            if st.save(&dir).is_ok() {
                crate::docs_call::set_prefs(&json!({"sync.enabled": null, "sync.folder": null, "sync.bookmark": null}));
            }
        }
    }
    let Some(place) = app_place() else { return Value::Null };
    let names: Vec<&str> = Doc::ALL.into_iter().filter_map(|d| userfile::load_for_shell(&dir.join(d.file(docs::own_names())), true).1).collect();
    if names.is_empty() { Value::Null } else { json!({"place": place, "names": names}) }
}

pub(crate) enum Next {
    Notices(Vec<String>),
    /// The app is to say when the shared files changed.
    Look,
    Pass,
    Nothing,
}

/// Blocks until there is something to do.
pub(crate) fn next() -> Next {
    let app = app_place();
    let ask = app.as_ref().map(|p| if p.starts_with("content:") { LOOK_CLOUD } else { LOOK });
    let r = wait(SETTLE, EVERY, LOOK, place().filter(|_| app.is_none()).as_deref().map(Path::new), ask);
    match r["due"].as_str() {
        _ if r["notices"].is_array() => Next::Notices(chartizer_core::texts(&r["notices"])),
        _ if r["look"] == true => Next::Look,
        // (With nothing on the screen what other devices saved can wait.)
        Some(due) if due == "saved" || crate::windows::visible() => Next::Pass,
        _ => Next::Nothing,
    }
}

/// The shared files' times when they were last looked at; None after a pass, whose own writes don't count.
static SEEN: Mutex<Option<Vec<Option<SystemTime>>>> = Mutex::new(None);

/// Whether a file in `place` (a folder, or the one file) changed since the last look.
fn arrived(place: &Path) -> bool {
    let names = names().into_iter().map(|n| place.join(n));
    moved(std::iter::once(place.to_path_buf()).filter(|p| p.is_file()).chain(names).map(|p| p.metadata().and_then(|m| m.modified()).ok()).collect())
}

fn moved(now: Vec<Option<SystemTime>>) -> bool {
    SEEN.lock().ok().and_then(|mut s| s.replace(now.clone())).is_some_and(|was| was != now)
}

/// The last pass: how many saves and notices there had been when it ended (`userfile::events`), and when that was.
static LAST_PASS: Mutex<(u64, Option<Instant>)> = Mutex::new((0, None));

/// The saves there had been when the pass under way started: one made during it is due after it.
/// (`NONE`: no pass is under way.)
static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(NONE);
const NONE: u64 = u64::MAX;

fn pass_started() {
    STARTED.store(userfile::events(), std::sync::atomic::Ordering::Relaxed);
}

/// The pass under way is over, or couldn't start.
fn pass_done() {
    let n = STARTED.swap(NONE, std::sync::atomic::Ordering::Relaxed);
    pass_ended(if n == NONE { userfile::events() } else { n });
}

/// `saves`: how many the pass has synced.
fn pass_ended(saves: u64) {
    if let Ok(mut l) = LAST_PASS.lock() {
        *l = (saves, Some(Instant::now()));
    }
    if let Ok(mut s) = SEEN.lock() {
        *s = None;
    }
}

/// `syncWait` (see the top). `ask`: only the app can look at the place, this often.
fn wait(settle: Duration, every: Duration, look: Duration, place: Option<&Path>, ask: Option<Duration>) -> Value {
    let mut seen = userfile::events();
    loop {
        let notices = userfile::take_notices();
        if !notices.is_empty() {
            return json!({"notices": notices});
        }
        let (done, at) = LAST_PASS.lock().map(|mut l| (l.0, *l.1.get_or_insert_with(Instant::now))).unwrap_or((0, Instant::now()));
        if seen > done {
            let n = userfile::wait(seen, settle);
            if n == seen {
                pass_ended(userfile::events());
                return json!({"due": "saved"});
            }
            seen = n;
            continue;
        }
        let left = every.saturating_sub(at.elapsed());
        if left.is_zero() {
            pass_ended(userfile::events());
            return json!({"due": "timed"});
        }
        let front = chartizer_data::stream::front();
        let Some(place) = place else {
            let n = userfile::wait(seen, left.min(ask.filter(|_| front).unwrap_or(left)));
            if n == seen && ask.is_some() && front && at.elapsed() < every {
                return json!({"look": true});
            }
            seen = n;
            continue;
        };
        if front && arrived(place) {
            pass_ended(userfile::events());
            return json!({"due": "changed"});
        }
        let n = userfile::wait(seen, left.min(if front { look } else { look * 6 }));
        if n == seen && front {
            return json!({"again": true});
        }
        seen = n;
    }
}

/// The shared place's files as the app read them: `{name: {"text": or null, "modified": ms since 1970,
/// "unread"?: it is there but couldn't be read}}`.
fn shared(v: &Value) -> Option<sync::Shared> {
    Some(v.as_object()?.iter().map(|(k, x)| {
        let t = SystemTime::UNIX_EPOCH + Duration::from_millis(x["modified"].as_f64().unwrap_or(0.0).max(0.0) as u64);
        let text = if x["unread"] == true { Some(sync::UNREADABLE) } else { x["text"].as_str() };
        (k.clone(), (text.map(String::from), t))
    }).collect())
}

fn writes(p: &sync::Pass) -> Value {
    Value::Object(p.writes.iter().map(|(k, t)| (k.clone(), json!(t))).collect())
}

/// The crypto and index feed picks follow a prefs.json another device wrote.
pub(crate) fn feeds_follow(dir: &Path, names: &[impl AsRef<str>]) {
    if names.iter().any(|n| n.as_ref() == "prefs.json") {
        chartizer_data::crypto::load_feeds(&chartizer_core::userfile::read(&dir.join("prefs.json")).unwrap_or_default());
    }
}

/// The Mac and iPhone: they keep the switch and the picked place in their own settings, so these two know neither.
/// `syncPass` {"local","base","place","remote","fileOnly"} → {"changes","reload","writeRemote","failed"?}, then
/// `syncPassDone` {"base", "failed"?} once `writeRemote` is written, or couldn't be.
fn apple(f: &str, v: &Value) -> Value {
    let base = PathBuf::from(v["base"].as_str().unwrap_or(""));
    if base.as_os_str().is_empty() {
        return json!({"error": "base is missing"});
    }
    if f == "syncPassDone" {
        let pending = PENDING.lock().ok().and_then(|mut p| p.take()).filter(|p| p.0 == base);
        let e = pending.filter(|_| !v["failed"].is_string()).and_then(|(_, p)| sync::save_bases(&p.bases).err());
        pass_done();
        return e.map(|e| json!({"failed": e.to_string()})).unwrap_or(json!({}));
    }
    pass_started();
    let local = PathBuf::from(v["local"].as_str().unwrap_or(""));
    let dev = sync::Device { local: &local, base: base.clone(), own_names: true };
    let p = sync::sync_shared(&dev, v["place"].as_str().unwrap_or(""), &shared(&v["remote"]).unwrap_or_default(), v["fileOnly"] == true);
    let mut r = json!({"changes": p.report.changes, "reload": p.report.reload, "writeRemote": writes(&p)});
    if let Some(e) = &p.report.error {
        r["failed"] = json!(e);
    }
    if let Ok(mut held) = PENDING.lock() {
        *held = Some((base, p));
    }
    r
}

fn env_dir() -> Option<String> {
    std::env::var("CHARTIZER_SYNC_DIR").ok().filter(|s| !s.is_empty())
}

fn status(dir: &Path, st: &SyncState) -> Value {
    let folder = folder(st);
    let state = st.state(folder.as_deref());
    json!({
        "enabled": st.enabled,
        // Whether there is something to sync with (Sync Now), and the place as the page names it.
        "canSync": st.enabled && folder.is_some(),
        "folderText": chartizer_core::settings_ui::folder_text(folder.as_deref(), &std::env::var("HOME").unwrap_or_default()),
        "text": chartizer_core::settings_ui::sync_status(state, st.last_sync.is_some(), &st.last_changes, st.error.as_deref()),
        "folder": folder,
        "pickedFolder": st.folder,
        "envFolder": env_dir().is_some(),
        "state": state,
        "lastSync": st.last_sync,
        "lastChanges": st.last_changes,
        "error": st.error,
        "files": sync::FILES.iter().map(|f| f.0).collect::<Vec<_>>(),
        "bundle": sync::BUNDLE,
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
    let f = v["fn"].as_str().unwrap_or("").trim_start_matches("swift.");
    if f == "syncWait" {
        let picked = || {
            let st = SyncState::load(Path::new(v["localDir"].as_str()?));
            folder(&st).filter(|_| st.enabled)
        };
        let place = v["place"].as_str().map(String::from).or_else(picked).filter(|p| p.starts_with('/') || Path::new(p).is_absolute());
        return wait(SETTLE, EVERY, LOOK, place.as_deref().map(Path::new), None);
    }
    // The app has read these files (`names`) after a pass or an import changed them: later saves are its own again, and
    // older undo steps keep what came in.
    if f == "syncShown" {
        let names: Vec<String> = chartizer_core::texts(&v["names"]);
        crate::control::synced(&userfile::shown(Some(&names)));
        return json!({});
    }
    if f == "syncOverlay" {
        return json!({"text": sync::overlay(v["file"].as_str().unwrap_or(""), &v["value"])});
    }
    if matches!(f, "syncPass" | "syncPassDone") {
        return apple(f, v);
    }
    // The cloud folders on this computer, for the Choose menu: {"platform","home"} → {"places": [{"title","path","pick"}]}.
    if f == "syncPlaces" {
        let home = PathBuf::from(v["home"].as_str().unwrap_or(""));
        let places = sync::cloud_places(v["platform"].as_str().unwrap_or(""), &home, &|k| std::env::var(k).ok());
        return json!({"places": places.iter().map(|p| json!({"title": if p.pick { format!("{}…", p.title) } else { p.title.clone() }, "path": p.path.display().to_string(), "pick": p.pick})).collect::<Vec<_>>()});
    }
    // One file's copy in the one-file sync's text: {"text","name"} → {"text": or null}.
    if f == "syncFromFile" {
        return json!({"text": sync::from_bundle(v["text"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""))});
    }
    let held = v["localDir"].as_str().filter(|s| !s.is_empty()).is_none();
    let Some(dir) = v["localDir"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from).or_else(chartizer_core::docs::dir) else {
        return json!({"error": "localDir is missing"});
    };
    if f == "syncTimes" {
        let mut t: Vec<(&String, SystemTime)> = v["times"].as_object().into_iter().flatten().map(|(k, x)| (k, SystemTime::UNIX_EPOCH + Duration::from_millis(x.as_f64().unwrap_or(0.0).max(0.0) as u64))).collect();
        t.sort();
        // (None at all: the place couldn't be read just now.)
        if !t.is_empty() && moved(t.into_iter().map(|t| Some(t.1)).collect()) {
            crate::watch::pass();
        }
        return json!({});
    }
    if held && f == "syncNow" && app_place().is_some() && v["remote"].is_null() {
        crate::watch::pass();
        return status(&dir, &SyncState::load(&dir));
    }
    let mut st = SyncState::load(&dir);
    let saved_enabled = st.enabled;
    let forced = f != "syncSet" && forced();
    if forced {
        st.enabled = true;
    }
    let keep = |st: &SyncState| SyncState { enabled: if forced { saved_enabled } else { st.enabled }, ..st.clone() };
    let own = v["ownNames"] == true || held && chartizer_core::docs::own_names();
    match f {
        "syncStatus" => status(&dir, &st),
        "syncExport" => json!({"text": sync::export_dir(&dir, own)}),
        "syncImport" => match sync::import_dir(&dir, v["text"].as_str().unwrap_or(""), own) {
            Ok(changed) => {
                feeds_follow(&dir, &changed);
                json!({"changed": changed, "text": chartizer_core::settings_ui::import_status(&changed), "reload": changed.iter().map(|n| if own { n } else { sync::local_name(n) }).collect::<Vec<_>>()})
            }
            Err(e) => json!({"error": e}),
        },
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
                st.folder = Some(f.to_string()).filter(|s| !s.is_empty() && here().0.as_ref() != Some(s));
                st.error = None;
            }
            let mut s = save(&dir, &st);
            // Switched on, or another place: a pass at once.
            if held && s["canSync"] == true && (v["enabled"] == true || v["folder"].is_string()) {
                std::thread::spawn(crate::watch::pass);
                s["state"] = json!("syncing");
            }
            s
        }
        "syncNow" => {
            let folder = [&v["dir"], &v["place"]].into_iter().filter_map(Value::as_str).find(|s| !s.is_empty()).map(String::from).or_else(|| folder(&st));
            let remote = shared(&v["remote"]);
            if !st.enabled || (folder.is_none() && remote.is_none()) {
                let mut s = status(&dir, &st);
                s["changes"] = json!([]);
                s["reload"] = json!([]);
                return s;
            }
            if held {
                chartizer_core::docs::flush();
            }
            pass_started();
            let dev = sync::Device { own_names: own, ..sync::Device::new(&dir) };
            let (rep, out_writes) = match &remote {
                Some(r) => {
                    let p = sync::sync_shared(&dev, folder.as_deref().unwrap_or(""), r, v["fileOnly"] == true);
                    let (rep, w) = (p.report.clone(), writes(&p));
                    if let Ok(mut held) = PENDING.lock() {
                        *held = Some((dir.clone(), p));
                    }
                    if rep.error.is_some() {
                        st.error = rep.error.clone();
                        let _ = keep(&st).save(&dir);
                    }
                    (rep, Some(w))
                }
                None => {
                    let rep = sync::sync_folder(&dev, Path::new(folder.as_deref().unwrap_or("")));
                    st.finish(&rep, chartizer_core::unix_now());
                    let _ = keep(&st).save(&dir);
                    (rep, None)
                }
            };
            let mut s = status(&dir, &st);
            s["changes"] = json!(rep.changes);
            feeds_follow(&dir, &rep.reload);
            s["reload"] = json!(rep.reload);
            match out_writes {
                // (`syncCommit` ends it.)
                Some(w) => s["writeRemote"] = w,
                None => pass_done(),
            }
            s
        }
        "syncCommit" => {
            let pending = PENDING.lock().ok().and_then(|mut p| p.take()).filter(|p| p.0 == dir);
            let mut rep = pending.as_ref().map(|p| p.1.report.clone()).unwrap_or_default();
            if let Some(e) = v["error"].as_str() {
                rep.error.get_or_insert(e.to_string());
            } else if let Some((_, p)) = &pending {
                if let Err(e) = sync::save_bases(&p.bases) {
                    rep.error.get_or_insert(e.to_string());
                }
            }
            st.finish(&rep, chartizer_core::unix_now());
            let _ = keep(&st).save(&dir);
            pass_done();
            if held {
                crate::watch::done();
            }
            status(&dir, &st)
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_due_once_still_and_a_pass_own_saves_are_not() {
        let file = std::env::temp_dir().join(format!("chartizer-syncwait-{}.json", std::process::id()));
        let (still, soon) = (Duration::from_millis(60), Duration::from_millis(400));
        pass_ended(userfile::events());
        userfile::save(&file, "{}").unwrap();
        // (A test beside this one may leave a notice or save too.)
        let due = |settle, every| loop {
            let r = wait(settle, every, every, None, None);
            if r["due"].is_string() {
                return r["due"].clone();
            }
        };
        assert_eq!(due(still, soon), "saved");
        userfile::save(&file, "[]").unwrap();
        pass_ended(userfile::events());
        let t = Instant::now();
        due(still, soon);
        assert!(t.elapsed() > still, "the pass's own save starts none");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn another_devices_file_is_seen_once() {
        let dir = std::env::temp_dir().join(format!("chartizer-synclook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        arrived(&dir);
        assert!(!arrived(&dir));
        std::fs::write(dir.join(sync::BUNDLE), "{}").unwrap();
        assert!(arrived(&dir));
        assert!(!arrived(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
