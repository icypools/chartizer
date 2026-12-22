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
        // Why it is unavailable, in full.
        row.set_tooltip_text(c["error"].as_str());
        let dot = gtk::Label::new(None);
        dot.set_markup(&format!("<span foreground=\"{color}\">●</span>"));
        let label = gtk::Label::builder().label(format!("{name}  {change}")).css_classes(["numeric"]).hexpand(true).xalign(0.0).build();
        let remove = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(chartizer_core::words::named("removeNamed", &name)).css_classes(["flat", "circular"]).build();
        {
            let (state, ui) = (state.clone(), ui.clone());
            remove.connect_clicked(move |_| {
                crate::series::run(&state, &ui, &format!("remove:cmp:{sym}"), "");
            });
        }
        row.append(&dot);
        row.append(&label);
        row.append(&remove);
        ui.compare_list.append(&row);
    }
    let any = ui.compare_list.first_child().is_some();
    if any {
        let clear = gtk::Button::builder().label(crate::w("removeAll")).css_classes(["flat"]).halign(gtk::Align::End).build();
        let (state, ui2) = (state.clone(), ui.clone());
        clear.connect_clicked(move |_| crate::series::run(&state, &ui2, "clearCompares", ""));
        ui.compare_list.append(&clear);
    }
    ui.compare_list.set_visible(any);
}

/// Adds a compare; the reason when the core refuses it.
pub fn add(state: &Shared, ui: &Rc<Ui>, sym: &str) -> Option<String> {
    let r: Value = state.borrow_mut().s.command(&json!({"cmd":"addCompare","symbol":sym}));
    if r["added"] == true {
        settings::save(state);
        refresh(state, ui);
        crate::load::active(state, ui, "compares");
        ui.area.queue_draw();
    }
    r["problem"].as_str().map(String::from)
}

/// The same from a menu or a search result: the reason as a toast.
pub fn add_or_say(state: &Shared, ui: &Rc<Ui>, sym: &str) {
    if let Some(why) = add(state, ui, sym) {
        ui.toast.add_toast(crate::toast(&why));
    }
}

/// The header's Compare button: a field for a symbol or formula, and the compares with remove buttons.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let entry = crate::panel_symbol::entry(crate::w("comparePrompt"));
    let hint = gtk::Label::builder().label(crate::w("compareAbout")).wrap(true).max_width_chars(36).xalign(0.0).css_classes(["dim-label", "caption"]).build();
    let (matches, _) = {
        let (state2, ui, e, said) = (state.clone(), ui.clone(), entry.clone(), hint.clone());
        let pick = move |s: String| match add(&state2, &ui, &s) {
            Some(why) => {
                e.add_css_class("error");
                said.set_label(&why);
            }
            None => e.set_text(""),
        };
        crate::panel_symbol::suggest(state, &entry, None, pick, |_| ())
    };
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    body.append(&entry);
    body.append(&matches);
    body.append(&hint);
    body.append(&ui.compare_list);
    let pop = gtk::Popover::builder().child(&body).build();
    entry.connect_changed(move |e| {
        e.remove_css_class("error");
        hint.set_label(crate::w("compareAbout"));
    });
    gtk::MenuButton::builder().icon_name("list-add-symbolic").popover(&pop).tooltip_text(crate::w("compareHelp")).build()
}
