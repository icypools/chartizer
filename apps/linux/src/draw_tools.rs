//! The drawing tools: a floating toolbar over the chart's left edge (favorites, more tools, magnet, color and
//! delete for the selected drawing), as on the Mac. Placing, selecting and dragging go through the core.

use crate::{menus, settings, Ui};
use adw::prelude::*;
use gtk::glib::{self, clone};
use serde_json::{json, Value};
use std::rc::Rc;

/// A 16 × 16 glyph from the core's icon polygons, filled with the widget's foreground color.
fn glyph(path: &str) -> gtk::DrawingArea {
    let polys: Vec<Vec<(f64, f64)>> = path
        .split('Z')
        .filter(|p| !p.trim().is_empty())
        .map(|p| {
            p.split(['M', 'L'])
                .filter_map(|xy| {
                    let mut it = xy.trim().split(',');
                    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
                })
                .collect()
        })
        .collect();
    let a = gtk::DrawingArea::builder().content_width(16).content_height(16).build();
    a.set_draw_func(move |a, cr, _, _| {
        let c = a.color();
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
        for p in &polys {
            for (i, (x, y)) in p.iter().enumerate() {
                if i == 0 {
                    cr.move_to(*x, *y)
                } else {
                    cr.line_to(*x, *y)
                }
            }
            cr.close_path();
        }
        let _ = cr.fill();
    });
    a
}

/// The strip as the core has it now.
pub fn refresh(ui: &Ui) {
    if let Some(f) = ui.refresh_tools.borrow().as_ref() {
        f();
    }
}

pub fn build(ui: &Rc<Ui>) -> gtk::Box {
    let (tools, icons) = (ui.cmd(json!({"cmd": "tools"})), ui.cmd(json!({"cmd": "icons"})));
    let tools = tools.as_array().cloned().unwrap_or_default();
    let outer = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Start).valign(gtk::Align::Center).margin_start(8).build();
    let bar = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).css_classes(["toolbar", "card", "drawing-tools"]).build();
    // Folded: one button that brings the strip back (the Mac's); unfolded, a chevron at its top folds it.
    let show = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(crate::w("showDrawingTools")).css_classes(["circular", "card"]).build();
    let hide = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(crate::w("hideDrawingTools")).css_classes(["flat"]).build();
    for b in [&show, &hide] {
        b.connect_clicked(clone!(#[weak] ui, move |_| ui.run("foldTools", Value::Null)));
    }
    bar.append(&hide);
    outer.append(&show);
    outer.append(&bar);
    let buttons: Rc<Vec<(String, gtk::ToggleButton)>> = Rc::new(
        tools
            .iter()
            .filter(|t| t["favorite"].as_bool() == Some(true))
            .map(|t| {
                let name = t["name"].as_str().unwrap_or_default().to_string();
                let b = gtk::ToggleButton::builder().child(&glyph(t["icon"].as_str().unwrap_or(""))).tooltip_text(t["title"].as_str().unwrap_or_default()).css_classes(["flat"]).build();
                (name, b)
            })
            .collect(),
    );
    let set_tool = Rc::new(clone!(#[weak] ui, move |tool: Option<String>| {
        // The tool already in hand is put down by the core.
        ui.cmd(json!({"cmd": "setTool", "tool": tool}));
        ui.area.queue_draw();
        ui.area.grab_focus();
        // The other tools and the cursor follow.
        refresh(&ui);
    }));
    // Guards re-entry while refresh() sets the toggles.
    let syncing = Rc::new(std::cell::Cell::new(false));
    // The cursor: lit while no tool is being placed; a click puts the tool down.
    let cursor = gtk::ToggleButton::builder().child(&glyph(icons["cursor"].as_str().unwrap_or(""))).tooltip_text(crate::w("cursor")).css_classes(["flat"]).build();
    cursor.connect_toggled(clone!(#[strong] set_tool, #[strong] syncing, move |_| if !syncing.get() {
        set_tool(None);
    }));
    bar.append(&cursor);
    bar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    for (name, b) in buttons.iter() {
        b.connect_toggled(clone!(#[strong] set_tool, #[strong] syncing, #[strong] name, move |_| if !syncing.get() {
            set_tool(Some(name.clone()));
        }));
        bar.append(b);
    }
    // More tools.
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(crate::w("moreDrawingTools")).css_classes(["flat"]).direction(gtk::ArrowType::Right).build();
    let others: Vec<Value> = tools.iter().filter(|t| t["favorite"] != true).cloned().collect();
    let items = clone!(#[weak] ui, #[upgrade_or_default] move || {
        // The one being placed is marked.
        let tool = ui.cmd(json!({"cmd": "drawState"}))["tool"].take();
        others.iter().map(|t| json!({"id": t["name"], "label": t["title"], "checked": t["name"] == tool, "choice": true})).collect()
    });
    menus::hang(&more, items, move |it| set_tool(it["id"].as_str().map(String::from)));
    bar.append(&more);
    bar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let magnet = gtk::ToggleButton::builder()
        .child(&glyph(icons["magnet"].as_str().unwrap_or("")))
        .css_classes(["flat"])
        .build();
    magnet.connect_toggled(clone!(#[weak] ui, #[strong] syncing, move |b| if !syncing.get() {
        ui.cmd(json!({"cmd": "magnet", "on": b.is_active()}));
    }));
    bar.append(&magnet);
    // Lock chart in place: no moving, zooming or drawing by hand until unlocked (the core refuses the gestures).
    let lock = gtk::ToggleButton::builder().icon_name("changes-allow-symbolic").css_classes(["flat"]).build();
    lock.connect_toggled(clone!(#[weak] ui, #[strong] syncing, move |b| if !syncing.get() {
        ui.cmd(json!({"cmd": "lock", "on": b.is_active()}));
        refresh(&ui);
    }));
    bar.append(&lock);
    // The selected drawing: its color, and delete.
    let color = settings::color_button("", clone!(#[weak] ui, #[strong] syncing, move |hex| if !syncing.get() {
        ui.cmd(json!({"cmd": "setDrawingColor", "color": hex}));
        ui.area.queue_draw();
    }));
    color.set_tooltip_text(Some(crate::w("drawingColor")));
    color.set_visible(false);
    bar.append(&color);
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("deleteDrawingHelp")).css_classes(["flat"]).visible(false).build();
    bar.append(&delete);
    let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text(crate::w("removeDrawings")).css_classes(["flat"]).build();
    bar.append(&clear);
    delete.connect_clicked(clone!(#[weak] ui, move |_| ui.run("deleteDrawing", Value::Null)));
    clear.connect_clicked(clone!(#[weak] ui, move |_| {
        ui.cmd(json!({"cmd": "clearDrawings"}));
        refresh(&ui);
        ui.area.queue_draw();
    }));
    ui.refresh_tools.replace(Some(Rc::new(clone!(#[weak] ui, move || {
        let ds: Value = ui.cmd(json!({"cmd":"drawState"}));
        show.set_visible(ds["folded"] == true);
        bar.set_visible(ds["folded"] != true);
        syncing.set(true);
        for (name, b) in buttons.iter() {
            b.set_active(ds["tool"].as_str() == Some(name.as_str()));
        }
        cursor.set_active(!ds["tool"].is_string());
        magnet.set_active(ds["magnet"] == true);
        magnet.set_tooltip_text(ds["magnetTip"].as_str());
        let locked = ds["locked"] == true;
        lock.set_active(locked);
        lock.set_icon_name(if locked { "changes-prevent-symbolic" } else { "changes-allow-symbolic" });
        lock.set_tooltip_text(ds["lockTip"].as_str());
        let sel = ds["selected"].is_string();
        color.set_visible(sel);
        delete.set_visible(sel);
        clear.set_sensitive(ds["canClear"] == true);
        if let Some(c) = ds["color"].as_str() {
            color.set_rgba(&settings::rgba(c));
        }
        syncing.set(false);
    }))));
    refresh(ui);
    outer.set_widget_name("drawing-tools");
    outer
}
