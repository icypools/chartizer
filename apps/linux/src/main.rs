//! Chartizer for Linux: GTK 4 and libadwaita on the shared Rust core. The chart is the core's draw list painted with
//! Cairo; everything around it (header bar, sidebar, menus) is native libadwaita.
//!
//! Debug hooks: CHARTIZER_SYMBOL, CHARTIZER_INTERVAL, CHARTIZER_STUDIES (short names, comma-separated; -Vol / -MA take the volume / the averages off),
//! CHARTIZER_DEMO=1 (generated bars, no network), CHARTIZER_SCREENSHOT=<file.png> (saves the window once the chart
//! has loaded and the app has settled, ci.rs, then quits; CHARTIZER_SCREENSHOT_DELAY=ms: at least that long after the
//! bars), CHARTIZER_READY=<file> (written once settled), CHARTIZER_HOVER=x,y (a crosshair for screenshots), CHARTIZER_DARK=1, CHARTIZER_MCP=1 (the AI
//! control server on without saving the setting; see control.rs), CHARTIZER_SCALE (scale.rs), CHARTIZER_FLASH and
//! CHARTIZER_LIST_SYMBOLS (lists.rs), CHARTIZER_POPUP=timeframes (timeframes.rs).

mod ci;
mod compare;
mod control;
mod events;
mod feeds;
mod flags;
mod curve;
mod options;
mod portfolios;
mod financials;
mod grid;
mod legend;
mod search;
mod dates;
mod draw_tools;
mod extras;
mod lists;
mod logos;
mod paint;
mod panel_symbol;
mod prefs;
mod scale;
mod screener;
mod series;
mod shortcuts;
mod settings;
mod sources;
mod style;
mod themes;
mod sync;
mod timeframes;
mod toolbar;
mod undo;
mod windows;
mod zoom;

use adw::prelude::*;
use chartizer_core::chart::AXIS_WIDTH;
use chartizer_core::format::fmt;
use chartizer_core::session::{self, demo_bars, Session};
use chartizer_core::symbols::display;
use chartizer_core::theme::ChartType;
use chartizer_core::watchlist::{self, WatchlistFile};
use chartizer_core::Interval;
use chartizer_data::Quote;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use serde_json::json;
use std::rc::Rc;

const APP_ID: &str = "io.github.chartizer.Chartizer";

pub(crate) struct State {
    /// A drag is moving a drawing (not panning).
    drag_drawing: bool,
    /// A drag on the price axis is stretching the scale (and whether it has moved yet).
    drag_scale: Option<bool>,
    /// A drag on an indicator pane's axis is stretching that pane.
    drag_pane: bool,
    s: Session,
    lists: WatchlistFile,
    quotes: HashMap<String, Quote>,
    loading: u64,
    drag_last: f64,
    /// The other charts in the window, and saved layouts.
    grid: grid::Grid,
}

pub(crate) type Shared = Rc<RefCell<State>>;

thread_local! {
    /// Building a second window: the debug hooks are for the first one only.
    static HOOKS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Text for a place GTK reads as Pango markup (preferences group titles and descriptions, a label's `set_markup`):
/// "&", "<" and ">" escaped, so "8 EMAs & MAs" shows instead of a blank heading and a markup warning.
pub(crate) fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

/// A toast showing `text` as is (toasts read their title as markup by default).
/// A panel (Options, Financials, Portfolios, Screener, a futures curve) as a dialog over the chart window, as the
/// Mac's sheets are: it asks for `w` × `h` and gets what the window leaves, with a margin around it; in a very narrow
/// window libadwaita shows it as a bottom sheet. Present it with `present(Some(&ui.window))`.
pub(crate) fn panel_dialog(ui: &Ui, title: &str, w: i32, h: i32) -> adw::Dialog {
    let (ww, wh) = (ui.window.width(), ui.window.height());
    let fit = |want: i32, room: i32| if room > 0 { want.min(room - 64).max(360) } else { want };
    let dialog = adw::Dialog::builder().title(title).content_width(fit(w, ww)).content_height(fit(h, wh)).follows_content_size(false).build();
    dialog
}

/// Every dialog shown over this window (panels, settings, chart settings, flag colors) closes on a press on the dimmed
/// window around it, as a click outside the Mac's sheets and popovers does; Esc closes it too (libadwaita's own). A
/// question (AlertDialog: delete, name, save) stays until it is answered.
pub(crate) fn close_dialogs_outside(window: &adw::ApplicationWindow) {
    let outside = gtk::GestureClick::new();
    outside.set_button(0);
    outside.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = window.downgrade();
    outside.connect_pressed(move |g, _, x, y| {
        let Some(window) = w.upgrade() else { return };
        let Some(d) = window.visible_dialog() else { return };
        if d.is::<adw::AlertDialog>() {
            return;
        }
        // The dialog widget fills the window (its backdrop); the card is its child.
        let inside = d.child().and_then(|c| c.compute_bounds(&window)).is_none_or(|b| b.contains_point(&gtk::graphene::Point::new(x as f32, y as f32)));
        if !inside {
            g.set_state(gtk::EventSequenceState::Claimed);
            d.close();
        }
    });
    window.add_controller(outside);
}

pub(crate) fn toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}

pub(crate) fn env(k: &str) -> Option<String> {
    if HOOKS_OFF.with(|h| h.get()) && !matches!(k, "CHARTIZER_DEMO" | "CHARTIZER_DARK") {
        return None;
    }
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

pub(crate) fn config_dir() -> PathBuf {
    glib::user_config_dir().join("chartizer")
}

/// Reads one of the user's files (chartizer_core::userfile): one that doesn't read is moved aside next to itself and
/// the user told (`show_file_notices`), never written over; None when it is missing or was moved aside.
pub(crate) fn user_read(p: impl AsRef<std::path::Path>) -> Option<String> {
    chartizer_core::userfile::read(p.as_ref())
}

/// Saves one of the user's files whole (temporary file + rename); a failure is told through the same notices.
pub(crate) fn user_write(p: impl AsRef<std::path::Path>, text: impl AsRef<str>) {
    let _ = chartizer_core::userfile::save(p.as_ref(), text.as_ref());
}

pub(crate) fn random_bytes() -> [u8; 16] {
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0u8; 16];
    for (k, chunk) in out.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(k as u64 ^ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0));
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    out
}

fn load_lists() -> WatchlistFile {
    let p = config_dir().join("watchlists.json");
    crate::user_read(&p).and_then(|s| WatchlistFile::parse(&s)).unwrap_or_else(|| {
        let id = watchlist::uuid_from(random_bytes());
        WatchlistFile { version: 1, watchlists: watchlist::defaults(id.clone()), selected_list_id: Some(id) }
    })
}

pub(crate) fn save_lists(f: &WatchlistFile) {
    let d = config_dir();
    let _ = std::fs::create_dir_all(&d);
    crate::user_write(d.join("watchlists.json"), f.to_json());
    undo::changed();
}

fn apply_theme(st: &mut State) {
    st.s.set_dark(adw::StyleManager::default().is_dark());
}

pub(crate) struct Ui {
    area: gtk::DrawingArea,
    /// Over a chart with no bars, as the Mac's: "Couldn't load data" and why, or "Type a symbol to start".
    empty: adw::StatusPage,
    legend: gtk::Label,
    list: gtk::ListBox,
    toast: adw::ToastOverlay,
    window: adw::ApplicationWindow,
    list_button: gtk::MenuButton,
    /// The lists side by side (lists.rs `rebuild_tabs`).
    list_tabs: gtk::Box,
    legend_box: gtk::Box,
    /// The legend's indicator rows and the button that folds them (legend.rs).
    legend_rows: gtk::Box,
    legend_fold: gtk::Button,
    /// The starred timeframes' chips and the full picker.
    tf: timeframes::Widgets,
    /// The scale toggles at the chart's bottom right.
    scale: scale::Capsule,
    type_drop: gtk::DropDown,
    /// Set while the header follows the active chart, so its handlers don't act.
    syncing: std::cell::Cell<bool>,
    /// Sets the indicator checkboxes from the active chart.
    refresh_studies: RefCell<Option<Rc<dyn Fn()>>>,
    /// Compare chips under the legend, and the same list in the Compare popover.
    compare_chips: gtk::Box,
    compare_list: gtk::Box,
    /// Syncs the drawing toolbar with the core (set once the toolbar exists).
    refresh_tools: RefCell<Option<Rc<dyn Fn()>>>,
    /// The watchlist sidebar beside the chart (show_watchlist) and the symbol search field (open_panel search).
    split: adw::OverlaySplitView,
    search: gtk::SearchEntry,
    /// The header bar's pieces that follow the chart (toolbar.rs).
    bar: toolbar::Toolbar,
    /// The tab's page: the header over the chart and the watchlist.
    root: adw::ToolbarView,
    /// This tab's "win.*" actions (on the page, so each tab of a window has its own) and its keyboard shortcuts
    /// (live while the tab is the one shown: crate::windows).
    actions: gio::SimpleActionGroup,
    shortcuts: gtk::ShortcutController,
    /// The window's tabs (AdwTabView; the tab bar shows from two tabs) and the narrow-window breakpoint.
    tabs: adw::TabView,
    breakpoint: adw::Breakpoint,
}

impl Ui {
    /// Keyboard shortcuts for one of this tab's actions ("win.name").
    pub(crate) fn accel(&self, action: &str, keys: &[&str]) {
        for k in keys {
            if let Some(t) = gtk::ShortcutTrigger::parse_string(k) {
                self.shortcuts.add_shortcut(gtk::Shortcut::new(Some(t), Some(gtk::NamedAction::new(action))));
            }
        }
    }

    /// This tab's page in its window.
    pub(crate) fn page(&self) -> adw::TabPage {
        self.tabs.page(&self.root)
    }
}

thread_local! {
    /// When each window's chart last took a full set of bars (by its state's address).
    static LOADED_AT: RefCell<std::collections::HashMap<usize, std::time::Instant>> = RefCell::new(Default::default());
}

/// An intraday chart whose market is open takes fresh bars a minute after its last load (volumes, corrections and
/// bars the live price didn't make), without the "loading…" text and keeping the view. Called on a chart tick, so
/// nothing runs while prices stand still.
pub(crate) fn reload_if_stale(state: &Shared, ui: &Rc<Ui>) {
    let key = Rc::as_ptr(state) as usize;
    let (symbol, interval, eth, token) = {
        let st = state.borrow();
        (st.s.symbol.clone(), st.s.interval, st.s.prefs.extended_hours, st.loading)
    };
    let due = LOADED_AT.with(|l| l.borrow().get(&key).is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(60)));
    if !due || !interval.is_intraday() || env("CHARTIZER_DEMO").is_some() || !chartizer_data::pace::is_open(&symbol, chartizer_data::net::now()) {
        return;
    }
    LOADED_AT.with(|l| l.borrow_mut().insert(key, std::time::Instant::now()));
    let (state, ui) = (state.clone(), ui.clone());
    glib::spawn_future_local(async move {
        let s2 = symbol.clone();
        let Ok(Ok(bars)) = gio::spawn_blocking(move || chartizer_data::bars(&s2, interval, eth)).await else { return };
        let mut st = state.borrow_mut();
        if st.loading != token || st.s.symbol != symbol || st.s.interval != interval || bars.is_empty() {
            return;
        }
        st.s.set_bars(bars);
        drop(st);
        ui.empty.set_visible(false);
        ui.area.queue_draw();
    });
}

/// The empty chart's message (the Mac's): shown only while the single chart has no bars.
fn show_empty(ui: &Ui, st: &State, failed: Option<&str>) {
    let none = st.s.chart.bars.is_empty() && st.grid.preset.count() <= 1;
    match failed {
        Some(why) => {
            ui.empty.set_icon_name(Some("network-offline-symbolic"));
            ui.empty.set_title("Couldn't load data");
            ui.empty.set_description(Some(&glib::markup_escape_text(why)));
        }
        None => {
            ui.empty.set_icon_name(Some("system-search-symbolic"));
            ui.empty.set_title("Type a symbol to start");
            ui.empty.set_description(None);
        }
    }
    ui.empty.set_visible(none && (failed.is_some() || st.s.symbol.is_empty()));
}

pub(crate) fn load(state: &Shared, ui: &Rc<Ui>) {
    grid::follow(state, ui);
    feeds::sync(state);
    toolbar::refresh(state, ui);
    // The chart's symbol is kept live whether or not the watchlist has it.
    lists::stream_set(state, ui);
    LOADED_AT.with(|l| l.borrow_mut().insert(Rc::as_ptr(state) as usize, std::time::Instant::now()));
    let (symbol, interval, token) = {
        let mut st = state.borrow_mut();
        st.loading += 1;
        (st.s.symbol.clone(), st.s.interval, st.loading)
    };
    ui.legend.set_text(&format!("{}  ·  {}   loading…", display(&symbol), interval.name()));
    ui.empty.set_visible(false);
    // The tab's title: its chart's symbol.
    ui.page().set_title(&display(&symbol));
    let (state, ui) = (state.clone(), ui.clone());
    glib::spawn_future_local(async move {
        let demo = env("CHARTIZER_DEMO").is_some();
        let s2 = symbol.clone();
        let eth = state.borrow().s.prefs.extended_hours;
        let res = crate::ci::blocking(move || if demo { Ok(demo_bars(600, 42, interval)) } else { chartizer_data::bars(&s2, interval, eth) }).await;
        let mut st = state.borrow_mut();
        if st.loading != token {
            return; // another symbol or timeframe was picked meanwhile
        }
        let mut fetch_extras = false;
        let mut failed = None;
        match res {
            Ok(Ok(bars)) if !bars.is_empty() => {
                st.s.set_bars(bars);
                let i = st.grid.active;
                zoom::restore(&mut st.s, i);
                fetch_extras = true;
            }
            Ok(Ok(_)) => {
                ui.toast.add_toast(crate::toast(&format!("No data for {}", display(&symbol))));
                failed = Some(format!("No data for {}", display(&symbol)));
            }
            Ok(Err(e)) => {
                ui.toast.add_toast(crate::toast(&format!("{}: {e}", display(&symbol))));
                failed = Some(e.to_string());
                // Offline or blocked: show generated bars so the chart is never blank in a screenshot.
                if env("CHARTIZER_SCREENSHOT").is_some() {
                    st.s.set_bars(demo_bars(600, 42, interval));
                    fetch_extras = true;
                }
            }
            Err(_) => {}
        }
        legend::show(&ui, &st.s);
        show_empty(&ui, &st, failed.as_deref());
        drop(st);
        ui.area.queue_draw();
        if fetch_extras {
            extras::load_active(&state, &ui);
        }
        scale::refresh(&state, &ui);
        scale::debug_hook(&state, &ui);
        series::debug_hook(&state, &ui);
        compare::fetch(&state, &ui);
        events::fetch(&state, &ui);
        if env("CHARTIZER_EVENTS").as_deref() == Some("card") {
            let (state, ui) = (state.clone(), ui.clone());
            crate::ci::after(std::time::Duration::from_millis(900), move || events::debug_card(&state, &ui));
        }
        // Debug hook: CHARTIZER_DRAW_DEMO places one of each favorite drawing tool (CI screenshots).
        if env("CHARTIZER_DRAW_DEMO").is_some() {
            let (state, ui) = (state.clone(), ui.clone());
            crate::ci::after(std::time::Duration::from_millis(800), move || {
                state.borrow_mut().s.command(&json!({"cmd":"demoDrawings"}));
                if let Some(f) = ui.refresh_tools.borrow().as_ref() {
                    f();
                }
                ui.area.queue_draw();
            });
        }
        ci::loaded();
        if let Some(path) = env("CHARTIZER_SCREENSHOT") {
            // Once settled (ci.rs: the loads and debug hooks started by this one done, then a second without any);
            // CHARTIZER_SCREENSHOT_DELAY=ms: at least that long after the bars.
            thread_local! {
                static SCHEDULED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
            }
            if !SCHEDULED.with(|s| s.replace(true)) {
                let min = std::time::Duration::from_millis(env("CHARTIZER_SCREENSHOT_DELAY").and_then(|d| d.parse().ok()).unwrap_or(0));
                let (ui2, t0) = (ui.clone(), std::time::Instant::now());
                ci::when_settled(std::time::Duration::from_millis(1000), std::time::Duration::from_secs(60), move || {
                    let rest = min.saturating_sub(t0.elapsed());
                    glib::timeout_add_local_once(rest, move || screenshot(&ui2, &path));
                });
            }
        }
    });
}

/// Saves the window as a PNG and quits. A capture that comes back empty (the window not mapped or not sized yet, no
/// render node, no renderer: two CI shots were lost that way, the app quitting without a word) is said on stderr and
/// tried again, up to 20 times 250 ms apart, before giving up.
fn screenshot(ui: &Rc<Ui>, path: &str) {
    screenshot_try(ui.clone(), path.to_string(), 20);
}

fn screenshot_try(ui: Rc<Ui>, path: String, tries: u32) {
    let w = &ui.window;
    let res = capture_png(w, &path);
    match res {
        Ok(()) => println!("saved {path}"),
        Err(why) if tries > 1 => {
            eprintln!("screenshot {path}: {why}; trying again");
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || screenshot_try(ui, path, tries - 1));
            return;
        }
        Err(why) => eprintln!("screenshot failed: {path}: {why}"),
    }
    if let Some(app) = w.application() {
        app.quit();
    }
}

fn capture_png(w: &adw::ApplicationWindow, path: &str) -> Result<(), String> {
    let (width, height) = (w.width() as f64, w.height() as f64);
    if !w.is_mapped() || width < 1.0 || height < 1.0 {
        return Err(format!("window not shown yet ({width}x{height})"));
    }
    let paintable = gtk::WidgetPaintable::new(Some(w));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, width, height);
    let node = snap.to_node().ok_or("nothing drawn")?;
    let renderer = w.renderer().ok_or("no renderer")?;
    let tex = renderer.render_texture(&node, None);
    tex.save_to_png(path).map_err(|e| e.to_string())
}

/// Resubscribes the live quotes to the current watchlist (lists.rs).
pub(crate) fn refresh_quotes(state: &Shared, ui: &Rc<Ui>) {
    lists::stream_set(state, ui);
}

pub(crate) fn fill_list(state: &Shared, ui: &Rc<Ui>) {
    while let Some(row) = ui.list.first_child() {
        ui.list.remove(&row);
    }
    lists::clear_rows();
    let st = state.borrow();
    let dark = st.s.chart.theme.dark;
    let show_futures = st.s.prefs.show_futures_names;
    let mut rows = vec![];
    let (folded, list_id) = (lists::collapsed(), st.lists.current().id.clone());
    let flagged = flags::view();
    let badges = lists::delay_badges(&st.lists.current().symbols.iter().filter(|s| watchlist::section(s).is_none()).cloned().collect::<Vec<_>>());
    let mut hidden = false;
    for (index, s) in st.lists.current().symbols.iter().enumerate() {
        if let Some(sec) = watchlist::section(s) {
            // The header: a chevron and the name; a click collapses or expands the section.
            hidden = folded.contains(&format!("{list_id}|{}", sec.to_uppercase()));
            let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).margin_top(10).margin_start(8).build();
            hb.append(&gtk::Image::builder().icon_name(if hidden { "pan-end-symbolic" } else { "pan-down-symbolic" }).pixel_size(12).css_classes(["dim-label"]).build());
            hb.append(&gtk::Label::builder().label(sec).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
            let row = gtk::ListBoxRow::builder().child(&hb).activatable(false).selectable(false).tooltip_text(if hidden { "Expand" } else { "Collapse" }).build();
            let click = gtk::GestureClick::builder().button(1).build();
            {
                let (state, ui, sec) = (state.clone(), ui.clone(), sec.to_string());
                click.connect_released(move |_, _, _, _| {
                    let (state, ui, sec) = (state.clone(), ui.clone(), sec.clone());
                    glib::idle_add_local_once(move || lists::toggle_collapsed(&state, &ui, &sec));
                });
            }
            row.add_controller(click);
            ui.list.append(&row);
            rows.push((row, index));
            continue;
        }
        if hidden {
            continue;
        }
        let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_start(12).margin_end(12).margin_top(3).margin_bottom(3).build();
        // A flagged symbol's marker at the row's left edge (the logo stays where it is on the other rows).
        if let Some(hex) = flagged["flags"][s.to_uppercase()]["hex"].as_str() {
            hb.set_margin_start(1);
            hb.append(&flags::marker(hex));
        }
        hb.append(&logos::widget(s, 20));
        // The ticker over its name ("Corn · Dec 2026" for futures), then price and change.
        let names = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        let name = gtk::Label::builder().label(display(s)).xalign(0.0).width_chars(5).ellipsize(gtk::pango::EllipsizeMode::End).build();
        name.add_css_class("heading");
        // The ticker, then its "D" / "EOD" badge when the feed is delayed or end of day.
        let top = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(3).build();
        top.append(&name);
        if let Some((b, delayed, tip)) = badges.get(s) {
            let color = if *delayed { "#FF9800" } else { "alpha(currentColor, 0.55)" };
            let l = gtk::Label::builder().use_markup(true).valign(gtk::Align::Start).tooltip_text(tip.as_str()).build();
            l.set_markup(&format!("<span size='x-small' weight='bold'{}>{b}</span>", if *delayed { format!(" foreground='{color}'") } else { String::new() }));
            if !*delayed {
                l.add_css_class("dim-label");
            }
            top.append(&l);
        }
        let sub_text = lists::row_subtitle(s, show_futures);
        let sub = gtk::Label::builder().label(&sub_text).xalign(0.0).visible(!sub_text.is_empty()).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build();
        names.append(&top);
        names.append(&sub);
        hb.append(&names);
        let price = gtk::Label::builder().xalign(1.0).halign(gtk::Align::End).css_classes(["numeric"]).build();
        let ext = gtk::Label::builder().xalign(1.0).visible(false).css_classes(["caption", "dim-label", "numeric"]).build();
        let last = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        last.append(&price);
        last.append(&ext);
        let chg = gtk::Label::builder().xalign(1.0).width_chars(lists::CHANGE_CHARS).css_classes(["numeric"]).build();
        if let Some(q) = st.quotes.get(s) {
            price.set_label(&fmt(q.price));
            lists::set_ext(&ext, q, dark);
            chg.set_markup(&lists::change_markup(q, dark));
        } else {
            lists::show_missing(s, &price, &ext);
        }
        hb.append(&last);
        hb.append(&chg);
        let row = gtk::ListBoxRow::builder().child(&hb).build();
        row.set_widget_name(s);
        lists::register_row(s, lists::RowWidgets { row: row.clone(), price, change: chg, subtitle: sub, ext });
        ui.list.append(&row);
        rows.push((row, index));
    }
    drop(st);
    for (row, index) in rows {
        lists::decorate_row(state, ui, &row, index);
    }
    lists::select_current(state, ui);
}

fn build(app: &adw::Application) {
    build_window(app, None);
    // Debug hook: CHARTIZER_NEW_WINDOW=1 opens a second window on QQQ (CI screenshots).
    if env("CHARTIZER_NEW_WINDOW").is_some() {
        crate::ci::after(std::time::Duration::from_millis(2500), || {
            if let Some((s, u)) = windows::get(1) {
                let (s2, u2) = if env("CHARTIZER_NEW_WINDOW").as_deref() == Some("tab") { windows::open_tab(&s, &u) } else { windows::open(&s) };
                s2.borrow_mut().s.symbol = "QQQ".into();
                load(&s2, &u2);
            }
        });
    }
}

/// A window: the first at start (`from` None: the saved chart and grid, the debug hooks, AI control's server, sync,
/// the quote stream), or another opened from `from` (its chart copied).
pub(crate) fn build_window(app: &adw::Application, from: Option<&Shared>) -> (Shared, Rc<Ui>) {
    build_tab(app, from, None)
}

/// A chart tab: in a new window (`host` None), or a new tab of `host`'s window next to it.
pub(crate) fn build_tab(app: &adw::Application, from: Option<&Shared>, host: Option<&Rc<Ui>>) -> (Shared, Rc<Ui>) {
    let first = from.is_none();
    HOOKS_OFF.with(|h| h.set(!first));
    let mut s = Session::new(false);
    if let Some(sym) = env("CHARTIZER_SYMBOL") {
        s.symbol = sym;
    }
    if let Some(i) = env("CHARTIZER_INTERVAL").and_then(|s| Interval::from_name(&s)) {
        s.interval = i;
    }
    let state: Shared = Rc::new(RefCell::new(State { s, lists: load_lists(), quotes: HashMap::new(), loading: 0, drag_last: 0.0, drag_drawing: false, drag_scale: None, drag_pane: false, grid: grid::Grid::default() }));
    settings::load(&state);
    prefs::load(&state);
    portfolios::init();
    if let Some(st) = env("CHARTIZER_STUDIES") {
        state.borrow_mut().s.set_studies(&st);
    }
    // Debug hook: CHARTIZER_SETTINGS, a JSON object for Session::apply_settings (CI screenshots).
    if let Some(v) = env("CHARTIZER_SETTINGS").and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()) {
        state.borrow_mut().s.apply_settings(&v);
    }
    if env("CHARTIZER_DARK").is_some() {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    }
    if let Some(f) = from {
        // The chart it was opened from (its settings, symbol and timeframe); a single chart.
        let (settings, sym, iv) = {
            let f = f.borrow();
            (f.s.settings_json(), f.s.symbol.clone(), f.s.interval)
        };
        let mut st = state.borrow_mut();
        st.s.apply_settings(&settings);
        st.s.symbol = sym;
        st.s.interval = iv;
    }
    apply_theme(&mut state.borrow_mut());

    // Chart.
    let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).focusable(true).build();
    // Ellipsized: the legend stays within its chart, left of the price axis (grid::place_legend).
    let legend = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).valign(gtk::Align::Start).margin_start(10).margin_top(6).ellipsize(gtk::pango::EllipsizeMode::End).build();
    legend.add_css_class("numeric");
    legend.set_can_target(false);
    let overlay = gtk::Overlay::builder().child(&area).build();
    let compare_chips = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).margin_start(10).build();
    let legend_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Start).valign(gtk::Align::Start).build();
    legend_box.append(&legend);
    let (legend_rows, legend_fold) = legend::widgets();
    legend_box.append(&legend_rows);
    legend_box.append(&legend_fold);
    legend_box.append(&compare_chips);
    legend_box.append(&feeds::perp_label(&state));
    overlay.add_overlay(&legend_box);
    let scale_capsule = scale::capsule();
    overlay.add_overlay(&scale_capsule.widget);
    overlay.add_overlay(&scale_capsule.zone);
    {
        let (state, key, legend_box, capsule) = (state.clone(), windows::key(&state), legend_box.clone(), scale_capsule.clone());
        area.set_draw_func(move |_, cr, w, h| {
            let mut st = state.borrow_mut();
            grid::paint(&mut st, cr, w as f64, h as f64);
            feeds::source_label_check(&st, key);
            // The legend, the scale capsule and the zone corner follow the active chart's frame as the draw laid it
            // out (a layout change, a resize, a divider drag), not as it was when they were last refreshed.
            grid::place_legend(&st, &legend_box);
            scale::place_for(&st, &capsule);
        });
    }
    let broker_warning = gtk::Button::builder().visible(false).css_classes(["flat", "error", "caption"]).tooltip_text("Open Settings → Data Sources to reconnect").build();
    let source_row = feeds::chart_source_label(&state, &broker_warning);
    overlay.add_overlay(&source_row);
    let empty = adw::StatusPage::builder().visible(false).can_target(false).build();
    empty.add_css_class("compact");
    overlay.add_overlay(&empty);

    // Sidebar: the watchlist.
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
    let scroller = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let list_button = gtk::MenuButton::builder().label("Watchlist").css_classes(["flat", "heading"]).tooltip_text("Watchlists").build();
    let add_button = gtk::MenuButton::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text("Add symbol").build();
    // The panel's own title row (the window's header runs across the top, as the Mac's toolbar does).
    let side_header = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(6).margin_end(6).margin_top(6).margin_bottom(4).build();
    side_header.append(&list_button);
    side_header.append(&gtk::Box::builder().hexpand(true).build());
    side_header.append(&add_button);
    let side = adw::ToolbarView::new();
    side.add_top_bar(&side_header);
    let list_tabs = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).margin_start(10).margin_end(10).margin_bottom(6).css_classes(["list-tabs"]).build();
    let tabs_scroll = gtk::ScrolledWindow::builder().child(&list_tabs).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).build();
    side.add_top_bar(&tabs_scroll);
    side.add_top_bar(&lists::column_header());
    side.set_content(Some(&scroller));

    // Header bar: symbol, timeframe, chart type, indicators.
    let search = gtk::SearchEntry::builder().placeholder_text("Symbol, name or formula").width_chars(14).search_delay(150).build();
    let tf = timeframes::widgets();
    let type_names: Vec<&str> = ChartType::ALL.iter().map(|t| t.label()).collect();
    let type_drop = gtk::DropDown::from_strings(&type_names);
    type_drop.set_selected(1);
    type_drop.set_tooltip_text(Some("Chart type"));
    let ind_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    ind_box.set_margin_top(6);
    ind_box.set_margin_bottom(6);
    let ind_scroll = gtk::ScrolledWindow::builder().child(&ind_box).min_content_height(420).min_content_width(260).build();
    let ind_pop = gtk::Popover::builder().child(&ind_scroll).build();
    let ind_btn = gtk::MenuButton::builder().label("Indicators").popover(&ind_pop).tooltip_text("Indicators (Ctrl+/)").build();

    let header = adw::HeaderBar::new();
    let bar = toolbar::Toolbar::new(&search);
    // The header's left-hand controls in one row that scrolls sideways when even the folded bar (toolbar.rs) is short
    // of room: the header's minimum width then stays below the window's, so the window never lays its content out
    // wider than itself (a window with breakpoints ignores its content's minimum size and clips what's wider).
    let start = bar.start.clone();
    let start_scroll = gtk::ScrolledWindow::builder()
        .child(&start)
        .hscrollbar_policy(gtk::PolicyType::External)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .min_content_width(48)
        .build();
    header.pack_start(&start_scroll);
    // No window title in the middle, which would take width from the controls (the window manager still has it).
    header.set_show_title(false);
    // The Mac's order: symbol and compare | timeframes | chart type, style, layout, grid, watchlist, indicators |
    // panels; the quote and reload at the right.
    start.append(&bar.stack);
    start.append(&bar.contract);
    let tf_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).css_classes(["bar-group"]).build();
    tf_box.append(&tf.chips);
    tf_box.append(&tf.picker);
    let tools_box = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).css_classes(["bar-group"]).build();
    tools_box.append(&type_drop);
    bar.fold_at(&type_drop, toolbar::TYPE_GONE);
    let ind_label = bar.labelled(&toolbar::icon("indicators"), "Indicators", 2);
    ind_btn.set_child(Some(&ind_label));
    ind_btn.add_css_class("flat");
    let settings_btn = gtk::Button::builder().icon_name("emblem-system-symbolic").tooltip_text("Indicator and moving average settings").build();
    // Gone with the chart type in the narrowest header: the Indicators menu's Settings… opens the same page.
    bar.fold_at(&settings_btn, toolbar::TYPE_GONE);
    // As wide as the header, to fit the bar to (toolbar::fit).
    let ruler = gtk::DrawingArea::builder().hexpand(true).content_height(0).build();
    let content = adw::ToolbarView::new();
    content.add_top_bar(&header);
    content.add_top_bar(&ruler);
    let toast = adw::ToastOverlay::new();
    content.set_content(Some(&toast));

    // The watchlist on the right, as on the Mac.
    let split = adw::OverlaySplitView::builder().sidebar(&side).content(&overlay).sidebar_position(gtk::PackType::End).min_sidebar_width(280.0).max_sidebar_width(380.0).sidebar_width_fraction(0.26).build();
    toast.set_child(Some(&split));
    let actions = gio::SimpleActionGroup::new();
    content.insert_action_group("win", Some(&actions));
    let shortcuts = gtk::ShortcutController::new();
    content.add_controller(shortcuts.clone());
    let (window, tabs, bp) = match host {
        Some(h) => (h.window.clone(), h.tabs.clone(), h.breakpoint.clone()),
        None => {
            let tabs = adw::TabView::new();
            let bar = adw::TabBar::builder().view(&tabs).autohide(true).build();
            let body = adw::ToolbarView::new();
            body.add_top_bar(&bar);
            body.set_content(Some(&tabs));
            // Never narrower than the fully folded toolbar needs (800 px with a crypto feed's button): a narrower
            // window clipped it and libadwaita warned "AdwToolbarView exceeds AdwBreakpointBin width" on every layout.
            let window = adw::ApplicationWindow::builder().application(app).title("Chartizer").default_width(1360).default_height(860).width_request(800).height_request(400).content(&body).build();
            close_dialogs_outside(&window);
            // Debug hook CHARTIZER_WINDOW_SIZE=WxH: the window's size at start (checks of a narrow window).
            if let Some((w, h)) = env("CHARTIZER_WINDOW_SIZE").and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))) {
                window.set_default_size(w, h);
            }
            let bp = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 760sp").unwrap());
            window.add_breakpoint(bp.clone());
            (window, tabs, bp)
        }
    };
    bp.add_setter(&split, "collapsed", Some(&true.to_value()));
    let page = match host.map(|h| h.page()) {
        Some(p) => tabs.add_page(&content, Some(&p)),
        None => tabs.append(&content),
    };
    page.set_title("Chartizer");

    let ui = Rc::new(Ui { area: area.clone(), empty, legend: legend.clone(), list: list.clone(), toast, window: window.clone(), list_button: list_button.clone(), list_tabs, legend_box: legend_box.clone(), legend_rows, legend_fold, tf, scale: scale_capsule, type_drop: type_drop.clone(), syncing: Default::default(), refresh_studies: RefCell::new(None), compare_chips: compare_chips.clone(), compare_list: gtk::Box::new(gtk::Orientation::Vertical, 2), refresh_tools: RefCell::new(None), split: split.clone(), search: search.clone(), bar, root: content.clone(), actions: actions.clone(), shortcuts, tabs: tabs.clone(), breakpoint: bp });
    // "Reconnect <broker>" when a broker has ended a sign-in (sources.rs; the core decides when and which).
    {
        let (state, weak) = (state.clone(), Rc::downgrade(&ui));
        let open: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(ui) = weak.upgrade() {
                prefs::open_dialog(&state, &ui).set_visible_page_name("data-sources");
            }
        });
        content.add_top_bar(&sources::reconnect_bar(open, &broker_warning));
    }
    timeframes::install(&state, &ui);
    scale::install(&state, &ui);
    let style_btn = style::button(&state, &ui);
    let compare_btn = compare::button(&state, &ui);
    let feed_btn = feeds::button(&state, &ui);
    let layout_btn = grid::layout_button(&state, &ui);
    let grid_btn = grid::grid_button(&state, &ui);
    start.append(&compare_btn);
    // A crypto symbol's or an index name's source picker is the chart's source pill itself, as on the Mac.
    source_row.append(&feed_btn);
    start.append(&tf_box);
    for w in [style_btn.upcast_ref::<gtk::Widget>(), layout_btn.upcast_ref(), grid_btn.upcast_ref(), ui.bar.watch.upcast_ref(), ind_btn.upcast_ref(), settings_btn.upcast_ref()] {
        tools_box.append(w);
    }
    start.append(&tools_box);
    start.append(&ui.bar.panels);
    toolbar::install(&state, &ui, &ruler);
    // The primary menu: Settings (Ctrl+,).
    {
        let menu = gio::Menu::new();
        let tools = gio::Menu::new();
        tools.append(Some("Financials"), Some("win.financials"));
        tools.append(Some("Futures Curve"), Some("win.curve"));
        tools.append(Some("Options"), Some("win.options"));
        tools.append(Some("Portfolios"), Some("win.portfolios"));
        tools.append(Some("Screener"), Some("win.screener"));
        menu.append_section(None, &tools);
        let file = gio::Menu::new();
        file.append(Some("New Window"), Some("win.new-window"));
        file.append(Some("New Tab"), Some("win.new-tab"));
        menu.append_section(None, &file);
        let edit = gio::Menu::new();
        edit.append(Some("Undo"), Some("win.undo"));
        edit.append(Some("Redo"), Some("win.redo"));
        menu.append_section(None, &edit);
        undo::install(&state, &ui);
        let general = gio::Menu::new();
        general.append(Some("Settings"), Some("win.settings"));
        general.append(Some("Keyboard Shortcuts"), Some("win.show-shortcuts"));
        menu.append_section(None, &general);
        let primary = gtk::MenuButton::builder().icon_name("open-menu-symbolic").tooltip_text("Main menu").menu_model(&menu).primary(true).build();
        header.pack_end(&primary);
        header.pack_end(&ui.bar.reload);
        header.pack_end(&ui.bar.quote);
        let act = gio::SimpleAction::new("settings", None);
        let (st2, ui2) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| prefs::open(&st2, &ui2));
        actions.add_action(&act);
        ui.accel("win.settings", &["<Control>comma"]);
        let act = gio::SimpleAction::new("financials", None);
        let (st3, ui3) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| financials::open(&st3, &ui3));
        actions.add_action(&act);
        ui.accel("win.financials", &["<Control>e", "<Control><Shift>f"]);
        let act = gio::SimpleAction::new("curve", None);
        let (st5, ui5) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| curve::open(&st5, &ui5));
        actions.add_action(&act);
        let act = gio::SimpleAction::new("options", None);
        let (st4, ui4) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| options::open(&st4, &ui4));
        actions.add_action(&act);
        ui.accel("win.options", &["<Control>o", "<Control><Shift>o"]);
        let act = gio::SimpleAction::new("portfolios", None);
        let (st6, ui6) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| portfolios::open(&st6, &ui6));
        actions.add_action(&act);
        let act = gio::SimpleAction::new("screener", None);
        let (st7, ui7) = (state.clone(), ui.clone());
        act.connect_activate(move |_, _| screener::open(&st7, &ui7));
        actions.add_action(&act);
        ui.accel("win.screener", &["<Control><Shift>s"]);
    }
    // The Mac's shortcuts (Ctrl for ⌘): symbol search, compare, indicators, save the layout.
    {
        let add = |name: &str, keys: &[&str], f: Box<dyn Fn()>| {
            let a = gio::SimpleAction::new(name, None);
            a.connect_activate(move |_, _| f());
            actions.add_action(&a);
            ui.accel(&format!("win.{name}"), keys);
        };
        let s2 = ui.clone();
        add("symbol-search", &["<Control>k"], Box::new(move || toolbar::search(&s2, None)));
        let (st4, ui4) = (state.clone(), ui.clone());
        add("reload", &["<Control>r"], Box::new(move || load(&st4, &ui4)));
        let st2 = state.clone();
        add("new-window", &["<Control>n"], Box::new(move || {
            windows::open(&st2);
        }));
        let (st3, ui3) = (state.clone(), ui.clone());
        add("new-tab", &["<Control>t"], Box::new(move || {
            windows::open_tab(&st3, &ui3);
        }));
        let c2 = compare_btn.clone();
        add("compare", &["<Control><Shift>k"], Box::new(move || c2.popup()));
        let i2 = ind_btn.clone();
        add("indicators", &["<Control>slash"], Box::new(move || i2.popup()));
        ui.accel("win.layout-save", &["<Control>s"]);
        let w2 = window.clone();
        add("show-shortcuts", &["<Control>question"], Box::new(move || shortcuts::window(&w2).present()));
    }
    {
        // The legend follows the active chart's frame when the window resizes.
        let (state, ui) = (state.clone(), ui.clone());
        area.connect_resize(move |_, _, _| {
            let (state, ui) = (state.clone(), ui.clone());
            crate::ci::after(std::time::Duration::from_millis(60), move || grid::sync_ui(&state, &ui));
        });
    }
    // Debug hook: CHARTIZER_COMPARE=QQQ,AAPL/MSFT adds compares (CI screenshots).
    if let Some(c) = env("CHARTIZER_COMPARE") {
        for sym in c.split(',') {
            state.borrow_mut().s.add_compare(sym);
        }
    }
    lists::install_actions(&state, &ui);
    flags::install_actions(&state, &ui);
    // Alt+Return on the watchlist: flag the selected symbol (the color used last), or remove its flag.
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (state, ui2) = (state.clone(), ui.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) && mods.contains(gdk::ModifierType::ALT_MASK) {
                if let Some(sym) = ui2.list.selected_row().map(|r| r.widget_name().to_string()).filter(|s| !s.is_empty() && !s.starts_with("Gtk")) {
                    let (state, ui3) = (state.clone(), ui2.clone());
                    glib::idle_add_local_once(move || flags::toggle(&state, &ui3, &sym));
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        ui.list.add_controller(keys);
    }
    lists::rebuild_menu(&state, &ui);
    add_button.set_popover(Some(&lists::add_popover(&state, &ui)));

    {
        let (state, ui) = (state.clone(), ui.clone());
        settings_btn.connect_clicked(move |_| settings::open(&state, &ui, "studies"));
    }
    // Indicators popover: one switch per indicator; "Settings…" opens their inputs.
    let ind_settings = gtk::Button::builder().label("Settings…").css_classes(["flat"]).margin_start(6).margin_end(6).build();
    {
        let (state, ui, pop) = (state.clone(), ui.clone(), ind_pop.clone());
        ind_settings.connect_clicked(move |_| {
            pop.popdown();
            settings::open(&state, &ui, "studies");
        });
    }
    ind_box.append(&ind_settings);
    ind_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    // The moving averages and the volume first: indicators like the others, on (checked) until removed.
    let builtin_checks: Rc<RefCell<Vec<(&'static str, gtk::CheckButton)>>> = Rc::default();
    for (key, _, name) in session::BUILTIN_STUDIES {
        let cb = gtk::CheckButton::builder().label(name).active(state.borrow().s.has_builtin(key)).margin_start(10).margin_end(10).build();
        builtin_checks.borrow_mut().push((key, cb.clone()));
        let (state, ui) = (state.clone(), ui.clone());
        cb.connect_toggled(move |b| {
            if ui.syncing.get() {
                return;
            }
            let prefs = {
                let mut st = state.borrow_mut();
                let hidden = st.s.prefs.hidden.clone();
                st.s.set_builtin(key, b.is_active(), None);
                hidden != st.s.prefs.hidden
            };
            if prefs {
                crate::prefs::save(&state);
            }
            settings::save(&state);
            ui.area.queue_draw();
        });
        ind_box.append(&cb);
    }
    // The earnings and dividend bubbles: switched like an indicator (prefs.json "chart.events").
    let events_check = gtk::CheckButton::builder().label("Earnings & Dividends").active(state.borrow().s.prefs.events).margin_start(10).margin_end(10).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        events_check.connect_toggled(move |b| {
            if ui.syncing.get() || state.borrow().s.prefs.events == b.is_active() {
                return;
            }
            crate::prefs::set(&state, &ui, serde_json::json!({"chart.events": b.is_active()}));
            ui.area.queue_draw();
        });
    }
    ind_box.append(&events_check);
    ind_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let study_checks: Rc<RefCell<Vec<(chartizer_core::indicators::StudyKind, gtk::CheckButton)>>> = Rc::default();
    for kind in session::pickable_studies() {
        let on = state.borrow().s.studies.iter().any(|s| s.study.kind == kind);
        let cb = gtk::CheckButton::builder().label(kind.name()).active(on).margin_start(10).margin_end(10).build();
        let (state, ui) = (state.clone(), ui.clone());
        study_checks.borrow_mut().push((kind, cb.clone()));
        cb.connect_toggled(move |b| {
            if ui.syncing.get() {
                return;
            }
            {
                let mut st = state.borrow_mut();
                st.s.toggle_study(kind, b.is_active());
            }
            settings::save(&state);
            extras::load_active(&state, &ui);
            ui.area.queue_draw();
        });
        ind_box.append(&cb);
    }

    {
        let (state, ui2, checks, builtins) = (state.clone(), ui.clone(), study_checks.clone(), builtin_checks.clone());
        *ui.refresh_studies.borrow_mut() = Some(Rc::new(move || {
            ui2.syncing.set(true);
            events_check.set_active(state.borrow().s.prefs.events);
            for (k, cb) in builtins.borrow().iter() {
                cb.set_active(state.borrow().s.has_builtin(k));
            }
            for (k, cb) in checks.borrow().iter() {
                cb.set_active(state.borrow().s.studies.iter().any(|s| s.study.kind == *k));
            }
            ui2.syncing.set(false);
        }));
    }
    // Interactions: drag pans, scroll zooms (sideways scroll pans), the pointer shows the crosshair.
    let tools = draw_tools::build(&state, &ui);
    overlay.add_overlay(&tools.widget);
    let refresh_tools = tools.refresh.clone();
    *ui.refresh_tools.borrow_mut() = Some(refresh_tools.clone());
    let drag = gtk::GestureDrag::new();
    {
        let state = state.clone();
        let ui = ui.clone();
        drag.connect_drag_begin(move |_, x, y| {
            if grid::divider_begin(&state, x, y) {
                return;
            }
            let cell = grid::cell_at(&state.borrow(), x, y);
            if let Some((i, _, _)) = cell {
                grid::activate(&state, &ui, i);
            }
            let mut st = state.borrow_mut();
            let (x, y) = grid::local(&st, x, y);
            st.drag_last = 0.0;
            // On an indicator pane's axis: the drag stretches that pane.
            st.drag_pane = st.s.chart.active_tool.is_none() && st.s.command(&json!({"cmd":"paneAxisBegin","x":x,"y":y}))["pane"].is_u64();
            if st.drag_pane {
                st.drag_scale = None;
                st.drag_drawing = false;
                return;
            }
            // On the price axis: the drag stretches the scale instead of panning.
            if st.s.chart.active_tool.is_none() && st.s.command(&json!({"cmd":"scaleDragBegin","x":x,"y":y}))["axis"] == true {
                st.drag_scale = Some(false);
                st.drag_drawing = false;
                return;
            }
            st.drag_scale = None;
            st.drag_drawing = st.s.drag_begin(x, y, false);
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        drag.connect_drag_update(move |g, dx, dy| {
            if grid::divider_update(&state, &ui, dx, dy) {
                return;
            }
            let mut st = state.borrow_mut();
            if st.drag_pane {
                st.s.command(&json!({"cmd":"paneAxisTo","dy":dy}));
                drop(st);
                ui.area.queue_draw();
                return;
            }
            if let Some(moved) = st.drag_scale {
                // A few points of travel first, so a click on the axis doesn't turn auto-fit off.
                if moved || dy.abs() > 3.0 {
                    st.drag_scale = Some(true);
                    st.s.command(&json!({"cmd":"scaleDragTo","dy":dy}));
                    drop(st);
                    ui.area.queue_draw();
                }
                return;
            }
            if st.drag_drawing {
                if let Some((x0, y0)) = g.start_point() {
                    let (x, y) = grid::local(&st, x0 + dx, y0 + dy);
                    st.s.drag_to(x, y);
                }
            } else {
                let step = dx - st.drag_last;
                st.drag_last = dx;
                let pw = st.s.size.0 - AXIS_WIDTH;
                // A locked chart stays in place (the toolbar's lock).
                if !st.s.locked {
                    st.s.chart.pan(step, pw);
                }
            }
            drop(st);
            ui.area.queue_draw();
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        drag.connect_drag_end(move |_, _, _| {
            if grid::divider_end(&state) {
                return;
            }
            if std::mem::take(&mut state.borrow_mut().drag_pane) {
                let r = state.borrow_mut().s.command(&json!({"cmd":"paneAxisEnd"}));
                if !r["stretch"].is_null() {
                    settings::save(&state);
                }
                ui.area.queue_draw();
                return;
            }
            let scaled = state.borrow_mut().drag_scale.take();
            if let Some(moved) = scaled {
                state.borrow_mut().s.command(&json!({"cmd":"scaleDragEnd"}));
                if moved {
                    settings::save(&state);
                    scale::refresh(&state, &ui);
                }
                return;
            }
            let was = std::mem::replace(&mut state.borrow_mut().drag_drawing, false);
            if was {
                state.borrow_mut().s.drag_end();
                settings::save(&state);
            }
        });
    }
    area.add_controller(drag);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    {
        let (state, ui) = (state.clone(), ui.clone());
        scroll.connect_scroll(move |c, dx, dy| {
            let under = {
                let st = state.borrow();
                st.grid.pointer.and_then(|(x, y)| grid::cell_at(&st, x, y)).map(|h| h.0)
            };
            if let Some(i) = under {
                grid::activate(&state, &ui, i);
            }
            let mut st = state.borrow_mut();
            let pw = st.s.size.0 - AXIS_WIDTH;
            let precise = c.unit() == gdk::ScrollUnit::Surface;
            if st.s.locked {
                return glib::Propagation::Stop;
            }
            if dx.abs() > dy.abs() {
                let per_bar = (pw / st.s.chart.visible_count).max(0.5);
                st.s.chart.pan(-dx * if precise { 1.0 } else { 40.0 } / per_bar * per_bar, pw);
            } else {
                st.s.chart.zoom(1.0 + dy * if precise { 0.01 } else { 0.1 }, pw);
                drop(st);
                zoom::remember(&state);
                ui.area.queue_draw();
                return glib::Propagation::Stop;
            }
            drop(st);
            ui.area.queue_draw();
            glib::Propagation::Stop
        });
    }
    area.add_controller(scroll);
    let motion = gtk::EventControllerMotion::new();
    {
        let (state, ui) = (state.clone(), ui.clone());
        motion.connect_motion(move |_, x, y| {
            let mut st = state.borrow_mut();
            grid::hover(&mut st, Some((x, y)));
            grid::set_cursor(&ui.area, &st, x, y);
            legend::show(&ui, &st.s);
            drop(st);
            ui.area.queue_draw();
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        motion.connect_leave(move |_| {
            let mut st = state.borrow_mut();
            grid::hover(&mut st, None);
            legend::show(&ui, &st.s);
            drop(st);
            ui.area.queue_draw();
        });
    }
    area.add_controller(motion);
    let click = gtk::GestureClick::new();
    {
        let (state, ui, refresh_tools) = (state.clone(), ui.clone(), refresh_tools.clone());
        click.connect_released(move |_, n, x, y| {
            if n == 1 && grid::divider_at(&state.borrow(), x, y).is_none() {
                ui.area.grab_focus();
                if state.borrow().s.chart.active_tool.is_none() && events::click(&state, &ui, x, y) {
                    return;
                }
                let (x, y) = grid::local(&state.borrow(), x, y);
                let r = state.borrow_mut().s.tap(x, y, false);
                if r["placed"].as_bool() == Some(true) {
                    settings::save(&state);
                }
                // No drawing hit: a line, the volume or a profile, selected (Delete removes it).
                if r["consumed"] != true {
                    series::click(&state, x, y);
                }
                refresh_tools();
                ui.area.queue_draw();
            }
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        click.connect_pressed(move |_, n, x, y| {
            if n == 2 && grid::divider_even(&state, &ui, x, y) {
                return;
            }
            // A double-click on an indicator pane's axis: that pane fitted again.
            if n == 2 {
                let hit = {
                    let mut st = state.borrow_mut();
                    let (lx, ly) = grid::local(&st, x, y);
                    st.s.command(&json!({"cmd":"paneAxisReset","x":lx,"y":ly}))["pane"].is_u64()
                };
                if hit {
                    settings::save(&state);
                    ui.area.queue_draw();
                    return;
                }
            }
            // A double-click on the price axis: auto-fit back on.
            if n == 2 && scale::on_axis(&state.borrow(), x, y) {
                scale::reset(&state, &ui);
                return;
            }
            if n == 2 && state.borrow().s.chart.active_tool.is_none() {
                let mut st = state.borrow_mut();
                st.s.reset_view();
                drop(st);
                ui.area.queue_draw();
            }
        });
    }
    area.add_controller(click);
    // Right-click: the chart's menu (visual order, remove, reset view).
    series::install(&state, &ui);
    legend::install(&state, &ui);
    let right = gtk::GestureClick::builder().button(3).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        right.connect_pressed(move |_, _, x, y| {
            let (lx, ly) = grid::local(&state.borrow(), x, y);
            series::menu(&state, &ui, x, y, lx, ly);
        });
    }
    area.add_controller(right);
    // Escape stops placing a drawing; Delete removes the selected one.
    let keys = gtk::EventControllerKey::new();
    {
        let (state, ui, refresh_tools) = (state.clone(), ui.clone(), refresh_tools.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            let cmd = match key {
                gdk::Key::Escape => json!({"cmd":"setTool","tool":null}),
                gdk::Key::Delete | gdk::Key::BackSpace => {
                    if series::delete_selected(&state, &ui) {
                        return glib::Propagation::Stop;
                    }
                    json!({"cmd":"deleteSelected"})
                }
                // Typing a letter or digit on the chart starts a symbol search with it (as on the Mac).
                k => match k.to_unicode().filter(|c| c.is_ascii_alphanumeric()) {
                    Some(c) if (mods & (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK)).is_empty() => {
                        toolbar::search(&ui, Some(&c.to_ascii_uppercase().to_string()));
                        return glib::Propagation::Stop;
                    }
                    _ => return glib::Propagation::Proceed,
                },
            };
            state.borrow_mut().s.command(&cmd);
            settings::save(&state);
            refresh_tools();
            ui.area.queue_draw();
            glib::Propagation::Stop
        });
    }
    area.add_controller(keys);

    // Header controls.
    {
        let (state, ui) = (state.clone(), ui.clone());
        search::install(&state, &ui, &search);
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        type_drop.connect_selected_notify(move |d| {
            if ui.syncing.get() {
                return;
            }
            state.borrow_mut().s.chart.style.kind = ChartType::ALL[d.selected() as usize];
            settings::save(&state);
            ui.area.queue_draw();
        });
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        list.connect_row_activated(move |_, row| {
            let s = row.widget_name().to_string();
            if s.is_empty() {
                return;
            }
            state.borrow_mut().s.symbol = s;
            load(&state, &ui);
        });
    }
    // Light / dark follows the system.
    {
        // Weak: the style manager outlives the tab, which mustn't be kept (or redrawn) once closed.
        let (state, ui) = (Rc::downgrade(&state), Rc::downgrade(&ui));
        adw::StyleManager::default().connect_dark_notify(move |_| {
            let (Some(state), Some(ui)) = (state.upgrade(), ui.upgrade()) else { return };
            if !windows::all().iter().any(|(s, _)| Rc::ptr_eq(s, &state)) {
                return;
            }
            apply_theme(&mut state.borrow_mut());
            fill_list(&state, &ui);
            ui.area.queue_draw();
        });
    }

    if let Some(h) = env("CHARTIZER_HOVER") {
        let v: Vec<f64> = h.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if v.len() == 2 {
            state.borrow_mut().s.chart.hover = Some((v[0], v[1]));
        }
    }
    // Debug hook: CHARTIZER_WATCHLIST_OPS, a JSON array of watchlist edits applied at start (CI screenshots).
    // The first run writes the default lists; a file that doesn't read (half-written, a sync conflict) is left as
    // it is rather than replaced by the defaults.
    let mut save = crate::user_read(config_dir().join("watchlists.json")).is_none();
    if let Some(ops) = env("CHARTIZER_WATCHLIST_OPS").and_then(|j| serde_json::from_str::<Vec<serde_json::Value>>(&j).ok()) {
        // Once per config folder: a list it makes (by id) that is already there means the edits ran before.
        let done = ops.iter().any(|op| op["op"] == "newList" && op["id"].as_str().is_some_and(|id| state.borrow().lists.watchlists.iter().any(|w| w.id == id)));
        for op in ops.into_iter().filter(|_| !done) {
            state.borrow_mut().lists.apply(&op);
            save = true;
        }
        lists::rebuild_menu(&state, &ui);
    }
    if save {
        save_lists(&state.borrow().lists);
    }
    lists::collapse_hook(&state);
    lists::list_symbols_hook(&state);
    fill_list(&state, &ui);
    {
        // Quotes poll faster while the window is in front; minimised or shown again, the stream stops or starts
        // asking. Weak: a tab closed in a window that stays open isn't kept by the window's handlers.
        let restream = {
            let (state, ui) = (Rc::downgrade(&state), Rc::downgrade(&ui));
            move || {
                let (Some(state), Some(ui)) = (state.upgrade(), ui.upgrade()) else { return };
                if windows::all().iter().any(|(s, _)| Rc::ptr_eq(s, &state)) {
                    lists::stream_set(&state, &ui);
                }
            }
        };
        let r = restream.clone();
        window.connect_is_active_notify(move |_| r());
        window.connect_suspended_notify(move |_| restream());
    }
    window.present();
    tabs.set_selected_page(&page);
    // Debug hook: CHARTIZER_POPUP=lists | add | compare | studies | averages | row:N opens that menu (CI screenshots).
    if let Some(p) = env("CHARTIZER_POPUP") {
        let (state, ui, add_button, compare_btn, grid_btn, layout_btn, style_btn, feed_btn) = (state.clone(), ui.clone(), add_button.clone(), compare_btn.clone(), grid_btn.clone(), layout_btn.clone(), style_btn.clone(), feed_btn.clone());
        crate::ci::after(std::time::Duration::from_millis(1500), move || match p.as_str() {
            "lists" => ui.list_button.popup(),
            "studies" | "averages" => settings::open(&state, &ui, &p),
            "add" => add_button.popup(),
            "compare" => compare_btn.popup(),
            "style" => style_btn.popup(),
            "feed" => feed_btn.popup(),
            "grid" => grid_btn.popup(),
            "timeframes" => ui.tf.picker.popup(),
            "layouts" => layout_btn.popup(),
            "prefs" => prefs::open(&state, &ui),
            "shortcuts" => shortcuts::window(&ui.window).present(),
            "sync" => prefs::open_dialog(&state, &ui).set_visible_page_name("sync"),
            "prefs-appearance" => prefs::open_dialog(&state, &ui).set_visible_page_name("appearance"),
            "prefs-chart" => prefs::open_dialog(&state, &ui).set_visible_page_name("chart"),
            "data-sources" => prefs::open_dialog(&state, &ui).set_visible_page_name("data-sources"),
            "theme-edit" => themes::open_editor_hook(&state, &ui),
            "financials" => financials::open(&state, &ui),
            "curve" => curve::open(&state, &ui),
            "options" => options::open(&state, &ui),
            "portfolios" => portfolios::open(&state, &ui),
            "screener" => screener::open(&state, &ui),
            r if r.starts_with("row:") => {
                if let Ok(i) = r[4..].parse::<usize>() {
                    if let Some(row) = ui.list.row_at_index(i as i32) {
                        lists::open_row_menu(&state, &row, i, 120.0, 20.0);
                    }
                }
            }
            _ => {}
        });
    }
    // Debug hook: CHARTIZER_SEARCH=text types into the search field (CI screenshots).
    if let Some(q) = env("CHARTIZER_SEARCH") {
        let ui = ui.clone();
        crate::ci::after(std::time::Duration::from_millis(1500), move || toolbar::search(&ui, Some(&q)));
    }
    // Debug hook: CHARTIZER_IMPORT=<file> merges an exported settings file in at start (Settings > Sync > Import…).
    if let Some(p) = env("CHARTIZER_IMPORT") {
        println!("{}", sync::import_from(&state, &ui, &p));
    }
    load(&state, &ui);
    windows::add(&state, &ui);
    if first {
        ci::ready_hook();
        grid::restore(&state, &ui);
        control::init(&state, &ui);
        sync::init(&state, &ui);
        sources::init();
        lists::start_stream(&state, &ui);
    }
    HOOKS_OFF.with(|h| h.set(false));
    (state, ui)
}

fn main() -> glib::ExitCode {
    paint::register_measure();
    // GTK 4.14's default renderer draws no symbolic icons on software OpenGL (a virtual machine without 3D): every
    // icon button came out blank. Its older OpenGL renderer draws them; a renderer the person chose is left alone.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "gl");
    }
    let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_activate(build);
    app.run_with_args::<&str>(&[])
}

#[cfg(test)]
mod tests {
    /// Group titles and toasts are Pango markup: the core's "8 EMAs & MAs" blanked its heading on Linux.
    #[test]
    fn escaped_text_parses_as_markup_and_reads_back() {
        assert!(gtk::pango::parse_markup("8 EMAs & MAs", '\0').is_err());
        for t in ["8 EMAs & MAs", "P&L on <date>", "a > b", "Plain"] {
            let (_, text, _) = gtk::pango::parse_markup(&super::esc(t), '\0').expect("valid markup");
            assert_eq!(text, t);
        }
    }
}
