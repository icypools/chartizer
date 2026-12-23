//! What a step on a page does beside its own answer, done here: another symbol or a portfolio on the window's chart, a
//! list edited, a flag set, a section folded. A call names its window ("window", or a desk named after one); without one
//! the window in front last is meant. What is left in the answer is the app's: "ask" (a name to ask for first, then the
//! same `listRun` with "name"), "confirm", "panel", "close", "done", "problem", "row", and "open" (the phones go to the chart).

use crate::charts::with;
use crate::{docs_call, load, windows};
use chartizer_core::docs::{self, Doc};
use chartizer_core::lock;
use chartizer_core::watchlist::{self, WatchlistFile};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The windows whose Portfolios page opens on a new one next: a watchlist menu's "New Portfolio…".
static NEW: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn window(v: &Value) -> Option<String> {
    let named = [&v["window"], &v["desk"]].into_iter().filter_map(Value::as_str).find(|id| windows::number(id) > 0);
    named.map(String::from).or_else(|| windows::target(&json!({})))
}

/// What a page's question is about, where it doesn't say: the window's active chart ("chart": another of its charts), as
/// a phone's page when the window has no more room than that. A watchlist menu's item is told the symbol it shows
/// ("charted"), the options and portfolios open on it.
pub(crate) fn fill(name: &str, v: &Value, q: &mut Value) {
    let now = || with(windows::chart_state(&window(v)?)?.0, |s| s.command(&json!({"cmd": "portfolio"}))["now"].take());
    if matches!(name, "finView" | "finCard" | "optionsDo") && v["phone"].is_null() {
        q["phone"] = json!(window(v).is_none_or(|w| windows::narrow(&w)) && crate::phone());
    }
    match name {
        "finView" | "finCard" | "curveView" | "feedMenu" | "feedPick" if v["symbol"].is_null() => {
            let chart = v["chart"].as_u64().map(|c| c as usize).or_else(|| windows::chart_state(&window(v)?).map(|s| s.0));
            q["symbol"] = json!(chart.and_then(|c| with(c, |s| s.symbol.clone())));
        }
        "listRun" if v["charted"].is_null() => q["charted"] = now().unwrap_or_default()["symbol"].take(),
        // (The phones have no menu bar for them.)
        "listMenu" if v["menu"] == "lists" && matches!(chartizer_core::platform(v), "ios" | "android") => {
            let undo = windows::undo_now();
            (q["undo"], q["redo"]) = (json!(undo.0), json!(undo.1));
        }
        "optionsDo" | "portfolioDo" if v["op"] == "open" && v["symbol"].is_null() => {
            if let (Some(Value::Object(now)), Some(q)) = (now(), q.as_object_mut()) {
                q.extend(now);
            }
            if name == "portfolioDo" {
                q["new"] = json!(window(v).is_some_and(|w| lock(&NEW).remove(&w)));
            }
        }
        _ => {}
    }
}

/// Edits the watchlists (`WatchlistFile::apply`); false: as they were.
pub(crate) fn lists(op: &Value) -> bool {
    docs_call::change(Doc::Watchlists, |t| {
        let mut l = WatchlistFile::stored(t);
        l.apply(op).then(|| l.to_json())
    })
}

fn chart(win: &str, symbol: &Value) {
    if let Some(s) = symbol.as_str().filter(|s| !s.trim().is_empty()) {
        windows::edit(win, &json!({"op": "symbol", "symbol": s}));
    }
}

/// A change of the portfolios (portfolios.rs `follow`) on every chart.
pub(crate) fn portfolios(old: &str, new: &str) {
    use chartizer_core::portfolios::{follow, PortfoliosFile};
    let (old, new) = (PortfoliosFile::parse(old), PortfoliosFile::parse(new));
    chartizer_data::set_portfolios(&new);
    let r = follow(&old, &new, &docs::text(Doc::Layouts));
    if let Some(t) = r["layouts"].as_str() {
        docs_call::put(Doc::Layouts, t.into());
    }
    lists(&r["listEdit"]);
    if r["chart"].is_object() {
        windows::charts().into_iter().for_each(|c| portfolio(c, &r["chart"]));
    }
}

/// `Session` "portfolio" on a chart, and the load it asks for.
fn portfolio(id: usize, v: &Value) {
    let mut q = v.clone();
    q["cmd"] = json!("portfolio");
    let Some(r) = with(id, |s| s.command(&q)) else { return };
    match r["load"].as_str() {
        Some(to) if with(id, |s| s.symbol != to) == Some(true) => windows::show_symbol(id, to),
        Some(_) => _ = load::again(id, false),
        None => {}
    }
    if r["compares"] == true {
        windows::touched(id, false, false);
    }
}

/// Folds or unfolds a section of a list (`to`: how; without it the other way).
pub(crate) fn fold(list: &str, section: &str, to: Option<bool>) {
    const KEY: &str = "watchlist.collapsed";
    docs_call::set_prefs(&json!({KEY: watchlist::set_collapsed(list, section, to, &chartizer_core::texts(&docs::pref(KEY)))}));
}

fn list_run(win: Option<&str>, v: &Value, r: &mut Value) -> bool {
    if r["ask"].is_object() {
        let Some(name) = v["name"].as_str().map(str::trim) else {
            r.as_object_mut().map(|o| o.remove("edit"));
            return false;
        };
        if name.is_empty() {
            *r = json!({});
            return false;
        }
        r["edit"]["name"] = json!(name);
        r["ask"] = Value::Null;
    }
    let mut take = |k: &str| r.as_object_mut().and_then(|o| o.remove(k)).unwrap_or_default();
    let (edit, flag, folded, compare, show, new) = (take("edit"), take("flag"), take("toggle"), take("compare"), take("show"), take("new"));
    let mut edited = edit.is_object() && lists(&edit);
    if flag.is_object() {
        edited |= docs_call::change(Doc::Prefs, |t| chartizer_core::flags::edit(t, &flag).ok());
    }
    if let Some(s) = folded.as_str() {
        let f = WatchlistFile::stored(&docs::text(Doc::Watchlists));
        fold(v["list"].as_str().unwrap_or(&f.current().id), s, None);
    }
    let Some(win) = win else { return edited };
    if new == true {
        lock(&NEW).insert(win.into());
    }
    if compare.is_string() {
        if let Some((c, _)) = windows::chart_state(win) {
            let problem = windows::command(c, &json!({"cmd": "addCompare", "symbol": compare})).unwrap_or_default()["problem"].take();
            if problem.is_string() {
                *r = json!({"problem": problem});
            }
        }
    }
    chart(win, if show.is_string() { &show } else { &r["open"] });
    edited
}

/// Does what `r`, the answer of `name` to `v`, says beside the page's own view, and takes it out.
pub(crate) fn of(name: &str, v: &Value, r: &mut Value) {
    if !r.is_object() {
        return;
    }
    let win = window(v);
    // ("was": a file or the option strategy changed.)
    let mut edited = r.as_object_mut().and_then(|o| o.remove("was")).is_some();
    if name == "listRun" {
        edited |= list_run(win.as_deref(), v, r);
    }
    if matches!(name, "optionsDo" | "portfolioDo" | "screenerDo" | "feedPick") {
        let mut take = |k: &str| r.as_object_mut().and_then(|o| o.remove(k)).unwrap_or_default();
        let (edit, symbol, shown) = (take("listEdit"), take("chartSymbol"), take("chart"));
        edited |= edit.is_object() && lists(&edit);
        if let Some(win) = &win {
            chart(win, &symbol);
            if shown.is_object() {
                if let Some((c, _)) = windows::chart_state(win) {
                    portfolio(c, &json!({"chart": shown}));
                }
                r["open"] = shown["symbol"].clone();
            }
        }
    }
    if let Some(win) = win.filter(|_| edited) {
        windows::edited(&win);
    }
}
