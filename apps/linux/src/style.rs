//! The chart style popover beside the chart type (ChartTypes.swift's ChartStyleSettings): the type; candle body,
//! border and wick (each on or off, up and down colors); the bars' and baseline's colors or black and white; the line's
//! color and width; bar thickness, area fill and baseline level; the extended-hours shading's color (or the theme's
//! warm gray), its pre/post-market opacity and its overnight one; "Reset to Defaults". The style is the chart's (the core session's `chartStyle` /
//! `setChartStyle`, saved in chart.json, AI control's set_chart_style); the shading is prefs (prefs.json,
//! "chart.extHoursColor" / "chart.extHoursOpacity" / "chart.overnightOpacity", AI control's `set_preferences`).
//! Debug hook: CHARTIZER_POPUP=style opens it.

use crate::settings::color_button;
use crate::{Shared, Ui};
use adw::prelude::*;
use chartizer_core::prefs::defaults::{EXT_HOURS_COLOR, EXT_HOURS_OPACITY, OVERNIGHT_OPACITY};
use chartizer_core::theme::ChartType;
use serde_json::{json, Value};
use std::rc::Rc;

/// The header's style button; the popover is filled from the current settings each time it opens.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).width_request(300).build();
    // Scrolls when the window is short (a popover taller than the screen never opens).
    let scroll = gtk::ScrolledWindow::builder().child(&body).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).propagate_natural_width(true).max_content_height(560).build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    let btn = gtk::MenuButton::builder().icon_name("applications-graphics-symbolic").tooltip_text("Chart Style").popover(&pop).build();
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
    style_section(body, state, ui);
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let (color, opacity, night, tint) = {
        let st = state.borrow();
        (st.s.prefs.ext_hours_color.clone(), st.s.prefs.ext_hours_opacity, st.s.prefs.overnight_opacity, st.s.chart.theme.session_tint().to_string())
    };
    // Extended hours: the shading's color (the theme's when none is set) and its opacity.
    let eth = row("Extended Hours");
    let theme_btn = gtk::Button::builder().label("Theme Color").css_classes(["flat", "caption"]).visible(!color.is_empty()).valign(gtk::Align::Center).build();
    let picker = {
        let (state, ui, theme_btn) = (state.clone(), ui.clone(), theme_btn.clone());
        color_button(if color.is_empty() { &tint } else { &color }, move |hex| {
            if state.borrow().s.prefs.ext_hours_color != hex {
                crate::prefs::set(&state, &ui, json!({"chart.extHoursColor": hex}));
                theme_btn.set_visible(true);
            }
        })
    };
    picker.set_tooltip_text(Some("Pre/post-market and overnight shading"));
    {
        let (state, ui, body) = (state.clone(), ui.clone(), body.clone());
        theme_btn.connect_clicked(move |_| {
            crate::prefs::set(&state, &ui, json!({"chart.extHoursColor": ""}));
            fill(&body, &state, &ui);
        });
    }
    eth.append(&theme_btn);
    eth.append(&picker);
    body.append(&eth);
    body.append(&opacity_row("Opacity", opacity, "chart.extHoursOpacity", state, ui));
    body.append(&opacity_row("Overnight", night, "chart.overnightOpacity", state, ui));
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let reset = gtk::Button::builder().label("Reset to Defaults").halign(gtk::Align::End).build();
    {
        let (state, ui, body) = (state.clone(), ui.clone(), body.clone());
        reset.connect_clicked(move |_| {
            set_style(&state, &ui, json!({"reset": true}));
            crate::prefs::set(&state, &ui, json!({"chart.extHoursColor": EXT_HOURS_COLOR, "chart.extHoursOpacity": EXT_HOURS_OPACITY, "chart.overnightOpacity": OVERNIGHT_OPACITY}));
            fill(&body, &state, &ui);
        });
    }
    body.append(&reset);
}

/// A 0–40 % slider for one of the shading's opacities (prefs.json `key`).
fn opacity_row(title: &str, value: f64, key: &'static str, state: &Shared, ui: &Rc<Ui>) -> gtk::Box {
    let op = row(title);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 40.0, 1.0);
    scale.set_value(value.min(40.0));
    scale.set_width_request(150);
    let pct = gtk::Label::builder().label(format!("{}%", value.round() as i64)).width_chars(4).xalign(1.0).css_classes(["numeric"]).build();
    {
        let (state, ui, pct) = (state.clone(), ui.clone(), pct.clone());
        scale.connect_value_changed(move |s| {
            let v = s.value().round();
            pct.set_label(&format!("{}%", v as i64));
            crate::prefs::set(&state, &ui, json!({ key: v }));
        });
    }
    op.append(&scale);
    op.append(&pct);
    op
}

/// Changes the active chart's style (`{"style": {field: value}}` or `{"reset": true}`), saves it and redraws; the
/// header's type follows.
fn set_style(state: &Shared, ui: &Rc<Ui>, mut cmd: Value) -> Value {
    cmd["cmd"] = json!("setChartStyle");
    let r = state.borrow_mut().s.command(&cmd);
    crate::settings::save(state);
    let k = state.borrow().s.chart.style.kind;
    if let Some(i) = ChartType::ALL.iter().position(|t| *t == k) {
        ui.syncing.set(true);
        ui.type_drop.set_selected(i as u32);
        ui.syncing.set(false);
    }
    ui.area.queue_draw();
    r
}

fn field(state: &Shared, ui: &Rc<Ui>, key: &'static str, v: Value) {
    set_style(state, ui, json!({"style": {key: v}}));
}

/// A slider with its value as a percent: (title, field, range).
fn slider(state: &Shared, ui: &Rc<Ui>, title: &str, key: &'static str, lo: f64, hi: f64, value: f64) -> gtk::Box {
    let r = row(title);
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, lo, hi, 0.01);
    scale.set_value(value);
    scale.set_width_request(150);
    let pct = gtk::Label::builder().label(format!("{:.0}%", value * 100.0)).width_chars(4).xalign(1.0).css_classes(["numeric"]).build();
    {
        let (state, ui, pct) = (state.clone(), ui.clone(), pct.clone());
        scale.connect_value_changed(move |s| {
            pct.set_label(&format!("{:.0}%", s.value() * 100.0));
            field(&state, &ui, key, json!(s.value()));
        });
    }
    r.append(&scale);
    r.append(&pct);
    r
}

fn style_section(body: &gtk::Box, state: &Shared, ui: &Rc<Ui>) {
    let cs = state.borrow_mut().s.command(&json!({"cmd": "chartStyle"}));
    let (style, applied) = (cs["style"].clone(), cs["applied"].clone());
    let color = |key: &'static str| {
        let (state, ui) = (state.clone(), ui.clone());
        let b = color_button(applied[key].as_str().unwrap_or("#000000"), move |hex| field(&state, &ui, key, json!(hex)));
        b
    };
    // Type.
    let ty = row("Type");
    let names: Vec<&str> = ChartType::ALL.iter().map(|t| t.label()).collect();
    let drop = gtk::DropDown::from_strings(&names);
    let cur = state.borrow().s.chart.style.kind;
    drop.set_selected(ChartType::ALL.iter().position(|t| *t == cur).unwrap_or(0) as u32);
    {
        let (state, ui) = (state.clone(), ui.clone());
        drop.connect_selected_notify(move |d| {
            let t = ChartType::ALL[d.selected() as usize];
            state.borrow_mut().s.chart.style.kind = t;
            set_style(&state, &ui, json!({}));
        });
    }
    ty.append(&drop);
    body.append(&ty);
    // Candle parts: on / off, up and down colors.
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(6).build();
    for (c, t) in [(1, "Up"), (2, "Down")] {
        grid.attach(&gtk::Label::builder().label(t).css_classes(["caption", "dim-label"]).build(), c, 0, 1, 1);
    }
    let parts: [(&str, &'static str, &'static str, &'static str); 3] =
        [("Body", "showBody", "upBody", "downBody"), ("Border", "showBorder", "upBorder", "downBorder"), ("Wick", "showWick", "upWick", "downWick")];
    for (i, (title, flag, up, down)) in parts.into_iter().enumerate() {
        let cb = gtk::CheckButton::builder().label(title).active(style[flag].as_bool().unwrap_or(true)).build();
        {
            let (state, ui) = (state.clone(), ui.clone());
            cb.connect_toggled(move |b| field(&state, &ui, flag, json!(b.is_active())));
        }
        grid.attach(&cb, 0, i as i32 + 1, 1, 1);
        grid.attach(&color(up), 1, i as i32 + 1, 1, 1);
        grid.attach(&color(down), 2, i as i32 + 1, 1, 1);
    }
    let mono = style["monoBars"].as_bool().unwrap_or(false);
    let (upc, downc) = (color("upColor"), color("downColor"));
    upc.set_sensitive(!mono);
    downc.set_sensitive(!mono);
    grid.attach(&gtk::Label::builder().label("Bars, Baseline").xalign(0.0).build(), 0, 4, 1, 1);
    grid.attach(&upc, 1, 4, 1, 1);
    grid.attach(&downc, 2, 4, 1, 1);
    let bw = gtk::CheckButton::builder().label("Black and White").active(mono).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        bw.connect_toggled(move |b| {
            upc.set_sensitive(!b.is_active());
            downc.set_sensitive(!b.is_active());
            field(&state, &ui, "monoBars", json!(b.is_active()));
        });
    }
    grid.attach(&bw, 1, 5, 2, 1);
    grid.attach(&gtk::Label::builder().label("Line").xalign(0.0).build(), 0, 6, 1, 1);
    grid.attach(&color("lineColor"), 1, 6, 1, 1);
    let width = gtk::SpinButton::with_range(0.5, 5.0, 0.5);
    width.set_digits(1);
    width.set_value(style["lineWidth"].as_f64().unwrap_or(1.5));
    width.set_tooltip_text(Some("Line width (pt)"));
    {
        let (state, ui) = (state.clone(), ui.clone());
        width.connect_value_changed(move |w| field(&state, &ui, "lineWidth", json!(w.value())));
    }
    grid.attach(&width, 2, 6, 1, 1);
    body.append(&grid);
    let num = |k: &str, d: f64| style[k].as_f64().unwrap_or(d);
    body.append(&slider(state, ui, "Bar Thickness", "thickness", 0.1, 1.0, num("thickness", 0.7)));
    body.append(&slider(state, ui, "Area Fill", "areaOpacity", 0.0, 0.6, num("areaOpacity", 0.2)));
    body.append(&slider(state, ui, "Baseline Level", "baselineLevel", 0.0, 1.0, num("baselineLevel", 0.5)));
}
