//! Drawing volume profiles (ChartView.swift's `drawProfiles`, `profileItems`, `drawProfileExtras`,
//! `drawPriorLevelTags`): rows split up / down, value area, point of control, outline, labels, and for fixed periods the
//! extended POC / value area lines, open lines, previous period high / low and stats. A child module of `chart`.

use super::*;
use crate::volume_profile::{self as vp, Profile};
use serde_json::Value;

/// A profile study's drawing options, in the Swift shape (Study.vp, VPOptions); missing keys take Swift's defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct VpOptions {
    pub left: bool,
    pub split: bool,
    pub poc: bool,
    pub value_area: bool,
    pub extend_poc: bool,
    pub outline: bool,
    pub labels: bool,
    pub extend_va: Option<bool>,
    pub prior_levels: Option<bool>,
    pub open_lines: Option<bool>,
    pub stats: Option<bool>,
    /// "filled", "outline" or "both"; None: from `outline`.
    pub style: Option<String>,
    pub outline_width: Option<f64>,
}

impl Default for VpOptions {
    fn default() -> Self {
        VpOptions {
            left: false,
            split: true,
            poc: true,
            value_area: true,
            extend_poc: false,
            outline: false,
            labels: true,
            extend_va: None,
            prior_levels: None,
            open_lines: None,
            stats: None,
            style: None,
            outline_width: None,
        }
    }
}

impl VpOptions {
    pub fn from_json(v: &Value) -> VpOptions {
        let d = VpOptions::default();
        let b = |k: &str, x: bool| v.get(k).and_then(Value::as_bool).unwrap_or(x);
        let ob = |k: &str| v.get(k).and_then(Value::as_bool);
        VpOptions {
            left: b("left", d.left),
            split: b("split", d.split),
            poc: b("poc", d.poc),
            value_area: b("valueArea", d.value_area),
            extend_poc: b("extendPOC", d.extend_poc),
            outline: b("outline", d.outline),
            labels: b("labels", d.labels),
            extend_va: ob("extendVA"),
            prior_levels: ob("priorLevels"),
            open_lines: ob("openLines"),
            stats: ob("stats"),
            style: v.get("style").and_then(Value::as_str).filter(|s| ["filled", "outline", "both"].contains(s)).map(str::to_string),
            outline_width: v.get("outlineWidth").and_then(Value::as_f64),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut o = serde_json::json!({
            "left": self.left, "split": self.split, "poc": self.poc, "valueArea": self.value_area,
            "extendPOC": self.extend_poc, "outline": self.outline, "labels": self.labels,
        });
        for (k, v) in [("extendVA", self.extend_va), ("priorLevels", self.prior_levels), ("openLines", self.open_lines), ("stats", self.stats)] {
            if let Some(v) = v {
                o[k] = Value::Bool(v);
            }
        }
        if let Some(s) = &self.style {
            o["style"] = Value::String(s.clone());
        }
        if let Some(w) = self.outline_width {
            o["outlineWidth"] = serde_json::json!(w);
        }
        o
    }

    pub fn draw_style(&self) -> &str {
        self.style.as_deref().unwrap_or(if self.outline { "both" } else { "filled" })
    }

    pub fn line_width(&self) -> f64 {
        self.outline_width.unwrap_or(1.0).clamp(0.5, 4.0)
    }
}

/// One profile study as the chart draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileLayer {
    /// Its visual-order key ("st:<study id>").
    pub key: String,
    /// Visible range (else fixed period).
    pub visible: bool,
    pub rows: i64,
    pub value_area: f64,
    /// Width of the longest row, percent of the range's width.
    pub width_pct: f64,
    pub opacity_pct: f64,
    pub opts: VpOptions,
    /// Fixed period: one profile per period.
    pub fixed: Vec<Profile>,
    /// Visible range: finer bars to build from, when loaded.
    pub fine: Option<Vec<Bar>>,
    /// Fixed period: the period's level name for the price axis tags (pDH, pWL …).
    pub level_name: String,
}

fn max_row(p: &Profile) -> f64 {
    p.rows.iter().fold(0.0, |a, r| max2(a, r.total()))
}

fn lower_bound(b: &[Bar], t: f64) -> usize {
    b.partition_point(|x| x.time < t)
}

impl Chart {
    /// First bar at or after `t`.
    fn bar_index_at_or_after(&self, t: f64) -> usize {
        lower_bound(&self.bars, t)
    }

    /// The visible-range profile of the bars in view (from finer bars when they reach back far enough).
    pub fn visible_profile(&self, l: &ProfileLayer, f: &Frame) -> Option<Profile> {
        let (a, z) = (f.start, f.end.min(self.bars.len()));
        if a >= z {
            return None;
        }
        if let Some(fb) = &l.fine {
            if fb.first().is_some_and(|b| b.time <= self.bars[a].time) {
                let p = vp::build(&fb[lower_bound(fb, self.bars[a].time)..], l.rows, l.value_area, None, None);
                if p.is_some() {
                    return p;
                }
            }
        }
        vp::build(&self.bars[a..z], l.rows, l.value_area, None, None)
    }

    /// Each profile on screen: profile, left and right x, and the longest row's length.
    fn profile_items(&self, l: &ProfileLayer, f: &Frame, plot: Rect) -> Vec<(Profile, f64, f64, f64)> {
        let w = l.width_pct.clamp(2.0, 100.0) / 100.0;
        if l.visible {
            return self.visible_profile(l, f).map(|p| vec![(p, plot.x, plot.max_x(), plot.w * w)]).unwrap_or_default();
        }
        let mut out = vec![];
        for p in &l.fixed {
            let i0 = self.bar_index_at_or_after(p.start) as i64;
            let i1 = self.bar_index_at_or_after(p.end) as i64 - 1;
            if i0 > i1 || i1 < f.start as i64 - 1 || i0 > f.end as i64 {
                continue;
            }
            let x0 = f.x(i0 as f64) - f.per_bar / 2.0;
            let x1 = f.x(i1 as f64) + f.per_bar / 2.0;
            out.push((p.clone(), x0, x1, (x1 - x0) * w));
        }
        out
    }

    /// Whether (x, y) is on one of the profile's rows (ChartView.swift's `onProfile`).
    pub(super) fn on_profile(&self, l: &ProfileLayer, f: &Frame, plot: Rect, x: f64, y: f64) -> bool {
        for (p, x0, x1, w) in self.profile_items(l, f, plot) {
            let mx = max_row(&p);
            if mx <= 0.0 {
                continue;
            }
            for (k, r) in p.rows.iter().enumerate() {
                if r.total() <= 0.0 {
                    continue;
                }
                let (top, bot) = (f.y(p.price(k as f64 + 1.0), None), f.y(p.price(k as f64), None));
                if y < min2(top, bot) - 1.0 || y > max2(top, bot) + 1.0 {
                    continue;
                }
                let len = r.total() / mx * w;
                if if l.opts.left { x >= x0 && x <= x0 + len + 3.0 } else { x <= x1 && x >= x1 - len - 3.0 } {
                    return true;
                }
            }
        }
        false
    }

    /// One volume profile study (its place in the visual order is the caller's).
    pub(super) fn render_profile(&self, ops: &mut Vec<Op>, l: &ProfileLayer, f: &Frame, plot: Rect) {
        {
            // Selected: stronger fill and an outline in the text color.
            let sel = self.is_selected(Some(&l.key));
            let alpha = min2(min2(max2(l.opacity_pct, 5.0), 100.0) / 100.0 + if sel { 0.25 } else { 0.0 }, 1.0);
            let o = &l.opts;
            let style = o.draw_style().to_string();
            let up = self.tc(&self.theme.profile_up);
            let down = self.tc(&self.theme.profile_down);
            let poc = self.tc(&self.theme.poc);
            for (p, x0, x1, w) in self.profile_items(l, f, plot) {
                let mx = max_row(&p);
                if mx <= 0.0 || w <= 0.5 {
                    continue;
                }
                let (start, dir) = if o.left { (x0, 1.0) } else { (x1, -1.0) };
                let seg = |from: f64, len: f64, y0: f64, h: f64| -> Seg {
                    Seg::Rect(Rect { x: if dir > 0.0 { start + from } else { start - from - len }, y: y0, w: len, h })
                };
                if style != "outline" {
                    for (k, r) in p.rows.iter().enumerate() {
                        if r.total() <= 0.0 {
                            continue;
                        }
                        let top = f.y(p.price(k as f64 + 1.0), None);
                        let bot = f.y(p.price(k as f64), None);
                        let gap = if (bot - top).abs() > 4.0 { 1.0 } else { 0.0 };
                        let y0 = min2(top, bot) + gap / 2.0;
                        let h = max2((bot - top).abs() - gap, 0.5);
                        let len = r.total() / mx * w;
                        let in_va = k >= p.va_low && k <= p.va_high;
                        let a = if in_va { alpha } else { alpha * 0.45 };
                        let up_len = if o.split { len * (r.up / r.total()) } else { len };
                        ops.push(Op::Fill { path: vec![seg(0.0, up_len, y0, h)], color: up.opacity(a) });
                        if o.split && len - up_len > 0.0 {
                            ops.push(Op::Fill { path: vec![seg(up_len, len - up_len, y0, h)], color: down.opacity(a) });
                        }
                        if k == p.poc && o.poc {
                            ops.push(Op::Fill { path: vec![seg(0.0, len, y0, h)], color: poc.opacity(a * 0.9) });
                        }
                    }
                }
                if style != "filled" || sel {
                    // One continuous staircase from the lowest price up (empty rows at the base line).
                    let mut path = vec![];
                    for (k, r) in p.rows.iter().enumerate() {
                        let top = f.y(p.price(k as f64 + 1.0), None);
                        let bot = f.y(p.price(k as f64), None);
                        let x = start + dir * r.total() / mx * w;
                        if path.is_empty() {
                            path.push(Seg::Move(start, bot));
                        }
                        path.push(Seg::Line(x, bot));
                        path.push(Seg::Line(x, top));
                    }
                    if let Some(Seg::Line(_, y)) = path.last().cloned() {
                        path.push(Seg::Line(start, y));
                    }
                    let c = if sel {
                        Rgba::hex(&self.theme.text).opacity(0.85)
                    } else if style == "outline" {
                        up.opacity(min2(1.0, alpha + 0.2))
                    } else {
                        self.tc(&self.theme.profile_outline)
                    };
                    ops.push(Op::Stroke { path, color: c, width: o.line_width() + if sel { 0.8 } else { 0.0 }, dash: vec![] });
                }
                self.profile_extras(ops, l, &p, x0, x1, w, f, plot);
            }
        }
    }

    /// Fixed period with previous levels: "pDH 60.33" / "pDL 57.55" on the price axis (the latest period's previous high
    /// and low). Drawn outside the plot's clip.
    pub(super) fn profile_axis_tags(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect) {
        for l in self.profiles.iter().filter(|l| !l.visible && l.opts.prior_levels == Some(true) && l.fixed.len() >= 2) {
            let prev = &l.fixed[l.fixed.len() - 2];
            for (v, s) in [(prev.high(), "H"), (prev.lo, "L")] {
                let y = f.y(v, None);
                if y > plot.y + 8.0 && y < plot.max_y() - 8.0 {
                    self.tag(ops, format!("p{}{} {}", l.level_name, s, price_in(v, &self.symbol)), y, plot.max_x(), Rgba::hex(&self.theme.text).opacity(0.55), 18.0, 10.0);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn profile_extras(&self, ops: &mut Vec<Op>, l: &ProfileLayer, p: &Profile, x0: f64, x1: f64, w: f64, f: &Frame, plot: Rect) {
        let o = &l.opts;
        let line = |ops: &mut Vec<Op>, a: (f64, f64), b: (f64, f64), c: Rgba, width: f64, dash: Vec<f64>| {
            ops.push(Op::Stroke { path: vec![Seg::Move(a.0, a.1), Seg::Line(b.0, b.1)], color: c, width, dash });
        };
        let va = self.tc(&self.theme.value_area);
        let poc_c = self.tc(&self.theme.poc);
        let text = Rgba::hex(&self.theme.text);
        // The bar where price next trades through `v` after the period (the extended lines stop there).
        let hit_x = |v: f64| -> f64 {
            let from = self.bar_index_at_or_after(p.end);
            let hit = (from..self.bars.len()).find(|i| self.bars[*i].low <= v && self.bars[*i].high >= v);
            min2(hit.map(|i| f.x(i as f64)).unwrap_or(plot.max_x()), plot.max_x())
        };
        if o.value_area {
            for v in [p.vah(), p.val()] {
                let y = f.y(v, None);
                line(ops, (x0, y), (x1, y), va.opacity(0.55), 0.8, vec![3.0, 3.0]);
            }
        }
        let poc_y = f.y(p.poc_price(), None);
        if o.poc {
            line(ops, (x0, poc_y), (x1, poc_y), poc_c.opacity(0.85), if l.visible { 1.0 } else { 1.3 }, vec![]);
            if o.extend_poc && !l.visible {
                let xe = hit_x(p.poc_price());
                if xe > x1 {
                    line(ops, (x1, poc_y), (xe, poc_y), poc_c.opacity(0.7), 1.0, vec![4.0, 3.0]);
                }
            }
        }
        if !l.visible {
            if o.extend_va == Some(true) {
                for v in [p.vah(), p.val()] {
                    let xe = hit_x(v);
                    if xe > x1 {
                        let y = f.y(v, None);
                        line(ops, (x1, y), (xe, y), va.opacity(0.5), 0.8, vec![2.0, 3.0]);
                    }
                }
            }
            if o.open_lines == Some(true) {
                line(ops, (x0, plot.y), (x0, plot.max_y()), self.tc(&self.theme.guide).opacity(0.8), 0.8, vec![1.0, 3.0]);
            }
            if o.prior_levels == Some(true) {
                if let Some(k) = l.fixed.iter().position(|q| q.start == p.start).filter(|k| *k > 0) {
                    let prev = &l.fixed[k - 1];
                    for v in [prev.high(), prev.lo] {
                        let y = f.y(v, None);
                        line(ops, (x0, y), (x1, y), text.opacity(0.45), 0.8, vec![6.0, 3.0]);
                    }
                }
            }
            if o.stats == Some(true) && x1 - x0 > 40.0 {
                let txt = format!("{} · {}", crate::format::compact(p.total()), price_in(p.high() - p.lo, &self.symbol));
                let y = f.y(p.lo, None) + 3.0;
                ops.push(Op::Text { text: txt, x: (x0 + x1) / 2.0, y, anchor: Anchor::Top, size: 9.0, weight: Weight::Medium, face: Face::Digits, color: text.opacity(0.6) });
            }
        }
        if o.labels && (x1 - x0 > 70.0 || l.visible) {
            // Beside the widest row, on the open side.
            let lx = if l.visible { if o.left { x0 + w + 4.0 } else { x1 - w - 4.0 } } else if o.left { x1 - 4.0 } else { x0 + 4.0 };
            let leading = if l.visible { o.left } else { !o.left };
            let label = |ops: &mut Vec<Op>, s: String, y: f64, c: Rgba, above: bool| {
                let anchor = match (above, leading) {
                    (true, true) => Anchor::BottomLeading,
                    (true, false) => Anchor::BottomTrailing,
                    (false, true) => Anchor::TopLeading,
                    (false, false) => Anchor::TopTrailing,
                };
                ops.push(Op::Text { text: s, x: lx, y, anchor, size: 9.0, weight: Weight::Medium, face: Face::Digits, color: c });
            };
            if o.poc {
                label(ops, format!("POC {}", price_in(p.poc_price(), &self.symbol)), poc_y - 1.0, poc_c, true);
            }
            if o.value_area && l.visible {
                label(ops, format!("VAH {}", price_in(p.vah(), &self.symbol)), f.y(p.vah(), None) - 1.0, text.opacity(0.7), true);
                label(ops, format!("VAL {}", price_in(p.val(), &self.symbol)), f.y(p.val(), None) + 1.0, text.opacity(0.7), false);
            }
        }
    }
}
