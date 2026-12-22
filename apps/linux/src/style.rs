//! The chart style popover beside the chart type: the theme picker, then the core's rows (style_ui.rs) with GTK's
//! controls. The style is the chart's (`setChartStyle`, saved in chart.json); the extended-hours shading is prefs.
//! Debug hook: CHARTIZER_POPUP=style opens it.

use crate::settings::color_button;
use crate::{Shared, Ui};
use adw::prelude::*;
use chartizer_core::session::Session;
use serde_json::{json, Value};
use std::rc::Rc;

/// The core's page for a chart's style.
fn page(s: &Session) -> Value {
    let v = s.chart_style_json();
    chartizer_core::style_ui::page(&v["style"], &v["applied"], &s.prefs.to_json(), s.chart.theme.session_tint())
}

/// The chart types, (id, name), as the page's "type" row lists them.
pub fn types(s: &Session) -> Vec<(String, String)> {
    let page = page(s);
    let row = page["rows"].as_array().into_iter().flatten().find(|r| r["id"] == "type");
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    row.and_then(|r| r["options"].as_array()).into_iter().flatten().map(|o| (text(&o["value"]), text(&o["title"]))).collect()
}

/// The header's style button; the popover is filled from the current settings each time it opens.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).width_request(300).build();
    // Scrolls when the window is short (a popover taller than the screen never opens).
    let scroll = gtk::ScrolledWindow::builder().child(&body).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).propagate_natural_width(true).max_content_height(560).build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    let btn = gtk::MenuButton::builder().icon_name("applications-graphics-symbolic").tooltip_text(crate::w("chartStyleSettings")).popover(&pop).build();
    let (state, ui) = (state.clone(), ui.clone());
    pop.connect_show(move |_| fill(&body, &state, &ui));
    btn
}

fn row(title: &str) -> gtk::Box {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    b.append(&gtk::Label::builder().label(title).xalign(0.0).hexpand(true).build());
    b
}

fn fill(body: &gtk::Box, state: &Shared, ui: &Rc<Ui>) {
    while let Some(c) = body.first_child() {
        body.remove(&c);
    }
    {
        // The theme first, as in the Mac's style settings; a pick fills the popover again (the colors below follow).
        let (b, state2, ui2) = (body.clone(), state.clone(), ui.clone());
        let again: Rc<dyn Fn()> = Rc::new(move || {
            let (b, state2, ui2) = (b.clone(), state2.clone(), ui2.clone());
            gtk::glib::idle_add_local_once(move || fill(&b, &state2, &ui2));
        });
        body.append(&crate::themes::picker(state, ui, again));
        body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    }
    let page = page(&state.borrow().s);
    let again: Rc<dyn Fn()> = {
        let (b, state, ui) = (body.clone(), state.clone(), ui.clone());
        Rc::new(move || {
            let (b, state, ui) = (b.clone(), state.clone(), ui.clone());
            gtk::glib::idle_add_local_once(move || fill(&b, &state, &ui));
        })
    };
    // The candle parts, bars and line share one grid; the rows before and after it are their own.
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(6).build();
    let mut line = 0;
    for r in page["rows"].as_array().into_iter().flatten() {
        style_row(body, &grid, &mut line, state, ui, r, &again);
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let reset = gtk::Button::builder().label(page["reset"].as_str().unwrap_or_default()).halign(gtk::Align::End).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        reset.connect_clicked(move |_| {
            edit(&state, &ui, "reset", Value::Null);
            again();
        });
    }
    body.append(&reset);
}

/// A row's change: the core (style_ui.rs `edit`) says what goes into the chart's style and what into the prefs.
/// Answers the new value's text (a slider's).
fn edit(state: &Shared, ui: &Rc<Ui>, row: &str, value: Value) -> String {
    let e = chartizer_core::style_ui::edit(row, &value);
    if e["reset"] == true || e["style"].is_object() {
        set_style(state, ui, json!({"style": e["style"], "reset": e["reset"] == true}));
    }
    if e["prefs"].is_object() {
        crate::prefs::set(state, ui, e["prefs"].clone());
    }
    e["text"].as_str().unwrap_or_default().to_string()
}

/// One of the core's rows with GTK's controls, in `grid` (at `line`) or under it.
fn style_row(body: &gtk::Box, grid: &gtk::Grid, line: &mut i32, state: &Shared, ui: &Rc<Ui>, r: &Value, again: &Rc<dyn Fn()>) {
    let (id, label) = (r["id"].as_str().unwrap_or_default().to_string(), r["label"].as_str().unwrap_or_default());
    let redraw = r["redraw"] == true;
    let send = |row: &str| {
        let (state, ui, row, again) = (state.clone(), ui.clone(), row.to_string(), again.clone());
        move |v: Value| {
            let text = edit(&state, &ui, &row, v);
            if redraw {
                again();
            }
            text
        }
    };
    let swatch = |c: &Value| {
        let set = send(c["id"].as_str().unwrap_or_default());
        color_button(c["color"].as_str().unwrap_or("#000000"), move |hex| {
            set(json!(hex));
        })
    };
    let caption = |t: &Value| gtk::Label::builder().label(t.as_str().unwrap_or_default()).css_classes(["caption", "dim-label"]).build();
    let name = || gtk::Label::builder().label(label).xalign(0.0).build();
    match r["kind"].as_str().unwrap_or_default() {
        "columns" => {
            body.append(grid);
            grid.attach(&caption(&r["up"]), 1, *line, 1, 1);
            grid.attach(&caption(&r["down"]), 2, *line, 1, 1);
            *line += 1;
        }
        "part" => {
            let cb = gtk::CheckButton::builder().label(label).active(r["shown"] == true).build();
            let set = send(&id);
            cb.connect_toggled(move |b| {
                set(json!(b.is_active()));
            });
            grid.attach(&cb, 0, *line, 1, 1);
            grid.attach(&swatch(&r["up"]), 1, *line, 1, 1);
            grid.attach(&swatch(&r["down"]), 2, *line, 1, 1);
            *line += 1;
        }
        "colors" => {
            grid.attach(&name(), 0, *line, 1, 1);
            for (c, k) in [(1, "up"), (2, "down")] {
                let b = swatch(&r[k]);
                b.set_sensitive(r["enabled"] == true);
                grid.attach(&b, c, *line, 1, 1);
            }
            *line += 1;
        }
        "toggle" => {
            let cb = gtk::CheckButton::builder().label(label).active(r["value"] == true).build();
            let set = send(&id);
            cb.connect_toggled(move |b| {
                set(json!(b.is_active()));
            });
            grid.attach(&cb, 1, *line, 2, 1);
            *line += 1;
        }
        "line" => {
            let w = &r["width"];
            let n = |k: &str| w[k].as_f64().unwrap_or(1.0);
            let width = gtk::SpinButton::with_range(n("min"), n("max"), n("step"));
            width.set_digits(1);
            width.set_value(n("value"));
            width.set_tooltip_text(r["help"].as_str());
            let set = send(w["id"].as_str().unwrap_or_default());
            width.connect_value_changed(move |w| {
                set(json!(w.value()));
            });
            grid.attach(&name(), 0, *line, 1, 1);
            grid.attach(&swatch(&json!({"id": id, "color": r["color"]})), 1, *line, 1, 1);
            grid.attach(&width, 2, *line, 1, 1);
            *line += 1;
        }
        "choice" => {
            let b = row(label);
            let opts = r["options"].as_array().cloned().unwrap_or_default();
            let names: Vec<&str> = opts.iter().filter_map(|o| o["title"].as_str()).collect();
            let drop = gtk::DropDown::from_strings(&names);
            drop.set_selected(opts.iter().position(|o| o["value"] == r["value"]).unwrap_or(0) as u32);
            let set = send(&id);
            let opts = opts.clone();
            drop.connect_selected_notify(move |d| {
                set(opts[d.selected() as usize]["value"].clone());
            });
            b.append(&drop);
            body.append(&b);
        }
        "percent" => {
            let b = row(label);
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, n("min"), n("max"), 1.0);
            scale.set_value(n("value"));
            scale.set_width_request(150);
            let pct = gtk::Label::builder().label(r["text"].as_str().unwrap_or_default()).width_chars(4).xalign(1.0).css_classes(["numeric"]).build();
            let (set, pct2) = (send(&id), pct.clone());
            scale.connect_value_changed(move |s| pct2.set_label(&set(json!(s.value()))));
            b.append(&scale);
            b.append(&pct);
            body.append(&b);
        }
        "tint" => {
            let b = row(label);
            if r["custom"] == true {
                let theme = gtk::Button::builder().label(r["reset"].as_str().unwrap_or_default()).css_classes(["flat", "caption"]).valign(gtk::Align::Center).build();
                let set = send(&id);
                theme.connect_clicked(move |_| {
                    set(json!(""));
                });
                b.append(&theme);
            }
            let c = swatch(r);
            c.set_tooltip_text(r["help"].as_str());
            b.append(&c);
            body.append(&b);
        }
        "divider" => body.append(&gtk::Separator::new(gtk::Orientation::Horizontal)),
        _ => {}
    }
}

/// Changes the active chart's style (`{"style": {field: value}}` or `{"reset": true}`), saves it and redraws; the
/// header's type follows.
fn set_style(state: &Shared, ui: &Rc<Ui>, mut cmd: Value) {
    cmd["cmd"] = json!("setChartStyle");
    state.borrow_mut().s.command(&cmd);
    crate::settings::save(state);
    sync_type(state, ui);
    ui.area.queue_draw();
}

/// The header's type control shows the active chart's type; dimmed, with why beside it, while the chart is a line anyway.
pub fn sync_type(state: &Shared, ui: &Rc<Ui>) {
    let b = state.borrow_mut().s.command(&json!({"cmd": "chartType"}));
    ui.syncing.set(true);
    ui.type_drop.set_selected(ui.types.iter().position(|t| b["type"] == t.0.as_str()).unwrap_or(0) as u32);
    ui.syncing.set(false);
    ui.type_drop.set_tooltip_text(b["tip"].as_str());
    let note = b["note"].as_str();
    ui.type_drop.set_opacity(if note.is_some() { 0.45 } else { 1.0 });
    if ui.type_note.get_visible() != note.is_some() {
        ui.type_note.set_label(note.unwrap_or(""));
        ui.type_note.set_visible(note.is_some());
        crate::toolbar::refit(ui);
    }
}
