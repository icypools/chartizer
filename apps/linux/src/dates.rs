//! The date fields' "Quick dates" menu (DateField's presets): start of this year, 1, 3, 5 and 10 years ago, from the
//! core in this device's zone.

use adw::prelude::*;
use gtk::glib;
use serde_json::json;

/// A button whose menu sets a date field to one of the quick dates (Unix seconds, local midnight).
pub fn presets_button(pick: impl Fn(i64) + 'static) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let now = glib::DateTime::now_local().ok();
    let zone = now.as_ref().map(|d| d.timezone().identifier().to_string()).unwrap_or_default();
    let offset = now.as_ref().map(|d| d.utc_offset().as_seconds()).unwrap_or(0);
    let list = chartizer_ffi::call(&json!({"fn": "datePresets", "zone": zone, "offset": offset}));
    let pick = std::rc::Rc::new(pick);
    for p in list.as_array().into_iter().flatten() {
        let b = gtk::Button::builder().label(p["title"].as_str().unwrap_or("")).css_classes(["flat"]).build();
        if let Some(l) = b.child().and_downcast::<gtk::Label>() {
            l.set_xalign(0.0);
        }
        let (pick, pop, t) = (pick.clone(), pop.clone(), p["date"].as_i64().unwrap_or(0));
        b.connect_clicked(move |_| {
            pop.popdown();
            pick(t);
        });
        body.append(&b);
    }
    let button = gtk::MenuButton::builder().icon_name("document-open-recent-symbolic").tooltip_text(crate::w("quickDates")).popover(&pop).css_classes(["flat"]).valign(gtk::Align::Center).build();
    // Debug hook CHARTIZER_DATE_PRESETS=1: the first such menu opened once it is on screen (CI screenshots).
    thread_local! {
        static HOOKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if crate::env("CHARTIZER_DATE_PRESETS").is_some() && !HOOKED.with(|h| h.replace(true)) {
        let b = button.clone();
        crate::ci::after(std::time::Duration::from_millis(2500), move || b.popup());
    }
    button
}

/// A date as the fields show it: YYYY-MM-DD (and HH:MM with `time`), local time.
pub fn format(t: i64, time: bool) -> String {
    glib::DateTime::from_unix_local(t).ok().and_then(|d| d.format(if time { "%Y-%m-%d %H:%M" } else { "%Y-%m-%d" }).ok()).map(|s| s.to_string()).unwrap_or_default()
}

/// A row for a date (and a time with `time`) to type, with the quick dates beside it; `changed` gets Unix seconds.
pub fn row(title: &str, t: i64, time: bool, changed: impl Fn(i64) + 'static) -> adw::EntryRow {
    let row = adw::EntryRow::builder().use_markup(false).title(title).text(format(t, time)).show_apply_button(true).build();
    let changed = std::rc::Rc::new(changed);
    {
        let changed = changed.clone();
        row.connect_apply(move |r| match parse(&r.text()) {
            Some(t) => {
                r.remove_css_class("error");
                r.set_tooltip_text(None);
                r.set_text(&format(t, time));
                changed(t);
            }
            None => {
                r.add_css_class("error");
                r.set_tooltip_text(Some(crate::w("notADate")));
            }
        });
    }
    let r2 = row.clone();
    row.add_suffix(&presets_button(move |t| {
        r2.set_text(&format(t, time));
        changed(t);
    }));
    row
}

/// A typed date as Unix seconds, local time (the core's date_presets.rs `parse`).
pub fn parse(text: &str) -> Option<i64> {
    // The region's order: how it writes 2 January.
    let day_first = glib::DateTime::from_local(2001, 1, 2, 0, 0, 0.0).ok().and_then(|d| d.format("%x").ok()).is_some_and(|s| s.trim_start_matches('0').starts_with('2') && !s.starts_with("2001"));
    let r = chartizer_ffi::call(&json!({"fn": "dateParse", "text": text, "dayFirst": day_first}));
    let n = |k: &str| r[k].as_i64().map(|x| x as i32);
    let mins = n("minutes")?;
    glib::DateTime::from_local(n("y")?, n("m")?, n("d")?, mins / 60, mins % 60, 0.0).ok().map(|x| x.to_unix())
}
