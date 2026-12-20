//! The price scale controls (ScaleControls.swift): a small capsule of toggles at the chart's bottom right, beside the
//! price axis: "%", "log", "inv" (inverted), "ETH" (extended hours, only for symbols that have them) and "auto"
//! (auto-fit). A drag on the price axis stretches or squeezes the scale (auto-fit goes off); a double-click on the
//! axis puts auto-fit back. The switches are saved with the chart settings (chart.json), ETH in prefs.json.
//! Debug hook: CHARTIZER_SCALE=invert,log,percent,noauto,stretch,pane (applied once after the first load; `stretch` drags
//! the axis by 120 points, `pane` the first indicator pane's axis).

use crate::{env, Shared, Ui};
use adw::prelude::*;
use chartizer_core::chart::{AXIS_WIDTH, TIME_AXIS_HEIGHT};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Capsule {
    pub widget: gtk::Box,
    percent: gtk::ToggleButton,
    log: gtk::ToggleButton,
    inverted: gtk::ToggleButton,
    eth: gtk::ToggleButton,
    auto: gtk::ToggleButton,
    /// The chart's time zone in the corner under the price axis (TimeZoneCornerButton); a click opens the picker.
    pub zone: gtk::Button,
}

const CSS: &str = "
.scale-capsule { border-radius: 999px; padding: 2px; background-color: alpha(@window_bg_color, 0.94); box-shadow: 0 1px 3px alpha(black, 0.18); }
.zone-corner { padding: 0; min-height: 0; min-width: 0; font-size: 0.72em; font-weight: 500; border-radius: 4px; }
.source-label { padding: 3px 10px; color: alpha(@window_fg_color, 0.65); }
.scale-capsule button { min-height: 20px; min-width: 22px; padding: 0 7px; border-radius: 999px; font-size: 0.82em; }
";

pub fn capsule() -> Capsule {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(d) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let t = |label: &str, tip: &str| gtk::ToggleButton::builder().label(label).tooltip_text(tip).css_classes(["flat"]).build();
    let widget = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(1)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["scale-capsule"])
        .build();
    let c = Capsule {
        percent: t("%", "Percent scale"),
        log: t("log", "Logarithmic scale"),
        inverted: t("inv", "Invert scale"),
        eth: t("ETH", "Extended trading hours"),
        auto: t("auto", "Auto-fit the price scale"),
        widget,
        zone: gtk::Button::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .width_request(AXIS_WIDTH as i32 - 4)
            .height_request(TIME_AXIS_HEIGHT as i32 - 4)
            .css_classes(["flat", "zone-corner"])
            .build(),
    };
    for b in [&c.percent, &c.log, &c.inverted, &c.eth, &c.auto] {
        c.widget.append(b);
    }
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
    for (b, key) in [(&c.percent, "percent"), (&c.log, "log"), (&c.inverted, "inverted"), (&c.eth, "eth"), (&c.auto, "autoScale")] {
        let (state, ui) = (state.clone(), ui.clone());
        b.connect_toggled(move |b| {
            if ui.syncing.get() {
                return;
            }
            let mut v = json!({"cmd":"setScale"});
            v[key] = json!(b.is_active());
            set(&state, &ui, v);
        });
    }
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
    if r["prefs"] == true {
        // ETH is an app-wide pref: every chart of the grid takes it.
        crate::prefs::apply_all(state, &json!({"chart.eth": r["eth"]}));
        crate::prefs::save(state);
    }
    crate::settings::save(state);
    if r["reload"] == true {
        crate::load(state, ui);
    }
    ui.area.queue_draw();
    refresh(state, ui);
}

/// The toggles from the active chart, and the capsule over it.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let (r, right, bottom, zone, zone_title) = {
        let mut st = state.borrow_mut();
        let r = st.s.command(&json!({"cmd":"scale"}));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let mut zone = chartizer_core::timezones::abbr(st.s.chart.tz, now);
        if let Some(second) = st.s.own_second_zone() {
            zone = format!("{zone}\n{}", chartizer_core::timezones::abbr(second, now));
        }
        let zone_title = chartizer_core::timezones::title(&st.s.prefs.time_zone, &st.s.symbol);
        let (right, bottom) = inset(&st);
        (r, right, bottom, zone, zone_title)
    };
    let c = &ui.scale;
    if c.zone.label().as_deref() != Some(zone.as_str()) {
        c.zone.set_label(&zone);
    }
    c.zone.set_tooltip_text(Some(&format!("Time zone: {zone_title}")));
    let was = ui.syncing.replace(true);
    c.percent.set_active(r["percent"] == true);
    c.log.set_active(r["log"] == true);
    c.inverted.set_active(r["inverted"] == true);
    c.eth.set_active(r["eth"] == true);
    c.eth.set_visible(r["ethApplies"] == true);
    c.auto.set_active(r["autoScale"] == true);
    ui.syncing.set(was);
    place(c, right, bottom);
}

/// Whether a point of the area is on the active chart's price axis (beside the price chart).
pub fn on_axis(st: &crate::State, x: f64, y: f64) -> bool {
    let (x, y) = crate::grid::local(st, x, y);
    let p = st.s.chart.plot_rect(st.s.size.0, st.s.size.1);
    x >= p.max_x() && y >= p.y && y <= p.max_y()
}

/// Double-click on the price axis: auto-fit back on.
pub fn reset(state: &Shared, ui: &Rc<Ui>) {
    set(state, ui, json!({"cmd":"resetScale"}));
}

thread_local! {
    static HOOK_DONE: Cell<bool> = const { Cell::new(false) };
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
                    if st.s.command(&json!({"cmd":"scaleDragBegin","x":x,"y":y}))["axis"] == true {
                        st.s.command(&json!({"cmd":"scaleDragTo","dy":120}));
                    }
                    st.s.command(&json!({"cmd":"scaleDragEnd"}));
                }
                // The first indicator pane under the chart squeezed on its axis (a drag 120 points down).
                "pane" => {
                    let (w, h) = st.s.size;
                    let p = st.s.chart.plot_rect(w, h);
                    let (x, y) = (p.max_x() + AXIS_WIDTH / 2.0, p.max_y() + 20.0);
                    if st.s.command(&json!({"cmd":"paneAxisBegin","x":x,"y":y}))["pane"].is_u64() {
                        st.s.command(&json!({"cmd":"paneAxisTo","dy":120}));
                        st.s.command(&json!({"cmd":"paneAxisEnd"}));
                    }
                }
                _ => {}
            }
        }
        ui.area.queue_draw();
        refresh(&state, &ui);
    });
}
