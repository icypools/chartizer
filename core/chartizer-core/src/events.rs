//! Earnings and dividend markers (ChartView.markerSpots / drawEvents): E / D bubbles along the bottom of the price
//! plot, stacked upwards where they would overlap, plus the next earnings date past the last bar.

use crate::chart::{measure_text, Anchor, Face, Weight, Chart, Frame, Op, Rect, Rgba, Seg};
use crate::financials::Financials;
use crate::theme::palette;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Dividend,
    Earnings,
    /// The next earnings date (past the last bar).
    Upcoming,
}

impl EventKind {
    pub fn name(self) -> &'static str {
        match self {
            EventKind::Dividend => "dividend",
            EventKind::Earnings => "earnings",
            EventKind::Upcoming => "upcoming",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartEvent {
    /// Unix seconds.
    pub time: f64,
    pub kind: EventKind,
    /// Dividend amount or reported EPS.
    pub value: Option<f64>,
    /// EPS estimate (earnings only).
    pub estimate: Option<f64>,
}

impl ChartEvent {
    pub fn from_json(v: &Value) -> Option<ChartEvent> {
        let kind = match v["kind"].as_str()? {
            "dividend" => EventKind::Dividend,
            "earnings" => EventKind::Earnings,
            _ => return None,
        };
        Some(ChartEvent { time: v["time"].as_f64()?, kind, value: v["value"].as_f64(), estimate: v["estimate"].as_f64() })
    }

    pub fn to_json(&self) -> Value {
        json!({"time": self.time, "kind": self.kind.name(), "value": self.value, "estimate": self.estimate})
    }
}

/// Bubble radius.
pub const MARKER_R: f64 = 8.0;
/// How far above the price plot's bottom the shells' floating chart labels (the source capsule, the scale switches)
/// sit, so they clear the lowest row of event bubbles (3 px off the bottom, 2 × MARKER_R tall) with 3 px to spare:
/// 22. With the 24 px time axis, 46 above the chart's bottom edge.
pub const LABEL_CLEARANCE: f64 = 3.0 + 2.0 * MARKER_R + 3.0;

/// A bubble on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub kind: EventKind,
    pub time: f64,
    pub value: Option<f64>,
    pub estimate: Option<f64>,
    pub x: f64,
    pub y: f64,
    pub color: Rgba,
    /// How many earlier events of its kind this bubble stands for besides its own (bubbles of one kind closer than a
    /// bubble's width merge into the latest: a 12M chart's 30 yearly dividends would otherwise pile up in rows).
    pub merged: usize,
}

impl Spot {
    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.name(), "time": self.time, "date": day_label(self.time), "value": self.value,
            "estimate": self.estimate, "x": self.x, "y": self.y, "color": format!("#{:02X}{:02X}{:02X}",
                (self.color.r * 255.0).round() as u8, (self.color.g * 255.0).round() as u8, (self.color.b * 255.0).round() as u8),
            "title": self.title(), "shown": self.shown(), "merged": self.merged, "ahead": self.kind == EventKind::Dividend && self.time > crate::unix_now(),
        })
    }

    /// "next earnings 2026-01-29", as AI control names the bubble.
    pub fn shown(&self) -> String {
        let kind = if self.kind == EventKind::Upcoming { "next earnings" } else { self.kind.name() };
        format!("{kind} {}", &crate::strategies::iso(self.time.floor() as i64)[..10])
    }

    /// "Dividend · ex Mar 3 '25", as the tip above the bubble under the pointer.
    pub fn title(&self) -> String {
        let d = day_label(self.time);
        let more = match self.merged {
            0 => String::new(),
            1 => " (+1 earlier)".to_string(),
            n => format!(" (+{n} earlier)"),
        };
        match self.kind {
            EventKind::Dividend if self.time > crate::unix_now() => format!("Upcoming dividend · ex {d}"),
            EventKind::Dividend => format!("Dividend · ex {d}{more}"),
            EventKind::Upcoming => format!("Next earnings · {d}"),
            EventKind::Earnings => format!("Earnings · {d}{more}"),
        }
    }
}

/// The declared dividend still ahead: the ex-date when it is after `now`, and what a payment comes to (the yearly
/// `rate` over the `paid_last_year` payments, when that is 1 to 12 of them).
pub fn upcoming_dividend(ex_date: Option<f64>, rate: Option<f64>, paid_last_year: usize, now: f64) -> Option<(f64, Option<f64>)> {
    let t = ex_date.filter(|t| *t > now)?;
    let amount = rate.filter(|r| *r > 0.0 && (1..=12).contains(&paid_last_year)).map(|r| (r / paid_last_year as f64 * 10_000.0).round() / 10_000.0);
    Some((t, amount))
}

/// "Mar 3 '25" in New York time (an event's day, an option's expiry: always with the year, so contracts a year apart
/// don't look alike).
pub fn day_label(t: f64) -> String {
    crate::timezones::ny(t).format("%b %-d '%y").to_string()
}

/// One marker per kind per bar (the latest): on quarterly or yearly bars several fall in one bar. An event is on the bar
/// it falls in; one before its day's first bar (a report is stamped at midnight, a stock's day starts at 9:30) is on that.
pub fn index_events(bars: &[crate::model::Bar], events: &[ChartEvent], now: f64) -> Vec<(usize, ChartEvent)> {
    let mut out: Vec<(usize, ChartEvent)> = vec![];
    if bars.is_empty() {
        return out;
    }
    let mut sorted: Vec<&ChartEvent> = events.iter().collect();
    sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
    let day = |t: f64| crate::timezones::ny(t).date_naive();
    let mut next = 0;
    for e in sorted {
        while next < bars.len() && bars[next].time <= e.time {
            next += 1;
        }
        let of_day = |k: usize| bars.get(k).is_some_and(|b| day(b.time) == day(e.time));
        let j = match next.checked_sub(1) {
            _ if e.time > now => continue,
            Some(k) if of_day(k) || !of_day(next) => k,
            None if !of_day(next) => continue,
            _ => next,
        };
        out.retain(|(i, o)| !(*i == j && o.kind == e.kind));
        out.push((j, e.clone()));
    }
    out
}

/// Gives earnings without numbers of their own those of the quarter they report (its adjusted EPS, else GAAP, against
/// its consensus), so their bubbles show a beat or a miss.
pub fn fill_reported(events: &mut [ChartEvent], f: &Financials) {
    for e in events.iter_mut().filter(|e| e.kind == EventKind::Earnings && (e.value.is_none() || e.estimate.is_none())) {
        if let Some(q) = f.quarter_reported_on(e.time) {
            e.value = e.value.or(q.eps_actual).or(q.eps_gaap);
            e.estimate = e.estimate.or(q.eps_est.as_ref().and_then(|x| x.avg));
        }
    }
}

/// Bubbles of one kind (dividends, earnings; never the next-earnings guide) closer than a bubble's width plus the
/// 2 px gap merge into the latest of them, so a long history on coarse bars (a 12M chart's yearly dividends) shows a
/// row of bubbles, not a pile. For each of `items` (x, kind, time): None when it shows, Some(k) when it merged into
/// item k. Per kind from the right: a shown bubble takes every earlier one within that width of it.
pub fn merge_dense(items: &[(f64, EventKind, f64)], r: f64) -> Vec<Option<usize>> {
    let width = 2.0 * r + 2.0;
    let mut out = vec![None; items.len()];
    for kind in [EventKind::Dividend, EventKind::Earnings] {
        let mut idx: Vec<usize> = (0..items.len()).filter(|&i| items[i].1 == kind && items[i].0.is_finite()).collect();
        idx.sort_by(|&a, &b| items[a].0.total_cmp(&items[b].0).then(items[a].2.total_cmp(&items[b].2)));
        // From the right: the latest bubble shows and takes every earlier one within a bubble's width of it; the next
        // one shown is the first beyond that, so shown bubbles never overlap.
        let mut keep: Option<usize> = None;
        for &i in idx.iter().rev() {
            match keep {
                Some(k) if items[k].0 - items[i].0 < width => out[i] = Some(k),
                _ => keep = Some(i),
            }
        }
    }
    out
}

/// The y of a bubble at `x` in the lowest row whose last bubble ends 2 px before it.
fn stack_row(rows_right: &mut Vec<f64>, x: f64, plot_max_y: f64, r: f64) -> f64 {
    let gap = 2.0;
    let left = x - r;
    let row = rows_right.iter().position(|edge| edge + gap <= left).unwrap_or(rows_right.len());
    if row == rows_right.len() {
        rows_right.push(0.0);
    }
    rows_right[row] = x + r;
    plot_max_y - r - 3.0 - row as f64 * (2.0 * r + gap)
}

impl Chart {
    /// Bubble color: dividends blue; earnings green on a beat, red on a miss, grey without an estimate.
    fn event_color(&self, e: &ChartEvent) -> Rgba {
        match e.kind {
            EventKind::Dividend => self.tc(palette::BLUE),
            EventKind::Upcoming => Rgba::hex(&self.theme.guide),
            EventKind::Earnings => match (e.value, e.estimate) {
                (Some(a), Some(est)) => self.tc(if a >= est { palette::UP } else { palette::DOWN }),
                _ => self.tc(palette::GRAY),
            },
        }
    }

    /// Every bubble on screen: left to right, earnings before dividends on the same bar, each in the lowest row with
    /// room so none overlap.
    pub fn marker_spots(&self, f: &Frame, plot: Rect) -> Vec<Spot> {
        let r = MARKER_R;
        let mut items: Vec<Spot> = vec![];
        for (i, e) in &self.event_index {
            if *i >= f.start && *i < f.end {
                items.push(Spot { kind: e.kind, time: e.time, value: e.value, estimate: e.estimate, x: f.x(*i as f64), y: 0.0, color: self.event_color(e), merged: 0 });
            }
        }
        if let (Some(next), Some(last)) = (self.next_earnings.filter(|_| self.events_on), self.bars.last()) {
            if next > last.time {
                let x = f.x(crate::drawings::index_of(&self.bars, next));
                if x > plot.x && x < plot.max_x() {
                    let e = ChartEvent { time: next, kind: EventKind::Upcoming, value: None, estimate: None };
                    items.push(Spot { kind: e.kind, time: next, value: None, estimate: None, x, y: 0.0, color: self.event_color(&e), merged: 0 });
                }
            }
        }
        // Declared dividends still ahead: drawn at their date once the chart is panned or zoomed out to it.
        if let Some(last) = self.bars.last().filter(|_| self.events_on) {
            for e in self.future_events.iter().filter(|e| e.time > last.time) {
                let x = f.x(crate::drawings::index_of(&self.bars, e.time));
                if x > plot.x && x < plot.max_x() {
                    items.push(Spot { kind: e.kind, time: e.time, value: e.value, estimate: e.estimate, x, y: 0.0, color: self.event_color(e), merged: 0 });
                }
            }
        }
        // Dense runs of one kind merge into their latest bubble (merge_dense), which says how many it stands for.
        let into = merge_dense(&items.iter().map(|e| (e.x, e.kind, e.time)).collect::<Vec<_>>(), r);
        for k in into.iter().flatten() {
            items[*k].merged += 1;
        }
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            into[k - 1].is_none()
        });
        items.sort_by(|a, b| a.x.total_cmp(&b.x).then(((a.kind == EventKind::Dividend) as u8).cmp(&((b.kind == EventKind::Dividend) as u8))));
        let mut rows_right: Vec<f64> = vec![];
        for e in items.iter_mut() {
            e.y = stack_row(&mut rows_right, e.x, plot.max_y(), r);
        }
        items
    }

    /// The bubble nearest a point, within reach (a finger's width on a touch screen).
    pub fn marker_at(&self, x: f64, y: f64, width: f64, height: f64, touch: bool) -> Option<Spot> {
        let plot = self.plot_rect(width, height);
        let f = self.frame(plot)?;
        let reach = if touch { 22.0 } else { MARKER_R + 2.0 };
        self.marker_spots(&f, plot)
            .into_iter()
            .map(|s| ((s.x - x).hypot(s.y - y), s))
            .filter(|(d, _)| *d <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s)| s)
    }

    pub(crate) fn render_events(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect) {
        let spots = self.marker_spots(f, plot);
        if spots.is_empty() {
            return;
        }
        let hot = self.hover.and_then(|(hx, hy)| {
            spots.iter().filter(|s| (s.x - hx).hypot(s.y - hy) <= MARKER_R + 2.0).min_by(|a, b| (a.x - hx).hypot(a.y - hy).total_cmp(&(b.x - hx).hypot(b.y - hy))).cloned()
        });
        for s in spots.iter().filter(|s| Some(*s) != hot.as_ref()) {
            self.bubble(ops, s, 1.0);
        }
        // The bubble under the pointer: larger, ringed, on top, with what it is.
        let Some(m) = hot else { return };
        let r = MARKER_R * 1.15 + 2.5;
        ops.push(Op::Stroke { path: vec![Seg::Ellipse(Rect { x: m.x - r, y: m.y - r, w: 2.0 * r, h: 2.0 * r })], color: m.color.opacity(0.45), width: 2.0, dash: vec![] });
        self.bubble(ops, &m, 1.15);
        let what = m.title();
        let (tw, th) = measure_text(&what, 10.0, Weight::Medium, Face::Plain);
        let (w, h) = (tw + 12.0, th + 4.0);
        let x = (m.x - tw / 2.0 - 6.0).max(plot.x + 2.0).min(plot.max_x() - w - 2.0);
        let y = m.y - r - th - 8.0;
        let tip = Rect { x, y, w, h };
        ops.push(Op::Fill { path: vec![Seg::RoundRect(tip, 4.0)], color: m.color });
        ops.push(Op::Text { text: what, x: x + w / 2.0, y: y + h / 2.0, anchor: Anchor::Center, size: 10.0, weight: Weight::Medium, face: Face::Plain, color: Rgba::WHITE });
    }

    fn bubble(&self, ops: &mut Vec<Op>, m: &Spot, scale: f64) {
        let r = MARKER_R * scale;
        let rect = Rect { x: m.x - r, y: m.y - r, w: 2.0 * r, h: 2.0 * r };
        ops.push(Op::Fill { path: vec![Seg::Ellipse(rect)], color: Rgba::hex(&self.theme.background) });
        let dash = if m.kind == EventKind::Upcoming { vec![2.0, 2.0] } else { vec![] };
        ops.push(Op::Stroke { path: vec![Seg::Ellipse(rect)], color: m.color, width: if dash.is_empty() { 1.5 } else { 1.2 }, dash });
        let letter = if m.kind == EventKind::Dividend { "D" } else { "E" };
        ops.push(Op::Text { text: letter.into(), x: m.x, y: m.y, anchor: Anchor::Center, size: 9.0 * scale, weight: Weight::Bold, face: Face::Plain, color: m.color });
    }
}
