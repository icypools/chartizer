//! Where the chart's prices come from: the source label at its bottom left (pages.rs `chartSource`), which for a crypto
//! symbol or an index name is a button with the core's menu of sources (menus.rs `crypto_feed`, `index_feed`), and a
//! perpetual's funding and open interest under the legend.

use crate::widgets::text;
use crate::Ui;
use adw::prelude::*;
use gtk::glib::{self, clone};
use serde_json::{json, Value};
use std::rc::Rc;

/// About how tall the label is.
const HEIGHT: f64 = 24.0;

pub struct Source {
    /// The label's place over the chart: the warning, then the label or the menu's button.
    pub row: gtk::Box,
    /// A broker isn't connected, once its bar was closed: opens Settings' data sources.
    warning: gtk::Button,
    label: gtk::Label,
    pub menu: gtk::MenuButton,
    menu_label: gtk::Label,
    /// A perpetual's line, in the legend.
    pub line: gtk::Label,
}

pub fn source() -> Source {
    let words = || gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(56);
    let warning = gtk::Button::builder().visible(false).css_classes(["flat", "error", "caption"]).tooltip_text(crate::w("reconnectHelp")).build();
    let look = ["scale-capsule", "source-label", "caption"];
    let label = words().visible(false).css_classes(look).can_target(false).build();
    let menu_label = words().build();
    let menu = gtk::MenuButton::builder().child(&menu_label).always_show_arrow(true).has_frame(false).css_classes(look).tooltip_text(crate::w("feedAbout")).visible(false).build();
    let line = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).margin_start(10).visible(false).css_classes(["caption", "dim-label", "numeric"]).can_target(false).build();
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).halign(gtk::Align::Start).valign(gtk::Align::End).build();
    row.append(&warning);
    row.append(&label);
    row.append(&menu);
    Source { row, warning, label, menu, menu_label, line }
}

/// The active chart's source as it reads now.
pub fn show(ui: &Ui) {
    let v = chartizer_ffi::call(&json!({"fn": "chartSource", "chart": ui.chart()}));
    let (s, label, line, menu) = (&ui.source, text(&v, "label"), text(&v, "line"), v["menu"] == true);
    s.label.set_label(label);
    s.label.set_visible(!label.is_empty() && !menu);
    s.menu_label.set_label(label);
    s.menu.set_visible(menu);
    s.line.set_label(line);
    s.line.set_visible(!line.is_empty());
    s.warning.set_label(text(&v, "warning"));
    s.warning.set_visible(v["warning"].is_string());
}

/// Keeps the label at the active chart's bottom left, clear of the drawing strip, on the price chart above any indicator
/// pane and the lowest row of event bubbles; from the draw, on the next idle and only when it moved.
pub fn place(ui: &Ui) {
    let (f, size) = { let g = ui.grid.borrow(); (g.frame(ui.active()), g.size) };
    let up = ui.with(|s| s.chart.source_label_bottom(f.2, f.3)).unwrap_or(0.0);
    let bottom = f.1 + f.3 - up;
    let left = f.0 + crate::grid::inset(ui.chart(), 10.0, f.3 - up - HEIGHT, HEIGHT);
    let m = (left as i32, (size.1 - bottom).max(0.0) as i32);
    let row = ui.source.row.clone();
    if (row.margin_start(), row.margin_bottom()) != m {
        glib::idle_add_local_once(move || {
            row.set_margin_start(m.0);
            row.set_margin_bottom(m.1);
        });
    }
}

/// The menu of sources, loaded when it opens (an exchange may have to be asked first).
pub fn install(ui: &Rc<Ui>) {
    ui.source.warning.connect_clicked(clone!(#[weak] ui, move |_| ui.run("settings:data", Value::Null)));
    crate::menus::hang_loaded(&ui.source.menu, "feedLoading", clone!(#[weak] ui, #[upgrade_or_default] move || json!({"fn": "feedMenu", "chart": ui.chart()})),
        clone!(#[weak] ui, move |it| _ = ui.here(json!({"fn": "feedPick", "chart": ui.chart(), "id": it["id"]}))));
}
