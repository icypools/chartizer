//! The timeframe controls (TimeframePicker.swift): the starred timeframes as chips beside a button whose popover lists
//! all of them, grouped (Minutes, Hours, Days, Weeks, Months), each with a star. A click on a row switches the chart;
//! a click on a star stars or unstars it. A group's heading folds it; "Add Timeframe" at the bottom adds one of the
//! person's own (any whole number of minutes, hours, days, weeks or months), which has a remove button. Stars,
//! added timeframes and folded groups are saved to prefs.json ("tf.favorites", "tf.custom", "tf.collapsed"); Reset
//! to defaults restores the shipped ones. Debug hook: CHARTIZER_POPUP=timeframes opens the popover.

use crate::{load, Shared, Ui};
use adw::prelude::*;
use chartizer_core::Interval;
use gtk::glib;
use serde_json::{json, Value};
use std::rc::Rc;

pub struct Widgets {
    pub chips: gtk::Box,
    pub picker: gtk::MenuButton,
    list: gtk::Box,
    /// The bar is short of room (toolbar.rs): only the current timeframe's chip shows.
    compact: std::cell::Cell<bool>,
}

impl Widgets {
    pub fn set_compact(&self, on: bool) {
        self.compact.set(on);
        let mut c = self.chips.first_child();
        while let Some(w) = c {
            w.set_visible(!on || w.downcast_ref::<gtk::ToggleButton>().is_some_and(|b| b.is_active()));
            c = w.next_sibling();
        }
    }

    /// In compact mode: shows the starred chips again, first to last, for as long as `fits` says the bar has room.
    pub fn grow(&self, fits: impl Fn() -> bool) {
        let mut c = self.chips.first_child();
        while let Some(w) = c {
            if !w.is_visible() {
                w.set_visible(true);
                if !fits() {
                    w.set_visible(false);
                    return;
                }
            }
            c = w.next_sibling();
        }
    }
}

/// The widgets, before the window's state exists (`install` wires them).
pub fn widgets() -> Widgets {
    let chips = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).css_classes(["linked"]).valign(gtk::Align::Center).build();
    let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(0).margin_top(4).margin_bottom(6).build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(560)
        .min_content_width(240)
        .build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    let picker = gtk::MenuButton::builder().popover(&pop).icon_name("pan-down-symbolic").tooltip_text(crate::w("allTimeframes")).build();
    Widgets { chips, picker, list, compact: Default::default() }
}

pub fn install(state: &Shared, ui: &Rc<Ui>) {
    if let Some(pop) = ui.tf.picker.popover() {
        let (state, ui) = (state.clone(), ui.clone());
        pop.connect_show(move |_| fill_list(&state, &ui));
    }
    refresh(state, ui);
}

fn timeframes(state: &Shared) -> Value {
    state.borrow_mut().s.command(&json!({"cmd":"timeframes"}))
}

/// Switches the active chart to `name`.
fn pick(state: &Shared, ui: &Rc<Ui>, name: &str) {
    let Some(iv) = Interval::from_name(name) else { return };
    let changed = state.borrow().s.interval != iv;
    if changed {
        state.borrow_mut().s.interval = iv;
        load(state, ui);
    }
    // Rebuilt after the click's handler returns (the chip clicked is replaced).
    let (state, ui) = (state.clone(), ui.clone());
    glib::idle_add_local_once(move || refresh(&state, &ui));
}

/// Rebuilds the chips from the stars and marks the current timeframe.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let tf = timeframes(state);
    let cur = tf["current"].as_str().unwrap_or("");
    let chips = &ui.tf.chips;
    while let Some(c) = chips.first_child() {
        chips.remove(&c);
    }
    // The core's chips (the starred timeframes and the current one, in order), as on every platform.
    for c in tf["chips"].as_array().into_iter().flatten() {
        let (f, long) = (c["name"].as_str().unwrap_or(""), c["long"].as_str().unwrap_or(""));
        let b = gtk::ToggleButton::builder().label(f).active(f == cur).visible(f == cur || !ui.tf.compact.get()).tooltip_text(long).build();
        if f == cur {
            ui.tf.picker.set_tooltip_text(Some(&chartizer_core::words::named("timeframesNow", long)));
        }
        b.add_css_class("numeric");
        let (state, ui, name) = (state.clone(), ui.clone(), f.to_string());
        b.connect_clicked(move |_| pick(&state, &ui, &name));
        chips.append(&b);
    }
}

/// The popover's list: each group, each timeframe with its star.
fn fill_list(state: &Shared, ui: &Rc<Ui>) {
    let tf = timeframes(state);
    let cur = tf["current"].as_str().unwrap_or("").to_string();
    let list = &ui.tf.list;
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    for g in tf["groups"].as_array().into_iter().flatten() {
        let title = g["title"].as_str().unwrap_or("").to_string();
        let folded = g["collapsed"].as_bool().unwrap_or(false);
        // The heading folds its group (the current timeframe's row stays findable: the heading names it).
        let head_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        head_box.append(&gtk::Image::from_icon_name(if folded { "pan-end-symbolic" } else { "pan-down-symbolic" }));
        head_box.append(&gtk::Label::builder().label(g["heading"].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
        let head = gtk::Button::builder()
            .child(&head_box)
            .css_classes(["flat"])
            .margin_top(4)
            .tooltip_text(g["tip"].as_str().unwrap_or(""))
            .build();
        {
            let (state, ui, title) = (state.clone(), ui.clone(), title.clone());
            head.connect_clicked(move |_| edit(&state, &ui, json!({"cmd": "toggleTimeframeGroup", "title": title})));
        }
        list.append(&head);
        if folded {
            continue;
        }
        for i in g["intervals"].as_array().into_iter().flatten() {
            let name = i["name"].as_str().unwrap_or("").to_string();
            let starred = i["starred"].as_bool().unwrap_or(false);
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
            let label = gtk::Label::builder().label(i["long"].as_str().unwrap_or(&name)).xalign(0.0).hexpand(true).build();
            if name == cur {
                label.add_css_class("heading");
                label.add_css_class("accent");
            }
            let go = gtk::Button::builder().child(&label).css_classes(["flat"]).hexpand(true).build();
            {
                let (state, ui, name) = (state.clone(), ui.clone(), name.clone());
                go.connect_clicked(move |_| {
                    if let Some(p) = ui.tf.picker.popover() {
                        p.popdown();
                    }
                    pick(&state, &ui, &name);
                });
            }
            let star = gtk::Button::builder()
                .icon_name(if starred { "starred-symbolic" } else { "non-starred-symbolic" })
                .css_classes(["flat", "circular"])
                .tooltip_text(if starred { crate::w("removeFromFavorites") } else { crate::w("addToFavorites") })
                .valign(gtk::Align::Center)
                .build();
            {
                let (state, ui, name) = (state.clone(), ui.clone(), name.clone());
                star.connect_clicked(move |_| toggle_star(&state, &ui, &name));
            }
            row.append(&go);
            if i["custom"].as_bool() == Some(true) {
                let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat", "circular"]).tooltip_text(crate::w("removeTimeframe")).valign(gtk::Align::Center).build();
                let (state, ui, name) = (state.clone(), ui.clone(), name.clone());
                remove.connect_clicked(move |_| edit(&state, &ui, json!({"cmd": "removeTimeframe", "interval": name})));
                row.append(&remove);
            }
            row.append(&star);
            list.append(&row);
        }
    }
    // Add timeframe: a count and a unit.
    list.append(&gtk::Separator::builder().margin_top(6).margin_bottom(6).build());
    let add_row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).margin_start(8).margin_end(8).build();
    let count = gtk::SpinButton::with_range(1.0, tf["units"][0]["max"].as_f64().unwrap_or(1.0), 1.0);
    count.set_tooltip_text(Some(crate::w("timeframeCountHelp")));
    let units = tf["units"].as_array().cloned().unwrap_or_default();
    let unit = gtk::DropDown::from_strings(&units.iter().filter_map(|u| u["name"].as_str()).collect::<Vec<_>>());
    {
        let (count, units) = (count.clone(), units.clone());
        unit.connect_selected_notify(move |u| count.set_range(1.0, units.get(u.selected() as usize).and_then(|u| u["max"].as_f64()).unwrap_or(1.0)));
    }
    unit.set_tooltip_text(Some(crate::w("timeframeUnit")));
    let add = gtk::Button::builder().label(crate::w("add")).tooltip_text(crate::w("addTimeframeHelp")).build();
    let error = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(30).css_classes(["caption", "error"]).margin_start(10).margin_end(10).visible(false).build();
    {
        let (state, ui, count, unit, error) = (state.clone(), ui.clone(), count.clone(), unit.clone(), error.clone());
        add.connect_clicked(move |_| {
            let suffix = units.get(unit.selected() as usize).and_then(|u| u["suffix"].as_str()).unwrap_or("");
            let name = format!("{}{suffix}", count.value_as_int());
            let r = state.borrow_mut().s.command(&json!({"cmd": "addTimeframe", "interval": name}));
            match r["error"].as_str() {
                Some(e) => {
                    error.set_text(e);
                    error.set_visible(true);
                }
                None => took(&state, &ui, &r),
            }
        });
    }
    add_row.append(&gtk::Label::builder().label(crate::w("addTimeframe")).css_classes(["caption-heading", "dim-label"]).build());
    add_row.append(&count);
    add_row.append(&unit);
    add_row.append(&add);
    list.append(&add_row);
    list.append(&error);
}

/// Runs a picker edit on the chart's session and keeps its answer.
fn edit(state: &Shared, ui: &Rc<Ui>, cmd: Value) {
    let r = state.borrow_mut().s.command(&cmd);
    if r["changed"] == true {
        took(state, ui, &r);
    }
}

/// After a picker edit: every chart of the grid gets the same lists, prefs.json is saved and the picker redrawn.
fn took(state: &Shared, ui: &Rc<Ui>, r: &Value) {
    crate::prefs::apply_all(state, &json!({"tf.favorites": r["favorites"], "tf.custom": r["custom"], "tf.collapsed": r["collapsed"]}));
    crate::prefs::save(state);
    let (state, ui) = (state.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        refresh(&state, &ui);
        fill_list(&state, &ui);
    });
}

/// Stars or unstars a timeframe.
pub fn toggle_star(state: &Shared, ui: &Rc<Ui>, name: &str) {
    edit(state, ui, json!({"cmd": "toggleFavorite", "interval": name}));
}
