//! The mouse, a trackpad, fingers and keys on the charts. What each does is the core's (windows/pointer.rs): this passes on
//! what happened and draws again.

use crate::widgets::text;
use crate::{legend, menus, shortcuts, Ui};
use adw::prelude::*;
use gtk::gdk;
use gtk::glib::{self, clone};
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
    crate::draw_tools::refresh(ui);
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
    menus::popup(&ui.area, &items, (x, y), clone!(#[weak] ui, move |it| ui.run(text(it, "id"), Value::Null)))
}

pub fn install(ui: &Rc<Ui>) {
    let area = &ui.area;
    // A press, a drag and a click. (A press's "second" is known before or after it is one.)
    let (pressed, second) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_begin(clone!(#[weak] ui, #[strong] pressed, #[strong] second, move |g, x, y| {
        ui.area.grab_focus();
        from(&ui, g, "down", (x, y));
        pressed.set(true);
        if second.take() {
            from(&ui, g, "double", (x, y));
        }
    }));
    drag.connect_drag_update(clone!(#[weak] ui, move |g, dx, dy| if let Some((x, y)) = g.start_point() {
        from(&ui, g, "move", (x + dx, y + dy));
    }));
    drag.connect_drag_end(clone!(#[weak] ui, #[strong] pressed, move |g, dx, dy| {
        pressed.set(false);
        // A second finger or the system may end it too.
        let lifted = g.current_event().is_some_and(|e| matches!(e.event_type(), gdk::EventType::ButtonRelease | gdk::EventType::TouchEnd));
        let (x, y) = g.start_point().unwrap_or_default();
        from(&ui, g, if lifted { "up" } else { "cancel" }, (x + dx, y + dy));
        after(&ui);
    }));
    area.add_controller(drag);
    let click = gtk::GestureClick::new();
    click.connect_pressed(clone!(#[weak] ui, move |g, n, x, y| match n {
        2 if pressed.get() => _ = from(&ui, g, "double", (x, y)),
        n => second.set(n == 2),
    }));
    area.add_controller(click);

    // The pointer without a button down (with one, the drag tells).
    let at = Rc::new(Cell::new((0.0, 0.0)));
    let motion = gtk::EventControllerMotion::new();
    motion.connect_motion(clone!(#[weak] ui, #[strong] at, move |c, x, y| {
        at.set((x, y));
        if c.current_event_state().contains(gdk::ModifierType::BUTTON1_MASK) {
            return;
        }
        let r = from(&ui, c, "move", (x, y));
        ui.area.set_cursor_from_name(match r["cursor"].as_str() {
            Some("columns") => Some("col-resize"),
            Some("rows" | "resize") => Some("row-resize"),
            Some("hand") => Some("pointer"),
            _ => None,
        });
    }));
    motion.connect_leave(clone!(#[weak] ui, move |_| _ = told(&ui, "leave", (0.0, 0.0), json!({}))));
    area.add_controller(motion);

    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    scroll.connect_scroll(clone!(#[weak] ui, #[upgrade_or] glib::Propagation::Stop, move |c, dx, dy| {
        told(&ui, "wheel", at.get(), json!({"dx": -dx, "dy": -dy, "precise": c.unit() == gdk::ScrollUnit::Surface}));
        glib::Propagation::Stop
    }));
    area.add_controller(scroll);

    // Two fingers: a touchscreen's by where they are, a touchpad's by how far apart they went.
    let pinch = gtk::GestureZoom::new();
    let start = Rc::new(Cell::new((0.0, 0.0)));
    pinch.connect_begin(clone!(#[strong] start, move |g, _| start.set(g.bounding_box_center().unwrap_or_default())));
    pinch.connect_scale_changed(clone!(#[weak] ui, #[strong] start, move |g, m| {
        let fingers: Vec<_> = if touched(g) { g.sequences().iter().filter_map(|s| g.point(Some(s))).collect() } else { vec![] };
        let how = if fingers.len() == 2 { json!({"fingers": fingers, "touch": true}) } else { json!({"magnification": m}) };
        told(&ui, "pinch", start.get(), how);
    }));
    pinch.connect_end(clone!(#[weak] ui, move |_, _| {
        told(&ui, "pinchEnd", start.get(), json!({}));
        after(&ui);
    }));
    area.add_controller(pinch);

    // Right-click, or press and hold with a finger: the chart's menu.
    let right = gtk::GestureClick::builder().button(3).build();
    right.connect_pressed(clone!(#[weak] ui, move |_, _, x, y| _ = menu(&ui, (x, y))));
    area.add_controller(right);
    let hold = gtk::GestureLongPress::builder().touch_only(true).build();
    hold.connect_pressed(clone!(#[weak] ui, move |g, x, y| {
        // The finger opened the menu: it doesn't drag the chart or click it as well.
        g.set_state(gtk::EventSequenceState::Claimed);
        menu(&ui, (x, y));
    }));
    area.add_controller(hold);

    shortcuts::at(&ui.root, chartizer_core::shortcuts::At::Chart, clone!(#[weak] ui, move |id| {
        ui.run(id, Value::Null);
        after(&ui);
    }));
}
