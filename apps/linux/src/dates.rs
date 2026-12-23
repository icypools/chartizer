//! The date fields, each a row of the core's (date_presets.rs `row`): a date to type, a calendar to pick it from, and the
//! "Quick dates" menu (start of this year, 1, 3, 5 and 10 years ago).

use crate::widgets::text;
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A button whose menu sets a date field to one of the quick dates.
fn presets_button(pick: impl Fn(Value) + 'static) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let pick = Rc::new(pick);
    for p in chartizer_ffi::call(&json!({"fn": "datePresets"})).as_array().into_iter().flatten() {
        let b = gtk::Button::builder().label(text(p, "title")).css_classes(["flat"]).build();
        if let Some(l) = b.child().and_downcast::<gtk::Label>() {
            l.set_xalign(0.0);
        }
        let (pick, pop, to) = (pick.clone(), pop.clone(), json!({"to": p["date"]}));
        b.connect_clicked(move |_| {
            pop.popdown();
            pick(to.clone());
        });
        body.append(&b);
    }
    let button = gtk::MenuButton::builder().icon_name("document-open-recent-symbolic").tooltip_text(crate::w("quickDates")).popover(&pop).css_classes(["flat"]).valign(gtk::Align::Center).build();
    // Debug hook CHARTIZER_DATE_PRESETS=1: the first such menu opened once it is on screen (CI screenshots).
    thread_local! {
        static HOOKED: Cell<bool> = const { Cell::new(false) };
    }
    if crate::env("CHARTIZER_DATE_PRESETS").is_some() && !HOOKED.with(|h| h.replace(true)) {
        let b = button.clone();
        crate::ci::after(std::time::Duration::from_millis(2500), move || b.popup());
    }
    button
}

/// A button with a calendar on the field's date (`now`, Unix seconds).
fn calendar_button(now: impl Fn() -> i64 + 'static, pick: impl Fn(Value) + 'static) -> gtk::MenuButton {
    let cal = gtk::Calendar::new();
    let pop = gtk::Popover::builder().child(&cal).build();
    let showing = Rc::new(Cell::new(false));
    let (c, s) = (cal.clone(), showing.clone());
    pop.connect_show(move |_| {
        if let Ok(d) = glib::DateTime::from_unix_local(now()) {
            s.set(true);
            c.select_day(&d);
            s.set(false);
        }
    });
    let p = pop.downgrade();
    // Turning to another month or year selects a day there too: only a click on a day is a pick.
    let turned = Cell::new(None::<(i32, i32)>);
    cal.connect_day_selected(move |c| {
        let d = c.date();
        let month = (d.year(), d.month());
        let same = turned.replace(Some(month)) == Some(month);
        if showing.get() || !same {
            return;
        }
        if let Ok(day) = d.format("%Y-%m-%d") {
            pick(json!({"text": day.as_str()}));
        }
        if let Some(p) = p.upgrade() {
            p.popdown();
        }
    });
    gtk::MenuButton::builder().icon_name("x-office-calendar-symbolic").tooltip_text(crate::w("pickDate")).popover(&pop).css_classes(["flat"]).valign(gtk::Align::Center).build()
}

/// A row for a date (and a time) to type, with a calendar and the quick dates beside it: `of` is the core's; `changed` gets
/// Unix seconds, within its range.
pub fn row(of: &Value, changed: impl Fn(&Value) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().use_markup(false).title(text(of, "label")).text(text(of, "text")).show_apply_button(true).build();
    let of = Rc::new(RefCell::new(of.clone()));
    let set: Rc<dyn Fn(Value)> = {
        let (r, of) = (row.downgrade(), of.clone());
        Rc::new(move |mut to: Value| {
            let Some(r) = r.upgrade() else { return };
            (to["fn"], to["row"]) = (json!("dateChange"), of.borrow().clone());
            let now = chartizer_ffi::call(&to);
            let ok = now.is_object();
            if ok { r.remove_css_class("error") } else { r.add_css_class("error") }
            r.set_tooltip_text((!ok).then_some(crate::w("notADate")));
            if ok {
                for k in ["value", "text"] {
                    of.borrow_mut()[k] = now[k].clone();
                }
                r.set_text(text(&now, "text"));
                changed(&now["value"]);
            }
        })
    };
    let s = set.clone();
    row.connect_apply(move |r| s(json!({"text": r.text().as_str(), "dayFirst": day_first()})));
    let s = set.clone();
    row.add_suffix(&calendar_button(move || of.borrow()["value"].as_f64().unwrap_or(0.0) as i64, move |to| s(to)));
    row.add_suffix(&presets_button(move |to| set(to)));
    row
}

/// The region's order: how it writes 2 January.
fn day_first() -> bool {
    glib::DateTime::from_local(2001, 1, 2, 0, 0, 0.0).ok().and_then(|d| d.format("%x").ok()).is_some_and(|s| s.trim_start_matches('0').starts_with('2') && !s.starts_with("2001"))
}
