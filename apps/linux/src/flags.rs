//! Symbol flags: a colored marker at the left edge of a symbol's row in every watchlist, set from the row's menu or
//! with Alt+Return (chartizer_core::flags). Kept in prefs.json ("watchlist.flags", "watchlist.flagColors": the Mac's
//! keys), which AI control's flag tools write too.

use crate::{Shared, Ui};
use adw::prelude::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// The color used last, which Alt+Return flags with.
    static LAST: RefCell<String> = RefCell::new("red".into());
}

/// `{"colors", "flags": {SYM: {color, hex, name}}, "count"}`.
pub fn view() -> Value {
    chartizer_core::flags::view(&crate::prefs::text())
}

/// One edit (flags.rs `edit`), saved; the list redraws. The core's message when it is refused. Keeps the color set as
/// the one Alt+Return flags with.
pub fn edit(state: &Shared, ui: &Rc<Ui>, op: Value) -> Option<String> {
    match chartizer_core::flags::edit(&crate::prefs::text(), &op) {
        Ok(t) => {
            if let (Some("set"), Some(c)) = (op["op"].as_str(), op["color"].as_str()) {
                LAST.with(|l| *l.borrow_mut() = c.to_string());
            }
            crate::prefs::take_text(Some(&t));
            crate::fill_list(state, ui);
            None
        }
        Err(e) => Some(e),
    }
}

/// Alt+Return: flags with the color used last, or removes the flag.
pub fn toggle(state: &Shared, ui: &Rc<Ui>, symbol: &str) {
    let last = LAST.with(|l| l.borrow().clone());
    edit(state, ui, json!({"op": "toggle", "symbol": symbol, "color": last}));
}

/// The marker a flagged row starts with: a 3 px bar in the flag's color.
pub fn marker(hex: &str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(3).content_height(16).valign(gtk::Align::Center).tooltip_text(crate::w("flagged")).build();
    let c = crate::settings::rgba(hex);
    a.set_draw_func(move |_, cr, w, h| {
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 1.0);
        cr.rectangle(0.0, 0.0, w as f64, h as f64);
        let _ = cr.fill();
    });
    a
}

/// The flag colors: the seven built in, the ones added (with Remove), a new one, and Reset to defaults.
pub fn colors_dialog(state: &Shared, ui: &Rc<Ui>) {
    let dialog = adw::Dialog::builder().title(crate::w("flagColors")).content_width(320).build();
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
            let v = view();
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            for c in v["colors"].as_array().into_iter().flatten() {
                let (id, name, hex) = (c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or(""), c["hex"].as_str().unwrap_or("#888888"));
                let row = adw::ActionRow::builder().title(name).build();
                row.add_prefix(&marker(hex));
                if c["custom"] == true {
                    let b = gtk::Button::builder().icon_name("list-remove-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(crate::w("flagRemoveHelp")).build();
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
            let first = v["newColor"].as_str().unwrap_or("").to_string();
            let pick = Rc::new(RefCell::new(first.clone()));
            let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
            hb.append(&gtk::Label::builder().label(crate::w("newColor")).hexpand(true).xalign(0.0).build());
            {
                let pick = pick.clone();
                hb.append(&crate::settings::color_button(&first, move |h| *pick.borrow_mut() = h));
            }
            let add = gtk::Button::builder().label(crate::w("add")).tooltip_text(crate::w("addColorHelp")).build();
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
            let reset = gtk::Button::builder().label(crate::w("resetToDefaults")).sensitive(v["canReset"] == true).halign(gtk::Align::Start).tooltip_text(crate::w("flagResetHelp")).build();
            {
                let (state, ui, run) = (state.clone(), ui.clone(), run.clone());
                reset.connect_clicked(move |_| {
                    edit(&state, &ui, json!({"op": "resetColors"}));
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
