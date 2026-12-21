//! Lines, volume, profiles and panes on the chart as things to click (ChartView's seriesHit, legend and chart menus):
//! a click selects what it hits (drawn stronger; Delete removes it, the volume and the moving averages too), and the
//! chart's right-click menu is the core's (menus.rs `chart`, the session's "chartMenu"). The core does the hit test
//! and the order (`seriesAt`, `layers`, `moveLayer`, `removeSeries`); the order is saved in prefs.json "chart.layers".

use crate::{config_dir, settings, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// Selects what a click at (x, y) (the chart's own coordinates) hits, when it hit no drawing.
pub fn click(state: &Shared, x: f64, y: f64) {
    let mut st = state.borrow_mut();
    if st.s.chart.active_tool.is_some() || st.s.chart.selected.is_some() {
        if st.s.chart.selected.is_some() {
            st.s.command(&json!({"cmd":"selectSeries","key":null}));
        }
        return;
    }
    let mut key = st.s.command(&json!({"cmd":"seriesAt","x":x,"y":y}))["key"].clone();
    // A click in an indicator pane (not on a line of the price chart) selects that indicator (ChartView.tap).
    if key.is_null() {
        key = st.s.command(&json!({"cmd":"paneAt","x":x,"y":y}))["key"].clone();
    }
    st.s.command(&json!({"cmd":"selectSeries","key":key}));
}

/// Delete: the selected series, if any (true when one was removed).
pub fn delete_selected(state: &Shared, ui: &Rc<Ui>) -> bool {
    let Some(key) = state.borrow().s.chart.selected_series.clone() else { return false };
    remove(state, ui, &key);
    true
}

fn remove(state: &Shared, ui: &Rc<Ui>, key: &str) {
    let r = state.borrow_mut().s.command(&json!({"cmd":"removeSeries","key":key}));
    if r["prefs"] == true {
        let v = state.borrow().s.prefs.to_json();
        crate::prefs::apply_all(state, &v);
        crate::prefs::save(state);
    }
    settings::save(state);
    crate::grid::sync_ui(state, ui);
}

/// Saves the visual order (prefs.json "chart.layers", removed when it is the shipped order, as the Mac does) and gives
/// it to every chart of the grid.
fn save_layers(state: &Shared, layers: &Value) {
    let p = config_dir().join("prefs.json");
    let mut m = crate::user_read(&p).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default();
    if layers.as_array().is_some_and(|a| !a.is_empty()) {
        m.insert("chart.layers".into(), layers.clone());
    } else {
        m.remove("chart.layers");
    }
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(&p, chartizer_core::prefs::file_text(&m));
    crate::undo::changed();
    crate::prefs::apply_all(state, &json!({"chart.layers": layers}));
}

/// The actions the chart's and the legend's menu items run (installed once on the window): "win.chart-menu" with
/// the core's item id, "win.legend-menu" with "<key>|<id>".
pub fn install(state: &Shared, ui: &Rc<Ui>) {
    let a = gio::SimpleAction::new("chart-menu", Some(glib::VariantTy::STRING));
    let (st, u) = (state.clone(), ui.clone());
    a.connect_activate(move |_, v| run(&st, &u, &v.and_then(|v| v.get::<String>()).unwrap_or_default()));
    ui.actions.add_action(&a);
    let a = gio::SimpleAction::new("legend-menu", Some(glib::VariantTy::STRING));
    let (st, u) = (state.clone(), ui.clone());
    a.connect_activate(move |_, v| run_legend(&st, &u, &v.and_then(|v| v.get::<String>()).unwrap_or_default()));
    ui.actions.add_action(&a);
}

/// Runs a chart-menu item by its id ("layer:<move>:<key>", "remove:<key>", "anchorVwap:<time>" carry their argument).
fn run(state: &Shared, ui: &Rc<Ui>, id: &str) {
    let (head, arg) = id.split_once(':').unwrap_or((id, ""));
    let cmd = match head {
        "layer" | "layerReset" => {
            let cmd = match arg.split_once(':') {
                Some((mv, key)) => json!({"cmd":"moveLayer","key":key,"move":mv}),
                None => json!({"cmd":"moveLayer","reset":true}),
            };
            let r = state.borrow_mut().s.command(&cmd);
            if r["ok"] == true {
                save_layers(state, &r["layers"]);
                ui.area.queue_draw();
            }
            return;
        }
        "remove" => return remove(state, ui, arg),
        "resetView" => {
            state.borrow_mut().s.reset_view();
            ui.area.queue_draw();
            return;
        }
        // The core's own tools, run as the person's change (saved, and a step of their undo).
        "anchorVwap" => {
            crate::control::run_own(state, ui, json!({"command":"add_indicator","args":{"name":"VWAP","anchor":arg}}));
            return;
        }
        "priceUp" | "priceDown" => {
            let dir = if head == "priceUp" { "up" } else { "down" };
            crate::control::run_own(state, ui, json!({"command":"move_pane","args":{"id":"price","direction":dir}}));
            return;
        }
        "deleteDrawing" => json!({"cmd":"deleteSelected"}),
        "clearCompares" => json!({"cmd":"clearCompares"}),
        _ => return,
    };
    state.borrow_mut().s.command(&cmd);
    settings::save(state);
    crate::grid::sync_ui(state, ui);
}

/// A legend line's menu (menus.rs `legend`) for `key`, pointing at (x, y) in the chart's area.
pub fn legend_menu(state: &Shared, ui: &Rc<Ui>, key: &str, x: f64, y: f64) {
    let items = state.borrow_mut().s.command(&json!({"cmd":"legendMenu","key":key}))["items"].clone();
    let k = key.to_string();
    let menu = crate::lists::core_menu(&items, &|id| Some(("win.legend-menu", format!("{k}|{id}"))));
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.set_parent(&ui.area);
    pop.set_has_arrow(false);
    pop.set_halign(gtk::Align::Start);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// Runs a legend menu's item ("<key>|<id>"): its own items, else the chart menu's (visual order, remove).
fn run_legend(state: &Shared, ui: &Rc<Ui>, arg: &str) {
    let Some((key, id)) = arg.split_once('|') else { return };
    let key = if key.starts_with("ma:") { "ma" } else { key };
    match id {
        "paneUp" | "paneDown" => {
            let dir = if id == "paneUp" { "up" } else { "down" };
            crate::control::run_own(state, ui, json!({"command":"move_pane","args":{"id":key.trim_start_matches("st:"),"direction":dir}}));
        }
        // The one indicator's (or the averages') settings, as the Mac's popover.
        "settings" => crate::settings::open(state, ui, key),
        "toggleHidden" => {
            // One setting for every chart of the grid.
            let r = state.borrow_mut().s.command(&json!({"cmd": "setHidden", "key": key}));
            crate::prefs::apply_all(state, &r["prefs"]);
            crate::prefs::save(state);
            crate::legend::refresh(state, ui);
            ui.area.queue_draw();
        }
        _ => run(state, ui, id),
    }
}

/// The chart's menu at (x, y) (the drawing area's coordinates; `lx`, `ly` the active chart's own).
pub fn menu(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64, lx: f64, ly: f64) {
    let items = {
        let mut st = state.borrow_mut();
        let items = st.s.command(&json!({"cmd":"chartMenu","x":lx,"y":ly}))["items"].clone();
        // A right-click selects the line or pane it's on, as a click would (drawn stronger).
        if st.s.chart.selected.is_none() {
            let hit = st.s.command(&json!({"cmd":"seriesAt","x":lx,"y":ly}))["key"].as_str().map(String::from)
                .or_else(|| st.s.command(&json!({"cmd":"paneAt","x":lx,"y":ly}))["key"].as_str().map(String::from));
            if let Some(k) = hit {
                st.s.command(&json!({"cmd":"selectSeries","key":k}));
            }
        }
        items
    };
    ui.area.queue_draw();
    let menu = crate::lists::core_menu(&items, &|id| Some(("win.chart-menu", id.to_string())));
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.set_parent(&ui.area);
    pop.set_has_arrow(false);
    pop.set_halign(gtk::Align::Start);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
    if crate::env("CHARTIZER_CHART_MENU").is_some() {
        let p2 = pop.clone();
        crate::ci::after(std::time::Duration::from_millis(500), move || eprintln!("chart menu shown: {}", p2.is_visible()));
    }
}

/// Debug hook CHARTIZER_CHART_MENU=volume | pane | line (once, after the first load): the chart's menu opened over the volume
/// of a recent bar, in the bottom indicator pane, or on the first line (a moving average or an overlay indicator) found
/// down a recent bar, which it selects as a click there would (CI screenshots).
pub fn debug_hook(state: &Shared, ui: &Rc<Ui>) {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let Some(which) = crate::env("CHARTIZER_CHART_MENU").filter(|w| w == "volume" || w == "pane" || w == "line") else { return };
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    let (state, ui) = (state.clone(), ui.clone());
    crate::ci::after(std::time::Duration::from_millis(2500), move || {
        let p = {
            let mut st = state.borrow_mut();
            let plot = st.s.chart.plot_rect(st.s.size.0, st.s.size.1);
            // "pane": in the bottom indicator pane, just above the time axis.
            let y = if which == "pane" { st.s.size.1 - st.s.chart.time_axis_height() - 25.0 } else { plot.max_y() - 2.0 };
            let at = st.s.chart.frame(plot).map(|f| (f.x((f.end.max(40) - 40) as f64), y));
            match at {
                // "line": the first point down that bar where a line (not the volume) is hit.
                Some((x, _)) if which == "line" => {
                    let (top, bottom) = (plot.y as i64, plot.max_y() as i64);
                    (top..bottom).map(|y| y as f64).find(|&y| {
                        st.s.command(&json!({"cmd":"seriesAt","x":x,"y":y}))["key"].as_str().is_some_and(|k| !k.is_empty() && k != "volume")
                    }).map(|y| (x, y))
                }
                p => p,
            }
        };
        if let Some((x, y)) = p {
            menu(&state, &ui, x, y, x, y);
        }
    });
}
