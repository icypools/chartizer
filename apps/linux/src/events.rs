//! Earnings and dividend markers: the core draws the E / D bubbles; a click on one opens its card (ChartView
//! eventCard), and a new symbol's events load in the background.

use crate::{env, grid, Shared, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// Loads the active chart's earnings and dividends when its symbol changed (CHARTIZER_EVENTS=demo: generated ones).
pub fn fetch(state: &Shared, ui: &Rc<Ui>) {
    // Debug hook: CHARTIZER_EXT_LINE=1 gives the chart an after-hours quote (the extended-hours price line, CI screenshots).
    if env("CHARTIZER_EXT_LINE").is_some() {
        state.borrow_mut().s.command(&json!({"cmd":"demoExtended"}));
    }
    let (symbol, have) = {
        let st = state.borrow();
        (st.s.symbol.clone(), st.s.events_symbol.clone())
    };
    if env("CHARTIZER_EVENTS").is_some() || env("CHARTIZER_DEMO").is_some() {
        state.borrow_mut().s.command(&json!({"cmd":"demoEvents"}));
        ui.area.queue_draw();
        return;
    }
    if symbol == have {
        return;
    }
    let (state, ui) = (state.clone(), ui.clone());
    glib::spawn_future_local(async move {
        let s2 = symbol.clone();
        let evs = crate::ci::blocking(move || chartizer_data::events(&s2)).await.unwrap_or_default();
        let mut st = state.borrow_mut();
        if st.s.symbol == symbol {
            st.s.set_events(&symbol, evs, None);
        }
        drop(st);
        ui.area.queue_draw();
    });
}

/// Opens the card of the bubble at (x, y) of the drawing area, if there is one; true when it did.
pub fn click(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64) -> bool {
    let (lx, ly) = grid::local(&state.borrow(), x, y);
    let spot = state.borrow_mut().s.command(&json!({"cmd":"eventAt","x":lx,"y":ly}));
    if spot.is_null() {
        return false;
    }
    let symbol = state.borrow().s.symbol.clone();
    card(ui, &symbol, &spot, x + spot["x"].as_f64().unwrap_or(lx) - lx, y + spot["y"].as_f64().unwrap_or(ly) - ly);
    true
}

/// The event's card, pointing at its bubble: the core's words and numbers (fin_view.rs event_card), what is known at
/// once, then with the company's financials loaded.
pub fn card(ui: &Rc<Ui>, symbol: &str, spot: &Value, x: f64, y: f64) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_parent(&ui.area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32 - 8, y as i32 - 8, 16, 16)));
    pop.set_position(gtk::PositionType::Top);
    let ask = json!({"fn": "eventDetail", "symbol": symbol, "spot": spot, "demo": env("CHARTIZER_DEMO").is_some()});
    pop.set_child(Some(&card_body(&chartizer_ffi::call(&ask))));
    let weak = pop.downgrade();
    glib::spawn_future_local(async move {
        let mut ask = ask;
        ask["load"] = json!(true);
        if let (Ok(v), Some(pop)) = (crate::ci::blocking(move || chartizer_ffi::call(&ask)).await, weak.upgrade()) {
            pop.set_child(Some(&card_body(&v)));
        }
    });
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    if pop.parent().is_some_and(|w| w.is_mapped()) {
        pop.popup();
    }
    pop
}

fn card_body(v: &Value) -> gtk::Box {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(8).margin_bottom(8).margin_start(10).margin_end(10).width_request(260).build();
    let text = |t: &str, css: &[&str]| gtk::Label::builder().label(t).css_classes(css.to_vec()).halign(gtk::Align::Start).xalign(0.0).wrap(true).max_width_chars(38).build();
    let esc = |t: &str| glib::markup_escape_text(t).to_string();
    let title = text("", &[]);
    let side = v["side"].as_str().map(|s| format!("  <span size='large' weight='bold' alpha='60%'>{}</span>", esc(s))).unwrap_or_default();
    title.set_markup(&format!("<span size='large' weight='bold' foreground='{}'>{}</span>{side}", v["color"].as_str().unwrap_or("#787B86"), esc(v["title"].as_str().unwrap_or(""))));
    b.append(&title);
    if let Some(s) = v["subtitle"].as_str() {
        b.append(&text(s, &["dim-label", "caption"]));
    }
    for s in v["sections"].as_array().into_iter().flatten() {
        b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        if let Some(h) = s["heading"].as_str() {
            b.append(&text(h, &["heading"]));
        }
        let rows = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
        for (n, r) in s["rows"].as_array().into_iter().flatten().enumerate() {
            let l = text(r[0].as_str().unwrap_or(""), &["dim-label"]);
            l.set_hexpand(true);
            let value = gtk::Label::builder().css_classes(["numeric"]).halign(gtk::Align::End).build();
            let t = esc(r[1].as_str().unwrap_or(""));
            value.set_markup(&r[2].as_str().map(|c| format!("<span foreground='{c}'>{t}</span>")).unwrap_or(t));
            rows.attach(&l, 0, n as i32, 1, 1);
            rows.attach(&value, 1, n as i32, 1, 1);
        }
        b.append(&rows);
    }
    if v["loading"] == true {
        b.append(&gtk::Spinner::builder().spinning(true).halign(gtk::Align::Start).build());
    }
    for n in v["notes"].as_array().into_iter().flatten() {
        b.append(&text(n.as_str().unwrap_or(""), &["dim-label", "caption"]));
    }
    b
}

/// Debug hook CHARTIZER_EVENTS=card: the card of the latest earnings bubble on screen.
pub fn debug_card(state: &Shared, ui: &Rc<Ui>) {
    if env("CHARTIZER_EVENTS").as_deref() != Some("card") {
        return;
    }
    let spots = state.borrow_mut().s.command(&json!({"cmd":"eventSpots"}));
    if let Some(s) = spots.as_array().and_then(|a| a.iter().rev().find(|s| s["kind"] == "earnings")) {
        let symbol = state.borrow().s.symbol.clone();
        card(ui, &symbol, s, s["x"].as_f64().unwrap_or(0.0), s["y"].as_f64().unwrap_or(0.0));
    }
}
