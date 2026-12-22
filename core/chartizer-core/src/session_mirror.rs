//! The Mac's chart mirrored into a session: the Swift ChartView hands over what it
//! shows (its bars, the Store's settings and prefs, the theme and style it draws with) and the view it is at, and
//! paints the session's draw list. Nothing here fetches or resets the view: the Swift side owns both for now.

use super::Session;
use crate::Bar;
use crate::Interval;
use serde_json::Value;

/// The view the Swift chart is at, each frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MirrorView {
    pub width: f64,
    pub height: f64,
    pub right_offset: f64,
    pub visible_count: f64,
    /// A hand-set price range to take (None keeps the session's own: a shell that sets it through `price_*`).
    pub manual_range: Option<(f64, f64)>,
    pub hover: Option<(f64, f64)>,
    pub sync_time: Option<f64>,
    /// Boxes drawing labels keep clear of: the legend, tools over the chart.
    pub keepouts: Vec<crate::chart::Rect>,
    /// During a gesture: the pane being resized (index, height), the pane being stretched (index, stretch).
    pub pane_drag: Option<(usize, f64)>,
    pub pane_stretch: Option<(usize, f64)>,
}

impl Session {
    /// New bars for the chart (`compare`: a compare symbol's instead). The view stays where the Swift chart has it.
    pub fn mirror_bars(&mut self, bars: Vec<Bar>, compare: Option<&str>) {
        match compare {
            Some(sym) => {
                self.compare_bars.insert(sym.to_string(), bars);
            }
            None => {
                self.chart.close_only = crate::theme::is_close_only(&bars, crate::symbols::crypto_product(&self.symbol).is_some());
                self.chart.bars = bars;
                self.chart.interval = self.interval;
            }
        }
    }

    /// What the Swift chart shows, in the Mac's shapes (the keys present): `symbol`, `interval`, `prefs` (prefs.json),
    /// `settings` (settings.json's studies, movingAverages, drawings, compareSymbols, scale switches), `theme` (the
    /// ChartTheme drawn with), `style` (ChartStyle), `hidden` and `layers` (the Store's), `events` ([[kind, unix time, value, estimate]]), `nextEarnings`,
/// `quarterly` ([[end, is estimate, eps, consensus]]),
/// `priceScale` (the saved stretch and shift of a fixed price range, or null), `selectedSeries` (its key, or null),
/// `selectedDrawing` (its id, or null), `zone` / `secondZone` (zone ids the times are labelled in), `clock12`,
/// `activeTool` / `pending` (placing a drawing), `magnetActive` (the setting or ⌘ held), `accent` ([r, g, b, a]) and
/// `quote` (the chart symbol's live quote, `{price, time, ext, extTime, session}` or null).
    /// Then recomputes once.
    pub fn mirror(&mut self, v: &Value) {
        if let Some(s) = v["symbol"].as_str() {
            self.symbol = s.to_string();
        }
        if let Some(i) = v["interval"].as_str().and_then(Interval::from_name) {
            self.interval = i;
            self.chart.interval = i;
            self.compare_interval = Some(i);
        }
        if v["prefs"].is_object() {
            self.prefs.apply(&v["prefs"]);
            self.chart.tz = crate::timezones::zone(&self.prefs.time_zone, &self.symbol);
        }
        // The Mac keeps these beside prefs.json (UserDefaults "chart.hidden", Store.layerOrder).
        if let Some(a) = v["hidden"].as_array() {
            self.prefs.hidden = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
        if let Some(a) = v["layers"].as_array() {
            self.prefs.layers = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
        if let Ok(mut t) = serde_json::from_value::<crate::theme::ChartTheme>(v["theme"].clone()) {
            // The Swift theme doesn't carry the extended-hours line's color: a built-in's comes from here.
            if t.extended.is_empty() {
                if let Some(b) = crate::theme::builtin().iter().find(|b| b.id == t.id) {
                    t.extended = b.extended.clone();
                }
            }
            self.chart.theme = t;
        }
        if v["style"].is_object() {
            self.chart.style = crate::theme::ChartStyle::from_value(&v["style"]);
        }
        if let Some(a) = v["events"].as_array() {
            use crate::events::{ChartEvent, EventKind};
            self.events_symbol = self.symbol.clone();
            self.events = a
                .iter()
                .filter_map(|e| {
                    let kind = if e[0].as_str()? == "dividend" { EventKind::Dividend } else { EventKind::Earnings };
                    Some(ChartEvent { time: e[1].as_f64()?, kind, value: e[2].as_f64(), estimate: e[3].as_f64() })
                })
                .collect();
        }
        if let Some(a) = v["quarterly"].as_array() {
            use crate::financials::{Estimate, FinPeriod};
            // As EventMarkers.swift hands them over: [end, is estimate, eps, consensus].
            self.chart.quarterly = a
                .iter()
                .filter_map(|q| {
                    Some(FinPeriod {
                        end: q[0].as_f64()?,
                        is_estimate: q[1].as_bool().unwrap_or(false),
                        eps_actual: q[2].as_f64(),
                        eps_est: Some(Estimate { avg: q[3].as_f64(), ..Default::default() }),
                        ..Default::default()
                    })
                })
                .collect();
        }
        if let Some(d) = v.get("selectedDrawing") {
            self.chart.selected = d.as_str().map(str::to_string);
        }
        // The zones the Swift chart labels its times in, and its clock.
        if let Some(z) = v["zone"].as_str().and_then(|z| z.parse::<chrono_tz::Tz>().ok()) {
            self.chart.tz = z;
        }
        if let Some(b) = v["locked"].as_bool() {
            self.locked = b;
        }
        if let Some(b) = v["percentFromCompare"].as_bool() {
            self.percent_from_compare = b;
        }
        if let Some(z) = v.get("secondZone") {
            self.second_zone_mirrored = true;
            self.chart.second_zone = z.as_str().and_then(|z| z.parse().ok());
        }
        if let Some(c) = v["clock12"].as_bool() {
            self.chart.clock12 = c;
        }
        // Placing a drawing: the tool and the points placed so far; magnet as it is now (the setting, or ⌘ held).
        if let Some(t) = v.get("activeTool") {
            self.chart.active_tool = t.as_str().and_then(crate::drawings::DrawingTool::from_name);
        }
        if let Some(a) = v["pending"].as_array() {
            self.chart.pending = a.iter().filter_map(crate::drawings::ChartPoint::from_json).collect();
        }
        if let Some(c) = v["accent"].as_array() {
            let f = |k: usize| c.get(k).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            self.chart.accent = Some(crate::chart::Rgba { r: f(0), g: f(1), b: f(2), a: f(3) });
        }
        if let Some(k) = v.get("selectedSeries") {
            self.chart.selected_series = k.as_str().map(str::to_string);
        }
        if let Some(ps) = v.get("priceScale") {
            self.chart.price_scale = serde_json::from_value(ps.clone()).ok();
        }
        if v.get("nextEarnings").is_some() {
            self.chart.next_earnings = v["nextEarnings"].as_f64();
        }
        if v["settings"].is_object() {
            let s = &v["settings"];
            // apply_settings recomputes: the rest of it, without that.
            if let Some(a) = s["studies"].as_array() {
                self.studies = a.iter().filter_map(crate::records::StudyRecord::from_json).collect();
            }
            if s["movingAverages"].is_array() {
                self.take_averages(&s["movingAverages"]);
            }
            match s["volume"].as_bool() {
                Some(b) => self.volume = b,
                None if s["studies"].is_array() => self.volume = true,
                None => {}
            }
            if let Some(d) = s["drawings"].as_array() {
                self.chart.drawings = d.iter().filter_map(crate::drawings::Drawing::from_json).collect();
                self.drawings.insert(self.symbol.clone(), self.chart.drawings.clone());
                self.drawings_symbol = self.symbol.clone();
            }
            if let Some(m) = s["magnet"].as_bool() {
                self.chart.magnet = m;
            }
            if let Some(a) = s["compareSymbols"].as_array() {
                self.compare_symbols = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
                self.compare_bars.retain(|k, _| self.compare_symbols.contains(k));
            }
            let o = &mut self.chart.options;
            for (k, x) in [("logScale", &mut o.log), ("percentScale", &mut o.percent), ("inverted", &mut o.inverted), ("autoScale", &mut o.auto_scale)] {
                if let Some(b) = s[k].as_bool() {
                    *x = b;
                }
            }
        }
        if let Some(u) = v["utcSessions"].as_bool() {
            self.utc_override = Some(u);
        }
        // The Store's live quote of the chart's symbol (null: none), for the extended-hours price line.
        if let Some(q) = v.get("quote") {
            let sym = self.symbol.clone();
            self.set_live_quote(&sym, crate::symbols::LiveQuote::from_json(q));
        }
        if let Some(m) = v["magnetActive"].as_bool() {
            self.chart.magnet = m;
        }
        self.recompute();
    }

    /// The view the Swift chart is at (viewport, crosshair, another chart's crosshair time) for the next render.
    pub fn mirror_view(&mut self, m: &MirrorView) {
        self.size = (m.width, m.height);
        // NaN: the session's own (a shell that moves the view through `view_*`).
        self.view_set(m.visible_count, m.right_offset);
        if m.manual_range.is_some() {
            self.chart.manual_range = m.manual_range;
        }
        self.chart.hover = m.hover;
        self.chart.sync_time = m.sync_time;
        self.chart.label_keepouts = Some(m.keepouts.clone());
        // None: the session's own (a shell that resizes and stretches panes through `pane_*`).
        if m.pane_drag.is_some() {
            self.chart.pane_drag = m.pane_drag;
        }
        if m.pane_stretch.is_some() {
            self.chart.pane_stretch = m.pane_stretch;
        }
    }
}
