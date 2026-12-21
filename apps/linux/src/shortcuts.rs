//! The Keyboard Shortcuts window (Ctrl+?, and in the main menu): the Mac's shortcuts, with Ctrl for ⌘.

use gtk::prelude::*;

const GROUPS: &[(&str, &[(&str, &str)])] = &[
    ("General", &[("<Control>n", "New Window"), ("<Control>t", "New Tab"), ("<Control>z", "Undo"), ("<Control><Shift>z", "Redo"), ("<Control>comma", "Settings"), ("<Control>question", "Keyboard shortcuts")]),
    ("Chart", &[("<Control>k", "Symbol search (or start typing on the chart)"), ("<Control><Shift>k", "Compare symbol"), ("<Control>slash", "Indicators"), ("<Control>s", "Save the layout"), ("Escape", "Stop drawing, clear the selection"), ("Delete", "Delete the selected drawing or series")]),
    ("Panels", &[("<Control>e", "Financials"), ("<Control>o", "Options")]),
];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let mut xml = String::from(r#"<interface><object class="GtkShortcutsWindow" id="w"><property name="modal">1</property><child><object class="GtkShortcutsSection"><property name="section-name">main</property>"#);
    for (title, items) in GROUPS {
        xml.push_str(&format!(r#"<child><object class="GtkShortcutsGroup"><property name="title">{}</property>"#, esc(title)));
        for (accel, label) in *items {
            xml.push_str(&format!(r#"<child><object class="GtkShortcutsShortcut"><property name="accelerator">{}</property><property name="title">{}</property></object></child>"#, esc(accel), esc(label)));
        }
        xml.push_str("</object></child>");
    }
    xml.push_str("</object></child></object></interface>");
    let w: gtk::ShortcutsWindow = gtk::Builder::from_string(&xml).object("w").expect("shortcuts window");
    w.set_transient_for(Some(parent));
    w
}
