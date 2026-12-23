//! The person's files (`chartizer_core::docs`) behind the calls: a call that is about a file reads it here and what it
//! changes is saved here, so an app neither holds a file nor passes one.
//!
//! - `{"fn":"open","dir","cacheDir"?,"ownNames"?,"demo"?}`: once, before anything else. The folder with the files
//!   (`ownNames`: the Mac's and iPhone's names for two of them), and what follows from what they hold: the feed picks, the
//!   brokers' order, the themes and portfolios the charts draw from. `demo`: generated bars and prices, no network.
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
        "listView" | "listStep" | "listMenu" => &[("file", Watchlists, false), ("prefs", Prefs, false)],
        "listRun" | "searchView" | "searchChoice" | "feedMenu" => &[("file", Watchlists, false)],
        "listApply" => &[("file", Watchlists, true)],
        "portfolioDo" => &[("file", Portfolios, true), ("lists", Watchlists, false)],
        "screenerDo" => &[("prefs", Prefs, true), ("lists", Watchlists, false)],
        "optionsDo" => &[("strategies", Strategies, true), ("prefs", Prefs, true)],
        "prefsEdit" | "flagEdit" => &[("prefs", Prefs, true)],
        "prefsValues" | "flags" => &[("prefs", Prefs, false)],
        _ if f.starts_with("theme") => &[("file", Themes, true)],
        _ => &[],
    }
}

/// Runs `answer` on `v` with the files it is about, and saves what it changed of them. A text the caller gave stands, and
/// what comes of it is the caller's.
pub(crate) fn with_files(v: &Value, answer: impl FnOnce(&Value) -> Value) -> Value {
    let files = files_of(v["fn"].as_str().unwrap_or("").trim_start_matches("swift."));
    if files.is_empty() || docs::dir().is_none() {
        return answer(v);
    }
    let mut q = v.clone();
    let ours: Vec<&(&str, Doc, bool)> = files.iter().filter(|(k, ..)| v[*k].is_null()).collect();
    for (k, d, _) in &ours {
        q[*k] = json!(docs::text(*d));
    }
    let mut r = answer(&q);
    for (k, d, gives) in ours {
        if !*gives || r[*k].is_null() {
            continue;
        }
        match r.as_object_mut().and_then(|o| o.remove(*k)) {
            Some(Value::String(t)) => _ = put(*d, t),
            // Keys of prefs.json to set (null: to remove).
            Some(keys @ Value::Object(_)) if *d == Doc::Prefs => _ = set_prefs(&keys),
            _ => {}
        }
    }
    r
}

/// AI control's and undo's state (`state.<key>`), and what their changes name them.
const STATE: [(&str, Doc); 6] =
    [("watchlists", Doc::Watchlists), ("layouts", Doc::Layouts), ("portfolios", Doc::Portfolios), ("strategies", Doc::Strategies), ("themes", Doc::Themes), ("prefsFile", Doc::Prefs)];

/// `with_files` for AI control and the edit history: every file goes in with the state, and what a command changed is
/// saved and named in `changes.files`.
pub(crate) fn with_state(mut s: Option<&mut Session>, req: &Value, run: impl FnOnce(Option<&mut Session>, &Value) -> Value) -> Value {
    let Some(dir) = docs::dir() else { return run(s, req) };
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
    if q["state"]["localDir"].is_null() {
        q["state"]["localDir"] = json!(dir);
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
    let new = docs::put(d, text);
    if new {
        follow(d);
        chartizer_data::stream::poke();
    }
    new
}

/// Sets keys of prefs.json (null: back to the default).
pub(crate) fn set_prefs(keys: &Value) -> bool {
    let new = docs::edit(Doc::Prefs, |t| {
        let n = chartizer_core::prefs::edit(t, keys);
        let new = n != t;
        (new.then_some(n), new)
    });
    if new {
        follow(Doc::Prefs);
        chartizer_data::stream::poke();
    }
    new
}

/// What the core keeps of a file takes its new text.
fn follow(d: Doc) {
    match d {
        Doc::Prefs => {
            let t = docs::text(d);
            chartizer_data::crypto::load_feeds(&t);
            chartizer_data::broker::take_order(&t);
            crate::windows::streams();
        }
        Doc::Watchlists => crate::windows::streams(),
        Doc::Portfolios => chartizer_data::set_portfolios(&chartizer_core::portfolios::PortfoliosFile::parse(&docs::text(d))),
        Doc::Themes => chartizer_core::theme::set_custom(chartizer_core::theme::CustomThemes::parse(&docs::text(d))),
        _ => {}
    }
}

fn open(v: &Value) -> Value {
    let Some(dir) = v["dir"].as_str().filter(|d| !d.is_empty()) else { return json!({"error": "dir is missing"}) };
    if let Some(c) = v["cacheDir"].as_str() {
        chartizer_data::net::set_cache_dir(c);
    }
    crate::DEMO.store(v["demo"] == true, std::sync::atomic::Ordering::Relaxed);
    docs::open(Path::new(dir), v["ownNames"] == true);
    // The lists a first start shows are kept from then on (their ids too).
    docs::edit(Doc::Watchlists, |t| (t.is_empty().then(|| chartizer_core::watchlist::WatchlistFile::stored(t).to_json()), ()));
    let _ = docs::take_changed();
    [Doc::Prefs, Doc::Themes, Doc::Portfolios].into_iter().for_each(follow);
    json!({})
}

/// The names of the files that changed since the last call.
pub(crate) fn changed() -> Vec<&'static str> {
    // (A sync wrote them itself: what follows from their text is still to do.)
    let brought = docs::take_brought();
    let changed = docs::take_changed();
    if !brought.is_empty() {
        changed.iter().for_each(|d| follow(*d));
        crate::control::synced(&brought);
        crate::windows::came(&changed);
    }
    changed.iter().map(|d| d.name()).collect()
}

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    Some(match v["fn"].as_str().unwrap_or("").trim_start_matches("swift.") {
        "open" => open(v),
        "changed" => json!({"changed": changed()}),
        "flush" => {
            crate::windows::note_all();
            docs::flush();
            json!({})
        }
        _ => return None,
    })
}
