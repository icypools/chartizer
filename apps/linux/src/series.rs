//! The chart's and the legend's right-click menus (the core's: menus.rs `chart`, the session's "chartMenu"), and what
//! their items do here (the core's menu_run.rs runs them).

use crate::{settings, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::json;
use std::rc::Rc;

/// The actions the chart's and the legend's menu items run (installed once on the window): "win.chart-menu" with
/// the core's item id, "win.legend-menu" with "<key>|<id>".
pub fn install(ui: &Rc<Ui>) {
    let a = gio::SimpleAction::new("chart-menu", Some(glib::VariantTy::STRING));
    let u = ui.clone();
    a.connect_activate(move |_, v| run(&u, &v.and_then(|v| v.get::<String>()).unwrap_or_default(), ""));
    ui.actions.add_action(&a);
    let a = gio::SimpleAction::new("legend-menu", Some(glib::VariantTy::STRING));
    let u = ui.clone();
    a.connect_activate(move |_, v| {
        let t = v.and_then(|v| v.get::<String>()).unwrap_or_default();
        if let Some((key, id)) = t.split_once('|') {
            run(&u, id, key);
        }
    });
    ui.actions.add_action(&a);
}

/// Runs an item of the chart's menu, a legend line's (`key`) or the indicator picker by its id (the core's
/// menu_run.rs).
pub fn run(ui: &Rc<Ui>, id: &str, key: &str) {
    let r = ui.cmd(json!({"cmd": "runMenu", "id": id, "key": key}));
    if let Some(page) = r["open"].as_str() {
        return settings::open(ui, page);
    }
    if r["view"].is_object() {
        crate::pointer::after(ui, &r["view"]);
    }
}

/// A legend line's menu (menus.rs `legend`) for `key`, pointing at (x, y) in the chart's area.
pub fn legend_menu(ui: &Rc<Ui>, key: &str, x: f64, y: f64) {
    let items = ui.cmd(json!({"cmd":"legendMenu","key":key}))["items"].clone();
    let k = key.to_string();
    let menu = crate::lists::core_menu(&items, &|it| Some(("win.legend-menu".into(), format!("{k}|{}", it["id"].as_str()?))));
    crate::lists::popup_menu(&ui.area, &menu, x, y);
}

/// The chart's menu at a point of the drawing area, `at` in the active chart's own coordinates.
pub fn menu(ui: &Rc<Ui>, (x, y): (f64, f64), at: (f64, f64)) {
    let items = ui.cmd(json!({"cmd": "chartMenu", "x": at.0, "y": at.1}))["items"].take();
    ui.area.queue_draw();
    let menu = crate::lists::core_menu(&items, &|it| Some(("win.chart-menu".into(), it["id"].as_str()?.to_string())));
    let pop = crate::lists::popup_menu(&ui.area, &menu, x, y);
    if crate::env("CHARTIZER_CHART_MENU").is_some() {
        crate::ci::after(std::time::Duration::from_millis(500), move || eprintln!("chart menu shown: {}", pop.is_visible()));
    }
}

/// Debug hook CHARTIZER_CHART_MENU=volume | pane | line (after the first load): the chart's menu opened over the volume
/// of a recent bar, in the bottom indicator pane, or on the first line (a moving average or an overlay indicator) found
/// down a recent bar, which it selects as a click there would (CI screenshots).
pub fn debug_hook(ui: &Rc<Ui>) {
    let Some(which) = crate::env("CHARTIZER_CHART_MENU").filter(|w| w == "volume" || w == "pane" || w == "line") else { return };
    let ui = ui.clone();
    crate::ci::after(std::time::Duration::from_millis(2500), move || {
        let p = if which == "line" {
            let at = ui.cmd(json!({"cmd": "seriesSpot"}));
            at["x"].as_f64().zip(at["y"].as_f64())
        } else {
            ui.with(|s| {
                let plot = s.chart.plot_rect(s.size.0, s.size.1);
                // "pane": in the bottom indicator pane, just above the time axis.
                let y = if which == "pane" { s.size.1 - s.chart.time_axis_height() - 25.0 } else { plot.max_y() - 2.0 };
                s.chart.frame(plot).map(|f| (f.x((f.end.max(40) - 40) as f64), y))
            }).flatten()
        };
        if let Some(at) = p {
            menu(&ui, at, at);
        }
    });
}
