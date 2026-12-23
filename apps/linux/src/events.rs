//! Earnings and dividend markers: the core draws the E / D bubbles and says which one's card is open (the window's "card");
//! this is the card, pointing at its bubble on the active chart.

use crate::widgets::{list, text};
use crate::{esc, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// The card the core has open, or none.
pub fn show(ui: &Rc<Ui>) {
    let card = ui.view.borrow()["card"].clone();
    if ui.card.borrow().as_ref().map_or(&Value::Null, |c| &c.0) == &card {
        return;
    }
    if let Some((_, old)) = ui.card.take() {
        old.popdown();
    }
    if !card.is_object() {
        return;
    }
    let pop = gtk::Popover::new();
    pop.set_parent(&ui.area);
    pop.set_position(gtk::PositionType::Top);
    ui.card.replace(Some((card.clone(), pop.clone())));
    let (tab, weak) = (Rc::downgrade(ui), pop.downgrade());
    let fill = move || {
        let (Some(ui), Some(pop)) = (tab.upgrade(), weak.upgrade()) else { return };
        let v = ui.here(json!({"fn": "eventCard"}));
        // (Out of sight: its bubble scrolled away.)
        let Some((x, y)) = v["at"][0].as_f64().zip(v["at"][1].as_f64()) else { return pop.popdown() };
        let f = ui.grid.borrow().frame(ui.active());
        pop.set_pointing_to(Some(&gdk::Rectangle::new((f.0 + x) as i32 - 8, (f.1 + y) as i32 - 8, 16, 16)));
        pop.set_child(Some(&card_body(&v)));
    };
    fill();
    crate::app::follow(&pop, "event", fill);
    let tab = Rc::downgrade(ui);
    pop.connect_closed(move |p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
        if let Some(ui) = tab.upgrade() {
            ui.here(json!({"fn": "windowPlace", "cardClosed": card}));
        }
    });
    if ui.area.is_mapped() {
        pop.popup();
    }
}

fn card_body(v: &Value) -> gtk::Box {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(8).margin_bottom(8).margin_start(10).margin_end(10).width_request(260).build();
    let line = |t: &str, css: &[&str]| gtk::Label::builder().label(t).css_classes(css.to_vec()).halign(gtk::Align::Start).xalign(0.0).wrap(true).max_width_chars(38).build();
    let title = line("", &[]);
    let side = v["side"].as_str().map(|s| format!("  <span size='large' weight='bold' alpha='60%'>{}</span>", esc(s))).unwrap_or_default();
    title.set_markup(&format!("<span size='large' weight='bold' foreground='{}'>{}</span>{side}", text(v, "color"), esc(text(v, "title"))));
    b.append(&title);
    if let Some(s) = v["subtitle"].as_str() {
        b.append(&line(s, &["dim-label", "caption"]));
    }
    for s in list(v, "sections") {
        b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        if let Some(h) = s["heading"].as_str() {
            b.append(&line(h, &["heading"]));
        }
        let rows = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
        for (n, r) in list(s, "rows").enumerate() {
            let l = line(r[0].as_str().unwrap_or(""), &["dim-label"]);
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
    for n in list(v, "notes") {
        b.append(&line(n.as_str().unwrap_or(""), &["dim-label", "caption"]));
    }
    b
}
