//! Where the chart's prices come from: the source label at its bottom left (pages.rs `chartSource`), which for a crypto
//! symbol or an index name is a button with the core's menu of sources (menus.rs `crypto_feed`, `index_feed`), and a
//! perpetual's funding and open interest under the legend.

use crate::widgets::text;
use crate::Ui;
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::rc::Rc;

/// About how tall the label is.
const HEIGHT: f64 = 24.0;

pub struct Source {
    /// The label's place over the chart: the broker's warning (sources.rs), then the label or the menu's button.
    pub row: gtk::Box,
    label: gtk::Label,
    pub menu: gtk::MenuButton,
    menu_label: gtk::Label,
    /// A perpetual's line, in the legend.
    pub line: gtk::Label,
}

pub fn source(warning: &gtk::Button) -> Source {
    let words = || gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(56);
    let look = ["scale-capsule", "source-label", "caption"];
    let label = words().visible(false).css_classes(look).can_target(false).build();
    let menu_label = words().build();
    let menu = gtk::MenuButton::builder().child(&menu_label).always_show_arrow(true).has_frame(false).css_classes(look).tooltip_text(crate::w("feedAbout")).visible(false).build();
    let line = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).margin_start(10).visible(false).css_classes(["caption", "dim-label", "numeric"]).can_target(false).build();
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).halign(gtk::Align::Start).valign(gtk::Align::End).build();
    row.append(warning);
    row.append(&label);
    row.append(&menu);
    Source { row, label, menu, menu_label, line }
}

/// The active chart's source as it reads now.
pub fn show(ui: &Ui) {
    let v = chartizer_ffi::call(&json!({"fn": "chartSource", "chart": ui.chart()}));
    let (s, label, line, menu) = (&ui.source, text(&v, "label"), text(&v, "line"), v["menu"] == true);
    s.label.set_label(label);
    s.label.set_visible(!label.is_empty() && !menu);
    s.menu_label.set_label(if label.is_empty() { crate::w("dataSource") } else { label });
    s.menu.set_visible(menu);
    s.line.set_label(line);
    s.line.set_visible(!line.is_empty());
}

/// Keeps the label at the active chart's bottom left, clear of the drawing strip, on the price chart above any indicator
/// pane and the lowest row of event bubbles; from the draw, on the next idle and only when it moved.
pub fn place(ui: &Ui) {
    let (f, size) = { let g = ui.grid.borrow(); (g.frame(ui.active()), g.size) };
    let up = ui.with(|s| s.chart.source_label_bottom(f.2, f.3)).unwrap_or(0.0);
    let bottom = f.1 + f.3 - up;
    let left = f.0 + chartizer_core::legend::inset(ui.grid.borrow().tools, f.0, 10.0, bottom - HEIGHT, HEIGHT);
    let m = (left as i32, (size.1 - bottom).max(0.0) as i32);
    let row = ui.source.row.clone();
    if (row.margin_start(), row.margin_bottom()) != m {
        glib::idle_add_local_once(move || {
            row.set_margin_start(m.0);
            row.set_margin_bottom(m.1);
        });
    }
}

/// Draws a core source menu (menus.rs `crypto_feed` / `index_feed`) in the popover: choices as radio checks, sections
/// under a heading, the "Add One Source…" submenu folded; a choice runs `run` with its id.
fn render(body: &gtk::Box, pop: &gtk::Popover, items: &Value, run: Rc<dyn Fn(&str)>, group: &mut Option<gtk::CheckButton>) {
    for it in items.as_array().into_iter().flatten() {
        if it["separator"] == true {
            body.append(&gtk::Separator::builder().margin_top(4).margin_bottom(4).build());
            continue;
        }
        if let Some(t) = it["section"].as_str() {
            body.append(&gtk::Label::builder().label(t).xalign(0.0).css_classes(["heading"]).margin_top(6).build());
            render(body, pop, &it["items"], run.clone(), group);
            continue;
        }
        let id = it["id"].as_str().unwrap_or("").to_string();
        let label = it["label"].as_str().unwrap_or("");
        if it.get("items").is_some() {
            let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_start(12).build();
            for sub in it["items"].as_array().into_iter().flatten() {
                let b = gtk::Button::builder().label(sub["label"].as_str().unwrap_or("")).css_classes(["flat"]).sensitive(sub["enabled"] != false).build();
                if let Some(l) = b.child().and_downcast::<gtk::Label>() {
                    l.set_xalign(0.0);
                }
                let (pop, run, id) = (pop.clone(), run.clone(), sub["id"].as_str().unwrap_or("").to_string());
                b.connect_clicked(move |_| {
                    pop.popdown();
                    run(&id);
                });
                inner.append(&b);
            }
            body.append(&gtk::Expander::builder().label(label).child(&inner).margin_top(4).build());
            continue;
        }
        let c = gtk::CheckButton::builder().label(label).active(it["checked"] == true).build();
        c.set_group(group.as_ref());
        if group.is_none() {
            *group = Some(c.clone());
        }
        let (pop, run) = (pop.clone(), run.clone());
        c.connect_toggled(move |c| {
            if c.is_active() {
                pop.popdown();
                run(&id);
            }
        });
        body.append(&c);
    }
}

/// The menu of sources, filled when it opens (an exchange may have to be asked first).
pub fn install(ui: &Rc<Ui>) {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let scroll = gtk::ScrolledWindow::builder().child(&body).propagate_natural_height(true).max_content_height(520).hscrollbar_policy(gtk::PolicyType::Never).build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    ui.source.menu.set_popover(Some(&pop));
    let ui = ui.clone();
    pop.connect_show(move |pop| {
        crate::widgets::clear(&body);
        body.append(&gtk::Label::builder().label(crate::w("feedLoading")).css_classes(["dim-label"]).build());
        let (body, pop, ui, symbol) = (body.clone(), pop.clone(), ui.clone(), ui.symbol());
        glib::spawn_future_local(async move {
            let req = json!({"fn": "feedMenu", "symbol": symbol});
            let m: Value = crate::ci::blocking(move || chartizer_ffi::call(&req)).await.unwrap_or_default();
            crate::widgets::clear(&body);
            let run: Rc<dyn Fn(&str)> = Rc::new(move |id: &str| _ = ui.here(json!({"fn": "feedPick", "symbol": symbol, "id": id})));
            render(&body, &pop, &m["items"], run, &mut None);
        });
    });
}
