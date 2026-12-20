//! Earnings and dividend markers: the core draws the E / D bubbles; a click on one opens its card (ChartView
//! eventCard), and a new symbol's events load in the background.

use crate::{env, grid, Shared, Ui};
use adw::prelude::*;
use chartizer_core::format::fmt;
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
    card(ui, &spot, x + spot["x"].as_f64().unwrap_or(lx) - lx, y + spot["y"].as_f64().unwrap_or(ly) - ly);
    true
}

/// The event's card, pointing at its bubble: what it is, when, and its numbers.
pub fn card(ui: &Rc<Ui>, spot: &Value, x: f64, y: f64) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_parent(&ui.area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32 - 8, y as i32 - 8, 16, 16)));
    pop.set_position(gtk::PositionType::Top);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.set_margin_top(8);
    b.set_margin_bottom(8);
    b.set_margin_start(10);
    b.set_margin_end(10);
    b.set_width_request(240);
    let color = spot["color"].as_str().unwrap_or("#787B86");
    let kind = spot["kind"].as_str().unwrap_or("");
    let date = spot["date"].as_str().unwrap_or("");
    let title = match kind {
        "dividend" if spot["ahead"].as_bool() == Some(true) => "Upcoming dividend",
        "dividend" => "Dividend",
        "upcoming" => "Next earnings",
        _ => "Earnings",
    };
    let t = gtk::Label::new(None);
    t.set_markup(&format!("<span size='large' weight='bold' foreground='{color}'>{title}</span>"));
    t.set_halign(gtk::Align::Start);
    b.append(&t);
    let sub = gtk::Label::new(Some(&match kind {
        "dividend" => format!("Ex-dividend {date}"),
        "upcoming" => format!("Expected {date}"),
        _ => format!("Reported {date}"),
    }));
    sub.add_css_class("dim-label");
    sub.add_css_class("caption");
    sub.set_halign(gtk::Align::Start);
    b.append(&sub);
    let rows = gtk::Grid::new();
    rows.set_column_spacing(16);
    rows.set_row_spacing(4);
    let mut n = 0;
    let mut row = |name: &str, value: String, markup_color: Option<&str>| {
        let l = gtk::Label::new(Some(name));
        l.add_css_class("dim-label");
        l.set_halign(gtk::Align::Start);
        l.set_hexpand(true);
        let v = gtk::Label::new(None);
        match markup_color {
            Some(c) => v.set_markup(&format!("<span foreground='{c}'>{}</span>", glib::markup_escape_text(&value))),
            None => v.set_text(&value),
        }
        v.add_css_class("numeric");
        v.set_halign(gtk::Align::End);
        rows.attach(&l, 0, n, 1, 1);
        rows.attach(&v, 1, n, 1, 1);
        n += 1;
    };
    let value = spot["value"].as_f64();
    let est = spot["estimate"].as_f64();
    match kind {
        "dividend" => row("Amount per share", value.map(|v| format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string()).unwrap_or("n/a".into()), None),
        "upcoming" => {}
        _ => {
            row("EPS reported", value.map(fmt).unwrap_or("n/a".into()), None);
            row("EPS estimate", est.map(fmt).unwrap_or("n/a".into()), None);
            if let (Some(a), Some(e)) = (value, est) {
                if e != 0.0 {
                    let d = a - e;
                    let c = if d >= 0.0 { "#089981" } else { "#F23645" };
                    row("Surprise", format!("{d:+.2} ({:+.1}%)", d / e.abs() * 100.0), Some(c));
                }
            }
        }
    }
    if n > 0 {
        b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        b.append(&rows);
    }
    pop.set_child(Some(&b));
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    if pop.parent().is_some_and(|w| w.is_mapped()) {
        pop.popup();
    }
    pop
}

/// Debug hook CHARTIZER_EVENTS=card: the card of the latest earnings bubble on screen.
pub fn debug_card(state: &Shared, ui: &Rc<Ui>) {
    if env("CHARTIZER_EVENTS").as_deref() != Some("card") {
        return;
    }
    let spots = state.borrow_mut().s.command(&json!({"cmd":"eventSpots"}));
    if let Some(s) = spots.as_array().and_then(|a| a.iter().rev().find(|s| s["kind"] == "earnings")) {
        card(ui, s, s["x"].as_f64().unwrap_or(0.0), s["y"].as_f64().unwrap_or(0.0));
    }
}
