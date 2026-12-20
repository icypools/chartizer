//! Lines, volume, profiles and panes on the chart as things to click (ChartView's seriesHit, legend and chart menus):
//! a click selects what it hits (drawn stronger; Delete removes it, the volume and the moving averages too), and the chart's right-click
//! menu has Delete drawing, "Visual order: <item>" (bring to front / forward, send backward / to back, Reset order),
//! "Arrange all (front to back)", Remove, Reset chart view and Remove all compares. The core does the hit test and the
//! order (`seriesAt`, `layers`, `moveLayer`, `removeSeries`); the order is saved in prefs.json "chart.layers".

use crate::{config_dir, settings, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

const MOVES: [(&str, &str); 4] = [("front", "Bring to front"), ("forward", "Bring forward"), ("backward", "Send backward"), ("back", "Send to back")];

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

/// The actions the menu's items run (installed once on the window).
pub fn install(state: &Shared, ui: &Rc<Ui>) {
    let add = |name: &str, f: Box<dyn Fn(Option<String>)>| {
        let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        a.connect_activate(move |_, v| f(v.and_then(|v| v.get::<String>())));
        ui.actions.add_action(&a);
    };
    {
        let (state, ui) = (state.clone(), ui.clone());
        add(
            "layer-move",
            Box::new(move |v| {
                let v = v.unwrap_or_default();
                let cmd = match v.split_once('|') {
                    Some((key, mv)) => json!({"cmd":"moveLayer","key":key,"move":mv}),
                    None => json!({"cmd":"moveLayer","reset":true}),
                };
                let r = state.borrow_mut().s.command(&cmd);
                if r["ok"] == true {
                    save_layers(&state, &r["layers"]);
                    ui.area.queue_draw();
                }
            }),
        );
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        add("series-remove", Box::new(move |v| remove(&state, &ui, &v.unwrap_or_default())));
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        add(
            "chart-menu",
            Box::new(move |v| {
                let cmd = match v.as_deref() {
                    Some("reset-view") => {
                        state.borrow_mut().s.reset_view();
                        ui.area.queue_draw();
                        return;
                    }
                    Some("delete-drawing") => json!({"cmd":"deleteSelected"}),
                    Some("clear-compares") => json!({"cmd":"clearCompares"}),
                    // The core's own tools, run as the person's change (saved, and a step of their undo).
                    Some(a) if a.starts_with("anchor-vwap:") => {
                        let t = a["anchor-vwap:".len()..].to_string();
                        crate::control::run_own(&state, &ui, json!({"command":"add_indicator","args":{"name":"VWAP","anchor":t}}));
                        return;
                    }
                    Some(d @ ("price-up" | "price-down")) => {
                        let dir = if d == "price-up" { "up" } else { "down" };
                        crate::control::run_own(&state, &ui, json!({"command":"move_pane","args":{"id":"price","direction":dir}}));
                        return;
                    }
                    _ => return,
                };
                state.borrow_mut().s.command(&cmd);
                settings::save(&state);
                crate::grid::sync_ui(&state, &ui);
            }),
        );
    }
}

fn moves_menu(key: &str, moves: &Value, custom: bool) -> gio::Menu {
    let m = gio::Menu::new();
    for (mv, title) in MOVES {
        let item = gio::MenuItem::new(Some(title), None);
        // A move it can't make: an action target the core refuses, shown disabled through a missing action.
        if moves[mv] == true {
            item.set_action_and_target_value(Some("win.layer-move"), Some(&format!("{key}|{mv}").to_variant()));
        } else {
            item.set_action_and_target_value(Some("win.layer-none"), Some(&"".to_variant()));
        }
        m.append_item(&item);
    }
    if custom {
        let reset = gio::Menu::new();
        let item = gio::MenuItem::new(Some("Reset order"), None);
        item.set_action_and_target_value(Some("win.layer-move"), Some(&"reset".to_variant()));
        reset.append_item(&item);
        m.append_section(None, &reset);
    }
    m
}

/// The chart's menu at (x, y) (the drawing area's coordinates; `lx`, `ly` the active chart's own).
pub fn menu(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64, lx: f64, ly: f64) {
    let (target, layers, selected_drawing, compares, in_plot, anchor, panes) = {
        let mut st = state.borrow_mut();
        let p = st.s.chart.plot_rect(st.s.size.0, st.s.size.1);
        let in_plot = lx >= p.x && lx <= p.max_x() && ly >= p.y && ly <= p.max_y();
        let hit = st.s.command(&json!({"cmd":"seriesAt","x":lx,"y":ly}))["key"].as_str().map(String::from)
            .or_else(|| st.s.command(&json!({"cmd":"paneAt","x":lx,"y":ly}))["key"].as_str().map(String::from));
        let selected = st.s.chart.selected.is_some();
        let target = if selected { "drawings".to_string() } else { hit.clone().map(|k| if k.starts_with("ma:") { "ma".into() } else { k }).unwrap_or_else(|| "price".into()) };
        if let Some(k) = &hit {
            st.s.command(&json!({"cmd":"selectSeries","key":k}));
        }
        // The bar under the pointer (the crosshair's) for "Anchor VWAP here"; the panes above and below the price chart.
        let anchor = if in_plot { st.s.command(&json!({"cmd":"hoverTime"}))["time"].as_f64() } else { None };
        let panes = st.s.studies.iter().filter(|r| !r.study.kind.overlay()).fold((0, 0), |(a, b), r| {
            if r.extra.get("abovePrice").and_then(Value::as_bool) == Some(true) { (a + 1, b) } else { (a, b + 1) }
        });
        (target, st.s.command(&json!({"cmd":"layers"})), selected, !st.s.compare_symbols.is_empty(), in_plot, anchor, panes)
    };
    ui.area.queue_draw();
    let items = layers["items"].as_array().cloned().unwrap_or_default();
    let custom = layers["custom"] == true;
    let menu = gio::Menu::new();
    let top = gio::Menu::new();
    if selected_drawing {
        let item = gio::MenuItem::new(Some("Delete drawing"), None);
        item.set_action_and_target_value(Some("win.chart-menu"), Some(&"delete-drawing".to_variant()));
        top.append_item(&item);
    }
    if in_plot || selected_drawing {
        if let Some(t) = items.iter().find(|i| i["key"] == target.as_str()) {
            top.append_submenu(Some(&format!("Visual order: {}", t["title"].as_str().unwrap_or(""))), &moves_menu(&target, &t["moves"], custom));
        }
        let all = gio::Menu::new();
        let rows = gio::Menu::new();
        for i in &items {
            let key = i["key"].as_str().unwrap_or("");
            let title = format!("{}{}", if key == target { "✓ " } else { "" }, i["title"].as_str().unwrap_or(""));
            rows.append_submenu(Some(&title), &moves_menu(key, &i["moves"], false));
        }
        all.append_section(None, &rows);
        if custom {
            let reset = gio::Menu::new();
            let item = gio::MenuItem::new(Some("Reset order"), None);
            item.set_action_and_target_value(Some("win.layer-move"), Some(&"reset".to_variant()));
            reset.append_item(&item);
            all.append_section(None, &reset);
        }
        top.append_submenu(Some("Arrange all (front to back)"), &all);
    }
    let key = state.borrow().s.chart.selected_series.clone();
    if let Some(k) = key.filter(|k| k.starts_with("cmp:") || k.starts_with("st:") || k.starts_with("ma:") || k == "volume") {
        let title = if k == "volume" {
            "Remove volume".to_string()
        } else {
            // A pane's indicator isn't in the price chart's order: its kind names it.
            let pane = k.strip_prefix("st:").and_then(|id| state.borrow().s.studies.iter().find(|r| r.id == id).map(|r| r.study.kind.short().to_string()));
            let name = items.iter().find(|i| i["key"] == k.as_str()).and_then(|i| i["title"].as_str()).map(String::from).or(pane).unwrap_or_else(|| if k.starts_with("ma:") { "moving average".into() } else { k.clone() });
            format!("Remove {name}")
        };
        let item = gio::MenuItem::new(Some(&title), None);
        item.set_action_and_target_value(Some("win.series-remove"), Some(&k.to_variant()));
        top.append_item(&item);
    }
    menu.append_section(None, &top);
    let rest = gio::Menu::new();
    let item = gio::MenuItem::new(Some("Reset chart view"), None);
    item.set_action_and_target_value(Some("win.chart-menu"), Some(&"reset-view".to_variant()));
    rest.append_item(&item);
    if let Some(t) = anchor {
        let intraday = state.borrow().s.chart.interval.is_intraday();
        // In local time, as the Mac's menu shows it.
        let when = glib::DateTime::from_unix_local(t as i64)
            .and_then(|d| d.format(if intraday { "%b %-d, %Y %H:%M" } else { "%b %-d, %Y" }))
            .map(|g| g.to_string())
            .unwrap_or_default();
        let item = gio::MenuItem::new(Some(&format!("Anchor VWAP here ({when})")), None);
        item.set_action_and_target_value(Some("win.chart-menu"), Some(&format!("anchor-vwap:{}", t as i64).to_variant()));
        rest.append_item(&item);
    }
    if panes.0 + panes.1 > 0 {
        for (title, act, can) in [("Move price chart up", "price-up", panes.0 > 0), ("Move price chart down", "price-down", panes.1 > 0)] {
            let item = gio::MenuItem::new(Some(title), None);
            if can {
                item.set_action_and_target_value(Some("win.chart-menu"), Some(&act.to_variant()));
            } else {
                item.set_action_and_target_value(Some("win.layer-none"), Some(&"".to_variant()));
            }
            rest.append_item(&item);
        }
    }
    if compares {
        let item = gio::MenuItem::new(Some("Remove all compares"), None);
        item.set_action_and_target_value(Some("win.chart-menu"), Some(&"clear-compares".to_variant()));
        rest.append_item(&item);
    }
    menu.append_section(None, &rest);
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
