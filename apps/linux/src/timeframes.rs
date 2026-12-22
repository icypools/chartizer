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

fn long_names(tf: &Value) -> Vec<(String, String)> {
    tf["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["intervals"].as_array().cloned().unwrap_or_default())
        .map(|i| (i["name"].as_str().unwrap_or("").to_string(), i["long"].as_str().unwrap_or("").to_string()))
        .collect()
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
    let cur = tf["current"].as_str().unwrap_or("").to_string();
    let longs = long_names(&tf);
    let long = |n: &str| longs.iter().find(|(k, _)| k == n).map(|(_, l)| l.clone()).unwrap_or_default();
    let chips = &ui.tf.chips;
    while let Some(c) = chips.first_child() {
        chips.remove(&c);
    }
    // The core's chips (the starred timeframes and the current one, in order), as on every platform.
    let favs: Vec<String> = tf["chips"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str().map(String::from)).collect();
    for f in &favs {
        let b = gtk::ToggleButton::builder().label(f.as_str()).active(*f == cur).visible(*f == cur || !ui.tf.compact.get()).tooltip_text(long(f)).build();
        b.add_css_class("numeric");
        let (state, ui, name) = (state.clone(), ui.clone(), f.clone());
        b.connect_clicked(move |_| pick(&state, &ui, &name));
        chips.append(&b);
    }
    // A timeframe that isn't starred shows on the picker button itself.
    if favs.contains(&cur) || cur.is_empty() {
        ui.tf.picker.set_icon_name("pan-down-symbolic");
    } else {
        ui.tf.picker.set_label(&cur);
        ui.tf.picker.set_always_show_arrow(true);
    }
    ui.tf.picker.set_tooltip_text(Some(&chartizer_core::words::named("timeframesNow", &long(&cur))));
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
        let inside = g["intervals"].as_array().is_some_and(|a| a.iter().any(|i| i["name"].as_str() == Some(cur.as_str())));
        let head_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        head_box.append(&gtk::Image::from_icon_name(if folded { "pan-end-symbolic" } else { "pan-down-symbolic" }));
        let text = if folded && inside { format!("{title} · {cur}") } else { title.clone() };
        head_box.append(&gtk::Label::builder().label(text).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
        let head = gtk::Button::builder()
            .child(&head_box)
            .css_classes(["flat"])
            .margin_top(4)
            .tooltip_text(chartizer_core::words::named(if folded { "showNamed" } else { "hideNamed" }, &title))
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
    let count = gtk::SpinButton::with_range(1.0, 1439.0, 1.0);
    count.set_tooltip_text(Some(crate::w("timeframeCountHelp")));
    let units: Vec<(String, String)> = tf["units"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| (u["suffix"].as_str().unwrap_or("").to_string(), u["name"].as_str().unwrap_or("").to_string()))
        .collect();
    let unit = gtk::DropDown::from_strings(&units.iter().map(|u| u.1.as_str()).collect::<Vec<_>>());
    unit.set_tooltip_text(Some(crate::w("timeframeUnit")));
    let add = gtk::Button::builder().label(crate::w("add")).tooltip_text(crate::w("addTimeframeHelp")).build();
    let error = gtk::Label::builder().xalign(0.0).wrap(true).max_width_chars(30).css_classes(["caption", "error"]).margin_start(10).margin_end(10).visible(false).build();
    {
        let (state, ui, count, unit, error) = (state.clone(), ui.clone(), count.clone(), unit.clone(), error.clone());
        add.connect_clicked(move |_| {
            let suffix = units.get(unit.selected() as usize).map(|u| u.0.clone()).unwrap_or_default();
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

/// Stars or unstars a timeframe, saves prefs.json and gives every chart of the grid the same stars.
pub fn toggle_star(state: &Shared, ui: &Rc<Ui>, name: &str) {
    let r = state.borrow_mut().s.command(&json!({"cmd":"toggleFavorite","interval": name}));
    if r["changed"] != true {
        return;
    }
    crate::prefs::apply_all(state, &json!({"tf.favorites": r["favorites"]}));
    crate::prefs::save(state);
    let (state, ui) = (state.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        refresh(&state, &ui);
        fill_list(&state, &ui);
    });
}
