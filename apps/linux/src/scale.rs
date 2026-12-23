//! The price scale controls (ScaleControls.swift): a small capsule of toggles at the chart's bottom right, beside the
//! price axis: "%", "log", "invert", "ETH" (extended hours, only for symbols that have them) and "auto"
//! (auto-fit). A drag on the price axis stretches or squeezes the scale (auto-fit goes off); a double-click on the
//! axis puts auto-fit back.
//! Debug hook: CHARTIZER_SCALE=invert,log,percent,noauto,stretch,pane (applied after the first load; `stretch` drags
//! the axis by 120 points, `pane` the first indicator pane's axis).

use crate::{env, Ui};
use adw::prelude::*;
use chartizer_core::chart::{AXIS_WIDTH, TIME_AXIS_HEIGHT};
use serde_json::{json, Value};
use std::cell::RefCell;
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
    crate::widgets::css(CSS);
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
    put(&c, 0.0, 0.0);
    c
}

/// From the draw: the capsule and the zone corner where the active chart is, on the next idle and only when they moved.
pub fn place(ui: &Ui) {
    let (f, size) = { let g = ui.grid.borrow(); (g.frame(ui.active()), g.size) };
    let (right, bottom) = ((size.0 - f.0 - f.2).max(0.0), (size.1 - f.1 - f.3).max(0.0));
    let c = ui.scale.clone();
    if (c.zone.margin_end(), c.zone.margin_bottom()) != (right as i32 + 2, bottom as i32 + 2) {
        gtk::glib::idle_add_local_once(move || put(&c, right, bottom));
    }
}

/// Keeps the capsule at the active chart's bottom right (`right`, `bottom`: the chart's distance from the area's edges).
fn put(c: &Capsule, right: f64, bottom: f64) {
    c.widget.set_margin_end((right + AXIS_WIDTH + 6.0) as i32);
    c.widget.set_margin_bottom((bottom + TIME_AXIS_HEIGHT + 6.0) as i32);
    c.zone.set_margin_end(right as i32 + 2);
    c.zone.set_margin_bottom(bottom as i32 + 2);
}

pub fn install(ui: &Rc<Ui>) {
    let c = &ui.scale;
    {
        let ui = ui.clone();
        c.zone.connect_clicked(move |_| crate::prefs::open_zone(&ui));
    }
    refresh(ui);
}

/// One of the core's chips as a toggle in the capsule.
fn chip(ui: &Rc<Ui>, x: &Value) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::builder().label(x["label"].as_str().unwrap_or("")).tooltip_text(x["tip"].as_str().unwrap_or("")).css_classes(["flat"]).build();
    let (ui, key) = (ui.clone(), x["key"].as_str().unwrap_or("").to_string());
    ui.scale.widget.append(&b);
    b.connect_toggled(move |b| {
        if !ui.syncing.get() {
            let mut v = json!({"cmd":"setScale"});
            v[key.as_str()] = json!(b.is_active());
            // After the click: a chip that goes with the change isn't removed under it.
            let ui = ui.clone();
            gtk::glib::idle_add_local_once(move || _ = ui.cmd(v));
        }
    });
    b
}

/// The toggles and the zone corner from the active chart.
pub fn refresh(ui: &Rc<Ui>) {
    let (r, z) = (ui.cmd(json!({"cmd": "scale", "platform": "linux"})), ui.with(|s| s.zone_corner()).unwrap_or_default());
    let zone = [z["zone"].as_str(), z["zone2"].as_str()].into_iter().flatten().collect::<Vec<_>>().join("\n");
    let c = &ui.scale;
    if c.zone.label().as_deref() != Some(zone.as_str()) {
        c.zone.set_label(&zone);
    }
    c.zone.set_tooltip_text(z["zoneTip"].as_str());
    let was = ui.syncing.replace(true);
    let chips: Vec<&Value> = r["chips"].as_array().into_iter().flatten().collect();
    if !c.chips.borrow().iter().map(|(k, _)| k.as_str()).eq(chips.iter().filter_map(|x| x["key"].as_str())) {
        crate::widgets::clear(&c.widget);
        *c.chips.borrow_mut() = chips.iter().map(|x| (x["key"].as_str().unwrap_or("").to_string(), chip(ui, x))).collect();
    }
    for ((_, b), x) in c.chips.borrow().iter().zip(&chips) {
        b.set_active(x["on"] == true);
    }
    ui.syncing.set(was);
}

/// Debug hook CHARTIZER_SCALE (after the first load): the switches named, and an axis dragged.
pub fn debug_hook(ui: &Rc<Ui>) {
    let Some(spec) = env("CHARTIZER_SCALE") else { return };
    let ui = ui.clone();
    crate::ci::after(std::time::Duration::from_millis(700), move || {
        let Some(plot) = ui.with(|s| s.chart.plot_rect(s.size.0, s.size.1)) else { return };
        let x = plot.max_x() + AXIS_WIDTH / 2.0;
        // 120 points down the axis.
        let drag = |y: f64| {
            ui.cmd(json!({"cmd": "pointerDown", "x": x, "y": y}));
            ui.cmd(json!({"cmd": "pointerMove", "x": x, "y": y + 120.0}));
            ui.cmd(json!({"cmd": "pointerUp"}));
        };
        for item in spec.split(',').map(str::trim) {
            match item {
                "invert" => _ = ui.cmd(json!({"cmd": "setScale", "inverted": true})),
                "log" => _ = ui.cmd(json!({"cmd": "setScale", "log": true})),
                "percent" => _ = ui.cmd(json!({"cmd": "setScale", "percent": true})),
                "noauto" => _ = ui.cmd(json!({"cmd": "setScale", "autoScale": false})),
                "stretch" => drag(plot.y + plot.h / 2.0),
                "pane" => drag(plot.max_y() + 20.0),
                _ => {}
            }
        }
        refresh(&ui);
        ui.area.queue_draw();
    });
}
