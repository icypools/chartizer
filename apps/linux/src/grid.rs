//! Several charts in the window (Grid.swift) and saved layouts (Layouts.swift). The active chart is `State.s`, the
//! one the header, the watchlist and the drawing tools act on; the others wait in `Grid.cells` (the active slot holds
//! a placeholder) and draw into the same area at their frames. A click, drag or scroll on another chart makes it
//! active.

use crate::{compare, env, load, paint, settings, Shared, Ui};
use adw::prelude::*;
use chartizer_core::layouts::{same_setup, GridDivider, GridPreset, GridShares, GridSync, LayoutFile, DEFAULT_LAYOUT_ID};
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::theme::ChartType;
use gtk::{cairo, gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

pub const GAP: f64 = 4.0;

pub struct Grid {
    pub preset: GridPreset,
    pub cells: Vec<Session>,
    pub active: usize,
    pub sync: GridSync,
    pub frames: Vec<(f64, f64, f64, f64)>,
    pub layouts: LayoutFile,
    /// Where the pointer is over the area, for the scroll wheel.
    pub pointer: Option<(f64, f64)>,
    /// Each row's and cell's share (the dividers' places), saved with the grid.
    pub shares: GridShares,
    /// The area's size at the last paint, for finding the dividers.
    pub size: (f64, f64),
    /// The divider being dragged, and how far the drag had gone at the last update.
    pub dragging: Option<(GridDivider, f64)>,
    /// The timeframe every chart follows unless it has its own (Grid.swift's sharedInterval; None: the first chart's),
    /// and the charts (0-based) with their own (ownInterval). The core keeps the rules (`control::pane_intervals`).
    pub shared: Option<String>,
    pub own: Vec<usize>,
    /// The watchlist sidebar shown (show_watchlist), saved with the grid.
    pub show_watchlist: bool,
}

impl Default for Grid {
    fn default() -> Self {
        let preset = GridPreset::single();
        let shares = GridShares::even(&preset);
        Grid { preset, cells: vec![Session::new(false)], active: 0, sync: GridSync::default(), frames: vec![], layouts: load_layouts(), pointer: None, shares, size: (0.0, 0.0), dragging: None, shared: None, own: vec![], show_watchlist: true }
    }
}

fn layouts_path() -> std::path::PathBuf {
    crate::config_dir().join("layouts.json")
}

fn load_layouts() -> LayoutFile {
    LayoutFile::parse(&crate::user_read(layouts_path()).unwrap_or_default())
}

fn save_layouts(f: &LayoutFile) {
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(layouts_path(), serde_json::to_string_pretty(&f.to_json()).unwrap_or_default());
    crate::undo::changed();
}

/// Which chart a point of the area is in, and the point in that chart's own coordinates.
pub fn cell_at(st: &crate::State, x: f64, y: f64) -> Option<(usize, f64, f64)> {
    if st.grid.frames.len() <= 1 {
        return Some((0, x, y));
    }
    st.grid.frames.iter().position(|f| x >= f.0 && x < f.0 + f.2 && y >= f.1 && y < f.1 + f.3).map(|i| {
        let f = st.grid.frames[i];
        (i, x - f.0, y - f.1)
    })
}

/// The point in the active chart's coordinates.
pub fn local(st: &crate::State, x: f64, y: f64) -> (f64, f64) {
    match st.grid.frames.get(st.grid.active) {
        Some(f) if st.grid.frames.len() > 1 => (x - f.0, y - f.1),
        _ => (x, y),
    }
}

/// Shows the crosshair in the chart under the pointer (`None`: in none).
pub fn hover(st: &mut crate::State, at: Option<(f64, f64)>) {
    st.grid.pointer = at;
    let hit = at.and_then(|(x, y)| cell_at(st, x, y));
    let a = st.grid.active;
    st.s.chart.hover = hit.filter(|h| h.0 == a).map(|h| (h.1, h.2));
    for (i, c) in st.grid.cells.iter_mut().enumerate() {
        if i != a {
            c.chart.hover = hit.filter(|h| h.0 == i).map(|h| (h.1, h.2));
        }
    }
}

/// The divider under a point of the area (several charts only).
pub fn divider_at(st: &crate::State, x: f64, y: f64) -> Option<GridDivider> {
    let (w, h) = st.grid.size;
    st.grid.preset.divider_at(w, h, GAP, &st.grid.shares, x, y, GAP / 2.0 + 3.0)
}

/// The resize cursor over a divider.
pub fn set_cursor(area: &gtk::DrawingArea, st: &crate::State, x: f64, y: f64) {
    let name = divider_at(st, x, y).map(|d| if st.grid.preset.divider_is_vertical(d) { "col-resize" } else { "row-resize" });
    area.set_cursor_from_name(name.or(st.grid.dragging.map(|(d, _)| if st.grid.preset.divider_is_vertical(d) { "col-resize" } else { "row-resize" })));
}

/// A drag that starts on a divider moves it (true: the drag is the divider's).
pub fn divider_begin(state: &Shared, x: f64, y: f64) -> bool {
    let mut st = state.borrow_mut();
    let d = divider_at(&st, x, y);
    st.grid.dragging = d.map(|d| (d, 0.0));
    d.is_some()
}

pub fn divider_update(state: &Shared, ui: &Rc<Ui>, dx: f64, dy: f64) -> bool {
    let mut st = state.borrow_mut();
    let Some((d, last)) = st.grid.dragging else { return false };
    let along = if st.grid.preset.divider_is_vertical(d) { dx } else { dy };
    let (w, h) = st.grid.size;
    st.grid.shares = st.grid.preset.drag_divider(&st.grid.shares, d, along - last, w, h, GAP);
    st.grid.dragging = Some((d, along));
    drop(st);
    ui.area.queue_draw();
    true
}

pub fn divider_end(state: &Shared) -> bool {
    if state.borrow_mut().grid.dragging.take().is_none() {
        return false;
    }
    save_window(state);
    true
}

/// A double-click on a divider evens out its row (or the rows).
pub fn divider_even(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64) -> bool {
    let mut st = state.borrow_mut();
    let Some(d) = divider_at(&st, x, y) else { return false };
    let p = st.grid.preset.clone();
    st.grid.shares.even_out(&p, d);
    drop(st);
    save_window(state);
    ui.area.queue_draw();
    true
}

/// Draws every chart at its frame; the active one is outlined when there are several. With crosshair sync on, the
/// other charts show a line at the time under the pointer (ChartView.syncTime).
pub fn paint(st: &mut crate::State, cr: &cairo::Context, w: f64, h: f64) {
    let n = st.grid.preset.count();
    st.grid.size = (w, h);
    st.grid.shares = st.grid.shares.fit(&st.grid.preset);
    st.grid.frames = st.grid.preset.frames(w, h, if n > 1 { GAP } else { 0.0 }, &st.grid.shares.outer, &st.grid.shares.inner);
    let active = st.grid.active;
    let dark = adw::StyleManager::default().is_dark();
    {
        let src = (0..n).find(|&i| if i == active { st.s.chart.hover.is_some() } else { st.grid.cells[i].chart.hover.is_some() });
        let t = src.filter(|_| n > 1 && st.grid.sync.crosshair).and_then(|i| {
            let f = st.grid.frames[i];
            let s = if i == active { &st.s } else { &st.grid.cells[i] };
            s.chart.hover_time(f.2, f.3)
        });
        for i in 0..n {
            let s = if i == active { &mut st.s } else { &mut st.grid.cells[i] };
            s.chart.sync_time = if Some(i) == src { None } else { t };
        }
    }
    // Time-range sync: the others show the dates the active chart (the one scrolled or zoomed) shows.
    if n > 1 && st.grid.sync.time {
        let r = st.s.command(&json!({"cmd": "viewTimes"}));
        if r["start"].is_f64() {
            for i in (0..n).filter(|&i| i != active) {
                st.grid.cells[i].command(&json!({"cmd": "showTimes", "start": r["start"], "end": r["end"]}));
            }
        }
    }
    for i in 0..n {
        let f = st.grid.frames[i];
        let s = if i == active { &mut st.s } else { &mut st.grid.cells[i] };
        let _ = cr.save();
        cr.translate(f.0, f.1);
        cr.rectangle(0.0, 0.0, f.2, f.3);
        cr.clip();
        // The symbol's live quote from the stream (the extended-hours price line on daily and longer charts).
        chartizer_ffi::live_quote(s);
        let ops = s.render(f.2, f.3);
        paint::paint(cr, &ops);
        // The other charts' legends (the active one's is the label over the area).
        if i != active {
            cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            cr.set_font_size(12.0);
            let c = if dark { 0.85 } else { 0.15 };
            cr.set_source_rgba(c, c, c, 1.0);
            // Within its own chart, left of the price axis (ellipsized), and right of the drawing strip in the
            // area's left column below the top row.
            let x = legend_left(f);
            cr.move_to(x, 20.0);
            let _ = cr.show_text(&fit_text(cr, &s.legend(), f.2 - x - chartizer_core::chart::AXIS_WIDTH));
            source_tag(cr, s, f, dark);
        }
        let _ = cr.restore();
    }
    if n > 1 {
        // The dividers: a hairline through each gap.
        let c = if dark { 1.0 } else { 0.0 };
        cr.set_source_rgba(c, c, c, 0.18);
        cr.set_line_width(1.0);
        for (i, f) in st.grid.frames.iter().enumerate() {
            for g in &st.grid.frames[i + 1..] {
                if (g.0 - (f.0 + f.2 + GAP)).abs() < 0.5 && g.1 < f.1 + f.3 && f.1 < g.1 + g.3 {
                    let x = (f.0 + f.2 + GAP / 2.0).round() + 0.5;
                    cr.move_to(x, f.1.max(g.1));
                    cr.line_to(x, (f.1 + f.3).min(g.1 + g.3));
                }
                if (g.1 - (f.1 + f.3 + GAP)).abs() < 0.5 && g.0 < f.0 + f.2 && f.0 < g.0 + g.2 {
                    let y = (f.1 + f.3 + GAP / 2.0).round() + 0.5;
                    cr.move_to(f.0.max(g.0), y);
                    cr.line_to((f.0 + f.2).min(g.0 + g.2), y);
                }
            }
        }
        let _ = cr.stroke();
        let f = st.grid.frames[active];
        // Adwaita's blue accent.
        cr.set_source_rgba(0.208, 0.518, 0.894, 0.9);
        cr.set_line_width(2.0);
        cr.rectangle(f.0 + 1.0, f.1 + 1.0, f.2 - 2.0, f.3 - 2.0);
        let _ = cr.stroke();
    }
}

/// A grid's other charts' source labels, where the active one's sits (feeds::chart_source_label): bottom left of the
/// price chart, above any indicator pane, the time axis and the lowest row of event bubbles, clear of the drawing strip at the area's left edge;
/// a capsule like the active one's. The text is the core's rule for the chart's own symbol (feeds::cell_source_label:
/// what the core already knows, no request).
fn source_tag(cr: &cairo::Context, s: &Session, f: (f64, f64, f64, f64), dark: bool) {
    let Some(text) = crate::feeds::cell_source_label(&s.symbol) else { return };
    cr.set_font_size(11.0);
    let Ok(ext) = cr.text_extents(&text) else { return };
    let (h, left) = (20.0, if f.0 < 1.0 { 60.0 } else { 10.0 });
    let w = (ext.x_advance() + 20.0).min((f.2 - left - 10.0).max(0.0));
    let y = f.3 - s.chart.source_label_bottom(f.2, f.3) - h;
    if w < 30.0 || y < 0.0 {
        return;
    }
    let bg = if dark { 0.16 } else { 0.98 };
    cr.new_sub_path();
    cr.arc(left + w - h / 2.0, y + h / 2.0, h / 2.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    cr.arc(left + h / 2.0, y + h / 2.0, h / 2.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
    cr.set_source_rgba(bg, bg, bg, 0.85);
    let _ = cr.fill();
    let c = if dark { 0.85 } else { 0.15 };
    cr.set_source_rgba(c, c, c, 0.7);
    let _ = cr.save();
    cr.rectangle(left + 10.0, y, w - 20.0, h);
    cr.clip();
    cr.move_to(left + 10.0, y + 14.0);
    let _ = cr.show_text(&text);
    let _ = cr.restore();
}

/// Where a chart's legend starts in its cell: 10 in, or clear of the drawing strip (vertically centred at the area's
/// left edge) for a chart in the left column below the top row.
pub fn legend_left(f: (f64, f64, f64, f64)) -> f64 {
    if f.0 < 1.0 && f.1 > 1.0 { 60.0 } else { 10.0 }
}

/// `text` cut to `max` points wide with an ellipsis (a grid cell's legend stays within its chart).
pub fn fit_text(cr: &cairo::Context, text: &str, max: f64) -> String {
    let width = |t: &str| cr.text_extents(t).map(|e| e.x_advance()).unwrap_or(0.0);
    if max <= 0.0 {
        return String::new();
    }
    if width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&t) <= max { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 { String::new() } else { chars[..lo].iter().collect::<String>().trim_end().to_string() + "…" }
}

/// The active chart's legend margins (start, end, top): within its cell, left of the price axis (its label
/// ellipsizes), clear of the drawing strip.
pub fn legend_margins(st: &crate::State) -> (i32, i32, i32) {
    let (w, h) = st.grid.size;
    let f = st.grid.frames.get(st.grid.active).copied().filter(|_| st.grid.frames.len() > 1).unwrap_or((0.0, 0.0, w, h));
    // At the price chart's top, below any indicator pane moved above it (as on the Mac), and then clear of the
    // drawing strip as a lower cell's legend is.
    let top = f.1 + st.s.chart.plot_rect(f.2, f.3).y.max(0.0);
    let start = (f.0 + legend_left((f.0, top, f.2, f.3)) - 10.0).max(0.0) as i32;
    let end = ((w - (f.0 + f.2)).max(0.0) + chartizer_core::chart::AXIS_WIDTH) as i32;
    (start, end, top as i32)
}

/// Puts the active chart's legend where `legend_margins` says; from the draw, on the next idle and only when they
/// changed (a resize, a divider drag, another active chart).
pub fn place_legend(st: &crate::State, legend_box: &gtk::Box) {
    let m = legend_margins(st);
    if (legend_box.margin_start(), legend_box.margin_end(), legend_box.margin_top()) == m {
        return;
    }
    let b = legend_box.clone();
    gtk::glib::idle_add_local_once(move || {
        b.set_margin_start(m.0);
        b.set_margin_end(m.1);
        b.set_margin_top(m.2);
    });
}

/// Puts the legend and compare chips over the active chart, and the header controls in step with it.
pub fn sync_ui(state: &Shared, ui: &Rc<Ui>) {
    let kind = state.borrow().s.chart.style.kind;
    place_legend(&state.borrow(), &ui.legend_box);
    crate::legend::refresh(state, ui);
    crate::toolbar::refresh(state, ui);
    crate::timeframes::refresh(state, ui);
    crate::scale::refresh(state, ui);
    ui.syncing.set(true);
    if let Some(i) = ChartType::ALL.iter().position(|x| *x == kind) {
        ui.type_drop.set_selected(i as u32);
    }
    ui.syncing.set(false);
    compare::refresh(state, ui);
    crate::feeds::sync(state);
    if let Some(f) = ui.refresh_tools.borrow().as_ref() {
        f();
    }
    if let Some(f) = ui.refresh_studies.borrow().as_ref() {
        f();
    }
    ui.area.queue_draw();
}

/// Makes chart `i` the active one.
pub fn activate(state: &Shared, ui: &Rc<Ui>, i: usize) {
    {
        let mut st = state.borrow_mut();
        let a = st.grid.active;
        if i == a || i >= st.grid.cells.len() {
            return;
        }
        let st = &mut *st;
        st.s.chart.hover = None;
        std::mem::swap(&mut st.s, &mut st.grid.cells[a]);
        std::mem::swap(&mut st.s, &mut st.grid.cells[i]);
        st.grid.active = i;
    }
    sync_ui(state, ui);
}

/// Loads chart `i`'s bars (the active chart goes through `load`).
pub fn load_cell(state: &Shared, ui: &Rc<Ui>, i: usize) {
    if i == state.borrow().grid.active {
        load(state, ui);
        return;
    }
    let eth = state.borrow().s.prefs.extended_hours;
    let (symbol, interval, need_events) = {
        let st = state.borrow();
        let s = &st.grid.cells[i];
        (s.symbol.clone(), s.interval, s.events_symbol != s.symbol)
    };
    let demo = env("CHARTIZER_DEMO").is_some();
    let (state, ui) = (state.clone(), ui.clone());
    glib::spawn_future_local(async move {
        let (s2, seed) = (symbol.clone(), 42 + i as u64);
        // Its earnings and dividends too, when the symbol is new to it.
        // The events load beside the bars and are shown when they arrive: they never hold the chart back.
        if !demo && need_events {
            let (state, ui, symbol, s3) = (state.clone(), ui.clone(), symbol.clone(), symbol.clone());
            glib::spawn_future_local(async move {
                let evs = crate::ci::blocking(move || chartizer_data::events(&s3)).await.unwrap_or_default();
                let mut guard = state.borrow_mut();
                let st = &mut *guard;
                let a = st.grid.active;
                let Some(s) = (if i == a { Some(&mut st.s) } else { st.grid.cells.get_mut(i) }) else { return };
                if s.symbol == symbol {
                    s.set_events(&symbol, evs, None);
                    drop(guard);
                    ui.area.queue_draw();
                }
            });
        }
        let r = crate::ci::blocking(move || if demo { Ok(demo_bars(600, seed, interval)) } else { chartizer_data::bars(&s2, interval, eth) }).await;
        let mut guard = state.borrow_mut();
        let st = &mut *guard;
        let a = st.grid.active;
        let Some(s) = (if i == a { Some(&mut st.s) } else { st.grid.cells.get_mut(i) }) else { return };
        if s.symbol != symbol || s.interval != interval {
            return;
        }
        let mut loaded = false;
        if let Ok(Ok(bars)) = r {
            if !bars.is_empty() {
                loaded = true;
                let missing = s.missing_compares();
                s.set_bars(bars);
                crate::zoom::restore(s, i);
                for (k, c) in missing.into_iter().enumerate() {
                    let b = if demo { Ok(demo_bars(600, 43 + k as u64, interval)) } else { chartizer_data::bars(&c, interval, eth) };
                    if let Ok(b) = b {
                        s.set_compare_bars(&c, b);
                    }
                }
            }
        }
        drop(guard);
        ui.area.queue_draw();
        if loaded {
            crate::extras::load(&state, &ui, i);
        }
    });
}

/// Changes the grid: new charts copy the active one's setup and symbol (as setPreset).
pub fn set_preset(state: &Shared, ui: &Rc<Ui>, p: GridPreset) {
    let added = {
        let mut st = state.borrow_mut();
        let n = p.count();
        let model = st.s.capture_layout("", true);
        let dark = adw::StyleManager::default().is_dark();
        let old = st.grid.cells.len();
        while st.grid.cells.len() < n {
            let mut s = Session::new(dark);
            s.apply_prefs(&st.s.prefs.to_json());
            s.apply_layout(&model);
            st.grid.cells.push(s);
        }
        if st.grid.active >= n {
            let a = st.grid.active;
            let st = &mut *st;
            std::mem::swap(&mut st.s, &mut st.grid.cells[a]);
            std::mem::swap(&mut st.s, &mut st.grid.cells[n - 1]);
            st.grid.active = n - 1;
        }
        st.grid.cells.truncate(n);
        st.grid.own.retain(|k| *k < n);
        st.grid.shares = GridShares::even(&p);
        st.grid.preset = p;
        old..n
    };
    for i in added {
        load_cell(state, ui, i);
    }
    save_window(state);
    ui.area.queue_draw();
    glib::idle_add_local_once({
        let (state, ui) = (state.clone(), ui.clone());
        move || sync_ui(&state, &ui)
    });
}

/// Applies a symbol or timeframe change of the active chart to the others, when the grid follows it. The timeframe
/// goes through the core's rules (Grid.swift's syncIntervalToGrid): one chart or "same timeframe" sync make it the
/// shared one, else the active chart has its own unless it matches.
pub fn follow(state: &Shared, ui: &Rc<Ui>) {
    let iv = state.borrow().s.interval.name().to_string();
    let (sync, a) = {
        let st = state.borrow();
        (st.grid.sync.interval, st.grid.active)
    };
    let mut todo = plan_intervals(state, json!({"op": "active", "active": a, "sync": sync, "interval": iv}));
    {
        let mut st = state.borrow_mut();
        let st = &mut *st;
        let (sym, sync) = (st.s.symbol.clone(), st.grid.sync);
        for (i, c) in st.grid.cells.iter_mut().enumerate() {
            if i != st.grid.active && sync.symbol && c.symbol != sym {
                c.symbol = sym.clone();
                if !todo.contains(&i) {
                    todo.push(i);
                }
            }
        }
    }
    for i in todo {
        if i != a {
            load_cell(state, ui, i);
        }
    }
}

/// Each chart's timeframe, the active one's from the live chart.
fn intervals(st: &crate::State) -> Vec<String> {
    (0..st.grid.cells.len()).map(|i| if i == st.grid.active { st.s.interval } else { st.grid.cells[i].interval }.name().to_string()).collect()
}

/// The grid's shared timeframe and the charts with their own (`control::pane_intervals`'s answer for this grid).
pub fn interval_state(st: &crate::State) -> Value {
    let q = json!({"intervals": intervals(st), "own": st.grid.own, "shared": st.grid.shared});
    chartizer_ffi::control::pane_intervals(&q).unwrap_or(Value::Null)
}

/// Runs one of `control::pane_intervals`' ops on this grid and keeps the answer: the charts' new timeframes (the
/// active one's too), the shared one and the overrides. Answers the charts whose timeframe changed (the shell
/// reloads them); an error for a bad chart or timeframe.
pub fn plan_intervals(state: &Shared, op: Value) -> Vec<usize> {
    try_plan_intervals(state, op).unwrap_or_default()
}

pub fn try_plan_intervals(state: &Shared, mut op: Value) -> Result<Vec<usize>, String> {
    let mut st = state.borrow_mut();
    let st = &mut *st;
    let before = intervals(st);
    op["intervals"] = json!(before);
    op["own"] = json!(st.grid.own);
    op["shared"] = json!(st.grid.shared);
    let r = chartizer_ffi::control::pane_intervals(&op)?;
    let after: Vec<String> = r["intervals"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
    st.grid.own = r["own"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect()).unwrap_or_default();
    st.grid.shared = r["shared"].as_str().map(String::from);
    let mut changed = vec![];
    for (i, (b, a)) in before.iter().zip(&after).enumerate() {
        if b != a {
            if let Some(iv) = chartizer_ffi::control::parse_interval(a) {
                if i == st.grid.active {
                    st.s.interval = iv;
                } else {
                    st.grid.cells[i].interval = iv;
                }
                changed.push(i);
            }
        }
    }
    Ok(changed)
}

/// The window's grid as a GridSnapshot (Grid.swift), every chart's setup with its symbol.
pub(crate) fn snapshot(st: &crate::State) -> Value {
    let cells: Vec<Value> = (0..st.grid.cells.len())
        .map(|i| if i == st.grid.active { st.s.capture_layout("", true) } else { st.grid.cells[i].capture_layout("", true) })
        .collect();
    let mut v = json!({
        "preset": st.grid.preset.to_json(),
        "cells": cells,
        "active": st.grid.active,
        "sync": st.grid.sync.to_json(),
        "showWatchlist": st.grid.show_watchlist,
    });
    if let Some(s) = &st.grid.shared {
        v["sharedInterval"] = json!(s);
    }
    if !st.grid.own.is_empty() {
        v["ownInterval"] = json!(st.grid.own);
    }
    st.grid.shares.fit(&st.grid.preset).write(&mut v);
    v
}

/// windows.json-like local state: this window's grid, so it comes back next time.
/// The first window comes back with its tabs: the first tab's grid, and the other tabs' grids in tab-bar order
/// ("tabs"); other windows are for this run.
pub fn save_window(state: &Shared) {
    if RESTORING.with(|r| r.get()) {
        return;
    }
    let Some((main, main_ui)) = crate::windows::get(1) else { return };
    let Some((_, ui)) = crate::windows::get(crate::windows::number(state)) else { return };
    if ui.tabs != main_ui.tabs {
        return;
    }
    let mut v = snapshot(&main.borrow());
    let tabs: Vec<Value> = crate::windows::tabs_of(&main_ui).iter().filter(|(s, _)| !Rc::ptr_eq(s, &main)).map(|(s, _)| snapshot(&s.borrow())).collect();
    if !tabs.is_empty() {
        v["tabs"] = json!(tabs);
    }
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("grid.json"), v.to_string());
}

thread_local! {
    static RESTORING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The first window's other tabs, as saved last time.
pub fn restore_tabs(state: &Shared, ui: &Rc<Ui>) {
    let Some(g) = crate::user_read(crate::config_dir().join("grid.json")).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return };
    let tabs = g["tabs"].as_array().cloned().unwrap_or_default();
    if tabs.is_empty() {
        return;
    }
    RESTORING.with(|r| r.set(true));
    let mut last = ui.clone();
    for t in &tabs {
        let (s2, u2) = crate::windows::open_tab(state, &last);
        apply_snapshot(&s2, &u2, t, false);
        last = u2;
    }
    RESTORING.with(|r| r.set(false));
    crate::windows::select(ui);
}

/// Restores a GridSnapshot: its charts, with their symbols unless `keep_symbols`.
pub fn apply_snapshot(state: &Shared, ui: &Rc<Ui>, g: &Value, keep_symbols: bool) {
    let Some(p) = GridPreset::from_json(&g["preset"]) else { return };
    let cells = g["cells"].as_array().cloned().unwrap_or_default();
    {
        let mut st = state.borrow_mut();
        let st = &mut *st;
        let dark = adw::StyleManager::default().is_dark();
        // Back to one slot layout: the active chart in its place.
        let a = st.grid.active;
        std::mem::swap(&mut st.s, &mut st.grid.cells[a]);
        let mut old = std::mem::take(&mut st.grid.cells);
        let mut next = vec![];
        for i in 0..p.count() {
            let mut s = if i < old.len() { std::mem::replace(&mut old[i], Session::new(dark)) } else { Session::new(dark) };
            s.apply_prefs(&st.s.prefs.to_json());
            if let Some(l) = cells.get(i) {
                let mut l = l.clone();
                if keep_symbols && i < old.len() {
                    l.as_object_mut().map(|o| o.remove("symbol"));
                }
                let sym = s.symbol.clone();
                s.apply_layout(&l);
                if s.symbol != sym {
                    s.chart.bars.clear();
                }
            }
            next.push(s);
        }
        st.grid.cells = next;
        st.grid.shares = GridShares::from_json(&p, g);
        st.grid.preset = p;
        st.grid.sync = GridSync::from_json(&g["sync"]);
        st.grid.shared = g["sharedInterval"].as_str().map(String::from);
        st.grid.own = g["ownInterval"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).filter(|k| *k < st.grid.cells.len()).collect()).unwrap_or_default();
        let a = g["active"].as_u64().unwrap_or(0) as usize;
        st.grid.active = a.min(st.grid.cells.len() - 1);
        let a = st.grid.active;
        std::mem::swap(&mut st.s, &mut st.grid.cells[a]);
    }
    let n = state.borrow().grid.cells.len();
    for i in 0..n {
        load_cell(state, ui, i);
    }
    save_window(state);
    sync_ui(state, ui);
}

/// Restores the grid saved last time (or CHARTIZER_GRID=RxC, a debug hook).
pub fn restore(state: &Shared, ui: &Rc<Ui>) {
    if let Some(p) = env("CHARTIZER_GRID").and_then(|g| GridPreset::parse(&g)) {
        set_preset(state, ui, p);
        // Different symbols in each chart, from the watchlist, for screenshots.
        let syms: Vec<String> = state.borrow().lists.current().symbols.iter().filter(|s| !s.starts_with("###")).cloned().collect();
        let n = state.borrow().grid.cells.len();
        for i in 1..n {
            if let Some(s) = syms.get(i) {
                state.borrow_mut().grid.cells[i].symbol = s.clone();
                load_cell(state, ui, i);
            }
        }
        // CHARTIZER_GRID_SIZES="0.7,0.3;0.3,0.7": the rows' shares, then each row's cells' (dragged dividers).
        if let Some(t) = env("CHARTIZER_GRID_SIZES") {
            let mut st = state.borrow_mut();
            let p = st.grid.preset.clone();
            if let Some(s) = GridShares::parse(&p, &t) {
                st.grid.shares = s;
            }
        }
        return;
    }
    if let Some(g) = crate::user_read(crate::config_dir().join("grid.json")).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        if g["cells"].as_array().map(|c| c.len()).unwrap_or(0) > 1 {
            apply_snapshot(state, ui, &g, false);
        }
        if g["showWatchlist"] == false {
            state.borrow_mut().grid.show_watchlist = false;
            ui.split.set_show_sidebar(false);
        }
    }
    restore_tabs(state, ui);
}

/// The grid button's popover: presets by number of charts, and what the charts follow.
pub fn grid_button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let flow = gtk::Grid::builder().row_spacing(4).column_spacing(4).build();
    for (row, (n, presets)) in GridPreset::presets().into_iter().enumerate() {
        flow.attach(&gtk::Label::builder().label(n.to_string()).css_classes(["dim-label"]).width_chars(3).build(), 0, row as i32, 1, 1);
        for (col, p) in presets.into_iter().enumerate() {
            let b = gtk::Button::builder().child(&preset_icon(&p)).tooltip_text(p.name()).css_classes(["flat"]).build();
            let (state, ui, pop) = (state.clone(), ui.clone(), pop.clone());
            b.connect_clicked(move |_| {
                pop.popdown();
                set_preset(&state, &ui, p.clone());
            });
            flow.attach(&b, col as i32 + 1, row as i32, 1, 1);
        }
    }
    body.append(&flow);
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    // What the charts follow, the core's toggles (menus.rs `grid_sync`).
    body.append(&gtk::Label::builder().label(chartizer_core::menus::GRID_SYNC_TITLE).xalign(0.0).css_classes(["heading"]).build());
    let checks: Rc<std::cell::RefCell<Vec<(String, gtk::CheckButton)>>> = Rc::default();
    for it in { let y = state.borrow().grid.sync; chartizer_core::menus::grid_sync(&json!({"symbol": y.symbol, "interval": y.interval, "crosshair": y.crosshair, "time": y.time})) }.as_array().cloned().unwrap_or_default() {
        let key = it["id"].as_str().unwrap_or("").trim_start_matches("sync:").to_string();
        let c = gtk::CheckButton::builder().label(it["label"].as_str().unwrap_or("")).active(it["checked"] == true).tooltip_text(it["help"].as_str().unwrap_or("")).build();
        checks.borrow_mut().push((key.clone(), c.clone()));
        let (state, ui) = (state.clone(), ui.clone());
        c.connect_toggled(move |c| {
            {
                let mut st = state.borrow_mut();
                let on = c.is_active();
                match key.as_str() {
                    "symbol" => st.grid.sync.symbol = on,
                    "interval" => st.grid.sync.interval = on,
                    "crosshair" => st.grid.sync.crosshair = on,
                    _ => st.grid.sync.time = on,
                }
            }
            follow(&state, &ui);
            save_window(&state);
            ui.area.queue_draw();
        });
        body.append(&c);
    }
    {
        // An agent may have changed what the charts follow (set_chart_sync): the checks show it when the menu opens.
        let state = state.clone();
        pop.connect_show(move |_| {
            let y = state.borrow().grid.sync;
            for (key, c) in checks.borrow().iter() {
                let on = match key.as_str() {
                    "symbol" => y.symbol,
                    "interval" => y.interval,
                    "crosshair" => y.crosshair,
                    _ => y.time,
                };
                if c.is_active() != on {
                    c.set_active(on);
                }
            }
        });
    }
    gtk::MenuButton::builder().icon_name("view-grid-symbolic").popover(&pop).tooltip_text("Charts in the window").build()
}

/// A small drawing of a preset's cells.
fn preset_icon(p: &GridPreset) -> gtk::DrawingArea {
    let p = p.clone();
    let a = gtk::DrawingArea::builder().content_width(28).content_height(20).build();
    a.set_draw_func(move |a, cr, w, h| {
        let c = a.color();
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.85);
        cr.set_line_width(1.2);
        for f in p.frames(w as f64 - 2.0, h as f64 - 2.0, 2.0, &[], &[]) {
            cr.rectangle(f.0 + 1.5, f.1 + 1.5, f.2 - 1.0, f.3 - 1.0);
        }
        let _ = cr.stroke();
    });
    a
}

/// The Layouts menu (the core's, menus.rs `layouts`): switch, save, save as, rename, revert, delete, include the symbol and compares.
pub fn layout_button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    // One menu, refilled in place when it opens (a new model would replace the popover as it opens).
    let menu = gio::Menu::new();
    let b = gtk::MenuButton::builder().child(&ui.bar.labelled(&crate::toolbar::icon("layout"), "Layout", 2)).always_show_arrow(true).tooltip_text("Saved layouts").menu_model(&menu).build();
    let rebuild: Rc<dyn Fn()> = {
        let (state, ui2) = (state.clone(), ui.clone());
        Rc::new(move || {
            let st = state.borrow();
            menu.remove_all();
            // The core's Layouts menu (menus.rs `layouts`), the same items on every platform.
            let mut m = st.grid.layouts.menu();
            let current = m["current"].as_str().unwrap_or("").to_string();
            if let Some(a) = ui2.actions.lookup_action("layout-select").and_downcast::<gio::SimpleAction>() {
                a.set_state(&current.to_variant());
            }
            if let Some(a) = ui2.actions.lookup_action("layout-include-symbol").and_downcast::<gio::SimpleAction>() {
                a.set_state(&st.grid.layouts.include_symbol.to_variant());
            }
            m["modified"] = json!(!same_setup(&st.s.capture_layout("", false), &current_layout(&st)));
            let items = chartizer_core::menus::layouts(&m);
            let built = crate::lists::core_menu(&items, &layout_target);
            for i in 0..built.n_items() {
                if let Some(sec) = built.item_link(i, gio::MENU_LINK_SECTION) {
                    menu.append_section(None, &sec);
                }
            }
        })
    };
    rebuild();
    {
        let rebuild = rebuild.clone();
        b.connect_notify_local(Some("active"), move |b, _| {
            if b.is_active() {
                rebuild();
            }
        });
    }
    let win = &ui.actions;
    let edit = {
        let (state, rebuild) = (state.clone(), rebuild.clone());
        Rc::new(move |op: Value| {
            let mut st = state.borrow_mut();
            if st.grid.layouts.apply(&op) {
                save_layouts(&st.grid.layouts);
            }
            drop(st);
            rebuild();
        })
    };
    let action = |name: &str, f: Box<dyn Fn(Option<&glib::Variant>)>, ty: Option<&glib::VariantTy>| {
        let a = gio::SimpleAction::new(name, ty);
        a.connect_activate(move |_, v| f(v));
        win.add_action(&a);
    };
    {
        let (state, ui, edit) = (state.clone(), ui.clone(), edit.clone());
        // Stateful: the menu marks the current layout (its rebuild keeps the state).
        let a = gio::SimpleAction::new_stateful("layout-select", Some(glib::VariantTy::STRING), &"".to_variant());
        a.connect_activate(move |_, v| {
            let Some(id) = v.and_then(|v| v.get::<String>()) else { return };
            let l = if id == DEFAULT_LAYOUT_ID { default_layout() } else { state.borrow().grid.layouts.get(&id).cloned().unwrap_or(Value::Null) };
            edit(json!({"op":"select","id":id}));
            apply_layout(&state, &ui, &l);
        });
        win.add_action(&a);
    }
    {
        let (state, edit) = (state.clone(), edit.clone());
        action("layout-save", Box::new(move |_| {
            let (id, l) = {
                let st = state.borrow();
                (st.grid.layouts.current_id(), capture(&st, "", st.grid.layouts.include_symbol))
            };
            edit(json!({"op":"save","id":id,"layout":l}));
        }), None);
    }
    {
        let (state, ui, edit) = (state.clone(), ui.clone(), edit.clone());
        action("layout-save-as", Box::new(move |_| {
            let (state, edit) = (state.clone(), edit.clone());
            crate::lists::ask_name(&ui, "Save Layout As", "", move |name| {
                let l = {
                    let st = state.borrow();
                    capture(&st, &name, st.grid.layouts.include_symbol)
                };
                edit(json!({"op":"saveAs","layout":l}));
            });
        }), None);
    }
    {
        let (state, ui, edit) = (state.clone(), ui.clone(), edit.clone());
        action("layout-rename", Box::new(move |_| {
            let (id, name) = {
                let st = state.borrow();
                let id = st.grid.layouts.current_id();
                let name = st.grid.layouts.get(&id).and_then(|l| l["name"].as_str()).unwrap_or("").to_string();
                (id, name)
            };
            let edit = edit.clone();
            crate::lists::ask_name(&ui, "Rename Layout", &name, move |n| edit(json!({"op":"rename","id":id,"name":n})));
        }), None);
    }
    {
        let (state, edit) = (state.clone(), edit.clone());
        let ui = ui.clone();
        action("layout-delete", Box::new(move |_| {
            let (id, items) = {
                let st = state.borrow();
                (st.grid.layouts.current_id(), chartizer_core::menus::layouts(&st.grid.layouts.menu()))
            };
            let confirm = items.as_array().into_iter().flatten().find(|i| i["id"] == "delete").map(|i| i["confirm"].clone()).unwrap_or_default();
            let edit = edit.clone();
            crate::lists::ask_confirm(&ui, &confirm, move || edit(json!({"op":"delete","id":id})));
        }), None);
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        action("layout-revert", Box::new(move |_| {
            let l = current_layout(&state.borrow());
            apply_layout(&state, &ui, &l);
        }), None);
    }
    {
        let include = state.borrow().grid.layouts.include_symbol;
        let a = gio::SimpleAction::new_stateful("layout-include-symbol", None, &include.to_variant());
        let edit = edit.clone();
        a.connect_activate(move |a, _| {
            let on = !a.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
            a.set_state(&on.to_variant());
            edit(json!({"op":"includeSymbol","on":on}));
        });
        win.add_action(&a);
    }
    b
}

/// The Layouts menu's items as the window's actions.
fn layout_target(id: &str) -> Option<(&'static str, String)> {
    Some(match id {
        _ if id.starts_with("layout:") => ("win.layout-select", id[7..].to_string()),
        "save" => ("win.layout-save", String::new()),
        "saveAs" => ("win.layout-save-as", String::new()),
        "rename" => ("win.layout-rename", String::new()),
        "revert" => ("win.layout-revert", String::new()),
        "delete" => ("win.layout-delete", String::new()),
        "includeSymbol" => ("win.layout-include-symbol", String::new()),
        _ => return None,
    })
}

fn default_layout() -> Value {
    let mut l = Session::new(false).capture_layout("Default", false);
    l["id"] = json!(DEFAULT_LAYOUT_ID);
    l
}

fn current_layout(st: &crate::State) -> Value {
    let id = st.grid.layouts.current_id();
    if id == DEFAULT_LAYOUT_ID { default_layout() } else { st.grid.layouts.get(&id).cloned().unwrap_or_else(default_layout) }
}

/// The active chart's setup, with the grid when there are several charts.
fn capture(st: &crate::State, name: &str, include_symbol: bool) -> Value {
    let mut l = st.s.capture_layout(name, include_symbol);
    if st.grid.cells.len() > 1 {
        l["grid"] = snapshot(st);
    }
    l
}

/// Applies a layout: its grid (or back to one chart), then the active chart's setup (Store.applyLayout).
pub fn apply_layout(state: &Shared, ui: &Rc<Ui>, l: &Value) {
    if l.is_null() {
        return;
    }
    if l["grid"].is_object() {
        apply_snapshot(state, ui, &l["grid"], l["symbol"].is_null());
    } else if state.borrow().grid.cells.len() > 1 {
        set_preset(state, ui, GridPreset::single());
    }
    let (sym, iv) = {
        let st = state.borrow();
        (st.s.symbol.clone(), st.s.interval)
    };
    state.borrow_mut().s.apply_layout(l);
    settings::save(state);
    let reload = {
        let st = state.borrow();
        st.s.symbol != sym || st.s.interval != iv || !st.s.missing_compares().is_empty()
    };
    if reload {
        load(state, ui);
    }
    sync_ui(state, ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation 2026-12-16: a grid cell's legend ran into the next cell (grid-2x2.png) and the lower left cell's sat
    /// under the drawing strip. Each legend fits its own chart, left of the price axis, and clears the strip.
    #[test]
    fn cell_legend_fits_its_chart() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 10, 10).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        cr.set_font_size(12.0);
        let long = "SPY  ·  State Street SPDR S&P 500 ETF Trust · NYSEArca  ·  D    O 736.05  H 742.45  L 734.59  C 741.69  +12.23 (+1.68%)";
        let f = (0.0, 405.0, 500.0, 400.0);
        let x = legend_left(f);
        let max = f.2 - x - chartizer_core::chart::AXIS_WIDTH;
        let t = fit_text(&cr, long, max);
        assert!(t.ends_with('…') && t.starts_with("SPY"), "{t}");
        assert!(cr.text_extents(&t).unwrap().x_advance() <= max);
        assert_eq!(fit_text(&cr, "SPY · D", max), "SPY · D", "a short legend is kept whole");
        assert_eq!(fit_text(&cr, long, 0.0), "");
        // Left column below the top row: clear of the strip; elsewhere 10 in.
        assert_eq!(legend_left((0.0, 405.0, 500.0, 400.0)), 60.0);
        assert_eq!(legend_left((0.0, 0.0, 500.0, 400.0)), 10.0);
        assert_eq!(legend_left((505.0, 405.0, 500.0, 400.0)), 10.0);
    }
}
