//! The Keyboard Shortcuts window (Ctrl+?, and in the main menu), and the core's shortcuts as GTK's accelerators.

use chartizer_core::shortcuts::{keys, pressed, At, GROUPS};
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;

/// A shortcut's keys ("mod+shift+k") as GTK writes them.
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
            "backspace" => "BackSpace",
            "up" => "Up",
            "down" => "Down",
            k => k,
        });
    }
    out
}

/// The keys a menu shows for what it runs.
pub fn shown(id: &str) -> Option<String> {
    keys(id).first().map(|k| accelerator(k))
}

thread_local! {
    /// The key that is down: pressed again before it is let go, it is held.
    static DOWN: Cell<Option<u32>> = const { Cell::new(None) };
}

/// The key counts as let go: another window has the keyboard now, and hears of it.
pub fn let_go() {
    DOWN.set(None);
}

/// Whether what is typed goes into a text field.
pub fn typing(widget: &impl IsA<gtk::Widget>) -> bool {
    widget.root().and_then(|r| r.focus()).is_some_and(|w| w.is::<gtk::Editable>() || w.is::<gtk::TextView>())
}

/// The core's keys at a place, for as long as `on` or something in it has them: `run` gets what they are for. The chart's
/// come after what is in it had them.
pub fn at(on: &impl IsA<gtk::Widget>, at: At, run: impl Fn(&'static str) + 'static) {
    let trigger = |k: &str| {
        let a = accelerator(k);
        // (The number pad's Enter too.)
        gtk::ShortcutTrigger::parse_string(&if a.ends_with("Return") { format!("{a}|{}", a.replace("Return", "KP_Enter")) } else { a })
    };
    let all: Vec<_> = GROUPS.iter().flat_map(|g| g.1).filter(|s| s.at == at).flat_map(|s| s.keys).filter_map(|k| Some((trigger(k)?, *k))).collect();
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(if at == At::Chart { gtk::PropagationPhase::Bubble } else { gtk::PropagationPhase::Capture });
    keys.connect_key_pressed(move |c, _, code, _| {
        let Some(event) = c.current_event() else { return glib::Propagation::Proceed };
        let Some((_, k)) = all.iter().find(|(t, _)| t.trigger(&event, false) == gtk::gdk::KeyMatch::Exact) else { return glib::Propagation::Proceed };
        let held = DOWN.replace(Some(code)) == Some(code);
        match pressed(at, k, held, c.widget().is_some_and(|w| typing(&w))) {
            Some(id) => run(id),
            None if held => {}
            None => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    keys.connect_key_released(|_, _, _, _| let_go());
    on.add_controller(keys);
}

pub fn window(parent: &impl IsA<gtk::Window>) -> gtk::ShortcutsWindow {
    let mut xml = String::from(r#"<interface><object class="GtkShortcutsWindow" id="w"><property name="modal">1</property><child><object class="GtkShortcutsSection"><property name="section-name">main</property>"#);
    for (title, items) in GROUPS {
        xml.push_str(&format!(r#"<child><object class="GtkShortcutsGroup"><property name="title">{}</property>"#, crate::esc(crate::w(title))));
        for s in *items {
            xml.push_str(&format!(r#"<child><object class="GtkShortcutsShortcut"><property name="accelerator">{}</property><property name="title">{}</property></object></child>"#, crate::esc(&accelerator(s.keys[0])), crate::esc(crate::w(s.name))));
        }
        xml.push_str("</object></child>");
    }
    xml.push_str("</object></child></object></interface>");
    let w: gtk::ShortcutsWindow = gtk::Builder::from_string(&xml).object("w").expect("shortcuts window");
    w.set_transient_for(Some(parent));
    w
}
