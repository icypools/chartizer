//! Symbol flags: a colored marker at the left edge of a symbol's row in every watchlist, set from the row's menu or
//! with Alt+Return (chartizer_core::flags). Kept in prefs.json ("watchlist.flags", "watchlist.flagColors": the Mac's
//! keys), which AI control's flag tools write too.

use crate::{Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// The color used last, which Alt+Return flags with.
    static LAST: RefCell<String> = RefCell::new("red".into());
}

fn text() -> String {
    crate::user_read(crate::config_dir().join("prefs.json")).unwrap_or_else(|| "{}".into())
}

/// `{"colors", "flags": {SYM: {color, hex, name}}, "count"}`.
pub fn view(_state: &Shared) -> Value {
    chartizer_core::flags::view(&text())
}

/// One edit (flags.rs `edit`), saved; the list redraws. The core's message when it is refused.
pub fn edit(state: &Shared, ui: &Rc<Ui>, op: Value) -> Option<String> {
    match chartizer_core::flags::edit(&text(), &op) {
        Ok(t) => {
            let _ = std::fs::create_dir_all(crate::config_dir());
            crate::user_write(crate::config_dir().join("prefs.json"), t);
            crate::undo::changed();
            crate::fill_list(state, ui);
            None
        }
        Err(e) => Some(e),
    }
}

/// Alt+Return: flags with the color used last, or removes the flag.
pub fn toggle(state: &Shared, ui: &Rc<Ui>, symbol: &str) {
    let last = LAST.with(|l| l.borrow().clone());
    if edit(state, ui, json!({"op": "toggle", "symbol": symbol, "color": last})).is_some() {
        LAST.with(|l| *l.borrow_mut() = "red".into());
        edit(state, ui, json!({"op": "toggle", "symbol": symbol}));
    }
}

/// The marker a flagged row starts with: a 3 px bar in the flag's color.
pub fn marker(hex: &str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(3).content_height(16).valign(gtk::Align::Center).tooltip_text("Flagged").build();
    let c = crate::settings::rgba(hex);
    a.set_draw_func(move |_, cr, w, h| {
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 1.0);
        cr.rectangle(0.0, 0.0, w as f64, h as f64);
        let _ = cr.fill();
    });
    a
}

/// The row menu's entries: Flag (the colors, the current one ticked, Flag colors…), Unflag, Unflag all.
pub fn menu_section(state: &Shared, symbol: &str) -> gio::Menu {
    let v = view(state);
    let cur = v["flags"][symbol.to_uppercase()]["color"].as_str().map(String::from);
    let item = |label: &str, action: &str, target: String| {
        let i = gio::MenuItem::new(Some(label), None);
        i.set_action_and_target_value(Some(action), Some(&target.to_variant()));
        i
    };
    let colors = gio::Menu::new();
    for c in v["colors"].as_array().into_iter().flatten() {
        let (id, name) = (c["id"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""));
        let label = if cur.as_deref() == Some(id) { format!("✓ {name}") } else { name.to_string() };
        colors.append_item(&item(&label, "win.flag", format!("{symbol}\n{id}")));
    }
    let more = gio::Menu::new();
    more.append(Some("Flag colors…"), Some("win.flag-colors"));
    colors.append_section(None, &more);
    let sec = gio::Menu::new();
    sec.append_submenu(Some("Flag"), &colors);
    if cur.is_some() {
        sec.append_item(&item("Unflag", "win.unflag", symbol.to_string()));
    }
    if v["count"].as_u64().unwrap_or(0) > 0 {
        sec.append(Some("Unflag all"), Some("win.unflag-all"));
    }
    sec
}

pub fn install_actions(state: &Shared, ui: &Rc<Ui>) {
    let str_ty = Some(glib::VariantTy::STRING);
    let add = |name: &str, ty: Option<&glib::VariantTy>, f: Box<dyn Fn(&Shared, &Rc<Ui>, Option<&glib::Variant>)>| {
        let a = gio::SimpleAction::new(name, ty);
        let (state, ui2) = (state.clone(), ui.clone());
        a.connect_activate(move |_, v| f(&state, &ui2, v));
        ui.window.add_action(&a);
    };
    let s = |v: Option<&glib::Variant>| v.and_then(|v| v.get::<String>()).unwrap_or_default();
    add("flag", str_ty, Box::new(move |st, ui, v| {
        let t = s(v);
        if let Some((sym, color)) = t.split_once('\n') {
            LAST.with(|l| *l.borrow_mut() = color.to_string());
            edit(st, ui, json!({"op": "set", "symbol": sym, "color": color}));
        }
    }));
    add("unflag", str_ty, Box::new(move |st, ui, v| {
        edit(st, ui, json!({"op": "clear", "symbol": s(v)}));
    }));
    add("unflag-all", None, Box::new(|st, ui, _| {
        edit(st, ui, json!({"op": "clearAll"}));
    }));
    add("flag-colors", None, Box::new(|st, ui, _| colors_dialog(st, ui)));
}

/// The flag colors: the seven built in, the ones added (with Remove), a new one, and Reset to defaults.
fn colors_dialog(state: &Shared, ui: &Rc<Ui>) {
    let dialog = adw::Dialog::builder().title("Flag colors").content_width(320).build();
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&body));
    dialog.set_child(Some(&tv));
    let fill: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let run = {
        let fill = fill.clone();
        move || {
            if let Some(f) = fill.borrow().as_ref() {
                f()
            }
        }
    };
    {
        let (state, ui, body, run) = (state.clone(), ui.clone(), body.clone(), run.clone());
        *fill.borrow_mut() = Some(Box::new(move || {
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            let v = view(&state);
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            let mut added = 0;
            for c in v["colors"].as_array().into_iter().flatten() {
                let (id, name, hex) = (c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or(""), c["hex"].as_str().unwrap_or("#888888"));
                let row = adw::ActionRow::builder().title(name).build();
                row.add_prefix(&marker(hex));
                if c["custom"] == true {
                    added += 1;
                    let b = gtk::Button::builder().icon_name("list-remove-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Remove this color and its flags").build();
                    let (state, ui, run) = (state.clone(), ui.clone(), run.clone());
                    b.connect_clicked(move |_| {
                        edit(&state, &ui, json!({"op": "removeColor", "color": id}));
                        run();
                    });
                    row.add_suffix(&b);
                }
                list.append(&row);
            }
            body.append(&list);
            let pick = Rc::new(RefCell::new("#FFD600".to_string()));
            let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
            hb.append(&gtk::Label::builder().label("New color").hexpand(true).xalign(0.0).build());
            {
                let pick = pick.clone();
                hb.append(&crate::settings::color_button("#FFD600", move |h| *pick.borrow_mut() = h));
            }
            let add = gtk::Button::builder().label("Add").tooltip_text("Add this color to the flag colors").build();
            let err = gtk::Label::builder().xalign(0.0).visible(false).wrap(true).css_classes(["error", "caption"]).build();
            {
                let (state, ui, run, err) = (state.clone(), ui.clone(), run.clone(), err.clone());
                add.connect_clicked(move |_| match edit(&state, &ui, json!({"op": "addColor", "color": pick.borrow().clone()})) {
                    Some(e) => {
                        err.set_label(&e);
                        err.set_visible(true);
                    }
                    None => run(),
                });
            }
            hb.append(&add);
            body.append(&hb);
            body.append(&err);
            let reset = gtk::Button::builder().label("Reset to defaults").sensitive(added > 0).halign(gtk::Align::Start).tooltip_text("Back to the seven built-in colors; flags in an added color are removed").build();
            {
                let (state, ui, run) = (state.clone(), ui.clone(), run.clone());
                reset.connect_clicked(move |_| {
                    let v = view(&state);
                    for c in v["colors"].as_array().into_iter().flatten().filter(|c| c["custom"] == true) {
                        edit(&state, &ui, json!({"op": "removeColor", "color": c["id"]}));
                    }
                    run();
                });
            }
            body.append(&reset);
        }));
    }
    run();
    // The closure holds itself through `fill`: let go when the dialog closes.
    dialog.connect_closed(move |_| *fill.borrow_mut() = None);
    dialog.present(Some(&ui.window));
}
