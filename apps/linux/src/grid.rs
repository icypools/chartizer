//! Several charts in the window and saved layouts: the core's window (window.rs) drawn here. The active chart is `State.s`, the
//! one the header, the watchlist and the drawing tools act on; the others wait in `Grid.cells` (the active slot holds
//! a placeholder) and draw into the same area at their frames. A click, drag or scroll on another chart makes it
//! active.

use crate::{compare, env, load, paint, settings, Shared, Ui};
use adw::prelude::*;
use chartizer_core::layouts::{GridDivider, GridPreset, LayoutFile};
use chartizer_core::session::Session;
use chartizer_core::window::{Done, Window};
use gtk::{cairo, gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

pub const GAP: f64 = 4.0;

pub struct Grid {
    /// The grid's shape, the active chart, what the charts follow (window.rs); `Grid` reads as it.
    pub win: Window,
    pub cells: Vec<Session>,
    pub frames: Vec<(f64, f64, f64, f64)>,
    pub layouts: LayoutFile,
    /// Where the pointer is over the area, for the scroll wheel.
    pub pointer: Option<(f64, f64)>,
    /// The area's size at the last paint, for finding the dividers.
    pub size: (f64, f64),
    /// The drawing tools' box over the area, and the legend's height, at the last paint: legends start clear of the tools.
    pub tools: Option<chartizer_core::chart::Rect>,
    pub legend_h: f64,
    pub legend_w: f64,
    /// The divider being dragged, and how far the drag had gone at the last update.
    pub dragging: Option<(GridDivider, f64)>,
}

impl Default for Grid {
    fn default() -> Self {
        Grid { win: Window::default(), cells: vec![Session::new(false)], frames: vec![], layouts: load_layouts(), pointer: None, size: (0.0, 0.0), tools: None, legend_h: 30.0, legend_w: 0.0, dragging: None }
    }
}

impl std::ops::Deref for Grid {
    type Target = Window;
    fn deref(&self) -> &Window {
        &self.win
    }
}

impl std::ops::DerefMut for Grid {
    fn deref_mut(&mut self) -> &mut Window {
        &mut self.win
    }
}

/// The window and its charts, every one in its place (the active chart is back in its slot meanwhile).
pub fn with_window<T>(st: &mut crate::State, f: impl FnOnce(&mut Window, &mut Vec<Session>) -> T) -> T {
    let g = &mut st.grid;
    std::mem::swap(&mut st.s, &mut g.cells[g.win.active]);
    let r = f(&mut g.win, &mut g.cells);
    std::mem::swap(&mut st.s, &mut g.cells[g.win.active]);
    r
}

fn layouts_path() -> std::path::PathBuf {
    crate::config_dir().join("layouts.json")
}

fn load_layouts() -> LayoutFile {
    LayoutFile::parse(&crate::user_read(layouts_path()).unwrap_or_default())
}

fn save_layouts(f: &LayoutFile) {
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(layouts_path(), f.text());
    crate::undo::changed();
}

/// The marks on the charts with a timeframe of their own: the core's, as shown, and a button for each on its chart.
pub type Pins = Rc<std::cell::RefCell<(Value, Vec<(usize, gtk::Button)>)>>;

/// "win.shared-timeframe" with a chart's place: back to the timeframe the window's charts share.
pub fn install_pins(state: &Shared, ui: &Rc<Ui>) {
    let a = gio::SimpleAction::new("shared-timeframe", Some(glib::VariantTy::STRING));
    let (state, ui2) = (state.clone(), ui.clone());
    a.connect_activate(move |_, v| {
        let Some(k) = v.and_then(|v| v.get::<String>()).and_then(|k| k.parse::<usize>().ok()) else { return };
        // After the click: the button goes with it.
        let (state, ui) = (state.clone(), ui2.clone());
        glib::idle_add_local_once(move || {
            let _ = run(&state, &ui, json!({"op": "interval", "cell": k}));
        });
    });
    ui.actions.add_action(&a);
}

/// The marks as the core has them now.
fn fill_pins(state: &Shared, ui: &Rc<Ui>) {
    let marks = with_window(&mut state.borrow_mut(), |w, cells| if w.preset.count() > 1 { w.marks(cells) } else { json!([]) });
    let mut pins = ui.pins.borrow_mut();
    let Some(over) = ui.area.parent().and_downcast::<gtk::Overlay>().filter(|_| pins.0 != marks) else { return };
    for (_, b) in pins.1.drain(..) {
        over.remove_overlay(&b);
    }
    for (k, m) in marks.as_array().into_iter().flatten().enumerate().filter(|(_, m)| m.is_object()) {
        let face = gtk::Box::builder().spacing(2).build();
        face.append(&gtk::Image::builder().icon_name("view-pin-symbolic").pixel_size(10).build());
        face.append(&gtk::Label::new(m["label"].as_str()));
        let b = gtk::Button::builder().child(&face).tooltip_text(m["tooltip"].as_str().unwrap_or("")).css_classes(["grid-pin", "accent"]).halign(gtk::Align::Start).valign(gtk::Align::End).build();
        b.set_action_name(Some("win.shared-timeframe"));
        b.set_action_target_value(Some(&k.to_string().to_variant()));
        let menu = crate::lists::core_menu(&json!([{"label": m["item"]}]), &|_| Some(("win.shared-timeframe".into(), k.to_string())));
        crate::lists::menu_on(&b, move |b, x, y| crate::lists::popup_menu(b, &menu, x, y));
        over.add_overlay(&b);
        pins.1.push((k, b));
    }
    pins.0 = marks;
    ui.area.queue_draw();
}

/// Keeps each mark at its chart's bottom left; from the draw, on the next idle and only when it moved.
pub fn place_pins(st: &crate::State, pins: &Pins) {
    for (k, b) in &pins.borrow().1 {
        let Some(f) = st.grid.frames.get(*k) else { continue };
        let m = (f.0 as i32 + 6, (st.grid.size.1 - f.1 - f.3) as i32 + 4);
        if (b.margin_start(), b.margin_bottom()) == m {
            continue;
        }
        let b = b.clone();
        glib::idle_add_local_once(move || {
            b.set_margin_start(m.0);
            b.set_margin_bottom(m.1);
        });
    }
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

/// Makes the chart under a point of the area the active one; the point in its coordinates.
pub fn activate_at(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64) -> (f64, f64) {
    let cell = cell_at(&state.borrow(), x, y);
    if let Some((i, _, _)) = cell {
        activate(state, ui, i);
    }
    local(&state.borrow(), x, y)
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

/// The cursor over a divider, the edge between panes or an event bubble.
pub fn set_cursor(area: &gtk::DrawingArea, st: &mut crate::State, x: f64, y: f64) {
    let resize = |d| if st.grid.preset.divider_is_vertical(d) { "col-resize" } else { "row-resize" };
    let name = divider_at(st, x, y).or(st.grid.dragging.map(|d| d.0)).map(resize);
    let (lx, ly) = local(st, x, y);
    area.set_cursor_from_name(name.or_else(|| match st.s.cursor_at(lx, ly) {
        Some("hand") => Some("pointer"),
        Some(_) => Some("row-resize"),
        None => None,
    }));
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
    save_windows();
    true
}

/// A double-click on a divider evens out its row (or the rows).
pub fn divider_even(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64) -> bool {
    let mut st = state.borrow_mut();
    let Some(d) = divider_at(&st, x, y) else { return false };
    let p = st.grid.preset.clone();
    st.grid.shares.even_out(&p, d);
    drop(st);
    save_windows();
    ui.area.queue_draw();
    true
}

/// Draws every chart at its frame; the active one is outlined when there are several. With crosshair sync on, the
/// other charts show a line at the time under the pointer (ChartView.syncTime).
pub fn paint(st: &mut crate::State, area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64) {
    let n = st.grid.preset.count();
    st.grid.size = (w, h);
    st.grid.shares = st.grid.shares.fit(&st.grid.preset);
    st.grid.frames = st.grid.preset.frames(w, h, if n > 1 { GAP } else { 0.0 }, &st.grid.shares.outer, &st.grid.shares.inner);
    let active = st.grid.active;
    let tools = st.grid.tools;
    let dark = adw::StyleManager::default().is_dark();
    // Crosshair and time-range sync, the core's.
    {
        let (crosshair, time) = (st.grid.sync.crosshair, st.grid.sync.time);
        let s = &mut st.s;
        let mut charts: Vec<&mut Session> = st.grid.cells.iter_mut().take(n).collect();
        if active < charts.len() {
            charts[active] = s;
        }
        chartizer_core::session::sync_grid(&mut charts, active, crosshair, time);
    }
    let (left, _, top) = legend_margins(st);
    let legend = chartizer_core::chart::Rect { x: left as f64, y: top as f64, w: st.grid.legend_w, h: st.grid.legend_h };
    for i in 0..n {
        let f = st.grid.frames[i];
        let s = if i == active { &mut st.s } else { &mut st.grid.cells[i] };
        let _ = cr.save();
        cr.translate(f.0, f.1);
        cr.rectangle(0.0, 0.0, f.2, f.3);
        cr.clip();
        // The symbol's live quote from the stream (the extended-hours price line on daily and longer charts).
        chartizer_ffi::live_quote(s);
        if i == active {
            s.chart.label_keepouts = Some(std::iter::once(legend).chain(tools).map(|r| crate::legend::in_chart(r, f)).collect());
        }
        let ops = s.render(f.2, f.3);
        paint::paint(cr, &ops);
        // The other charts' legends (the active one's is the label over the area).
        if i != active {
            crate::legend::paint_lines(cr, s, f, tools, dark);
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
        // The desktop's accent color.
        #[allow(deprecated)]
        let c = area.style_context().lookup_color("accent_color").unwrap_or(area.color());
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.9);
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
    // At the price chart's top, below any indicator pane moved above it (as on the Mac), clear of the drawing tools.
    let top = f.1 + st.s.chart.plot_rect(f.2, f.3).y.max(0.0);
    let start = (f.0 + chartizer_core::legend::inset(st.grid.tools, f.0, 10.0, top, st.grid.legend_h) - 10.0).max(0.0) as i32;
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
    fill_pins(state, ui);
    crate::legend::speak(state, ui);
    place_legend(&state.borrow(), &ui.legend_box);
    crate::legend::refresh(state, ui);
    crate::toolbar::refresh(state, ui);
    crate::timeframes::refresh(state, ui);
    crate::scale::refresh(state, ui);
    crate::style::sync_type(state, ui);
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
    if i == state.borrow().grid.active {
        return;
    }
    state.borrow_mut().s.chart.hover = None;
    let _ = run(state, ui, json!({"op": "activate", "cell": i}));
    crate::load::show_failed(state, ui);
    // Looking at another chart is no change to undo: the next one is measured from this chart as it is.
    crate::undo::rebase(state);
}

/// Runs an edit of the window in the core (`Window::run`), then loads, saves and shows what came of it. Answers a name
/// the edit asks for.
pub fn run(state: &Shared, ui: &Rc<Ui>, op: Value) -> Result<Option<Value>, String> {
    crate::zoom::flush();
    let watchlist = state.borrow().grid.show_watchlist;
    let done = with_window(&mut state.borrow_mut(), |w, cells| w.run(cells, &op))?;
    let shown = state.borrow().grid.show_watchlist;
    if shown != watchlist {
        ui.split.set_show_sidebar(shown);
    }
    show(state, ui, &done);
    save_windows();
    sync_ui(state, ui);
    Ok(done.ask)
}

fn show(state: &Shared, ui: &Rc<Ui>, done: &Done) {
    if let Some(f) = &done.file {
        save_layouts(f);
        state.borrow_mut().grid.layouts = f.clone();
        crate::windows::layouts_changed(state);
    }
    if let Some(p) = &done.prefs {
        crate::prefs::write_keys(p);
        if p["chart.eth"].is_boolean() {
            // Every window's charts take the hours; hidden parts and order are the active chart's.
            crate::prefs::apply_all(state, &json!({"chart.eth": p["chart.eth"]}));
        }
        settings::save(state);
    }
    let a = state.borrow().grid.active;
    for &i in &done.load {
        if i == a {
            settings::save(state);
            load(state, ui);
        } else {
            crate::load::chart(state, ui, i, "");
        }
    }
}

/// The active chart's symbol or timeframe changed: the charts that follow it change too.
pub fn follow(state: &Shared, ui: &Rc<Ui>) {
    let done = with_window(&mut state.borrow_mut(), |w, cells| w.run(cells, &json!({"op": "follow"})));
    if let Ok(done) = done {
        show(state, ui, &done);
        save_windows();
    }
    fill_pins(state, ui);
}

/// The window with every chart's setup, as it is saved.
pub(crate) fn snapshot(state: &Shared) -> Value {
    with_window(&mut state.borrow_mut(), |w, cells| w.snapshot(cells))
}

thread_local! {
    static SAVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Every window and tab with its charts, saved when the change is done, so they open again next time. A closed window is
/// gone from the file; the last one's closing keeps it.
pub fn save_windows() {
    if SAVING.with(|s| s.replace(true)) {
        return;
    }
    glib::idle_add_local_once(|| {
        SAVING.with(|s| s.set(false));
        let all = crate::windows::all();
        if all.is_empty() {
            return;
        }
        let mut out: Vec<Value> = vec![];
        let mut done: Vec<adw::TabView> = vec![];
        for (_, ui) in &all {
            if done.contains(&ui.tabs) {
                continue;
            }
            let (group, tabs) = (done.len().to_string(), crate::windows::tabs_of(ui));
            done.push(ui.tabs.clone());
            for (s, u) in &tabs {
                let mut v = snapshot(s);
                v["id"] = json!(crate::windows::number(s).to_string());
                v["frame"] = json!([0, 0, u.window.default_width(), u.window.default_height()]);
                if tabs.len() > 1 {
                    v["tabGroup"] = json!(group);
                    v["tabShown"] = json!(crate::windows::is_shown(u));
                }
                out.push(v);
            }
        }
        let _ = std::fs::create_dir_all(crate::config_dir());
        crate::user_write(crate::config_dir().join("grid.json"), chartizer_core::saved_windows::text(&out));
    });
}

/// The windows saved last time: the first one's grid in this one, its other tabs, then the other windows with theirs.
fn restore_windows(state: &Shared, ui: &Rc<Ui>) {
    let Some(file) = crate::user_read(crate::config_dir().join("grid.json")) else { return };
    let size = |ui: &Rc<Ui>, v: &Value| {
        if let (Some(w), Some(h), None) = (v["frame"][2].as_i64(), v["frame"][3].as_i64(), env("CHARTIZER_WINDOW_SIZE")) {
            ui.window.set_default_size(w as i32, h as i32);
        }
    };
    let mut front = ui.clone();
    for (g, tabs) in chartizer_core::saved_windows::groups(chartizer_core::saved_windows::parse(&file)).into_iter().enumerate() {
        let mut last: Option<Rc<Ui>> = None;
        let mut shown = None;
        for v in tabs {
            let u = match &last {
                None if g == 0 => {
                    size(ui, &v);
                    let _ = run(state, ui, json!({"op": "start", "snapshot": v}));
                    ui.clone()
                }
                _ => {
                    let (s2, u2) = match &last {
                        Some(l) => crate::windows::open_tab(state, l),
                        None => crate::windows::open(state),
                    };
                    size(&u2, &v);
                    let _ = run(&s2, &u2, json!({"op": "restore", "snapshot": v}));
                    u2
                }
            };
            if v["tabShown"] != false {
                shown = Some(u.clone());
            }
            last = Some(u);
        }
        if let Some(u) = shown {
            u.tabs.set_selected_page(&u.page());
            if g == 0 {
                front = u;
            }
        }
    }
    crate::windows::select(&front);
}

/// Restores the window saved last time, or what a debug hook asks for: CHARTIZER_SYMBOL and CHARTIZER_INTERVAL one chart,
/// CHARTIZER_GRID=RxC a grid.
pub fn restore(state: &Shared, ui: &Rc<Ui>) {
    let (symbol, interval) = (env("CHARTIZER_SYMBOL"), env("CHARTIZER_INTERVAL"));
    let one = symbol.is_some() || interval.is_some();
    if one {
        let cell = json!({"symbol": symbol.unwrap_or_default(), "interval": interval.unwrap_or_default()});
        let _ = run(state, ui, json!({"op": "start", "snapshot": {"cells": [cell]}}));
    }
    if let Some(g) = env("CHARTIZER_GRID") {
        // Different symbols in each chart, from the watchlist, for screenshots; CHARTIZER_GRID_SIZES="0.7,0.3;0.3,0.7"
        // moves the dividers (the rows' shares, then each row's cells').
        let syms: Vec<String> = state.borrow().lists.current().symbols.iter().filter(|s| !chartizer_core::watchlist::is_header(s)).cloned().collect();
        let _ = run(state, ui, json!({"op": "demo", "name": g, "sizes": env("CHARTIZER_GRID_SIZES"), "symbols": syms}));
    } else if !one {
        restore_windows(state, ui);
    }
}

/// The grid button's popover, the core's panel (`Window::panel`), refilled whenever it opens and after each edit.
pub fn grid_button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let face = gtk::Box::builder().spacing(4).build();
    face.append(&gtk::Image::from_icon_name("view-grid-symbolic"));
    face.append(&ui.bar.charts);
    let (state, ui) = (state.clone(), ui.clone());
    pop.connect_show(move |pop| fill_panel(&state, &ui, &body, pop));
    gtk::MenuButton::builder().child(&face).popover(&pop).tooltip_text(crate::w("chartsInWindow")).build()
}

fn fill_panel(state: &Shared, ui: &Rc<Ui>, body: &gtk::Box, pop: &gtk::Popover) {
    while let Some(c) = body.first_child() {
        body.remove(&c);
    }
    let added = json!(state.borrow().s.prefs.custom_intervals);
    let m = with_window(&mut state.borrow_mut(), |w, cells| w.panel(cells, &added));
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let edit: Rc<dyn Fn(Value)> = {
        let (state, ui, body, pop) = (state.clone(), ui.clone(), body.clone(), pop.clone());
        Rc::new(move |op| {
            let _ = run(&state, &ui, op);
            // After the control that asked is done with its own signal.
            let (state, ui, body, pop) = (state.clone(), ui.clone(), body.clone(), pop.clone());
            glib::idle_add_local_once(move || {
                if pop.is_visible() {
                    fill_panel(&state, &ui, &body, &pop);
                }
            });
        })
    };
    let flow = gtk::Grid::builder().row_spacing(4).column_spacing(4).build();
    for (row, r) in m["presets"].as_array().into_iter().flatten().enumerate() {
        flow.attach(&gtk::Label::builder().label(r["count"].to_string()).css_classes(["dim-label"]).width_chars(3).build(), 0, row as i32, 1, 1);
        for (col, p) in r["presets"].as_array().into_iter().flatten().enumerate() {
            let Some(preset) = GridPreset::from_json(&p["preset"]) else { continue };
            let b = gtk::ToggleButton::builder().child(&preset_icon(&preset)).tooltip_text(text(&p["name"])).css_classes(["flat"]).active(p["selected"] == true).build();
            let (edit, to) = (edit.clone(), p["preset"].clone());
            b.connect_clicked(move |_| edit(json!({"op": "preset", "preset": to})));
            flow.attach(&b, col as i32 + 1, row as i32, 1, 1);
        }
    }
    body.append(&flow);
    // Rows and columns of one's own.
    let cu = &m["custom"];
    let line = gtk::Box::builder().spacing(6).build();
    line.append(&gtk::Label::builder().label(text(&cu["label"])).css_classes(["dim-label"]).build());
    let side = |v: &Value, label: &Value| {
        let sp = gtk::SpinButton::with_range(1.0, cu["side"].as_f64().unwrap_or(1.0), 1.0);
        sp.set_value(v.as_f64().unwrap_or(1.0));
        sp.set_tooltip_text(label.as_str());
        line.append(&sp);
        line.append(&gtk::Label::new(label.as_str()));
        sp
    };
    let (rows, cols) = (side(&cu["rows"], &cu["rowsLabel"]), side(&cu["cols"], &cu["colsLabel"]));
    let go = gtk::Button::with_label(&text(&cu["apply"]));
    line.append(&go);
    body.append(&line);
    let many = gtk::Label::builder().label(text(&cu["tooMany"])).xalign(0.0).css_classes(["caption", "error"]).visible(false).build();
    body.append(&many);
    for sp in [&rows, &cols] {
        let (rows, cols, go, many, max) = (rows.clone(), cols.clone(), go.clone(), many.clone(), cu["max"].as_i64().unwrap_or(0) as i32);
        sp.connect_value_changed(move |_| {
            let fits = rows.value_as_int() * cols.value_as_int() <= max;
            go.set_sensitive(fits);
            many.set_visible(!fits);
        });
    }
    {
        let edit = edit.clone();
        go.connect_clicked(move |_| edit(json!({"op": "preset", "preset": GridPreset::custom(rows.value_as_int() as usize, cols.value_as_int() as usize).to_json()})));
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    // What the charts follow.
    body.append(&gtk::Label::builder().label(text(&m["sync"]["title"])).xalign(0.0).css_classes(["heading"]).build());
    for it in m["sync"]["items"].as_array().into_iter().flatten() {
        let key = text(&it["id"]).trim_start_matches("sync:").to_string();
        let c = gtk::CheckButton::builder().label(text(&it["label"])).active(it["checked"] == true).tooltip_text(text(&it["help"])).build();
        let edit = edit.clone();
        c.connect_toggled(move |c| {
            let mut sync = json!({});
            sync[key.as_str()] = json!(c.is_active());
            edit(json!({"op": "sync", "sync": sync}));
        });
        body.append(&c);
    }
    let sh = &m["shared"];
    if sh.is_object() {
        let line = gtk::Box::builder().spacing(8).build();
        line.append(&gtk::Label::builder().label(text(&sh["label"])).css_classes(["dim-label"]).build());
        let options = sh["options"].as_array().cloned().unwrap_or_default();
        let labels: Vec<String> = options.iter().map(|o| text(&o["label"])).collect();
        let d = gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        d.set_selected(options.iter().position(|o| o["id"] == sh["value"]).unwrap_or(0) as u32);
        let e = edit.clone();
        d.connect_selected_notify(move |d| {
            if let Some(o) = options.get(d.selected() as usize) {
                e(json!({"op": "shared", "interval": o["id"]}));
            }
        });
        line.append(&d);
        body.append(&line);
        if let Some(t) = sh["clear"].as_str() {
            let b = gtk::Button::with_label(t);
            let e = edit.clone();
            b.connect_clicked(move |_| e(json!({"op": "clear"})));
            body.append(&b);
        }
    }
    body.append(&gtk::Label::builder().label(text(&m["help"])).wrap(true).xalign(0.0).max_width_chars(44).css_classes(["caption", "dim-label"]).build());
    let b = gtk::Button::builder().label(text(&m["reset"])).halign(gtk::Align::End).build();
    b.connect_clicked(move |_| edit(json!({"op": "reset"})));
    body.append(&b);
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

/// The Layouts menu's items other than the layouts: the window's action and the core's item.
const LAYOUT_ITEMS: [(&str, &str); 5] = [("win.layout-save", "save"), ("win.layout-save-as", "saveAs"), ("win.layout-rename", "rename"), ("win.layout-revert", "revert"), ("win.layout-delete", "delete")];

/// The Layouts menu (the core's, menus.rs `layouts`): switch, save, save as, rename, revert, delete, include the symbol and compares.
pub fn layout_button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    // One menu, refilled in place when it opens (a new model would replace the popover as it opens).
    let menu = gio::Menu::new();
    let b = gtk::MenuButton::builder().child(&ui.bar.labelled(&crate::toolbar::icon("layout"), crate::w("layout"), 2)).always_show_arrow(true).tooltip_text(crate::w("savedLayouts")).menu_model(&menu).build();
    for (action, id) in LAYOUT_ITEMS {
        let a = gio::SimpleAction::new(&action[4..], None);
        let (state, ui2) = (state.clone(), ui.clone());
        a.connect_activate(move |_, _| layout_item(&state, &ui2, id));
        ui.actions.add_action(&a);
    }
    // Stateful: the menu marks the current layout, and whether the symbol is kept.
    let select = gio::SimpleAction::new_stateful("layout-select", Some(glib::VariantTy::STRING), &"".to_variant());
    let symbol = gio::SimpleAction::new_stateful("layout-include-symbol", None, &false.to_variant());
    {
        let (state, ui) = (state.clone(), ui.clone());
        select.connect_activate(move |_, v| {
            if let Some(id) = v.and_then(|v| v.get::<String>()) {
                layout_item(&state, &ui, &format!("layout:{id}"));
            }
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        symbol.connect_activate(move |_, _| layout_item(&state, &ui, "includeSymbol"));
    }
    ui.actions.add_action(&select);
    ui.actions.add_action(&symbol);
    let rebuild = {
        let state = state.clone();
        move || {
            let m = layout_menu(&state);
            menu.remove_all();
            select.set_state(&m["current"].as_str().unwrap_or("").to_variant());
            symbol.set_state(&state.borrow().grid.layouts.include_symbol.to_variant());
            let built = crate::lists::core_menu(&m["items"], &layout_target);
            for i in 0..built.n_items() {
                if let Some(sec) = built.item_link(i, gio::MENU_LINK_SECTION) {
                    menu.append_section(None, &sec);
                }
            }
        }
    };
    rebuild();
    b.connect_notify_local(Some("active"), move |b, _| {
        if b.is_active() {
            rebuild();
        }
    });
    b
}

/// The Layouts menu's items as the window's actions.
fn layout_target(it: &Value) -> Option<(String, String)> {
    let id = it["id"].as_str()?;
    if let Some(l) = id.strip_prefix("layout:") {
        return Some(("win.layout-select".into(), l.to_string()));
    }
    if id == "includeSymbol" {
        return Some(("win.layout-include-symbol".into(), String::new()));
    }
    LAYOUT_ITEMS.iter().find(|(_, i)| *i == id).map(|(a, _)| (a.to_string(), String::new()))
}

fn layout_menu(state: &Shared) -> Value {
    let f = state.borrow().grid.layouts.clone();
    with_window(&mut state.borrow_mut(), |w, cells| w.layout_menu(cells, &f))
}

/// One item of the Layouts menu, after the question it comes with.
fn layout_item(state: &Shared, ui: &Rc<Ui>, id: &str) {
    let confirm = layout_menu(state)["items"].as_array().into_iter().flatten().find(|i| i["id"] == id).map(|i| i["confirm"].clone()).unwrap_or_default();
    if !confirm.is_object() {
        return layout_action(state, ui, id, None);
    }
    let (state, ui2, id) = (state.clone(), ui.clone(), id.to_string());
    crate::lists::ask_confirm(ui, &confirm, move || layout_action(&state, &ui2, &id, None));
}

fn layout_action(state: &Shared, ui: &Rc<Ui>, id: &str, name: Option<&str>) {
    let file = state.borrow().grid.layouts.text();
    let Ok(Some(ask)) = run(state, ui, json!({"op": "layoutAction", "id": id, "name": name, "file": file})) else { return };
    let (state, ui2) = (state.clone(), ui.clone());
    let text = |k: &str| ask[k].as_str().unwrap_or("").to_string();
    let id = text("id");
    crate::lists::ask_name(ui, &text("title"), &text("name"), move |n| layout_action(&state, &ui2, &id, Some(&n)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation 2026-12-16: a grid cell's legend ran into the next cell (grid-2x2.png) and the lower left cell's sat
    /// under the drawing strip. Each legend fits its own chart, left of the
    /// price axis (clearing the strip is the core's legend::inset).
    #[test]
    fn cell_legend_fits_its_chart() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 10, 10).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        cr.set_font_size(12.0);
        let long = "SPY  ·  State Street SPDR S&P 500 ETF Trust · NYSEArca  ·  D    O 736.05  H 742.45  L 734.59  C 741.69  +12.23 (+1.68%)";
        let f = (0.0, 405.0, 500.0, 400.0);
        let x = 60.0;
        let max = f.2 - x - chartizer_core::chart::AXIS_WIDTH;
        let t = fit_text(&cr, long, max);
        assert!(t.ends_with('…') && t.starts_with("SPY"), "{t}");
        assert!(cr.text_extents(&t).unwrap().x_advance() <= max);
        assert_eq!(fit_text(&cr, "SPY · D", max), "SPY · D", "a short legend is kept whole");
        assert_eq!(fit_text(&cr, long, 0.0), "");
    }
}
