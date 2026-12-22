//! Drawings on the price chart (Models.swift `Drawing`, `DrawingTool`, `ChartPoint`; ChartView.swift's drawing
//! code): the model in the Swift app's saved shape, placing with clicks or taps, magnet snapping, hit testing and
//! dragging handles. `chart.rs` renders them.

use crate::model::Bar;
use serde_json::{json, Value};

/// Swift's default Date encoding counts seconds from 2001-01-01; bars use Unix seconds.
pub const SWIFT_EPOCH: f64 = 978_307_200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawingTool {
    HorizontalRay,
    TrendLine,
    ParallelChannel,
    PriceRange,
    LongPosition,
    ShortPosition,
    FibRetracement,
    HorizontalLine,
    VerticalLine,
    Ray,
    Rectangle,
}

impl DrawingTool {
    /// Default favorites first, in favorites-bar order, then the extras.
    pub const ALL: [DrawingTool; 11] = [
        Self::HorizontalRay,
        Self::TrendLine,
        Self::ParallelChannel,
        Self::PriceRange,
        Self::LongPosition,
        Self::ShortPosition,
        Self::FibRetracement,
        Self::HorizontalLine,
        Self::VerticalLine,
        Self::Ray,
        Self::Rectangle,
    ];
    const FAVORITES: usize = 7;

    /// One of the tools a toolbar shows; the rest are under its More menu.
    pub fn favorite(self) -> bool {
        Self::ALL.iter().position(|t| *t == self).is_some_and(|i| i < Self::FAVORITES)
    }

    /// What to do next on a touch screen, while the tool is in hand.
    pub fn tap_hint(self) -> String {
        match self.clicks() {
            1 => format!("{}: tap the chart", self.title()),
            n => format!("{}: tap {n} points on the chart", self.title()),
        }
    }

    /// Swift's raw value.
    pub fn name(self) -> &'static str {
        match self {
            Self::HorizontalRay => "Horizontal ray",
            Self::TrendLine => "Trend line",
            Self::ParallelChannel => "Parallel channel",
            Self::PriceRange => "Date & price range",
            Self::LongPosition => "Long position",
            Self::ShortPosition => "Short position",
            Self::FibRetracement => "Fib retracement",
            Self::HorizontalLine => "Horizontal line",
            Self::VerticalLine => "Vertical line",
            Self::Ray => "Ray",
            Self::Rectangle => "Rectangle",
        }
    }

    /// The name as menus and tooltips show it ("Horizontal Ray"); `name` is the saved one.
    pub fn title(self) -> String {
        self.name().split(' ').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<Vec<_>>().join(" ")
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|t| t.name() == s)
    }

    /// Clicks needed to place it.
    pub fn clicks(self) -> usize {
        match self {
            Self::HorizontalRay | Self::HorizontalLine | Self::VerticalLine => 1,
            Self::ParallelChannel => 3,
            _ => 2,
        }
    }

    /// Areas: a click inside selects them, not just one on the outline.
    pub fn filled(self) -> bool {
        matches!(self, Self::Rectangle | Self::PriceRange | Self::LongPosition | Self::ShortPosition | Self::FibRetracement)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartPoint {
    /// Unix seconds.
    pub time: f64,
    pub price: f64,
}

impl ChartPoint {
    fn to_json(self) -> Value {
        json!({"time": self.time - SWIFT_EPOCH, "price": self.price})
    }
    pub fn from_json(v: &Value) -> Option<ChartPoint> {
        Some(ChartPoint { time: v.get("time")?.as_f64()? + SWIFT_EPOCH, price: v.get("price")?.as_f64()? })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub id: String,
    pub tool: DrawingTool,
    pub a: ChartPoint,
    pub b: ChartPoint,
    /// Channel width point, or the stop level of a position.
    pub c: Option<ChartPoint>,
    pub color: String,
}

impl Drawing {
    pub fn to_json(&self) -> Value {
        let mut o = json!({"id": self.id, "tool": self.tool.name(), "a": self.a.to_json(), "b": self.b.to_json(), "colorHex": self.color});
        if let Some(c) = self.c {
            o["c"] = c.to_json();
        }
        o
    }

    pub fn from_json(v: &Value) -> Option<Drawing> {
        Some(Drawing {
            id: v.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(crate::watchlist::new_id),
            tool: DrawingTool::from_name(v.get("tool")?.as_str()?)?,
            a: ChartPoint::from_json(v.get("a")?)?,
            b: ChartPoint::from_json(v.get("b")?)?,
            c: v.get("c").and_then(ChartPoint::from_json),
            color: v.get("colorHex").and_then(Value::as_str).unwrap_or("#2962FF").to_string(),
        })
    }

    /// A drawing from the points placed (`clicks()` of them), as ChartView finishes one.
    pub fn placed(tool: DrawingTool, pts: &[ChartPoint]) -> Drawing {
        let a = pts[0];
        let mut b = *pts.get(1).unwrap_or(&a);
        let mut c = pts.get(2).copied();
        match tool {
            DrawingTool::HorizontalRay | DrawingTool::HorizontalLine | DrawingTool::VerticalLine => b = a,
            DrawingTool::LongPosition | DrawingTool::ShortPosition => {
                // Stop at half the target's distance on the other side.
                c = Some(ChartPoint { time: b.time, price: a.price - (b.price - a.price) / 2.0 });
            }
            _ => {}
        }
        if tool == DrawingTool::ParallelChannel && c.is_none() {
            c = Some(b);
        }
        Drawing { id: crate::watchlist::new_id(), tool, a, b, c, color: "#2962FF".into() }
    }
}

/// Average time between the last bars (ChartView.barSpacing).
pub fn bar_spacing(bars: &[Bar]) -> f64 {
    if bars.len() < 2 {
        return 86400.0;
    }
    let n = (bars.len() - 1).min(20);
    (bars[bars.len() - 1].time - bars[bars.len() - 1 - n].time) / n as f64
}

/// The time at a fractional bar index (past either end: extrapolated by the bar spacing).
pub fn time_at_index(bars: &[Bar], x: f64) -> f64 {
    if bars.is_empty() {
        return 0.0;
    }
    let i = crate::chart::safe_int(x.round());
    let sp = bar_spacing(bars);
    if i < 0 {
        return bars[0].time + i as f64 * sp;
    }
    if i as usize >= bars.len() {
        return bars[bars.len() - 1].time + (i - bars.len() as i64 + 1) as f64 * sp;
    }
    bars[i as usize].time
}

/// The fractional index of a time (ChartView.index(of:)).
pub fn index_of(bars: &[Bar], t: f64) -> f64 {
    let (Some(first), Some(last)) = (bars.first(), bars.last()) else { return 0.0 };
    if t >= last.time {
        return (bars.len() - 1) as f64 + (t - last.time) / bar_spacing(bars);
    }
    if t <= first.time {
        return (t - first.time) / bar_spacing(bars);
    }
    let (mut lo, mut hi) = (0usize, bars.len() - 1);
    while lo + 1 < hi {
        let m = (lo + hi) / 2;
        if bars[m].time <= t {
            lo = m
        } else {
            hi = m
        }
    }
    lo as f64
}

/// The price a magnet picks on a bar for a pointer height: the high, low, open or close drawn closest to it.
pub fn snap_price(b: &Bar, pointer_y: f64, y: impl Fn(f64) -> f64) -> f64 {
    // Swift's `min(by:)`: a later price wins only when strictly closer (so NaN distances never win).
    let mut best = b.high;
    for p in [b.low, b.open, b.close] {
        if (y(p) - pointer_y).abs() < (y(best) - pointer_y).abs() {
            best = p;
        }
    }
    best
}

/// Where a click lands: the pointer position the preview was drawn for, when the click is within 6 points of it
/// (Magnet.clickLocation).
pub fn click_location(click: (f64, f64), hover: Option<(f64, f64)>) -> (f64, f64) {
    match hover {
        Some(h) if (h.0 - click.0).hypot(h.1 - click.1) <= 6.0 => h,
        _ => click,
    }
}

/// "12d", or "3h 20m" on intraday charts (Elapsed.format).
pub fn elapsed(seconds: f64, intraday: bool) -> String {
    let s = seconds.abs().round() as i64;
    if !intraday {
        return format!("{}d", (s as f64 / 86400.0).round() as i64);
    }
    let units = [(s / 86400, "d"), (s % 86400 / 3600, "h"), (s % 3600 / 60, "m")];
    let parts: Vec<String> = units.iter().skip_while(|u| u.0 == 0).take(2).filter(|u| u.0 > 0).map(|u| format!("{}{}", u.0, u.1)).collect();
    if parts.is_empty() {
        "0m".into()
    } else {
        parts.join(" ")
    }
}

// MARK: Outlines, hit tests and edits (ChartView's `outline`, `hitTest`, handle and body drags)

type P = (f64, f64);

/// What a drawing covers on screen: line segments (each its own subpath), or a rectangle for the area tools.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub lines: Vec<(P, P)>,
    pub area: Option<crate::chart::Rect>,
}

impl Outline {
    /// The rectangle's sides, for painters that stroke segments.
    pub fn segments(&self) -> Vec<(P, P)> {
        match self.area {
            Some(r) => {
                let (x0, y0, x1, y1) = (r.x, r.y, r.max_x(), r.max_y());
                vec![((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))]
            }
            None => self.lines.clone(),
        }
    }
}

/// A drawing's outline from its points on screen (`c` the channel's width point or a position's stop) in `plot`.
pub fn outline(tool: DrawingTool, a: P, b: P, c: Option<P>, plot: crate::chart::Rect) -> Outline {
    use crate::chart::Rect;
    let lines = |l: Vec<(P, P)>| Outline { lines: l, area: None };
    match tool {
        DrawingTool::TrendLine => lines(vec![(a, b)]),
        DrawingTool::Ray => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            if dx.abs() < 0.001 {
                return lines(vec![(a, (a.0, if dy >= 0.0 { plot.max_y() } else { plot.y }))]);
            }
            let tx = if dx > 0.0 { plot.max_x() } else { plot.x };
            lines(vec![(a, (tx, a.1 + dy * (tx - a.0) / dx))])
        }
        DrawingTool::HorizontalLine => lines(vec![((plot.x, a.1), (plot.max_x(), a.1))]),
        DrawingTool::HorizontalRay => lines(vec![(a, (plot.max_x(), a.1))]),
        DrawingTool::VerticalLine => lines(vec![((a.0, plot.y), (a.0, plot.max_y()))]),
        DrawingTool::ParallelChannel => {
            let mut l = vec![(a, b)];
            if let Some(c) = c {
                let off = channel_offset(a, b, c);
                l.push(((a.0, a.1 + off), (b.0, b.1 + off)));
            }
            lines(l)
        }
        DrawingTool::Rectangle | DrawingTool::PriceRange | DrawingTool::FibRetracement => {
            Outline { lines: vec![], area: Some(Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }) }
        }
        DrawingTool::LongPosition | DrawingTool::ShortPosition => {
            let s = c.unwrap_or(a);
            let (top, bottom) = (b.1.min(s.1), b.1.max(s.1));
            Outline { lines: vec![], area: Some(Rect { x: a.0, y: top, w: (b.0 - a.0).max(1.0), h: bottom - top }) }
        }
    }
}

/// A channel's second line: how far below (+) or above the first it runs, from its width point.
pub fn channel_offset(a: P, b: P, c: P) -> f64 {
    c.1 - (a.1 + (b.1 - a.1) * (c.0 - a.0) / (b.0 - a.0).max(0.001))
}

/// Core Graphics drops segments this short when it strokes a path (measured: a rectangle 0.0001 wide strokes as
/// its long sides alone, one 0.00011 wide as a rectangle).
const MIN_SEGMENT: f64 = 1e-4;

/// Inside a segment's stroke of `width` with butt ends (Core Graphics' default stroke): within width/2 of the line,
/// between the ends. A segment of MIN_SEGMENT or shorter has none.
fn in_band(p: P, a: P, b: P, width: f64) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= MIN_SEGMENT || !len.is_finite() {
        return false;
    }
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len;
    let across = ((p.0 - a.0) * dy - (p.1 - a.1) * dx) / len;
    along >= 0.0 && along <= len && across.abs() <= width / 2.0
}

/// A click at `p` on a drawing (ChartView.hitTest): within the outline's stroke of `width` (butt ends; a rectangle's
/// corners mitred square), or inside an area tool's rectangle. A flat rectangle (no width or height past
/// MIN_SEGMENT) is its long side's stroke, with flat ends (the 180° turns are bevelled).
/// Not matched: a rectangle with both sides under about 0.1 pt, whose corner joins Core Graphics draws or drops by
/// size (here always square).
pub fn hit(o: &Outline, p: P, width: f64) -> bool {
    let w2 = width / 2.0;
    if let Some(r) = o.area {
        let (wide, tall) = (r.w > MIN_SEGMENT, r.h > MIN_SEGMENT);
        if wide && tall {
            return p.0 >= r.x - w2 && p.0 <= r.max_x() + w2 && p.1 >= r.y - w2 && p.1 <= r.max_y() + w2;
        }
        // Its two long sides, nearly on top of each other.
        if wide {
            return in_band(p, (r.x, r.y), (r.max_x(), r.y), width) || in_band(p, (r.x, r.max_y()), (r.max_x(), r.max_y()), width);
        }
        if tall {
            return in_band(p, (r.x, r.y), (r.x, r.max_y()), width) || in_band(p, (r.max_x(), r.y), (r.max_x(), r.max_y()), width);
        }
        return false;
    }
    o.lines.iter().any(|(a, b)| in_band(p, *a, *b, width))
}

/// The first handle within `reach` (strictly) of `p`.
pub fn handle_at(handles: &[P], p: P, reach: f64) -> Option<usize> {
    handles.iter().position(|h| (h.0 - p.0).hypot(h.1 - p.1) < reach)
}

/// A drawing's points after a drag from `start` to `now` (chart points under the pointer): handle 0, 1 or 2 moves
/// that point, anything else moves them all by the drag's whole bars and price.
pub fn drag_edit(bars: &[Bar], pts: (ChartPoint, ChartPoint, Option<ChartPoint>), which: i64, start: ChartPoint, now: ChartPoint)
                 -> (ChartPoint, ChartPoint, Option<ChartPoint>) {
    let (mut a, mut b, mut c) = pts;
    match which {
        0 => a = now,
        1 => b = now,
        2 => c = Some(now),
        _ => {
            let di = index_of(bars, now.time) - index_of(bars, start.time);
            let dp = now.price - start.price;
            let shift = |p: ChartPoint| ChartPoint { time: time_at_index(bars, index_of(bars, p.time) + di), price: p.price + dp };
            a = shift(a);
            b = shift(b);
            c = c.map(shift);
        }
    }
    (a, b, c)
}

// MARK: Icons

/// Tool icons as filled polygons in a 16 × 16 box, so every shell draws the same glyphs with its own 2D API
/// (Windows and Android take the SVG path data; Linux fills the polygons with the theme's foreground).
pub type Icon = Vec<Vec<(f64, f64)>>;

fn bar(a: (f64, f64), b: (f64, f64), w: f64) -> Vec<(f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (nx, ny) = (-dy / l * w / 2.0, dx / l * w / 2.0);
    vec![(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)]
}

fn dot(c: (f64, f64), r: f64) -> Vec<(f64, f64)> {
    (0..12).map(|k| {
        let t = k as f64 * std::f64::consts::PI / 6.0;
        (c.0 + r * t.cos(), c.1 + r * t.sin())
    }).collect()
}

fn frame(x0: f64, y0: f64, x1: f64, y1: f64, w: f64) -> Icon {
    let h = w / 2.0;
    vec![bar((x0 - h, y0), (x1 + h, y0), w), bar((x1, y0), (x1, y1), w), bar((x1 + h, y1), (x0 - h, y1), w), bar((x0, y1), (x0, y0), w)]
}

fn solid(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(f64, f64)> {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

impl DrawingTool {
    pub fn icon(self) -> Icon {
        const W: f64 = 1.5;
        match self {
            Self::HorizontalRay => vec![dot((3.0, 8.0), 2.0), bar((3.0, 8.0), (12.0, 8.0), W), vec![(11.0, 5.0), (15.0, 8.0), (11.0, 11.0)]],
            Self::TrendLine => vec![dot((3.0, 13.0), 2.0), bar((3.0, 13.0), (13.0, 3.0), W), dot((13.0, 3.0), 2.0)],
            Self::ParallelChannel => vec![bar((1.5, 10.0), (10.0, 3.0), W), bar((6.0, 14.0), (14.5, 7.0), W), dot((1.5, 10.0), 1.5), dot((14.5, 7.0), 1.5)],
            Self::PriceRange => {
                let mut v = frame(2.0, 2.5, 14.0, 13.5, 1.2);
                v.push(bar((8.0, 5.5), (8.0, 12.0), W));
                v.push(vec![(5.5, 6.5), (8.0, 4.0), (10.5, 6.5)]);
                v
            }
            Self::LongPosition => {
                let mut v = frame(2.0, 2.5, 14.0, 8.0, 1.2);
                v.push(solid(1.4, 9.0, 14.6, 13.5));
                v
            }
            Self::ShortPosition => {
                let mut v = frame(2.0, 8.0, 14.0, 13.5, 1.2);
                v.push(solid(1.4, 2.5, 14.6, 7.0));
                v
            }
            Self::FibRetracement => [2.5, 6.0, 9.5, 13.0].iter().map(|y| bar((1.0, *y), (15.0, *y), 1.3)).collect(),
            Self::HorizontalLine => vec![bar((1.0, 8.0), (15.0, 8.0), W)],
            Self::VerticalLine => vec![bar((8.0, 1.0), (8.0, 15.0), W)],
            Self::Ray => vec![dot((3.0, 13.0), 2.0), bar((3.0, 13.0), (12.0, 4.0), W), vec![(9.2, 3.4), (14.5, 1.5), (12.6, 6.8)]],
            Self::Rectangle => frame(2.0, 4.0, 14.0, 12.0, W),
        }
    }
}

/// The pointer arrow of the strip's cursor button (16 × 16, as the tools' icons).
pub const CURSOR_ICON: &str = "M3,1L3,13L6.2,10.2L8.4,15L10.4,14.1L8.3,9.5L12.5,9.5Z";

/// A horseshoe magnet: two arms and the bend, with the poles at the top.
pub fn magnet_icon() -> Icon {
    let mut arc = vec![];
    for k in 0..=12 {
        let t = std::f64::consts::PI * k as f64 / 12.0;
        arc.push((8.0 - 5.5 * t.cos(), 9.0 + 5.5 * t.sin()));
    }
    for k in (0..=12).rev() {
        let t = std::f64::consts::PI * k as f64 / 12.0;
        arc.push((8.0 - 2.5 * t.cos(), 9.0 + 2.5 * t.sin()));
    }
    vec![arc, solid(2.5, 4.5, 5.5, 9.0), solid(10.5, 4.5, 13.5, 9.0), solid(2.5, 1.5, 5.5, 3.6), solid(10.5, 1.5, 13.5, 3.6)]
}

/// SVG path data for an icon (viewBox 0 0 16 16, nonzero fill).
pub fn icon_path(icon: &Icon) -> String {
    icon.iter()
        .map(|poly| {
            poly.iter().enumerate().map(|(i, (x, y))| format!("{}{:.2},{:.2}", if i == 0 { "M" } else { "L" }, x, y)).collect::<String>() + "Z"
        })
        .collect::<Vec<_>>()
        .join(" ")
}
