//! The price scale controls (ScaleControls.swift): a small capsule of toggles at the chart's bottom right, beside the
//! price axis: "%", "log", "invert", "ETH" (extended hours, only for symbols that have them) and "auto"
//! (auto-fit). A drag on the price axis stretches or squeezes the scale (auto-fit goes off); a double-click on the
//! axis puts auto-fit back. The switches are saved with the chart settings (chart.json), ETH in prefs.json.
//! Debug hook: CHARTIZER_SCALE=invert,log,percent,noauto,stretch,pane (applied once after the first load; `stretch` drags
//! the axis by 120 points, `pane` the first indicator pane's axis).

use crate::{env, Shared, Ui};
use adw::prelude::*;
use chartizer_core::chart::{AXIS_WIDTH, TIME_AXIS_HEIGHT};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct Capsule {
    pub widget: gtk::Box,
    /// The core's chips by their `setScale` key.
    chips: Rc<RefCell<Vec<(String, gtk::ToggleButton)>>>,
    /// The chart's time zone in the corner under the price axis (TimeZoneCornerButton); a click opens the picker.
    pub zone: gtk::Button,
}

const CSS: &str = "
.scale-capsule { border-radius: 999px; padding: 2px; background-color: alpha(@window_bg_color, 0.94); box-shadow: 0 1px 3px alpha(black, 0.18); }
.zone-corner { padding: 0; min-height: 0; min-width: 0; font-size: 0.72em; font-weight: 500; border-radius: 4px; }
.grid-pin { padding: 1px 7px; min-height: 0; border-radius: 999px; font-size: 0.75em; background-color: alpha(@window_bg_color, 0.94); }
.source-label { padding: 3px 10px; color: alpha(@window_fg_color, 0.65); }
.scale-capsule button { min-height: 20px; min-width: 22px; padding: 0 7px; border-radius: 999px; font-size: 0.82em; }
";

pub fn capsule() -> Capsule {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(d) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let widget = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(1)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["scale-capsule"])
        .build();
    let c = Capsule {
        chips: Rc::default(),
        widget,
        zone: gtk::Button::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .width_request(AXIS_WIDTH as i32 - 4)
            .height_request(TIME_AXIS_HEIGHT as i32 - 4)
            .css_classes(["flat", "zone-corner"])
            .build(),
    };
    place(&c, 0.0, 0.0);
    c
}

/// The active chart's distance from the area's right and bottom edges (0 for one chart).
fn inset(st: &crate::State) -> (f64, f64) {
    let (w, h) = st.grid.size;
    match st.grid.frames.get(st.grid.active) {
        Some(f) if st.grid.frames.len() > 1 => ((w - f.0 - f.2).max(0.0), (h - f.1 - f.3).max(0.0)),
        _ => (0.0, 0.0),
    }
}

/// From the draw: the capsule and the zone corner where the frames just laid out put the active chart, on the next
/// idle and only when that moved them.
pub fn place_for(st: &crate::State, c: &Capsule) {
    let (right, bottom) = inset(st);
    if c.zone.margin_end() == right as i32 + 2 && c.zone.margin_bottom() == bottom as i32 + 2 {
        return;
    }
    let c = c.clone();
    gtk::glib::idle_add_local_once(move || place(&c, right, bottom));
}

/// Keeps the capsule at the active chart's bottom right (`right`, `bottom`: the chart's distance from the area's edges).
fn place(c: &Capsule, right: f64, bottom: f64) {
    c.widget.set_margin_end((right + AXIS_WIDTH + 6.0) as i32);
    c.widget.set_margin_bottom((bottom + TIME_AXIS_HEIGHT + 6.0) as i32);
    c.zone.set_margin_end(right as i32 + 2);
    c.zone.set_margin_bottom(bottom as i32 + 2);
}

pub fn install(state: &Shared, ui: &Rc<Ui>) {
    let c = &ui.scale;
    {
        let (state, ui) = (state.clone(), ui.clone());
        c.zone.connect_clicked(move |_| crate::prefs::open_zone(&state, &ui));
    }
    refresh(state, ui);
}

/// Runs a `setScale` (or a scale drag / reset) and applies what it changed.
pub fn set(state: &Shared, ui: &Rc<Ui>, v: Value) -> Value {
    let r = state.borrow_mut().s.command(&v);
    after(state, ui, &r);
    r
}

fn after(state: &Shared, ui: &Rc<Ui>, r: &Value) {
    if r["prefs"].is_object() {
        crate::prefs::apply_all(state, &r["prefs"]);
        crate::prefs::save(state);
    }
    crate::settings::save(state);
    if r["reload"] == true {
        crate::load(state, ui);
    }
    ui.area.queue_draw();
    refresh(state, ui);
}

/// One of the core's chips as a toggle in the capsule.
fn chip(state: &Shared, ui: &Rc<Ui>, x: &Value) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::builder().label(x["label"].as_str().unwrap_or("")).tooltip_text(x["tip"].as_str().unwrap_or("")).css_classes(["flat"]).build();
    let (state, ui, key) = (state.clone(), ui.clone(), x["key"].as_str().unwrap_or("").to_string());
    ui.scale.widget.append(&b);
    b.connect_toggled(move |b| {
        if !ui.syncing.get() {
            let mut v = json!({"cmd":"setScale"});
            v[key.as_str()] = json!(b.is_active());
            // After the click: a chip that goes with the change isn't removed under it.
            let (state, ui) = (state.clone(), ui.clone());
            gtk::glib::idle_add_local_once(move || {
                set(&state, &ui, v);
            });
        }
    });
    b
}

/// The toggles from the active chart, and the capsule over it.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let (r, right, bottom, zone, zone_tip) = {
        let mut st = state.borrow_mut();
        let r = st.s.command(&json!({"cmd":"scale","platform":"linux"}));
        let z = st.s.zone_corner();
        let mut zone = z["zone"].as_str().unwrap_or("").to_string();
        if let Some(second) = z["zone2"].as_str() {
            zone = format!("{zone}\n{second}");
        }
        let zone_tip = z["zoneTip"].as_str().unwrap_or("").to_string();
        let (right, bottom) = inset(&st);
        (r, right, bottom, zone, zone_tip)
    };
    let c = &ui.scale;
    if c.zone.label().as_deref() != Some(zone.as_str()) {
        c.zone.set_label(&zone);
    }
    c.zone.set_tooltip_text(Some(&zone_tip));
    let was = ui.syncing.replace(true);
    let chips: Vec<&Value> = r["chips"].as_array().into_iter().flatten().collect();
    if !c.chips.borrow().iter().map(|(k, _)| k.as_str()).eq(chips.iter().filter_map(|x| x["key"].as_str())) {
        while let Some(old) = c.widget.first_child() {
            c.widget.remove(&old);
        }
        *c.chips.borrow_mut() = chips.iter().map(|x| (x["key"].as_str().unwrap_or("").to_string(), chip(state, ui, x))).collect();
    }
    for ((_, b), x) in c.chips.borrow().iter().zip(&chips) {
        b.set_active(x["on"] == true);
    }
    ui.syncing.set(was);
    place(c, right, bottom);
}

thread_local! {
    static HOOK_DONE: Cell<bool> = const { Cell::new(false) };
}

fn drag(s: &mut chartizer_core::session::Session, x: f64, y: f64) {
    s.pointer_down(x, y, false);
    s.pointer_move(x, y + 120.0);
    s.pointer_up();
}

/// Debug hook CHARTIZER_SCALE (once, after the first load): the switches named, and `stretch` (an axis drag).
pub fn debug_hook(state: &Shared, ui: &Rc<Ui>) {
    let Some(spec) = env("CHARTIZER_SCALE") else { return };
    if HOOK_DONE.with(|d| d.replace(true)) {
        return;
    }
    let (state, ui) = (state.clone(), ui.clone());
    crate::ci::after(std::time::Duration::from_millis(700), move || {
        for item in spec.split(',').map(str::trim) {
            let mut st = state.borrow_mut();
            match item {
                "invert" | "inverted" => {
                    st.s.command(&json!({"cmd":"setScale","inverted":true}));
                }
                "log" => {
                    st.s.command(&json!({"cmd":"setScale","log":true}));
                }
                "percent" | "pct" => {
                    st.s.command(&json!({"cmd":"setScale","percent":true}));
                }
                "noauto" => {
                    st.s.command(&json!({"cmd":"setScale","autoScale":false}));
                }
                "stretch" => {
                    let (w, h) = st.s.size;
                    let p = st.s.chart.plot_rect(w, h);
                    let x = p.max_x() + AXIS_WIDTH / 2.0;
                    let y = p.y + p.h / 2.0;
                    drag(&mut st.s, x, y);
                }
                // The first indicator pane under the chart squeezed on its axis (a drag 120 points down).
                "pane" => {
                    let (w, h) = st.s.size;
                    let p = st.s.chart.plot_rect(w, h);
                    let (x, y) = (p.max_x() + AXIS_WIDTH / 2.0, p.max_y() + 20.0);
                    drag(&mut st.s, x, y);
                }
                _ => {}
            }
        }
        ui.area.queue_draw();
        refresh(&state, &ui);
    });
}
