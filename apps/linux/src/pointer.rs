//! The mouse, a trackpad, fingers and keys on the charts. What each does is the core's (windows/pointer.rs): this passes on
//! what happened and draws again.

use crate::{legend, menus, shortcuts, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// Whether a finger made the gesture: the core's grab zones are wider for it.
fn touched(g: &impl IsA<gtk::EventController>) -> bool {
    g.current_event_device().is_some_and(|d| d.source() == gdk::InputSource::Touchscreen)
}

/// Tells the core what the pointer did at a point of the charts' area.
fn told(ui: &Rc<Ui>, phase: &str, (x, y): (f64, f64), mut more: Value) -> Value {
    (more["fn"], more["phase"], more["x"], more["y"]) = (json!("windowPointer"), json!(phase), json!(x), json!(y));
    (more["w"], more["h"]) = (json!(ui.area.width()), json!(ui.area.height()));
    let r = ui.here(more);
    if r["moved"] == true {
        legend::show(ui);
        legend::speak(ui);
        ui.area.queue_draw();
    }
    r
}

/// The same from a gesture.
fn from(ui: &Rc<Ui>, g: &impl IsA<gtk::EventController>, phase: &str, at: (f64, f64)) -> Value {
    told(ui, phase, at, json!({"touch": touched(g), "snap": g.current_event_state().contains(gdk::ModifierType::CONTROL_MASK)}))
}

/// What a click, a drag or a key may have changed around the charts.
pub fn after(ui: &Rc<Ui>) {
    if let Some(f) = ui.refresh_tools.borrow().as_ref() {
        f();
    }
    ui.redraw();
}

/// Ctrl went down or up.
pub fn snap(ui: &Rc<Ui>, now: gdk::ModifierType) {
    told(ui, "key", (0.0, 0.0), json!({"snap": now.contains(gdk::ModifierType::CONTROL_MASK)}));
}

/// The pointer at a point of the area ("move": the crosshair there) or a click there ("tap"), for the debug hooks.
pub fn act(ui: &Rc<Ui>, phase: &str, at: (f64, f64)) {
    told(ui, phase, at, json!({}));
    after(ui);
}

/// The chart's menu at a point of the area; that chart is the active one from then on.
pub fn menu(ui: &Rc<Ui>, (x, y): (f64, f64)) -> gtk::PopoverMenu {
    let items = ui.here(json!({"fn": "windowMenu", "menu": "chart", "x": x, "y": y, "w": ui.area.width(), "h": ui.area.height()}))["items"].take();
    ui.show_now();
    let u = ui.clone();
    menus::popup(&ui.area, &items, (x, y), move |it| u.run(crate::widgets::text(it, "id"), Value::Null))
}

pub fn install(ui: &Rc<Ui>) {
    let area = &ui.area;
    // A press, a drag and a click. (A press's "second" is known before or after it is one.)
    let (pressed, second) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let drag = gtk::GestureDrag::new();
    let (u, p, s) = (ui.clone(), pressed.clone(), second.clone());
    drag.connect_drag_begin(move |g, x, y| {
        u.area.grab_focus();
        from(&u, g, "down", (x, y));
        p.set(true);
        if s.take() {
            from(&u, g, "double", (x, y));
        }
    });
    let u = ui.clone();
    drag.connect_drag_update(move |g, dx, dy| {
        if let Some((x, y)) = g.start_point() {
            from(&u, g, "move", (x + dx, y + dy));
        }
    });
    let (u, p) = (ui.clone(), pressed.clone());
    drag.connect_drag_end(move |g, dx, dy| {
        p.set(false);
        // A second finger or the system may end it too.
        let lifted = g.current_event().is_some_and(|e| matches!(e.event_type(), gdk::EventType::ButtonRelease | gdk::EventType::TouchEnd));
        let (x, y) = g.start_point().unwrap_or_default();
        from(&u, g, if lifted { "up" } else { "cancel" }, (x + dx, y + dy));
        after(&u);
    });
    area.add_controller(drag);
    let click = gtk::GestureClick::new();
    let (u, p) = (ui.clone(), pressed);
    click.connect_pressed(move |g, n, x, y| match n {
        2 if p.get() => _ = from(&u, g, "double", (x, y)),
        n => second.set(n == 2),
    });
    area.add_controller(click);

    // The pointer without a button down (with one, the drag tells).
    let at = Rc::new(Cell::new((0.0, 0.0)));
    let motion = gtk::EventControllerMotion::new();
    let (u, last) = (ui.clone(), at.clone());
    motion.connect_motion(move |c, x, y| {
        last.set((x, y));
        if c.current_event_state().contains(gdk::ModifierType::BUTTON1_MASK) {
            return;
        }
        let r = from(&u, c, "move", (x, y));
        u.area.set_cursor_from_name(match r["cursor"].as_str() {
            Some("columns") => Some("col-resize"),
            Some("rows" | "resize") => Some("row-resize"),
            Some("hand") => Some("pointer"),
            _ => None,
        });
    });
    let u = ui.clone();
    motion.connect_leave(move |_| _ = told(&u, "leave", (0.0, 0.0), json!({})));
    area.add_controller(motion);

    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    let u = ui.clone();
    scroll.connect_scroll(move |c, dx, dy| {
        told(&u, "wheel", at.get(), json!({"dx": -dx, "dy": -dy, "precise": c.unit() == gdk::ScrollUnit::Surface}));
        glib::Propagation::Stop
    });
    area.add_controller(scroll);

    // Two fingers: a touchscreen's by where they are, a touchpad's by how far apart they went.
    let pinch = gtk::GestureZoom::new();
    let start = Rc::new(Cell::new((0.0, 0.0)));
    let s = start.clone();
    pinch.connect_begin(move |g, _| s.set(g.bounding_box_center().unwrap_or_default()));
    let (u, s) = (ui.clone(), start.clone());
    pinch.connect_scale_changed(move |g, m| {
        let fingers: Vec<_> = if touched(g) { g.sequences().iter().filter_map(|s| g.point(Some(s))).collect() } else { vec![] };
        let how = if fingers.len() == 2 { json!({"fingers": fingers, "touch": true}) } else { json!({"magnification": m}) };
        told(&u, "pinch", s.get(), how);
    });
    let u = ui.clone();
    pinch.connect_end(move |_, _| {
        told(&u, "pinchEnd", start.get(), json!({}));
        after(&u);
    });
    area.add_controller(pinch);

    // Right-click, or press and hold with a finger: the chart's menu.
    let right = gtk::GestureClick::builder().button(3).build();
    let u = ui.clone();
    right.connect_pressed(move |_, _, x, y| _ = menu(&u, (x, y)));
    area.add_controller(right);
    let hold = gtk::GestureLongPress::builder().touch_only(true).build();
    let u = ui.clone();
    hold.connect_pressed(move |g, x, y| {
        // The finger opened the menu: it doesn't drag the chart or click it as well.
        g.set_state(gtk::EventSequenceState::Claimed);
        menu(&u, (x, y));
    });
    area.add_controller(hold);

    // The chart's own keys.
    let keys = gtk::EventControllerKey::new();
    let u = ui.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if shortcuts::pressed("stopDrawing", key, mods) {
            u.cmd(json!({"cmd": "escape"}));
            after(&u);
        } else if shortcuts::pressed("delete", key, mods) {
            u.run("deleteDrawing", Value::Null);
        } else {
            return glib::Propagation::Proceed;
        }
        glib::Propagation::Stop
    });
    area.add_controller(keys);
}
