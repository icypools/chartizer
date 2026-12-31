//! The mouse, a trackpad and fingers on a window's charts, for every app: on the lines between charts, else on the chart
//! under them (chartizer-core's pointer.rs), which becomes the window's active one. The app passes on what happened:
//!
//! `windowPointer` {"window","phase","x","y" (in the room `windowFrames` laid them out in),"touch"?} → {"cursor":
//! "columns" | "rows" (a line between charts) | "resize" | "hand" | null, "chart": the one under it, "moved": there is
//! something to draw, "held"?}. With "cell" the point is in that chart's own coordinates; "snap": ⌘ or Ctrl is down,
//! which turns the magnet the other way (on: the crosshair is at the price a point would snap to). Phases:
//! - "key": that key alone went down or up ("snap"), wherever the pointer is;
//! - "move" (a mouse shows the crosshair and what a press would do), "leave";
//! - "down", "move", "up" ("cancel": the system took it away): a drag, or without moving a click. A finger's "down"
//!   answers "hold": after how many ms without moving it is a "hold" (null: with a drawing tool in hand it is none);
//! - "tap": a click the system told apart itself; "double": two of them;
//! - "hold": the finger shows the crosshair, which follows it from then on and stays until a tap ("held": it does);
//! - "wheel" {"dx","dy","precise"};
//! - "pinch" {"magnification" since it began at that point}, or {"fingers": [[x, y], [x, y]]}, which move the chart too, and
//!   "pinchEnd"; a finger that stays goes on from there.

use super::*;
use chartizer_core::viewport::fingers;

/// How far from a line between charts a finger still holds it.
const TOUCH: f64 = 12.0;
/// How long a finger rests before it shows the crosshair, in ms.
const HOLD: u64 = 400;

/// A press on a chart.
pub(super) struct Press {
    cell: usize,
    at: (f64, f64),
    /// It is no click any more: it moved, zoomed, or was the second one of a double click.
    spent: bool,
    /// It moves the crosshair.
    held: bool,
    /// From where the pointer is to where it counts as, which keeps a drag going when one finger becomes two or one again
    /// (None: to be set by the next point).
    shift: Option<(f64, f64)>,
    last: (f64, f64),
}

impl Press {
    fn new(cell: usize, at: (f64, f64)) -> Press {
        Press { cell, at, spent: false, held: false, shift: Some((0.0, 0.0)), last: at }
    }
    /// Where a point of the drag counts as.
    fn to(&mut self, at: (f64, f64)) -> (f64, f64) {
        let last = self.last;
        let shift = *self.shift.get_or_insert((last.0 - at.0, last.1 - at.1));
        self.last = (at.0 + shift.0, at.1 + shift.1);
        self.last
    }
}

/// Two fingers on a chart: where they began and how far apart.
pub(super) struct Fingers {
    at: (f64, f64),
    spread: f64,
}

impl Open {
    /// What a point on the lines between charts, or a line being dragged, does; None: it is the charts'.
    fn line(&mut self, v: &Value, (x, y): (f64, f64)) -> Option<Value> {
        let phase = v["phase"].as_str().unwrap_or("move");
        let cursor = |vertical: bool| if vertical { "columns" } else { "rows" };
        if let Some((d, last)) = self.drag {
            let vertical = self.win.preset.divider_is_vertical(d);
            if matches!(phase, "up" | "cancel") {
                self.drag = None;
            } else {
                let to = if vertical { x } else { y };
                self.divide(d, Some(to - last));
                self.drag = Some((d, to));
            }
            return Some(json!({"cursor": cursor(vertical), "moved": true, "rests": self.drag.is_none()}));
        }
        if self.charts.len() < 2 || self.press.is_some() || !matches!(phase, "move" | "down" | "double" | "tap") {
            return None;
        }
        let (w, h, gap) = self.room();
        let near = if v["touch"] == true { TOUCH } else { gap / 2.0 + 3.0 };
        let d = self.win.preset.divider_at(w, h, gap, &self.shares(), x, y, near)?;
        let vertical = self.win.preset.divider_is_vertical(d);
        match phase {
            "down" => self.drag = Some((d, if vertical { x } else { y })),
            "double" => self.divide(d, None),
            _ => {}
        }
        Some(json!({"cursor": cursor(vertical), "moved": phase == "double", "rests": phase == "double"}))
    }
}

impl Open {
    /// The chart a point is on (a drag stays with the one it began on), and the point in its coordinates.
    fn under(&self, v: &Value, at: (f64, f64)) -> (usize, (f64, f64)) {
        if let Some(k) = v["cell"].as_u64().map(|k| k as usize).filter(|k| *k < self.charts.len()) {
            return (k, at);
        }
        let frames = self.frames();
        let on = |f: &[f64; 4]| at.0 >= f[0] && at.0 <= f[0] + f[2] && at.1 >= f[1] && at.1 <= f[1] + f[3];
        let cell = self.press.as_ref().filter(|_| v["phase"] != "tap").map(|p| p.cell).or_else(|| frames.iter().position(on)).unwrap_or(self.win.active);
        (cell, frames.get(cell).map_or(at, |f| (at.0 - f[0], at.1 - f[1])))
    }
}

/// The crosshair at a point of one chart of the window (None: on none).
fn hover(charts: &[usize], at: Option<(usize, (f64, f64))>) {
    for (k, c) in charts.iter().enumerate() {
        with(*c, |s| s.chart.hover = at.filter(|a| a.0 == k).map(|a| a.1));
    }
}

pub(super) fn pointer(id: &str, v: &Value) -> Value {
    let _held = hold();
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let (at, touch, phase) = ((f("x"), f("y")), v["touch"] == true, v["phase"].as_str().unwrap_or("move"));
    let (line, cell, at, charts) = {
        let mut a = all();
        let Some(o) = a.at(id) else { return json!({}) };
        let line = if v["cell"].is_null() { o.line(v, at) } else { None };
        let (cell, at) = o.under(v, at);
        (line, cell, at, o.charts.iter().map(|c| c.0).collect::<Vec<_>>())
    };
    let snapped = v["snap"].as_bool().is_some_and(|on| charts.iter().fold(false, |any, c| with(*c, |s| s.hold_magnet(on)) == Some(true) || any));
    if phase == "key" {
        // (The crosshair may be on another chart than the active one.)
        let on = charts.iter().position(|c| with(*c, |s| s.chart.hover.is_some()) == Some(true));
        return on.map_or(json!({"moved": snapped}), |k| json!({"moved": snapped, "chart": k}));
    }
    let chart = charts[cell];
    let point = |cmd: &str| json!({"cmd": cmd, "x": at.0, "y": at.1, "touch": touch});
    let press = |f: &mut dyn FnMut(&mut Option<Press>)| {
        if let Some(o) = all().at(id) {
            f(&mut o.press);
        }
    };
    if let Some(mut r) = line {
        hover(&charts, None);
        if r.as_object_mut().and_then(|o| o.remove("rests")) == Some(json!(true)) {
            super::moved(id, None);
        }
        r["chart"] = json!(cell);
        return r;
    }
    let mut out = json!({"cursor": null, "chart": cell, "moved": true});
    let mut pressed = false;
    press(&mut |p| pressed = p.is_some());
    let free = || with(chart, |s| s.chart.active_tool.is_none()) == Some(true);
    match phase {
        "leave" if pressed => {}
        "leave" => hover(&charts, None),
        "down" => {
            activate(id, cell);
            press(&mut |p| *p = Some(Press::new(cell, at)));
            command(chart, &point("pointerDown"));
            out["hold"] = json!((touch && free()).then_some(HOLD));
        }
        // (Told late, when no second one followed: a drag may have begun meanwhile, and goes on.)
        "tap" => {
            activate(id, cell);
            click(id, chart, at, touch);
        }
        "move" => {
            let (mut to, mut held) = (at, false);
            press(&mut |p| if let Some(p) = p { (to, held) = (p.to(at), p.held) });
            if pressed && !held {
                out["moved"] = json!(drag(id, chart, to));
            }
            if !touch || held {
                hover(&charts, Some((cell, at)));
                out["moved"] = json!(true);
            }
            if !pressed {
                out["cursor"] = json!(with(chart, |s| s.cursor_at(at.0, at.1)).flatten());
            }
        }
        "hold" => {
            let (free, mut held) = (free(), false);
            press(&mut |p| {
                if let Some(p) = p.as_mut().filter(|p| free && !p.spent) {
                    (p.spent, p.held, held) = (true, true, true);
                }
            });
            if held {
                command(chart, &json!({"cmd": "pointerUp"}));
                hover(&charts, Some((cell, at)));
            }
            out["held"] = json!(held);
        }
        "up" | "cancel" => up(id, chart, touch, phase == "cancel"),
        // While a drawing tool is in hand, two quick clicks are two of its points.
        "double" if free() => {
            command(chart, &point("doubleClick"));
            press(&mut |p| if let Some(p) = p { p.spent = true });
        }
        "wheel" => {
            activate(id, cell);
            out["moved"] = command(chart, &json!({"cmd": "wheel", "dx": v["dx"], "dy": v["dy"], "precise": v["precise"]})).unwrap_or_default()["moved"].clone();
        }
        "pinch" => {
            activate(id, cell);
            let mut q = point("pinch");
            q["magnification"] = v["magnification"].clone();
            if let Some((centre, spread)) = fingers(v) {
                let mut a = all();
                let Some(o) = a.at(id) else { return out };
                let local = o.under(v, centre).1;
                let from = o.fingers.get_or_insert(Fingers { at: local, spread });
                (q["x"], q["y"], q["magnification"]) = (json!(from.at.0), json!(from.at.1), json!(spread / from.spread));
                let to = o.press.as_mut().map(|p| {
                    if !p.spent {
                        (p.spent, p.shift) = (true, None);
                    }
                    p.to(local)
                });
                drop(a);
                command(chart, &q);
                if let Some(to) = to {
                    drag(id, chart, to);
                }
            } else {
                press(&mut |p| if let Some(p) = p { p.spent = true });
                command(chart, &q);
            }
        }
        "pinchEnd" => {
            if let Some(o) = all().at(id) {
                o.fingers = None;
                if let Some(p) = &mut o.press {
                    p.shift = None;
                }
            }
            command(chart, &json!({"cmd": "pinchEnd"}));
        }
        _ => {}
    }
    out
}

/// A press moved: whether it moves something on the chart.
fn drag(id: &str, chart: usize, to: (f64, f64)) -> bool {
    let moved = command(chart, &json!({"cmd": "pointerMove", "x": to.0, "y": to.1})).unwrap_or_default()["moved"] == true;
    if moved {
        if let Some(p) = all().at(id).and_then(|o| o.press.as_mut()) {
            p.spent = true;
        }
        card(id, None);
    }
    moved
}

/// A press is over; one that did nothing else was a click.
fn up(id: &str, chart: usize, touch: bool, taken: bool) {
    let Some(p) = all().at(id).and_then(|o| o.press.take()) else { return };
    if p.held {
        return;
    }
    command(chart, &json!({"cmd": "pointerUp"}));
    if !p.spent && !taken {
        click(id, chart, p.at, touch);
    }
}

fn click(id: &str, chart: usize, at: (f64, f64), touch: bool) {
    let open = all().at(id).map(|o| o.card.clone()).unwrap_or_default();
    let r = command(chart, &json!({"cmd": "click", "x": at.0, "y": at.1, "touch": touch, "card": open})).unwrap_or_default();
    if r["event"].is_object() {
        card(id, Some(&r["event"]));
    } else if r["closeCard"] == true {
        card(id, None);
    }
    if touch {
        // On a touch screen the crosshair stays until a tap.
        with(chart, |s| s.chart.hover = None);
    }
}

pub(super) fn activate(id: &str, cell: usize) {
    if all().at(id).is_some_and(|o| o.win.active != cell) {
        edit(id, &json!({"op": "activate", "cell": cell}));
    }
}

/// The event bubble whose card is open (null: none), which the window's view names by its "kind" and "time".
pub(crate) fn card(id: &str, spot: Option<&Value>) {
    let _held = hold();
    let new = spot.map_or(Value::Null, |s| json!({"kind": s["kind"], "time": s["time"]}));
    let was = match all().at(id) {
        Some(o) => std::mem::replace(&mut o.card, new.clone()),
        None => return,
    };
    if was != new {
        told(id);
    }
}

/// What the open card is about: the symbol, and the bubble as the chart draws it now (null: out of view). None: no card.
pub(crate) fn card_now(id: &str) -> Option<(String, Value)> {
    let _held = hold();
    let (card, chart) = all().at(id).filter(|o| o.card.is_object()).map(|o| (o.card.clone(), o.active()))?;
    let (symbol, spots) = with(chart, |s| (s.symbol.clone(), s.command(&json!({"cmd": "eventSpots"}))))?;
    let now = spots.as_array().into_iter().flatten().find(|s| s["kind"] == card["kind"] && s["time"] == card["time"]).cloned();
    Some((symbol, now.unwrap_or_default()))
}

/// The chart under a point (of a menu: a press there is over), active from now on, and the point in its coordinates.
pub(super) fn at(id: &str, v: &Value) -> (usize, f64, f64) {
    let (x, y) = (v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
    let (cell, chart, x, y) = {
        let mut a = all();
        let Some(o) = a.at(id) else { return (0, x, y) };
        o.press = None;
        let (cell, (x, y)) = o.under(v, (x, y));
        (cell, o.charts[cell].0, x, y)
    };
    activate(id, cell);
    command(chart, &json!({"cmd": "pointerUp"}));
    (chart, x, y)
}
