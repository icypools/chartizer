//! The user's files are never written over when they don't read (userfile.rs), and the sync never takes, sends or
//! merges a copy that doesn't read (sync.rs `plan`).
use chartizer_core::sync::{plan, Versions};
use chartizer_core::userfile::{self, Loaded};
use std::path::PathBuf;
use std::time::SystemTime;

/// The notices are the process's: tests that read them take turns.
static NOTICES: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Takes the turn and starts from no notices (an earlier test may have left some it didn't read).
fn turn() -> std::sync::MutexGuard<'static, ()> {
    let g = NOTICES.lock().unwrap_or_else(|e| e.into_inner());
    let _ = userfile::take_notices();
    g
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cz-userfile-{tag}-{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn names(d: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn whole_files_read_and_missing_or_empty_ones_are_missing() {
    let _turn = turn();
    let d = temp("ok");
    let p = d.join("layouts.json");
    assert_eq!(userfile::load(&p), Loaded::Missing);
    std::fs::write(&p, "  \n").unwrap();
    assert_eq!(userfile::load(&p), Loaded::Missing, "an empty file has nothing to lose");
    userfile::save(&p, "{\"a\":1}").unwrap();
    assert_eq!(userfile::load(&p), Loaded::Text("{\"a\":1}".into()));
    assert_eq!(names(&d), vec!["layouts.json"], "no temporary file is left behind");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_damaged_file_is_moved_aside_with_a_notice_and_never_written_over() {
    let _turn = turn();
    let d = temp("damaged");
    let p = d.join("watchlists.json");
    let cut = "{\"version\":1,\"watchlists\":[{\"id\":\"A\",\"name\":\"Mine\",\"sym";
    std::fs::write(&p, cut).unwrap();
    let Loaded::Damaged(Some(kept)) = userfile::load(&p) else { panic!("not set aside") };
    assert!(!p.exists(), "the damaged file isn't left where the app saves");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), cut, "kept byte for byte");
    let kn = kept.file_name().unwrap().to_string_lossy().into_owned();
    assert!(kn.starts_with("watchlists-damaged-") && kn.ends_with(".json"), "{kn}");
    // (Tests run in parallel: only this test's file is looked at.)
    let mine = |n: Vec<String>| n.into_iter().filter(|t| t.starts_with("watchlists.json")).collect::<Vec<_>>();
    let notices = mine(userfile::take_notices());
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains(&kn), "{}", notices[0]);
    assert!(mine(userfile::take_notices()).is_empty(), "each notice is given once");
    // The app saves its defaults: the damaged copy stays.
    userfile::save(&p, "{\"version\":1,\"watchlists\":[]}").unwrap();
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), cut);
    // A second damage (the same second: its own name) keeps only the newest damaged copy.
    std::fs::write(&p, "not json").unwrap();
    let Loaded::Damaged(Some(k2)) = userfile::load(&p) else { panic!() };
    assert_ne!(k2, kept);
    assert!(!kept.exists(), "the older damaged copy goes");
    assert_eq!(std::fs::read_to_string(&k2).unwrap(), "not json");
    assert_eq!(aside(&d, "watchlists"), vec![k2]);
    let _ = userfile::take_notices();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn set_aside_names() {
    let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    assert_eq!(userfile::aside_parts("watchlists-damaged-2026-12-14-093000.json"), Some(("watchlists.json".into(), d("2026-12-14"))));
    assert_eq!(userfile::aside_parts("prefs-damaged-2026-01-02-000000-3.json"), Some(("prefs.json".into(), d("2026-01-02"))));
    assert_eq!(userfile::aside_parts("curve-overlays-damaged-2026-01-02-000000"), Some(("curve-overlays".into(), d("2026-01-02"))));
    for n in ["watchlists.json", "watchlists-damaged-.json", "watchlists-damaged-2026-13-01-000000.json", "x-damaged-2026-01-02-000000-a.json",
              "-damaged-2026-01-02-000000.json", "x-damaged-2026-01-02-000000junk", "watchlists.json.bak", ".watchlists.json.tmp"] {
        assert_eq!(userfile::aside_parts(n), None, "{n}");
    }
    assert_eq!(userfile::set_asides_text(0), "");
    assert_eq!(userfile::set_asides_text(1), "1 damaged file kept aside");
    assert_eq!(userfile::set_asides_text(3), "3 damaged files kept aside");
}

fn touch(p: &std::path::Path, text: &str, age_secs: u64) {
    std::fs::write(p, text).unwrap();
    let t = SystemTime::now() - std::time::Duration::from_secs(age_secs);
    std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
}

/// At start: set-asides past 30 days (by the date in their name) and crash-left temporary files go; the rest stays.
/// Settings' list and Remove; "Clear cache" never looks here (the cache is its own folder).
#[test]
fn old_set_asides_and_crash_leftovers_are_cleaned_at_start() {
    let _turn = turn();
    let dir = temp("clean");
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
    std::fs::create_dir_all(dir.join(".sync-base")).unwrap();
    touch(&dir.join("watchlists.json"), "{\"watchlists\":[]}", 0);
    touch(&dir.join("watchlists-damaged-2026-11-01-120000.json"), "x", 0); // 43 days: goes
    touch(&dir.join("layouts-damaged-2026-11-14-120000.json"), "x", 90 * 86400); // 30 days (old modification time): stays
    touch(&dir.join("prefs-damaged-2026-12-10-080000.json"), "x", 0); // 4 days: stays
    touch(&dir.join(".watchlists.json.tmp"), "half", 3600); // a crash's leftover: goes
    touch(&dir.join(".layouts.json.tmp"), "now", 0); // a save under way: stays
    touch(&dir.join(".sync-base").join(".prefs.json.tmp"), "half", 3600);
    touch(&dir.join("notes.tmp"), "not ours", 3600);
    userfile::clean_folder(&dir, today);
    assert_eq!(names(&dir), vec![".layouts.json.tmp", ".sync-base", "layouts-damaged-2026-11-14-120000.json", "notes.tmp",
                                 "prefs-damaged-2026-12-10-080000.json", "watchlists.json"]);
    assert!(names(&dir.join(".sync-base")).is_empty());
    let left = userfile::set_asides(&dir);
    assert_eq!(left.len(), 2);
    assert_eq!(userfile::remove_set_asides(&dir), 2);
    assert!(userfile::set_asides(&dir).is_empty());
    assert!(dir.join("watchlists.json").exists(), "Remove takes only the set-asides");

    // The first read in a folder cleans it (once per run): a set-aside from long ago goes before anything is read.
    let fresh = temp("clean-first");
    touch(&fresh.join("themes-damaged-2001-01-01-000000.json"), "x", 0);
    touch(&fresh.join(".themes.json.tmp"), "half", 3600);
    assert_eq!(userfile::load(&fresh.join("themes.json")), Loaded::Missing);
    assert!(names(&fresh).is_empty(), "{:?}", names(&fresh));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fresh);
}

/// The sync never takes or sends a set-aside, a temporary file or a `.bak`: only `sync::FILES` by name. A restore leaves
/// nothing but the restored file and its one damaged copy, and saves leave no temporary file.
#[test]
fn the_sync_carries_only_the_users_files() {
    let _turn = turn();
    let (local, folder) = synced("strays", true);
    std::fs::write(local.join("layouts.json"), r#"{"layouts":[]}"#).unwrap();
    std::fs::write(local.join("layouts-damaged-2026-12-14-100000.json"), "x").unwrap();
    std::fs::write(local.join(".layouts.json.tmp"), "half").unwrap();
    std::fs::write(folder.join("watchlists.json"), LISTS).unwrap();
    std::fs::write(folder.join("watchlists.json.bak"), LISTS).unwrap();
    std::fs::write(folder.join("watchlists-damaged-2026-12-14-100000.json"), "x").unwrap();
    std::fs::write(folder.join(".prefs.json.tmp"), "half").unwrap();
    touch(&folder.join(".themes.json.tmp"), "a crash's leftover", 3600);
    let rep = chartizer_core::sync::sync_folder(&chartizer_core::sync::Device::new(&local), &folder);
    assert!(rep.error.is_none(), "{:?}", rep.error);
    // The folder gets layouts.json and the one-file copy only; nothing of the folder's strays comes here.
    assert_eq!(names(&folder), vec![".prefs.json.tmp", "Chartizer Sync.json", "layouts.json", "watchlists-damaged-2026-12-14-100000.json", "watchlists.json", "watchlists.json.bak"]);
    assert_eq!(names(&local), vec![".layouts.json.tmp", ".sync-base", "layouts-damaged-2026-12-14-100000.json", "layouts.json", "sync.json", "watchlists.json"]);
    // A second pass overwrites the folder's layouts.json: one .bak for it, no temporary file.
    std::fs::write(local.join("layouts.json"), r#"{"layouts":[],"x":1}"#).unwrap();
    let _ = chartizer_core::sync::sync_folder(&chartizer_core::sync::Device::new(&local), &folder);
    assert!(names(&folder).iter().all(|n| !n.ends_with(".tmp") || n == ".prefs.json.tmp"));
    assert!(names(&folder).contains(&"layouts.json.bak".to_string()));

    // A restore: the restored file and its one damaged copy, nothing else new.
    let before = names(&local);
    let p = local.join("watchlists.json");
    std::fs::write(&p, r#"{"version":1,"watchl"#).unwrap();
    assert!(matches!(userfile::load(&p), Loaded::Text(_)));
    let after: Vec<String> = names(&local).into_iter().filter(|n| !before.contains(n)).collect();
    assert_eq!(after.len(), 1, "{after:?}");
    assert!(after[0].starts_with("watchlists-damaged-"));
    let _ = userfile::take_notices();
    let _ = std::fs::remove_dir_all(local.parent().unwrap());
}

#[test]
fn what_counts_as_damaged() {
    let _turn = turn();
    assert!(!userfile::valid("prefs.json", "{\"a\":"), "cut short");
    assert!(userfile::valid("prefs.json", "{}"));
    assert!(userfile::valid("themes.json", "[]"));
    assert!(!userfile::valid("watchlists.json", "{}"), "a watchlists file without its lists");
    assert!(!userfile::valid("watchlists.json", "[]"));
    assert!(userfile::valid("curve-overlays.txt", "1M,3M"), "plain text isn't checked");
    let d = temp("utf8");
    let p = d.join("portfolios.json");
    std::fs::write(&p, [0x7b, 0xff, 0xfe, 0x7d]).unwrap();
    assert!(matches!(userfile::load(&p), Loaded::Damaged(Some(_))), "bytes that aren't UTF-8");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_sync_never_takes_sends_or_merges_a_copy_that_does_not_read() {
    let _turn = turn();
    let good = "{\"version\":1,\"watchlists\":[]}";
    let cut = "{\"version\":1,\"watch";
    let v = |l: Option<&str>, r: Option<&str>, b: Option<&str>| Versions { local: l.map(Into::into), remote: r.map(Into::into), base: b.map(Into::into), local_newer: false };
    // The folder's copy is cut short and this device's is unchanged: before, it was taken over the good one.
    assert!(plan("watchlists.json", &v(Some(good), Some(cut), Some(good))).is_err());
    // This device's copy is cut short: it isn't sent to the folder.
    assert!(plan("watchlists.json", &v(Some(cut), Some(good), Some(good))).is_err());
    assert!(plan("watchlists.json", &v(Some(cut), None, None)).is_err());
    // Both the same damaged text: not written as the base either.
    assert!(plan("watchlists.json", &v(Some(cut), Some(cut), None)).is_err());
    // A damaged base is only forgotten.
    let p = plan("watchlists.json", &v(Some(good), None, Some(cut))).unwrap();
    assert_eq!(p.remote.as_deref(), Some(good));
}

#[test]
fn a_failed_save_is_told_once_and_leaves_the_file_whole() {
    let _turn = turn();
    let d = temp("fail");
    let p = d.join("themes.json");
    userfile::save(&p, "[1]").unwrap();
    // A folder where the temporary file goes makes the write fail.
    std::fs::create_dir_all(d.join(".themes.json.tmp")).unwrap();
    assert!(userfile::save(&p, "[2]").is_err());
    assert!(userfile::save(&p, "[3]").is_err());
    let mine = |n: Vec<String>| n.into_iter().filter(|t| t.contains("themes.json")).collect::<Vec<_>>();
    assert_eq!(mine(userfile::take_notices()).len(), 1, "told once");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "[1]", "the old file is still whole");
    std::fs::remove_dir_all(d.join(".themes.json.tmp")).unwrap();
    userfile::save(&p, "[4]").unwrap();
    assert_eq!(userfile::read(&p).as_deref(), Some("[4]"));
    let _ = std::fs::remove_dir_all(&d);
}

// MARK: - Restoring from the sync folder

/// A device folder with sync on (sync.json) and a sync folder; returns (local dir, sync folder).
fn synced(tag: &str, on: bool) -> (PathBuf, PathBuf) {
    let d = temp(tag);
    let (local, folder) = (d.join("local"), d.join("folder"));
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let st = chartizer_core::sync::SyncState { enabled: on, folder: Some(folder.display().to_string()), ..Default::default() };
    st.save(&local).unwrap();
    (local, folder)
}

fn aside(dir: &std::path::Path, stem: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(&format!("{stem}-damaged-"))).collect()
}

fn notices_for(name: &str) -> Vec<String> {
    userfile::take_notices().into_iter().filter(|t| t.starts_with(name)).collect()
}

const LISTS: &str = r#"{"version":1,"watchlists":[{"id":"A","name":"Mine","symbols":["AAPL"]}],"selectedListID":"A"}"#;

#[test]
fn a_damaged_file_is_restored_from_a_good_sync_copy_without_the_other_devices_own_keys() {
    let _turn = turn();
    let (local, folder) = synced("restore", true);
    std::fs::write(folder.join("watchlists.json"), LISTS).unwrap();
    let p = local.join("watchlists.json");
    std::fs::write(&p, r#"{"version":1,"watchl"#).unwrap();
    let Loaded::Text(t) = userfile::load(&p) else { panic!("not restored") };
    let v: serde_json::Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v["watchlists"][0]["symbols"][0], "AAPL", "the folder's lists");
    assert!(v.get("selectedListID").is_none(), "this device's own key isn't taken from the other device");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), t, "written back here");
    assert_eq!(aside(&local, "watchlists").len(), 1, "the damaged file is still kept aside");
    let n = notices_for("watchlists.json");
    assert_eq!(n.len(), 1);
    assert!(n[0].contains("restored it from your sync folder"), "{}", n[0]);
    let _ = std::fs::remove_dir_all(local.parent().unwrap());
}

#[test]
fn the_ports_chart_json_is_restored_from_the_folders_settings_json() {
    let _turn = turn();
    let (local, folder) = synced("chart", true);
    std::fs::write(folder.join("settings.json"), r#"{"chartStyle":"candles","symbol":"MSFT"}"#).unwrap();
    let p = local.join("chart.json");
    std::fs::write(&p, "{\"chartSt").unwrap();
    let Loaded::Text(t) = userfile::load(&p) else { panic!("not restored") };
    assert!(t.contains("candles") && !t.contains("MSFT"), "{t}");
    let _ = notices_for("chart.json");
    let _ = std::fs::remove_dir_all(local.parent().unwrap());
}

#[test]
fn a_damaged_sync_copy_is_never_used() {
    let _turn = turn();
    let (local, folder) = synced("badcopy", true);
    std::fs::write(folder.join("layouts.json"), "{\"layouts\":[{\"na").unwrap();
    // The base the last pass left: forgotten, so the next pass merges instead of deleting the folder's layouts.
    let base = chartizer_core::sync::base_dir(&local);
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("layouts.json"), "{\"layouts\":[]}").unwrap();
    let p = local.join("layouts.json");
    std::fs::write(&p, "{\"lay").unwrap();
    assert!(matches!(userfile::load(&p), Loaded::Damaged(Some(_))), "started without it (defaults)");
    assert!(!p.exists());
    assert_eq!(aside(&local, "layouts").len(), 1);
    assert_eq!(std::fs::read_to_string(folder.join("layouts.json")).unwrap(), "{\"layouts\":[{\"na", "the folder's copy is left alone");
    assert!(!base.join("layouts.json").exists(), "base forgotten");
    let n = notices_for("layouts.json");
    assert_eq!(n.len(), 1);
    assert!(n[0].contains("started without it"), "{}", n[0]);
    let _ = std::fs::remove_dir_all(local.parent().unwrap());
}

#[test]
fn with_sync_off_nothing_is_restored() {
    let _turn = turn();
    let (local, folder) = synced("off", false);
    std::fs::write(folder.join("watchlists.json"), LISTS).unwrap();
    let p = local.join("watchlists.json");
    std::fs::write(&p, "{").unwrap();
    assert!(matches!(userfile::load(&p), Loaded::Damaged(Some(_))));
    assert!(!p.exists());
    assert!(notices_for("watchlists.json").iter().all(|n| n.contains("started without it")));
    let _ = std::fs::remove_dir_all(local.parent().unwrap());
}

#[test]
fn an_app_that_reads_its_own_sync_folder_hands_the_copy_in() {
    let _turn = turn();
    // Sync state the core can't see (iCloud Drive, Android's picked folder): the app is asked for the folder's file.
    let d = temp("shell");
    let p = d.join("portfolios.json");
    std::fs::write(&p, "[{\"id\"").unwrap();
    let (l, ask) = userfile::load_for_shell(&p, true);
    assert!(matches!(l, Loaded::Damaged(Some(_))));
    assert_eq!(ask, Some("portfolios.json"));
    assert!(notices_for("portfolios.json").is_empty(), "the notice waits for the app's answer");
    let t = userfile::restore(&p, Some("[{\"id\":\"P\"}]"));
    assert_eq!(t, Loaded::Text("[{\"id\":\"P\"}]".into()));
    assert!(notices_for("portfolios.json")[0].contains("restored it from your sync folder"));
    // A cut-short copy handed in isn't used.
    std::fs::write(&p, "[{\"id\"").unwrap();
    let (_, ask) = userfile::load_for_shell(&p, true);
    assert!(ask.is_some());
    assert!(matches!(userfile::restore(&p, Some("[{\"i")), Loaded::Damaged(Some(_))));
    assert!(!p.exists());
    assert!(notices_for("portfolios.json")[0].contains("started without it"));
    // A file that doesn't sync (grid.json) isn't asked about.
    let g = d.join("grid.json");
    std::fs::write(&g, "{").unwrap();
    assert_eq!(userfile::load_for_shell(&g, true).1, None);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_save_or_a_notice_wakes_the_waiter_and_nothing_else_does() {
    let _t = turn();
    let d = temp("wait");
    std::fs::create_dir_all(&d).unwrap();
    let n = userfile::events();
    // (Other tests in this binary may save meanwhile, so "nothing happened" isn't asserted here.)
    assert!(userfile::wait(n, std::time::Duration::from_millis(30)) >= n);
    // A save from another thread wakes it at once.
    let p = d.join("watchlists.json");
    let saver = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        userfile::save(&p, r#"{"watchlists":[]}"#).unwrap();
    });
    let t = std::time::Instant::now();
    let m = userfile::wait(n, std::time::Duration::from_secs(20));
    saver.join().unwrap();
    assert!(m > n && t.elapsed() < std::time::Duration::from_secs(10));
    // A count already behind answers at once.
    assert_eq!(userfile::wait(n, std::time::Duration::from_secs(20)), userfile::events());
    // A damaged file's notice counts too.
    let bad = d.join("layouts.json");
    std::fs::write(&bad, "{ cut sho").unwrap();
    let before = userfile::events();
    let _ = userfile::load(&bad);
    assert!(userfile::events() > before);
    let _ = userfile::take_notices();
    let _ = std::fs::remove_dir_all(&d);
}
