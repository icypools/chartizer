//! The pointer, fingers and keys on the charts. What each does is the core's: on the lines between charts and on which
//! chart (`windowPointer`), then on the chart itself (pointer.rs there). This passes it on.

use crate::{events, legend, series, shortcuts, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// Whether a finger made the gesture: the core's grab zones are wider for it.
fn touched(g: &impl IsA<gtk::EventController>) -> bool {
    g.current_event_device().is_some_and(|d| d.source() == gdk::InputSource::Touchscreen)
}

/// The pointer in the window ("move", "down", "up", "double"): whether a line between charts takes it, and the chart under
/// it.
fn told(ui: &Ui, phase: &str, (x, y): (f64, f64), touch: bool) -> Value {
    let r = ui.here(json!({"fn": "windowPointer", "phase": phase, "x": x, "y": y, "w": ui.area.width(), "h": ui.area.height(), "touch": touch}));
    if r["moved"] == true {
        ui.area.queue_draw();
    }
    r
}

fn chart_of(r: &Value) -> usize {
    r["chart"].as_u64().unwrap_or(0) as usize
}

/// Makes the chart under a point the active one; the point in its coordinates.
fn activate_at(ui: &Rc<Ui>, at: (f64, f64)) -> (f64, f64) {
    let under = chart_of(&told(ui, "move", at, false));
    activate(ui, under);
    ui.grid.borrow().local(ui.active(), at)
}

fn activate(ui: &Rc<Ui>, chart: usize) {
    if chart != ui.active() {
        ui.with(|s| s.chart.hover = None);
        ui.does(json!({"op": "activate", "cell": chart}));
    }
}

/// A gesture's answer: the card of the event clicked, and what is read off the chart.
pub fn after(ui: &Rc<Ui>, r: &Value) {
    if r["event"].is_object() {
        events::card(ui, &r["event"]);
    }
    if let Some(f) = ui.refresh_tools.borrow().as_ref() {
        f();
    }
    ui.redraw();
}

/// The crosshair in the chart under the pointer (`None`: in none), and the cursor that says what a press would do.
pub fn hover(ui: &Rc<Ui>, at: Option<(f64, f64)>) {
    ui.grid.borrow_mut().pointer = at;
    let r = at.map(|at| told(ui, "move", at, false)).unwrap_or_default();
    if r["divider"].is_object() {
        return ui.area.set_cursor_from_name(Some(if r["divider"]["vertical"] == true { "col-resize" } else { "row-resize" }));
    }
    let under = at.map(|at| (chart_of(&r), at));
    for (i, c) in ui.charts().into_iter().enumerate() {
        let point = under.filter(|u| u.0 == i).map(|u| ui.grid.borrow().local(i, u.1));
        chartizer_ffi::charts::with(c, |s| s.chart.hover = point);
        if i == ui.active() {
            let shape = point.and_then(|(x, y)| ui.with(|s| s.cursor_at(x, y)).flatten());
            ui.area.set_cursor_from_name(shape.map(|s| if s == "hand" { "pointer" } else { "row-resize" }));
        }
    }
    legend::show(ui);
    legend::speak(ui);
    ui.area.queue_draw();
}

pub fn install(ui: &Rc<Ui>) {
    let area = &ui.area;
    let drag = gtk::GestureDrag::new();
    let dividing = Rc::new(Cell::new(false));
    let (u, d) = (ui.clone(), dividing.clone());
    drag.connect_drag_begin(move |g, x, y| {
        let on = told(&u, "down", (x, y), touched(g));
        d.set(on["dragging"] == true);
        if !d.get() {
            activate(&u, chart_of(&on));
            let (x, y) = u.grid.borrow().local(u.active(), (x, y));
            u.cmd(json!({"cmd": "pointerDown", "x": x, "y": y, "touch": touched(g)}));
        }
    });
    let (u, d) = (ui.clone(), dividing.clone());
    drag.connect_drag_update(move |g, dx, dy| {
        let Some(at) = g.start_point().map(|(x, y)| (x + dx, y + dy)) else { return };
        if d.get() {
            told(&u, "move", at, touched(g));
            return;
        }
        let (x, y) = u.grid.borrow().local(u.active(), at);
        u.cmd(json!({"cmd": "pointerMove", "x": x, "y": y}));
        u.area.queue_draw();
    });
    let u = ui.clone();
    drag.connect_drag_end(move |g, dx, dy| {
        if dividing.replace(false) {
            let (x, y) = g.start_point().unwrap_or_default();
            told(&u, "up", (x + dx, y + dy), touched(g));
        } else {
            after(&u, &u.cmd(json!({"cmd": "pointerUp"})));
        }
    });
    area.add_controller(drag);

    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    let u = ui.clone();
    scroll.connect_scroll(move |c, dx, dy| {
        let at = u.grid.borrow().pointer;
        if let Some(at) = at {
            activate_at(&u, at);
        }
        after(&u, &u.cmd(json!({"cmd": "wheel", "dx": -dx, "dy": -dy, "precise": c.unit() == gdk::ScrollUnit::Surface})));
        glib::Propagation::Stop
    });
    area.add_controller(scroll);

    // Two fingers on a touchpad or a touchscreen.
    let pinch = gtk::GestureZoom::new();
    let from = Rc::new(Cell::new((0.0, 0.0)));
    let (u, start) = (ui.clone(), from.clone());
    pinch.connect_begin(move |g, _| start.set(g.bounding_box_center().map(|at| activate_at(&u, at)).unwrap_or_default()));
    let u = ui.clone();
    pinch.connect_scale_changed(move |_, m| {
        let (x, y) = from.get();
        u.cmd(json!({"cmd": "pinch", "x": x, "y": y, "magnification": m}));
        u.area.queue_draw();
    });
    let u = ui.clone();
    pinch.connect_end(move |_, _| after(&u, &u.cmd(json!({"cmd": "pinchEnd"}))));
    area.add_controller(pinch);

    let motion = gtk::EventControllerMotion::new();
    let u = ui.clone();
    motion.connect_motion(move |_, x, y| hover(&u, Some((x, y))));
    let u = ui.clone();
    motion.connect_leave(move |_| hover(&u, None));
    area.add_controller(motion);

    let click = gtk::GestureClick::new();
    let u = ui.clone();
    click.connect_released(move |g, n, x, y| {
        // A quick second click is a double click's, but for a picked tool: it places the next point.
        let counts = n == 1 || u.with(|s| s.chart.active_tool.is_some()) == Some(true);
        if counts && !told(&u, "move", (x, y), touched(g))["divider"].is_object() {
            u.area.grab_focus();
            let (x, y) = u.grid.borrow().local(u.active(), (x, y));
            after(&u, &u.cmd(json!({"cmd": "click", "x": x, "y": y, "touch": touched(g)})));
        }
    });
    let u = ui.clone();
    click.connect_pressed(move |g, n, x, y| {
        if n == 2 && !told(&u, "double", (x, y), touched(g))["divider"].is_object() {
            let (x, y) = u.grid.borrow().local(u.active(), (x, y));
            after(&u, &u.cmd(json!({"cmd": "doubleClick", "x": x, "y": y})));
        }
    });
    area.add_controller(click);

    // Right-click, or press and hold with a finger: the chart's menu.
    let menu = {
        let u = ui.clone();
        move |x: f64, y: f64| {
            let at = activate_at(&u, (x, y));
            series::menu(&u, (x, y), at);
        }
    };
    let right = gtk::GestureClick::builder().button(3).build();
    let m = menu.clone();
    right.connect_pressed(move |_, _, x, y| m(x, y));
    area.add_controller(right);
    let hold = gtk::GestureLongPress::builder().touch_only(true).build();
    hold.connect_pressed(move |g, x, y| {
        // The finger opened the menu: it doesn't drag the chart or click it as well.
        g.set_state(gtk::EventSequenceState::Claimed);
        menu(x, y);
    });
    area.add_controller(hold);

    // The chart's own keys.
    let keys = gtk::EventControllerKey::new();
    let u = ui.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if shortcuts::pressed("stopDrawing", key, mods) {
            after(&u, &u.cmd(json!({"cmd": "escape"})));
        } else if shortcuts::pressed("delete", key, mods) {
            series::run(&u, "deleteDrawing", "");
        } else {
            return glib::Propagation::Proceed;
        }
        glib::Propagation::Stop
    });
    area.add_controller(keys);
}
