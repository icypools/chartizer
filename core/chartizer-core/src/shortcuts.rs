//! The keyboard shortcuts of the desktop apps: one table for the keys that work and the ones the apps list.

use crate::words::w;
use serde_json::{json, Value};

/// Where a shortcut works: anywhere in the window, on the watchlist, on the chart, in the symbol search.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    Window,
    List,
    Chart,
    Search,
}

pub struct Shortcut {
    /// What it runs: an item of `windowRun`, on the list and in the search of `listRun`.
    pub id: &'static str,
    /// "mod" is ⌘ on the Mac, Ctrl elsewhere; more than one combination works after the first, which is the one shown.
    pub keys: &'static [&'static str],
    /// Its name in words.rs.
    pub name: &'static str,
    pub at: At,
}

const fn key(id: &'static str, keys: &'static [&'static str], name: &'static str, at: At) -> Shortcut {
    Shortcut { id, keys, name, at }
}

/// The groups in the order they are listed, each with its name in words.rs.
pub const GROUPS: &[(&str, &[Shortcut])] = &[
    ("general", &[
        key("newWindow", &["mod+n"], "newWindow", At::Window),
        key("newTab", &["mod+t"], "newTab", At::Window),
        // (The system's own on the Mac.)
        key("closeTab", &["mod+w"], "closeTab", At::Window),
        key("undo", &["mod+z"], "undo", At::Window),
        key("redo", &["mod+shift+z", "mod+y"], "redo", At::Window),
        key("settings", &["mod+,"], "settings", At::Window),
        key("shortcuts", &["mod+?"], "keyboardShortcuts", At::Window),
    ]),
    ("chart", &[
        key("search", &["mod+k"], "searchKey", At::Window),
        key("compare", &["mod+shift+k"], "compareSymbol", At::Window),
        key("indicators", &["mod+/"], "indicators", At::Window),
        key("compare", &["mod+return"], "searchCompareKey", At::Search),
        key("reload", &["mod+r"], "reload", At::Window),
        key("save", &["mod+s"], "saveTheLayout", At::Window),
        key("stopDrawing", &["escape"], "stopDrawing", At::Chart),
        key("deleteDrawing", &["delete", "backspace"], "deleteSelected", At::Chart),
    ]),
    ("watchlist", &[
        key("previousSymbol", &["up"], "previousSymbol", At::List),
        key("nextSymbol", &["down"], "nextSymbol", At::List),
        key("flag", &["alt+return"], "flagKey", At::List),
        key("add", &["alt+return"], "searchAddKey", At::Search),
        key("removeRow", &["mod+backspace"], "removeRowKey", At::List),
    ]),
    ("panels", &[
        key("financials", &["mod+e"], "financials", At::Window),
        key("options", &["mod+o"], "options", At::Window),
        key("screener", &["mod+shift+s"], "screener", At::Window),
    ]),
];

fn every() -> impl Iterator<Item = &'static Shortcut> {
    GROUPS.iter().flat_map(|g| g.1)
}

/// The keys of what runs from anywhere in the window, which its menus show.
pub fn keys(id: &str) -> &'static [&'static str] {
    every().find(|s| s.id == id && s.at == At::Window).map_or(&[], |s| s.keys)
}

/// What keys pressed at a place ("mod+shift+k") run there. `held`: they stay down, which only steps from one to the next
/// go on with; `typing`: in a text field, which has an undo of its own and takes the keys a chart would.
pub fn pressed(at: At, keys: &str, held: bool, typing: bool) -> Option<&'static str> {
    let s = every().find(|s| s.at == at && s.keys.contains(&keys))?;
    let steps = matches!(s.id, "undo" | "redo" | "previousSymbol" | "nextSymbol");
    let own = at == At::Chart || matches!(s.id, "undo" | "redo");
    ((steps || !held) && !(own && typing)).then_some(s.id)
}

/// What `keys` gives, as a menu shows it.
pub fn text(id: &str) -> String {
    every().find(|s| s.id == id && s.at == At::Window).map_or(String::new(), shown)
}

/// "⇧⌘Z" on the Mac, "Ctrl+Shift+Z" elsewhere (Windows' own habit for Redo is Ctrl+Y).
fn shown(s: &Shortcut) -> String {
    let (mac, windows) = (cfg!(target_vendor = "apple"), cfg!(windows));
    let Some(k) = (if windows && s.id == "redo" { s.keys.last() } else { s.keys.first() }) else { return String::new() };
    let mut parts: Vec<&str> = k.split('+').collect();
    if mac {
        parts.sort_by_key(|p| match *p { "alt" => 0, "shift" => 1, "mod" => 2, _ => 3 });
    }
    let one = |p: &str| match (p, mac) {
        ("mod", true) => "⌘".to_string(),
        ("mod", false) => "Ctrl".into(),
        ("shift", true) => "⇧".into(),
        ("alt", true) => "⌥".into(),
        ("return", true) => "↩".into(),
        ("return", false) if windows => "Enter".into(),
        ("escape", _) => "Esc".into(),
        ("up", _) => "↑".into(),
        ("down", _) => "↓".into(),
        ("backspace", true) => "⌫".into(),
        (p, _) => p[..1].to_uppercase() + &p[1..],
    };
    parts.into_iter().map(one).collect::<Vec<_>>().join(if mac { "" } else { "+" })
}

/// `{"groups": [{"title", "items": [{"id", "keys", "text" (as a menu shows it), "label", "at": "window" | "list" | "chart" |
/// "search"}]}]}`.
pub fn all() -> Value {
    json!({"groups": GROUPS.iter().map(|(title, items)| json!({
        "title": w(title),
        "items": items.iter().map(|s| json!({"id": s.id, "keys": s.keys, "text": shown(s), "label": w(s.name), "at": format!("{:?}", s.at).to_lowercase()})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>()})
}

/// `pressed` as the apps ask: {"at","keys","held"?,"typing"?} → {"id"} or {}.
pub fn asked(v: &Value) -> Value {
    let at = [At::Window, At::List, At::Chart, At::Search].into_iter().find(|a| v["at"] == format!("{a:?}").to_lowercase().as_str());
    match at.and_then(|at| pressed(at, v["keys"].as_str().unwrap_or(""), v["held"] == true, v["typing"] == true)) {
        Some(id) => json!({"id": id}),
        None => json!({}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_does_one_thing_at_a_place() {
        let mut seen = std::collections::HashSet::new();
        for s in every() {
            for k in s.keys {
                assert!(seen.insert((format!("{:?}", s.at), *k)), "{k} twice");
            }
        }
        assert_eq!(keys("redo")[0], "mod+shift+z");
        assert_eq!(text("redo"), if cfg!(target_vendor = "apple") { "⇧⌘Z" } else if cfg!(windows) { "Ctrl+Y" } else { "Ctrl+Shift+Z" });
        assert_eq!(all()["groups"][1]["items"][0]["label"], w("searchKey"));
        assert_eq!(all()["groups"][1]["items"][3]["at"], "search");
    }

    #[test]
    fn a_key_runs_what_it_is_for_where_it_is_pressed() {
        assert_eq!(pressed(At::List, "alt+return", false, false), Some("flag"));
        assert_eq!(pressed(At::Search, "alt+return", false, true), Some("add"));
        assert_eq!(pressed(At::Window, "alt+return", false, false), None);
        // Held down: from row to row, but one flag and one row removed.
        assert_eq!(pressed(At::List, "down", true, false), Some("nextSymbol"));
        assert_eq!(pressed(At::List, "alt+return", true, false), None);
        assert_eq!(pressed(At::List, "mod+backspace", true, false), None);
        assert_eq!(pressed(At::Window, "mod+z", false, true), None);
        assert_eq!(pressed(At::Window, "mod+k", false, true), Some("search"));
        assert_eq!(asked(&json!({"at": "chart", "keys": "escape"})), json!({"id": "stopDrawing"}));
        assert_eq!(asked(&json!({"at": "chart", "keys": "x"})), json!({}));
        for k in ["backspace", "delete"] {
            assert_eq!(pressed(At::Chart, k, false, false), Some("deleteDrawing"));
            assert_eq!(pressed(At::Chart, k, false, true), None);
        }
    }
}
