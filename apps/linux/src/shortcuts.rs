//! The Keyboard Shortcuts window (Ctrl+?, and in the main menu): the Mac's shortcuts, with Ctrl for ⌘.

use gtk::prelude::*;

/// Group, then each shortcut's accelerator and what it does (keys of words.rs).
const GROUPS: &[(&str, &[(&str, &str)])] = &[
    ("general", &[("<Control>n", "newWindow"), ("<Control>t", "newTab"), ("<Control>z", "undo"), ("<Control><Shift>z", "redo"), ("<Control>comma", "settings"), ("<Control>question", "keyboardShortcuts")]),
    ("chart", &[("<Control>k", "searchKey"), ("<Control><Shift>k", "compareSymbol"), ("<Control>slash", "indicators"), ("<Control>s", "saveTheLayout"), ("Escape", "stopDrawing"), ("Delete", "deleteSelected")]),
    ("panels", &[("<Control>e", "financials"), ("<Control>o", "options"), ("<Control><Shift>s", "screener")]),
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let mut xml = String::from(r#"<interface><object class="GtkShortcutsWindow" id="w"><property name="modal">1</property><child><object class="GtkShortcutsSection"><property name="section-name">main</property>"#);
    for (title, items) in GROUPS {
        xml.push_str(&format!(r#"<child><object class="GtkShortcutsGroup"><property name="title">{}</property>"#, esc(crate::w(title))));
        for (accel, label) in *items {
            xml.push_str(&format!(r#"<child><object class="GtkShortcutsShortcut"><property name="accelerator">{}</property><property name="title">{}</property></object></child>"#, esc(accel), esc(crate::w(label))));
        }
        xml.push_str("</object></child>");
    }
    xml.push_str("</object></child></object></interface>");
    let w: gtk::ShortcutsWindow = gtk::Builder::from_string(&xml).object("w").expect("shortcuts window");
    w.set_transient_for(Some(parent));
    w
}
