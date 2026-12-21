//! The chart's legend (ChartView's `legend`): the symbol and OHLC line, then a row for the moving-average set with
//! each average's value in its color, one for each overlay indicator and one for the volume (the core's
//! `legend_rows`, read at the bar under the crosshair), then the earnings and dividends of that bar. A chevron under
//! the rows folds them to a count ("3 indicators"), one setting for every chart (prefs.json "chart.legendFolded",
//! the Mac's; AI control's set_preferences legend_folded).

use crate::{esc, Ui};
use adw::prelude::*;
use chartizer_core::session::Session;
use serde_json::{json, Value};
use std::rc::Rc;

/// prefs.json's key for the folded rows (the Mac's).
const FOLDED_KEY: &str = "chart.legendFolded";

thread_local! {
    /// The setting as last read, with prefs.json's modification time then (undo, sync and Reset rewrite the file).
    static FOLDED: std::cell::Cell<Option<(Option<std::time::SystemTime>, bool)>> = const { std::cell::Cell::new(None) };
}

fn prefs_map() -> serde_json::Map<String, Value> {
    crate::user_read(crate::config_dir().join("prefs.json")).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default()
}

pub fn folded() -> bool {
    let stamp = std::fs::metadata(crate::config_dir().join("prefs.json")).and_then(|m| m.modified()).ok();
    FOLDED.with(|f| match f.get() {
        Some((at, on)) if at == stamp => on,
        _ => {
            let on = prefs_map().get(FOLDED_KEY).and_then(Value::as_bool).unwrap_or(false);
            f.set(Some((stamp, on)));
            on
        }
    })
}

/// Folds or unfolds the rows and remembers it; every window's legend follows.
pub fn set_folded(on: bool) {
    if folded() == on {
        return;
    }
    let mut m = prefs_map();
    if on {
        m.insert(FOLDED_KEY.into(), json!(true));
    } else {
        m.remove(FOLDED_KEY);
    }
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("prefs.json"), chartizer_core::prefs::file_text(&m));
    FOLDED.with(|f| f.set(None));
    crate::undo::changed();
    for (state, ui) in crate::windows::all() {
        show(&ui, &state.borrow().s);
    }
}

/// The rows' box and the fold button under it, for the legend box.
pub fn widgets() -> (gtk::Box, gtk::Button) {
    let rows = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_start(10).halign(gtk::Align::Start).build();
    let fold = gtk::Button::builder().css_classes(["flat", "caption", "dim-label", "legend-fold"]).halign(gtk::Align::Start).margin_start(6).visible(false).build();
    fold.connect_clicked(|_| set_folded(!folded()));
    (rows, fold)
}

/// One row as Pango markup: the title dimmed, then each value in its color.
fn markup(row: &Value) -> String {
    let hidden = row["hidden"] == true;
    let mut out = format!("<span alpha='60%'>{}</span>", esc(row["title"].as_str().unwrap_or("")));
    for v in row["values"].as_array().into_iter().flatten() {
        let text = esc(v["text"].as_str().unwrap_or(""));
        let alpha = if v["dim"] == true { " alpha='35%'" } else { "" };
        match v["color"].as_str() {
            Some(c) => out.push_str(&format!("  <span foreground='{c}'{alpha}>{text}</span>")),
            None => out.push_str(&format!("  <span{alpha}>{text}</span>")),
        }
    }
    if hidden {
        format!("<span alpha='40%'>{out}</span>")
    } else {
        out
    }
}

/// Puts the chart's legend on screen: the first line, the rows (or their count when folded) and the bar's events.
pub fn show(ui: &Ui, s: &Session) {
    ui.legend.set_text(&s.legend());
    let v = s.legend_rows();
    let rows = v["rows"].as_array().cloned().unwrap_or_default();
    let fold = folded() && !rows.is_empty();
    // Each line with the key of what it shows (the events' lines have none).
    let mut lines: Vec<(String, &str)> = if fold { vec![] } else { rows.iter().map(|r| (markup(r), r["key"].as_str().unwrap_or(""))).collect() };
    lines.extend(v["events"].as_array().into_iter().flatten().filter_map(|e| e.as_str()).map(|e| (esc(e), "")));
    // One label a line, kept between updates (the crosshair moves them many times a second).
    let mut child = ui.legend_rows.first_child();
    for (line, key) in &lines {
        let label = match child.clone().and_downcast::<gtk::Label>() {
            Some(l) => l,
            None => {
                let l = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).use_markup(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["numeric", "caption"]).build();
                ui.legend_rows.append(&l);
                l
            }
        };
        if label.label() != line.as_str() {
            label.set_markup(line);
        }
        // A line of something on the chart takes clicks (install); an event's lets them through to the chart.
        if label.widget_name() != *key {
            label.set_widget_name(key);
            label.set_can_target(!key.is_empty());
        }
        child = label.next_sibling();
    }
    while let Some(extra) = child {
        child = extra.next_sibling();
        ui.legend_rows.remove(&extra);
    }
    ui.legend_fold.set_visible(!rows.is_empty());
    let (icon, text, tip) = if fold {
        ("pan-down-symbolic", if rows.len() == 1 { "1 indicator".to_string() } else { format!("{} indicators", rows.len()) }, "Show the indicator rows")
    } else {
        ("pan-up-symbolic", String::new(), "Hide the indicator rows")
    };
    if ui.legend_fold.tooltip_text().as_deref() != Some(tip) || fold {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        b.append(&gtk::Image::builder().icon_name(icon).pixel_size(10).build());
        if !text.is_empty() {
            b.append(&gtk::Label::new(Some(&text)));
        }
        ui.legend_fold.set_child(Some(&b));
        ui.legend_fold.set_tooltip_text(Some(tip));
    }
}

/// A click on a legend line selects what it shows (drawn stronger), as on the Mac; a right-click opens its menu
/// (menus.rs `legend`, series.rs runs it). The line's widget name is its key.
pub fn install(state: &crate::Shared, ui: &Rc<Ui>) {
    let g = gtk::GestureClick::builder().button(0).build();
    let (st, u) = (state.clone(), ui.clone());
    g.connect_pressed(move |g, _, x, y| {
        let Some(label) = u.legend_rows.pick(x, y, gtk::PickFlags::DEFAULT).and_then(|w| w.ancestor(gtk::Label::static_type()).or(Some(w))) else { return };
        let key = label.widget_name().to_string();
        if key.is_empty() || !label.is::<gtk::Label>() {
            return;
        }
        g.set_state(gtk::EventSequenceState::Claimed);
        st.borrow_mut().s.command(&json!({"cmd": "selectSeries", "key": key}));
        u.area.queue_draw();
        if g.current_button() == 3 {
            crate::series::legend_menu(&st, &u, &key, x, y);
        }
    });
    ui.legend_rows.add_controller(g);
    // Debug hook CHARTIZER_LEGEND_MENU=<n>: the menu of the legend's n-th line (from 1), once the chart shows.
    if let Some(n) = crate::env("CHARTIZER_LEGEND_MENU").and_then(|n| n.parse::<usize>().ok()) {
        let (st, u) = (state.clone(), ui.clone());
        crate::ci::after(std::time::Duration::from_millis(2500), move || {
            let mut w = u.legend_rows.first_child();
            for _ in 1..n {
                w = w.and_then(|w| w.next_sibling());
            }
            if let Some(w) = w.filter(|w| !w.widget_name().is_empty()) {
                let key = w.widget_name().to_string();
                st.borrow_mut().s.command(&json!({"cmd": "selectSeries", "key": key}));
                crate::series::legend_menu(&st, &u, &key, 40.0, w.compute_bounds(&u.legend_rows).map(|b| b.y() as f64 + 8.0).unwrap_or(8.0));
            }
        });
    }
}

/// For a handler that holds the window's state: the legend after a change.
pub fn refresh(state: &crate::Shared, ui: &Rc<Ui>) {
    show(ui, &state.borrow().s);
}
