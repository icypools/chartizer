//! The keyboard shortcuts of the desktop apps: one table for the keys that work and the ones the apps list.

use crate::words::w;
use serde_json::{json, Value};

/// Groups in the order they are listed: (id, keys, its name in words.rs). "mod" is ⌘ on the Mac, Ctrl elsewhere; more
/// than one combination works after the first, which is the one shown.
pub const GROUPS: &[(&str, &[(&str, &[&str], &str)])] = &[
    ("general", &[
        ("newWindow", &["mod+n"], "newWindow"),
        ("newTab", &["mod+t"], "newTab"),
        ("undo", &["mod+z"], "undo"),
        ("redo", &["mod+shift+z", "mod+y"], "redo"),
        ("settings", &["mod+,"], "settings"),
        ("shortcuts", &["mod+?"], "keyboardShortcuts"),
    ]),
    ("chart", &[
        ("search", &["mod+k"], "searchKey"),
        ("compare", &["mod+shift+k"], "compareSymbol"),
        ("indicators", &["mod+/"], "indicators"),
        ("searchCompare", &["mod+return"], "searchCompareKey"),
        ("reload", &["mod+r"], "reload"),
        ("saveLayout", &["mod+s"], "saveTheLayout"),
        ("stopDrawing", &["escape"], "stopDrawing"),
        ("delete", &["delete", "backspace"], "deleteSelected"),
    ]),
    ("watchlist", &[
        ("previousSymbol", &["up"], "previousSymbol"),
        ("nextSymbol", &["down"], "nextSymbol"),
        ("flag", &["alt+return"], "flagKey"),
        ("searchAdd", &["alt+return"], "searchAddKey"),
        ("removeRow", &["mod+backspace"], "removeRowKey"),
    ]),
    ("panels", &[
        ("financials", &["mod+e"], "financials"),
        ("options", &["mod+o"], "options"),
        ("screener", &["mod+shift+s"], "screener"),
    ]),
];

/// A shortcut's keys.
pub fn keys(id: &str) -> &'static [&'static str] {
    GROUPS.iter().flat_map(|g| g.1).find(|s| s.0 == id).map_or(&[], |s| s.1)
}

/// A shortcut as a menu shows it: "⇧⌘Z" on the Mac, "Ctrl+Shift+Z" elsewhere (Windows' own habit for Redo is Ctrl+Y).
pub fn text(id: &str) -> String {
    let k = keys(id);
    let (mac, windows) = (cfg!(target_vendor = "apple"), cfg!(windows));
    let Some(k) = (if windows && id == "redo" { k.last() } else { k.first() }) else { return String::new() };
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

/// `{"groups": [{"title", "items": [{"id", "keys", "text" (as a menu shows it), "label"}]}]}`.
pub fn all() -> Value {
    json!({"groups": GROUPS.iter().map(|(title, items)| json!({
        "title": w(title),
        "items": items.iter().map(|(id, keys, name)| json!({"id": id, "keys": keys, "text": text(id), "label": w(name)})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_does_one_thing() {
        let mut seen = std::collections::HashSet::new();
        // (In the search field Alt+Return adds, on the list it flags.)
        for k in GROUPS.iter().flat_map(|g| g.1).filter(|s| s.0 != "searchAdd").flat_map(|s| s.1) {
            assert!(seen.insert(*k), "{k} twice");
        }
        assert_eq!(keys("redo")[0], "mod+shift+z");
        assert_eq!(text("redo"), if cfg!(target_vendor = "apple") { "⇧⌘Z" } else if cfg!(windows) { "Ctrl+Y" } else { "Ctrl+Shift+Z" });
        assert_eq!(all()["groups"][1]["items"][0]["label"], w("searchKey"));
    }
}
