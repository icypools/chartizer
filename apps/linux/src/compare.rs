//! Compare symbols and formulas drawn against the chart (in % by default, as on the Mac): a header popover to add
//! them and chips under the legend, each with its color, change over the visible bars and a remove button.

use crate::{settings, Shared, Ui};
use adw::prelude::*;
use serde_json::{json, Value};
use std::rc::Rc;

/// Rebuilds the popover's list from the core, and syncs the legend's compare lines and the % button.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let v = state.borrow_mut().s.command(&json!({"cmd":"compares"}));
    // Adding a compare turns the % scale on: the scale toggles follow.
    crate::scale::refresh(state, ui);
    crate::legend::refresh(state, ui);
    while let Some(c) = ui.compare_list.first_child() {
        ui.compare_list.remove(&c);
    }
    for c in v["compares"].as_array().cloned().unwrap_or_default() {
        let sym = c["symbol"].as_str().unwrap_or_default().to_string();
        let color = c["color"].as_str().unwrap_or("#888888");
        // The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable".
        let change = c["changeText"].as_str().unwrap_or("").to_string();
        let name = c["display"].as_str().unwrap_or(&sym).to_string();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let dot = gtk::Label::new(None);
        dot.set_markup(&format!("<span foreground=\"{color}\">●</span>"));
        let label = gtk::Label::builder().label(format!("{name}  {change}")).css_classes(["numeric"]).hexpand(true).xalign(0.0).build();
        let remove = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(chartizer_core::words::named("removeNamed", &name)).css_classes(["flat", "circular"]).build();
        {
            let (state, ui) = (state.clone(), ui.clone());
            remove.connect_clicked(move |_| {
                state.borrow_mut().s.command(&json!({"cmd":"removeCompare","symbol":sym}));
                settings::save(&state);
                refresh(&state, &ui);
                ui.area.queue_draw();
            });
        }
        row.append(&dot);
        row.append(&label);
        row.append(&remove);
        ui.compare_list.append(&row);
    }
    ui.compare_list.set_visible(ui.compare_list.first_child().is_some());
}

pub fn add(state: &Shared, ui: &Rc<Ui>, sym: &str) -> bool {
    let r: Value = state.borrow_mut().s.command(&json!({"cmd":"addCompare","symbol":sym}));
    let ok = r["added"].as_bool() == Some(true);
    if ok {
        settings::save(state);
        refresh(state, ui);
        crate::load::active(state, ui, "compares");
        ui.area.queue_draw();
    }
    ok
}

/// The header's Compare button: a field for a symbol or formula, and the compares with remove buttons.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let entry = gtk::Entry::builder().placeholder_text(crate::w("comparePrompt")).width_chars(30).build();
    let hint = gtk::Label::builder().label(crate::w("compareAbout")).wrap(true).max_width_chars(36).xalign(0.0).css_classes(["dim-label", "caption"]).build();
    let clear = gtk::Button::builder().label(crate::w("removeAll")).css_classes(["flat"]).halign(gtk::Align::End).build();
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    body.append(&entry);
    body.append(&hint);
    body.append(&ui.compare_list);
    body.append(&clear);
    let pop = gtk::Popover::builder().child(&body).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        entry.connect_activate(move |e| {
            let t = e.text().to_string();
            if add(&state, &ui, &t) {
                e.set_text("");
            } else if !t.trim().is_empty() {
                e.add_css_class("error");
            }
        });
    }
    entry.connect_changed(|e| e.remove_css_class("error"));
    {
        let (state, ui) = (state.clone(), ui.clone());
        clear.connect_clicked(move |_| {
            state.borrow_mut().s.command(&json!({"cmd":"clearCompares"}));
            settings::save(&state);
            refresh(&state, &ui);
            ui.area.queue_draw();
        });
    }
    gtk::MenuButton::builder().icon_name("list-add-symbolic").popover(&pop).tooltip_text(crate::w("compareHelp")).build()
}
