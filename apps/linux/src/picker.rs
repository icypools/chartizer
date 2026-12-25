//! The Indicators popover: a search, then the core's rows (menus.rs `indicator_picker`) as the Mac's
//! shows them: the averages' editor while they're on, built-ins switched on or off, and every indicator in "On the
//! Price Chart" / "Below the Chart", each click adding one more.

use crate::widgets::{list, text};
use crate::Ui;
use gtk::prelude::*;
use gtk::glib::{self, clone};
use serde_json::{json, Value};
use std::rc::Rc;

/// Fills `into` with the rows for `query` (and again after each change).
pub fn fill(into: &gtk::Box, query: &str, pop: &gtk::Popover, ui: &Rc<Ui>) {
    crate::widgets::clear(into);
    let rows = ui.cmd(json!({"cmd": "indicatorPicker", "query": query}));
    let footer = rows["footer"].as_str().map(str::to_string);
    for r in list(&rows, "items") {
        if let Some(title) = r["section"].as_str() {
            let h = gtk::Label::builder().label(title).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_start(10).margin_top(8).margin_bottom(2).build();
            into.append(&h);
            for it in list(r, "items") {
                into.append(&row(it, pop, ui));
            }
        } else {
            into.append(&row(r, pop, ui));
        }
    }
    // What's on the chart, as the line under the Mac's picker.
    if let Some(f) = footer {
        into.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        into.append(&gtk::Label::builder().label(f).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).margin_start(10).margin_end(10).margin_top(6).build());
    }
}

/// One row: its label, its detail at the right, and what a click does.
fn row(it: &Value, pop: &gtk::Popover, ui: &Rc<Ui>) -> gtk::Button {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    b.append(&gtk::Label::builder().label(text(it, "label")).xalign(0.0).hexpand(true).build());
    b.append(&gtk::Label::builder().label(text(it, "detail")).css_classes(["caption", "dim-label"]).build());
    let btn = gtk::Button::builder().child(&b).css_classes(["flat"]).build();
    let (id, key) = (text(it, "id").to_string(), it["key"].clone());
    btn.connect_clicked(clone!(#[weak] pop, #[weak] ui, move |_| {
        // (Its settings open over the window: the menu makes way.)
        if key.is_string() {
            pop.popdown();
        }
        ui.run(&id, json!({"key": key}));
    }));
    btn
}
