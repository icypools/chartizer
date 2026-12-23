//! The person's own files (watchlists, layouts, portfolios, saved strategies, themes, preferences, the charts' settings
//! and the open windows), held here once for every app: read when first asked for, changed under one lock and saved by
//! the same call, so no app keeps, passes back or saves a copy. An app says where they are once (`open`), draws what the
//! core answers, and is told which ones changed (`take_changed`), whoever changed them: a person, an agent or a sync.
//!
//! - An edit (`edit`, `put`) is on disk when it returns (userfile.rs: whole or not at all). What moves with every
//!   scroll or zoom goes through `put_soon`: in memory at once, on disk when nothing moved for `QUIET`, or at `flush`
//!   (an app going to the background or quitting).
//! - A sync writes the files itself (`userfile::replace`). The next read here takes what it wrote; an edit made in the
//!   same moment is merged with it by `userfile::save`, and read back as merged.

use crate::userfile;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a view (`put_soon`) rests before it is written.
pub const QUIET: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Doc {
    Watchlists,
    Layouts,
    Portfolios,
    Strategies,
    Themes,
    Prefs,
    /// The charts' settings: settings.json on the Mac and iPhone, chart.json elsewhere.
    Settings,
    /// The open windows and their charts: windows.json on the Mac and iPhone, grid.json elsewhere.
    Windows,
}

impl Doc {
    pub const ALL: [Doc; 8] = [Doc::Watchlists, Doc::Layouts, Doc::Portfolios, Doc::Strategies, Doc::Themes, Doc::Prefs, Doc::Settings, Doc::Windows];

    /// Its name in the calls, and in `take_changed`.
    pub fn name(self) -> &'static str {
        match self {
            Doc::Watchlists => "watchlists",
            Doc::Layouts => "layouts",
            Doc::Portfolios => "portfolios",
            Doc::Strategies => "strategies",
            Doc::Themes => "themes",
            Doc::Prefs => "prefs",
            Doc::Settings => "settings",
            Doc::Windows => "windows",
        }
    }

    pub fn from_name(s: &str) -> Option<Doc> {
        Doc::ALL.into_iter().find(|d| d.name() == s)
    }

    /// Its file. `own_names`: the Mac and iPhone, whose files had these names first.
    pub fn file(self, own_names: bool) -> &'static str {
        match self {
            Doc::Watchlists => "watchlists.json",
            Doc::Layouts => "layouts.json",
            Doc::Portfolios => "portfolios.json",
            Doc::Strategies => "strategies.json",
            Doc::Themes => "themes.json",
            Doc::Prefs => "prefs.json",
            Doc::Settings if own_names => "settings.json",
            Doc::Settings => "chart.json",
            Doc::Windows if own_names => "windows.json",
            Doc::Windows => "grid.json",
        }
    }
}

/// What a sync brought to a file: its sync name, the text before and after (`userfile::shown`).
pub type Brought = (&'static str, Option<String>, String);

/// How often the preferences changed since `open`, and how often as a whole (a sync, an undo, a reset, an agent) rather
/// than by a setting of the person's own: what every chart holds itself up to date by (session.rs `take_prefs`).
static PREFS: (AtomicU64, AtomicU64) = (AtomicU64::new(0), AtomicU64::new(0));

pub fn prefs_turn() -> (u64, u64) {
    (PREFS.0.load(Ordering::Acquire), PREFS.1.load(Ordering::Acquire))
}

/// The files of one folder.
pub struct Docs {
    dir: PathBuf,
    own_names: bool,
    texts: BTreeMap<Doc, String>,
    changed: BTreeSet<Doc>,
    /// Views not on disk yet, and when the last one came.
    waiting: BTreeSet<Doc>,
    moved: Option<Instant>,
    /// The syncs' writes there had been at the last look (`userfile::replaced`).
    synced: u64,
    brought: Vec<Brought>,
}

impl Docs {
    pub fn new(dir: &Path, own_names: bool) -> Docs {
        Docs { dir: dir.into(), own_names, texts: BTreeMap::new(), changed: BTreeSet::new(), waiting: BTreeSet::new(), moved: None, synced: userfile::replaced(), brought: vec![] }
    }

    fn path(&self, d: Doc) -> PathBuf {
        self.dir.join(d.file(self.own_names))
    }

    /// Takes what syncs wrote since the last look.
    fn look(&mut self) {
        let n = userfile::replaced();
        if n == self.synced {
            return;
        }
        self.synced = n;
        // A view that waits is saved first, so it is merged with what came instead of lost under it.
        self.flush();
        for d in Doc::ALL {
            let name = [d.file(self.own_names).to_string()];
            let came: Vec<Brought> = userfile::shown_in(&self.dir, &name);
            if came.is_empty() {
                continue;
            }
            self.brought.extend(came);
            let now = userfile::read(&self.path(d)).unwrap_or_default();
            if self.texts.insert(d, now.clone()).is_none_or(|was| was != now) {
                self.told(d);
                if d == Doc::Prefs {
                    PREFS.1.fetch_add(1, Ordering::Release);
                }
            }
        }
    }

    fn told(&mut self, d: Doc) {
        self.changed.insert(d);
        if d == Doc::Prefs {
            PREFS.0.fetch_add(1, Ordering::Release);
        }
    }

    /// The file's text; empty when there is none.
    pub fn text(&mut self, d: Doc) -> String {
        self.look();
        let path = self.path(d);
        self.texts.entry(d).or_insert_with(|| userfile::read(&path).unwrap_or_default()).clone()
    }

    /// Whether `text` was new.
    pub fn put(&mut self, d: Doc, text: String) -> bool {
        if self.text(d) == text {
            return false;
        }
        self.waiting.remove(&d);
        let _ = userfile::save(&self.path(d), &text);
        self.texts.insert(d, text);
        self.told(d);
        true
    }

    /// `text` stands for the file until something changes it; by itself it isn't written.
    pub fn stand_in(&mut self, d: Doc, text: String) {
        self.texts.insert(d, text);
        self.told(d);
    }

    /// `put`, written once nothing moved for `QUIET`. No app is told: it is the view on its own screen.
    pub fn put_soon(&mut self, d: Doc, text: String) {
        if self.text(d) != text {
            self.texts.insert(d, text);
            self.waiting.insert(d);
            self.moved = Some(Instant::now());
        }
    }

    /// Writes the views that wait.
    pub fn flush(&mut self) {
        for d in std::mem::take(&mut self.waiting) {
            let _ = userfile::save(&self.path(d), &self.texts[&d]);
        }
        self.moved = None;
    }

    /// Writes them when they have rested; how long until they have (None: nothing waits).
    fn rest(&mut self) -> Option<Duration> {
        let left = QUIET.saturating_sub(self.moved?.elapsed());
        if left.is_zero() {
            self.flush();
            return None;
        }
        Some(left)
    }

    /// The files whose text changed since the last call.
    pub fn take_changed(&mut self) -> Vec<Doc> {
        self.look();
        std::mem::take(&mut self.changed).into_iter().collect()
    }

    pub fn take_brought(&mut self) -> Vec<Brought> {
        self.look();
        std::mem::take(&mut self.brought)
    }
}

static HELD: Mutex<Option<Docs>> = Mutex::new(None);

fn held<R>(f: impl FnOnce(&mut Docs) -> R) -> Option<R> {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}

/// Once, before anything else: the folder the app keeps the person's files in.
pub fn open(dir: &Path, own_names: bool) {
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Docs::new(dir, own_names));
    whole_prefs();
}

/// The preferences are other ones altogether (`PREFS`).
pub fn whole_prefs() {
    PREFS.1.fetch_add(1, Ordering::Release);
    PREFS.0.fetch_add(1, Ordering::Release);
}

/// The folder given to `open`.
pub fn dir() -> Option<PathBuf> {
    held(|h| h.dir.clone())
}

/// Whether the files have the Mac's and iPhone's names.
pub fn own_names() -> bool {
    held(|h| h.own_names).unwrap_or(false)
}

/// The file was written beside this module (a damaged one restored): it is read again.
pub fn reread(d: Doc) {
    held(|h| {
        h.texts.remove(&d);
        h.told(d);
    });
}

pub fn text(d: Doc) -> String {
    held(|h| h.text(d)).unwrap_or_default()
}

pub fn put(d: Doc, text: String) -> bool {
    held(|h| h.put(d, text)).unwrap_or(false)
}

pub fn stand_in(d: Doc, text: String) {
    held(|h| h.stand_in(d, text));
}

/// Changes a file: `f` gets its text and answers the new one (None: as it was) and what the caller wants of it. Nothing
/// else reads or changes the files meanwhile, so `f` must not call this module.
pub fn edit<R>(d: Doc, f: impl FnOnce(&str) -> (Option<String>, R)) -> R {
    let mut f = Some(f);
    let done = held(|h| {
        let (new, r) = f.take().map(|f| f(&h.text(d)))?;
        if let Some(t) = new {
            h.put(d, t);
        }
        Some(r)
    });
    match (done.flatten(), f) {
        (Some(r), _) => r,
        // (No folder yet: nothing to change, and nothing is kept.)
        (None, Some(f)) => f("").1,
        (None, None) => unreachable!("an edit that ran has its answer"),
    }
}

pub fn put_soon(d: Doc, text: String) {
    let first = held(|h| {
        let idle = h.moved.is_none();
        h.put_soon(d, text);
        idle && h.moved.is_some()
    });
    if first == Some(true) {
        std::thread::spawn(|| {
            while let Some(left) = held(Docs::rest).flatten() {
                std::thread::sleep(left);
            }
        });
    }
}

pub fn flush() {
    held(Docs::flush);
}

pub fn take_changed() -> Vec<Doc> {
    held(Docs::take_changed).unwrap_or_default()
}

/// What syncs brought since the last call, for the undo steps already kept.
pub fn take_brought() -> Vec<Brought> {
    held(Docs::take_brought).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file replaced by one test (`userfile::replaced` counts them for the whole process) is no news to another.
    static ALONE: Mutex<()> = Mutex::new(());

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cz-docs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn file(dir: &Path, name: &str) -> String {
        std::fs::read_to_string(dir.join(name)).unwrap()
    }

    #[test]
    fn an_edit_is_on_disk_and_told_once() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("edit");
        std::fs::write(dir.join("layouts.json"), r#"{"a":1}"#).unwrap();
        let mut d = Docs::new(&dir, false);
        assert_eq!((d.text(Doc::Layouts).as_str(), d.text(Doc::Prefs).as_str()), (r#"{"a":1}"#, ""));
        assert!(d.take_changed().is_empty(), "reading changes nothing");
        assert!(!d.put(Doc::Layouts, r#"{"a":1}"#.into()));
        assert!(d.put(Doc::Layouts, r#"{"a":2}"#.into()));
        assert_eq!(file(&dir, "layouts.json"), r#"{"a":2}"#);
        assert_eq!((d.take_changed(), d.take_changed()), (vec![Doc::Layouts], vec![]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_view_waits_and_a_flush_writes_it() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("view");
        let mut d = Docs::new(&dir, true);
        d.put_soon(Doc::Settings, r#"{"zoom":{"0|w":8}}"#.into());
        assert_eq!(d.text(Doc::Settings), r#"{"zoom":{"0|w":8}}"#);
        assert!(!dir.join("settings.json").exists() && d.rest().is_some());
        d.flush();
        assert_eq!((file(&dir, "settings.json").as_str(), d.rest()), (r#"{"zoom":{"0|w":8}}"#, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_sync_writes_is_taken_and_an_edit_keeps_it() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("sync");
        let path = dir.join("prefs.json");
        std::fs::write(&path, r#"{"a":1}"#).unwrap();
        let mut d = Docs::new(&dir, false);
        assert_eq!(d.text(Doc::Prefs), r#"{"a":1}"#);
        assert!(userfile::replace(&path, Some(r#"{"a":1}"#), r#"{"a":1,"b":2}"#).unwrap());
        assert_eq!(d.text(Doc::Prefs), r#"{"a":1,"b":2}"#);
        assert_eq!(d.take_changed(), vec![Doc::Prefs]);
        assert_eq!(d.take_brought(), vec![("prefs.json", Some(r#"{"a":1}"#.to_string()), r#"{"a":1,"b":2}"#.to_string())]);
        // A view that hadn't been written when another device's change came: both stay.
        d.put_soon(Doc::Prefs, r#"{"a":3,"b":2}"#.into());
        assert!(userfile::replace(&path, Some(r#"{"a":1,"b":2}"#), r#"{"a":1,"b":2,"c":4}"#).unwrap());
        let both: serde_json::Value = serde_json::from_str(&d.text(Doc::Prefs)).unwrap();
        assert_eq!(both, serde_json::json!({"a": 3, "b": 2, "c": 4}));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&file(&dir, "prefs.json")).unwrap(), both);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_document_has_one_name_and_one_file() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        for own in [false, true] {
            let files: BTreeSet<&str> = Doc::ALL.iter().map(|d| d.file(own)).collect();
            assert_eq!(files.len(), Doc::ALL.len());
        }
        assert!(Doc::ALL.iter().all(|d| Doc::from_name(d.name()) == Some(*d)));
        assert_eq!(Doc::from_name("junk"), None);
    }
}
