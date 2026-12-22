//! The chart as a draw list (ChartView.swift): price series in every chart type, volume, moving averages, compare
//! lines, overlay indicators, indicator panes with their own scales, price and time axes, the last-price tag and the
//! crosshair. Each platform paints the list with its own 2D API (Core Graphics, Cairo, Direct2D, Android Canvas).
//!
//! Coordinates are points, origin top left. Text is placed by an anchor point; the painter measures it.

use crate::format::{pane_label, pct, price_in};
use crate::indicators::{LineStyle, StudyOutput};
use crate::model::Interval;
use crate::ta::{max2, min2};
use crate::theme::{heikin_ashi, palette, ChartStyle, ChartTheme, ChartType, PriceScale};
use crate::Bar;
use chrono::{Datelike, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

/// Width of the price axis on the right.
pub const AXIS_WIDTH: f64 = 76.0;
/// Height of the time axis at the bottom.
pub const TIME_AXIS_HEIGHT: f64 = 24.0;
/// The extended-hours tag's height (two lines).
const EXT_TAG: f64 = 30.0;

/// The size a price tag's text takes so all of it fits the axis: `size`, smaller for a very long price.
fn fit_size(text: &str, size: f64, weight: Weight) -> f64 {
    let w = measure_text(text, size, weight, Face::Digits).0;
    size * (max2(AXIS_WIDTH - 8.0, 1.0) / max2(w, 1.0)).min(1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// "#RRGGBB" or "#RGB" (gray for anything else), as Swift's `Color(hex:)`.
    pub fn hex(s: &str) -> Rgba {
        let mut h: String = s.trim_matches('#').to_string();
        if h.chars().count() == 3 {
            h = h.chars().flat_map(|c| [c, c]).collect();
        }
        let v = u64::from_str_radix(&h, 16).unwrap_or(0x888888);
        Rgba { r: ((v >> 16) & 0xFF) as f32 / 255.0, g: ((v >> 8) & 0xFF) as f32 / 255.0, b: (v & 0xFF) as f32 / 255.0, a: 1.0 }
    }
    pub fn opacity(self, a: f64) -> Rgba {
        Rgba { a: self.a * a as f32, ..self }
    }
    pub const WHITE: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const BLACK: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    /// Light enough that black text reads better on it than white.
    pub fn is_light(self) -> bool {
        0.299 * self.r + 0.587 * self.g + 0.114 * self.b > 0.62
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn max_x(&self) -> f64 {
        self.x + self.w
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.h
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.max_x() && y >= self.y && y <= self.max_y()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    Rect(Rect),
    Ellipse(Rect),
    /// A rectangle with circular corners of this radius.
    RoundRect(Rect, f64),
    Close,
}

/// A rounded rectangle as lines, for painters without arcs: each corner a quarter circle in 6 steps.
pub fn round_rect_lines(r: Rect, k: f64) -> Vec<Seg> {
    let k = k.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let corners = [(r.max_x() - k, r.y + k, -90.0), (r.max_x() - k, r.max_y() - k, 0.0), (r.x + k, r.max_y() - k, 90.0), (r.x + k, r.y + k, 180.0)];
    let mut v = vec![];
    for (cx, cy, a0) in corners {
        for i in 0..=6 {
            let a = (a0 + 15.0 * i as f64).to_radians();
            let (x, y) = (cx + k * a.cos(), cy + k * a.sin());
            v.push(if v.is_empty() { Seg::Move(x, y) } else { Seg::Line(x, y) });
        }
    }
    v.push(Seg::Close);
    v
}

/// Which point of the text's box sits at (x, y), as SwiftUI's `UnitPoint`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// The point is the text's left edge, vertically centred.
    Leading,
    /// The point is the text's centre.
    Center,
    Trailing,
    Top,
    Bottom,
    TopLeading,
    TopTrailing,
    BottomLeading,
    BottomTrailing,
}

impl Anchor {
    /// The anchor as a fraction of the text's width and height from its top left.
    pub fn unit(self) -> (f64, f64) {
        match self {
            Anchor::Leading => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::Trailing => (1.0, 0.5),
            Anchor::Top => (0.5, 0.0),
            Anchor::Bottom => (0.5, 1.0),
            Anchor::TopLeading => (0.0, 0.0),
            Anchor::TopTrailing => (1.0, 0.0),
            Anchor::BottomLeading => (0.0, 1.0),
            Anchor::BottomTrailing => (1.0, 1.0),
        }
    }
}

/// Font weight of a text op (the system font's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Weight {
    Regular = 0,
    Medium = 1,
    Semibold = 2,
    Bold = 3,
}

/// The system font's design: proportional, proportional with even-width digits, or monospaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Plain = 0,
    Digits = 1,
    Mono = 2,
}

/// How a platform measures a text: (text, size, weight, face) to (width, height) in points.
pub type MeasureFn = dyn Fn(&str, f64, Weight, Face) -> (f64, f64) + Send + Sync;

static MEASURE: std::sync::RwLock<Option<Box<MeasureFn>>> = std::sync::RwLock::new(None);

/// Sets how texts are measured (each platform with its own fonts); `None` goes back to the estimate.
pub fn set_text_measure(f: Option<Box<MeasureFn>>) {
    if let Ok(mut m) = MEASURE.write() {
        *m = f;
    }
}

/// A text's size in points: the platform's measure when one is set, else an estimate (0.6 em a character, 1.2 em high).
pub fn measure_text(text: &str, size: f64, weight: Weight, face: Face) -> (f64, f64) {
    if let Ok(m) = MEASURE.read() {
        if let Some(f) = m.as_ref() {
            return f(text, size, weight, face);
        }
    }
    (text.chars().count() as f64 * size * 0.6, (size * 1.2).ceil())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Fill { path: Vec<Seg>, color: Rgba },
    Stroke { path: Vec<Seg>, color: Rgba, width: f64, dash: Vec<f64> },
    /// A vertical gradient from `top` at y0 to `bottom` at y1.
    Gradient { path: Vec<Seg>, top: Rgba, bottom: Rgba, y0: f64, y1: f64 },
    Text { text: String, x: f64, y: f64, anchor: Anchor, size: f64, weight: Weight, face: Face, color: Rgba },
    /// Clip what follows to a rectangle, until the matching `Unclip`.
    Clip(Rect),
    Unclip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChartOptions {
    pub log: bool,
    pub inverted: bool,
    pub percent: bool,
    pub auto_scale: bool,
}

/// A moving average or compare line already computed on the chart's bars.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesLine {
    pub name: String,
    pub values: Vec<f64>,
    pub color: String,
    pub width: f64,
    pub dashed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub out: StudyOutput,
    pub color: String,
    /// Height in points set by the user; `None`: the default for the chart's size (panes::heights).
    pub height: Option<f64>,
    /// Stretch on its axis (1 = fitted).
    pub scale: f64,
    /// Fixed decimals for its labels.
    pub precision: Option<usize>,
    /// Shade between the first and last guide level (default: when the scale is fixed).
    pub level_fill: Option<bool>,
}

/// Everything the chart shows; the platform keeps one per chart and calls `render`.
#[derive(Clone, Debug)]
pub struct Chart {
    pub bars: Vec<Bar>,
    pub interval: Interval,
    /// Time zone for the time axis and crosshair date.
    pub tz: Tz,
    pub style: ChartStyle,
    pub theme: ChartTheme,
    pub options: ChartOptions,
    pub price_scale: Option<PriceScale>,
    pub manual_range: Option<(f64, f64)>,
    /// Empty bars past the last one (negative) or bars scrolled off the right (positive).
    pub right_offset: f64,
    /// The charted symbol (how its prices are written) and what they are in (symbols.rs `price_unit`).
    pub symbol: String,
    pub unit: Option<String>,
    /// Bars across the plot.
    pub visible_count: f64,
    /// Zoomed since the zoom was last saved (session.rs "candleWidth").
    pub zoomed: bool,
    pub show_volume: bool,
    /// Close-only feed: drawn as a line whatever the chart type.
    pub close_only: bool,
    pub averages: Vec<SeriesLine>,
    pub compares: Vec<SeriesLine>,
    pub overlays: Vec<StudyOutput>,
    /// Each overlay's visual-order key ("st:<study id>"), parallel to `overlays` (may be shorter: unkeyed overlays).
    pub overlay_keys: Vec<String>,
    pub panes: Vec<Pane>,
    /// How many of `panes` sit above the price chart.
    pub panes_above: usize,
    pub hover: Option<(f64, f64)>,
    /// Another grid chart's crosshair time (grid crosshair sync): a vertical line at the last bar at or before it,
    /// when this chart has no crosshair of its own.
    pub sync_time: Option<f64>,
    /// The symbol's drawings, the selected one, and the tool being placed with the points placed so far.
    pub drawings: Vec<crate::drawings::Drawing>,
    pub selected: Option<String>,
    pub active_tool: Option<crate::drawings::DrawingTool>,
    pub pending: Vec<crate::drawings::ChartPoint>,
    /// Magnet mode: points snap to the nearest high, low, open or close.
    pub magnet: bool,
    /// Earnings and dividends by bar (events::index_events), and the next earnings date.
    pub event_index: Vec<(usize, crate::events::ChartEvent)>,
    pub next_earnings: Option<f64>,
    /// The earnings and dividend bubbles are on (prefs "chart.events"); off, the upcoming-earnings bubble goes too.
    pub events_on: bool,
    /// Declared dividends whose ex-date is still ahead (events.rs draws them where the time axis reaches).
    pub future_events: Vec<crate::events::ChartEvent>,
    /// Volume profile studies (drawn behind the price, over the volume).
    pub profiles: Vec<ProfileLayer>,
    /// The price chart's layers back to front (crate::layers keys, resolved); empty: the shipped order.
    pub layers: Vec<String>,
    /// A pane being resized (index, height) and one being stretched on its axis (index, stretch), during the gesture.
    pub pane_drag: Option<(usize, f64)>,
    pub pane_stretch: Option<(usize, f64)>,
    /// The platform's accent color (the dots on points placed by touch); `None`: the palette's blue.
    pub accent: Option<Rgba>,
    /// Extended-hours shading (US stocks, intraday): the tint, its opacity for pre- / post-market and for overnight.
    pub ext_session: Option<(Rgba, f64, f64)>,
    /// The extended-hours price (pre-market, after hours, overnight) on a daily or longer chart: a dotted line with its
    /// own "Extended" tag beside the last close (session.rs `extended_quote`); the bars stay as they are.
    pub ext_price: Option<f64>,
    /// A second row of times under the axis in this zone (the device's, when it differs from the chart's).
    pub second_zone: Option<Tz>,
    /// Times on a 12-hour clock without am / pm (the Mac's "hh:mm" in a 12-hour locale).
    pub clock12: bool,
    /// The series selected in the legend or by a click ("st:<id>", "ma:<id>", "cmp:<symbol>", "volume"): drawn
    /// stronger.
    pub selected_series: Option<String>,
    /// Each moving average's key ("ma:<id>"), parallel to `averages`; each pane's ("st:<id>"), parallel to `panes`.
    pub average_keys: Vec<String>,
    pub pane_keys: Vec<String>,
    /// Boxes drawing labels keep clear of (the platform's legend and tools over the chart); `None`: the legend's line.
    pub label_keepouts: Option<Vec<Rect>>,
    /// Quarterly financials, for the earnings bubbles' beat or miss when an event has no numbers of its own.
    pub quarterly: Vec<crate::financials::FinPeriod>,
}

/// Visible bars and the mappings between bars, prices and points.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Visible bar indices [start, end).
    pub start: usize,
    pub end: usize,
    /// Fractional index at the right edge.
    pub last_index: f64,
    pub per_bar: f64,
    /// Price range, in scale units (log and percent aware).
    pub lo: f64,
    pub hi: f64,
    pub plot: Rect,
    pub opts: ChartOptions,
    /// Percent mode's reference price.
    pub base: f64,
}

impl Frame {
    pub fn x(&self, i: f64) -> f64 {
        self.plot.max_x() - (self.last_index - i + 0.5) * self.per_bar
    }
    pub fn f_index(&self, x: f64) -> f64 {
        self.last_index + 0.5 - (self.plot.max_x() - x) / self.per_bar
    }
    pub fn index(&self, x: f64) -> i64 {
        safe_int(self.f_index(x).round())
    }
    /// Price to scale units.
    pub fn v(&self, p: f64, base: Option<f64>) -> f64 {
        let b = base.unwrap_or(self.base);
        if self.opts.percent {
            return if self.opts.log { max2(p / b, 1e-9).ln() } else { (p / b - 1.0) * 100.0 };
        }
        if self.opts.log { max2(p, 1e-9).ln() } else { p }
    }
    pub fn price_from_v(&self, u: f64) -> f64 {
        if self.opts.percent {
            return if self.opts.log { u.exp() * self.base } else { (u / 100.0 + 1.0) * self.base };
        }
        if self.opts.log { u.exp() } else { u }
    }
    /// Scale units to the axis label value (price, or percent in percent mode).
    pub fn label_from_v(&self, u: f64) -> f64 {
        if self.opts.percent {
            return if self.opts.log { (u.exp() - 1.0) * 100.0 } else { u };
        }
        if self.opts.log { u.exp() } else { u }
    }
    pub fn y_v(&self, u: f64) -> f64 {
        let t = (u - self.lo) / (self.hi - self.lo);
        if self.opts.inverted { self.plot.y + t * self.plot.h } else { self.plot.max_y() - t * self.plot.h }
    }
    pub fn y(&self, p: f64, base: Option<f64>) -> f64 {
        self.y_v(self.v(p, base))
    }
    pub fn price_at(&self, y: f64) -> f64 {
        let mut t = (self.plot.max_y() - y) / self.plot.h;
        if self.opts.inverted {
            t = 1.0 - t;
        }
        self.price_from_v(self.lo + t * (self.hi - self.lo))
    }
}

/// Int(Double) that never traps: NaN and ±∞ give 0, huge values are clamped.
pub fn safe_int(d: f64) -> i64 {
    if !d.is_finite() {
        return 0;
    }
    d.clamp(-1e12, 1e12) as i64
}

fn local(t: f64, tz: Tz) -> chrono::DateTime<Tz> {
    Utc.timestamp_opt(t.floor() as i64, 0).single().unwrap_or_default().with_timezone(&tz)
}

#[path = "chart_drawings.rs"]
mod chart_drawings;
pub use chart_drawings::LEFT_STRIP;
#[path = "chart_profiles.rs"]
mod chart_profiles;
#[path = "chart_hit.rs"]
mod chart_hit;
pub use chart_profiles::{ProfileLayer, VpOptions};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// One item of the price chart's visual order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Layer {
    Volume,
    Profile(usize),
    Price,
    Averages,
    Overlay(usize),
    Compare(usize),
    Drawings,
}

struct Path(Vec<Seg>);

impl Path {
    fn new() -> Self {
        Path(vec![])
    }
    fn mv(&mut self, x: f64, y: f64) {
        self.0.push(Seg::Move(x, y));
    }
    fn ln(&mut self, x: f64, y: f64) {
        self.0.push(Seg::Line(x, y));
    }
    fn rect(&mut self, r: Rect) {
        self.0.push(Seg::Rect(r));
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn line_path(a: (f64, f64), b: (f64, f64)) -> Vec<Seg> {
    vec![Seg::Move(a.0, a.1), Seg::Line(b.0, b.1)]
}

impl Chart {
    pub fn new(theme: ChartTheme) -> Chart {
        Chart {
            bars: vec![],
            interval: Interval::D1,
            tz: chrono_tz::America::New_York,
            style: ChartStyle::default(),
            theme,
            options: ChartOptions { auto_scale: true, ..Default::default() },
            price_scale: None,
            manual_range: None,
            right_offset: -6.0,
            symbol: String::new(),
            unit: None,
            visible_count: 150.0,
            zoomed: false,
            show_volume: true,
            close_only: false,
            averages: vec![],
            compares: vec![],
            overlays: vec![],
            overlay_keys: vec![],
            panes: vec![],
            panes_above: 0,
            hover: None,
            label_keepouts: None,
            selected_series: None,
            second_zone: None,
            ext_session: None,
            ext_price: None,
            accent: None,
            pane_drag: None,
            pane_stretch: None,
            clock12: false,
            average_keys: vec![],
            pane_keys: vec![],
            quarterly: vec![],
            sync_time: None,
            drawings: vec![],
            selected: None,
            active_tool: None,
            pending: vec![],
            magnet: false,
            event_index: vec![],
            next_earnings: None,
            events_on: true,
            future_events: vec![],
            profiles: vec![],
            layers: vec![],
        }
    }

    pub(crate) fn tc(&self, hex: &str) -> Rgba {
        Rgba::hex(&self.theme.resolve(hex))
    }

    /// Pane heights fitted into `h` (the chart's height without the time axis).
    pub fn pane_heights(&self, h: f64) -> Vec<f64> {
        let mut sizes: Vec<Option<f64>> = self.panes.iter().map(|p| p.height).collect();
        if let Some((k, h)) = self.pane_drag.filter(|d| d.0 < sizes.len()) {
            sizes[k] = Some(h);
        }
        crate::panes::heights(h, &sizes)
    }

    /// The default height for a new pane on a chart `h` tall.
    pub fn default_pane_height(h: f64, panes: usize) -> f64 {
        min2(min2(140.0, max2(70.0, h * 0.2)), h * 0.6 / panes.max(1) as f64)
    }

    /// The time axis' height: taller with a second row of times in this device's zone.
    pub fn time_axis_height(&self) -> f64 {
        if self.second_zone.is_some() { TIME_AXIS_HEIGHT + 12.0 } else { TIME_AXIS_HEIGHT }
    }

    /// "09:30" (in a 12-hour clock without am / pm: "09:30" for 21:30, "12:05" after midnight).
    fn hm(&self, d: &chrono::DateTime<Tz>) -> String {
        let h = if self.clock12 { (d.hour() + 11) % 12 + 1 } else { d.hour() };
        format!("{:02}:{:02}", h, d.minute())
    }

    /// The crosshair's second line: the time in this device's zone (with the weekday and day when the day differs).
    fn local_label(&self, t: f64, z: Tz) -> String {
        let (a, b) = (local(t, self.tz), local(t, z));
        let s = if a.day() == b.day() { self.hm(&b) } else { format!("{} {}, {}", WEEKDAYS[b.weekday().num_days_from_monday() as usize], b.day(), self.hm(&b)) };
        format!("{s} {}", crate::timezones::abbr(z, t))
    }

    /// The price chart's rectangle in a chart of this size.
    pub fn plot_rect(&self, width: f64, height: f64) -> Rect {
        let hs = self.pane_heights(height - self.time_axis_height());
        crate::panes::plot_rect(width, height, self.time_axis_height(), AXIS_WIDTH, &hs, self.panes_above)
    }

    /// How far above the chart's bottom edge the bottom of the floating source label (and the scale switches) sits:
    /// on the price chart, whatever is below it (the time axis, one or two rows; indicator panes), clear of the lowest
    /// row of event bubbles (crate::events::LABEL_CLEARANCE above the price plot's bottom).
    pub fn source_label_bottom(&self, width: f64, height: f64) -> f64 {
        let plot = self.plot_rect(width, height);
        (height - plot.max_y()).max(0.0) + crate::events::LABEL_CLEARANCE
    }

    /// Candles between about 60 pt wide and 1 pt, whatever the length of the history (crate::viewport).
    pub fn clamp_count(&self, c: f64, plot_width: f64) -> f64 {
        crate::viewport::clamp_count(c, plot_width, self.bars.len())
    }

    pub fn clamp_offset(&self, o: f64) -> f64 {
        crate::viewport::clamp_offset(o, self.visible_count, self.bars.len())
    }

    /// Pan by `dx` points (positive: back in time).
    pub fn pan(&mut self, dx: f64, plot_width: f64) {
        self.right_offset = crate::viewport::scroll_pan(self.right_offset, dx, plot_width, self.visible_count, self.bars.len());
    }

    /// Zoom by a factor (> 1: more bars), keeping the right edge.
    pub fn zoom(&mut self, factor: f64, plot_width: f64) {
        self.visible_count = self.clamp_count(self.visible_count * factor, plot_width);
        self.zoomed = true;
        if self.right_offset < 0.0 {
            self.right_offset = max2(self.right_offset, -self.visible_count * 0.3);
        }
    }

    pub fn frame(&self, plot: Rect) -> Option<Frame> {
        self.fit(plot).map(|f| f.frame)
    }

    /// The frame and the auto-fitted range (crate::viewport::fit).
    pub fn fit(&self, plot: Rect) -> Option<crate::viewport::Fit> {
        let lines: Vec<&[f64]> = self.compares.iter().map(|c| &c.values[..]).collect();
        crate::viewport::fit(&self.bars, &lines, self.right_offset, self.visible_count, plot, self.options, self.show_volume, self.manual_range, self.price_scale)
    }

    /// The bar under x (for legends), or the last bar.
    pub fn bar_at(&self, x: Option<f64>, width: f64, height: f64) -> Option<usize> {
        let plot = self.plot_rect(width, height);
        let f = self.frame(plot)?;
        match x {
            Some(x) if x < plot.max_x() => Some(f.index(x).clamp(0, self.bars.len() as i64 - 1) as usize),
            _ => Some(self.bars.len() - 1),
        }
    }

    /// The bar the legend reads (crate::legend::index): under the pointer, else the latest.
    pub fn legend_index(&self, width: f64, height: f64) -> Option<usize> {
        let f = self.frame(self.plot_rect(width, height))?;
        crate::legend::index(&f, self.hover, self.bars.len(), true)
    }

    /// The time of the bar under the crosshair (what the other charts of a grid line up on), if it's over the chart.
    pub fn hover_time(&self, width: f64, height: f64) -> Option<f64> {
        let (hx, hy) = self.hover?;
        self.time_at(hx, hy, width, height)
    }

    /// The time of the bar under (x, y) in a chart of this size, on the price chart or a pane.
    pub fn time_at(&self, hx: f64, hy: f64, width: f64, height: f64) -> Option<f64> {
        let plot = self.plot_rect(width, height);
        let hs = self.pane_heights(height - self.time_axis_height());
        let full = Rect { x: plot.x, y: 0.0, w: plot.w, h: plot.h + hs.iter().sum::<f64>() };
        if !full.contains(hx, hy) {
            return None;
        }
        let f = self.frame(plot)?;
        let i = f.index(hx).clamp(0, self.bars.len() as i64 - 1) as usize;
        Some(self.bars[i].time)
    }

    /// The last bar at or before `t` (none before the first bar): where another chart's crosshair time falls here.
    pub fn sync_index(&self, t: f64) -> Option<usize> {
        crate::axis::sync_index(self.bars.len(), |i| self.bars[i].time, t)
    }

    /// The x of time `t` in a chart of this size (the sync line's place), when that bar is on screen.
    pub fn time_x(&self, t: f64, width: f64, height: f64) -> Option<f64> {
        let f = self.frame(self.plot_rect(width, height))?;
        let i = self.sync_index(t).filter(|i| *i >= f.start && *i < f.end)?;
        Some(f.x(i as f64))
    }

    pub fn date_label(&self, t: f64) -> String {
        let d = local(t, self.tz);
        let wd = WEEKDAYS[d.weekday().num_days_from_monday() as usize];
        let mo = MONTHS[d.month0() as usize];
        if self.interval.is_intraday() {
            format!("{wd}, {mo} {} at {}", d.day(), self.hm(&d))
        } else {
            format!("{wd}, {mo} {}, {:02}", d.day(), d.year() % 100)
        }
    }

    /// The draw list for a chart of this size.
    pub fn render(&self, width: f64, height: f64) -> Vec<Op> {
        let mut ops = vec![];
        let t = &self.theme;
        ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: 0.0, y: 0.0, w: width, h: height })], color: Rgba::hex(&t.background) });
        let plot = self.plot_rect(width, height);
        let hs = self.pane_heights(height - self.time_axis_height());
        let full = Rect { x: plot.x, y: 0.0, w: plot.w, h: plot.h + hs.iter().sum::<f64>() };
        let Some(f) = self.frame(plot) else { return ops };
        let text = Rgba::hex(&t.text);
        let mono = if t.monospaced { Face::Mono } else { Face::Digits };

        // Axis lines.
        ops.push(Op::Stroke {
            path: vec![Seg::Move(plot.max_x(), plot.y), Seg::Line(plot.max_x(), plot.max_y()), Seg::Line(plot.x, plot.max_y())],
            color: Rgba::hex(&t.axis),
            width: 1.0,
            dash: vec![],
        });

        // Price axis labels.
        let o = self.options;
        let unit = if o.percent { Some("%") } else { self.unit.as_deref() };
        // The unit sits at the axis' top; a label too close to it is left out.
        let ticks: Vec<(f64, f64)> = crate::axis::price_ticks(&f).into_iter().filter(|(_, y)| unit.is_none() || *y > plot.y + 24.0).collect();
        let labels = if o.percent {
            ticks.iter().map(|(p, _)| pct(*p)).collect()
        } else {
            let prices: Vec<f64> = ticks.iter().map(|(p, _)| *p).collect();
            crate::format::axis_prices(&prices, &self.symbol, |t| measure_text(t, 11.0, Weight::Regular, mono).0 <= AXIS_WIDTH - 10.0)
        };
        if let Some(u) = unit {
            ops.push(Op::Text {
                text: u.to_string(),
                x: plot.max_x() + 6.0,
                y: plot.y + 10.0,
                anchor: Anchor::Leading,
                size: 9.0,
                weight: Weight::Regular,
                face: Face::Plain,
                color: text.opacity(0.7),
            });
        }
        for (label, (_, y)) in labels.into_iter().zip(ticks) {
            ops.push(Op::Text {
                text: label,
                x: plot.max_x() + 6.0,
                y,
                anchor: Anchor::Leading,
                size: 11.0,
                weight: Weight::Regular,
                face: mono,
                color: text,
            });
        }

        self.time_axis(&mut ops, &f, full, text);
        self.draw_panes(&mut ops, &f, plot, &hs);

        ops.push(Op::Clip(plot));
        // Pre-market / after-hours / overnight background (US stocks, intraday only), a faint tint over the theme's.
        if let Some((tint, a, n)) = self.ext_session {
            let (mut ext, mut night) = (vec![], vec![]);
            for i in f.start..f.end {
                let r = Seg::Rect(Rect { x: f.x(i as f64) - f.per_bar / 2.0, y: plot.y, w: f.per_bar + 0.5, h: plot.h });
                match crate::symbols::UsSession::of(self.bars[i].time) {
                    crate::symbols::UsSession::Pre | crate::symbols::UsSession::Post => ext.push(r),
                    crate::symbols::UsSession::Overnight => night.push(r),
                    crate::symbols::UsSession::Regular => {}
                }
            }
            ops.push(Op::Fill { path: ext, color: tint.opacity(a) });
            ops.push(Op::Fill { path: night, color: tint.opacity(n) });
        }
        for l in self.layer_items() {
            self.draw_layer(&mut ops, l, &f, plot);
        }
        self.render_events(&mut ops, &f, plot);
        // Last price.
        let ink = self.tc(&t.line);
        let last = self.bars[self.bars.len() - 1];
        let y = f.y(last.close, None);
        ops.push(Op::Stroke { path: line_path((plot.x, y), (plot.max_x(), y)), color: ink.opacity(0.6), width: 1.0, dash: vec![2.0, 3.0] });
        // The extended-hours price (daily and longer): its own dotted line, the candle unchanged.
        let ext = self.ext_price.map(|p| (p, f.y(p, None))).filter(|(_, ey)| *ey > plot.y && *ey < plot.max_y());
        let ext_color = self.tc(t.extended_color());
        if let Some((_, ey)) = ext {
            ops.push(Op::Stroke { path: line_path((plot.x, ey), (plot.max_x(), ey)), color: ext_color.opacity(0.85), width: 1.0, dash: vec![1.0, 3.0] });
        }
        ops.push(Op::Unclip);
        self.profile_axis_tags(&mut ops, &f, plot);
        let last_shown = y > plot.y && y < plot.max_y();
        if last_shown {
            let label = if o.percent { pct(f.label_from_v(f.v(last.close, None))) } else { price_in(last.close, &self.symbol) };
            self.tag(&mut ops, label, y, plot.max_x(), ink, 20.0, 11.0);
        }
        if let Some((p, ey)) = ext {
            let value = if o.percent { pct(f.label_from_v(f.v(p, None))) } else { price_in(p, &self.symbol) };
            // Two lines inside the axis, so it never covers a candle; clear of the last price's tag (20 tall).
            let ty = crate::axis::clear_tag_y(last_shown.then_some(y), ey, (20.0 + EXT_TAG) / 2.0, plot.y, plot.max_y());
            self.ext_tag(&mut ops, value, ty, plot.max_x(), ext_color);
        }
        for c in &self.compares {
            if let Some((y, v)) = compare_tag(&f, &c.values) {
                let label = if o.percent { pct(v) } else { price_in(v, &c.name) };
                self.tag(&mut ops, label, y, plot.max_x(), self.tc(&c.color), 20.0, 11.0);
            }
        }
        // Another chart's crosshair (grid sync): the vertical line at the same time (ChartView.syncTime).
        if self.hover.is_none() {
            if let Some(i) = self.sync_time.and_then(|t| self.sync_index(t)).filter(|i| *i >= f.start && *i < f.end) {
                let x = f.x(i as f64);
                let mut line = Path::new();
                line.mv(x, full.y);
                line.ln(x, full.max_y());
                ops.push(Op::Stroke { path: line.0, color: text.opacity(0.4), width: 1.0, dash: vec![4.0, 4.0] });
            }
        }
        // Crosshair: through the panes, with price and date tags.
        let bottom = if self.show_volume { plot.h * 0.18 } else { 22.0 };
        if let Some((hx, hy)) = self.hover {
            if let Some(c) = crate::axis::crosshair(&f, full, hx, hy, self.bars.len(), bottom) {
                let mut cross = Path::new();
                if c.in_plot {
                    cross.mv(plot.x, hy);
                    cross.ln(plot.max_x(), hy);
                }
                let (i, x) = (c.index, c.x);
                cross.mv(x, full.y);
                cross.ln(x, full.max_y());
                ops.push(Op::Stroke { path: cross.0, color: text.opacity(0.5), width: 1.0, dash: vec![4.0, 4.0] });
                if let Some(pv) = c.price {
                    let label = if o.percent { pct(f.label_from_v(f.v(pv, None))) } else { price_in(pv, &self.symbol) };
                    self.tag(&mut ops, label, hy, plot.max_x(), Rgba::hex(&t.tag), 20.0, 11.0);
                }
                let bt = self.bars[i].time;
                let dl = self.date_label(bt);
                if let Some(z) = self.second_zone {
                    // Two lines: the chart's zone, then this device's ("11:30 PT"; with the day when it differs).
                    let primary = format!("{dl} {}", crate::timezones::abbr(self.tz, bt));
                    let second = self.local_label(bt, z);
                    let w = primary.chars().count().max(second.chars().count()) as f64 * 7.0 + 14.0;
                    ops.push(Op::Fill { path: vec![Seg::RoundRect(Rect { x: x - w / 2.0, y: full.max_y() + 2.0, w, h: 32.0 }, 3.0)], color: Rgba::hex(&t.tag) });
                    ops.push(Op::Text { text: primary, x, y: full.max_y() + 11.0, anchor: Anchor::Center, size: 11.0, weight: Weight::Regular, face: mono, color: Rgba::WHITE });
                    ops.push(Op::Text { text: second, x, y: full.max_y() + 26.0, anchor: Anchor::Center, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: Rgba::WHITE.opacity(0.75) });
                } else {
                    let w = dl.chars().count() as f64 * 7.0 + 14.0;
                    ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: x - w / 2.0, y: full.max_y() + 2.0, w, h: 20.0 })], color: Rgba::hex(&t.tag) });
                    ops.push(Op::Text { text: dl, x, y: full.max_y() + 12.0, anchor: Anchor::Center, size: 11.0, weight: Weight::Regular, face: mono, color: Rgba::WHITE });
                }
            }
        }
        ops
    }

    /// What's drawn on the price chart, back to front: `layers` (keys missing from the chart skipped), or the shipped
    /// order (crate::layers::rank) when it is empty.
    fn layer_items(&self) -> Vec<Layer> {
        let mut shipped = vec![Layer::Volume];
        shipped.extend((0..self.profiles.len()).map(Layer::Profile));
        shipped.extend([Layer::Price, Layer::Averages]);
        shipped.extend((0..self.overlays.len()).map(Layer::Overlay));
        shipped.extend((0..self.compares.len()).map(Layer::Compare));
        shipped.push(Layer::Drawings);
        if self.layers.is_empty() {
            return shipped;
        }
        let key = |l: &Layer| -> Option<String> {
            Some(match *l {
                Layer::Volume => "volume".into(),
                Layer::Price => "price".into(),
                Layer::Averages => "ma".into(),
                Layer::Drawings => "drawings".into(),
                Layer::Compare(i) => format!("cmp:{}", self.compares[i].name),
                Layer::Overlay(i) => self.overlay_keys.get(i)?.clone(),
                Layer::Profile(i) => self.profiles[i].key.clone(),
            })
        };
        let mut out = vec![];
        for k in &self.layers {
            out.extend(shipped.iter().filter(|l| key(l).as_deref() == Some(k.as_str())).copied());
        }
        out
    }

    fn draw_layer(&self, ops: &mut Vec<Op>, l: Layer, f: &Frame, plot: Rect) {
        match l {
            Layer::Volume if self.show_volume => self.volume(ops, f, plot),
            Layer::Volume => {}
            Layer::Profile(i) => self.render_profile(ops, &self.profiles[i], f, plot),
            Layer::Price => self.price(ops, f, plot),
            Layer::Averages => {
                for (k, a) in self.averages.iter().enumerate() {
                    let w = a.width + if self.is_selected(self.average_keys.get(k).map(String::as_str)) { 1.5 } else { 0.0 };
                    self.stroke_line(ops, &a.values, f, self.tc(&a.color), w, None, a.dashed);
                }
            }
            Layer::Compare(i) => {
                let c = &self.compares[i];
                if c.values.len() == self.bars.len() {
                    let cb = compare_base(&c.values, f.start, f.end);
                    let w = if self.is_selected(Some(&format!("cmp:{}", c.name))) { 3.5 } else { c.width };
                    self.stroke_line(ops, &c.values, f, self.tc(&c.color), w, if self.options.percent { cb } else { None }, false);
                }
            }
            Layer::Overlay(i) => {
                let out = &self.overlays[i];
                if out.lines.first().map(|l| l.values.len()) == Some(self.bars.len()) {
                    let e = if self.is_selected(self.overlay_keys.get(i).map(String::as_str)) { 1.5 } else { 0.0 };
                    self.study(ops, out, f, &|v| f.y(v, None), None, e);
                }
            }
            Layer::Drawings => self.render_drawings(ops, f, plot),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tag(&self, ops: &mut Vec<Op>, text: String, y: f64, x: f64, color: Rgba, h: f64, size: f64) {
        ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x, y: y - h / 2.0, w: AXIS_WIDTH, h })], color });
        let size = fit_size(&text, size, Weight::Semibold);
        ops.push(Op::Text {
            text,
            x: x + 6.0,
            y,
            anchor: Anchor::Leading,
            size,
            weight: Weight::Semibold,
            face: Face::Digits,
            color: if color.is_light() { Rgba::BLACK } else { Rgba::WHITE },
        });
    }

    /// The extended-hours price's tag: "Extended" small over the price, as wide as the axis.
    fn ext_tag(&self, ops: &mut Vec<Op>, value: String, y: f64, x: f64, color: Rgba) {
        ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x, y: y - EXT_TAG / 2.0, w: AXIS_WIDTH, h: EXT_TAG })], color });
        let ink = if color.is_light() { Rgba::BLACK } else { Rgba::WHITE };
        for (text, dy, size, weight) in [("Extended".to_string(), -8.0, 9.0, Weight::Regular), (value, 5.5, 11.0, Weight::Semibold)] {
            let size = fit_size(&text, size, weight);
            ops.push(Op::Text { text, x: x + 6.0, y: y + dy, anchor: Anchor::Leading, size, weight, face: Face::Digits, color: ink });
        }
    }

    fn stroke_line(&self, ops: &mut Vec<Op>, line: &[f64], f: &Frame, color: Rgba, width: f64, base: Option<f64>, dashed: bool) {
        let mut p = Path::new();
        let mut started = false;
        let lo = f.start.saturating_sub(1);
        for i in lo..(f.end + 1).min(line.len()) {
            if line[i].is_nan() {
                continue;
            }
            let (x, y) = (f.x(i as f64), f.y(line[i], base));
            if started {
                p.ln(x, y)
            } else {
                p.mv(x, y);
                started = true;
            }
        }
        if !p.is_empty() {
            ops.push(Op::Stroke { path: p.0, color, width, dash: if dashed { vec![5.0, 3.0] } else { vec![] } });
        }
    }

    fn volume(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect) {
        let max_vol = self.bars[f.start..f.end].iter().fold(0.0, |a, b| max2(a, b.volume));
        if !(max_vol > 0.0) {
            return;
        }
        let body_w = max2(f.per_bar * 0.7, 1.0);
        let vh = plot.h * 0.18;
        let (mut up, mut dn) = (Path::new(), Path::new());
        for i in f.start..f.end {
            let b = self.bars[i];
            let h = b.volume / max_vol * vh;
            let r = Rect { x: f.x(i as f64) - body_w / 2.0, y: plot.max_y() - h, w: body_w, h };
            if b.close >= b.open { up.rect(r) } else { dn.rect(r) }
        }
        let t = &self.theme;
        // Selected: stronger, each bar outlined.
        let sel = self.is_selected(Some("volume"));
        let op = if sel { min2(t.vol_opacity + 0.3, 1.0) } else { t.vol_opacity };
        let (up, dn) = (up.0, dn.0);
        ops.push(Op::Fill { path: up.clone(), color: Rgba::hex(&t.vol_up).opacity(op) });
        ops.push(Op::Fill { path: dn.clone(), color: Rgba::hex(&t.vol_down).opacity(op) });
        if sel {
            let c = Rgba::hex(&t.text).opacity(0.55);
            ops.push(Op::Stroke { path: up, color: c, width: 0.8, dash: vec![] });
            ops.push(Op::Stroke { path: dn, color: c, width: 0.8, dash: vec![] });
        }
    }

    fn price(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect) {
        let st = self.theme.apply(&self.style);
        let kind = if self.close_only && !st.kind.uses_line() { ChartType::Line } else { st.kind };
        let bars = &self.bars;
        let w = max2(f.per_bar * st.thickness, 1.0);
        let (up, dn, line_c) = (self.tc(&st.up_color), self.tc(&st.down_color), self.tc(&st.line_color));
        let lw = st.line_width;
        let paper = Rgba::hex(&self.theme.background);
        let lo_i = f.start.saturating_sub(1);
        let hi_i = (f.end + 1).min(bars.len());
        let line_path = |v: &dyn Fn(usize) -> f64, step: bool| -> Vec<Seg> {
            let mut p = Path::new();
            let mut last: Option<(f64, f64)> = None;
            for i in lo_i..hi_i {
                let pt = (f.x(i as f64), f.y(v(i), None));
                match last {
                    Some(l) => {
                        if step {
                            p.ln(pt.0, l.1);
                        }
                        p.ln(pt.0, pt.1);
                    }
                    None => p.mv(pt.0, pt.1),
                }
                last = Some(pt);
            }
            p.0
        };
        let closed = |mut p: Vec<Seg>, y: f64| -> Vec<Seg> {
            let lo = lo_i;
            let hi = f.end.min(bars.len() - 1);
            if hi >= lo {
                p.push(Seg::Line(f.x(hi as f64), y));
                p.push(Seg::Line(f.x(lo as f64), y));
                p.push(Seg::Close);
            }
            p
        };
        match kind {
            ChartType::Candles | ChartType::Hollow | ChartType::HeikinAshi | ChartType::VolumeCandles => {
                let src = if kind == ChartType::HeikinAshi { heikin_ashi(bars) } else { bars.clone() };
                let max_v = if kind == ChartType::VolumeCandles {
                    max2(bars[f.start..f.end].iter().fold(0.0, |a, b| max2(a, b.volume)), 1.0)
                } else {
                    1.0
                };
                // Grouped by color, in first-use order, so each part is one fill or stroke per color.
                let mut bodies: Vec<(String, Path)> = vec![];
                let mut hollow: Vec<(String, Path)> = vec![];
                let mut borders: Vec<(String, Path)> = vec![];
                let mut wicks: Vec<(String, Path)> = vec![];
                fn group<'a>(v: &'a mut Vec<(String, Path)>, c: &str) -> &'a mut Path {
                    if let Some(k) = v.iter().position(|x| x.0 == c) {
                        return &mut v[k].1;
                    }
                    v.push((c.to_string(), Path::new()));
                    &mut v.last_mut().unwrap().1
                }
                for i in f.start..f.end {
                    let b = src[i];
                    let x = f.x(i as f64);
                    let is_up = b.close >= b.open;
                    let mut bw = w;
                    if kind == ChartType::VolumeCandles {
                        bw = max2(1.0, f.per_bar * 0.95 * (0.15 + 0.85 * bars[i].volume / max_v));
                    }
                    let (y1, y2) = (f.y(b.open, None), f.y(b.close, None));
                    let body = Rect { x: x - bw / 2.0, y: min2(y1, y2), w: bw, h: max2((y1 - y2).abs(), 1.0) };
                    if kind == ChartType::Hollow {
                        let c = if i > 0 && b.close < src[i - 1].close { &st.down_color } else { &st.up_color };
                        if st.show_wick {
                            let p = group(&mut wicks, c);
                            p.mv(x, f.y(b.high, None));
                            p.ln(x, f.y(b.low, None));
                        }
                        if is_up { group(&mut hollow, c).rect(body) } else { group(&mut bodies, c).rect(body) }
                        continue;
                    }
                    if st.show_wick {
                        let p = group(&mut wicks, if is_up { &st.up_wick } else { &st.down_wick });
                        p.mv(x, f.y(b.high, None));
                        p.ln(x, f.y(b.low, None));
                    }
                    let body_c = if is_up { &st.up_body } else { &st.down_body };
                    if st.show_body {
                        group(&mut bodies, body_c).rect(body);
                    }
                    // A body too narrow to show its fill inside the 1-point border (thin candles, or zoomed far out)
                    // goes without the border when its own color stands out from the paper: the style's body colors
                    // show instead of the border's (thin candles were all black). A body the paper's color keeps it.
                    let border_hides_fill = bw < 3.0 && st.show_body && self.tc(body_c) != paper;
                    if st.show_border && !border_hides_fill {
                        group(&mut borders, if is_up { &st.up_border } else { &st.down_border }).rect(body);
                    }
                }
                for (c, p) in wicks {
                    ops.push(Op::Stroke { path: p.0, color: self.tc(&c), width: 1.0, dash: vec![] });
                }
                for (c, p) in bodies {
                    ops.push(Op::Fill { path: p.0, color: self.tc(&c) });
                }
                for (c, p) in hollow {
                    ops.push(Op::Fill { path: p.0.clone(), color: paper });
                    ops.push(Op::Stroke { path: p.0, color: self.tc(&c), width: 1.0, dash: vec![] });
                }
                for (c, p) in borders {
                    ops.push(Op::Stroke { path: p.0, color: self.tc(&c), width: 1.0, dash: vec![] });
                }
            }
            ChartType::Bars | ChartType::HighLow => {
                let (mut up_p, mut dn_p) = (Path::new(), Path::new());
                let tick = max2(min2(w / 2.0, 6.0), 1.0);
                for i in f.start..f.end {
                    let b = bars[i];
                    let x = f.x(i as f64);
                    let p = if b.close >= b.open { &mut up_p } else { &mut dn_p };
                    p.mv(x, f.y(b.high, None));
                    p.ln(x, f.y(b.low, None));
                    if kind == ChartType::Bars {
                        p.mv(x - tick, f.y(b.open, None));
                        p.ln(x, f.y(b.open, None));
                        p.mv(x, f.y(b.close, None));
                        p.ln(x + tick, f.y(b.close, None));
                    }
                }
                let bw = if kind == ChartType::HighLow { max2(min2(w, 4.0), 1.5) } else if f.per_bar > 6.0 { 1.5 } else { 1.0 };
                ops.push(Op::Stroke { path: up_p.0, color: if st.mono_bars { line_c } else { up }, width: bw, dash: vec![] });
                ops.push(Op::Stroke { path: dn_p.0, color: if st.mono_bars { line_c } else { dn }, width: bw, dash: vec![] });
            }
            ChartType::Columns => {
                let (mut up_p, mut dn_p) = (Path::new(), Path::new());
                for i in f.start..f.end {
                    let b = bars[i];
                    let y = f.y(b.close, None);
                    let r = Rect { x: f.x(i as f64) - w / 2.0, y, w, h: max2(plot.max_y() - y, 1.0) };
                    if i == 0 || b.close >= bars[i - 1].close { up_p.rect(r) } else { dn_p.rect(r) }
                }
                ops.push(Op::Fill { path: up_p.0, color: up.opacity(0.7) });
                ops.push(Op::Fill { path: dn_p.0, color: dn.opacity(0.7) });
            }
            ChartType::Line | ChartType::LineMarkers | ChartType::Step => {
                ops.push(Op::Stroke { path: line_path(&|i| bars[i].close, kind == ChartType::Step), color: line_c, width: lw, dash: vec![] });
                if kind == ChartType::LineMarkers {
                    let r = max2(1.5, min2(3.0, f.per_bar * 0.25));
                    let mut p = vec![];
                    for i in f.start..f.end {
                        p.push(Seg::Ellipse(Rect { x: f.x(i as f64) - r, y: f.y(bars[i].close, None) - r, w: 2.0 * r, h: 2.0 * r }));
                    }
                    ops.push(Op::Fill { path: p, color: line_c });
                }
            }
            ChartType::Area => {
                let p = line_path(&|i| bars[i].close, false);
                ops.push(Op::Gradient {
                    path: closed(p.clone(), plot.max_y()),
                    top: line_c.opacity(st.area_opacity * 2.0),
                    bottom: line_c.opacity(st.area_opacity * 0.2),
                    y0: plot.y,
                    y1: plot.max_y(),
                });
                ops.push(Op::Stroke { path: p, color: line_c, width: lw, dash: vec![] });
            }
            ChartType::HlcArea => {
                let hi = line_path(&|i| bars[i].high, false);
                let lo = line_path(&|i| bars[i].low, false);
                let cl = line_path(&|i| bars[i].close, false);
                ops.push(Op::Fill { path: closed(hi.clone(), plot.max_y()), color: up.opacity(st.area_opacity) });
                ops.push(Op::Fill { path: closed(lo.clone(), plot.max_y()), color: paper });
                ops.push(Op::Fill { path: closed(lo.clone(), plot.max_y()), color: dn.opacity(st.area_opacity * 0.5) });
                ops.push(Op::Stroke { path: hi, color: up, width: 1.0, dash: vec![] });
                ops.push(Op::Stroke { path: lo, color: dn, width: 1.0, dash: vec![] });
                ops.push(Op::Stroke { path: cl, color: line_c, width: lw, dash: vec![] });
            }
            ChartType::Baseline => {
                let base_y = plot.y + plot.h * (1.0 - st.baseline_level);
                let p = line_path(&|i| bars[i].close, false);
                let guide = Rgba::hex(&self.theme.guide);
                let above = if st.mono_bars { (guide, st.area_opacity) } else { (up, st.area_opacity) };
                let below = if st.mono_bars { (guide, st.area_opacity * 0.4) } else { (dn, st.area_opacity) };
                for (fill, rect) in [
                    (above, Rect { x: plot.x, y: plot.y, w: plot.w, h: base_y - plot.y }),
                    (below, Rect { x: plot.x, y: base_y, w: plot.w, h: plot.max_y() - base_y }),
                ] {
                    ops.push(Op::Clip(rect));
                    ops.push(Op::Fill { path: closed(p.clone(), base_y), color: fill.0.opacity(fill.1) });
                    if !st.mono_bars {
                        ops.push(Op::Stroke { path: p.clone(), color: fill.0, width: lw, dash: vec![] });
                    }
                    ops.push(Op::Unclip);
                }
                if st.mono_bars {
                    ops.push(Op::Stroke { path: p, color: line_c, width: lw, dash: vec![] });
                }
                ops.push(Op::Stroke { path: line_path_xy(plot.x, plot.max_x(), base_y), color: guide, width: 1.0, dash: vec![3.0, 3.0] });
            }
        }
    }

    /// Lines, histograms, dots and band fills of one indicator, with `y` mapping values to points.
    /// Whether the series with this key is the selected one.
    pub(crate) fn is_selected(&self, key: Option<&str>) -> bool {
        key.is_some() && self.selected_series.as_deref() == key
    }

    /// An indicator's lines, histograms, dots and band fills; `emphasis` > 0 when it is selected (thicker lines, bigger
    /// dots, outlined bars).
    fn study(&self, ops: &mut Vec<Op>, out: &StudyOutput, f: &Frame, y: &dyn Fn(f64) -> f64, zero_y: Option<f64>, emphasis: f64) {
        let lo = f.start.saturating_sub(1);
        for (a, b, hex) in &out.fills {
            if *a >= out.lines.len() || *b >= out.lines.len() || out.lines[*a].hidden || out.lines[*b].hidden {
                continue;
            }
            let (la, lb) = (&out.lines[*a].values, &out.lines[*b].values);
            let end = (f.end + 1).min(la.len()).min(lb.len());
            let mut i = lo;
            while i < end {
                if la[i].is_nan() || lb[i].is_nan() {
                    i += 1;
                    continue;
                }
                let (mut top, mut bottom) = (vec![], vec![]);
                while i < end && !la[i].is_nan() && !lb[i].is_nan() {
                    top.push((f.x(i as f64), y(la[i])));
                    bottom.push((f.x(i as f64), y(lb[i])));
                    i += 1;
                }
                let mut p = vec![];
                for (k, pt) in top.iter().chain(bottom.iter().rev()).enumerate() {
                    p.push(if k == 0 { Seg::Move(pt.0, pt.1) } else { Seg::Line(pt.0, pt.1) });
                }
                p.push(Seg::Close);
                ops.push(Op::Fill { path: p, color: self.tc(hex).opacity(0.08) });
            }
        }
        for line in out.lines.iter().filter(|l| !l.hidden) {
            let v = &line.values;
            let color = self.tc(&line.color);
            let end = (f.end + 1).min(v.len());
            match line.style {
                LineStyle::Histogram => {
                    let base = zero_y.unwrap_or_else(|| y(0.0));
                    let w = max2(1.0, f.per_bar * 0.6);
                    // Each bar its own fill (as ChartView: one path would antialias the edges differently); selected,
                    // each also outlined.
                    let outline = Rgba::hex(&self.theme.text).opacity(0.55);
                    for i in lo..end {
                        if v[i].is_nan() {
                            continue;
                        }
                        let yy = y(v[i]);
                        let c = line.colors.as_ref().map(|cs| self.tc(cs[i])).unwrap_or(color);
                        let r = Rect { x: f.x(i as f64) - w / 2.0, y: min2(yy, base), w, h: max2(1.0, (base - yy).abs()) };
                        ops.push(Op::Fill { path: vec![Seg::Rect(r)], color: c });
                        if emphasis > 0.0 {
                            ops.push(Op::Stroke { path: vec![Seg::Rect(r)], color: outline, width: 0.8, dash: vec![] });
                        }
                    }
                }
                LineStyle::Dots => {
                    let r = max2(1.2, min2(2.5, f.per_bar * 0.2)) + emphasis * 0.7;
                    for i in lo..end {
                        if !v[i].is_nan() {
                            ops.push(Op::Fill { path: vec![Seg::Ellipse(Rect { x: f.x(i as f64) - r, y: y(v[i]) - r, w: 2.0 * r, h: 2.0 * r })], color });
                        }
                    }
                }
                LineStyle::Line | LineStyle::Dashed | LineStyle::Stepped => {
                    let mut p = Path::new();
                    let mut started = false;
                    let mut last = (0.0, 0.0);
                    for i in lo..end {
                        if v[i].is_nan() {
                            started = false;
                            continue;
                        }
                        let pt = (f.x(i as f64), y(v[i]));
                        if started {
                            if line.style == LineStyle::Stepped {
                                p.ln(pt.0, last.1);
                            }
                            p.ln(pt.0, pt.1);
                        } else {
                            p.mv(pt.0, pt.1);
                            started = true;
                        }
                        last = pt;
                    }
                    if !p.is_empty() {
                        ops.push(Op::Stroke {
                            path: p.0,
                            color,
                            width: line.width + emphasis,
                            dash: if line.style == LineStyle::Dashed { vec![4.0, 3.0] } else { vec![] },
                        });
                    }
                }
            }
        }
    }

    fn draw_panes(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect, hs: &[f64]) {
        let t = &self.theme;
        for (k, pane) in self.panes.iter().enumerate() {
            if k >= hs.len() {
                break;
            }
            let r = crate::panes::rect(plot, hs, self.panes_above, k);
            let sep_y = if k < self.panes_above { r.max_y() } else { r.y };
            ops.push(Op::Stroke { path: line_path((0.0, sep_y), (r.max_x() + AXIS_WIDTH, sep_y)), color: Rgba::hex(&t.separator), width: 1.0, dash: vec![] });
            ops.push(Op::Stroke { path: line_path((r.max_x(), r.y), (r.max_x(), r.max_y())), color: Rgba::hex(&t.axis), width: 1.0, dash: vec![] });
            let out = &pane.out;
            let Some(first) = out.lines.first() else { continue };
            if first.values.len() != self.bars.len() {
                continue;
            }
            let (s, e) = (f.start, f.end);
            let shown = out.lines.iter().filter(|l| !l.hidden).map(|l| &l.values[s.min(l.values.len())..e.min(l.values.len())]);
            let histogram = out.lines.iter().any(|l| l.style == LineStyle::Histogram);
            let stretch = self.pane_stretch.filter(|s| s.0 == k).map(|s| s.1).unwrap_or(pane.scale);
            let Some((lo, hi)) = crate::panes::scale(shown, histogram, out.range, &out.levels, stretch) else { continue };
            let yv = |v: f64| crate::panes::y(r, lo, hi, v);
            for &lv in &out.levels {
                ops.push(Op::Stroke { path: line_path((r.x, yv(lv)), (r.max_x(), yv(lv))), color: Rgba::hex(&t.guide), width: 0.8, dash: vec![3.0, 3.0] });
            }
            if pane.level_fill.unwrap_or(out.range.is_some()) && out.levels.len() >= 2 {
                let (a, b) = (yv(*out.levels.last().unwrap()), yv(out.levels[0]));
                ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: r.x, y: a, w: r.w, h: b - a })], color: self.tc(&pane.color).opacity(0.05) });
            }
            ops.push(Op::Clip(r));
            let e = if self.is_selected(self.pane_keys.get(k).map(String::as_str)) { 1.5 } else { 0.0 };
            self.study(ops, out, f, &yv, Some(yv(0.0)), e);
            ops.push(Op::Unclip);
            for m in crate::panes::marks(r, lo, hi, &out.levels) {
                ops.push(Op::Text {
                    text: pane_label(m, pane.precision),
                    x: r.max_x() + 6.0,
                    y: yv(m),
                    anchor: Anchor::Leading,
                    size: 10.0,
                    weight: Weight::Regular,
                    face: Face::Digits,
                    color: Rgba::hex(&t.text),
                });
            }
            let last_line = out.lines.iter().find(|l| l.style != LineStyle::Histogram && !l.hidden).or_else(|| out.lines.iter().find(|l| !l.hidden));
            if let Some(ll) = last_line {
                if let Some(lv) = ll.values.iter().rev().find(|v| !v.is_nan()) {
                    let yy = crate::panes::tag_y(r, lo, hi, *lv);
                    ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: r.max_x(), y: yy - 8.0, w: AXIS_WIDTH, h: 16.0 })], color: self.tc(&ll.color) });
                    ops.push(Op::Text {
                        text: pane_label(*lv, pane.precision),
                        x: r.max_x() + 6.0,
                        y: yy,
                        anchor: Anchor::Leading,
                        size: 10.0,
                        weight: Weight::Semibold,
                        face: Face::Digits,
                        color: Rgba::WHITE,
                    });
                }
            }
        }
    }

    /// Date labels along the bottom: years, months, days or times depending on zoom.
    fn time_axis(&self, ops: &mut Vec<Op>, f: &Frame, plot: Rect, color: Rgba) {
        for l in crate::axis::time_labels(self.bars.len(), |i| self.bars[i].time, self.tz, f, plot) {
            let d = local(self.bars[l.index].time, self.tz);
            let text = match l.level {
                4 => d.year().to_string(),
                3 => MONTHS[d.month0() as usize].to_string(),
                2 => d.day().to_string(),
                _ => self.hm(&d),
            };
            ops.push(Op::Text {
                text,
                x: l.x,
                y: plot.max_y() + if self.second_zone.is_some() { 11.0 } else { TIME_AXIS_HEIGHT / 2.0 },
                anchor: Anchor::Center,
                size: 11.0,
                weight: if l.level >= 4 { Weight::Semibold } else { Weight::Regular },
                face: Face::Plain,
                color,
            });
            if let Some(z) = self.second_zone {
                // The same moment where you are, smaller and muted.
                ops.push(Op::Text {
                    text: self.hm(&local(self.bars[l.index].time, z)),
                    x: l.x,
                    y: plot.max_y() + 26.0,
                    anchor: Anchor::Center,
                    size: 9.5,
                    weight: Weight::Regular,
                    face: Face::Plain,
                    color: color.opacity(0.6),
                });
            }
        }
    }
}

fn line_path_xy(x0: f64, x1: f64, y: f64) -> Vec<Seg> {
    vec![Seg::Move(x0, y), Seg::Line(x1, y)]
}

/// A moving average's values on the bars (IndicatorStyle.swift `MovingAverage.values`).
pub fn moving_average(bars: &[Bar], kind: crate::indicators::MaKind, length: usize, source: crate::indicators::PriceSource, offset: i64) -> Vec<f64> {
    // Volumes only for the one kind that reads them; no copy when nothing shifts.
    let volume: Vec<f64> = if kind == crate::indicators::MaKind::Vwma { bars.iter().map(|b| b.volume).collect() } else { vec![] };
    let v = kind.compute(&source.values(bars), length, &volume);
    if offset == 0 {
        v
    } else {
        shifted(&v, offset)
    }
}

/// Values moved `k` bars to the right (left when negative), NaN where nothing moved in.
pub fn shifted(v: &[f64], k: i64) -> Vec<f64> {
    if k == 0 {
        return v.to_vec();
    }
    (0..v.len() as i64).map(|i| { let j = i - k; if j >= 0 && j < v.len() as i64 { v[j as usize] } else { f64::NAN } }).collect()
}

/// A compare line's first value in view (bars start..end): percent mode's base for it.
pub fn compare_base(line: &[f64], start: usize, end: usize) -> Option<f64> {
    (start..end).find(|i| *i < line.len() && !line[*i].is_nan()).map(|i| line[i])
}

/// A compare line's change in percent from its first value in view (bars start..end) to its last value: the compare
/// chip's number, and the price axis tag's in percent mode (`compare_tag`).
pub fn compare_change(line: &[f64], start: usize, end: usize) -> Option<f64> {
    let base = compare_base(line, start, end)?;
    let last = line.iter().rev().find(|v| !v.is_nan())?;
    (base != 0.0).then(|| (last / base - 1.0) * 100.0)
}

/// A compare line's last-value tag on the price axis: its y and the value it shows (the last value, or in percent mode
/// the percent from its base), when inside the plot.
pub fn compare_tag(f: &Frame, line: &[f64]) -> Option<(f64, f64)> {
    let lv = line.iter().rev().find(|v| !v.is_nan()).copied()?;
    let cb = compare_base(line, f.start, f.end);
    let y = f.y(lv, if f.opts.percent { cb } else { None });
    if !(y > f.plot.y && y < f.plot.max_y()) {
        return None;
    }
    Some((y, if f.opts.percent { f.label_from_v(f.v(lv, cb)) } else { lv }))
}

/// Compare series lined up with the main bars: the last close at or before each bar (12 h of slack on daily bars).
pub fn align_compare(bars: &[Bar], other: &[Bar], intraday: bool) -> Vec<f64> {
    let slack = if intraday { 1.0 } else { 12.0 * 3600.0 };
    let mut out = vec![f64::NAN; bars.len()];
    let mut j: i64 = -1;
    for (i, b) in bars.iter().enumerate() {
        while ((j + 1) as usize) < other.len() && other[(j + 1) as usize].time <= b.time + slack {
            j += 1;
        }
        if j >= 0 {
            out[i] = other[j as usize].close;
        }
    }
    out
}
