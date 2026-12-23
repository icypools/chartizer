//! The person's files (`chartizer_core::docs`) behind the calls: a call that is about a file reads it here and what it
//! changes is saved here, so an app neither holds a file nor passes one.
//!
//! - `{"fn":"open","dir","cacheDir"?,"ownNames"?,"demo"?,"syncPlace"?,"readsPlace"?,"clock12"?,"phone"?}`: once, before anything else. The
//!   folder with the files (`ownNames`: the Mac's and iPhone's names for two of them), and what follows from what they
//!   hold: the feed picks, the brokers' order, the themes and portfolios the charts draw from; the settings sync begins.
//!   `demo`: generated bars and prices, no network. `syncPlace`: the shared folder until another is picked. `readsPlace`:
//!   only the app can read shared places. `clock12`: the device writes times on a 12-hour clock. `phone`: a
//!   watchlist's rows say in full what they are. The answer's "restore"
//!   {"place","names"} are files here that didn't read and that place has: the app gives each back with `restore`
//!   {"name","text"?}.
//!   Debug hooks (CI's captures): CHARTIZER_PREFS (an object of prefs.json's keys), CHARTIZER_FIN_TAB, CHARTIZER_CURVE_OVERLAYS and CHARTIZER_THEME_DEMO (a sample
//!   theme of one's own, picked) stand in the files for this run without being written; CHARTIZER_WATCHLIST_OPS ([edit, …]) is
//!   saved.
//! - `{"fn":"changed"}` → {"changed": [names]}: the files that changed since the last call, whoever changed them; the app
//!   asks again for what it shows of them.
//! - `{"fn":"flush"}`: a view that waits to be saved is written now (the app goes to the background or quits).

use chartizer_core::docs::{self, Doc};
use chartizer_core::session::Session;
use serde_json::{json, Value};
use std::path::Path;

/// The files a call reads, by the key its code reads them under. `true`: what it answers under that key is the file's
/// new text.
fn files_of(f: &str) -> &'static [(&'static str, Doc, bool)] {
    use Doc::*;
    match f {
        "listView" | "listMenu" | "listRun" => &[("file", Watchlists, false), ("prefs", Prefs, false)],
        "searchView" | "searchChoice" | "feedMenu" => &[("file", Watchlists, false)],
        "portfolioDo" => &[("file", Portfolios, true), ("lists", Watchlists, false)],
        "screenerDo" => &[("prefs", Prefs, true), ("lists", Watchlists, false)],
        "optionsDo" => &[("strategies", Strategies, true), ("prefs", Prefs, true)],
        "prefsEdit" | "flagEdit" => &[("prefs", Prefs, true)],
        "feedPick" => &[("prefs", Prefs, true)],
        "flags" => &[("prefs", Prefs, false)],
        _ => &[],
    }
}

/// The windows' desks that read one of these files.
pub(crate) fn desks_of(files: &[&str]) -> Vec<&'static str> {
    let reads = |f: &str| files_of(f).iter().any(|(_, d, _)| files.contains(&d.name()));
    [("options", "optionsDo"), ("portfolios", "portfolioDo"), ("screener", "screenerDo")].into_iter().filter(|(_, f)| reads(f)).map(|(page, _)| page).collect()
}

/// Runs `answer` on `v` with the files it is about, and saves what it changed of them. A text the caller gave stands, and
/// what comes of it is the caller's.
pub(crate) fn with_files(v: &Value, answer: impl FnOnce(&Value) -> Value) -> Value {
    let files = files_of(v["fn"].as_str().unwrap_or(""));
    if docs::dir().is_none() {
        return answer(v);
    }
    let mut q = v.clone();
    let ours: Vec<&(&str, Doc, bool)> = files.iter().filter(|(k, ..)| v[*k].is_null()).collect();
    for (k, d, _) in &ours {
        q[*k] = json!(docs::text(*d));
    }
    if q["demo"].is_null() {
        q["demo"] = json!(crate::demo());
    }
    crate::effects::fill(v["fn"].as_str().unwrap_or(""), v, &mut q);
    let mut r = answer(&q);
    let mut new = false;
    for (k, d, gives) in ours {
        if !*gives || r[*k].is_null() {
            continue;
        }
        new |= match r.as_object_mut().and_then(|o| o.remove(*k)) {
            Some(Value::String(t)) => put(*d, t),
            // Keys of prefs.json to set (null: to remove).
            Some(keys @ Value::Object(_)) if *d == Doc::Prefs => set_prefs(&keys),
            _ => false,
        };
    }
    if new {
        r["was"] = json!(true);
    }
    r
}

/// AI control's and undo's state (`state.<key>`), and what their changes name them.
const STATE: [(&str, Doc); 6] =
    [("watchlists", Doc::Watchlists), ("layouts", Doc::Layouts), ("portfolios", Doc::Portfolios), ("strategies", Doc::Strategies), ("themes", Doc::Themes), ("prefsFile", Doc::Prefs)];

/// `with_files` for AI control and the edit history: every file goes in with the state, and what a command changed is
/// saved and named in `changes.files`.
pub(crate) fn with_state(mut s: Option<&mut Session>, req: &Value, run: impl FnOnce(Option<&mut Session>, &Value) -> Value) -> Value {
    if docs::dir().is_none() {
        return run(s, req);
    }
    let was = s.as_deref_mut().map(|s| {
        s.take_prefs();
        s.prefs.clone()
    });
    let ours: Vec<(&str, Doc)> = STATE.into_iter().filter(|(k, _)| req["state"][*k].is_null()).collect();
    let mut q = req.clone();
    if !q["state"].is_object() {
        q["state"] = json!({});
    }
    for (k, d) in ours.iter().filter(|k| k.0 != "themes") {
        q["state"][*k] = json!(docs::text(*d));
    }
    let mut r = run(s.as_deref_mut(), &q);
    let mut names = vec![];
    let mut none = serde_json::Map::new();
    let ch = r["changes"].as_object_mut().unwrap_or(&mut none);
    for (k, d) in ours {
        if let Some(Value::String(t)) = ch.remove(k) {
            put(d, t);
            if d == Doc::Prefs {
                docs::whole_prefs();
            }
            names.push(d.name());
        }
    }
    if !names.is_empty() {
        ch.insert("files".into(), json!(names));
    }
    if let Some((s, was)) = s.zip(was) {
        s.keep_prefs(&was);
        s.take_prefs();
    }
    r
}

/// Saves a file's new text and does what follows from it.
pub(crate) fn put(d: Doc, text: String) -> bool {
    change(d, |_| Some(text))
}

/// Changes a file (`docs::edit`: `f` gives its new text, or None) and does what follows; false: it is as it was.
pub(crate) fn change(d: Doc, f: impl FnOnce(&str) -> Option<String>) -> bool {
    let was = docs::edit(d, |t| match f(t).filter(|n| n != t) {
        Some(n) => (Some(n), Some(t.to_string())),
        None => (None, None),
    });
    if let Some(was) = &was {
        crate::windows::turned(d.name());
        follow(d, was);
        chartizer_data::stream::poke();
    }
    was.is_some()
}

/// What follows from a chart's step that may have changed the preferences (session.rs `keep_prefs` saves them itself);
/// `turn`: `docs::prefs_turn` before it.
pub(crate) fn kept(turn: (u64, u64)) {
    if turn != docs::prefs_turn() {
        crate::windows::turned(Doc::Prefs.name());
        follow(Doc::Prefs, "");
        chartizer_data::stream::poke();
    }
}

/// Sets keys of prefs.json (null: back to the default).
pub(crate) fn set_prefs(keys: &Value) -> bool {
    change(Doc::Prefs, |t| Some(chartizer_core::prefs::edit(t, keys)))
}

/// Sets keys of settings.json.
pub(crate) fn set_settings(keys: &Value) -> bool {
    change(Doc::Settings, |t| Some(chartizer_core::ui_state::overlay_settings(t, keys)))
}

/// What the core keeps of a file, and what the other files say of it, takes its new text (`was`: the one before).
fn follow(d: Doc, was: &str) {
    match d {
        Doc::Prefs => {
            let t = docs::text(d);
            crate::look::follow(false);
            crate::serve::follow();
            chartizer_data::crypto::load_feeds(&t);
            chartizer_data::broker::take_order(&t);
            crate::windows::streams();
            let picks = |t: &str| chartizer_core::prefs::values(t, &["crypto.feeds", "index.feeds"]);
            if !was.is_empty() && picks(was) != picks(&t) {
                crate::windows::reload();
            }
        }
        Doc::Watchlists => crate::windows::streams(),
        Doc::Portfolios => crate::effects::portfolios(was, &docs::text(d)),
        Doc::Themes => {
            chartizer_core::theme::set_custom(chartizer_core::theme::CustomThemes::parse(&docs::text(d)));
            crate::look::follow(true);
        }
        _ => {}
    }
}

fn open(v: &Value) -> Value {
    let Some(dir) = v["dir"].as_str().filter(|d| !d.is_empty()) else { return json!({"error": "dir is missing"}) };
    if let Some(c) = v["cacheDir"].as_str() {
        chartizer_data::net::set_cache_dir(c);
    }
    crate::DEMO.store(v["demo"] == true, std::sync::atomic::Ordering::Relaxed);
    crate::PHONE.store(v["phone"] == true, std::sync::atomic::Ordering::Relaxed);
    chartizer_core::chart::CLOCK12.store(v["clock12"] == true, std::sync::atomic::Ordering::Relaxed);
    docs::open(Path::new(dir), v["ownNames"] == true);
    // The lists a first start shows are kept from then on (their ids too).
    docs::edit(Doc::Watchlists, |t| (t.is_empty().then(|| chartizer_core::watchlist::WatchlistFile::stored(t).to_json()), ()));
    let hook = |name: &str| std::env::var(name).ok().filter(|t| !t.is_empty());
    let prefs = |keys: &Value| docs::stand_in(Doc::Prefs, chartizer_core::prefs::edit(&docs::text(Doc::Prefs), keys));
    let parsed = |name: &str| hook(name).and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(p) = parsed("CHARTIZER_PREFS") {
        prefs(&p);
    }
    for (name, key) in [("CHARTIZER_FIN_TAB", "fin.tab"), ("CHARTIZER_CURVE_OVERLAYS", "curve.overlays")] {
        if let Some(t) = hook(name) {
            prefs(&json!({key: t}));
        }
    }
    [Doc::Prefs, Doc::Themes, Doc::Portfolios].into_iter().for_each(|d| follow(d, &docs::text(d)));
    if hook("CHARTIZER_THEME_DEMO").is_some() {
        crate::look::stand_in_demo();
    }
    for op in parsed("CHARTIZER_WATCHLIST_OPS").iter().filter_map(Value::as_array).flatten() {
        crate::effects::lists(op);
    }
    let _ = docs::take_changed();
    if crate::demo() && v["syncDemo"].is_null() {
        return json!({});
    }
    let restore = crate::sync_call::open(v);
    crate::watch::sync();
    if restore.is_null() { json!({}) } else { json!({"restore": restore}) }
}

/// The names of the files that changed since the last call.
pub(crate) fn changed() -> Vec<&'static str> {
    // (A sync wrote them itself: what follows from their text is still to do.)
    let brought = docs::take_brought();
    let changed = docs::take_changed();
    if !brought.is_empty() {
        for d in &changed {
            let was = brought.iter().find(|b| chartizer_core::userfile::sync_name(d.file(docs::own_names())) == Some(b.0)).and_then(|b| b.1.clone());
            follow(*d, &was.unwrap_or_default());
        }
        crate::control::synced(&brought);
        crate::windows::came(&changed);
    }
    changed.iter().map(|d| d.name()).collect()
}

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    Some(match v["fn"].as_str().unwrap_or("") {
        "open" => open(v),
        "changed" => json!({"changed": changed()}),
        "restore" => {
            crate::watch::restore(v["name"].as_str().unwrap_or(""), v["text"].as_str());
            json!({})
        }
        "flush" => {
            crate::windows::note_all();
            json!({})
        }
        _ => return None,
    })
}
