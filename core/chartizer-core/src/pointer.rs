//! The chart under a mouse or a finger, the same in every app: what a press takes hold of (the edge between panes, a
//! pane's or the chart's price axis, a drawing, the chart), what moving it does, what a click, a double click, a wheel
//! and a pinch do. The shells send points in the chart's own coordinates and act on the answer (`Session::done`):
//!
//! `{"on", "moved"}` and, when true, `save` (the chart's settings changed), `zoom` (its candle width or price scale:
//! save it with `candleWidth`), `margin` (a scroll: `keepMargin` once it settles), `placed` (a drawing was finished),
//! `closeCard` (the open event card goes); `event` (the bubble clicked, for its card), `drawing` (the one changed or
//! placed), `pane` (`{"id", "height" | "scale"}` an indicator pane was given), and always `selected` (a drawing's id),
//! `series` (the selected series' key), `tool`, `pending` (a drawing's points placed so far), `auto` (the price scale fits
//! itself).

use super::Session;
use crate::viewport as vp;
use serde_json::{json, Value};

/// How far a press moves before it is a drag.
const SLOP: f64 = 3.0;
/// A sideways drag's up and down wobble, before it moves a price scale that fits itself.
const WOBBLE: f64 = 12.0;
/// A wheel's notch, sideways, in points.
const NOTCH: f64 = 40.0;
/// Bars across a chart with no saved zoom; a phone's narrow one has about 5 points a bar instead.
const BARS: f64 = super::defaults::VISIBLE_BARS;

#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    /// The edge of indicator pane k that resizes it, and the pane's height then.
    Edge(usize, f64),
    /// Pane k's price axis, and its stretch then.
    PaneAxis(usize, f64),
    Scale,
    Drawing,
    Plot,
}

/// A press under way: where it began and what the chart showed then.
#[derive(Clone, Debug)]
pub(super) struct Press {
    on: On,
    at: (f64, f64),
    moved: bool,
    offset: f64,
    range: (f64, f64),
    priced: bool,
}

/// A pinch under way: the pane stretch, price range or bar count it began with.
#[derive(Clone, Copy, Debug)]
pub(super) enum Pinch {
    Pane(usize, f64),
    Scale((f64, f64)),
    Plot(f64),
}

/// The bars a chart `pw` points wide opens with.
pub(super) fn default_count(pw: f64, phone: bool, n: usize) -> f64 {
    if !phone || pw >= 700.0 || pw <= 1.0 { BARS } else { vp::clamp_count((pw / 5.0).max(40.0), pw, n) }
}

pub(super) const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));

impl Session {
    fn plot_width(&self) -> f64 {
        self.chart.plot_rect(self.size.0, self.size.1).w
    }

    /// A chart still at the zoom it opened with keeps to the default for its width (known at the first draw).
    pub(super) fn fit_default_zoom(&mut self) {
        if self.chart.visible_count == self.default_count {
            self.default_count = default_count(self.plot_width(), PHONE, self.chart.bars.len());
            self.chart.visible_count = self.default_count;
        }
    }

    /// The bars across and the bars scrolled off the right (NaN: keeps that one).
    pub fn view_set(&mut self, count: f64, offset: f64) {
        if !count.is_nan() {
            self.chart.visible_count = count;
        }
        if !offset.is_nan() {
            self.chart.right_offset = offset;
        }
    }

    /// The indicator panes' heights and the price chart's rectangle.
    fn panes_now(&self) -> (crate::chart::Rect, Vec<f64>) {
        let (w, h) = self.size;
        (self.chart.plot_rect(w, h), self.chart.pane_heights(h - self.chart.time_axis_height()))
    }

    /// The indicator pane whose resizing edge is at y (below a pane above the price chart, above one below it).
    fn pane_edge_at(&self, y: f64, touch: bool) -> Option<usize> {
        let (plot, hs) = self.panes_now();
        let above = self.chart.panes_above;
        let edge = |k: usize| crate::panes::top(plot, &hs, above, k) + if k < above { hs[k] } else { 0.0 };
        (0..hs.len()).find(|k| (edge(*k) - y).abs() <= if touch { 6.0 } else { 3.5 })
    }

    /// The indicator pane whose price axis is at (x, y) (beside the pane, right of the plots).
    fn pane_axis_at(&self, x: f64, y: f64) -> Option<usize> {
        let (plot, hs) = self.panes_now();
        (x >= plot.max_x() && x <= self.size.0).then(|| crate::panes::at_y(plot, &hs, self.chart.panes_above, y)).flatten()
    }

    fn on_scale(&self, x: f64, y: f64) -> bool {
        let plot = self.panes_now().0;
        x >= plot.max_x() && y >= plot.y && y <= plot.max_y()
    }

    /// The indicator whose pane is under a point, by key.
    pub(super) fn pane_at(&self, x: f64, y: f64) -> Option<String> {
        let (plot, hs) = self.panes_now();
        crate::panes::at_point(plot, &hs, self.chart.panes_above, (x, y)).and_then(|k| self.chart.pane_keys.get(k).cloned())
    }

    fn pane_scale(&self, k: usize) -> f64 {
        self.chart.panes.get(k).map(|p| p.scale).unwrap_or(1.0)
    }

    /// What the pointer rests on, for its cursor: "resize" (between panes) or "hand" (an event bubble).
    pub fn cursor_at(&self, x: f64, y: f64) -> Option<&'static str> {
        if !self.locked && self.chart.active_tool.is_none() && self.pane_edge_at(y, false).is_some() {
            return Some("resize");
        }
        self.chart.marker_at(x, y, self.size.0, self.size.1, false).map(|_| "hand")
    }

    /// The answer every gesture gives (above).
    fn done(&self, on: &str, more: Value) -> Value {
        let mut r = json!({
            "on": on, "moved": false, "selected": self.chart.selected, "series": self.chart.selected_series,
            "tool": self.chart.active_tool.map(|t| t.name()), "auto": self.chart.options.auto_scale,
            "pending": self.chart.pending.len(),
        });
        if let (Some(o), Value::Object(m)) = (r.as_object_mut(), more) {
            o.extend(m);
        }
        r
    }

    fn selected_json(&self) -> Value {
        self.chart.selected.as_ref().and_then(|id| self.chart.drawings.iter().find(|d| d.id == *id)).map(|d| d.to_json()).unwrap_or(Value::Null)
    }

    /// The study of pane `k` after a gesture changed it, for a shell that keeps the studies itself.
    fn pane_json(&self, k: usize) -> Value {
        let Some(r) = self.pane_study(k).map(|i| &self.studies[i]) else { return Value::Null };
        json!({"id": r.id, "height": r.pane_height, "scale": r.extra.get("paneScale")})
    }

    fn pane_study(&self, k: usize) -> Option<usize> {
        let id = self.chart.pane_keys.get(k)?.strip_prefix("st:")?;
        self.studies.iter().position(|r| r.id == id)
    }

    /// Saves pane `k`'s stretch with its indicator.
    fn set_pane_scale(&mut self, k: usize, v: Option<f64>) {
        if let Some(i) = self.pane_study(k) {
            self.set_study_scale(i, v);
        }
    }

    /// Indicator `i`'s pane stretch ("paneScale", 0.05–20; None or about 1: fitted).
    pub fn set_study_scale(&mut self, i: usize, v: Option<f64>) {
        match v.map(|v| v.clamp(0.05, 20.0)).filter(|v| (v - 1.0).abs() >= 0.02) {
            Some(v) => self.studies[i].extra.insert("paneScale".into(), json!(v)),
            None => self.studies[i].extra.remove("paneScale"),
        };
        self.recompute();
    }

    /// The price axis' hand-set scale, against the range that would fit; None while it fits by itself.
    pub fn price_scale(&self) -> Option<crate::theme::PriceScale> {
        if self.chart.options.auto_scale {
            return None;
        }
        let hand = self.chart.manual_range.zip(self.chart.fit(self.panes_now().0)).and_then(|(r, f)| vp::price_scale_of(r, f.auto));
        hand.or(self.chart.price_scale)
    }

    /// Stretches and shifts the price axis as a drag on it does (0.05–20, ±20); false without bars.
    pub fn set_price_scale(&mut self, stretch: f64, shift: f64) -> bool {
        let Some(fit) = self.chart.fit(self.panes_now().0) else { return false };
        let (stretch, shift) = crate::ui_state::price_scale(stretch, shift);
        self.set_range(crate::theme::PriceScale { stretch, shift }.apply(fit.auto.0, fit.auto.1));
        true
    }

    /// A press at (x, y): `on` says what it holds ("edge", "paneAxis", "scale", "drawing", "plot"), or "none" on a
    /// locked chart, without bars, or while a drawing tool is picked (its clicks place points).
    pub fn pointer_down(&mut self, x: f64, y: f64, touch: bool) -> Value {
        self.press = None;
        let plot = self.panes_now().0;
        let frame = self.chart.frame(plot).filter(|_| !self.locked && self.chart.active_tool.is_none());
        let Some(f) = frame else { return self.done("none", Value::Null) };
        let on = if let Some(k) = self.pane_edge_at(y, touch) {
            On::Edge(k, self.panes_now().1[k])
        } else if let Some(k) = self.pane_axis_at(x, y) {
            On::PaneAxis(k, self.pane_scale(k))
        } else if self.on_scale(x, y) {
            On::Scale
        } else if self.drag_begin(x, y, touch) {
            On::Drawing
        } else if x < plot.max_x() {
            On::Plot
        } else {
            return self.done("none", Value::Null);
        };
        self.press = Some(Press { on, at: (x, y), moved: false, offset: self.chart.right_offset, range: (f.lo, f.hi), priced: false });
        self.done(name(on), Value::Null)
    }

    pub fn pointer_move(&mut self, x: f64, y: f64) -> Value {
        let Some(mut p) = self.press.take() else { return self.done("none", Value::Null) };
        let (tx, ty) = (x - p.at.0, y - p.at.1);
        p.moved |= tx.abs() + ty.abs() > SLOP;
        // Two fingers on an axis pinch it; one drags it.
        if p.moved && (self.pinch.is_none() || p.on == On::Plot) {
            match p.on {
                On::Edge(k, h) => {
                    let dh = if k < self.chart.panes_above { ty } else { -ty };
                    self.chart.pane_drag = Some((k, (h + dh).clamp(40.0, 600.0)));
                }
                On::PaneAxis(k, s) => self.chart.pane_stretch = Some((k, (s * (ty / 150.0).exp()).clamp(0.05, 20.0))),
                On::Scale => {
                    self.set_range(vp::axis_stretch(p.range, ty));
                    p.priced = true;
                }
                On::Drawing => self.drag_to(x, y),
                On::Plot => {
                    let c = &mut self.chart;
                    let plot = c.plot_rect(self.size.0, self.size.1);
                    c.right_offset = vp::drag_pan(p.offset, tx, plot.w / c.visible_count, c.visible_count, c.bars.len());
                    if self.pinch.is_none() && (p.priced || !c.options.auto_scale || ty.abs() > WOBBLE) {
                        let r = vp::drag_price(p.range, ty, plot.h, c.options.inverted);
                        self.set_range(r);
                        p.priced = true;
                    }
                }
            }
        }
        let r = self.done(name(p.on), json!({"moved": p.moved, "drawing": if p.moved && p.on == On::Drawing { self.selected_json() } else { Value::Null }}));
        self.press = Some(p);
        r
    }

    /// The press is over (also when the system takes it away).
    pub fn pointer_up(&mut self) -> Value {
        let Some(p) = self.press.take() else { return self.done("none", Value::Null) };
        self.drag_end();
        let (resized, stretched) = (self.chart.pane_drag.take(), self.chart.pane_stretch.take());
        let mut more = json!({"moved": p.moved});
        match p.on {
            On::Edge(k, _) => {
                if let (Some((_, h)), Some(i)) = (resized, self.pane_study(k)) {
                    self.studies[i].pane_height = Some(h);
                    self.recompute();
                }
                more["pane"] = self.pane_json(k);
            }
            On::PaneAxis(k, _) => {
                if let Some((_, v)) = stretched {
                    self.set_pane_scale(k, Some(v));
                }
                more["pane"] = self.pane_json(k);
            }
            On::Drawing => more["drawing"] = self.selected_json(),
            On::Scale => {}
            On::Plot => more["margin"] = json!(p.moved),
        }
        more["zoom"] = json!(p.priced);
        more["save"] = json!(p.moved && (p.on != On::Plot || p.priced));
        self.done(name(p.on), more)
    }

    /// A pinch that began at (x, y), `magnification` since then: over the chart it zooms, over a price axis it
    /// stretches those prices.
    pub fn pinch_to(&mut self, x: f64, y: f64, magnification: f64) -> Value {
        if self.locked || magnification.is_nan() || magnification <= 0.0 {
            return self.done("none", Value::Null);
        }
        if self.pinch.is_none() {
            let plot = self.panes_now().0;
            let Some(f) = self.chart.frame(plot) else { return self.done("none", Value::Null) };
            self.pinch = Some(match self.pane_axis_at(x, y) {
                Some(k) => Pinch::Pane(k, self.pane_scale(k)),
                None if self.on_scale(x, y) => Pinch::Scale((f.lo, f.hi)),
                None => Pinch::Plot(self.chart.visible_count),
            });
        }
        let on = match self.pinch {
            Some(Pinch::Pane(k, s)) => {
                self.chart.pane_stretch = Some((k, (s / magnification).clamp(0.05, 20.0)));
                "paneAxis"
            }
            Some(Pinch::Scale(r)) => {
                self.set_range(vp::pinch_price(r, magnification));
                "scale"
            }
            Some(Pinch::Plot(n)) => {
                self.chart.visible_count = vp::pinch_zoom(n, magnification, self.plot_width(), self.chart.bars.len());
                self.chart.zoomed = true;
                "plot"
            }
            None => "none",
        };
        self.done(on, json!({"moved": true}))
    }

    pub fn pinch_end(&mut self) -> Value {
        let stretched = self.chart.pane_stretch.take();
        match self.pinch.take() {
            Some(Pinch::Pane(k, _)) => {
                if let Some((_, v)) = stretched {
                    self.set_pane_scale(k, Some(v));
                }
                self.done("paneAxis", json!({"moved": true, "save": true, "pane": self.pane_json(k)}))
            }
            Some(Pinch::Scale(_)) => self.done("scale", json!({"moved": true, "save": true, "zoom": true})),
            Some(Pinch::Plot(_)) => self.done("plot", json!({"moved": true, "zoom": true})),
            None => self.done("none", Value::Null),
        }
    }

    /// The wheel or a trackpad scroll: sideways (`dx` > 0: back in time) scrolls, `dy` > 0 zooms in. `precise`: a
    /// trackpad's points; otherwise notches of a wheel.
    pub fn wheel(&mut self, dx: f64, dy: f64, precise: bool) -> Value {
        if self.locked || self.chart.bars.is_empty() || (dx == 0.0 && dy == 0.0) {
            return self.done("none", Value::Null);
        }
        let pw = self.plot_width();
        let (n, c) = (self.chart.bars.len(), &mut self.chart);
        let sideways = dx.abs() > dy.abs();
        if sideways {
            c.right_offset = vp::scroll_pan(c.right_offset, if precise { dx } else { dx * NOTCH }, pw, c.visible_count, n);
        } else {
            c.visible_count = vp::scroll_zoom(c.visible_count, if precise { dy } else { dy.clamp(-5.0, 5.0) }, precise, pw, n);
            c.zoomed = true;
        }
        self.done("plot", json!({"moved": true, "zoom": !sideways, "margin": sideways}))
    }

    /// A click or tap: an indicator pane selects its indicator; on the price chart an event bubble opens its card
    /// (`card`, the `{"kind", "time"}` of the one open: a second click closes it, and so does a click elsewhere), a
    /// picked tool places a point, else what is there is selected, the drawing before the series. `editable` false (a
    /// grid's other charts on the Mac): no series is selected.
    pub fn click(&mut self, x: f64, y: f64, touch: bool, card: &Value, editable: bool) -> Value {
        let (w, h) = self.size;
        let tool = self.chart.active_tool.is_some();
        if let Some(key) = self.pane_at(x, y).filter(|_| !tool) {
            self.chart.selected = None;
            self.chart.selected_series = editable.then_some(key);
            return self.done("pane", json!({"closeCard": card.is_object()}));
        }
        if !self.panes_now().0.contains(x, y) {
            return self.done("none", Value::Null);
        }
        if let Some(m) = self.chart.marker_at(x, y, w, h, touch).map(|m| m.to_json()).filter(|_| !tool) {
            let same = card["kind"] == m["kind"] && card["time"] == m["time"];
            return self.done("event", if same { json!({"closeCard": true}) } else { json!({"event": m}) });
        }
        if card.is_object() {
            return self.done("card", json!({"closeCard": true}));
        }
        if tool {
            // The point the preview showed: a click can report a spot a little off the pointer's last one.
            let (x, y) = crate::drawings::click_location((x, y), self.chart.hover.filter(|_| !touch));
            let placed = !self.locked && self.tap(x, y, touch)["placed"] == true;
            let drawing = if placed { self.selected_json() } else { Value::Null };
            return self.done("point", json!({"placed": placed, "save": placed, "drawing": drawing}));
        }
        let hit = self.tap(x, y, touch)["consumed"] == true;
        self.chart.selected_series = if hit || !editable { None } else { self.chart.series_at(x, y, w, h) };
        self.done(if hit { "drawing" } else if self.chart.selected_series.is_some() { "series" } else { "none" }, Value::Null)
    }

    /// A double click: a price axis fits its prices again (the chart's or a pane's), the chart goes back to how it
    /// opens. Nothing on a locked chart, or while a tool is picked (two quick clicks are two points).
    pub fn double_click(&mut self, x: f64, y: f64) -> Value {
        if self.locked || self.chart.active_tool.is_some() {
            return self.done("none", Value::Null);
        }
        if let Some(k) = self.pane_axis_at(x, y) {
            self.set_pane_scale(k, None);
            return self.done("paneAxis", json!({"save": true, "pane": self.pane_json(k)}));
        }
        if self.on_scale(x, y) {
            self.set_auto_scale(true);
            return self.done("scale", json!({"save": true, "zoom": true}));
        }
        self.home()
    }

    /// Reset View: the zoom a chart opens with, at the latest bar, the prices fitted.
    pub fn home(&mut self) -> Value {
        self.chart.zoomed = false;
        self.reset_view();
        self.chart.zoomed = true;
        self.set_auto_scale(true);
        self.done("plot", json!({"save": true, "zoom": true}))
    }

    fn set_range(&mut self, r: (f64, f64)) {
        self.chart.manual_range = Some(r);
        self.chart.options.auto_scale = false;
    }

    /// The candle width to save: one still waiting for the new bars' first draw, else the one shown.
    fn width_to_save(&self) -> Option<f64> {
        self.unsaved_width.or(self.pending_width).or_else(|| self.candle_width())
    }

    /// Saves this chart's zoom and hand-set price scale in the saved ones (`zoom`), for chart `chart`; None when
    /// nothing changed.
    pub(super) fn note_view(&mut self, zoom: &Value, chart: &str) -> Option<Value> {
        let mut m = zoom.as_object().cloned().unwrap_or_default();
        // A zoom set from elsewhere since then stands, and is taken, unless the person zoomed here after it.
        let theirs = crate::ui_state::zoom_own(zoom, chart).filter(|w| self.read_width != Some(*w));
        if !self.chart.zoomed && self.unsaved_width.is_none() && theirs.is_some() {
            self.pending_width = theirs;
        }
        if let Some(Value::Object(n)) = self.width_to_save().and_then(|w| crate::ui_state::zoom_noted(zoom, chart, w)) {
            m = n;
        }
        crate::ui_state::scale_noted(&mut m, chart, self.price_scale().map(|p| (p.stretch, p.shift)));
        // As it reads back, so that only another saved scale (undo, an agent) replaces the hand-set range.
        self.chart.price_scale = crate::ui_state::scale_saved(&json!(m), chart).map(|(stretch, shift)| crate::theme::PriceScale { stretch, shift });
        let m = Value::Object(m);
        self.read_width = crate::ui_state::zoom_own(&m, chart);
        (m != *zoom).then_some(m)
    }

    /// The saved price scale of chart `chart`: the range is worked out from it again, for the prices it shows now.
    pub(super) fn restore_scale(&mut self, zoom: &Value, chart: &str) {
        let saved = crate::ui_state::scale_saved(zoom, chart).map(|(stretch, shift)| crate::theme::PriceScale { stretch, shift });
        if saved.is_some() && saved != self.chart.price_scale {
            self.chart.manual_range = None;
        }
        self.chart.price_scale = saved;
    }
}

fn name(on: On) -> &'static str {
    match on {
        On::Edge(..) => "edge",
        On::PaneAxis(..) => "paneAxis",
        On::Scale => "scale",
        On::Drawing => "drawing",
        On::Plot => "plot",
    }
}

#[cfg(test)]
mod tests {
    use super::default_count;

    #[test]
    fn a_phone_opens_with_five_points_a_bar() {
        assert_eq!(default_count(330.0, true, 500), 66.0);
        assert_eq!(default_count(100.0, true, 500), 40.0);
        assert_eq!(default_count(800.0, true, 500), 150.0);
        assert_eq!(default_count(330.0, false, 500), 150.0);
    }
}
