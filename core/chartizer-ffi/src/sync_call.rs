//! Settings sync through a folder or a file the person picks (`chartizer_core::sync`), between the app's folder
//! (`docs::dir`) and that place. watch.rs runs the passes; an app that alone can read the place (iCloud Drive, Android's
//! picked folders) reads and writes it for them.
//!
//! - `syncStatus` → {"enabled","canSync","folder" (in use: CHARTIZER_SYNC_DIR first, then the picked one),"envFolder",
//!   "folderText","folderTip","text" (the page's status line),"state" ("off", "needsFolder", "error", "idle", "syncing"),
//!   "lastSync" (Unix seconds or null),"error"}.
//! - `syncChoices` → {"items"}: the Choose menu; `syncChoose` {"id"} → the status, or {"ask": {"kind": "folder" | "file" |
//!   "newFile","title","at"?: where its window opens,"name"?}} for the system's window, whose answer goes to `syncSet`.
//! - `syncSet` {"enabled"?,"folder"?,"name"?: the folder's, where only the app can tell it,"reset"?} → status, with an "ask"
//!   as above (or {"kind": "choices"}: the menu) when it was switched on with nothing to sync with. `reset` puts the switch
//!   back to the shipped default (off); the picked folder is kept.
//! - `syncNow` {"remote"?} → status + {"changes"}: one pass, when on. `remote` ({name: {"text","modified" (ms),"unread"?}})
//!   stands in for reading the place: the answer then has "writeRemote" ([[name, text]…], old copies as `<name>.bak` first)
//!   for the app to write in this order, followed by `syncCommit` {"error"?} → status. `fileOnly`: the person shares one
//!   file (`sync::BUNDLE`) and `remote` holds just that.
//! - `syncTimes` {"times": {name: ms}}: the shared files' times as the app sees them; others than before start a pass.
//! - `syncExport` → {"text"}: "Export settings…", the files here in one document. `syncImport` {"text"} → {"changed","text"}
//!   or {"error"}: "Import…", the document merged into the files here.
//! - Debug hook: CHARTIZER_SYNC=1 counts as on (not saved), for CI screenshots with CHARTIZER_SYNC_DIR.

use chartizer_core::lock;
use chartizer_core::sync::{self, SyncState};
use chartizer_core::{docs, userfile};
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
    lock(&HERE).clone()
}

/// The shared place, when sync is on and there is one.
fn place() -> Option<String> {
    let st = SyncState::load(&docs::dir()?);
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
    use docs::Doc;
    *lock(&HERE) = (v["syncPlace"].as_str().map(String::from), v["readsPlace"] == true);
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
    if names.is_empty() { Value::Null } else { json!({"place": place, "names": names, "file": sync::BUNDLE}) }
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
    lock(&SEEN).replace(now.clone()).is_some_and(|was| was != now)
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
    *lock(&LAST_PASS) = (saves, Some(Instant::now()));
    *lock(&SEEN) = None;
}

/// Until there is something to say or to sync. `ask`: only the app can look at the place, this often.
fn wait(settle: Duration, every: Duration, look: Duration, place: Option<&Path>, ask: Option<Duration>) -> Value {
    let mut seen = userfile::events();
    loop {
        let notices = userfile::take_notices();
        if !notices.is_empty() {
            return json!({"notices": notices});
        }
        let (done, at) = {
            let mut l = lock(&LAST_PASS);
            (l.0, *l.1.get_or_insert_with(Instant::now))
        };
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

/// What the app writes there, each file's old copy before it (the one file is all it may touch there: none).
fn writes(p: &sync::Pass, remote: &sync::Shared, alone: bool) -> Value {
    let old = |k: &String| remote.get(k).and_then(|r| r.0.clone()).filter(|_| !alone).map(|t| json!([format!("{k}.bak"), t]));
    p.writes.iter().flat_map(|(k, t)| old(k).into_iter().chain([json!([k, t])])).collect()
}

fn env_dir() -> Option<String> {
    std::env::var("CHARTIZER_SYNC_DIR").ok().filter(|s| !s.is_empty())
}

fn status(st: &SyncState) -> Value {
    let st = &SyncState { enabled: st.enabled || forced(), ..st.clone() };
    let folder = folder(st);
    let state = st.state(folder.as_deref());
    let name = st.folder_name.clone().filter(|_| folder == st.folder && folder.is_some());
    let name = name.unwrap_or_else(|| chartizer_core::settings_ui::folder_text(folder.as_ref().map(|f| if f.starts_with("content://") { chartizer_data::broker::oauth::decode(f) } else { f.clone() }).as_deref(), &home()));
    json!({
        "enabled": st.enabled,
        // Whether there is something to sync with (Sync Now), and the place as the page names it.
        "canSync": st.enabled && folder.is_some(),
        "folderText": name,
        "folderTip": if env_dir().is_some() { word("envFolder") } else { json!(folder) },
        "text": chartizer_core::settings_ui::sync_status(state, st.last_sync.map(|t| chartizer_core::timezones::time_of_day(t, false)).as_deref(), &st.last_changes, st.error.as_deref()),
        "folder": folder,
        "envFolder": env_dir().is_some(),
        "state": state,
        "lastSync": st.last_sync,
        "error": st.error,
    })
}

fn word(key: &str) -> Value {
    chartizer_core::settings_ui::sync_words(chartizer_core::platform(&Value::Null))[key].take()
}

fn home() -> String {
    ["HOME", "USERPROFILE"].iter().find_map(|k| std::env::var(k).ok()).unwrap_or_default()
}

/// The system's window that picks what to sync with.
fn ask(kind: &str, at: Option<&str>) -> Value {
    let (title, name) = match kind {
        "file" => ("chooseFile", None),
        "newFile" => ("newFile", Some(sync::BUNDLE)),
        _ => ("pickTitle", None),
    };
    json!({"kind": kind, "title": word(title), "at": at, "name": name})
}

/// Changes what is kept of the sync, whoever else changed it meanwhile (the page, a pass that ends), and answers the
/// status.
fn change(dir: &Path, f: impl FnOnce(&mut SyncState)) -> Value {
    static SAVING: Mutex<()> = Mutex::new(());
    let _one = lock(&SAVING);
    let mut st = SyncState::load(dir);
    f(&mut st);
    let saved = st.save(dir);
    crate::windows::tell(|n| _ = n.pages.insert("sync".into()));
    if let Err(e) = saved {
        st.error = Some(e.to_string());
    }
    status(&st)
}

fn phone(platform: &str) -> bool {
    matches!(platform, "ios" | "android")
}

pub fn call(v: &Value) -> Value {
    let f = v["fn"].as_str().unwrap_or("");
    if f == "syncChoices" {
        let platform = chartizer_core::platform(v);
        let places = if phone(platform) { vec![] } else { sync::cloud_places(platform, Path::new(&home()), &|k| std::env::var(k).ok()) };
        return json!({"items": chartizer_core::settings_ui::sync_choices(platform, &places)});
    }
    if f == "syncChoose" {
        let id = v["id"].as_str().unwrap_or("");
        return match id.split_once(':') {
            Some(("place", path)) => call(&json!({"fn": "syncSet", "folder": path})),
            Some((_, path)) => json!({"ask": ask("folder", Some(path))}),
            None => json!({"ask": ask(id, None)}),
        };
    }
    // One file's copy in the one-file sync's text: {"text","name"} → {"text": or null}.
    if f == "syncFromFile" {
        return json!({"text": sync::from_bundle(v["text"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""))});
    }
    let Some(dir) = docs::dir() else { return json!({"error": chartizer_core::words::w("appNotReady")}) };
    if f == "syncTimes" {
        let mut t: Vec<(&String, SystemTime)> = v["times"].as_object().into_iter().flatten().map(|(k, x)| (k, SystemTime::UNIX_EPOCH + Duration::from_millis(x.as_f64().unwrap_or(0.0).max(0.0) as u64))).collect();
        t.sort();
        // (None at all: the place couldn't be read just now.)
        if !t.is_empty() && moved(t.into_iter().map(|t| Some(t.1)).collect()) {
            crate::watch::pass();
        }
        return json!({});
    }
    if f == "syncNow" && app_place().is_some() && v["remote"].is_null() {
        crate::watch::pass();
        return status(&SyncState::load(&dir));
    }
    let own = docs::own_names();
    match f {
        "syncStatus" => status(&SyncState::load(&dir)),
        "syncExport" => {
            crate::windows::note_all();
            json!({"text": sync::export_dir(&dir, own)})
        }
        "syncImport" => match sync::import_dir(&dir, v["text"].as_str().unwrap_or(""), own) {
            Ok(changed) => {
                chartizer_data::stream::poke();
                json!({"changed": changed, "text": chartizer_core::settings_ui::import_status(&changed)})
            }
            Err(e) => json!({"error": e}),
        },
        "syncSet" => {
            let mut s = change(&dir, |st| {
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
                    st.folder_name = v["name"].as_str().map(String::from);
                    st.error = None;
                }
            });
            // Switched on, or another place: a pass at once.
            if s["canSync"] == true && (v["enabled"] == true || v["folder"].is_string()) {
                crate::pages::run("sync", crate::watch::pass);
                s["state"] = json!("syncing");
            }
            if s["canSync"] != true && v["enabled"] == true {
                s["ask"] = if phone(chartizer_core::platform(v)) { json!({"kind": "choices"}) } else { ask("folder", None) };
            }
            s
        }
        "syncNow" => {
            let Some(remote) = shared(&v["remote"]) else { return folder_pass() };
            let mut s = status(&SyncState::load(&dir));
            s["changes"] = json!([]);
            if s["enabled"] == true {
                crate::windows::note_all();
                pass_started();
                let p = sync::sync_shared(&device(&dir), s["folder"].as_str().unwrap_or(""), &remote, v["fileOnly"] == true);
                let (rep, w) = (p.report.clone(), writes(&p, &remote, v["fileOnly"] == true));
                *lock(&PENDING) = Some((dir.clone(), p));
                if rep.error.is_some() {
                    s = change(&dir, |st| st.error = rep.error.clone());
                }
                (s["changes"], s["writeRemote"]) = (json!(rep.changes), w);
            }
            s
        }
        "syncCommit" => {
            let pending = lock(&PENDING).take().filter(|p| p.0 == dir);
            let mut rep = pending.as_ref().map(|p| p.1.report.clone()).unwrap_or_default();
            if let Some(e) = v["error"].as_str() {
                rep.error.get_or_insert(e.to_string());
            } else if let Some((_, p)) = &pending {
                if let Err(e) = sync::save_bases(&p.bases) {
                    rep.error.get_or_insert(e.to_string());
                }
            }
            let s = change(&dir, |st| st.finish(&rep, chartizer_core::unix_now()));
            pass_done();
            crate::watch::done();
            s
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}

fn device(dir: &Path) -> sync::Device<'_> {
    sync::Device { own_names: docs::own_names(), ..sync::Device::new(dir) }
}

/// One pass with the folder, one at a time; the status and what it changed.
pub(crate) fn folder_pass() -> Value {
    static PASS: Mutex<()> = Mutex::new(());
    let _one = lock(&PASS);
    let Some(dir) = docs::dir() else { return Value::Null };
    let Some(place) = place() else {
        let mut s = status(&SyncState::load(&dir));
        s["changes"] = json!([]);
        return s;
    };
    crate::windows::note_all();
    pass_started();
    let rep = sync::sync_folder(&device(&dir), Path::new(&place));
    let mut s = change(&dir, |st| st.finish(&rep, chartizer_core::unix_now()));
    s["changes"] = json!(rep.changes);
    pass_done();
    crate::watch::done();
    s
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
