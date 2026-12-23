//! Compare symbols and formulas drawn against the chart (in % by default, as on the Mac): a header popover to add
//! them and chips under the legend, each with its color, change over the visible bars and a remove button.

use crate::widgets::{list, text};
use crate::Ui;
use adw::prelude::*;
use serde_json::{json, Value};
use std::rc::Rc;

/// Rebuilds the popover's list from the core, and syncs the legend's compare lines and the % button.
pub fn refresh(ui: &Rc<Ui>) {
    let v = ui.cmd(json!({"cmd":"compares"}));
    // Adding a compare turns the % scale on: the scale toggles follow.
    crate::scale::refresh(ui);
    crate::legend::show(ui);
    crate::widgets::clear(&ui.compare_list);
    for c in list(&v, "compares") {
        let name = text(c, "display");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        // Why it is unavailable, in full.
        row.set_tooltip_text(c["error"].as_str());
        let dot = gtk::Label::new(None);
        dot.set_markup(&format!("<span foreground=\"{}\">●</span>", text(c, "color")));
        let label = gtk::Label::builder().label(name).build();
        // The change over the bars in view (the axis tag's number), "loading…" or "unavailable".
        let change = gtk::Label::builder().label(text(c, "changeText")).css_classes(["numeric"]).hexpand(true).xalign(0.0).build();
        let remove = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(chartizer_core::words::named("removeNamed", name)).css_classes(["flat", "circular"]).build();
        let (u, id) = (ui.clone(), format!("remove:cmp:{}", text(c, "symbol")));
        remove.connect_clicked(move |_| u.run(&id, Value::Null));
        row.append(&dot);
        row.append(&label);
        row.append(&change);
        row.append(&remove);
        ui.compare_list.append(&row);
    }
    let any = ui.compare_list.first_child().is_some();
    if any {
        let clear = gtk::Button::builder().label(crate::w("removeAll")).css_classes(["flat"]).halign(gtk::Align::End).build();
        let ui2 = ui.clone();
        clear.connect_clicked(move |_| ui2.run("clearCompares", Value::Null));
        ui.compare_list.append(&clear);
    }
    ui.compare_list.set_visible(any);
}

/// The header's Compare button: a field for a symbol or formula, and the compares with remove buttons.
pub fn button(ui: &Rc<Ui>) -> gtk::MenuButton {
    let entry = crate::panel_symbol::entry(crate::w("comparePrompt"));
    let hint = gtk::Label::builder().label(crate::w("compareAbout")).wrap(true).max_width_chars(36).xalign(0.0).css_classes(["dim-label", "caption"]).build();
    let (matches, _) = {
        let (ui, e, said) = (ui.clone(), entry.clone(), hint.clone());
        let pick = move |s: String| match ui.here(json!({"fn": "listRun", "id": "compare", "symbol": s}))["problem"].as_str() {
            Some(why) => {
                e.add_css_class("error");
                said.set_label(why);
            }
            None => e.set_text(""),
        };
        crate::panel_symbol::suggest(&entry, None, pick, |_| ())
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
