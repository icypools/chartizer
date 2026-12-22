//! The drawing tools: a floating toolbar over the chart's left edge (favorites, more tools, magnet, color and
//! delete for the selected drawing), as on the Mac. Placing, selecting and dragging go through the core.

use crate::{settings, Shared, Ui};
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

/// prefs.json's key for the folded strip (the Mac's).
const FOLDED_KEY: &str = "draw.railCollapsed";

thread_local! {
    static SET_FOLDED: std::cell::RefCell<Option<Rc<dyn Fn(bool)>>> = const { std::cell::RefCell::new(None) };
}

fn prefs_map() -> serde_json::Map<String, Value> {
    crate::user_read(crate::config_dir().join("prefs.json")).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default()
}

/// Whether the strip is folded to one button (prefs.json; CHARTIZER_TOOLS_FOLDED=1 for screenshots).
fn folded() -> bool {
    crate::env("CHARTIZER_TOOLS_FOLDED").is_some() || prefs_map().get(FOLDED_KEY).and_then(Value::as_bool).unwrap_or(false)
}

/// Folds or unfolds the strip and remembers it (the button, or AI control's set_preferences drawing_tools_folded).
pub fn set_folded(on: bool) {
    let mut m = prefs_map();
    if on {
        m.insert(FOLDED_KEY.into(), json!(true));
    } else {
        m.remove(FOLDED_KEY);
    }
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("prefs.json"), chartizer_core::prefs::file_text(&m));
    crate::undo::changed();
    if let Some(f) = SET_FOLDED.with(|f| f.borrow().clone()) {
        f(on);
    }
}

pub struct Tools {
    pub widget: gtk::Box,
    pub refresh: Rc<dyn Fn()>,
}

pub fn build(state: &Shared, ui: &Rc<Ui>) -> Tools {
    let (tools, icons) = {
        let mut st = state.borrow_mut();
        (st.s.command(&json!({"cmd":"tools"})), st.s.command(&json!({"cmd":"icons"})))
    };
    let tools = tools.as_array().cloned().unwrap_or_default();
    let outer = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Start).valign(gtk::Align::Center).margin_start(8).build();
    let bar = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).css_classes(["toolbar", "card", "drawing-tools"]).build();
    // Folded: one button that brings the strip back (the Mac's); unfolded, a chevron at its top folds it.
    let show = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(crate::w("showDrawingTools")).css_classes(["circular", "card"]).build();
    let hide = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(crate::w("hideDrawingTools")).css_classes(["flat"]).build();
    show.connect_clicked(|_| set_folded(false));
    hide.connect_clicked(|_| set_folded(true));
    bar.append(&hide);
    outer.append(&show);
    outer.append(&bar);
    let apply_folded: Rc<dyn Fn(bool)> = {
        let (show, bar) = (show.clone(), bar.clone());
        Rc::new(move |on| {
            show.set_visible(on);
            bar.set_visible(!on);
        })
    };
    apply_folded(folded());
    SET_FOLDED.with(|f| *f.borrow_mut() = Some(apply_folded));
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
        let (state, ui, later) = (state.clone(), ui.clone(), lock_refresh.clone());
        Rc::new(move |tool: Option<String>| {
            state.borrow_mut().s.command(&json!({"cmd":"setTool","tool":tool}));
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
    let cursor = gtk::ToggleButton::builder().child(&glyph("M3,1L3,13L6.2,10.2L8.4,15L10.4,14.1L8.3,9.5L12.5,9.5Z")).tooltip_text(crate::w("cursor")).css_classes(["flat"]).build();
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
        let (set_tool, name, syncing, refresh_later) = (set_tool.clone(), name.clone(), syncing.clone(), ());
        let _ = refresh_later;
        b.connect_toggled(move |b| {
            if syncing.get() {
                return;
            }
            set_tool(if b.is_active() { Some(name.clone()) } else { None });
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
        let (state, syncing) = (state.clone(), syncing.clone());
        magnet.connect_toggled(move |b| {
            if syncing.get() {
                return;
            }
            state.borrow_mut().s.command(&json!({"cmd":"magnet","on":b.is_active()}));
            settings::save(&state);
        });
    }
    bar.append(&magnet);
    // Lock chart in place: no moving, zooming or drawing by hand until unlocked (the core refuses the gestures).
    let lock = gtk::ToggleButton::builder().icon_name("changes-allow-symbolic").tooltip_text(crate::w("lockChart")).css_classes(["flat"]).build();
    {
        let (state, syncing, refresh) = (state.clone(), syncing.clone(), lock_refresh.clone());
        lock.connect_toggled(move |b| {
            if syncing.get() {
                return;
            }
            state.borrow_mut().s.command(&json!({"cmd":"lock","on":b.is_active()}));
            settings::save(&state);
            if let Some(f) = refresh.borrow().clone() {
                f();
            }
        });
    }
    bar.append(&lock);
    // The selected drawing: its color, and delete.
    let color = gtk::ColorDialogButton::builder().dialog(&gtk::ColorDialog::builder().with_alpha(false).build()).tooltip_text(crate::w("drawingColor")).visible(false).build();
    {
        let (state, ui, syncing) = (state.clone(), ui.clone(), syncing.clone());
        color.connect_rgba_notify(move |b| {
            if syncing.get() {
                return;
            }
            let c = b.rgba();
            let hex = format!("#{:02X}{:02X}{:02X}", (c.red() * 255.0).round() as u8, (c.green() * 255.0).round() as u8, (c.blue() * 255.0).round() as u8);
            state.borrow_mut().s.command(&json!({"cmd":"setDrawingColor","color":hex}));
            settings::save(&state);
            ui.area.queue_draw();
        });
    }
    bar.append(&color);
    let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("deleteDrawingHelp")).css_classes(["flat"]).visible(false).build();
    bar.append(&delete);
    let clear = gtk::Button::builder().icon_name("edit-clear-all-symbolic").tooltip_text(crate::w("removeDrawings")).css_classes(["flat"]).build();
    bar.append(&clear);
    let refresh: Rc<dyn Fn()> = {
        let (state, buttons, cursor, magnet, lock, color, delete, syncing, win) = (state.clone(), buttons.clone(), cursor.clone(), magnet.clone(), lock.clone(), color.clone(), delete.clone(), syncing.clone(), ui.actions.clone());
        Rc::new(move || {
            let ds: Value = state.borrow_mut().s.command(&json!({"cmd":"drawState"}));
            syncing.set(true);
            for (name, b) in buttons.iter() {
                b.set_active(ds["tool"].as_str() == Some(name.as_str()));
            }
            cursor.set_active(!ds["tool"].is_string());
            magnet.set_active(ds["magnet"].as_bool().unwrap_or(false));
            let locked = ds["locked"].as_bool().unwrap_or(false);
            lock.set_active(locked);
            lock.set_icon_name(if locked { "changes-prevent-symbolic" } else { "changes-allow-symbolic" });
            lock.set_tooltip_text(Some(if locked { crate::w("unlockChartHelp") } else { crate::w("lockChart") }));
            if let Some(a) = win.lookup_action("draw-tool").and_downcast::<gtk::gio::SimpleAction>() {
                a.set_state(&ds["tool"].as_str().unwrap_or("").to_variant());
            }
            let sel = ds["selected"].is_string();
            color.set_visible(sel);
            delete.set_visible(sel);
            if let Some(c) = ds["color"].as_str().and_then(|c| gdk::RGBA::parse(&c[..7.min(c.len())]).ok()) {
                color.set_rgba(&c);
            }
            syncing.set(false);
        })
    };
    {
        let (state, ui, refresh) = (state.clone(), ui.clone(), refresh.clone());
        delete.connect_clicked(move |_| {
            state.borrow_mut().s.command(&json!({"cmd":"deleteSelected"}));
            settings::save(&state);
            refresh();
            ui.area.queue_draw();
        });
    }
    {
        let (state, ui, refresh) = (state.clone(), ui.clone(), refresh.clone());
        clear.connect_clicked(move |_| {
            state.borrow_mut().s.command(&json!({"cmd":"clearDrawings"}));
            settings::save(&state);
            refresh();
            ui.area.queue_draw();
        });
    }
    *lock_refresh.borrow_mut() = Some(refresh.clone());
    refresh();
    outer.set_widget_name("drawing-tools");
    Tools { widget: outer, refresh }
}
