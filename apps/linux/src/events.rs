//! Earnings and dividend markers: the core draws the E / D bubbles; a click on one opens its card (ChartView
//! eventCard).

use crate::Ui;
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// The event's card, pointing at its bubble on the active chart: the core's words and numbers (`eventDetail`), what is
/// known at once, then with the company's financials.
pub fn card(ui: &Rc<Ui>, spot: &Value) -> gtk::Popover {
    let at = ui.grid.borrow().frame(ui.active());
    let (x, y) = (at.0 + spot["x"].as_f64().unwrap_or(0.0), at.1 + spot["y"].as_f64().unwrap_or(0.0));
    let pop = gtk::Popover::new();
    pop.set_parent(&ui.area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32 - 8, y as i32 - 8, 16, 16)));
    pop.set_position(gtk::PositionType::Top);
    let ask = json!({"fn": "eventDetail", "symbol": ui.symbol(), "spot": spot});
    let weak = pop.downgrade();
    let show = move || if let Some(p) = weak.upgrade() { p.set_child(Some(&card_body(&chartizer_ffi::call(&ask)))) };
    show();
    crate::app::follow(&pop, "event", show);
    ui.here(json!({"fn": "windowPlace", "card": spot}));
    let (tab, spot) = (Rc::downgrade(ui), spot.clone());
    pop.connect_closed(move |p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
        if let Some(ui) = tab.upgrade() {
            ui.here(json!({"fn": "windowPlace", "cardClosed": spot}));
        }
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
