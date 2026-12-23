//! Chartizer for Linux: GTK 4 and libadwaita on the shared Rust core. The chart is the core's draw list painted with
//! Cairo; everything around it (header bar, sidebar, menus) is native libadwaita.
//!
//! Debug hooks: hooks.rs, and those the core reads itself (docs/dev.md).

mod app;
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
mod hooks;
mod legend;
mod search;
mod dates;
mod draw_tools;
mod lists;
mod logos;
mod paint;
mod panel_symbol;
mod picker;
mod pointer;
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
mod widgets;
mod windows;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "io.github.chartizer.Chartizer";

/// A label, tooltip or prompt from the core's table (words.rs), the same words in every app.
pub(crate) fn w(key: &str) -> &'static str {
    static TABLE: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| chartizer_core::words::all("linux"))[key].as_str().unwrap_or_default()
}

/// Text for a place GTK reads as Pango markup (preferences group titles and descriptions, a label's `set_markup`):
/// "&", "<" and ">" escaped, so "8 EMAs & MAs" shows instead of a blank heading and a markup warning.
pub(crate) fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

/// A panel (Options, Financials, Portfolios, Screener, a futures curve) as a dialog over the chart window, as the
/// Mac's sheets are: it asks for `w` × `h` and gets what the window leaves, with a margin around it; in a very narrow
/// window libadwaita shows it as a bottom sheet. Present it with `present(Some(&ui.window))`.
pub(crate) fn panel_dialog(ui: &Ui, title: &str, w: i32, h: i32) -> adw::Dialog {
    let (ww, wh) = (ui.window.width(), ui.window.height());
    let fit = |want: i32, room: i32| if room > 0 { want.min(room - 64).max(360) } else { want };
    adw::Dialog::builder().title(title).content_width(fit(w, ww)).content_height(fit(h, wh)).follows_content_size(false).build()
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

/// A toast showing `text` as is (toasts read their title as markup by default).
pub(crate) fn toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}

pub(crate) fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

pub(crate) fn config_dir() -> PathBuf {
    glib::user_config_dir().join("chartizer")
}

/// Runs `f` (dark?) each time the app turns light or dark while `dialog` is open.
pub(crate) fn on_dark_change(dialog: &adw::Dialog, f: impl Fn(bool) + 'static) {
    let style = adw::StyleManager::default();
    let id = std::cell::Cell::new(Some(style.connect_dark_notify(move |s| f(s.is_dark()))));
    dialog.connect_closed(move |_| {
        if let Some(id) = id.take() {
            style.disconnect(id);
        }
    });
}

/// A chart tab: one of the core's windows, a page in a native one.
pub(crate) struct Ui {
    /// The core's id of it, and its last word on it (app.rs).
    id: String,
    view: RefCell<Value>,
    /// Where its charts were drawn last (grid.rs).
    grid: RefCell<grid::Grid>,
    /// The tabs it shares a native window with (the core's name for them).
    group: RefCell<Option<String>>,
    /// Whether it is in front, and on the screen, as the core last heard.
    seen: Cell<Option<(bool, bool)>>,
    area: gtk::DrawingArea,
    /// Why the last load failed, while the bars from before are still drawn.
    failed: RefCell<Option<adw::Toast>>,
    /// A new accessible label for the chart is on its way (legend::speak).
    speaking: Cell<bool>,
    /// The marks on the charts with a timeframe of their own (grid.rs).
    pins: grid::Pins,
    legend: gtk::Label,
    list: gtk::ListBox,
    /// The shown list as the core has it (`listView`), and its rows' widgets.
    list_view: RefCell<Value>,
    rows: RefCell<Vec<lists::Row>>,
    toast: adw::ToastOverlay,
    window: adw::ApplicationWindow,
    list_button: gtk::MenuButton,
    add_button: gtk::Button,
    /// The lists side by side (lists.rs `rebuild_tabs`).
    list_tabs: gtk::Box,
    legend_box: gtk::Box,
    /// The legend's indicator rows and the button that folds them (legend.rs).
    legend_rows: gtk::Box,
    /// The indicator panes' own legend lines (legend.rs).
    pane_rows: legend::PaneRows,
    /// The earnings and dividends of the bar the legend reads.
    legend_events: gtk::Box,
    legend_fold: gtk::Button,
    /// The starred timeframes' chips and the full picker.
    tf: timeframes::Widgets,
    /// The scale toggles at the chart's bottom right.
    scale: scale::Capsule,
    type_drop: gtk::DropDown,
    /// What it lists (style::types).
    types: Vec<(String, String)>,
    /// Why the chart is a line whatever the type, beside it.
    type_note: gtk::Label,
    /// Set while the header follows the active chart, so its handlers don't act.
    syncing: Cell<bool>,
    /// Sets the indicator checkboxes from the active chart.
    refresh_studies: RefCell<Option<Rc<dyn Fn()>>>,
    /// Compare chips under the legend, and the same list in the Compare popover.
    compare_chips: gtk::Box,
    compare_list: gtk::Box,
    /// Syncs the drawing toolbar with the core (set once the toolbar exists).
    refresh_tools: RefCell<Option<Rc<dyn Fn()>>>,
    /// The menus that something else opens too (a shortcut, a debug hook), by name.
    popups: RefCell<HashMap<&'static str, gtk::MenuButton>>,
    /// The chart's source and its funding line (feeds.rs).
    source: feeds::Source,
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
    /// The window's tabs (AdwTabView; the tab bar shows from two tabs).
    tabs: adw::TabView,
}

impl Ui {
    /// Gives a window action the core's shortcut `id`.
    pub(crate) fn accel(&self, action: &str, id: &str) {
        for k in shortcuts::accels(id) {
            if let Some(t) = gtk::ShortcutTrigger::parse_string(&k) {
                self.shortcuts.add_shortcut(gtk::Shortcut::new(Some(t), Some(gtk::NamedAction::new(action))));
            }
        }
    }

    /// This tab's page in its window.
    pub(crate) fn page(&self) -> adw::TabPage {
        self.tabs.page(&self.root)
    }
}

/// The windows open last time; started again while it runs, the window there comes to the front.
fn start(app: &adw::Application) {
    if let Some(w) = app.active_window() {
        return w.present();
    }
    prefs::appearance();
    adw::StyleManager::default().connect_dark_notify(|_| windows::all().iter().for_each(|u| u.set_dark()));
    let saved = chartizer_ffi::call(&json!({"fn": "windowSaved"}));
    let open = saved["windows"].as_array().map_or(&[][..], |w| w);
    // A capture is of the first window alone.
    let alone = env("CHARTIZER_SCREENSHOT").is_some() || env("CHARTIZER_POPUP").is_some();
    windows::arrange(if alone { &open[..1] } else { open });
    if let Some(ui) = windows::all().first() {
        hooks::install(ui);
    }
    ci::ready_hook();
    control::init();
    sources::init();
    app::listen();
}

/// The core's window `id` as a chart tab: in a native window of its own, or beside another tab.
pub(crate) fn build_tab(id: &str, beside: Option<&Rc<Ui>>) -> Rc<Ui> {
    let view = chartizer_ffi::call(&json!({"fn": "windowOpen", "window": id, "dark": adw::StyleManager::default().is_dark()}));

    // The chart, with what lies over it.
    let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).focusable(true).accessible_role(gtk::AccessibleRole::Img).build();
    let overlay = gtk::Overlay::builder().child(&area).build();
    // Ellipsized: the legend stays within its chart, left of the price axis (grid.rs).
    let legend = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).valign(gtk::Align::Start).margin_start(10).margin_top(6).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["numeric"]).can_target(false).build();
    let compare_chips = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_start(6).halign(gtk::Align::Start).build();
    let legend_events = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(6).halign(gtk::Align::Start).can_target(false).build();
    let legend_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Start).valign(gtk::Align::Start).build();
    let (legend_rows, legend_fold) = legend::widgets();
    let broker_warning = gtk::Button::builder().visible(false).css_classes(["flat", "error", "caption"]).tooltip_text(w("reconnectHelp")).build();
    let source = feeds::source(&broker_warning);
    legend_box.append(&legend);
    for part in [legend_rows.upcast_ref::<gtk::Widget>(), legend_fold.upcast_ref(), compare_chips.upcast_ref(), legend_events.upcast_ref(), source.line.upcast_ref()] {
        legend_box.append(part);
    }
    let scale = scale::capsule();
    for over in [&legend_box, &scale.widget] {
        overlay.add_overlay(over);
    }
    overlay.add_overlay(&scale.zone);
    overlay.add_overlay(&source.row);

    // Sidebar: the watchlist, under a title row of its own (the window's header runs across the top).
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
    let scroller = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let list_button = gtk::MenuButton::builder().css_classes(["flat", "heading"]).tooltip_text(w("watchlists")).build();
    let add_button = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).build();
    let side_header = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(6).margin_end(6).margin_top(6).margin_bottom(4).build();
    side_header.append(&list_button);
    side_header.append(&gtk::Box::builder().hexpand(true).build());
    side_header.append(&add_button);
    let list_tabs = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).margin_start(10).margin_end(10).margin_bottom(6).css_classes(["list-tabs"]).build();
    let side = adw::ToolbarView::new();
    side.add_top_bar(&side_header);
    side.add_top_bar(&gtk::ScrolledWindow::builder().child(&list_tabs).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).build());
    side.add_top_bar(&lists::column_header());
    side.set_content(Some(&scroller));

    // Header bar.
    let search = panel_symbol::entry(w("searchPrompt"));
    search.set_width_chars(14);
    let types = style::types(&view);
    let type_drop = gtk::DropDown::from_strings(&types.iter().map(|t| t.1.as_str()).collect::<Vec<_>>());
    let type_note = gtk::Label::builder().css_classes(["caption", "dim-label"]).margin_start(6).visible(false).build();
    let header = adw::HeaderBar::new();
    // No window title in the middle, which would take width from the controls (the window manager still has it).
    header.set_show_title(false);
    // As wide as the header, to fit the bar to (toolbar::fit).
    let ruler = gtk::DrawingArea::builder().hexpand(true).content_height(0).build();
    let root = adw::ToolbarView::new();
    root.add_top_bar(&header);
    root.add_top_bar(&ruler);
    let toast = adw::ToastOverlay::new();
    root.set_content(Some(&toast));

    // The watchlist on the right, as on the Mac.
    let split = adw::OverlaySplitView::builder().sidebar(&lists::resizable(&side)).content(&overlay).sidebar_position(gtk::PackType::End).build();
    toast.set_child(Some(&split));
    let actions = gio::SimpleActionGroup::new();
    root.insert_action_group("win", Some(&actions));
    let shortcuts = gtk::ShortcutController::new();
    root.add_controller(shortcuts.clone());
    let (window, tabs) = beside.map_or_else(|| native_window(&view["frame"]), |b| (b.window.clone(), b.tabs.clone()));
    match beside.map(|b| b.page()) {
        Some(p) => tabs.add_page(&root, Some(&p)),
        None => tabs.append(&root),
    };

    let ui = Rc::new(Ui {
        id: id.to_string(), view: Default::default(), grid: Default::default(), group: Default::default(), seen: Default::default(), failed: Default::default(),
        speaking: Default::default(), pins: Default::default(), list_view: Default::default(), rows: Default::default(), pane_rows: Default::default(),
        syncing: Default::default(), refresh_studies: Default::default(), refresh_tools: Default::default(), popups: Default::default(),
        compare_list: gtk::Box::new(gtk::Orientation::Vertical, 2), bar: toolbar::Toolbar::new(&search), tf: timeframes::widgets(),
        area, legend, list, toast, window, list_button, add_button, list_tabs, legend_box, legend_rows, legend_events, legend_fold, scale, type_drop, types, type_note,
        compare_chips, source, split, search, root, actions, shortcuts, tabs,
    });
    // "Reconnect <broker>" when a broker has ended a sign-in (sources.rs).
    ui.root.add_top_bar(&sources::reconnect_bar(&ui, &broker_warning));
    fill_header(&ui, &header, &ruler);
    grid::install_pins(&ui);
    legend::install(&ui);
    series::install(&ui);
    pointer::install(&ui);
    feeds::install(&ui);
    lists::install(&ui);
    search::install(&ui);
    let tools = draw_tools::build(&ui);
    overlay.add_overlay(&tools.widget);
    ui.refresh_tools.replace(Some(tools.refresh));
    let u = Rc::downgrade(&ui);
    ui.area.set_draw_func(move |_, cr, w, h| if let Some(ui) = u.upgrade() { grid::paint(&ui, cr, w as f64, h as f64) });
    ui.show(view);
    lists::show(&ui);
    ui
}

/// A native window for tabs, as large as it was (CHARTIZER_WINDOW_SIZE=WxH: for the checks of a narrow one).
fn native_window(frame: &Value) -> (adw::ApplicationWindow, adw::TabView) {
    let tabs = adw::TabView::new();
    let body = adw::ToolbarView::new();
    body.add_top_bar(&adw::TabBar::builder().view(&tabs).autohide(true).build());
    body.set_content(Some(&tabs));
    let size = match env("CHARTIZER_WINDOW_SIZE").and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))) {
        Some(asked) => asked,
        None => (frame[2].as_i64().unwrap_or(1360) as i32, frame[3].as_i64().unwrap_or(860) as i32),
    };
    // Never narrower than the fully folded toolbar needs (800 px with a crypto feed's button).
    let window = adw::ApplicationWindow::builder().title("Chartizer").default_width(size.0).default_height(size.1).width_request(800).height_request(400).content(&body).build();
    window.set_application(gio::Application::default().and_downcast_ref::<gtk::Application>());
    close_dialogs_outside(&window);
    (window, tabs)
}

/// The header in the Mac's order: symbol and compare | timeframes | chart type, style, layout, grid, watchlist, indicators
/// | panels; the quote, reload and the main menu at the right. And the window's actions with the core's shortcuts.
fn fill_header(ui: &Rc<Ui>, header: &adw::HeaderBar, ruler: &gtk::DrawingArea) {
    let bar = &ui.bar;
    // The left-hand controls in one row that scrolls sideways when even the folded bar (toolbar.rs) is short of room: the
    // header's minimum width then stays below the window's.
    header.pack_start(&gtk::ScrolledWindow::builder().child(&bar.start).hscrollbar_policy(gtk::PolicyType::External).vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_width(true).propagate_natural_height(true).min_content_width(48).build());
    let group = || gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).css_classes(["bar-group"]).build();
    let (tf_box, tools_box) = (group(), group());
    tf_box.append(&ui.tf.chips);
    tf_box.append(&ui.tf.picker);
    let (type_box, note_box) = (gtk::Box::default(), gtk::Box::default());
    note_box.append(&ui.type_note);
    type_box.append(&ui.type_drop);
    type_box.append(&note_box);
    bar.fold_at(&type_box, toolbar::TYPE_GONE);
    bar.fold_at(&note_box, 1);
    let settings_btn = gtk::Button::builder().icon_name("emblem-system-symbolic").tooltip_text(w("indicatorSettingsHelp")).build();
    // Gone with the chart type in the narrowest header: the Indicators menu's Settings… opens the same page.
    bar.fold_at(&settings_btn, toolbar::TYPE_GONE);
    let u = ui.clone();
    settings_btn.connect_clicked(move |_| settings::open(&u, "studies"));
    let (compare, style, layout, grid, indicators) = (compare::button(ui), style::button(ui), grid::layout_button(ui), grid::grid_button(ui), indicators(ui));
    for part in [type_box.upcast_ref::<gtk::Widget>(), style.upcast_ref(), layout.upcast_ref(), grid.upcast_ref(), bar.watch.upcast_ref(), indicators.upcast_ref(), settings_btn.upcast_ref()] {
        tools_box.append(part);
    }
    for part in [bar.stack.upcast_ref::<gtk::Widget>(), bar.contract.upcast_ref(), compare.upcast_ref(), tf_box.upcast_ref(), tools_box.upcast_ref(), bar.panels.upcast_ref()] {
        bar.start.append(part);
    }
    let menus = [("lists", &ui.list_button), ("compare", &compare), ("style", &style), ("feed", &ui.source.menu), ("grid", &grid), ("timeframes", &ui.tf.picker), ("layouts", &layout), ("indicators", &indicators)];
    ui.popups.borrow_mut().extend(menus.map(|(k, b)| (k, b.clone())));
    let u = ui.clone();
    ui.type_drop.connect_selected_notify(move |d| {
        if !u.syncing.get() {
            series::run(&u, &format!("type:{}", u.types[d.selected() as usize].0), "");
        }
    });
    timeframes::install(ui);
    scale::install(ui);
    toolbar::install(ui, ruler);

    let add = |name: &str, shortcut: &str, f: fn(&Rc<Ui>)| {
        let a = gio::SimpleAction::new(name, None);
        let u = ui.clone();
        a.connect_activate(move |_, _| f(&u));
        ui.actions.add_action(&a);
        ui.accel(&format!("win.{name}"), shortcut);
    };
    // The panels by the core's names (menus.rs `panels`).
    add("settings", "settings", prefs::open);
    add("financials", "financials", |ui| financials::open(ui, None));
    add("curve", "curve", curve::open);
    add("options", "options", options::open);
    add("portfolios", "portfolios", portfolios::open);
    add("screener", "screener", |ui| screener::open(ui, None));
    add("symbol-search", "search", |u| toolbar::search(u, None));
    add("reload", "reload", |u| _ = u.does(json!({"op": "reload"})));
    add("new-window", "newWindow", |u| windows::open(u, false, None));
    add("new-tab", "newTab", |u| windows::open(u, true, None));
    add("compare", "compare", |u| u.popups.borrow()["compare"].popup());
    add("indicators", "indicators", |u| u.popups.borrow()["indicators"].popup());
    add("show-shortcuts", "shortcuts", |u| shortcuts::window(&u.window).present());
    // A text field keeps its own undo.
    add("undo", "undo", |u| if !typing(u) { windows::undo(u, false) });
    add("redo", "redo", |u| if !typing(u) { windows::undo(u, true) });
    ui.accel("win.layout-save", "saveLayout");
    // Typing anywhere in the tab but in a field starts a symbol search with it.
    let keys = gtk::EventControllerKey::new();
    let u = ui.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let held = mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
        let start = key.to_unicode().filter(|_| !held && !typing(&u)).and_then(|c| chartizer_core::search::starts(&c.to_string()));
        let Some(q) = start else { return glib::Propagation::Proceed };
        toolbar::search(&u, Some(&q));
        glib::Propagation::Stop
    });
    ui.root.add_controller(keys);

    // The primary menu.
    let menu = gio::Menu::new();
    let section = |items: &[(&str, &str)]| {
        let m = gio::Menu::new();
        items.iter().for_each(|(title, action)| m.append(Some(title), Some(&format!("win.{action}"))));
        menu.append_section(None, &m);
    };
    let panels = chartizer_core::menus::panels(&Value::Null);
    section(&panels.as_array().into_iter().flatten().map(|p| (widgets::text(p, "title"), widgets::text(p, "id"))).collect::<Vec<_>>());
    section(&[(w("newWindow"), "new-window"), (w("newTab"), "new-tab")]);
    section(&[(w("undo"), "undo"), (w("redo"), "redo")]);
    section(&[(w("settings"), "settings"), (w("keyboardShortcuts"), "show-shortcuts")]);
    header.pack_end(&gtk::MenuButton::builder().icon_name("open-menu-symbolic").tooltip_text(w("mainMenu")).menu_model(&menu).primary(true).build());
    header.pack_end(&bar.reload);
    header.pack_end(&bar.quote);
}

/// Whether a text field has the keys.
fn typing(ui: &Ui) -> bool {
    gtk::prelude::GtkWindowExt::focus(&ui.window).is_some_and(|w| w.is::<gtk::Editable>() || w.is::<gtk::TextView>())
}

/// The Indicators button: "Settings…" (their inputs), a search, then the core's rows (picker.rs).
fn indicators(ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).build();
    let scroll = gtk::ScrolledWindow::builder().child(&body).min_content_height(420).min_content_width(340).hscrollbar_policy(gtk::PolicyType::Never).build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    let settings = gtk::Button::builder().label(w("settingsMore")).css_classes(["flat"]).margin_start(6).margin_end(6).build();
    let search = gtk::SearchEntry::builder().placeholder_text(w("searchIndicators")).margin_start(6).margin_end(6).build();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&settings);
    body.append(&search);
    body.append(&list);
    let (u, p) = (ui.clone(), pop.clone());
    settings.connect_clicked(move |_| {
        p.popdown();
        settings::open(&u, "studies");
    });
    let fill: Rc<dyn Fn()> = {
        let (u, pop, search) = (ui.clone(), pop.clone(), search.clone());
        Rc::new(move || picker::fill(&list, &search.text(), &pop, &u))
    };
    let f = fill.clone();
    search.connect_search_changed(move |_| f());
    ui.refresh_studies.replace(Some(fill));
    let label = ui.bar.labelled(&toolbar::icon("indicators"), w("indicators"), 2);
    gtk::MenuButton::builder().child(&label).popover(&pop).css_classes(["flat"]).tooltip_text(w("indicatorsHelp")).build()
}

fn main() -> glib::ExitCode {
    paint::register_measure();
    app::open();
    // GTK 4.14's default renderer draws no symbolic icons on software OpenGL (a virtual machine without 3D): every
    // icon button came out blank. Its older OpenGL renderer draws them; a renderer the person chose is left alone.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "gl");
    }
    // One copy on the person's files: two would write over each other's lists. A copy with a settings folder of its own
    // (the checks') runs beside it.
    let own = config_dir() != glib::home_dir().join(".config/chartizer");
    let flags = if own { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let app = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_activate(start);
    app.connect_shutdown(|_| {
        chartizer_ffi::call(&json!({"fn": "flush"}));
    });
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
