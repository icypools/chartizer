//! The drawing tools: a floating toolbar over the chart's left edge (favorites, more tools, magnet, color and
//! delete for the selected drawing), as on the Mac. Placing, selecting and dragging go through the core.

use crate::{app, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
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
    let more_menu = gtk::gio::Menu::new();
    for t in tools.iter().filter(|t| t["favorite"].as_bool() != Some(true)) {
        let name = t["name"].as_str().unwrap_or_default();
        let item = gtk::gio::MenuItem::new(t["title"].as_str(), None);
        item.set_action_and_target_value(Some("win.draw-tool"), Some(&name.to_variant()));
        more_menu.append_item(&item);
    }
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(crate::w("moreDrawingTools")).menu_model(&more_menu).css_classes(["flat"]).direction(gtk::ArrowType::Right).build();
    bar.append(&more);
    {
        // Stateful: the menu marks the tool being placed (refresh keeps the state).
        let a = gtk::gio::SimpleAction::new_stateful("draw-tool", Some(glib::VariantTy::STRING), &"".to_variant());
        let set_tool = set_tool.clone();
        a.connect_activate(move |_, v| set_tool(v.and_then(|v| v.get::<String>())));
        ui.actions.add_action(&a);
    }
    bar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let magnet = gtk::ToggleButton::builder()
        .child(&glyph(icons["magnet"].as_str().unwrap_or("")))
        .tooltip_text(crate::w("magnetHelp"))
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
    let color = gtk::ColorDialogButton::builder().dialog(&gtk::ColorDialog::builder().with_alpha(false).build()).tooltip_text(crate::w("drawingColor")).visible(false).build();
    {
        let (ui, syncing) = (ui.clone(), syncing.clone());
        color.connect_rgba_notify(move |b| {
            if syncing.get() {
                return;
            }
            let c = b.rgba();
            let hex = format!("#{:02X}{:02X}{:02X}", (c.red() * 255.0).round() as u8, (c.green() * 255.0).round() as u8, (c.blue() * 255.0).round() as u8);
            ui.cmd(json!({"cmd": "setDrawingColor", "color": hex}));
            ui.area.queue_draw();
        });
    }
    bar.append(&color);
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("deleteDrawingHelp")).css_classes(["flat"]).visible(false).build();
    bar.append(&delete);
    let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text(crate::w("removeDrawings")).css_classes(["flat"]).build();
    bar.append(&clear);
    let refresh: Rc<dyn Fn()> = {
        let (ui, buttons, cursor, magnet, lock, color, delete, clear, syncing, win) = (ui.clone(), buttons.clone(), cursor.clone(), magnet.clone(), lock.clone(), color.clone(), delete.clone(), clear.clone(), syncing.clone(), ui.actions.clone());
        Rc::new(move || {
            let ds: Value = ui.cmd(json!({"cmd":"drawState"}));
            syncing.set(true);
            for (name, b) in buttons.iter() {
                b.set_active(ds["tool"].as_str() == Some(name.as_str()));
            }
            cursor.set_active(!ds["tool"].is_string());
            magnet.set_active(ds["magnet"].as_bool().unwrap_or(false));
            let locked = ds["locked"].as_bool().unwrap_or(false);
            lock.set_active(locked);
            lock.set_icon_name(if locked { "changes-prevent-symbolic" } else { "changes-allow-symbolic" });
            lock.set_tooltip_text(ds["lockTip"].as_str());
            if let Some(a) = win.lookup_action("draw-tool").and_downcast::<gtk::gio::SimpleAction>() {
                a.set_state(&ds["tool"].as_str().unwrap_or("").to_variant());
            }
            let sel = ds["selected"].is_string();
            color.set_visible(sel);
            delete.set_visible(sel);
            clear.set_sensitive(ds["canClear"] == true);
            if let Some(c) = ds["color"].as_str().and_then(|c| gdk::RGBA::parse(&c[..7.min(c.len())]).ok()) {
                color.set_rgba(&c);
            }
            syncing.set(false);
        })
    };
    {
        let ui = ui.clone();
        delete.connect_clicked(move |_| crate::series::run(&ui, "deleteDrawing", ""));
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
