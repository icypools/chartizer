//! The drawing tools: a floating toolbar over the chart's left edge (favorites, more tools, magnet, color and
//! delete for the selected drawing), as on the Mac. Placing, selecting and dragging go through the core.

use crate::{app, menus, settings, Ui};
use adw::prelude::*;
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

/// The setting for the folded strip (AI control's set_preferences drawing_tools_folded too).
const FOLDED_KEY: &str = "draw.railCollapsed";

/// The strip folded to one button or not, as the setting says (CHARTIZER_TOOLS_FOLDED=1 for screenshots).
pub fn show_folded(ui: &Ui) {
    let on = crate::env("CHARTIZER_TOOLS_FOLDED").is_some() || app::pref(FOLDED_KEY) == true;
    let Some(over) = ui.legend_box.parent() else { return };
    let strip = std::iter::successors(over.first_child(), |w| w.next_sibling()).find(|w| w.widget_name() == "drawing-tools");
    if let Some((show, bar)) = strip.and_then(|s| s.first_child().zip(s.last_child())) {
        show.set_visible(on);
        bar.set_visible(!on);
    }
}

pub struct Tools {
    pub widget: gtk::Box,
    pub refresh: Rc<dyn Fn()>,
}

pub fn build(ui: &Rc<Ui>) -> Tools {
    let (tools, icons) = (ui.cmd(json!({"cmd": "tools"})), ui.cmd(json!({"cmd": "icons"})));
    let tools = tools.as_array().cloned().unwrap_or_default();
    let outer = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Start).valign(gtk::Align::Center).margin_start(8).build();
    let bar = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).css_classes(["toolbar", "card", "drawing-tools"]).build();
    // Folded: one button that brings the strip back (the Mac's); unfolded, a chevron at its top folds it.
    let show = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(crate::w("showDrawingTools")).css_classes(["circular", "card"]).build();
    let hide = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(crate::w("hideDrawingTools")).css_classes(["flat"]).build();
    show.connect_clicked(|_| app::set_prefs(json!({FOLDED_KEY: false})));
    hide.connect_clicked(|_| app::set_prefs(json!({FOLDED_KEY: true})));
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
    // The strip's refresh, for handlers built before it.
    let lock_refresh: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
    let set_tool = {
        let (ui, later) = (ui.clone(), lock_refresh.clone());
        Rc::new(move |tool: Option<String>| {
            // The tool already in hand is put down by the core.
            ui.cmd(json!({"cmd": if tool.is_some() { "setTool" } else { "escape" }, "tool": tool}));
            ui.area.queue_draw();
            ui.area.grab_focus();
            // The other tools and the cursor follow.
            if let Some(f) = later.borrow().clone() {
                f();
            }
        })
    };
    // Guards re-entry while refresh() sets the toggles.
    let syncing = Rc::new(std::cell::Cell::new(false));
    // The cursor: lit while no tool is being placed; a click puts the tool down.
    let cursor = gtk::ToggleButton::builder().child(&glyph(icons["cursor"].as_str().unwrap_or(""))).tooltip_text(crate::w("cursor")).css_classes(["flat"]).build();
    {
        let (set_tool, syncing) = (set_tool.clone(), syncing.clone());
        cursor.connect_toggled(move |_| {
            if syncing.get() {
                return;
            }
            set_tool(None);
        });
    }
    bar.append(&cursor);
    bar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    for (name, b) in buttons.iter() {
        let (set_tool, name, syncing) = (set_tool.clone(), name.clone(), syncing.clone());
        b.connect_toggled(move |_| {
            if !syncing.get() {
                set_tool(Some(name.clone()));
            }
        });
        bar.append(b);
    }
    // More tools.
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(crate::w("moreDrawingTools")).css_classes(["flat"]).direction(gtk::ArrowType::Right).build();
    let (u, others) = (ui.clone(), tools.iter().filter(|t| t["favorite"] != true).cloned().collect::<Vec<_>>());
    let items = move || {
        // The one being placed is marked.
        let tool = u.cmd(json!({"cmd": "drawState"}))["tool"].take();
        others.iter().map(|t| json!({"id": t["name"], "label": t["title"], "checked": t["name"] == tool, "choice": true})).collect()
    };
    menus::hang(&more, items, move |it| set_tool(it["id"].as_str().map(String::from)));
    bar.append(&more);
    bar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let magnet = gtk::ToggleButton::builder()
        .child(&glyph(icons["magnet"].as_str().unwrap_or("")))
        .css_classes(["flat"])
        .build();
    {
        let (ui, syncing) = (ui.clone(), syncing.clone());
        magnet.connect_toggled(move |b| if !syncing.get() {
            ui.cmd(json!({"cmd": "magnet", "on": b.is_active()}));
        });
    }
    bar.append(&magnet);
    // Lock chart in place: no moving, zooming or drawing by hand until unlocked (the core refuses the gestures).
    let lock = gtk::ToggleButton::builder().icon_name("changes-allow-symbolic").css_classes(["flat"]).build();
    {
        let (ui, syncing, refresh) = (ui.clone(), syncing.clone(), lock_refresh.clone());
        lock.connect_toggled(move |b| {
            if syncing.get() {
                return;
            }
            ui.cmd(json!({"cmd": "lock", "on": b.is_active()}));
            if let Some(f) = refresh.borrow().clone() {
                f();
            }
        });
    }
    bar.append(&lock);
    // The selected drawing: its color, and delete.
    let (u, own) = (ui.clone(), syncing.clone());
    let color = settings::color_button("", move |hex| if !own.get() {
        u.cmd(json!({"cmd": "setDrawingColor", "color": hex}));
        u.area.queue_draw();
    });
    color.set_tooltip_text(Some(crate::w("drawingColor")));
    color.set_visible(false);
    bar.append(&color);
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("deleteDrawingHelp")).css_classes(["flat"]).visible(false).build();
    bar.append(&delete);
    let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text(crate::w("removeDrawings")).css_classes(["flat"]).build();
    bar.append(&clear);
    let refresh: Rc<dyn Fn()> = {
        let (ui, buttons, cursor, magnet, lock, color, delete, clear, syncing) = (ui.clone(), buttons.clone(), cursor.clone(), magnet.clone(), lock.clone(), color.clone(), delete.clone(), clear.clone(), syncing.clone());
        Rc::new(move || {
            let ds: Value = ui.cmd(json!({"cmd":"drawState"}));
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
        })
    };
    {
        let ui = ui.clone();
        delete.connect_clicked(move |_| ui.run("deleteDrawing", Value::Null));
    }
    {
        let (ui, refresh) = (ui.clone(), refresh.clone());
        clear.connect_clicked(move |_| {
            ui.cmd(json!({"cmd": "clearDrawings"}));
            refresh();
            ui.area.queue_draw();
        });
    }
    *lock_refresh.borrow_mut() = Some(refresh.clone());
    refresh();
    outer.set_widget_name("drawing-tools");
    Tools { widget: outer, refresh }
}
