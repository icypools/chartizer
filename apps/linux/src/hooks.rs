//! Debug hooks for the checks and CI's captures, all on the first window: what opens at start (CHARTIZER_POPUP,
//! CHARTIZER_SEARCH, CHARTIZER_NEW_WINDOW, CHARTIZER_IMPORT) and what is done once its charts have their bars (`loaded`;
//! the last is CHARTIZER_SCREENSHOT=<file>, which saves the window and quits). docs/dev.md has the list.

use crate::{ci, env, pointer, prefs, settings, windows, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What opens a while after the start.
pub fn install(ui: &Rc<Ui>) {
    // The menus by the button they hang on, the panels by the core's name; "row:<n>" is that row's menu.
    if let Some(p) = env("CHARTIZER_POPUP") {
        let ui = ui.clone();
        ci::after(Duration::from_millis(1500), move || match p.as_str() {
            "studies" => settings::open(&ui, &p),
            "averages" => settings::open(&ui, "ma"),
            "add" => ui.add_button.emit_clicked(),
            "prefs" => _ = prefs::open(&ui),
            "sync" => prefs::open(&ui).set_visible_page_name("sync"),
            "prefs-appearance" => prefs::open(&ui).set_visible_page_name("appearance"),
            "prefs-chart" => prefs::open(&ui).set_visible_page_name("chart"),
            "data-sources" => prefs::open(&ui).set_visible_page_name("data"),
            "theme-edit" => crate::themes::in_settings(&ui, "edit", json!({})),
            p => {
                let menu = ui.popups.borrow().get(p).cloned();
                match (menu, p.strip_prefix("row:").and_then(|n| n.parse().ok())) {
                    (Some(b), _) => b.popup(),
                    (_, Some(row)) => crate::lists::open_row_menu(&ui, row, (120.0, 20.0)),
                    _ => ui.run(p, Value::Null),
                }
            }
        });
    }
    if let Some(q) = env("CHARTIZER_SEARCH") {
        let ui = ui.clone();
        ci::after(Duration::from_millis(1500), move || crate::toolbar::search(&ui, Some(&q)));
    }
    // An exported settings file merged in (Settings > Sync > Import…).
    if let Some(p) = env("CHARTIZER_IMPORT") {
        println!("{}", crate::sync::import_from(&p));
    }
    // A second window on QQQ, or a tab of this one.
    if let Some(how) = env("CHARTIZER_NEW_WINDOW") {
        let ui = ui.clone();
        ci::after(Duration::from_millis(2500), move || _ = chartizer_ffi::call(&json!({"fn": "windowOpen", "from": ui.id, "tab": how == "tab", "symbol": "QQQ"})));
    }
}

/// The first window's charts have their bars (called again for each later load; it acts once).
pub fn loaded(ui: &Rc<Ui>) {
    thread_local! {
        static DONE: Cell<bool> = const { Cell::new(false) };
    }
    if !windows::all().first().is_none_or(|u| Rc::ptr_eq(u, ui)) || DONE.replace(true) {
        return;
    }
    let later = |ms: u64, f: fn(&Rc<Ui>)| {
        let ui = ui.clone();
        ci::after(Duration::from_millis(ms), move || f(&ui));
    };
    crate::scale::debug_hook(ui);
    chart_menu(ui);
    for s in env("CHARTIZER_COMPARE").iter().flat_map(|c| c.split(',')) {
        ui.cmd(json!({"cmd": "addCompare", "symbol": s}));
    }
    if let Some((x, y)) = env("CHARTIZER_HOVER").and_then(|h| h.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))) {
        pointer::act(ui, "move", (x, y));
    }
    if env("CHARTIZER_EVENTS").as_deref() == Some("card") {
        later(900, |ui| {
            let spot = ui.cmd(json!({"cmd": "eventSpots", "last": "earnings"}));
            if let Some(at) = spot["x"].as_f64().zip(spot["y"].as_f64()) {
                pointer::act(ui, "tap", at);
            }
        });
    }
    // One of each favorite drawing tool.
    if env("CHARTIZER_DRAW_DEMO").is_some() {
        later(800, |ui| {
            ui.cmd(json!({"cmd": "demoDrawings"}));
            pointer::after(ui);
        });
    }
    // RSI added, then MACD two seconds later, then one undo (RSI stays).
    if env("CHARTIZER_UNDO_DEMO").is_some() {
        later(1500, |ui| _ = ui.cmd(json!({"cmd": "addStudy", "kind": "RSI"})));
        later(3500, |ui| _ = ui.cmd(json!({"cmd": "addStudy", "kind": "MACD"})));
        later(4500, |ui| ui.run("undo", Value::Null));
    }
    ci::loaded();
    // Once settled (ci.rs: what the hooks above started is done, then a second without any);
    // CHARTIZER_SCREENSHOT_DELAY=ms: at least that long after the bars.
    if let Some(path) = env("CHARTIZER_SCREENSHOT") {
        let min = Duration::from_millis(env("CHARTIZER_SCREENSHOT_DELAY").and_then(|d| d.parse().ok()).unwrap_or(0));
        let (ui, t0) = (ui.clone(), Instant::now());
        ci::when_settled(Duration::from_millis(1000), Duration::from_secs(60), move || {
            glib::spawn_future_local(async move {
                glib::timeout_future(min.saturating_sub(t0.elapsed())).await;
                screenshot(ui, path).await;
            });
        });
    }
}

/// CHARTIZER_CHART_MENU=volume | pane | line: the chart's menu opened over the volume of a recent bar, in the bottom
/// indicator pane, or on the first line (a moving average or an overlay indicator) found down a recent bar, which it
/// selects as a click there would.
fn chart_menu(ui: &Rc<Ui>) {
    let Some(which) = env("CHARTIZER_CHART_MENU").filter(|w| w == "volume" || w == "pane" || w == "line") else { return };
    let ui = ui.clone();
    ci::after(Duration::from_millis(2500), move || {
        let at = if which == "line" {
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
        let Some(at) = at else { return };
        let menu = pointer::menu(&ui, at);
        ci::after(Duration::from_millis(500), move || eprintln!("chart menu shown: {}", menu.is_visible()));
    });
}

/// Saves the window as a PNG and quits. A capture that comes back empty (the window not mapped or not sized yet, no
/// render node, no renderer) is said on stderr and tried again, 250 ms apart.
async fn screenshot(ui: Rc<Ui>, path: String) {
    for left in (0..20).rev() {
        match capture(&ui.window).await.and_then(|t| t.save_to_png(&path).map_err(|e| e.to_string())) {
            Ok(()) => println!("saved {path}"),
            Err(why) if left > 0 => {
                eprintln!("screenshot {path}: {why}; trying again");
                glib::timeout_future(Duration::from_millis(250)).await;
                continue;
            }
            Err(why) => eprintln!("screenshot failed: {path}: {why}"),
        }
        break;
    }
    if let Some(app) = ui.window.application() {
        app.quit();
    }
}

/// The window as it is drawn. (The paintable has content once the window drew a frame while it watched.)
pub async fn capture(w: &adw::ApplicationWindow) -> Result<gtk::gdk::Texture, String> {
    let (width, height) = (w.width() as f64, w.height() as f64);
    if !w.is_mapped() || width < 1.0 || height < 1.0 {
        return Err(format!("window not shown yet ({width}x{height})"));
    }
    let picture = gtk::WidgetPaintable::new(Some(w));
    w.queue_draw();
    glib::timeout_future(Duration::from_millis(100)).await;
    let snap = gtk::Snapshot::new();
    picture.snapshot(&snap, width, height);
    let node = snap.to_node().ok_or("nothing drawn")?;
    Ok(w.renderer().ok_or("no renderer")?.render_texture(&node, None))
}
