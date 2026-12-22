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
        ("reload", &["mod+r"], "reload"),
        ("saveLayout", &["mod+s"], "saveTheLayout"),
        ("stopDrawing", &["escape"], "stopDrawing"),
        ("delete", &["delete"], "deleteSelected"),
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

/// `{"groups": [{"title", "items": [{"id", "keys", "label"}]}]}`.
pub fn all() -> Value {
    json!({"groups": GROUPS.iter().map(|(title, items)| json!({
        "title": w(title),
        "items": items.iter().map(|(id, keys, name)| json!({"id": id, "keys": keys, "label": w(name)})).collect::<Vec<_>>(),
    })).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_does_one_thing() {
        let mut seen = std::collections::HashSet::new();
        for k in GROUPS.iter().flat_map(|g| g.1).flat_map(|s| s.1) {
            assert!(seen.insert(*k), "{k} twice");
        }
        assert_eq!(keys("redo")[0], "mod+shift+z");
        assert_eq!(all()["groups"][1]["items"][0]["label"], w("searchKey"));
    }
}
