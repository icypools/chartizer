//! The Keyboard Shortcuts window (Ctrl+?, and in the main menu), and the core's shortcuts as GTK's accelerators.

use gtk::prelude::*;

/// A shortcut's keys ("mod+shift+k", the core's shortcuts.rs) as GTK writes them.
fn accelerator(keys: &str) -> String {
    let mut out = String::new();
    for k in keys.split('+') {
        out.push_str(match k {
            "mod" => "<Control>",
            "shift" => "<Shift>",
            "alt" => "<Alt>",
            "return" => "Return",
            "," => "comma",
            "/" => "slash",
            "?" => "question",
            "escape" => "Escape",
            "delete" => "Delete",
            k => k,
        });
    }
    out
}

/// Every accelerator of shortcut `id`.
pub fn accels(id: &str) -> Vec<String> {
    chartizer_core::shortcuts::keys(id).iter().map(|k| accelerator(k)).collect()
}

pub fn window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let mut xml = String::from(r#"<interface><object class="GtkShortcutsWindow" id="w"><property name="modal">1</property><child><object class="GtkShortcutsSection"><property name="section-name">main</property>"#);
    for (title, items) in chartizer_core::shortcuts::GROUPS {
        xml.push_str(&format!(r#"<child><object class="GtkShortcutsGroup"><property name="title">{}</property>"#, crate::esc(crate::w(title))));
        for (_, keys, label) in *items {
            xml.push_str(&format!(r#"<child><object class="GtkShortcutsShortcut"><property name="accelerator">{}</property><property name="title">{}</property></object></child>"#, crate::esc(&accelerator(keys[0])), crate::esc(crate::w(label))));
        }
        xml.push_str("</object></child>");
    }
    xml.push_str("</object></child></object></interface>");
    let w: gtk::ShortcutsWindow = gtk::Builder::from_string(&xml).object("w").expect("shortcuts window");
    w.set_transient_for(Some(parent));
    w
}
