//! The chart's and the legend's right-click menus (the core's: menus.rs `chart`, the session's "chartMenu"), and what
//! their items do here (the core's menu_run.rs runs them).

use crate::{settings, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::json;
use std::rc::Rc;

/// The actions the chart's and the legend's menu items run (installed once on the window): "win.chart-menu" with
/// the core's item id, "win.legend-menu" with "<key>|<id>".
pub fn install(state: &Shared, ui: &Rc<Ui>) {
    let a = gio::SimpleAction::new("chart-menu", Some(glib::VariantTy::STRING));
    let (st, u) = (state.clone(), ui.clone());
    a.connect_activate(move |_, v| run(&st, &u, &v.and_then(|v| v.get::<String>()).unwrap_or_default(), ""));
    ui.actions.add_action(&a);
    let a = gio::SimpleAction::new("legend-menu", Some(glib::VariantTy::STRING));
    let (st, u) = (state.clone(), ui.clone());
    a.connect_activate(move |_, v| {
        let t = v.and_then(|v| v.get::<String>()).unwrap_or_default();
        if let Some((key, id)) = t.split_once('|') {
            run(&st, &u, id, key);
        }
    });
    ui.actions.add_action(&a);
}

/// Runs an item of the chart's menu, a legend line's (`key`) or the indicator picker by its id (the core's
/// menu_run.rs), and saves, loads and shows what it changed.
pub fn run(state: &Shared, ui: &Rc<Ui>, id: &str, key: &str) {
    let r = state.borrow_mut().s.run_menu(id, key);
    if let Some(page) = r["open"].as_str() {
        return settings::open(state, ui, page);
    }
    if r["view"].is_object() {
        return crate::zoom::after(state, ui, &r["view"]);
    }
    if r["prefs"].is_object() {
        crate::prefs::set_file_prefs(state, &r["prefs"]);
    }
    if r["save"] == true {
        settings::save(state);
    }
    if r["extras"] == true {
        crate::load::active(state, ui, "extras");
    }
    crate::grid::sync_ui(state, ui);
}

/// A legend line's menu (menus.rs `legend`) for `key`, pointing at (x, y) in the chart's area.
pub fn legend_menu(state: &Shared, ui: &Rc<Ui>, key: &str, x: f64, y: f64) {
    let items = state.borrow_mut().s.command(&json!({"cmd":"legendMenu","key":key}))["items"].clone();
    let k = key.to_string();
    let menu = crate::lists::core_menu(&items, &|it| Some(("win.legend-menu".into(), format!("{k}|{}", it["id"].as_str()?))));
    crate::lists::popup_menu(&ui.area, &menu, x, y);
}

/// The chart's menu at (x, y) (the drawing area's coordinates; `lx`, `ly` the active chart's own).
pub fn menu(state: &Shared, ui: &Rc<Ui>, x: f64, y: f64, lx: f64, ly: f64) {
    let items = {
        state.borrow_mut().s.command(&json!({"cmd":"chartMenu","x":lx,"y":ly}))["items"].clone()
    };
    ui.area.queue_draw();
    let menu = crate::lists::core_menu(&items, &|it| Some(("win.chart-menu".into(), it["id"].as_str()?.to_string())));
    let pop = crate::lists::popup_menu(&ui.area, &menu, x, y);
    if crate::env("CHARTIZER_CHART_MENU").is_some() {
        crate::ci::after(std::time::Duration::from_millis(500), move || eprintln!("chart menu shown: {}", pop.is_visible()));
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
            if which == "line" {
                let at = st.s.command(&json!({"cmd": "seriesSpot"}));
                at["x"].as_f64().zip(at["y"].as_f64())
            } else {
                let plot = st.s.chart.plot_rect(st.s.size.0, st.s.size.1);
                // "pane": in the bottom indicator pane, just above the time axis.
                let y = if which == "pane" { st.s.size.1 - st.s.chart.time_axis_height() - 25.0 } else { plot.max_y() - 2.0 };
                st.s.chart.frame(plot).map(|f| (f.x((f.end.max(40) - 40) as f64), y))
            }
        };
        if let Some((x, y)) = p {
            menu(&state, &ui, x, y, x, y);
        }
    });
}
