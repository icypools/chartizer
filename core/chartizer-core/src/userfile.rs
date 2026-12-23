//! Reading and writing the user's own files (watchlists, layouts, settings and prefs, portfolios, themes,
//! strategies, the grid): one rule for every app.
//!
//! - A file that is there but can't be read, or doesn't hold what its kind holds (half written, cut short by a
//!   crash or a full disk, a sync conflict), is never written over: it is moved aside next to itself as
//!   `<stem>-damaged-<local date and time>.<ext>`, a notice is kept for the app to show (`take_notices`), and the app
//!   carries on as if the file weren't there. If it can't be moved aside, saving to that file is refused instead.
//! - A synced file (sync.rs `FILES`) that doesn't read is restored from the sync folder's copy when sync is on and
//!   that copy reads and passes the same checks (this device's own keys, `sync::local_only`, are not taken from it:
//!   they go back to their defaults). The damaged file is still moved aside, and the notice says it was restored.
//!   A copy that doesn't read is never used. Where the core can't read the folder (iCloud Drive on Apple, Android's
//!   picked folder), the app reads that one file and hands it in (`load_for_shell`, `restore`). Without a restore,
//!   the file's sync base is forgotten, so the next pass merges this device's fresh file with the folder's instead of
//!   taking it as this device having deleted everything.
//! - Saving writes a temporary file next to the target and renames it over, so the file is always whole; a save that
//!   fails leaves a notice too. Each app shows the notices (`take_notices`), waiting for them off its UI
//!   thread with the next sync (`wait`; `syncWait` over the C ABI).
//! - Nothing piles up: only the newest damaged copy of each file is kept (an older one goes when a new one is set
//!   aside), and at start (the first read in a folder) set-asides older than `ASIDE_DAYS` days, by the date in their
//!   name, are deleted, as are temporary files a crash left between write and rename (`.<name>.tmp`, untouched for a
//!   minute). Settings shows a line while any set-aside is left, with a Remove action (`set_asides`,
//!   `remove_set_asides`); "Clear cache" doesn't touch them, AI control can't remove them (destructive), and the sync
//!   never takes or sends them (only `sync::FILES` by name).

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;

/// What `load` found.
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    /// The file's text.
    Text(String),
    /// No file (or an empty one: nothing to lose).
    Missing,
    /// The file didn't read; it was moved to the path given (None: it couldn't be moved, and stays where it was).
    Damaged(Option<PathBuf>),
}

impl Loaded {
    pub fn text(self) -> Option<String> {
        match self {
            Loaded::Text(t) => Some(t),
            _ => None,
        }
    }
}

static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// How many saves and notices there have been, for `wait`.
static EVENTS: Mutex<u64> = Mutex::new(0);
static EVENT: std::sync::Condvar = std::sync::Condvar::new();
/// Files that didn't read and couldn't be moved aside: not to be written over.
static HELD: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
/// Files whose last save failed (its notice given).
static FAILING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Whether `text` holds what a file named `name` holds: JSON, and for the watchlists an object with its lists.
/// Files that aren't JSON (the curve's overlay list) aren't checked.
pub fn valid(name: &str, text: &str) -> bool {
    if !name.ends_with(".json") {
        return true;
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v) if name == "watchlists.json" => v.get("watchlists").is_some_and(Value::is_array),
        Ok(_) => true,
        Err(_) => false,
    }
}

/// Damaged files kept aside are deleted at start once they are this many days old.
pub const ASIDE_DAYS: i64 = 30;

/// A temporary file older than this (seconds) is a crash's leftover, not a save under way.
const TEMP_AGE: u64 = 60;

/// For a set-aside's file name (`<stem>-damaged-<YYYY-MM-DD-HHMMSS>[-n].<ext>`): the name of the file it was and the
/// date it was set aside. None for any other name.
pub fn aside_parts(name: &str) -> Option<(String, chrono::NaiveDate)> {
    let i = name.rfind("-damaged-")?;
    let (stem, rest) = (&name[..i], &name[i + "-damaged-".len()..]);
    let stamp = rest.get(..17)?;
    let when = chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d-%H%M%S").ok()?;
    let mut tail = &rest[17..];
    if let Some(t) = tail.strip_prefix('-') {
        let n = t.find('.').unwrap_or(t.len());
        if n == 0 || !t[..n].bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        tail = &t[n..];
    }
    if stem.is_empty() || !(tail.is_empty() || tail.starts_with('.')) {
        return None;
    }
    Some((format!("{stem}{tail}"), when.date()))
}

/// The damaged files kept aside in `dir`, by name.
pub fn set_asides(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| aside_parts(&e.file_name().to_string_lossy()).is_some())
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Deletes every damaged file kept aside in `dir` (Settings' Remove, after the person confirms); how many went.
pub fn remove_set_asides(dir: &Path) -> usize {
    set_asides(dir).iter().filter(|p| std::fs::remove_file(p).is_ok()).count()
}

/// "1 damaged file kept aside", "2 damaged files kept aside"; empty for none.
pub fn set_asides_text(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "1 damaged file kept aside".into(),
        n => format!("{n} damaged files kept aside"),
    }
}

/// Removes the set-asides of the file `path` other than `keep` (only the newest damaged copy is kept).
fn remove_older_asides(path: &Path, keep: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else { return };
    for p in set_asides(dir) {
        let same = p.file_name().and_then(|n| n.to_str()).and_then(aside_parts).is_some_and(|(of, _)| of == name);
        if same && p != keep {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Deletes the temporary files a crash left in `dir` (`.<name>.tmp` not written to for a minute).
pub fn clean_temp(dir: &Path) {
    let now = std::time::SystemTime::now();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with('.') && name.ends_with(".tmp") && name.len() >= ".x.tmp".len()) || !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|d| d.as_secs() >= TEMP_AGE);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// At start in a folder of user files: set-asides older than `ASIDE_DAYS` and crash-left temporary files go (also
/// in its `.sync-base`). `today`: the local date.
pub fn clean_folder(dir: &Path, today: chrono::NaiveDate) {
    for p in set_asides(dir) {
        let date = p.file_name().and_then(|n| n.to_str()).and_then(aside_parts).map(|(_, d)| d);
        if date.is_some_and(|d| (today - d).num_days() > ASIDE_DAYS) {
            let _ = std::fs::remove_file(p);
        }
    }
    clean_temp(dir);
    clean_temp(&crate::sync::base_dir(dir));
}

/// Folders cleaned since the app started (once each).
static CLEANED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// `clean_folder` once per folder per run, before its first read.
fn clean_once(dir: &Path) {
    let first = CLEANED.lock().unwrap().get_or_insert_with(HashSet::new).insert(dir.to_path_buf());
    if first {
        clean_folder(dir, local_now().date());
    }
}

/// Reads a user file. See the module notes for what happens to one that doesn't read.
pub fn load(path: &Path) -> Loaded {
    load_for_shell(path, false).0
}

/// `load`, for an app that can read its sync folder itself (`shell_restore`): when a synced file didn't read and the
/// core couldn't restore it, the answer also names the folder's file (`settings.json` for chart.json) for the app to
/// read and hand to `restore`, which gives the notice. Without `shell_restore` the notice is given here.
pub fn load_for_shell(path: &Path, shell_restore: bool) -> (Loaded, Option<&'static str>) {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        clean_once(d);
    }
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8(b).ok(),
        Err(e) if e.kind() == ErrorKind::NotFound => return (Loaded::Missing, None),
        Err(_) => None,
    };
    match text {
        Some(t) if t.trim().is_empty() => (Loaded::Missing, None),
        Some(t) if valid(name, &t) => (Loaded::Text(t), None),
        _ => damaged(path, shell_restore),
    }
}

/// Restores a damaged file (`load_for_shell` asked for it) from the sync folder's `copy` the app read, if it reads
/// and passes the checks; otherwise the file stays missing. Gives the notice either way.
pub fn restore(path: &Path, copy: Option<&str>) -> Loaded {
    let Some(kept) = ASKED.lock().unwrap().as_mut().and_then(|m| m.remove(path)) else { return Loaded::Missing };
    match copy.and_then(|c| restored_text(path, c)) {
        Some(t) if save(path, &t).is_ok() => {
            notice_restored(path, &kept);
            Loaded::Text(t)
        }
        _ => {
            forget_base(path);
            notice_aside(path, &kept);
            Loaded::Damaged(Some(kept))
        }
    }
}

/// The name a local file syncs under (sync.rs `FILES`; the ports keep settings.json as chart.json).
pub fn sync_name(local: &str) -> Option<&'static str> {
    crate::sync::FILES.iter().map(|f| f.0).find(|n| *n == local || crate::sync::local_name(n) == local)
}

/// The sync folder's `copy` as this device would keep it: None unless it reads and passes `valid`; this device's own
/// keys are left out (they go back to their defaults rather than take another device's).
fn restored_text(path: &Path, copy: &str) -> Option<String> {
    let local = path.file_name()?.to_str()?;
    let sname = sync_name(local)?;
    if copy.trim().is_empty() || !valid(local, copy) || !valid(sname, copy) {
        return None;
    }
    crate::sync::keep_local_only(copy, Some("{}"), crate::sync::local_only(sname)).ok()
}

/// The sync folder's copy of `path`, when sync is on here and the folder is one the core reads (sync.json in the
/// file's folder: Linux, Windows, Android with a plain path; CHARTIZER_SYNC / CHARTIZER_SYNC_DIR as sync_call.rs).
fn folder_copy(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let sname = sync_name(path.file_name()?.to_str()?)?;
    let st = crate::sync::SyncState::load(dir);
    if !(st.enabled || std::env::var("CHARTIZER_SYNC").is_ok_and(|v| v == "1")) {
        return None;
    }
    let env = std::env::var("CHARTIZER_SYNC_DIR").ok();
    let folder = st.folder_with(env.as_deref()).filter(|f| !f.starts_with("content://"))?;
    std::fs::read_to_string(Path::new(&folder).join(sname)).ok()
}

/// Forgets the file's sync base (`<dir>/.sync-base/<sync name>`), so the next pass merges rather than deletes.
fn forget_base(path: &Path) {
    if let (Some(dir), Some(sname)) = (path.parent(), path.file_name().and_then(|n| n.to_str()).and_then(sync_name)) {
        let _ = std::fs::remove_file(crate::sync::base_dir(dir).join(sname));
    }
}

/// `load`'s text, or None (missing or damaged).
pub fn read(path: &Path) -> Option<String> {
    load(path).text()
}

/// Files a sync wrote that the app doesn't show yet (`shown`), by path: what the app's memory comes from, and what the
/// sync wrote. A save meanwhile is merged with it, or the app's older copy would delete what the sync brought.
static UNREAD: Mutex<Option<std::collections::HashMap<PathBuf, (Option<String>, String)>>> = Mutex::new(None);

/// Each write of a sync the app doesn't show yet (`shown`): the file, its text before and after. A save doesn't touch it.
static BROUGHT: Mutex<Vec<(PathBuf, Option<String>, String)>> = Mutex::new(Vec::new());

/// The app has these files (by name; None: every one) in memory as they are now: what syncs changed in them since the
/// last call, in order, as their sync name and the text before and after.
pub fn shown(names: Option<&[String]>) -> Vec<(&'static str, Option<String>, String)> {
    taken(|p| names.is_none_or(|n| p.file_name().and_then(|f| f.to_str()).is_some_and(|f| n.iter().any(|x| x == f))))
}

/// `shown` for the files `names` of the folder `dir` alone.
pub fn shown_in(dir: &Path, names: &[String]) -> Vec<(&'static str, Option<String>, String)> {
    taken(|p| p.parent() == Some(dir) && names.iter().any(|n| p.ends_with(n)))
}

/// How many times syncs have written local files (`replace`).
pub fn replaced() -> u64 {
    REPLACED.load(std::sync::atomic::Ordering::Acquire)
}
static REPLACED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn taken(read: impl Fn(&Path) -> bool) -> Vec<(&'static str, Option<String>, String)> {
    if let Some(u) = UNREAD.lock().unwrap().as_mut() {
        u.retain(|p, _| !read(p));
    }
    let mut all = BROUGHT.lock().unwrap();
    let (out, left) = std::mem::take(&mut *all).into_iter().partition(|b| read(&b.0));
    *all = left;
    out.into_iter().filter_map(|(p, from, synced): (PathBuf, _, _)| Some((sync_name(p.file_name()?.to_str()?)?, from, synced))).collect()
}

/// A sync's write of a local file: `text` in the place of `was`, the text it was made from. False, and nothing
/// written, when the file has changed since; an error when it is there and can't be read.
pub fn replace(path: &Path, was: Option<&str>, text: &str) -> std::io::Result<bool> {
    let mut unread = UNREAD.lock().unwrap();
    let now = match std::fs::read_to_string(path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    // (A blank file is none, as in `load`.)
    let some = |t: Option<&str>| t.filter(|t| !t.trim().is_empty()).map(String::from);
    let was = some(was);
    if some(now.as_deref()) != was {
        return Ok(false);
    }
    crate::sync::write_atomic(path, text)?;
    let all = unread.get_or_insert_with(Default::default);
    let from = all.remove(path).map_or_else(|| was.clone(), |u| u.0);
    BROUGHT.lock().unwrap().push((path.to_path_buf(), was, text.to_string()));
    all.insert(path.to_path_buf(), (from, text.to_string()));
    REPLACED.fetch_add(1, std::sync::atomic::Ordering::Release);
    Ok(true)
}

/// Writes a user file whole (a temporary file renamed over it), making its folder if needed. Refused for a file
/// that didn't read and couldn't be moved aside.
pub fn save(path: &Path, text: &str) -> std::io::Result<()> {
    if HELD.lock().unwrap().as_ref().is_some_and(|h| h.contains(path)) {
        return Err(std::io::Error::other(format!("{} didn't read and couldn't be moved aside, so it is left as it is", file_name(path))));
    }
    let r = (|| {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        let mut unread = UNREAD.lock().unwrap();
        if let Some((from, synced)) = unread.as_mut().and_then(|u| u.get_mut(path)) {
            let name = path.file_name().and_then(|n| n.to_str()).and_then(sync_name).unwrap_or("");
            let both = crate::sync::rebased(name, from.as_deref(), synced, text).unwrap_or_else(|| text.into());
            crate::sync::write_atomic(path, &both)?;
            (*from, *synced) = (Some(text.into()), both);
            return Ok(());
        }
        crate::sync::write_atomic(path, text)
    })();
    // A failed save is told once (not at every later save that fails the same way), and again after one succeeds.
    let mut failing = FAILING.lock().unwrap();
    let failing = failing.get_or_insert_with(HashSet::new);
    match &r {
        Ok(()) => {
            failing.remove(path);
        }
        Err(e) => {
            if failing.insert(path.to_path_buf()) {
                notice(format!("Couldn't save {}: {e}", file_name(path)));
            }
        }
    }
    bump();
    r
}

/// The notices since the last call (files moved aside or held, saves that failed), for the app to show.
pub fn take_notices() -> Vec<String> {
    std::mem::take(&mut *NOTICES.lock().unwrap())
}

fn notice(text: String) {
    NOTICES.lock().unwrap().push(text);
    bump();
}

pub(crate) fn bump() {
    *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    EVENT.notify_all();
}

/// How many saves and notices there have been so far (`wait`'s count).
pub fn events() -> u64 {
    *EVENTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Blocks until a save or a notice comes after `since` (a count `events` or an earlier `wait` gave), or `timeout`
/// passes, and answers the count then (unchanged: nothing happened). The shells wait on it off their UI thread to show
/// the notices and to sync a local save, instead of checking every few seconds (`syncWait` over the C ABI).
pub fn wait(since: u64, timeout: std::time::Duration) -> u64 {
    let g = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    let (g, _) = EVENT.wait_timeout_while(g, timeout, |n| *n == since).unwrap_or_else(|e| e.into_inner());
    *g
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `<stem>-damaged-<YYYY-MM-DD-HHMMSS>[-n].<ext>` next to `path`, not taken yet.
pub fn aside_path(path: &Path, stamp: &str) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    loop {
        let suffix = if n == 1 { String::new() } else { format!("-{n}") };
        let p = path.with_file_name(format!("{stem}-damaged-{stamp}{suffix}{ext}"));
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// The local date and time now (the system's zone; UTC when it can't be told).
fn local_now() -> chrono::NaiveDateTime {
    use chrono::TimeZone;
    let secs = crate::unix_now() as i64;
    let now = chrono::DateTime::from_timestamp(secs, 0).unwrap_or_default();
    match iana_time_zone::get_timezone().ok().and_then(|z| z.parse::<chrono_tz::Tz>().ok()) {
        Some(tz) => tz.from_utc_datetime(&now.naive_utc()).naive_local(),
        None => now.naive_utc(),
    }
}

fn stamp() -> String {
    local_now().format("%Y-%m-%d-%H%M%S").to_string()
}

/// Damaged files whose sync copy the app was asked for (`load_for_shell`), and where each was moved.
static ASKED: Mutex<Option<std::collections::HashMap<PathBuf, PathBuf>>> = Mutex::new(None);

fn notice_aside(path: &Path, kept: &Path) {
    notice(format!("{} couldn't be read, so Chartizer started without it. The damaged file was kept as {} in the same folder.", file_name(path), file_name(kept)));
}

fn notice_restored(path: &Path, kept: &Path) {
    notice(format!("{} couldn't be read, so Chartizer restored it from your sync folder. The damaged file was kept as {} in the same folder.", file_name(path), file_name(kept)));
}

fn damaged(path: &Path, shell_restore: bool) -> (Loaded, Option<&'static str>) {
    let to = aside_path(path, &stamp());
    if let Err(e) = std::fs::rename(path, &to) {
        let mut held = HELD.lock().unwrap();
        if held.get_or_insert_with(HashSet::new).insert(path.to_path_buf()) {
            notice(format!("{} couldn't be read ({e}). Chartizer won't save over it until it is fixed or moved.", file_name(path)));
        }
        return (Loaded::Damaged(None), None);
    }
    remove_older_asides(path, &to);
    if let Some(t) = folder_copy(path).and_then(|c| restored_text(path, &c)) {
        if save(path, &t).is_ok() {
            notice_restored(path, &to);
            return (Loaded::Text(t), None);
        }
    }
    let sname = path.file_name().and_then(|n| n.to_str()).and_then(sync_name);
    if shell_restore {
        if let Some(s) = sname {
            ASKED.lock().unwrap().get_or_insert_with(Default::default).insert(path.to_path_buf(), to.clone());
            return (Loaded::Damaged(Some(to)), Some(s));
        }
    }
    forget_base(path);
    notice_aside(path, &to);
    (Loaded::Damaged(Some(to)), None)
}
