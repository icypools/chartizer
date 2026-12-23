//! Small GTK pieces that several parts of the window use.

use adw::prelude::*;
use gtk::glib;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// A text of the core's answer, empty when it isn't there.
pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// A list of the core's answer.
pub fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v[k].as_array().into_iter().flatten()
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
    for r in rows.as_array().into_iter().flatten() {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        b.append(&gtk::Label::builder().label(r[0].as_str().unwrap_or("")).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
        let value = gtk::Label::builder().label(r[1].as_str().unwrap_or("")).xalign(0.0).wrap(true).css_classes(["title-4", "numeric"]).build();
        if let Some(c) = r[2].as_str() {
            value.set_markup(&format!("<span foreground='{c}'>{}</span>", glib::markup_escape_text(&value.label())));
        }
        b.set_tooltip_text(r[3].as_str().filter(|h| !h.is_empty()));
        b.append(&value);
        out.insert(&b, -1);
    }
    out
}

/// "Save as My Default" and the Reset menu of an indicator's or the averages' settings, from the core's `defaults`:
/// `save` runs the first, `reset` gets "mine" or "shipped".
pub fn default_buttons(d: &Value, save: impl Fn() + 'static, reset: impl Fn(&str) + 'static) -> (gtk::Button, gtk::MenuButton) {
    let flat = |label: &str| gtk::Button::builder().label(label).css_classes(["flat"]).build();
    let keep = flat(text(d, "save"));
    keep.set_tooltip_text(d["saveHelp"].as_str());
    let (mine, shipped) = (flat(text(d, "mineTitle")), flat(text(d, "shipped")));
    mine.set_visible(d["mine"].is_string());
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu.append(&mine);
    menu.append(&shipped);
    let pop = gtk::Popover::builder().child(&menu).build();
    let button = gtk::MenuButton::builder().label(text(d, "reset")).css_classes(["flat"]).tooltip_text(text(d, "resetHelp")).popover(&pop).build();
    let reset = Rc::new(reset);
    for (b, to) in [(&mine, "mine"), (&shipped, "shipped")] {
        let (reset, pop) = (reset.clone(), pop.clone());
        b.connect_clicked(move |_| {
            pop.popdown();
            reset(to);
        });
    }
    let saved = text(d, "saved").to_string();
    keep.connect_clicked(move |b| {
        save();
        b.set_label(&saved);
        mine.set_visible(true);
    });
    (keep, button)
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
