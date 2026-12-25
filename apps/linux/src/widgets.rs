//! Small GTK pieces that several parts of the window use.

use adw::prelude::*;
use gtk::glib;
use serde_json::value::{Index, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

// What the core answers is read with these (`k`: a key, or a place in a list), `v[k] == true` for a yes or no, and
// `v[k].as_str()` where a text that isn't there means something.

/// A text, empty when it isn't there.
pub fn text(v: &Value, k: impl Index) -> &str {
    said(&v[k])
}

/// A number, 0 when it isn't there.
pub fn number(v: &Value, k: impl Index) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// A list, empty when it isn't there.
pub fn list(v: &Value, k: impl Index) -> impl Iterator<Item = &Value> {
    items(&v[k])
}

/// The text a value is.
pub fn said(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// The list a value is.
pub fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// The page's spinner, while there is nothing to show yet.
pub fn spinner() -> gtk::Spinner {
    gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()
}

/// Empties a box or a grid (list boxes and flow boxes have `remove_all`).
pub fn clear(b: &(impl IsA<gtk::Widget> + IsA<gtk::Orientable>)) {
    while let Some(c) = b.first_child() {
        c.unparent();
    }
}

/// Adds rules to the app's styles, once.
pub fn css(rules: &str) {
    thread_local! {
        static DONE: RefCell<HashSet<String>> = RefCell::default();
    }
    if !DONE.with_borrow_mut(|d| d.insert(rules.to_string())) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(rules);
    if let Some(d) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// Rules for one widget alone.
pub fn style(widget: &impl IsA<gtk::Widget>, rules: &str) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(rules);
    #[allow(deprecated)]
    widget.style_context().add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

/// The figures at the top of a page, each a caption over its value: `[caption, value, color?, tooltip?]`.
pub fn figures(rows: &Value, across: u32, gap: u32) -> gtk::FlowBox {
    let out = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).min_children_per_line(2).max_children_per_line(across).column_spacing(gap).row_spacing(12).homogeneous(true).build();
    for r in items(rows) {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        b.append(&gtk::Label::builder().label(text(r, 0)).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
        let value = gtk::Label::builder().label(text(r, 1)).xalign(0.0).wrap(true).css_classes(["title-4", "numeric"]).build();
        if let Some(c) = r[2].as_str() {
            value.set_markup(&format!("<span foreground='{c}'>{}</span>", glib::markup_escape_text(&value.label())));
        }
        b.set_tooltip_text(r[3].as_str().filter(|h| !h.is_empty()));
        b.append(&value);
        out.insert(&b, -1);
    }
    out
}

/// "Save as My Default" and the Reset menu of an indicator's or the averages' settings, and what puts the core's `defaults`
/// on them after an edit. `act` runs one: a reset by its id, None to save.
pub fn default_buttons(d: &Value, act: impl Fn(Option<&str>) + 'static) -> (gtk::Box, impl Fn(&Value)) {
    let act = Rc::new(act);
    let save = gtk::Button::builder().css_classes(["flat"]).tooltip_text(text(d, "saveHelp")).build();
    let a = act.clone();
    save.connect_clicked(move |_| a(None));
    let reset = gtk::MenuButton::builder().label(text(d, "reset")).css_classes(["flat"]).tooltip_text(text(d, "resetHelp")).build();
    let resets = d["resets"].clone();
    crate::menus::hang(&reset, move || resets.clone(), move |it| act(it["id"].as_str()));
    let both = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    both.append(&save);
    both.append(&reset);
    let show = move |d: &Value| {
        save.set_label(text(d, "save"));
        save.set_sensitive(d["canSave"] == true);
    };
    show(d);
    (both, show)
}

/// The JSON files a file dialog shows, by what they are.
pub fn json_files(name: &str) -> gtk::gio::ListStore {
    let f = gtk::FileFilter::new();
    f.set_name(Some(name));
    f.add_suffix("json");
    let l = gtk::gio::ListStore::new::<gtk::FileFilter>();
    l.append(&f);
    l
}
