//! The Indicators popover: a search, then the core's rows (menus.rs `indicator_picker`) as the Mac's IndicatorPicker
//! shows them: the averages' editor while they're on, built-ins switched on or off, and every indicator in "On the
//! Price Chart" / "Below the Chart", each click adding one more.

use crate::{Shared, Ui};
use gtk::prelude::*;
use serde_json::{json, Value};
use std::rc::Rc;

/// Fills `list` with the rows for `query` (and again after each change).
pub fn fill(list: &gtk::Box, query: &str, pop: &gtk::Popover, state: &Shared, ui: &Rc<Ui>) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    let rows = state.borrow_mut().s.command(&json!({"cmd": "indicatorPicker", "query": query}));
    let footer = rows["footer"].as_str().map(str::to_string);
    for r in rows["items"].as_array().into_iter().flatten() {
        if let Some(title) = r["section"].as_str() {
            let h = gtk::Label::builder().label(title).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_start(10).margin_top(8).margin_bottom(2).build();
            list.append(&h);
            for it in r["items"].as_array().into_iter().flatten() {
                list.append(&row(it, pop, state, ui));
            }
        } else {
            list.append(&row(r, pop, state, ui));
        }
    }
    // What's on the chart, as the line under the Mac's picker.
    if let Some(f) = footer {
        list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        list.append(&gtk::Label::builder().label(f).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).margin_start(10).margin_end(10).margin_top(6).build());
    }
}

/// One row: its label, its detail at the right, and what a click does.
fn row(it: &Value, pop: &gtk::Popover, state: &Shared, ui: &Rc<Ui>) -> gtk::Button {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    b.append(&gtk::Label::builder().label(it["label"].as_str().unwrap_or("")).xalign(0.0).hexpand(true).build());
    b.append(&gtk::Label::builder().label(it["detail"].as_str().unwrap_or("")).css_classes(["caption", "dim-label"]).build());
    let btn = gtk::Button::builder().child(&b).css_classes(["flat"]).build();
    let id = it["id"].as_str().unwrap_or("").to_string();
    let (pop, state, ui) = (pop.clone(), state.clone(), ui.clone());
    btn.connect_clicked(move |_| {
        if id == "editMAs" {
            pop.popdown();
        }
        crate::series::run(&state, &ui, &id, "");
    });
    btn
}
