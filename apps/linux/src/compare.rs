//! Compare symbols and formulas drawn against the chart (in % by default, as on the Mac): a header popover to add
//! them and chips under the legend, each with its color, change over the visible bars and a remove button.

use crate::{settings, Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::rc::Rc;

/// Rebuilds the chips and the popover's list from the core, and syncs the % button.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let v = state.borrow_mut().s.command(&json!({"cmd":"compares"}));
    // Adding a compare turns the % scale on: the scale toggles follow.
    crate::scale::refresh(state, ui);
    for target in [&ui.compare_chips, &ui.compare_list] {
        while let Some(c) = target.first_child() {
            target.remove(&c);
        }
    }
    for c in v["compares"].as_array().cloned().unwrap_or_default() {
        let sym = c["symbol"].as_str().unwrap_or_default().to_string();
        let color = c["color"].as_str().unwrap_or("#888888");
        // The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable".
        let change = c["changeText"].as_str().unwrap_or("").to_string();
        let name = c["display"].as_str().unwrap_or(&sym).to_string();
        for (target, chip) in [(&ui.compare_chips, true), (&ui.compare_list, false)] {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let dot = gtk::Label::new(None);
            dot.set_markup(&format!("<span foreground=\"{color}\">●</span>"));
            let label = gtk::Label::builder().label(format!("{name}  {change}")).css_classes(["numeric"]).hexpand(!chip).xalign(0.0).build();
            let remove = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text(format!("Remove {name}")).css_classes(["flat", "circular"]).build();
            if chip {
                remove.set_valign(gtk::Align::Center);
                row.add_css_class("compare-chip");
            }
            {
                let (state, ui, sym) = (state.clone(), ui.clone(), sym.clone());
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
            target.append(&row);
        }
    }
    ui.compare_list.set_visible(ui.compare_list.first_child().is_some());
}

/// Fetches compare bars not loaded for this timeframe yet (generated ones offline in screenshots).
pub fn fetch(state: &Shared, ui: &Rc<Ui>) {
    let (missing, interval) = {
        let st = state.borrow();
        (st.s.missing_compares(), st.s.interval)
    };
    if missing.is_empty() {
        refresh(state, ui);
        return;
    }
    let demo = crate::env("CHARTIZER_DEMO").is_some();
    let eth = state.borrow().s.prefs.extended_hours;
    for (k, sym) in missing.into_iter().enumerate() {
        let (state, ui) = (state.clone(), ui.clone());
        glib::spawn_future_local(async move {
            let s2 = sym.clone();
            let res = crate::ci::blocking(move || {
                if demo { Ok(chartizer_core::session::demo_bars(600, 43 + k as u64, interval)) } else { chartizer_data::bars(&s2, interval, eth) }
            })
            .await;
            match res {
                Ok(Ok(bars)) if !bars.is_empty() && state.borrow().s.interval == interval => {
                    state.borrow_mut().s.set_compare_bars(&sym, bars);
                }
                Ok(Err(e)) => {
                    if state.borrow().s.interval == interval {
                        state.borrow_mut().s.set_compare_error(&sym, &e.to_string());
                    }
                    ui.toast.add_toast(crate::toast(&format!("{}: {e}", chartizer_core::symbols::display(&sym))));
                }
                Ok(Ok(_)) if state.borrow().s.interval == interval => state.borrow_mut().s.set_compare_error(&sym, "No data"),
                _ => {}
            }
            refresh(&state, &ui);
            ui.area.queue_draw();
        });
    }
    refresh(state, ui);
}

pub fn add(state: &Shared, ui: &Rc<Ui>, sym: &str) -> bool {
    let r: Value = state.borrow_mut().s.command(&json!({"cmd":"addCompare","symbol":sym}));
    let ok = r["added"].as_bool() == Some(true);
    if ok {
        settings::save(state);
        fetch(state, ui);
        ui.area.queue_draw();
    }
    ok
}

/// The header's Compare button: a field for a symbol or formula, and the compares with remove buttons.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let entry = gtk::Entry::builder().placeholder_text("Symbol or formula, e.g. QQQ or AAPL/MSFT").width_chars(30).build();
    let hint = gtk::Label::builder().label("Drawn in % from the first visible bar. Formulas take + − × ÷ and parentheses.").wrap(true).max_width_chars(36).xalign(0.0).css_classes(["dim-label", "caption"]).build();
    let clear = gtk::Button::builder().label("Remove all").css_classes(["flat"]).halign(gtk::Align::End).build();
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
    gtk::MenuButton::builder().icon_name("list-add-symbolic").popover(&pop).tooltip_text("Compare with other symbols or formulas (Ctrl+Shift+K)").build()
}
