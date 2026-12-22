//! One chart as the apps show it (Store.swift's chart state): symbol, timeframe, the shipped moving averages, the
//! user's indicators, and the OHLC legend. Shared by the Linux, Windows and Android shells so they behave alike.

use crate::chart::{moving_average, Chart, Pane, SeriesLine};
use crate::indicators::{MaKind, PriceSource, StudyKind};
use crate::records::{MovingAverage, StudyRecord};
use crate::drawings::{ChartPoint, Drawing, DrawingTool};
use crate::watchlist::new_id;
use crate::net_volume::{NetVolumeData, NetVolumeOptions};
use std::collections::HashMap;
use serde_json::{json, Value};
use crate::symbols::display;
use crate::theme::{self, is_close_only, ChartType};
use crate::{Bar, Interval};

#[path = "session_mirror.rs"]
mod mirror;
pub use mirror::MirrorView;

/// A price range: low, high.
pub type PriceRange = (f64, f64);

/// Defaults.swift: symbol, timeframe, themes and the moving averages.
pub mod defaults {
    use super::*;
    pub const SYMBOL: &str = "SPY";
    pub const INTERVAL: Interval = Interval::W1;
    pub const LIGHT_THEME: &str = "paper";
    pub const DARK_THEME: &str = "paper-dark";
    pub const RIGHT_MARGIN: f64 = 6.0;
    pub const VISIBLE_BARS: f64 = 150.0;
    pub const EXTENDED_HOURS: bool = true;
    /// The Volume indicator is on a new chart (it can be removed like any indicator).
    pub const VOLUME: bool = true;
    /// A new chart has no moving averages: candles and volume only (the owner, 2026-12-21: "the 8 moving averages are
    /// my preference, but that's obviously very cluttered for most people"). Adding "Moving Averages" brings this set.
    pub const AVERAGES_ON: bool = false;
    /// What "Moving Averages" adds: one 50 SMA (the owner, 2026-12-21: "the default should be 1 and then people can
    /// add more"), in the palette's second slot, which every theme maps to its own orange.
    pub const MOVING_AVERAGES: [(MaKind, usize, &str); 1] = [(MaKind::Sma, 50, "#EE8E3C")];
}

/// Timeframes offered in the shells' pickers.
pub const PICKER_INTERVALS: [Interval; 12] = [
    Interval::M1,
    Interval::M5,
    Interval::M15,
    Interval::M30,
    Interval::H1,
    Interval::H4,
    Interval::D1,
    Interval::W1,
    Interval::Mo1,
    Interval::Mo3,
    Interval::Mo6,
    Interval::Mo12,
];

/// What a built-in indicator's settings card says under its name.
fn builtin_detail(key: &str) -> &'static str {
    match key {
        "ma" => "Each average is set on the Moving Averages page.",
        _ => "Volume bars at the bottom of the price chart (removed, the price uses the space).",
    }
}

/// The two indicators every chart starts with, as the indicator list shows them: their key (also their id, their
/// legend / hidden / visual-order key), short name and name. The moving-average set ("ma") is on while it has
/// averages (its parameters, saved as `movingAverages`); the volume ("volume") while `Session::volume` is (saved as
/// `"volume": false` when removed; a file without the key, written before it could be removed, has it on).
pub const BUILTIN_STUDIES: [(&str, &str, &str); 2] = [("ma", "MA", "Moving Averages"), ("volume", "Vol", "Volume")];

/// A built-in indicator's key from its key, short name or name (any case; "moving average", "averages", "mas" and
/// "vol" too), or None.
pub fn builtin_study(name: &str) -> Option<&'static str> {
    let l = name.trim().to_lowercase();
    match l.as_str() {
        "ma" | "mas" | "moving averages" | "moving average" | "averages" => Some("ma"),
        "volume" | "vol" => Some("volume"),
        _ => None,
    }
}

/// What a chart needs fetched beside its bars (chartizer-data's `extras`): finer bars for the volume profiles, and the
/// venue sums of each net dollar volume study.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtrasRequest {
    pub symbol: String,
    pub interval: Interval,
    pub extended: bool,
    pub fine: Vec<Interval>,
    pub net_volume: Vec<NetVolumeOptions>,
}

impl ExtrasRequest {
    pub fn to_json(&self) -> Value {
        json!({"symbol": self.symbol, "interval": self.interval.name(), "extended": self.extended,
               "fine": self.fine.iter().map(|i| i.name()).collect::<Vec<_>>(), "netVolume": self.net_volume.iter().map(|o| o.to_json()).collect::<Vec<_>>()})
    }

    pub fn from_json(v: &Value) -> Option<ExtrasRequest> {
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Some(ExtrasRequest {
            symbol: v["symbol"].as_str()?.to_string(),
            interval: Interval::from_name(v["interval"].as_str()?)?,
            extended: v["extended"].as_bool().unwrap_or(false),
            fine: list("fine").iter().filter_map(|i| Interval::from_name(i.as_str()?)).collect(),
            net_volume: list("netVolume").iter().map(NetVolumeOptions::from_json).collect(),
        })
    }
}

/// How long finer bars stay fresh.
fn fine_secs(iv: Interval) -> f64 {
    if iv.is_intraday() { 120.0 } else { 3600.0 }
}

/// What came back for an `ExtrasRequest` (`Session::set_extras`).
#[derive(Clone, Debug)]
pub struct Extras {
    pub symbol: String,
    pub interval: Interval,
    pub fine: Vec<(Interval, Vec<Bar>)>,
    /// The finer timeframes asked for, answered or not.
    pub asked: Vec<Interval>,
    /// By `NetVolumeOptions::data_key`.
    pub net_volume: Vec<(String, NetVolumeData)>,
}

pub struct Session {
    pub chart: Chart,
    /// Each study's output as computed in the last recompute (before styling), by study id: what a shell's legend reads
    /// (hidden studies and net volume aren't computed here).
    pub study_outputs: Vec<(String, crate::indicators::StudyOutput)>,
    /// The hidden indicators' lines as they'd be drawn, by key ("st:<id>"), for their legend rows.
    pub(crate) hidden_outputs: Vec<(String, crate::indicators::StudyOutput)>,
    /// A pinch's starting count and a drag's starting offset, while one is under way.
    pub view_gesture: (Option<f64>, Option<f64>),
    /// A price pinch's and a price drag's starting range, while one is under way.
    pub price_gesture: (Option<PriceRange>, Option<PriceRange>),
    /// A pane stretch's starting stretch and a pane resize's starting height, while one is under way.
    pub pane_gesture: (Option<f64>, Option<f64>),
    /// From the last recompute, for a shell's legend and hit tests: the hidden averages' values by id and hidden
    /// compare lines (lined up with the bars) by symbol (the shown ones are the chart's), and each event marker's bar
    /// and place in `events`.
    pub ma_values: Vec<(String, Vec<f64>)>,
    pub compare_values: Vec<(String, Vec<f64>)>,
    pub event_slots: Vec<(usize, usize)>,
    /// `event_slots` as numbers, for the C ABI.
    pub event_flat: Vec<f64>,
    pub symbol: String,
    pub interval: Interval,
    pub studies: Vec<StudyRecord>,
    /// The moving-average set's averages (the set is off when there are none).
    pub averages: Vec<MovingAverage>,
    /// The Volume indicator is on the chart (its band at the bottom of the price chart; off, the price uses it).
    pub volume: bool,
    /// Last size rendered, for hit testing and pane heights.
    pub size: (f64, f64),
    /// An indicator pane axis drag under way: the pane and the stretch it began with.
    pane_axis: Option<(usize, f64)>,
    /// A saved candle width to zoom to at the next render (its plot width known then): `setCandleWidth`.
    pub pending_width: Option<f64>,
    /// A zoom not saved yet when new bars came (another timeframe right after a pinch): goes before the saved one.
    unsaved_width: Option<f64>,
    /// Drawings by symbol (Store.drawings); the chart holds the current symbol's.
    pub drawings: std::collections::BTreeMap<String, Vec<Drawing>>,
    drawings_symbol: String,
    drag: Option<DrawingDrag>,
    /// Symbols (or formulas) drawn against the chart (Store.compareSymbols), and their bars at `compare_interval`.
    pub compare_symbols: Vec<String>,
    pub compare_bars: std::collections::HashMap<String, Vec<Bar>>,
    compare_interval: Option<Interval>,
    /// Compares whose bars failed to load at `compare_interval`, with the error (the chip says so, not "loading…").
    pub compare_errors: std::collections::HashMap<String, String>,
    /// The % scale was switched on by the first compare (and goes off with the last).
    /// Comparing switched the scale to % (it goes back when the last compare goes).
    pub percent_from_compare: bool,
    /// The chart's lock (no zoom, pan or drawing edits by gesture): the Mac's toggle.
    pub locked: bool,
    /// The second time row's zone comes from a mirroring shell (the Mac and iPhone send `secondZone`); otherwise the
    /// session works it out from prefs ("Also show my time zone"), the timeframe and this device's zone.
    pub second_zone_mirrored: bool,
    /// Earnings and dividends of `events_symbol` (Store.events), and its next earnings date.
    pub events: Vec<crate::events::ChartEvent>,
    pub events_symbol: String,
    /// The Settings window's choices (appearance, themes, time zone, right margin, extended hours, …).
    pub prefs: crate::prefs::Prefs,
    /// The system's light / dark mode, as the shell last reported it.
    pub system_dark: bool,
    /// Finer bars for the volume profiles, loaded for `extras_for` ("SYMBOL|interval").
    pub fine_bars: HashMap<Interval, Vec<Bar>>,
    pub(crate) extras_for: String,
    /// When each finer timeframe and each venue sum was last asked for (also when nothing came back).
    pub(crate) fine_at: HashMap<Interval, f64>,
    pub(crate) net_volume_at: HashMap<String, f64>,
    /// A load under way: the chart's symbol and timeframe when it began, and the ones it brings (`wanted`).
    wants: Option<(String, Interval, String, Interval)>,
    /// When its bars were last asked for (seconds since 1970).
    pub asked_at: f64,
    /// The first bar in view the visible-range VWAPs were last computed from.
    pub(crate) vwap_from: Option<usize>,
    /// Net dollar volume venue sums, by `NetVolumeOptions::data_key`.
    pub net_volume: HashMap<String, NetVolumeData>,
    /// The price range when a drag on the price axis began (it stretches around the middle).
    scale_drag: Option<(f64, f64)>,
    /// "SYMBOL|interval" of the bars shown (a stretched price scale survives reloads of the same chart).
    bars_for: String,
    /// The latest quote of a symbol (the shell's live quote: the stream's on Linux, Windows and Android, the Store's
    /// on the Mac and iPhone): what the extended-hours price line reads. Used only while it is the chart's symbol.
    pub live_quote: Option<(String, crate::symbols::LiveQuote)>,
    /// The bars (`bars_key`) and the stream's traded size when `apply_live` last ran.
    live_traded: (String, f64),
    /// A quote set by a debug hook (`demoExtended`), kept over the live one.
    pub quote_pinned: bool,
}

/// Compare line colors, in order (ChartView.swift compareColors).
pub const COMPARE_COLORS: [&str; 6] = crate::theme::palette::COMPARES;

/// A drawing being dragged: one of its points (a handle) or all of them (the body).
#[derive(Clone, Debug)]
struct DrawingDrag {
    id: String,
    handle: Option<usize>,
    start: ChartPoint,
    original: Drawing,
}

impl Default for Session {
    fn default() -> Self {
        Session::new(false)
    }
}

impl Session {
    pub fn new(dark: bool) -> Session {
        let mut chart = Chart::new(theme::named(if dark { defaults::DARK_THEME } else { defaults::LIGHT_THEME }).clone());
        chart.visible_count = defaults::VISIBLE_BARS;
        chart.right_offset = -defaults::RIGHT_MARGIN;
        Session {
            chart,
            symbol: defaults::SYMBOL.into(),
            interval: defaults::INTERVAL,
            studies: vec![],
            averages: if defaults::AVERAGES_ON { MovingAverage::defaults(|_| new_id()) } else { vec![] },
            volume: defaults::VOLUME,
            size: (1000.0, 700.0),
            pending_width: None,
            unsaved_width: None,
            pane_axis: None,
            drawings: Default::default(),
            drawings_symbol: String::new(),
            drag: None,
            compare_symbols: vec![],
            compare_bars: Default::default(),
            compare_interval: None,
            compare_errors: Default::default(),
            percent_from_compare: false,
            locked: false,
            second_zone_mirrored: false,
            events: vec![],
            events_symbol: String::new(),
            prefs: Default::default(),
            study_outputs: vec![],
            hidden_outputs: vec![],
            view_gesture: (None, None),
            price_gesture: (None, None),
            pane_gesture: (None, None),
            ma_values: vec![],
            compare_values: vec![],
            event_slots: vec![],
            event_flat: vec![],
            system_dark: dark,
            fine_bars: HashMap::new(),
            extras_for: String::new(),
            fine_at: HashMap::new(),
            net_volume_at: HashMap::new(),
            wants: None,
            asked_at: 0.0,
            vwap_from: None,
            net_volume: HashMap::new(),
            scale_drag: None,
            bars_for: String::new(),
            live_quote: None,
            live_traded: Default::default(),
            quote_pinned: false,
        }
    }

    /// The system's mode changed (or is first reported): the chart takes the theme the appearance setting picks.
    pub fn set_dark(&mut self, dark: bool) {
        self.system_dark = dark;
        self.apply_theme();
    }

    /// Whether the app shows dark (appearance setting over the system's mode).
    pub fn is_dark(&self) -> bool {
        self.prefs.is_dark(self.system_dark)
    }

    fn apply_theme(&mut self) {
        // A custom theme that was deleted (here, elsewhere or by sync) falls back to Paper's variant.
        if theme::custom_loaded() {
            if theme::lookup(&self.prefs.light_theme).is_none() {
                self.prefs.light_theme = defaults::LIGHT_THEME.into();
            }
            if theme::lookup(&self.prefs.dark_theme).is_none() {
                self.prefs.dark_theme = defaults::DARK_THEME.into();
            }
        }
        let fallback = if self.is_dark() { defaults::DARK_THEME } else { defaults::LIGHT_THEME };
        self.chart.theme = theme::lookup(self.prefs.theme_id(self.system_dark)).unwrap_or_else(|| theme::named(fallback).clone());
    }

    /// The second row of times under the axis on Linux, Windows and Android: this device's zone on an intraday chart
    /// when "Also show my time zone" is on and it differs from the chart's.
    pub fn own_second_zone(&self) -> Option<chrono_tz::Tz> {
        static MINE: std::sync::OnceLock<chrono_tz::Tz> = std::sync::OnceLock::new();
        let mine = *MINE.get_or_init(crate::timezones::local_zone);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        crate::timezones::second_zone(self.chart.tz, mine, self.prefs.show_local_time, self.interval.is_intraday(), now)
    }

    /// The chart's time zone for the current symbol.
    fn apply_time_zone(&mut self) {
        self.chart.tz = crate::timezones::zone(&self.prefs.time_zone, &self.symbol);
    }

    /// Applies a prefs object (the keys present); the shells save `prefs_json` to prefs.json.
    pub fn apply_prefs(&mut self, v: &Value) {
        let margin = self.prefs.right_margin;
        let shading = self.chart.ext_session;
        let bubbles = self.prefs.events;
        let hidden = self.prefs.hidden.clone();
        self.prefs.apply(v);
        // What's drawn follows the event bubbles and what's hidden (worked out in recompute).
        if bubbles != self.prefs.events || hidden != self.prefs.hidden {
            self.recompute();
        }
        self.apply_theme();
        self.apply_time_zone();
        // The extended-hours shading (its color, opacity or the theme's tint) is worked out in recompute.
        if shading.is_some() {
            let c = if self.prefs.ext_hours_color.is_empty() { self.chart.theme.session_tint() } else { &self.prefs.ext_hours_color };
            let now = (crate::chart::Rgba::hex(c), self.prefs.ext_hours_opacity.clamp(0.0, 100.0) / 100.0, self.prefs.overnight_opacity.clamp(0.0, 100.0) / 100.0);
            if shading != Some(now) {
                self.recompute();
            }
        }
        if self.prefs.right_margin != margin && self.chart.right_offset == -(margin as f64) {
            self.chart.right_offset = -(self.prefs.right_margin as f64);
        }
    }

    fn prefs_view(&self) -> Value {
        let mut p = self.prefs.to_json();
        p["dark"] = json!(self.is_dark());
        p["timeZoneTitle"] = json!(crate::timezones::title(&self.prefs.time_zone, &self.symbol));
        p
    }

    /// The pickers' choices: theme families, and time zones (Exchange, UTC, Local, recent ones, then all or a search).
    fn choices(&self, v: &Value) -> Value {
        use crate::timezones as tz;
        let fams: Vec<Value> = theme::all_families_json();
        let themes: Vec<Value> = theme::all_themes().iter().map(|t| json!({"id": t.id, "name": t.name, "dark": t.dark, "background": t.background, "up": t.up_body, "down": t.down_body, "line": t.line, "custom": t.id.starts_with(theme::CUSTOM_PREFIX)})).collect();
        let q = v["query"].as_str().unwrap_or("");
        let mut zones: Vec<Value> = vec![];
        if q.is_empty() {
            for s in [tz::EXCHANGE, tz::UTC, tz::LOCAL].iter().map(|s| s.to_string()).chain(self.prefs.time_zone_recents.iter().cloned()) {
                zones.push(json!({"id": s, "title": tz::title(&s, &self.symbol), "recent": ![tz::EXCHANGE, tz::UTC, tz::LOCAL].contains(&s.as_str())}));
            }
        }
        for id in tz::search(q) {
            zones.push(json!({"id": id, "title": tz::title(&id, &self.symbol)}));
        }
        json!({"families": fams, "themes": themes, "timeZones": zones, "appearances": crate::settings_ui::appearance_choices()})
    }

    pub fn set_type(&mut self, t: ChartType) {
        self.chart.style.kind = t;
    }

    pub fn chart_style_json(&self) -> Value {
        json!({
            "style": serde_json::to_value(&self.chart.style).unwrap_or(Value::Null),
            "applied": serde_json::to_value(self.chart.theme.apply(&self.chart.style)).unwrap_or(Value::Null),
            "defaults": crate::ui_state::chart_style_default(),
        })
    }

    /// Changes the fields of `fields` (the saved shape: "upBody", "thickness" …); `reset` first goes back to the
    /// default style (with `keep_type` the chart type stays).
    /// Back to the theme's colors: the candle, line, moving average and indicator colors picked by hand go (the
    /// Mac's "Reset colors to theme").
    pub fn reset_colors(&mut self) {
        let d = theme::ChartStyle::default();
        let st = &mut self.chart.style;
        (st.up_body, st.down_body, st.up_border, st.down_border, st.up_wick, st.down_wick) = (d.up_body, d.down_body, d.up_border, d.down_border, d.up_wick, d.down_wick);
        (st.line_color, st.up_color, st.down_color) = (d.line_color, d.up_color, d.down_color);
        let pal = theme::palette::MOVING_AVERAGES;
        for (i, m) in self.averages.iter_mut().enumerate() {
            m.color = pal[i % pal.len()].to_string();
        }
        for r in &mut self.studies {
            r.study.color = r.study.kind.default_color().to_string();
        }
        self.recompute();
    }

    pub fn set_chart_style(&mut self, fields: Option<&serde_json::Map<String, Value>>, reset: bool, keep_type: bool) {
        if reset {
            let k = self.chart.style.kind;
            self.chart.style = theme::ChartStyle::default();
            if keep_type {
                self.chart.style.kind = k;
            }
        }
        if let Some(o) = fields {
            let mut cur = serde_json::to_value(&self.chart.style).unwrap_or(json!({}));
            for (k, v) in o {
                cur[k] = v.clone();
            }
            self.chart.style = theme::ChartStyle::from_value(&cur);
        }
    }

    /// New bars for the current symbol and timeframe: the view goes back to the latest bar.
    /// Keeps the chart's drawings in step with the symbol shown (called before anything that reads them).
    pub fn sync_drawings(&mut self) {
        if self.drawings_symbol == self.symbol {
            return;
        }
        let old = std::mem::take(&mut self.chart.drawings);
        if !self.drawings_symbol.is_empty() {
            if old.is_empty() {
                self.drawings.remove(&self.drawings_symbol);
            } else {
                self.drawings.insert(self.drawings_symbol.clone(), old);
            }
        }
        self.chart.drawings = self.drawings.get(&self.symbol).cloned().unwrap_or_default();
        self.chart.selected = None;
        self.chart.pending.clear();
        self.drag = None;
        self.drawings_symbol = self.symbol.clone();
    }

    /// Writes the chart's drawings back into the by-symbol map.
    fn store_drawings(&mut self) {
        if self.chart.drawings.is_empty() {
            self.drawings.remove(&self.symbol);
        } else {
            self.drawings.insert(self.symbol.clone(), self.chart.drawings.clone());
        }
    }

    pub(crate) fn frame(&self) -> Option<crate::chart::Frame> {
        self.chart.frame(self.chart.plot_rect(self.size.0, self.size.1))
    }

    /// A click or tap at (x, y): places a point of the tool being drawn, else selects the drawing there (or clears
    /// the selection). `touch` widens the hit area.
    pub fn tap(&mut self, x: f64, y: f64, touch: bool) -> Value {
        self.sync_drawings();
        let Some(f) = self.frame() else { return json!({"consumed": false}) };
        if let Some(tool) = self.chart.active_tool {
            if !f.plot.contains(x, y) {
                return json!({"consumed": false});
            }
            let p = self.chart.chart_point(x, y, &f);
            self.chart.pending.push(p);
            if self.chart.pending.len() >= tool.clicks() {
                let d = Drawing::placed(tool, &self.chart.pending);
                self.chart.selected = Some(d.id.clone());
                self.chart.drawings.push(d);
                self.chart.pending.clear();
                self.chart.active_tool = None;
                self.store_drawings();
                return json!({"consumed": true, "placed": true, "selected": self.chart.selected});
            }
            return json!({"consumed": true, "pending": self.chart.pending.len()});
        }
        let hit = self.chart.hit_drawing(x, y, &f, if touch { 28.0 } else { 10.0 });
        self.chart.selected = hit.map(|i| self.chart.drawings[i].id.clone());
        json!({"consumed": hit.is_some(), "selected": self.chart.selected})
    }

    /// Starts dragging a handle of the selected drawing, or its body; false when (x, y) is on neither, so the
    /// shell pans instead.
    pub fn drag_begin(&mut self, x: f64, y: f64, touch: bool) -> bool {
        if self.locked {
            return false;
        }
        self.sync_drawings();
        let Some(f) = self.frame() else { return false };
        let Some(id) = self.chart.selected.clone() else { return false };
        let Some(d) = self.chart.drawings.iter().find(|d| d.id == id).cloned() else { return false };
        // ChartView.drag: a handle within 9 points (24 on touch), else the drawing's stroke.
        let handle = crate::drawings::handle_at(&self.chart.handles(&d, &f), (x, y), if touch { 24.0 } else { 9.0 });
        let on_body = self.chart.hit_drawing(x, y, &f, if touch { 28.0 } else { 10.0 }).map(|i| self.chart.drawings[i].id == id).unwrap_or(false);
        if handle.is_none() && !on_body {
            return false;
        }
        let start = self.chart.chart_point(x, y, &f);
        self.drag = Some(DrawingDrag { id, handle, start, original: d });
        true
    }

    pub fn drag_to(&mut self, x: f64, y: f64) {
        let (Some(dr), Some(f)) = (self.drag.clone(), self.frame()) else { return };
        let Some(i) = self.chart.drawings.iter().position(|d| d.id == dr.id) else { return };
        let mut d = dr.original.clone();
        let now = self.chart.chart_point(x, y, &f);
        let which = dr.handle.map(|h| h as i64).unwrap_or(-1);
        (d.a, d.b, d.c) = crate::drawings::drag_edit(&self.chart.bars, (d.a, d.b, d.c), which, dr.start, now);
        self.chart.drawings[i] = d;
    }

    pub fn drag_end(&mut self) {
        if self.drag.take().is_some() {
            self.store_drawings();
        }
    }

    pub fn set_bars(&mut self, bars: Vec<Bar>) {
        self.sync_drawings();
        if self.compare_interval != Some(self.interval) {
            self.compare_bars.clear();
            self.compare_errors.clear();
            self.compare_interval = Some(self.interval);
        }
        self.apply_time_zone();
        if self.events_symbol != self.symbol {
            self.events.clear();
            self.chart.next_earnings = None;
        }
        self.chart.close_only = is_close_only(&bars, crate::feeds::around_the_clock(&self.symbol));
        self.chart.bars = bars;
        self.chart.interval = self.interval;
        // Newer bars for the chart already shown (same symbol and timeframe) keep its view: the candle width, the
        // right edge's place counted from the latest bar, the hand-set price range. A new symbol or timeframe opens at
        // home.
        let key = self.bars_key();
        if self.bars_for == key {
            let n = self.chart.bars.len();
            self.chart.right_offset = crate::viewport::clamp_offset(self.chart.right_offset, self.chart.visible_count, n);
        } else {
            self.reset_view();
        }
        self.bars_for = key;
        self.live_traded = Default::default();
        self.recompute();
    }

    /// Sets the bars across the plot and the bars scrolled off the right as they are (NaN: keeps that one); the
    /// shell's own moves (a restored zoom, a synced range, a reset) come in here.
    pub fn view_set(&mut self, count: f64, offset: f64) {
        if !count.is_nan() {
            self.chart.visible_count = count;
        }
        if !offset.is_nan() {
            self.chart.right_offset = offset;
        }
    }

    /// A wheel or trackpad scroll over a plot `plot_width` wide: sideways pans, otherwise `dy` > 0 zooms in
    /// (`precise`: a trackpad's deltas).
    pub fn view_scroll(&mut self, dx: f64, dy: f64, precise: bool, plot_width: f64) {
        let (n, c) = (self.chart.bars.len(), &mut self.chart);
        if dx.abs() > dy.abs() {
            c.right_offset = crate::viewport::scroll_pan(c.right_offset, dx, plot_width, c.visible_count, n);
        } else if dy != 0.0 {
            c.visible_count = crate::viewport::scroll_zoom(c.visible_count, dy, precise, plot_width, n);
        }
    }

    /// A pinch over the plot, `magnification` since it began (the count it began with is kept until `view_end`).
    pub fn view_pinch(&mut self, magnification: f64, plot_width: f64) {
        let start = *self.view_gesture.0.get_or_insert(self.chart.visible_count);
        self.chart.visible_count = crate::viewport::pinch_zoom(start, magnification, plot_width, self.chart.bars.len());
    }

    /// A drag `tx` points sideways since it began, at `per_bar` points a bar (the offset it began with is kept until
    /// `view_end`).
    pub fn view_drag(&mut self, tx: f64, per_bar: f64) {
        let start = *self.view_gesture.1.get_or_insert(self.chart.right_offset);
        self.chart.right_offset = crate::viewport::drag_pan(start, tx, per_bar, self.chart.visible_count, self.chart.bars.len());
    }

    /// The pinch (`drag` false) or the drag is over.
    pub fn view_end(&mut self, drag: bool) {
        if drag {
            self.view_gesture.1 = None;
        } else {
            self.view_gesture.0 = None;
        }
    }

    /// The person's scroll is over: the empty bars left past the newest candle become the right margin, which every
    /// chart opens with. `{"prefs": {"chart.rightMargin": n}}` for the shell to save, or `{}` when nothing changed (the
    /// newest candle is off screen, or the margin is the same).
    pub fn keep_margin(&mut self) -> Value {
        let Some(m) = crate::viewport::margin_left(self.chart.right_offset).filter(|m| *m != self.prefs.right_margin) else { return json!({}) };
        self.prefs.right_margin = m;
        json!({"prefs": {"chart.rightMargin": m}})
    }

    /// A zoom set from outside (the saved candle width, an agent): `target` bars across, the room past the last bar
    /// shrunk with it. False when the count hardly changes (nothing moves).
    pub fn view_zoom(&mut self, target: f64, plot_width: f64) -> bool {
        let c = &mut self.chart;
        let Some((count, offset)) = crate::viewport::apply_zoom(target, c.visible_count, c.right_offset, plot_width, c.bars.len()) else { return false };
        (c.visible_count, c.right_offset) = (count, offset);
        true
    }

    /// Fixes the price range (None: auto-fitted again).
    pub fn price_set(&mut self, range: Option<(f64, f64)>) {
        self.chart.manual_range = range;
    }

    /// A pinch over the price axis, `magnification` since it began, around the middle of the range it began with
    /// (`start`, the range in view then; kept until `price_end`).
    pub fn price_pinch(&mut self, magnification: f64, start: (f64, f64)) {
        let s = *self.price_gesture.0.get_or_insert(start);
        self.chart.manual_range = Some(crate::viewport::pinch_price(s, magnification));
    }

    /// A drag `ty` points down since it began, from the range in view then (`start`, kept until `price_end`): on the
    /// price axis it stretches the range around its middle, over the plot (`plot_h` tall) it moves with the pointer.
    pub fn price_drag(&mut self, ty: f64, start: (f64, f64), axis: bool, plot_h: f64, inverted: bool) {
        let s = *self.price_gesture.1.get_or_insert(start);
        self.chart.manual_range = Some(if axis { crate::viewport::axis_stretch(s, ty) } else { crate::viewport::drag_price(s, ty, plot_h, inverted) });
    }

    /// The price pinch (`drag` false) or drag is over.
    pub fn price_end(&mut self, drag: bool) {
        if drag {
            self.price_gesture.1 = None;
        } else {
            self.price_gesture.0 = None;
        }
    }

    /// Stretches indicator pane `k` on its axis from the stretch it began with (`start`, kept until `pane_end`): a
    /// pinch by `amount` (its magnification) or a drag of `amount` points down. Between 0.05 and 20.
    pub fn pane_stretch(&mut self, k: usize, pinch: bool, amount: f64, start: f64) -> f64 {
        let s = *self.pane_gesture.0.get_or_insert(start);
        let v = if pinch { s / amount } else { s * (amount / 150.0).exp() };
        let v = v.clamp(0.05, 20.0);
        self.chart.pane_stretch = Some((k, v));
        v
    }

    /// Resizes indicator pane `k` from the height it began with (`start`, kept until `pane_end`) by `dh` points:
    /// between 40 and 600.
    pub fn pane_resize(&mut self, k: usize, dh: f64, start: f64) -> f64 {
        let s = *self.pane_gesture.1.get_or_insert(start);
        let h = (s + dh).clamp(40.0, 600.0);
        self.chart.pane_drag = Some((k, h));
        h
    }

    /// The indicator pane whose price axis is at (x, y) (beside the pane, right of the plots), by index.
    pub fn pane_axis_at(&self, x: f64, y: f64) -> Option<usize> {
        let (w, h) = self.size;
        let plot = self.chart.plot_rect(w, h);
        if x < plot.max_x() || x > w {
            return None;
        }
        let hs = self.chart.pane_heights(h - self.chart.time_axis_height());
        crate::panes::at_y(plot, &hs, self.chart.panes_above, y)
    }

    /// Saves pane `k`'s stretch with its indicator ("paneScale", as the Mac's Study.paneScale; None or about 1: fitted).
    fn set_pane_scale(&mut self, k: usize, v: Option<f64>) {
        let Some(id) = self.chart.pane_keys.get(k).and_then(|key| key.strip_prefix("st:")).map(str::to_string) else { return };
        if let Some(r) = self.studies.iter_mut().find(|r| r.id == id) {
            match v.filter(|v| (v - 1.0).abs() >= 0.02) {
                Some(v) => {
                    r.extra.insert("paneScale".into(), json!(v));
                }
                None => {
                    r.extra.remove("paneScale");
                }
            }
        }
        self.recompute();
    }

    /// The pane stretch (`resize` false) or resize is over.
    pub fn pane_end(&mut self, resize: bool) {
        if resize {
            (self.pane_gesture.1, self.chart.pane_drag) = (None, None);
        } else {
            (self.pane_gesture.0, self.chart.pane_stretch) = (None, None);
        }
    }

    pub fn reset_view(&mut self) {
        let pw = self.chart.plot_rect(self.size.0, self.size.1).w;
        if self.chart.zoomed && pw > 1.0 && self.chart.visible_count > 0.0 {
            self.unsaved_width = Some(pw / self.chart.visible_count);
        }
        self.chart.visible_count = defaults::VISIBLE_BARS;
        self.chart.right_offset = -(self.prefs.right_margin as f64);
        self.chart.manual_range = None;
    }

    pub fn toggle_study(&mut self, kind: StudyKind, on: bool) {
        if on {
            if !self.studies.iter().any(|s| s.study.kind == kind) {
                let r = self.new_study(kind);
                self.studies.push(r);
            }
        } else {
            self.studies.retain(|s| s.study.kind != kind);
        }
        self.recompute();
    }

    /// Indicators by short name ("BB,RSI,MACD"), replacing the current ones. The built-in ones (MA, Vol) stay as they
    /// are unless named: "Vol" or "MA" puts one on, "-Vol" or "-MA" takes it off (debug hooks: CHARTIZER_STUDIES).
    pub fn set_studies(&mut self, shorts: &str) {
        for t in shorts.split(',').map(str::trim) {
            let (off, name) = match t.strip_prefix('-') {
                Some(n) => (true, n),
                None => (false, t),
            };
            if let Some(k) = builtin_study(name) {
                self.set_builtin(k, !off, None);
            }
        }
        self.studies = shorts
            .split(',')
            .filter_map(|k| StudyKind::ALL.iter().find(|x| x.short().eq_ignore_ascii_case(k.trim())))
            .map(|k| self.new_study(*k))
            .collect();
        self.recompute();
    }

    /// The person's saved default for an indicator kind ("Save as my default", prefs "indicator.defaults").
    pub fn study_default(&self, kind: StudyKind) -> Option<StudyRecord> {
        let t = self.prefs.indicator_defaults.get(kind.name())?.as_str()?;
        StudyRecord::from_json(&serde_json::from_str(t).ok()?)
    }

    /// A new indicator of a kind: the saved default if there is one (Store.newStudy), else as shipped; a fresh id.
    pub fn new_study(&self, kind: StudyKind) -> StudyRecord {
        let mut r = StudyRecord::new(kind, new_id());
        if let Some(d) = self.study_default(kind) {
            r.study = d.study;
            r.extra = d.extra;
        }
        r
    }

    /// The saved defaults as prefs.json keeps them: the map, or null when there are none (the key is then removed).
    fn study_defaults_value(&self) -> Value {
        if self.prefs.indicator_defaults.is_empty() { Value::Null } else { Value::Object(self.prefs.indicator_defaults.clone()) }
    }

    /// "Save as my default": indicator `id`'s settings become the default for new indicators of its kind (without its
    /// id, pane height and side, or a VWAP's date anchor). The answer's `defaults` goes to prefs.json "indicator.defaults".
    pub fn save_study_default(&mut self, id: &str) -> Value {
        let Some(r) = self.studies.iter().find(|s| s.id == id) else { return json!({"error": "no such indicator"}) };
        let kind = r.study.kind;
        let t = crate::ui_state::indicator_template(&r.to_json(), &new_id());
        self.prefs.indicator_defaults.insert(kind.name().to_string(), json!(t));
        json!({"kind": kind.name(), "saved": true, "defaults": self.study_defaults_value()})
    }

    /// The indicator's Reset menu: "mine" puts back the saved default (else the shipped settings), "shipped" the shipped
    /// settings and forgets the saved default. The answer's `defaults` goes to prefs.json "indicator.defaults".
    pub fn reset_study(&mut self, id: &str, to: &str) -> Value {
        let Some(kind) = self.studies.iter().find(|s| s.id == id).map(|s| s.study.kind) else { return json!({"error": "no such indicator"}) };
        if to == "shipped" {
            self.prefs.indicator_defaults.remove(kind.name());
        }
        let def = self.study_default(kind);
        if let Some(r) = self.studies.iter_mut().find(|s| s.id == id) {
            r.reset();
            // Over the shipped settings; what belongs to this chart (pane height, side, stretch) stays.
            if let Some(d) = def {
                r.study = d.study;
                r.extra.extend(d.extra);
            }
        }
        self.recompute();
        json!({"kind": kind.name(), "saved": self.study_default(kind).is_some(), "defaults": self.study_defaults_value()})
    }

    /// Whether a built-in indicator ("ma", "volume") is on the chart.
    pub fn has_builtin(&self, key: &str) -> bool {
        match key {
            "ma" => !self.averages.is_empty(),
            "volume" => self.volume,
            _ => false,
        }
    }

    /// Puts a built-in indicator ("ma", "volume") on the chart or takes it off; false when it already was. The
    /// moving-average set comes back as `averages` (the person's saved set) or the shipped one. Taking one off
    /// forgets its hidden state, as removing any indicator does.
    pub fn set_builtin(&mut self, key: &str, on: bool, averages: Option<&Value>) -> bool {
        if self.has_builtin(key) == on || !BUILTIN_STUDIES.iter().any(|b| b.0 == key) {
            return false;
        }
        match (key, on) {
            ("ma", true) => {
                match averages.cloned().or_else(|| self.saved_averages()) {
                    Some(a) => self.set_averages(&a),
                    None => self.averages = vec![],
                }
                if self.averages.is_empty() {
                    self.averages = MovingAverage::defaults(|_| new_id());
                }
            }
            ("ma", false) => {
                for m in &self.averages {
                    self.prefs.set_hidden(&format!("ma:{}", m.id), false);
                }
                self.averages.clear();
                self.prefs.set_hidden("ma", false);
            }
            _ => {
                self.volume = on;
                if !on {
                    self.prefs.set_hidden("volume", false);
                }
            }
        }
        if !on && self.chart.selected_series.as_deref().is_some_and(|s| s == key || (key == "ma" && s.starts_with("ma:"))) {
            self.chart.selected_series = None;
        }
        self.recompute();
        true
    }

    /// Where each indicator pane starts in the chart, top to bottom, by its key: for its legend line.
    pub fn pane_tops(&self) -> Vec<(String, f64)> {
        let (w, h) = self.size;
        let plot = self.chart.plot_rect(w, h);
        let hs = self.chart.pane_heights(h - self.chart.time_axis_height());
        self.chart.pane_keys.iter().enumerate().take(hs.len()).map(|(k, key)| (key.clone(), crate::panes::top(plot, &hs, self.chart.panes_above, k))).collect()
    }

    /// Whether an indicator in a pane of its own can move up or down among the panes and the price chart:
    /// {"up", "down"}, or None for anything on the price chart.
    pub(crate) fn pane_moves(&self, key: &str) -> Option<Value> {
        let id = key.strip_prefix("st:")?;
        let above = |r: &crate::records::StudyRecord| r.extra.get("abovePrice").and_then(Value::as_bool) == Some(true);
        let panes: Vec<&crate::records::StudyRecord> = self.studies.iter().filter(|r| !r.study.kind.overlay()).collect();
        let order: Vec<&str> = panes.iter().filter(|r| above(r)).map(|r| r.id.as_str()).chain([""]).chain(panes.iter().filter(|r| !above(r)).map(|r| r.id.as_str())).collect();
        let k = order.iter().position(|x| *x == id)?;
        Some(json!({"up": k > 0, "down": k + 1 < order.len()}))
    }

    /// The built-in indicators for a shell's picker and indicator list: key (= id), short name, name, whether each
    /// is on and hidden, and its legend title ("8 EMAs & MAs", "Volume").
    pub fn builtins_json(&self) -> Value {
        Value::Array(
            BUILTIN_STUDIES
                .iter()
                .map(|(k, short, name)| {
                    let title = if *k == "ma" && !self.averages.is_empty() {
                        crate::indicators::ma_set_title(&self.averages.iter().map(|m| m.kind).collect::<Vec<_>>(), false)
                    } else {
                        name.to_string()
                    };
                    json!({"key": k, "id": k, "short": short, "name": name, "builtin": true, "on": self.has_builtin(k),
                           "hidden": self.prefs.is_hidden(k), "title": title, "pane": "price", "detail": builtin_detail(k)})
                })
                .collect(),
        )
    }

    /// Adds an indicator (several of a kind are allowed, as in the Mac app); returns its id.
    /// It starts from the person's saved default for its kind, if any.
    pub fn add_study(&mut self, kind: StudyKind) -> String {
        let r = self.new_study(kind);
        let id = r.id.clone();
        self.studies.push(r);
        self.recompute();
        id
    }

    /// What a line on the chart is called wherever it is named: "8 MAs" (one: its own label), an average's label,
    /// "Volume", an indicator's name, "Compare QQQ".
    pub fn series_title(&self, key: &str) -> String {
        match key.strip_prefix("ma:") {
            Some(id) => self.averages.iter().find(|a| a.id == id).map(|a| a.label()).unwrap_or_else(|| crate::words::w("movingAverage").into()),
            None if key == "ma" => match &self.averages[..] {
                [one] => one.label(),
                all => format!("{} MAs", all.len()),
            },
            None => crate::layers::title(key, &self.studies.iter().map(|r| (r.id.as_str(), r.study.kind)).collect::<Vec<_>>()),
        }
    }

    pub fn remove_study(&mut self, id: &str) {
        self.studies.retain(|s| s.id != id);
        self.prefs.hidden.retain(|k| k.strip_prefix("st:") != Some(id));
        self.recompute();
    }

    /// Settings sheet changes for one indicator (see `StudyRecord::update`); `{"reset":true}` goes back to defaults.
    pub fn update_study(&mut self, id: &str, v: &Value) {
        if let Some(r) = self.studies.iter_mut().find(|s| s.id == id) {
            if v.get("reset").and_then(Value::as_bool) == Some(true) {
                r.reset();
            } else {
                // "From a Date…": the start of the latest bar's day, in the chart's time zone.
                let t = self.chart.bars.last().map(|b| b.time).unwrap_or(0.0);
                r.update(&crate::study_ui::from_date(v.clone(), crate::study_ui::day_start(t, self.chart.tz)));
            }
        }
        self.recompute();
    }

    /// The indicators on the chart, described for settings sheets.
    pub fn studies_json(&self) -> Value {
        let intraday = self.interval.is_intraday();
        let sample: Vec<Bar>;
        let bars = if self.chart.bars.len() >= 50 {
            &self.chart.bars[..]
        } else {
            sample = demo_bars(120, 1, self.interval);
            &sample[..]
        };
        Value::Array(self.studies.iter().map(|s| s.describe(bars, intraday)).collect())
    }

    /// Moving averages, in the Swift app's shape.
    pub fn averages_json(&self) -> Value {
        Value::Array(self.averages.iter().map(MovingAverage::to_json).collect())
    }

    /// Replaces the moving averages (an editor's whole list); invalid entries are skipped, missing ids are made.
    pub fn set_averages(&mut self, v: &Value) {
        self.take_averages(v);
        self.recompute();
    }

    /// `set_averages` without the recompute, for a caller that has more to set.
    pub(crate) fn take_averages(&mut self, v: &Value) {
        if let Some(a) = v.as_array() {
            self.averages = a
                .iter()
                .filter_map(MovingAverage::from_json)
                .filter(|m| (1..=2000).contains(&m.length))
                .map(|mut m| {
                    if m.id.is_empty() {
                        m.id = new_id();
                    }
                    m
                })
                .collect();
        }
    }

    pub fn reset_averages(&mut self) {
        self.averages = MovingAverage::defaults(|_| new_id());
        self.recompute();
    }

    /// The person's saved moving-average set (prefs "indicator.movingAverages"), with fresh ids.
    pub fn saved_averages(&self) -> Option<Value> {
        let a: Value = serde_json::from_str(self.prefs.averages_default.as_deref()?).ok()?;
        let list: Vec<Value> = a.as_array()?.iter().filter_map(MovingAverage::from_json).map(|mut m| {
            m.id = new_id();
            m.to_json()
        }).collect();
        (!list.is_empty()).then_some(Value::Array(list))
    }

    /// The moving averages' editor (averages_ui.rs).
    fn averages_page(&self) -> Value {
        crate::averages_ui::page(&self.averages, |id| self.prefs.is_hidden(&format!("ma:{id}")), self.prefs.averages_default.is_some())
    }

    /// The editor's commands: averagesPage, averagesEdit {id, field, value} (field "shown" hides or shows the line),
    /// averageAdd, averageRemove {id}, saveAveragesDefault, resetAverages {to: mine|shipped}. A save or a reset to the
    /// shipped set answers `prefs` with "indicator.movingAverages" for the shell to write (null removes the key).
    fn averages_command(&mut self, c: &str, v: &Value) -> Value {
        let id = v["id"].as_str().unwrap_or_default();
        let mut prefs = Value::Null;
        match c {
            "averagesEdit" if v["field"] == "shown" => {
                self.prefs.set_hidden(&format!("ma:{id}"), v["value"] == false);
                self.recompute();
            }
            "averagesEdit" => {
                if !crate::averages_ui::edit(&mut self.averages, id, v["field"].as_str().unwrap_or(""), &v["value"]) {
                    return json!({"error": "no such average or value"});
                }
                self.recompute();
            }
            "averageAdd" => {
                crate::averages_ui::add(&mut self.averages, new_id());
                self.recompute();
            }
            "averageRemove" => {
                self.averages.retain(|m| m.id != id);
                self.prefs.set_hidden(&format!("ma:{id}"), false);
                self.recompute();
            }
            "saveAveragesDefault" => {
                let t = crate::averages_ui::saved_text(&self.averages);
                self.prefs.averages_default = Some(t.clone());
                prefs = json!({"indicator.movingAverages": t});
            }
            "resetAverages" => {
                if v["to"] == "shipped" {
                    self.prefs.averages_default = None;
                    prefs = json!({"indicator.movingAverages": null});
                }
                match self.saved_averages() {
                    Some(a) if v["to"] == "mine" => self.set_averages(&a),
                    _ => self.reset_averages(),
                }
            }
            _ => {}
        }
        let mut p = self.averages_page();
        if !prefs.is_null() {
            p["prefs"] = prefs;
        }
        p
    }

    /// One command from a shell, as JSON `{"cmd": …, …}`; returns the JSON answer (`{"error": …}` when unknown).
    /// Commands: studies, addStudy {kind, averages?}, removeStudy {id}, updateStudy {id, params?, color?, source?, reset?},
    /// studyPage {id}, studyEdit {id, row, value, field?},
    /// studyDefault {id}, saveStudyDefault {id}, resetStudy {id, to: mine|shipped},
    /// builtins, averages, setAverages {averages}, maKinds, averagesPage, averagesEdit {id, field, value}, averageAdd,
    /// averageRemove {id}, saveAveragesDefault, resetAverages {to?: mine|shipped}, settings, applySettings {settings},
    /// hoverTime, syncTime {time}. The built-in indicators go through addStudy (kind "Volume", "Moving Averages" or
    /// their short names; `averages`: the person's saved set for the averages) and removeStudy (id "volume", "ma").
    pub fn command(&mut self, v: &Value) -> Value {
        let id = v.get("id").and_then(Value::as_str).unwrap_or_default();
        let c = v.get("cmd").and_then(Value::as_str).unwrap_or_default();
        match c {
            "studies" => self.studies_json(),
            "builtins" => self.builtins_json(),
            // The indicator picker's rows for this chart (menus.rs `indicator_picker`), {query, phone}.
            "indicatorPicker" => {
                let builtins: Vec<&str> = BUILTIN_STUDIES.iter().map(|b| b.0).filter(|k| self.has_builtin(k)).chain(self.prefs.events.then_some("events")).collect();
                let args = json!({
                    "query": v["query"], "phone": v["phone"], "touch": v["touch"], "builtins": builtins, "maCount": self.averages.len(),
                    "studies": self.studies.iter().map(|s| s.study.kind.name()).collect::<Vec<_>>(),
                    "onChart": self.studies.iter().map(|s| json!({"id": s.id, "title": s.title(), "overlay": s.study.kind.overlay()})).collect::<Vec<_>>(),
                });
                json!({"items": crate::menus::indicator_picker(&args), "footer": crate::menus::indicator_picker_footer(&args)})
            }
            "addStudy" if v["kind"].as_str().and_then(builtin_study).is_some() => {
                let k = v["kind"].as_str().and_then(builtin_study).unwrap_or_default();
                let added = self.set_builtin(k, true, v.get("averages").filter(|a| a.is_array()));
                json!({"id": k, "added": added})
            }
            "removeStudy" if BUILTIN_STUDIES.iter().any(|b| b.0 == id) => {
                self.set_builtin(id, false, None);
                self.studies_json()
            }
            "addStudy" => match v.get("kind").and_then(Value::as_str).and_then(|k| {
                StudyKind::from_name(k).or_else(|| StudyKind::ALL.iter().copied().find(|x| x.short().eq_ignore_ascii_case(k)))
            }) {
                Some(k) => json!({"id": self.add_study(k)}),
                None => json!({"error": "unknown indicator"}),
            },
            "removeStudy" => {
                self.remove_study(id);
                self.studies_json()
            }
            "updateStudy" => {
                self.update_study(id, v);
                self.studies_json()
            }
            // One indicator's settings page (study_ui.rs), and a row's edit on it ({id, row, value, field?}): the
            // edit goes through updateStudy; the answer is the page again.
            "studyPage" | "studyEdit" => {
                if c == "studyEdit" {
                    if let Some(now) = self.studies.iter().find(|s| s.id == id) {
                        let e = crate::study_ui::edit(v["row"].as_str().unwrap_or(""), &v["value"], v["field"].as_str(), now);
                        self.update_study(id, &e);
                    }
                }
                let kind = self.studies.iter().find(|s| s.id == id).map(|s| s.study.kind);
                let saved = kind.is_some_and(|k| self.study_default(k).is_some());
                match self.studies_json().as_array().and_then(|a| a.iter().find(|d| d["id"] == id).cloned()) {
                    Some(d) => {
                        let venues = kind.filter(|k| *k == StudyKind::NetVolume).map(|_| self.net_volume_json(Some(id)));
                        crate::study_ui::page(&d, saved, self.interval, venues.as_ref().and_then(|x| x["detail"].as_str()))
                    }
                    None => json!({"error": "no such indicator"}),
                }
            }
            // The three actions of every indicator's settings (DefaultButtons on the Mac and iPhone): whether its kind has
            // a saved default, save this one as it, reset to it ("mine") or to the shipped settings ("shipped").
            "studyDefault" => {
                let kind = self.studies.iter().find(|s| s.id == id).map(|s| s.study.kind);
                json!({"saved": kind.is_some_and(|k| self.study_default(k).is_some())})
            }
            "saveStudyDefault" => self.save_study_default(id),
            "resetStudy" => self.reset_study(id, v["to"].as_str().unwrap_or("mine")),
            "averages" => self.averages_json(),
            "setAverages" => {
                self.set_averages(v.get("averages").unwrap_or(&Value::Null));
                self.averages_json()
            }
            "averagesPage" | "averagesEdit" | "averageAdd" | "averageRemove" | "saveAveragesDefault" | "resetAverages" => self.averages_command(c, v),
            // Grid crosshair sync: the time under this chart's crosshair (at its last rendered size), and another
            // chart's time to show as a vertical line here (null clears it).
            "hoverTime" => json!({"time": self.chart.hover_time(self.size.0, self.size.1)}),
            // Where the floating source label's bottom sits above the chart's bottom edge at the last drawn size: on
            // the price chart, above indicator panes and the time axis (Chart::source_label_bottom).
            "sourceLabelBottom" => json!({"bottom": self.chart.source_label_bottom(self.size.0, self.size.1)}),
            // The price chart's rectangle at the last drawn size (below any indicator pane moved above it): where the
            // shells put the legend.
            "plotRect" => {
                let r = self.chart.plot_rect(self.size.0, self.size.1);
                json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
            }
            // Time-range sync: the range in view, and showing another chart's range (viewport.rs).
            "viewTimes" => {
                let times: Vec<f64> = self.chart.bars.iter().map(|b| b.time).collect();
                match crate::viewport::view_times(&times, self.chart.visible_count, self.chart.right_offset) {
                    Some((s, e)) => json!({"start": s, "end": e}),
                    None => json!({}),
                }
            }
            "showTimes" => {
                let times: Vec<f64> = self.chart.bars.iter().map(|b| b.time).collect();
                let pw = self.chart.plot_rect(self.size.0, self.size.1).w;
                let (s, e) = (v["start"].as_f64().unwrap_or(f64::NAN), v["end"].as_f64().unwrap_or(f64::NAN));
                let moved = match crate::viewport::view_for_times(&times, s, e, self.chart.visible_count, self.chart.right_offset, pw) {
                    Some((c, o)) if !s.is_nan() && !e.is_nan() && (c, o) != (self.chart.visible_count, self.chart.right_offset) => {
                        self.view_set(c, o);
                        true
                    }
                    _ => false,
                };
                json!({"moved": moved})
            }
            "syncTime" => {
                self.chart.sync_time = v.get("time").and_then(Value::as_f64);
                json!({"x": self.chart.sync_time.and_then(|t| self.chart.time_x(t, self.size.0, self.size.1))})
            }
            "maKinds" => json!(MaKind::ALL.iter().map(|k| k.name()).collect::<Vec<_>>()),
            "tools" => json!(DrawingTool::ALL
                .iter()
                .enumerate()
                .map(|(i, t)| json!({"name": t.name(), "title": t.title(), "clicks": t.clicks(), "favorite": i < DrawingTool::FAVORITES, "icon": crate::drawings::icon_path(&t.icon())}))
                .collect::<Vec<_>>()),
            "icons" => json!({"magnet": crate::drawings::icon_path(&crate::drawings::magnet_icon())}),
            "drawState" => {
                self.sync_drawings();
                json!({
                    "tool": self.chart.active_tool.map(|t| t.name()),
                    "pending": self.chart.pending.len(),
                    "magnet": self.chart.magnet,
                    "locked": self.locked,
                    "selected": self.chart.selected,
                    "count": self.chart.drawings.len(),
                    "color": self.chart.selected.as_ref().and_then(|s| self.chart.drawings.iter().find(|d| &d.id == s)).map(|d| d.color.clone()),
                })
            }
            // Lock chart in place: no moving, zooming or drawing by hand until unlocked (the gestures' entry points
            // check it: `drag_begin`, `scale_drag_begin`, the pane axis, `setTool`, the shells' pan and zoom).
            "lock" => {
                if let Some(on) = v.get("on").and_then(Value::as_bool) {
                    self.locked = on;
                    if on {
                        self.chart.active_tool = None;
                        self.chart.pending.clear();
                    }
                }
                json!({"locked": self.locked})
            }
            "setTool" => {
                self.sync_drawings();
                self.chart.active_tool = v.get("tool").and_then(Value::as_str).and_then(DrawingTool::from_name).filter(|_| !self.locked);
                self.chart.pending.clear();
                self.chart.selected = None;
                json!({"tool": self.chart.active_tool.map(|t| t.name())})
            }
            "magnet" => {
                if let Some(on) = v.get("on").and_then(Value::as_bool) {
                    self.chart.magnet = on;
                }
                json!({"magnet": self.chart.magnet})
            }
            "tap" => {
                let (x, y) = (v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0));
                self.tap(x, y, v["touch"].as_bool().unwrap_or(false))
            }
            "dragBegin" => json!({"dragging": self.drag_begin(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0), v["touch"].as_bool().unwrap_or(false))}),
            "dragTo" => {
                self.drag_to(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
                json!({})
            }
            "dragEnd" => {
                self.drag_end();
                json!({})
            }
            "deleteSelected" => {
                self.sync_drawings();
                if let Some(sel) = self.chart.selected.take() {
                    self.chart.drawings.retain(|d| d.id != sel);
                    self.store_drawings();
                }
                json!({"count": self.chart.drawings.len()})
            }
            "clearDrawings" => {
                self.sync_drawings();
                self.chart.drawings.clear();
                self.chart.selected = None;
                self.store_drawings();
                json!({"count": 0})
            }
            "setDrawingColor" => {
                self.sync_drawings();
                if let (Some(sel), Some(c)) = (self.chart.selected.clone(), v.get("color").and_then(Value::as_str)) {
                    if let Some(d) = self.chart.drawings.iter_mut().find(|d| d.id == sel) {
                        d.color = c.to_string();
                    }
                    self.store_drawings();
                }
                json!({})
            }
            // Debug hook for screenshots: one of each favorite tool, placed by position on the current chart, the
            // trend line selected.
            "demoDrawings" => {
                let (w, h) = self.size;
                let at = |fx: f64, fy: f64| (fx * (w - 70.0), fy * (h - 30.0));
                let plan: [(DrawingTool, &[(f64, f64)]); 7] = [
                    (DrawingTool::TrendLine, &[(0.08, 0.70), (0.33, 0.45)]),
                    (DrawingTool::ParallelChannel, &[(0.38, 0.58), (0.62, 0.42), (0.62, 0.52)]),
                    (DrawingTool::PriceRange, &[(0.66, 0.60), (0.80, 0.40)]),
                    (DrawingTool::LongPosition, &[(0.83, 0.50), (0.90, 0.40)]),
                    (DrawingTool::FibRetracement, &[(0.12, 0.20), (0.30, 0.34)]),
                    (DrawingTool::HorizontalRay, &[(0.50, 0.26)]),
                    (DrawingTool::Rectangle, &[(0.43, 0.70), (0.54, 0.80)]),
                ];
                for (tool, pts) in plan {
                    self.chart.active_tool = Some(tool);
                    self.chart.pending.clear();
                    for (fx, fy) in pts {
                        let (x, y) = at(*fx, *fy);
                        self.tap(x, y, false);
                    }
                }
                let (x, y) = at(0.205, 0.575);
                self.tap(x, y, false);
                json!({"count": self.chart.drawings.len()})
            }
            "prefs" => self.prefs_view(),
            "applyPrefs" => {
                self.apply_prefs(&v["prefs"]);
                if let Some(z) = v["prefs"]["chart.timeZone"].as_str() {
                    self.prefs.time_zone_recents = crate::timezones::note_recent(&self.prefs.time_zone_recents, z);
                }
                self.prefs_view()
            }
            // Everything in the Settings window back to the shipped defaults.
            "resetPrefs" => {
                self.prefs = crate::prefs::Prefs::default();
                self.apply_theme();
                self.apply_time_zone();
                self.reset_view();
                // The scale switches go back too (Store.resetToDefaults: log, %, invert off; auto on).
                self.chart.options = crate::chart::ChartOptions { auto_scale: true, ..Default::default() };
                self.percent_from_compare = false;
                // `file`: the prefs.json keys the shell keeps itself, to remove as well.
                let mut p = self.prefs_view();
                p["file"] = crate::prefs::RESET_FILE_KEYS.iter().map(|k| (k.to_string(), Value::Null)).collect::<serde_json::Map<_, _>>().into();
                p
            }
            "choices" => self.choices(v),
            // The chart symbol's live quote (`{"symbol"?,"quote": {price, time, ext, extTime, session} | null}`) and
            // the extended-hours price it gives (null when none).
            "liveQuote" => {
                let sym = v["symbol"].as_str().map(str::to_string).unwrap_or_else(|| self.symbol.clone());
                self.set_live_quote(&sym, crate::symbols::LiveQuote::from_json(&v["quote"]));
                self.extended_json()
            }
            "extendedPrice" => self.extended_json(),
            // Debug hook (CI screenshots, CHARTIZER_EXT_LINE): an after-hours quote on the chart's symbol, 0.6 % over
            // the last close (`pct` to change it), kept over the live quotes.
            "demoExtended" => {
                if let Some(last) = self.chart.bars.last() {
                    let pct = v["pct"].as_f64().unwrap_or(0.6);
                    let ext = ((last.close * (1.0 + pct / 100.0)) * 100.0).round() / 100.0;
                    let q = crate::symbols::LiveQuote { price: last.close, time: Some(last.time), ext: Some(ext), ext_time: Some(last.time + 3600.0), session: Some("post".into()) };
                    self.quote_pinned = false;
                    let sym = self.symbol.clone();
                    self.set_live_quote(&sym, Some(q));
                    self.quote_pinned = true;
                }
                self.extended_json()
            }
            "events" => self.events_json(),
            "setEvents" => {
                let evs = v["events"].as_array().map(|a| a.iter().filter_map(crate::events::ChartEvent::from_json).collect()).unwrap_or_default();
                let sym = v["symbol"].as_str().map(str::to_string).unwrap_or_else(|| self.symbol.clone());
                self.set_events(&sym, evs, v["nextEarnings"].as_f64());
                self.events_json()
            }
            // Every bubble on screen, left to right.
            "eventSpots" => {
                let (w, h) = self.size;
                let plot = self.chart.plot_rect(w, h);
                let spots = self.chart.frame(plot).map(|f| self.chart.marker_spots(&f, plot)).unwrap_or_default();
                Value::Array(spots.iter().map(|s| s.to_json()).collect())
            }
            // The bubble at a point (for its card), or null.
            "eventAt" => {
                let (w, h) = self.size;
                self.chart
                    .marker_at(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0), w, h, v["touch"].as_bool().unwrap_or(false))
                    .map(|s| s.to_json())
                    .unwrap_or(Value::Null)
            }
            // Quarterly earnings (beats and misses) and dividends on the loaded bars, for offline screenshots.
            "demoEvents" => {
                let b = &self.chart.bars;
                let mut evs = vec![];
                if let (Some(first), Some(last)) = (b.first(), b.last()) {
                    let q = 91.0 * 86_400.0;
                    let mut t = first.time + 20.0 * 86_400.0;
                    let mut k = 0;
                    while t <= last.time {
                        evs.push(crate::events::ChartEvent { time: t, kind: crate::events::EventKind::Earnings, value: Some(1.0 + k as f64 * 0.05), estimate: Some(if k % 3 == 2 { 1.2 + k as f64 * 0.05 } else { 0.95 + k as f64 * 0.05 }) });
                        evs.push(crate::events::ChartEvent { time: t + 35.0 * 86_400.0, kind: crate::events::EventKind::Dividend, value: Some(0.24), estimate: None });
                        t += q;
                        k += 1;
                    }
                    let next = last.time + 20.0 * 86_400.0;
                    let sym = self.symbol.clone();
                    self.set_events(&sym, evs, Some(next));
                }
                self.events_json()
            }
            "compares" => self.compares_json(),
            "addCompare" => {
                let ok = self.add_compare(v["symbol"].as_str().unwrap_or(""));
                let mut r = self.compares_json();
                r["added"] = json!(ok);
                r
            }
            "removeCompare" => {
                self.remove_compare(v["symbol"].as_str().unwrap_or(""));
                self.compares_json()
            }
            "clearCompares" => {
                for s in self.compare_symbols.clone() {
                    self.remove_compare(&s);
                }
                self.compares_json()
            }
            "drawings" => {
                self.sync_drawings();
                Value::Array(self.chart.drawings.iter().map(Drawing::to_json).collect())
            }
            "settings" => self.settings_json(),
            "layout" => self.capture_layout(v["name"].as_str().unwrap_or(""), v["includeSymbol"].as_bool().unwrap_or(false)),
            "applyLayout" => {
                self.apply_layout(&v["layout"]);
                json!({"symbol": self.symbol, "interval": self.interval.name()})
            }
            "applySettings" => {
                self.apply_settings(v.get("settings").unwrap_or(&Value::Null));
                self.settings_json()
            }
            // Scale switches and the price axis stretch.
            "scale" => self.scale_json(),
            "setScale" => self.set_scale_options(v),
            "scaleDragBegin" => json!({"axis": self.scale_drag_begin(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0))}),
            "scaleDragTo" => {
                self.scale_drag_to(v["dy"].as_f64().unwrap_or(0.0));
                self.scale_json()
            }
            "scaleDragEnd" => {
                self.scale_drag_end();
                self.scale_json()
            }
            // An indicator pane's price axis (ChartView's pane stretch): a drag from (x, y) on it stretches the pane
            // (up) or squeezes it (down), saved with the indicator when it ends; a double tap fits it again.
            // "paneAxisBegin" {x, y} → {"pane": k | null}; "paneAxisTo" {dy} (points down since it began) →
            // {"stretch"}; "paneAxisEnd" → {"stretch" | null}; "paneAxisReset" {x, y} → {"pane": k | null}.
            "paneAxisBegin" => {
                let k = if self.locked { None } else { self.pane_axis_at(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0)) };
                self.pane_axis = k.map(|k| (k, self.chart.panes.get(k).map(|p| p.scale).unwrap_or(1.0)));
                self.pane_gesture.0 = None;
                json!({"pane": k})
            }
            "paneAxisTo" => match self.pane_axis {
                Some((k, start)) => json!({"stretch": self.pane_stretch(k, false, v["dy"].as_f64().unwrap_or(0.0), start)}),
                None => json!({"stretch": null}),
            },
            "paneAxisEnd" => {
                let st = self.chart.pane_stretch;
                self.pane_end(false);
                if let (Some((k, _)), Some((_, v))) = (self.pane_axis.take(), st) {
                    self.set_pane_scale(k, Some(v));
                    json!({"stretch": v})
                } else {
                    json!({"stretch": null})
                }
            }
            "paneAxisReset" => {
                let k = if self.locked { None } else { self.pane_axis_at(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0)) };
                if let Some(k) = k {
                    self.set_pane_scale(k, None);
                }
                json!({"pane": k})
            }
            "resetScale" => {
                self.set_auto_scale(true);
                self.scale_json()
            }
            // Timeframes: picker groups, stars (prefs.json "tf.favorites": save prefs after a change).
            "timeframes" => self.timeframes_json(),
            // The legend's indicator rows at the crosshair (legend_rows.rs).
            "legendRows" => self.legend_command(v),
            // The rows as text lines for a chart that isn't the live one (a grid's others).
            "legendLines" => self.legend_lines(v),
            // What to fetch beside the bars ("fetchExtras", then "takeExtras"), or {} when nothing is needed.
            "extrasRequest" => self.extras_request().map(|r| r.to_json()).unwrap_or(json!({})),
            // How far in a legend line starts, clear of the drawing tools (legend::inset): {"tools": {x, y, w, h} | null,
            // "x", "base", "top", "height"} → {"left"}.
            "legendInset" => {
                let n = |v: &Value| v.as_f64().unwrap_or(0.0);
                let t = &v["tools"];
                let tools = t.is_object().then(|| crate::chart::Rect { x: n(&t["x"]), y: n(&t["y"]), w: n(&t["w"]), h: n(&t["h"]) });
                json!({"left": crate::legend::inset(tools, n(&v["x"]), n(&v["base"]), n(&v["top"]), n(&v["height"]))})
            }
            // Hides or shows something on the chart: {key, hidden} ("ma:<id>" is one average; no "hidden": the other
            // way) → {"hidden", "prefs": {"chart.hidden": [keys]}} to save.
            "setHidden" => {
                let key = v["key"].as_str().unwrap_or("").to_string();
                let hidden = v["hidden"].as_bool().unwrap_or(!self.prefs.is_hidden(&key));
                self.prefs.set_hidden(&key, hidden);
                self.recompute();
                json!({"hidden": hidden, "prefs": {"chart.hidden": self.prefs.hidden}})
            }
            "toggleFavorite" => {
                let ok = self.prefs.toggle_favorite(v["interval"].as_str().unwrap_or(""));
                let mut r = self.timeframes_json();
                r["changed"] = json!(ok);
                r
            }
            // A timeframe of the person's own ({interval: "90m"}): `added` its name, or `error`. Save prefs after.
            "addTimeframe" => {
                let res = self.prefs.add_custom_interval(v["interval"].as_str().unwrap_or(""));
                let mut r = self.timeframes_json();
                match res {
                    Ok(n) => r["added"] = json!(n),
                    Err(e) => r["error"] = json!(e),
                }
                r
            }
            "removeTimeframe" => {
                let ok = self.prefs.remove_custom_interval(v["interval"].as_str().unwrap_or(""));
                let mut r = self.timeframes_json();
                r["changed"] = json!(ok);
                r
            }
            "toggleTimeframeGroup" => {
                let ok = self.prefs.toggle_tf_group(v["title"].as_str().unwrap_or(""));
                let mut r = self.timeframes_json();
                r["changed"] = json!(ok);
                r
            }
            // Volume profiles and net dollar volume.
            "volumeProfile" => self.volume_profile_json(v["id"].as_str()),
            "netVolume" => self.net_volume_json(v["id"].as_str()),
            "needsExtras" => json!({"needs": self.extras_request().is_some()}),
            // The chart style (type, candle parts, bar thickness, area fill, baseline level …): `style` as saved,
            // `applied` with the theme's colors for fields still at their defaults (what the color pickers show).
            // The zoom as a candle width (points per bar; the Mac saves it per chart, the same on every timeframe):
            // "candleWidth" → {"width": n | null}; "setCandleWidth" {width} zooms to it at the next render, when the
            // plot's width is known (call it after new bars).
            // The price chart's series under a click and their visual order (ChartView's seriesHit, legend and chart
            // menus): "seriesAt" {x, y} → {"key": "ma:<id>" | "cmp:<symbol>" | "st:<id>" | "volume" | null};
            // "selectSeries" {key | null} draws it stronger (and unselects the drawing); "removeSeries" {key} removes
            // it ("volume" and "ma": the built-in indicators) → {"removed", "prefs"}: prefs changed (save them); "layers" → {"items":
            // front to back [{key, title, moves: {front, forward, backward, back}}], "custom"}; "moveLayer" {key, move}
            // or {reset: true} → {"ok", "prefs"}.
            "seriesAt" => json!({"key": self.chart.series_at(v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0), self.size.0, self.size.1)}),
            // An indicator pane under a tap (ChartView.tap: a click in a pane selects its indicator): {x, y} →
            // {"key": "st:<id>" | null}.
            "paneAt" => {
                let (w, h) = self.size;
                let plot = self.chart.plot_rect(w, h);
                let hs = self.chart.pane_heights(h - self.chart.time_axis_height());
                let k = crate::panes::at_point(plot, &hs, self.chart.panes_above, (v["x"].as_f64().unwrap_or(-1.0), v["y"].as_f64().unwrap_or(-1.0)));
                json!({"key": k.and_then(|k| self.chart.pane_keys.get(k).cloned())})
            }
            "selectSeries" => {
                self.chart.selected_series = v["key"].as_str().map(String::from);
                if self.chart.selected_series.is_some() {
                    self.chart.selected = None;
                }
                json!({"key": self.chart.selected_series})
            }
            "removeSeries" => {
                let k = v["key"].as_str().unwrap_or("").to_string();
                let mut prefs = false;
                let removed = if let Some(id) = k.strip_prefix("st:") {
                    let had = self.studies.iter().any(|r| r.id == id);
                    prefs = self.prefs.is_hidden(&k);
                    self.remove_study(id);
                    had
                } else if let Some(id) = k.strip_prefix("ma:") {
                    let n = self.averages.len();
                    self.averages.retain(|m| m.id != id);
                    prefs = self.prefs.is_hidden(&k);
                    self.prefs.hidden.retain(|h| *h != k);
                    self.recompute();
                    n != self.averages.len()
                } else if let Some(sym) = k.strip_prefix("cmp:") {
                    let had = self.compare_symbols.iter().any(|c| c == sym);
                    self.remove_compare(sym);
                    had
                } else if k == "volume" || k == "ma" {
                    prefs = self.prefs.is_hidden(&k) || (k == "ma" && self.prefs.hidden.iter().any(|h| h.starts_with("ma:")));
                    self.set_builtin(&k, false, None)
                } else {
                    false
                };
                if removed && self.chart.selected_series.as_deref() == Some(k.as_str()) {
                    self.chart.selected_series = None;
                }
                json!({"removed": removed, "prefs": prefs})
            }
            // The chart's menu (menus::chart) for a right-click at {x, y}, or without them at the crosshair (the
            // phones' long-press): what's under the point from this session; "editable": false for a preview cell.
            "chartMenu" => {
                let (w, h) = self.size;
                let pt = match (v["x"].as_f64(), v["y"].as_f64()) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => self.chart.hover,
                };
                let plot = self.chart.plot_rect(w, h);
                // No point at all (a phone's long-press without the crosshair): the price chart.
                let in_plot = pt.is_none_or(|(x, y)| plot.contains(x, y));
                let pane = pt.and_then(|(x, y)| self.command(&json!({"cmd": "paneAt", "x": x, "y": y}))["key"].as_str().map(String::from));
                // A click picks the series under it; at the crosshair, the one already selected.
                let hit = if v["x"].is_f64() { pt.and_then(|(x, y)| self.chart.series_at(x, y, w, h)).or(pane.clone()) } else { self.chart.selected_series.clone() };
                let drawing = self.chart.selected.is_some();
                let target = if drawing { "drawings".to_string() } else { hit.clone().map(|k| if k.starts_with("ma:") { "ma".into() } else { k }).unwrap_or_else(|| "price".into()) };
                let remove = hit.as_ref().filter(|k| k.starts_with("cmp:") || k.starts_with("st:") || k.starts_with("ma:") || *k == "volume").map(|k| {
                    let title = match k.strip_prefix("st:") {
                        Some(id) => self.studies.iter().find(|r| r.id == id).map(|r| r.study.kind.short().to_string()).unwrap_or_default(),
                        None => self.series_title(k),
                    };
                    json!({"key": k, "title": title})
                });
                let anchor = pt
                    .filter(|_| in_plot && pane.is_none())
                    .and_then(|(x, y)| self.chart.time_at(x, y, w, h))
                    .map(|t| json!({"time": t, "label": self.chart.date_label(t)}));
                let (above, below) = self.studies.iter().filter(|r| !r.study.kind.overlay()).fold((0, 0), |(a, b), r| {
                    if r.extra.get("abovePrice").and_then(Value::as_bool) == Some(true) { (a + 1, b) } else { (a, b + 1) }
                });
                let layers = if in_plot || drawing { self.command(&json!({"cmd": "layers"})) } else { Value::Null };
                json!({"items": crate::menus::chart(&json!({
                    "editable": v["editable"].as_bool() != Some(false), "drawing": drawing, "target": target, "layers": layers,
                    "remove": remove, "anchor": anchor, "panes": {"above": above, "below": below}, "compares": !self.compare_symbols.is_empty(),
                }))})
            }
            // A legend line's menu (menus::legend) for {key} ("ma:<id>" counts as "ma"); "editable": false for a
            // preview cell.
            "legendMenu" => {
                let key = v["key"].as_str().unwrap_or("");
                let key = if key.starts_with("ma:") { "ma" } else { key }.to_string();
                let study = key.strip_prefix("st:").and_then(|id| self.studies.iter().find(|r| r.id == id));
                let pane = self.pane_moves(&key);
                json!({"items": crate::menus::legend(&json!({
                    "key": key, "editable": v["editable"].as_bool() != Some(false), "hidden": self.prefs.is_hidden(&key),
                    "short": study.map(|r| r.study.kind.short()), "pane": pane, "layers": self.command(&json!({"cmd": "layers"})),
                }))})
            }
            "layers" => {
                use crate::layers as lay;
                let studies: Vec<lay::LayerStudy> = self.studies.iter().map(|r| (r.id.as_str(), r.study.kind)).collect();
                let present = lay::present(&studies, !self.averages.is_empty(), self.volume, &self.compare_symbols);
                let order = lay::resolve(&self.prefs.layers, &present, &studies);
                let items: Vec<Value> = order
                    .iter()
                    .rev()
                    .map(|k| {
                        let title = self.series_title(k);
                        let moves: serde_json::Map<String, Value> = lay::MOVES.iter().map(|m| (m.to_string(), json!(lay::moved(&self.prefs.layers, k, m, &present, &studies).is_some()))).collect();
                        json!({"key": k, "title": title, "moves": moves})
                    })
                    .collect();
                json!({"items": items, "custom": !self.prefs.layers.is_empty()})
            }
            // What a selected line is called ("8 MAs", an average's own label, "Volume", an indicator, a compared symbol).
            "seriesTitle" => {
                let k = v["key"].as_str().unwrap_or("");
                json!({"title": if k.starts_with("cmp:") { crate::symbols::display(&k[4..]) } else { self.series_title(k) }})
            }
            "moveLayer" => {
                use crate::layers as lay;
                let studies: Vec<(String, StudyKind)> = self.studies.iter().map(|r| (r.id.clone(), r.study.kind)).collect();
                let studies: Vec<lay::LayerStudy> = studies.iter().map(|(i, k)| (i.as_str(), *k)).collect();
                let present = lay::present(&studies, !self.averages.is_empty(), self.volume, &self.compare_symbols);
                let next = if v["reset"] == true {
                    Some(vec![])
                } else {
                    lay::moved(&self.prefs.layers, v["key"].as_str().unwrap_or(""), v["move"].as_str().unwrap_or(""), &present, &studies).map(|o| lay::stored(o, &present))
                };
                let ok = next.is_some();
                if let Some(o) = next {
                    self.prefs.layers = o;
                    self.chart.layers = self.resolved_layers();
                }
                json!({"ok": ok, "layers": self.prefs.layers})
            }
            // With `chart` (its place in the grid) and `zoom` (the saved zooms, ui_state.rs `zoom_noted`): what to save
            // now, null when nothing changed; and the way back.
            "keepMargin" => {
                // The Mac's session doesn't keep the setting: it gives the one it has.
                if let Some(m) = v["margin"].as_i64() {
                    self.prefs.right_margin = m;
                }
                self.keep_margin()
            }
            "candleWidth" => {
                let w = self.candle_width();
                if !v["chart"].is_null() {
                    (self.chart.zoomed, self.unsaved_width) = (false, None);
                }
                let noted = w.filter(|_| !v["chart"].is_null()).and_then(|w| crate::ui_state::zoom_noted(&v["zoom"], &v["chart"].to_string(), w));
                json!({"width": w, "zoom": noted})
            }
            "setCandleWidth" => {
                self.pending_width = match &v["chart"] {
                    Value::Null => v["width"].as_f64().filter(|w| *w > 0.0),
                    chart => self.unsaved_width.take().or_else(|| crate::ui_state::zoom_saved(&v["zoom"], &chart.to_string())),
                };
                // At once where the plot's width is known, so a command right after new bars reads this zoom; the next
                // render does it again with the size it draws at.
                if let Some(w) = self.pending_width.filter(|_| !self.chart.bars.is_empty()) {
                    self.set_candle_width(w);
                }
                json!({"ok": self.pending_width.is_some()})
            }
            "chartStyle" => self.chart_style_json(),
            // The style settings' rows (style_ui.rs); a row's change goes through "styleEdit" (a cz_call), which says
            // what to send to setChartStyle and what to save in the prefs.
            "stylePage" => {
                let s = self.chart_style_json();
                let p = json!({"chart.extHoursColor": self.prefs.ext_hours_color, "chart.extHoursOpacity": self.prefs.ext_hours_opacity,
                               "chart.overnightOpacity": self.prefs.overnight_opacity});
                crate::style_ui::page(&s["style"], &s["applied"], &p, self.chart.theme.session_tint())
            }
            "setChartStyle" => {
                self.set_chart_style(v["style"].as_object(), v["reset"].as_bool().unwrap_or(false), v["keepType"].as_bool().unwrap_or(false));
                self.chart_style_json()
            }
            other => json!({"error": format!("unknown command {other}")}),
        }
    }

    /// This chart's setup as a Swift ChartLayout (Store.captureLayout), with a fresh id; symbol and compares only
    /// when `include_symbol`.
    pub fn capture_layout(&self, name: &str, include_symbol: bool) -> Value {
        let o = self.chart.options;
        let mut l = json!({
            "id": new_id(),
            "name": name,
            "interval": self.interval.name(),
            "chartStyle": serde_json::to_value(&self.chart.style).unwrap_or(Value::Null),
            "studies": self.studies.iter().map(StudyRecord::to_json).collect::<Vec<_>>(),
            "movingAverages": self.averages_json(),
            "hidden": self.prefs.hidden,
            "logScale": o.log,
            "percentScale": o.percent,
            "inverted": o.inverted,
            "autoScale": o.auto_scale,
            "extendedHours": self.prefs.extended_hours,
        });
        // As the Mac saves it: only when the volume was removed.
        if !self.volume {
            l["volume"] = json!(false);
        }
        if !self.prefs.layers.is_empty() {
            l["layers"] = json!(self.prefs.layers);
        }
        if include_symbol {
            l["symbol"] = json!(self.symbol);
            l["compares"] = json!(self.compare_symbols);
        }
        l
    }

    /// Applies a saved ChartLayout's setup (Store.applyLayout); the shell reloads bars when the symbol or timeframe
    /// changed. The grid part and extended hours (every chart's) are `window::Window`'s.
    pub fn apply_layout(&mut self, l: &Value) {
        if let Some(i) = l["interval"].as_str().and_then(Interval::from_name) {
            self.interval = i;
        }
        if l["chartStyle"].is_object() {
            self.chart.style = crate::theme::ChartStyle::from_value(&l["chartStyle"]);
        }
        let mut settings = json!({});
        for k in ["studies", "movingAverages"] {
            if l[k].is_array() {
                settings[k] = l[k].clone();
            }
        }
        if let Some(c) = l["compares"].as_array() {
            settings["compareSymbols"] = json!(c);
        }
        if l["volume"].is_boolean() {
            settings["volume"] = l["volume"].clone();
        }
        let list = |k: &str| -> Vec<String> { l[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
        if l["hidden"].is_array() {
            self.prefs.hidden = list("hidden");
        }
        // As shipped when a whole setup leaves them out.
        if l["layers"].is_array() || l["studies"].is_array() {
            self.prefs.layers = list("layers");
        }
        self.apply_settings(&settings);
        let b = |k: &str, d: bool| l[k].as_bool().unwrap_or(d);
        let o = &mut self.chart.options;
        o.log = b("logScale", o.log);
        o.percent = b("percentScale", o.percent);
        o.inverted = b("inverted", o.inverted);
        o.auto_scale = b("autoScale", o.auto_scale);
        if let Some(s) = l["symbol"].as_str() {
            self.symbol = s.to_string();
        }
        self.recompute();
    }

    /// What the shells save: `{"studies": […], "movingAverages": […], "volume": bool, …}` in the Swift app's shapes
    /// (`sync::overlay` leaves "volume" out of the file while it is on, as the Mac does).
    pub fn settings_json(&self) -> Value {
        let mut drawings = self.drawings.clone();
        if !self.drawings_symbol.is_empty() {
            if self.chart.drawings.is_empty() {
                drawings.remove(&self.drawings_symbol);
            } else {
                drawings.insert(self.drawings_symbol.clone(), self.chart.drawings.clone());
            }
        }
        json!({
            "studies": self.studies.iter().map(StudyRecord::to_json).collect::<Vec<_>>(),
            "movingAverages": self.averages_json(),
            "volume": self.volume,
            "drawings": drawings.iter().map(|(k, v)| (k.clone(), Value::Array(v.iter().map(Drawing::to_json).collect()))).collect::<serde_json::Map<_, _>>(),
            "magnet": self.chart.magnet,
            "locked": self.locked,
            "compareSymbols": self.compare_symbols,
            // The Mac's settings.json keys for the scale switches.
            "logScale": self.chart.options.log,
            "percentScale": self.chart.options.percent,
            "inverted": self.chart.options.inverted,
            "autoScale": self.chart.options.auto_scale,
            "chartStyle": serde_json::to_value(&self.chart.style).unwrap_or(Value::Null),
        })
    }

    pub fn apply_settings(&mut self, v: &Value) {
        if v.get("chartStyle").is_some_and(Value::is_object) {
            self.chart.style = theme::ChartStyle::from_value(&v["chartStyle"]);
        }
        if let Some(a) = v.get("studies").and_then(Value::as_array) {
            self.studies = a.iter().filter_map(StudyRecord::from_json).collect();
            for s in &mut self.studies {
                if s.id.is_empty() {
                    s.id = new_id();
                }
            }
        }
        if let Some(m) = v.get("movingAverages") {
            self.set_averages(m);
        }
        // A whole chart's settings without "volume" (with "studies") was saved while it was on, or before it could
        // be removed: on.
        match v.get("volume").and_then(Value::as_bool) {
            Some(b) => self.volume = b,
            None if v.get("studies").is_some_and(Value::is_array) => self.volume = true,
            None => {}
        }
        if let Some(d) = v.get("drawings").and_then(Value::as_object) {
            self.drawings = d
                .iter()
                .map(|(k, a)| (k.clone(), a.as_array().map(|a| a.iter().filter_map(Drawing::from_json).collect()).unwrap_or_default()))
                .filter(|(_, v): &(String, Vec<Drawing>)| !v.is_empty())
                .collect();
            self.drawings_symbol.clear();
            self.chart.drawings.clear();
            self.sync_drawings();
        }
        if let Some(m) = v.get("magnet").and_then(Value::as_bool) {
            self.chart.magnet = m;
        }
        if let Some(l) = v.get("locked").and_then(Value::as_bool) {
            self.locked = l;
        }
        if let Some(a) = v.get("compareSymbols").and_then(Value::as_array) {
            let syms: Vec<String> = a.iter().filter_map(|s| s.as_str().map(str::to_uppercase)).collect();
            self.compare_bars.retain(|k, _| syms.contains(k));
            self.compare_errors.retain(|k, _| syms.contains(k));
            self.compare_symbols = syms;
        }
        let o = &mut self.chart.options;
        for (k, x) in [("logScale", &mut o.log), ("percentScale", &mut o.percent), ("inverted", &mut o.inverted), ("autoScale", &mut o.auto_scale)] {
            if let Some(b) = v.get(k).and_then(Value::as_bool) {
                *x = b;
            }
        }
        if v.get("percentScale").is_some() {
            self.percent_from_compare = false;
        }
        self.recompute();
    }

    /// Moving averages and indicators on the current bars.
    /// Adds a compare symbol or formula; false when it is empty, the chart's own symbol or already there. The first
    /// compare switches the price scale to % (as on the Mac).
    pub fn add_compare(&mut self, sym: &str) -> bool {
        let sym = sym.trim().to_uppercase();
        if sym.is_empty() || sym == self.symbol || self.compare_symbols.contains(&sym) {
            return false;
        }
        self.compare_symbols.push(sym);
        if !self.chart.options.percent {
            self.chart.options.percent = true;
            self.percent_from_compare = true;
        }
        self.recompute();
        true
    }

    pub fn remove_compare(&mut self, sym: &str) {
        self.compare_symbols.retain(|s| s != sym);
        self.compare_bars.remove(sym);
        self.compare_errors.remove(sym);
        if self.compare_symbols.is_empty() && self.percent_from_compare {
            self.chart.options.percent = false;
            self.percent_from_compare = false;
        }
        self.recompute();
    }

    /// Sets the price scale; a choice of the person's own keeps % when the last compare goes.
    pub fn set_scale(&mut self, log: bool, percent: bool) {
        // A new kind of scale fits again (ChartView: log / % changes drop the manual range and turn auto on).
        if log != self.chart.options.log || percent != self.chart.options.percent {
            self.chart.manual_range = None;
            self.chart.options.auto_scale = true;
        }
        self.chart.options.log = log;
        if percent != self.chart.options.percent {
            self.percent_from_compare = false;
        }
        self.chart.options.percent = percent;
    }

    /// Compare symbols whose bars aren't loaded for this timeframe yet.
    pub fn missing_compares(&self) -> Vec<String> {
        self.compare_symbols.iter().filter(|s| !self.compare_bars.contains_key(*s)).cloned().collect()
    }

    pub fn set_compare_bars(&mut self, sym: &str, bars: Vec<Bar>) {
        if self.compare_symbols.iter().any(|s| s == sym) {
            self.compare_bars.insert(sym.to_string(), bars);
            self.compare_errors.remove(sym);
            self.recompute();
        }
    }

    /// A compare whose bars didn't load (network, no data): its chip shows that instead of "loading…" until a later
    /// load (the next symbol or timeframe, `loadCompares`) brings them.
    pub fn set_compare_error(&mut self, sym: &str, error: &str) {
        if self.compare_symbols.iter().any(|s| s == sym) && !self.compare_bars.contains_key(sym) {
            self.compare_errors.insert(sym.to_string(), error.to_string());
        }
    }

    fn compares_json(&self) -> Value {
        let n = self.chart.bars.len();
        // The bars in view as the chart draws them (the frame the price axis's compare tags use), so the chip's change
        // and the tag's percent are one number; before the first layout, the visible count from the right.
        let view = self.frame().map(|f| (f.start, f.end)).unwrap_or((n.saturating_sub(self.chart.visible_count.ceil() as usize), n));
        json!({
            "compares": self.compare_symbols.iter().enumerate().map(|(k, s)| {
                let line = self.chart.compares.iter().find(|c| &c.name == s);
                let change = line.and_then(|l| crate::chart::compare_change(&l.values, view.0, view.1));
                let loaded = self.compare_bars.contains_key(s);
                let error = (!loaded).then(|| self.compare_errors.get(s)).flatten();
                // The chip's text, the same on every shell.
                let text = match (change, loaded, error) {
                    (Some(c), _, _) => format!("{c:+.2}%"),
                    (None, true, _) => "–".into(),
                    (None, false, Some(_)) => "unavailable".into(),
                    (None, false, None) => crate::words::w("loading").into(),
                };
                json!({"symbol": s, "display": display(s), "color": COMPARE_COLORS[k % COMPARE_COLORS.len()],
                       "loaded": loaded, "change": change, "changeText": text, "error": error})
            }).collect::<Vec<_>>(),
            "percent": self.chart.options.percent,
            "log": self.chart.options.log,
            "missing": self.missing_compares(),
        })
    }

    /// The symbol's earnings and dividends, and its next earnings date, for the E / D markers.
    pub fn set_events(&mut self, symbol: &str, events: Vec<crate::events::ChartEvent>, next_earnings: Option<f64>) {
        self.events_symbol = symbol.to_string();
        self.events = events;
        self.chart.next_earnings = next_earnings;
        self.recompute();
    }

    fn events_json(&self) -> Value {
        json!({
            "symbol": self.events_symbol,
            "events": self.events.iter().map(|e| e.to_json()).collect::<Vec<_>>(),
            "nextEarnings": self.chart.next_earnings,
        })
    }

    pub fn recompute(&mut self) {
        // How this symbol's prices are written, and what they are in.
        if self.chart.symbol != self.symbol || self.chart.unit.is_none() {
            let n = crate::names::now();
            let known = crate::names::currency(&self.symbol).or_else(|| crate::names::currency(&crate::symbols::yahoo(&self.symbol, n)));
            self.chart.unit = crate::symbols::price_unit(&self.symbol, n, known.as_deref());
            self.chart.symbol = self.symbol.clone();
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(f64::MAX);
        // Each event's position rides through index_events in its estimate's place (index_events doesn't read it).
        let tagged: Vec<crate::events::ChartEvent> =
            self.events.iter().enumerate().map(|(i, e)| crate::events::ChartEvent { estimate: Some(i as f64), ..e.clone() }).collect();
        let placed = crate::events::index_events(&self.chart.bars, &tagged, now.max(self.chart.bars.last().map(|b| b.time).unwrap_or(0.0)));
        self.event_slots = placed.iter().map(|(b, e)| (*b, e.estimate.unwrap_or(0.0) as usize)).collect();
        // The bubbles are an indicator the person can switch off ("chart.events").
        self.chart.events_on = self.prefs.events;
        self.chart.future_events = self.events.iter().filter(|e| e.kind == crate::events::EventKind::Dividend && e.time > now).cloned().collect();
        if !self.prefs.events {
            self.event_slots.clear();
        }
        self.chart.event_index = self.event_slots.iter().filter_map(|&(b, j)| Some((b, self.events.get(j)?.clone()))).collect();
        let intraday = self.interval.is_intraday();
        // (New York for `now`: the zone only matters for futures' years, and asking the system for this device's costs a
        // CFTimeZone call a frame on Apple.)
        self.chart.ext_session = (intraday && crate::symbols::has_extended_session(&self.symbol, crate::futures::Now::new(now, chrono_tz::America::New_York)))
            .then(|| {
                let c = if self.prefs.ext_hours_color.is_empty() { self.chart.theme.session_tint() } else { &self.prefs.ext_hours_color };
                (crate::chart::Rgba::hex(c), self.prefs.ext_hours_opacity.clamp(0.0, 100.0) / 100.0, self.prefs.overnight_opacity.clamp(0.0, 100.0) / 100.0)
            });
        self.chart.compares = self
            .compare_symbols
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let other = self.compare_bars.get(s)?;
                Some(SeriesLine {
                    name: s.clone(),
                    values: crate::chart::align_compare(&self.chart.bars, other, intraday),
                    color: COMPARE_COLORS[k % COMPARE_COLORS.len()].into(),
                    width: 2.0,
                    dashed: false,
                })
            })
            .collect();
        // Series hidden from the chart (legend eye, set_visibility): "volume", "ma", "ma:<id>", "st:<id>", "cmp:<symbol>".
        let hidden = self.prefs.hidden.clone();
        let is_hidden = |k: String| hidden.iter().any(|h| *h == k);
        self.chart.show_volume = self.volume && !is_hidden("volume".into());
        // Hidden compare lines leave the chart but stay here for the legend.
        let (shown, hid): (Vec<SeriesLine>, Vec<SeriesLine>) = std::mem::take(&mut self.chart.compares).into_iter().partition(|c| !is_hidden(format!("cmp:{}", c.name)));
        self.chart.compares = shown;
        self.compare_values = hid.into_iter().map(|c| (c.name, c.values)).collect();
        let bars = &self.chart.bars;
        let all_ma_hidden = is_hidden("ma".into());
        self.chart.average_keys = self.averages.iter().filter(|m| !all_ma_hidden && !is_hidden(format!("ma:{}", m.id))).map(|m| format!("ma:{}", m.id)).collect();
        // The chart draws the shown averages; the hidden ones' values stay here for the legend.
        self.ma_values.clear();
        let mut shown = vec![];
        for m in &self.averages {
            let values = moving_average(bars, m.kind, m.length, m.source.unwrap_or(PriceSource::Close), m.offset.unwrap_or(0));
            if all_ma_hidden || is_hidden(format!("ma:{}", m.id)) {
                self.ma_values.push((m.id.clone(), values));
            } else {
                shown.push(SeriesLine { name: m.label(), values, color: m.color.clone(), width: m.width.unwrap_or(crate::averages_ui::WIDTH), dashed: m.dashed.unwrap_or(false) });
            }
        }
        self.chart.averages = shown;
        // 24-hour markets start VWAP sessions at 00:00 UTC (as ChartView asks for them).
        let utc = self.utc_sessions();
        let mut study_outputs = vec![];
        let mut hidden_outputs = vec![];
        let mut overlays = vec![];
        let mut overlay_keys = vec![];
        let mut panes = vec![];
        let (mut above, mut above_keys, mut pane_keys) = (vec![], vec![], vec![]);
        for r in self.studies.iter() {
            let s = &r.study;
            let pane_of = |out: crate::indicators::StudyOutput, precision, level_fill| Pane {
                out,
                color: s.color.clone(),
                height: r.pane_height,
                scale: r.extra.get("paneScale").and_then(Value::as_f64).unwrap_or(1.0),
                precision,
                level_fill,
            };
            let is_above = r.extra.get("abovePrice").and_then(Value::as_bool) == Some(true);
            let hidden_now = is_hidden(format!("st:{}", r.id));
            let raw = if s.kind == StudyKind::NetVolume {
                let o = r.net_volume_options();
                let data = self.net_volume.get(&o.data_key(&self.symbol, self.interval));
                crate::net_volume::output(&o, &s.color, data, bars, self.interval, chrono_tz::America::New_York, &display(&self.symbol))
            } else {
                let o = s.compute_sessions(bars, intraday, utc);
                if !hidden_now {
                    study_outputs.push((r.id.clone(), o.clone()));
                }
                o
            };
            if hidden_now {
                hidden_outputs.push((format!("st:{}", r.id), s.styled(raw).0));
                // A hidden pane keeps its place, empty.
                if !s.kind.overlay() {
                    let p = pane_of(crate::indicators::StudyOutput::default(), None, None);
                    if is_above {
                        above.push(p);
                        above_keys.push(format!("st:{}", r.id));
                    } else {
                        panes.push(p);
                        pane_keys.push(format!("st:{}", r.id));
                    }
                }
                continue;
            }
            let (out, precision, level_fill) = s.styled(raw);
            if s.kind.overlay() {
                overlays.push(out);
                overlay_keys.push(format!("st:{}", r.id));
            } else {
                let p = pane_of(out, precision, level_fill);
                if is_above {
                    above.push(p);
                    above_keys.push(format!("st:{}", r.id));
                } else {
                    panes.push(p);
                    pane_keys.push(format!("st:{}", r.id));
                }
            }
        }
        // Top to bottom: those above the price chart, then those below it.
        self.chart.panes_above = above.len();
        above.append(&mut panes);
        let panes = above;
        above_keys.append(&mut pane_keys);
        self.chart.pane_keys = above_keys;
        self.chart.overlays = overlays;
        self.chart.overlay_keys = overlay_keys;
        self.vwap_from = None;
        self.chart.panes = panes;
        self.study_outputs = study_outputs;
        self.hidden_outputs = hidden_outputs;
        self.chart.profiles = self.profile_layers();
        self.chart.layers = self.resolved_layers();
    }

    /// The symbol and timeframe bars belong to.
    /// Whether the bars on the chart are `symbol`'s at `interval`.
    pub fn shows(&self, symbol: &str, interval: Interval) -> bool {
        !self.chart.bars.is_empty() && self.bars_for == format!("{symbol}|{}", interval.name())
    }

    fn bars_key(&self) -> String {
        format!("{}|{}", self.symbol, self.interval.name())
    }

    pub(crate) fn extras_key(&self) -> String {
        format!("{}|{}|{}", self.symbol, self.interval.name(), self.prefs.extended_hours)
    }

    /// What the chart is about to show: the symbol and timeframe of a load under way (`want`), else its own. A symbol or
    /// timeframe set on the chart since the load began (a layout, an undo) ends that.
    pub fn wanted(&self) -> (String, Interval) {
        match &self.wants {
            Some((from, from_iv, to, iv)) if *from == self.symbol && *from_iv == self.interval => (to.clone(), *iv),
            _ => (self.symbol.clone(), self.interval),
        }
    }

    pub fn want(&mut self, symbol: &str, interval: Interval) {
        self.wants = Some((self.symbol.clone(), self.interval, symbol.to_string(), interval));
    }

    pub fn done_wanting(&mut self) {
        self.wants = None;
    }

    /// What the studies need for `symbol` at `interval`, nothing loaded yet (a load asks before the chart changes).
    pub fn extras_request_for(&mut self, symbol: &str, interval: Interval) -> Option<ExtrasRequest> {
        let kept = (std::mem::replace(&mut self.symbol, symbol.to_string()), self.interval, std::mem::take(&mut self.fine_at), std::mem::take(&mut self.net_volume_at));
        self.interval = interval;
        let r = self.extras_request();
        (self.symbol, self.interval, self.fine_at, self.net_volume_at) = kept;
        r
    }

    /// 24-hour markets (crypto, market caps, index names on their perpetual): profile periods start at 00:00 UTC.
    fn utc_sessions(&self) -> bool {
        crate::feeds::around_the_clock(&self.symbol)
    }

    /// The finer timeframe a profile study wants (ChartView.profileSource; None: the chart's own bars).
    pub fn profile_source(&self, r: &StudyRecord) -> Option<Interval> {
        use crate::volume_profile as vp;
        match r.study.kind {
            StudyKind::VpFixed => vp::source(r.profile_period(self.interval), self.interval),
            StudyKind::VpVisible => {
                // About what's in view at the default zoom.
                let mins = vp::span(self.interval) * 150.0;
                let p = vp::PERIODS.iter().rev().find(|i| vp::span(**i) <= mins).copied().unwrap_or(Interval::D1);
                vp::source(p, self.interval)
            }
            _ => None,
        }
    }

    /// The price chart's visual order, back to front (prefs "chart.layers" over the shipped order; crate::layers).
    pub fn resolved_layers(&self) -> Vec<String> {
        use crate::layers as lay;
        let studies: Vec<lay::LayerStudy> = self.studies.iter().map(|r| (r.id.as_str(), r.study.kind)).collect();
        lay::resolve(&self.prefs.layers, &lay::present(&studies, !self.averages.is_empty(), self.volume, &self.compare_symbols), &studies)
    }

    /// The volume profile studies as the chart draws them (fixed profiles built here, visible ones at render).
    fn profile_layers(&self) -> Vec<crate::chart::ProfileLayer> {
        use crate::volume_profile as vp;
        let same = self.extras_for == self.extras_key();
        let utc = self.utc_sessions();
        let bars = &self.chart.bars;
        self.studies
            .iter()
            .filter(|r| matches!(r.study.kind, StudyKind::VpFixed | StudyKind::VpVisible) && !self.prefs.is_hidden(&format!("st:{}", r.id)))
            .map(|r| {
                let s = &r.study;
                let visible = s.kind == StudyKind::VpVisible;
                let fine = self.profile_source(r).filter(|_| same).and_then(|iv| self.fine_bars.get(&iv));
                let period = r.profile_period(self.interval);
                let rows = s.n(0) as i64;
                crate::chart::ProfileLayer {
                    key: format!("st:{}", r.id),
                    visible,
                    rows,
                    value_area: s.p(1),
                    width_pct: s.p(2),
                    opacity_pct: s.p(3),
                    opts: r.vp_options(),
                    fixed: if visible { vec![] } else { vp::fixed(bars, fine.map(|v| &v[..]), self.interval, period, rows, s.p(1), utc) },
                    fine: if visible { fine.cloned() } else { None },
                    level_name: vp::level_name(period).to_string(),
                }
            })
            .collect()
    }

    /// What to fetch beside the bars (finer bars for profiles, venue sums for net dollar volume), or None when
    /// everything the studies need is loaded.
    pub fn extras_request(&self) -> Option<ExtrasRequest> {
        let same = self.extras_for == self.extras_key();
        // Asked for again once they are old: finer bars after 2 minutes (an hour from daily up), venue sums after 1 (15).
        let now = crate::names::now().t;
        let fresh = |at: Option<&f64>, secs: f64| at.is_some_and(|t| now - t < secs);
        let mut fine: Vec<Interval> = vec![];
        for r in &self.studies {
            if let Some(iv) = self.profile_source(r) {
                if !fine.contains(&iv) && !(same && fresh(self.fine_at.get(&iv), fine_secs(iv))) {
                    fine.push(iv);
                }
            }
        }
        let mut nv: Vec<NetVolumeOptions> = vec![];
        for r in self.studies.iter().filter(|r| r.study.kind == StudyKind::NetVolume) {
            let o = r.net_volume_options();
            let at = self.net_volume_at.get(&o.data_key(&self.symbol, self.interval));
            if !fresh(at, if self.interval.is_intraday() { 60.0 } else { 900.0 }) && !nv.contains(&o) {
                nv.push(o);
            }
        }
        if self.symbol.is_empty() || (fine.is_empty() && nv.is_empty()) {
            return None;
        }
        Some(ExtrasRequest { symbol: self.symbol.clone(), interval: self.interval, extended: self.prefs.extended_hours, fine, net_volume: nv })
    }

    /// Takes what an `ExtrasRequest` fetched (ignored when the chart moved on to another symbol or timeframe).
    pub fn set_extras(&mut self, e: Extras) {
        if e.symbol != self.symbol || e.interval != self.interval {
            return;
        }
        let key = self.extras_key();
        if self.extras_for != key {
            self.fine_bars.clear();
            self.fine_at.clear();
            self.extras_for = key;
        }
        let now = crate::names::now().t;
        for iv in e.asked {
            // Bars that didn't come (a failed request) are asked for again in 15 seconds, not once they would be old.
            let came = e.fine.iter().any(|(i, _)| *i == iv);
            self.fine_at.insert(iv, if came { now } else { now - fine_secs(iv) + 15.0 });
        }
        for (iv, b) in e.fine {
            self.fine_bars.insert(iv, b);
        }
        for (k, d) in e.net_volume {
            self.net_volume_at.insert(k.clone(), now);
            self.net_volume.insert(k, d);
        }
        if self.net_volume.len() > 16 {
            let p = format!("{}|", self.symbol);
            self.net_volume.retain(|k, _| k.starts_with(&p));
            self.net_volume_at.retain(|k, _| k.starts_with(&p));
        }
        self.recompute();
    }

    /// Drops the loaded extras so the next `extras_request` fetches them again (fresh venue sums and finer bars).
    pub fn forget_extras(&mut self) {
        self.fine_bars.clear();
        self.extras_for.clear();
        self.net_volume.clear();
        self.fine_at.clear();
        self.net_volume_at.clear();
    }

    /// Net dollar volume of a study (or the first one): its options, the venue sums' note and detail, and the values
    /// on the chart's bars.
    pub fn net_volume_json(&self, id: Option<&str>) -> Value {
        let Some(r) = self.studies.iter().find(|r| r.study.kind == StudyKind::NetVolume && id.map_or(true, |i| r.id == i)) else {
            return json!({"error": "No net dollar volume indicator on the chart"});
        };
        let o = r.net_volume_options();
        let data = self.net_volume.get(&o.data_key(&self.symbol, self.interval));
        let out = crate::net_volume::output(&o, &r.study.color, data, &self.chart.bars, self.interval, chrono_tz::America::New_York, &display(&self.symbol));
        let note = data.and_then(|d| d.note());
        json!({
            "id": r.id,
            "symbol": self.symbol,
            "timeframe": self.interval.name(),
            "options": o.to_json(),
            "loaded": data.is_some(),
            "note": note.as_ref().map(|n| n.0.clone()),
            "detail": note.map(|n| n.1),
            "venues": data.map(|d| d.to_json()["venues"].clone()),
            "t": self.chart.bars.iter().map(|b| b.time).collect::<Vec<_>>(),
            "lines": out.lines.iter().map(|l| json!({"name": l.name, "values": l.values.iter().map(|v| if v.is_nan() { Value::Null } else { json!(v) }).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        })
    }

    /// Each volume profile study's profiles: visible range (the bars in view) or one per fixed period, with POC, value
    /// area and rows.
    pub fn volume_profile_json(&self, id: Option<&str>) -> Value {
        let plot = self.chart.plot_rect(self.size.0, self.size.1);
        let frame = self.chart.frame(plot);
        let layers = self.profile_layers();
        let recs: Vec<&StudyRecord> = self
            .studies
            .iter()
            .filter(|r| matches!(r.study.kind, StudyKind::VpFixed | StudyKind::VpVisible) && !self.prefs.is_hidden(&format!("st:{}", r.id)))
            .collect();
        let prof = |p: &crate::volume_profile::Profile| {
            json!({"start": p.start, "end": p.end, "poc": p.poc_price(), "vah": p.vah(), "val": p.val(), "high": p.high(), "low": p.lo, "volume": p.total(),
                   "rows": p.rows.iter().enumerate().map(|(k, r)| json!({"from": p.price(k as f64), "to": p.price(k as f64 + 1.0), "up": r.up, "down": r.down})).collect::<Vec<_>>()})
        };
        let out: Vec<Value> = recs
            .iter()
            .zip(layers.iter())
            .filter(|(r, _)| id.map_or(true, |i| r.id == i))
            .map(|(r, l)| {
                let profiles: Vec<Value> = if l.visible {
                    frame.as_ref().and_then(|f| self.chart.visible_profile(l, f)).map(|p| vec![prof(&p)]).unwrap_or_default()
                } else {
                    l.fixed.iter().map(prof).collect()
                };
                json!({"id": r.id, "kind": r.study.kind.name(), "period": if l.visible { Value::Null } else { json!(r.profile_period(self.interval).name()) },
                       "rows": l.rows, "valueArea": l.value_area, "fineBars": self.profile_source(r).filter(|iv| self.fine_bars.contains_key(iv)).map(|iv| iv.name()),
                       "profiles": profiles})
            })
            .collect();
        json!(out)
    }

    /// The scale switches (ScaleControls: % log invert ETH auto), and whether ETH applies to this symbol.
    pub fn scale_json(&self) -> Value {
        let o = self.chart.options;
        json!({
            "log": o.log, "percent": o.percent, "inverted": o.inverted, "autoScale": o.auto_scale,
            "eth": self.prefs.extended_hours,
            "ethApplies": crate::symbols::has_extended_session(&self.symbol, crate::names::now()),
            "stretched": self.chart.manual_range.is_some(),
        })
    }

    /// Changes the switches present (`log`, `percent`, `inverted`, `autoScale`, `eth`); the answer adds `prefs` (ETH
    /// changed: save prefs.json) and `reload` (fetch the bars again: ETH changed on an intraday chart).
    pub fn set_scale_options(&mut self, v: &Value) -> Value {
        let o = self.chart.options;
        let b = |k: &str| v.get(k).and_then(Value::as_bool);
        self.set_scale(b("log").unwrap_or(o.log), b("percent").unwrap_or(o.percent));
        if let Some(x) = b("inverted") {
            self.chart.options.inverted = x;
        }
        if let Some(a) = b("autoScale") {
            self.set_auto_scale(a);
        }
        let (mut prefs, mut reload) = (false, false);
        if let Some(e) = b("eth") {
            if e != self.prefs.extended_hours {
                self.apply_prefs(&json!({"chart.eth": e}));
                prefs = true;
                reload = self.interval.is_intraday();
            }
        }
        let mut r = self.scale_json();
        r["prefs"] = json!(prefs);
        r["reload"] = json!(reload);
        r
    }

    /// Auto-fit on (back to the fitted range) or off (the range shown now stays fixed).
    pub fn set_auto_scale(&mut self, on: bool) {
        if on {
            self.chart.manual_range = None;
            self.chart.price_scale = None;
        } else if self.chart.options.auto_scale && self.chart.manual_range.is_none() {
            let plot = self.chart.plot_rect(self.size.0, self.size.1);
            if let Some(f) = self.chart.frame(plot) {
                self.chart.manual_range = Some((f.lo, f.hi));
            }
        }
        self.chart.options.auto_scale = on;
    }

    /// A drag starting at (x, y): over the price axis (beside the price chart) it stretches the price scale. Returns
    /// whether it does; the shell sends `scale_drag_to` with the drag's vertical travel then, instead of panning.
    pub fn scale_drag_begin(&mut self, x: f64, y: f64) -> bool {
        let plot = self.chart.plot_rect(self.size.0, self.size.1);
        self.scale_drag = None;
        if self.locked {
            return false;
        }
        if x < plot.max_x() || y < plot.y || y > plot.max_y() {
            return false;
        }
        let Some(f) = self.chart.frame(plot) else { return false };
        self.scale_drag = Some((f.lo, f.hi));
        true
    }

    /// The axis drag's vertical travel since it began (points, down positive): down squeezes, up stretches, around the
    /// middle of the range; auto-fit goes off.
    pub fn scale_drag_to(&mut self, dy: f64) {
        if let Some((lo, hi)) = self.scale_drag {
            let (mid, half, k) = ((lo + hi) / 2.0, (hi - lo) / 2.0, (dy / 150.0).exp());
            self.chart.manual_range = Some((mid - half * k, mid + half * k));
            self.chart.options.auto_scale = false;
        }
    }

    pub fn scale_drag_end(&mut self) {
        self.scale_drag = None;
    }

    /// The timeframe picker: groups with each timeframe's long name and star, the starred ones (chips) and the current.
    pub fn timeframes_json(&self) -> Value {
        self.prefs.timeframes_json(self.interval.name())
    }

    /// The live quote of `symbol` (None: none known). A pinned debug quote stays.
    pub fn set_live_quote(&mut self, symbol: &str, q: Option<crate::symbols::LiveQuote>) {
        if !self.quote_pinned {
            self.live_quote = q.map(|q| (symbol.trim().to_uppercase(), q));
        }
    }

    /// Moves the chart's newest bar with its live quote, or starts the next bar (live.rs: never into an ended bar).
    /// `traded`: the size traded on the symbol's stream so far; what came since the last call goes into the bar.
    /// Returns whether the bars changed. The Linux, Windows and Android shells' charts tick through here; the Mac and
    /// iPhone keep their bars in the Store and ask `liveStep`.
    pub fn apply_live(&mut self, now: f64, rules: crate::live::Rules, traded: f64) -> bool {
        let key = self.bars_key();
        let seen = std::mem::replace(&mut self.live_traded, (key, traded));
        let Some((sym, q)) = self.live_quote.clone() else { return false };
        if self.quote_pinned || !sym.eq_ignore_ascii_case(self.symbol.trim()) || self.bars_for != self.live_traded.0 {
            return false;
        }
        let tz = crate::timezones::exchange_zone(&self.symbol);
        let n = self.chart.bars.len();
        // Bars just loaded hold the volume until now.
        let volume = if seen.0 == self.live_traded.0 { (traded - seen.1).max(0.0) } else { 0.0 };
        if !crate::live::apply(&mut self.chart.bars, self.interval, tz, &q, now, volume, rules) {
            return false;
        }
        if self.chart.bars.len() != n {
            self.chart.right_offset = crate::viewport::clamp_offset(self.chart.right_offset, self.chart.visible_count, self.chart.bars.len());
        }
        self.recompute();
        true
    }

    /// The chart's extended-hours price and its session (symbols::extended_price on the chart's symbol and
    /// timeframe), whether or not the line is shown.
    pub fn extended_quote(&self) -> Option<(f64, Option<String>)> {
        let (sym, q) = self.live_quote.as_ref()?;
        if !sym.eq_ignore_ascii_case(self.symbol.trim()) || self.chart.bars.is_empty() {
            return None;
        }
        crate::symbols::extended_price(self.interval.is_intraday(), q)
    }

    /// For AI control: `{"price","session","shown"}`, or null when there is none.
    pub fn extended_json(&self) -> Value {
        match self.extended_quote() {
            Some((p, sess)) => json!({"price": p, "session": sess, "shown": self.prefs.ext_price_line}),
            None => Value::Null,
        }
    }

    pub fn render(&mut self, w: f64, h: f64) -> Vec<crate::chart::Op> {
        self.chart.ext_price = self.extended_quote().filter(|_| self.prefs.ext_price_line).map(|e| e.0);
        self.sync_drawings();
        self.size = (w, h);
        if !self.second_zone_mirrored {
            self.chart.second_zone = self.own_second_zone();
        }
        if let Some(cw) = self.pending_width.filter(|_| !self.chart.bars.is_empty()) {
            self.pending_width = None;
            self.set_candle_width(cw);
        }
        self.fit_visible_vwap();
        self.chart.render(w, h)
    }

    /// A visible-range VWAP starts at the first bar in view: computed again when that moved (`recompute` asks anew).
    pub(crate) fn fit_visible_vwap(&mut self) {
        let visible = |r: &StudyRecord| r.study.kind == StudyKind::Vwap && r.study.vwap_options().anchor.as_deref() == Some("visible");
        if !self.studies.iter().any(visible) {
            return;
        }
        let Some(from) = self.frame().map(|f| f.start.min(self.chart.bars.len().saturating_sub(1))) else { return };
        if self.vwap_from == Some(from) {
            return;
        }
        self.vwap_from = Some(from);
        for r in self.studies.iter().filter(|r| visible(r)) {
            let out = r.study.styled(crate::vwap::output(crate::vwap::compute(&self.chart.bars, crate::vwap::Anchor::Visible, false, from), &r.study)).0;
            let key = format!("st:{}", r.id);
            if let Some(o) = self.chart.overlay_keys.iter().position(|k| *k == key).and_then(|k| self.chart.overlays.get_mut(k)) {
                *o = out;
            } else if let Some((_, o)) = self.hidden_outputs.iter_mut().find(|(k, _)| *k == key) {
                *o = out;
            }
        }
    }

    /// The zoom as the width of a bar in points (the plot's width over the bars across), which the Mac saves per chart
    /// and keeps across timeframes (Store.zoomWidth); None before bars.
    pub fn candle_width(&self) -> Option<f64> {
        let pw = self.chart.plot_rect(self.size.0, self.size.1).w;
        (pw > 1.0 && self.chart.visible_count > 0.0 && !self.chart.bars.is_empty()).then(|| pw / self.chart.visible_count)
    }

    /// Zooms to bars `width` points wide (the saved candle width) at the plot's current width.
    pub fn set_candle_width(&mut self, width: f64) -> bool {
        let pw = self.chart.plot_rect(self.size.0, self.size.1).w;
        if !(width > 0.0) || pw <= 1.0 {
            return false;
        }
        self.view_zoom(pw / width, pw)
    }
}

/// Generated bars (a seeded random walk) for offline demos and screenshots.
pub fn demo_bars(n: usize, seed: u64, interval: Interval) -> Vec<Bar> {
    let mut s = seed;
    let mut r = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    let step = interval.minutes().map(|m| m as f64 * 60.0).unwrap_or(86_400.0);
    let t0 = 1_760_000_000.0 - n as f64 * step;
    let mut c = 100.0;
    (0..n)
        .map(|i| {
            let o = c * (1.0 + (r() - 0.5) * 0.004);
            c = f64::max(1.0, o * (1.0 + (r() - 0.48) * 0.03));
            let h = o.max(c) * (1.0 + r() * 0.01);
            let l = o.min(c) * (1.0 - r() * 0.01);
            Bar { time: t0 + i as f64 * step, open: o, high: h, low: l, close: c, volume: (1e6 * (0.5 + r())).round() }
        })
        .collect()
}

/// The draw list as compact JSON for the C ABI: `[{"k":"f","p":[…],"c":[r,g,b,a]}, …]`. Path codes: 0 x y move,
/// 1 x y line, 2 x y w h rect, 3 x y w h ellipse, 4 close. Kinds: f fill, s stroke (w width, d dash), g gradient
/// (t top, b bottom, y0, y1), t text (s string, x, y, a 0 left / 1 center, z size, B bold, m mono), c clip (r rect),
/// u unclip.
pub fn ops_json(ops: &[crate::chart::Op]) -> String {
    use crate::chart::{Anchor, Face, Op, Rgba, Seg, Weight};
    use std::fmt::Write;
    fn n(out: &mut String, v: f64) {
        json_num(out, v)
    }
    // A list uses a handful of colors many times: each is formatted once.
    let mut colors: Vec<([u32; 4], usize, usize)> = Vec::new();
    let mut c = |out: &mut String, c: Rgba| {
        let key = [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()];
        if let Some(&(_, at, len)) = colors.iter().find(|e| e.0 == key) {
            out.extend_from_within(at..at + len);
            return;
        }
        let at = out.len();
        let _ = write!(out, "[{:.4},{:.4},{:.4},{:.4}]", c.r, c.g, c.b, c.a);
        if colors.len() < 32 {
            colors.push((key, at, out.len() - at));
        }
    };
    fn p(out: &mut String, segs: &[Seg]) {
        out.push('[');
        let mut first = true;
        let mut put = |out: &mut String, vals: &[f64]| {
            for v in vals {
                if !first {
                    out.push(',');
                }
                first = false;
                n(out, *v);
            }
        };
        let mut seg = |out: &mut String, s: &Seg| match *s {
            Seg::Move(x, y) => put(out, &[0.0, x, y]),
            Seg::Line(x, y) => put(out, &[1.0, x, y]),
            Seg::Rect(r) => put(out, &[2.0, r.x, r.y, r.w, r.h]),
            Seg::Ellipse(r) => put(out, &[3.0, r.x, r.y, r.w, r.h]),
            Seg::RoundRect(..) => {}
            Seg::Close => put(out, &[4.0]),
        };
        for s in segs {
            match s {
                // The JSON list has no arcs: corners as short lines.
                Seg::RoundRect(r, k) => crate::chart::round_rect_lines(*r, *k).iter().for_each(|s| seg(out, s)),
                _ => seg(out, s),
            }
        }
        out.push(']');
    }
    let mut out = String::with_capacity(ops.len() * 64);
    out.push('[');
    for (i, op) in ops.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match op {
            Op::Fill { path, color } => {
                out.push_str("{\"k\":\"f\",\"p\":");
                p(&mut out, path);
                out.push_str(",\"c\":");
                c(&mut out, *color);
            }
            Op::Stroke { path, color, width, dash } => {
                out.push_str("{\"k\":\"s\",\"p\":");
                p(&mut out, path);
                out.push_str(",\"c\":");
                c(&mut out, *color);
                out.push_str(",\"w\":");
                n(&mut out, *width);
                out.push_str(",\"d\":[");
                for (j, d) in dash.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    n(&mut out, *d);
                }
                out.push(']');
            }
            Op::Gradient { path, top, bottom, y0, y1 } => {
                out.push_str("{\"k\":\"g\",\"p\":");
                p(&mut out, path);
                out.push_str(",\"t\":");
                c(&mut out, *top);
                out.push_str(",\"b\":");
                c(&mut out, *bottom);
                out.push_str(",\"y0\":");
                n(&mut out, *y0);
                out.push_str(",\"y1\":");
                n(&mut out, *y1);
            }
            Op::Text { text, x, y, anchor, size, weight, face, color } => {
                // The JSON list knows the leading and center anchors: the others become leading at the measured box.
                let (mut x, mut y, mut a) = (*x, *y, 1);
                if *anchor != Anchor::Center {
                    a = 0;
                    if *anchor != Anchor::Leading {
                        let (w, h) = crate::chart::measure_text(text, *size, *weight, *face);
                        let (ux, uy) = anchor.unit();
                        x -= w * ux;
                        y += h * (0.5 - uy);
                    }
                }
                out.push_str("{\"k\":\"t\",\"s\":");
                out.push_str(&serde_json::to_string(text).unwrap_or_default());
                out.push_str(",\"x\":");
                n(&mut out, x);
                out.push_str(",\"y\":");
                n(&mut out, y);
                let _ = write!(out, ",\"a\":{},\"z\":", a);
                n(&mut out, *size);
                let _ = write!(out, ",\"B\":{},\"m\":{},\"w\":{},\"f\":{},\"c\":", *weight >= Weight::Semibold, *face == Face::Mono, *weight as u8, *face as u8);
                c(&mut out, *color);
            }
            Op::Clip(r) => {
                out.push_str("{\"k\":\"c\",\"r\":");
                p(&mut out, &[Seg::Rect(*r)]);
            }
            Op::Unclip => out.push_str("{\"k\":\"u\""),
        }
        out.push('}');
    }
    out.push(']');
    out
}

/// A draw-list number as `ops_json` writes it: rounded to hundredths, then printed as Rust prints that f64 (shortest
/// form, no exponent, "-0" for a negative zero), without going through the float formatter for the usual sizes.
pub fn json_num(out: &mut String, v: f64) {
    use std::fmt::Write;
    if !v.is_finite() {
        out.push('0');
        return;
    }
    let k = (v * 100.0).round();
    if k.abs() >= 1e13 {
        let _ = write!(out, "{}", k / 100.0);
        return;
    }
    // Below 1e11 the hundredths are exact in the shortest form, so the digits of k are the digits printed.
    if k.is_sign_negative() {
        out.push('-');
    }
    let a = k.abs() as u64;
    let _ = write!(out, "{}", a / 100);
    let f = (a % 100) as u8;
    if f != 0 {
        out.push('.');
        out.push((b'0' + f / 10) as char);
        if f % 10 != 0 {
            out.push((b'0' + f % 10) as char);
        }
    }
}

/// `ops_json` read back (for Rust shells that get a draw list through `cz_call`'s JSON). Unknown entries are skipped.
pub fn ops_from_str(s: &str) -> Vec<crate::chart::Op> {
    use crate::chart::{Anchor, Face, Op, Rect, Rgba, Seg, Weight};
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(s) else {
        return vec![];
    };
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let col = |v: &Value| Rgba {
        r: f(&v[0]) as f32,
        g: f(&v[1]) as f32,
        b: f(&v[2]) as f32,
        a: f(&v[3]) as f32,
    };
    let path = |v: &Value| {
        let p: Vec<f64> = v
            .as_array()
            .map(|a| a.iter().map(f).collect())
            .unwrap_or_default();
        let mut out = vec![];
        let mut i = 0;
        while i < p.len() {
            let r = |j: usize| Rect {
                x: p[j],
                y: p[j + 1],
                w: p[j + 2],
                h: p[j + 3],
            };
            match p[i] as i64 {
                0 if i + 2 < p.len() => {
                    out.push(Seg::Move(p[i + 1], p[i + 2]));
                    i += 3
                }
                1 if i + 2 < p.len() => {
                    out.push(Seg::Line(p[i + 1], p[i + 2]));
                    i += 3
                }
                2 if i + 4 < p.len() => {
                    out.push(Seg::Rect(r(i + 1)));
                    i += 5
                }
                3 if i + 4 < p.len() => {
                    out.push(Seg::Ellipse(r(i + 1)));
                    i += 5
                }
                4 => {
                    out.push(Seg::Close);
                    i += 1
                }
                _ => break,
            }
        }
        out
    };
    a.iter()
        .filter_map(|o| {
            Some(match o["k"].as_str()? {
                "f" => Op::Fill {
                    path: path(&o["p"]),
                    color: col(&o["c"]),
                },
                "s" => Op::Stroke {
                    path: path(&o["p"]),
                    color: col(&o["c"]),
                    width: f(&o["w"]),
                    dash: o["d"]
                        .as_array()
                        .map(|d| d.iter().map(f).collect())
                        .unwrap_or_default(),
                },
                "g" => Op::Gradient {
                    path: path(&o["p"]),
                    top: col(&o["t"]),
                    bottom: col(&o["b"]),
                    y0: f(&o["y0"]),
                    y1: f(&o["y1"]),
                },
                "t" => Op::Text {
                    text: o["s"].as_str().unwrap_or("").to_string(),
                    x: f(&o["x"]),
                    y: f(&o["y"]),
                    anchor: if o["a"].as_i64() == Some(1) {
                        Anchor::Center
                    } else {
                        Anchor::Leading
                    },
                    size: f(&o["z"]),
                    weight: match o["w"].as_i64() {
                        Some(1) => Weight::Medium,
                        Some(2) => Weight::Semibold,
                        Some(3) => Weight::Bold,
                        Some(_) => Weight::Regular,
                        None if o["B"].as_bool().unwrap_or(o["B"].as_i64() == Some(1)) => Weight::Semibold,
                        None => Weight::Regular,
                    },
                    face: match o["f"].as_i64() {
                        Some(1) => Face::Digits,
                        Some(2) => Face::Mono,
                        Some(_) => Face::Plain,
                        None if o["m"].as_bool().unwrap_or(o["m"].as_i64() == Some(1)) => Face::Mono,
                        None => Face::Plain,
                    },
                    color: col(&o["c"]),
                },
                "c" => match path(&o["r"]).first() {
                    Some(Seg::Rect(r)) => Op::Clip(*r),
                    _ => return None,
                },
                "u" => Op::Unclip,
                _ => return None,
            })
        })
        .collect()
}

/// Keeps a grid's charts in step before they are drawn. `crosshair`: the others show a line at the time under the
/// pointer (answered, none without one); `time`: they show the dates the active chart shows.
pub fn sync_grid(charts: &mut [&mut Session], active: usize, crosshair: bool, time: bool) -> Option<f64> {
    if charts.len() < 2 {
        return None;
    }
    let src = charts.iter().position(|s| s.chart.hover.is_some()).filter(|_| crosshair);
    let t = src.and_then(|i| charts[i].chart.hover_time(charts[i].size.0, charts[i].size.1));
    for (i, s) in charts.iter_mut().enumerate() {
        s.chart.sync_time = if Some(i) == src { None } else { t };
    }
    if time && active < charts.len() {
        let r = charts[active].command(&json!({"cmd": "viewTimes"}));
        if r["start"].is_f64() {
            for (_, s) in charts.iter_mut().enumerate().filter(|(i, _)| *i != active) {
                s.command(&json!({"cmd": "showTimes", "start": r["start"], "end": r["end"]}));
            }
        }
    }
    t
}
