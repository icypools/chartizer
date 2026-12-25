//! What the futures curve window shows (FuturesCurveView): the summary (front month, M1–M2 and M1–M12 spreads, the
//! curve's structure), today's curve with 1W / 1M / 3M / 1Y ago overlays as a draw list, the hovered contract's
//! numbers, and the table.

use crate::chart::{Anchor, Face, Weight, Op, Rect, Rgba, Seg};
use crate::fin_view::axis_scale;
use crate::format::{fmt, printf_f};
use crate::ta::{max2, max_of, min_of};
use crate::theme::palette::{self, BLUE, DOWN as RED, UP as GREEN};
use crate::futures::{CurveSpec, CurveStructure};
use serde_json::{json, Value};

pub const DAY: f64 = 86_400.0;

/// One contract: its Yahoo ticker, contract month (UTC first of month), last price and about a year of daily closes.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveContract {
    pub symbol: String,
    pub month: f64,
    pub last: f64,
    /// (time, close), oldest first.
    pub closes: Vec<(f64, f64)>,
}

impl CurveContract {
    pub fn close_on_or_before(&self, t: f64) -> Option<f64> {
        self.closes.iter().rev().find(|(ct, _)| *ct <= t).map(|(_, c)| *c)
    }

    /// "Mar '27".
    pub fn label(&self) -> String {
        label_of(self.month)
    }
}

/// A contract month as the window names it, "Mar '27" (the month's abbreviation and two-digit year, in UTC).
pub fn label_of(month: f64) -> String {
    if month.is_finite() { crate::timezones::utc(month).format("%b '%y").to_string() } else { String::new() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overlay {
    W1,
    M1,
    M3,
    Y1,
}

impl Overlay {
    pub const ALL: [Overlay; 4] = [Overlay::W1, Overlay::M1, Overlay::M3, Overlay::Y1];
    pub fn id(self) -> &'static str {
        match self {
            Overlay::W1 => "1W",
            Overlay::M1 => "1M",
            Overlay::M3 => "3M",
            Overlay::Y1 => "1Y",
        }
    }
    pub fn from_id(s: &str) -> Option<Overlay> {
        Overlay::ALL.into_iter().find(|o| o.id() == s)
    }
    pub fn days(self) -> f64 {
        match self {
            Overlay::W1 => 7.0,
            Overlay::M1 => 30.0,
            Overlay::M3 => 91.0,
            Overlay::Y1 => 365.0,
        }
    }
    pub fn color(self) -> &'static str {
        match self {
            Overlay::W1 => "#9598A1",
            Overlay::M1 => palette::MAGENTA,
            Overlay::M3 => palette::TEAL,
            Overlay::Y1 => palette::MARK,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Overlay::W1 => "1 Week Ago",
            Overlay::M1 => "1 Month Ago",
            Overlay::M3 => "3 Months Ago",
            Overlay::Y1 => "1 Year Ago",
        }
    }
}

/// The overlays as a comma list ("1M,1Y"), in their fixed order.
pub fn parse_overlays(s: &str) -> Vec<Overlay> {
    Overlay::ALL.into_iter().filter(|o| s.split(',').any(|p| p.trim() == o.id())).collect()
}

/// The list with one overlay switched on or off.
pub fn toggled(s: &str, id: &str) -> String {
    let on = parse_overlays(s);
    Overlay::ALL.into_iter().filter(|o| on.contains(o) != (o.id() == id)).map(Overlay::id).collect::<Vec<_>>().join(",")
}

fn past(c: &CurveContract, o: Overlay, now: f64) -> Option<f64> {
    c.close_on_or_before(now - o.days() * DAY)
}

/// A text and its color: hex, "secondary", or None for the primary color.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    pub color: Option<&'static str>,
}

/// A summary tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub title: String,
    pub value: String,
    pub color: Option<&'static str>,
    pub help: String,
}

/// What the window shows besides the drawing: the summary tiles (two contracts or more), each
/// contract's label and past closes (per overlay in `Overlay::ALL` order), the value axis for today plus the shown
/// overlays, the tips (title, Last, then each shown overlay) and the table cells (vs 1W … 1Y).
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub tiles: Vec<Tile>,
    pub labels: Vec<String>,
    pub past: Vec<Vec<Option<f64>>>,
    pub lo: f64,
    pub hi: f64,
    pub ticks: Vec<f64>,
    pub tips: Vec<Vec<Cell>>,
    pub table: Vec<Vec<Cell>>,
}

pub const SECONDARY: &str = "secondary";

fn up_down(up: bool) -> Option<&'static str> {
    Some(if up { GREEN } else { RED })
}

pub fn model(cs: &[CurveContract], shown: &[Overlay], now: f64) -> Model {
    let labels: Vec<String> = cs.iter().map(|c| c.label()).collect();
    let past: Vec<Vec<Option<f64>>> = Overlay::ALL.iter().map(|o| cs.iter().map(|c| self::past(c, *o, now)).collect()).collect();
    let at = |i: usize, o: Overlay| past[Overlay::ALL.iter().position(|x| *x == o).unwrap()][i];
    let mut tiles = vec![];
    if cs.len() >= 2 {
        let (m1, m2) = (cs[0].last, cs[1].last);
        let far = if cs.len() >= 12 { &cs[11] } else { &cs[cs.len() - 1] };
        let (near, whole) = (m2 - m1, far.last - m1);
        let shape = CurveStructure::new(&cs.iter().map(|c| c.last).collect::<Vec<_>>());
        let far_name = if cs.len() >= 12 { "M12".to_string() } else { format!("M{}", cs.len()) };
        let help = format!(
            "Of the {} month-to-month steps (first 12 contracts): {} up, {} down, {} flat (within ±0.1%). Contango or backwardation when 75% of the moves agree.",
            shape.up + shape.down + shape.flat, shape.up, shape.down, shape.flat
        );
        let tile = |title: String, value: String, color: Option<&'static str>, help: String| Tile { title, value, color, help };
        tiles = vec![
            tile(format!("Front Month ({})", labels[0]), fmt(m1), None, String::new()),
            tile("M1–M2 Spread".into(), printf_f(near, 2, true), up_down(near >= 0.0), String::new()),
            tile(
                format!("M1–{far_name} Spread ({})", far.label()),
                format!("{} ({}%)", printf_f(whole, 2, true), printf_f(whole / m1 * 100.0, 1, true)),
                up_down(whole >= 0.0),
                String::new(),
            ),
            tile("Structure".into(), shape.label.to_string(), None, help),
        ];
    }
    let mut vals: Vec<f64> = cs.iter().map(|c| c.last).collect();
    for o in shown {
        vals.extend((0..cs.len()).filter_map(|i| at(i, *o)));
    }
    let (top, bottom) = if vals.is_empty() { (1.0, 0.0) } else { (max_of(&vals), min_of(&vals)) };
    let span = max2(top - bottom, top * 0.002);
    let (lo, hi, ticks) = axis_scale(bottom - span * 0.08, top + span * 0.08, 5);
    let cell = |text: String, color: Option<&'static str>| Cell { text, color };
    let mut tips = vec![];
    let mut table = vec![];
    for (i, c) in cs.iter().enumerate() {
        let mut tip = vec![cell(format!("{} · {}", labels[i], c.symbol), None), cell(format!("Last  {}", fmt(c.last)), None)];
        for o in shown {
            tip.push(match at(i, *o) {
                Some(p) => {
                    let d = c.last - p;
                    cell(format!("vs {}  {} ({}%)", o.id(), printf_f(d, 2, true), printf_f(d / p * 100.0, 1, true)), up_down(d >= 0.0))
                }
                None => cell(format!("vs {}  n/a", o.id()), Some(SECONDARY)),
            });
        }
        tips.push(tip);
        table.push(
            Overlay::ALL
                .iter()
                .map(|o| match at(i, *o) {
                    Some(p) => cell(format!("{}%", printf_f((c.last - p) / p * 100.0, 1, true)), up_down(c.last >= p)),
                    None => cell(crate::format::NONE.into(), Some(SECONDARY)),
                })
                .collect(),
        );
    }
    Model { tiles, labels, past, lo, hi, ticks, tips, table }
}

/// Null for the primary and secondary colors (the shells pick those), else the hex.
fn color_json(c: Option<&'static str>) -> Value {
    match c {
        Some(h) if h != SECONDARY => json!(h),
        _ => Value::Null,
    }
}

/// Summary tiles: [title, value, color hex or null, help].
pub fn summary(cs: &[CurveContract]) -> Value {
    Value::Array(model(cs, &[], 0.0).tiles.into_iter().map(|t| json!([t.title, t.value, color_json(t.color), t.help])).collect())
}

/// Left and right margins of the plot (labels need room under the first dot; the axis on the right).
pub const PLOT_LEFT: f64 = 24.0;
pub const AXIS_W: f64 = 64.0;

/// The contract under x (nearest dot), if any.
pub fn index_at(n: usize, w: f64, x: f64) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let i = ((x - PLOT_LEFT) / (column_x(n, w, 1) - PLOT_LEFT)).round();
    (i >= 0.0 && (i as usize) < n).then_some(i as usize)
}

/// Where contract `i` of `n` is drawn.
fn column_x(n: usize, w: f64, i: usize) -> f64 {
    let pw = (w - AXIS_W - PLOT_LEFT).max(10.0);
    PLOT_LEFT + i as f64 * if n > 1 { pw / (n - 1) as f64 } else { pw }
}

/// The curve chart: grid and value axis, overlays (older first) as dotted lines, today in blue, contract labels
/// (thinned to fit), the hovered contract's guide and dot.
pub fn chart(cs: &[CurveContract], overlays: &[Overlay], now: f64, w: f64, h: f64, dark: bool, hover: Option<usize>) -> Vec<Op> {
    let secondary = Rgba::secondary(dark);
    let (top, bottom) = (10.0, 20.0);
    let plot = Rect { x: PLOT_LEFT, y: top, w: (w - AXIS_W - PLOT_LEFT).max(10.0), h: (h - top - bottom).max(10.0) };
    let Model { lo, hi, ticks, .. } = model(cs, overlays, now);
    let n = cs.len();
    let y = |v: f64| plot.max_y() - (v - lo) / (hi - lo) * plot.h;
    let x = |i: usize| column_x(n, w, i);
    let mut ops = vec![];
    for t in ticks.iter().filter(|t| **t >= lo && **t <= hi) {
        ops.push(Op::Stroke { path: vec![Seg::Move(plot.x, y(*t)), Seg::Line(plot.max_x(), y(*t))], color: secondary.opacity(0.12), width: 1.0, dash: vec![] });
        ops.push(Op::Text { text: fmt(*t), x: plot.max_x() + 8.0, y: y(*t), anchor: Anchor::Leading, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: secondary });
    }
    let mut line = |pts: Vec<(f64, f64)>, color: Rgba, width: f64| {
        if pts.len() < 2 {
            return;
        }
        let mut p = vec![Seg::Move(pts[0].0, pts[0].1)];
        p.extend(pts[1..].iter().map(|(a, b)| Seg::Line(*a, *b)));
        ops.push(Op::Stroke { path: p, color, width, dash: vec![] });
        ops.push(Op::Fill { path: pts.iter().map(|(a, b)| Seg::Ellipse(Rect { x: a - 3.0, y: b - 3.0, w: 6.0, h: 6.0 })).collect(), color });
    };
    for o in overlays.iter().rev() {
        line((0..n).filter_map(|i| past(&cs[i], *o, now).map(|v| (x(i), y(v)))).collect(), Rgba::hex(o.color()).opacity(0.85), 1.5);
    }
    line((0..n).map(|i| (x(i), y(cs[i].last))).collect(), Rgba::hex(BLUE), 2.2);
    let every = ((n as f64 * 44.0 / plot.w).ceil() as usize).max(1);
    for i in (0..n).filter(|i| i % every == 0) {
        ops.push(Op::Text { text: cs[i].label(), x: x(i), y: plot.max_y() + 11.0, anchor: Anchor::Center, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: secondary });
    }
    if let Some(hv) = hover.filter(|hv| *hv < n) {
        ops.push(Op::Stroke { path: vec![Seg::Move(x(hv), top), Seg::Line(x(hv), plot.max_y())], color: secondary.opacity(0.4), width: 1.0, dash: vec![3.0, 3.0] });
        ops.push(Op::Fill { path: vec![Seg::Ellipse(Rect { x: x(hv) - 5.0, y: y(cs[hv].last) - 5.0, w: 10.0, h: 10.0 })], color: Rgba::hex(BLUE) });
    }
    ops
}

/// The hovered contract's numbers: title, then [text, color or null] lines; "text" is all of it for a plain tooltip.
pub fn tip(c: &CurveContract, overlays: &[Overlay], now: f64) -> Value {
    let m = model(std::slice::from_ref(c), overlays, now);
    let t = &m.tips[0];
    json!({"text": t.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"), "title": t[0].text, "lines": t[1..].iter().map(|l| json!([l.text, color_json(l.color)])).collect::<Vec<_>>()})
}

/// Table rows: contract, symbol, last, and vs 1W / 1M / 3M / 1Y as [text, color or null].
pub fn table(cs: &[CurveContract], now: f64) -> Value {
    let m = model(cs, &[], now);
    let rows: Vec<Value> = cs
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let vs: Vec<Value> = m.table[i].iter().map(|v| json!([v.text, color_json(v.color)])).collect();
            json!({"label": m.labels[i], "symbol": c.symbol, "last": fmt(c.last), "vs": vs})
        })
        .collect();
    json!({"columns": COLUMNS, "rows": rows})
}

pub const SOURCE: &str = "Source: Yahoo Finance contract prices (delayed). Past curves use each contract's own close on that date; contracts that have expired since aren't available, so older curves start at today's front month.";

/// The table's headings.
pub const COLUMNS: [&str; 7] = ["Contract", "Symbol", "Last", "vs 1W", "vs 1M", "vs 3M", "vs 1Y"];

/// The window's title and the line beside it.
pub fn titles(s: &CurveSpec) -> (String, String) {
    (format!("{} Futures Curve", s.name), format!("{} · {}", s.root, s.exchange))
}

/// Too few contracts for a curve.
pub fn is_empty(cs: &[CurveContract]) -> bool {
    cs.len() < 2
}

/// Everything the window shows, for shells that go through the C ABI.
#[allow(clippy::too_many_arguments)]
pub fn view(spec: Option<&CurveSpec>, cs: &[CurveContract], overlays: &[Overlay], now: f64, w: f64, h: f64, dark: bool, hover: Option<usize>) -> Value {
    json!({
        "title": spec.map(|s| titles(s).0),
        "subtitle": spec.map(|s| titles(s).1),
        "count": cs.len(),
        "summary": summary(cs),
        "today": {"title": crate::words::w("today"), "color": BLUE},
        "overlays": Overlay::ALL.iter().map(|o| json!({"id": o.id(), "title": o.title(), "color": o.color(), "on": overlays.contains(o)})).collect::<Vec<_>>(),
        "ops": crate::draw_list::json(&chart(cs, overlays, now, w, h, dark, hover)),
        "axisWidth": AXIS_W,
        "tip": hover.and_then(|i| cs.get(i)).map(|c| tip(c, overlays, now)),
        // Where the tip's left edge goes: beside its contract, clear of the axis.
        "tipX": hover.map(|i| (column_x(cs.len(), w, i) + 10.0).min(w - AXIS_W - 170.0).max(0.0)),
        "table": table(cs, now),
        "source": SOURCE,
        "empty": is_empty(cs).then(|| crate::words::w("curveEmpty")),
    })
}

/// A generated contango curve (crude-like, with a year of closes per contract) for offline screenshots.
pub fn demo(spec: &CurveSpec, now: f64) -> Vec<CurveContract> {
    spec.contracts(&crate::futures::Contracts::made_up(now))
        .into_iter()
        .enumerate()
        .map(|(i, (symbol, month))| {
            let base = 64.0 + i as f64 * 0.42 - (i as f64 * 0.35).sin() * 0.6;
            let closes = (0..400)
                .map(|d| {
                    let t = now - (399 - d) as f64 * DAY;
                    let age = (399 - d) as f64;
                    // Further back the curve sat higher and flatter.
                    (t, base + age * 0.025 - age * 0.0009 * i as f64 + (age * 0.21).sin() * 0.8)
                })
                .collect::<Vec<_>>();
            CurveContract { symbol, month, last: closes.last().unwrap().1, closes }
        })
        .collect()
}
