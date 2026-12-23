//! The core's menus (chartizer-core menus.rs) as GTK's, on a right click or a long press (`on`), at a point (`popup`) or on
//! a button (`hang`), and the questions that come with a step. Each item is an action of its own, so it can be greyed
//! out, ticked or one of several; `run` gets the item picked, once its question is answered.

use crate::widgets::text;
use crate::w;
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

type Run = Rc<dyn Fn(&Value)>;

struct Build {
    on: glib::WeakRef<gtk::Widget>,
    actions: gio::SimpleActionGroup,
    run: Run,
    made: Cell<usize>,
}

impl Build {
    /// A separator starts a section, a titled group is one.
    fn menu(&self, items: &Value) -> gio::Menu {
        let menu = gio::Menu::new();
        let mut section = gio::Menu::new();
        let next = |section: &mut gio::Menu| {
            if section.n_items() > 0 {
                menu.append_section(None, section);
            }
            *section = gio::Menu::new();
        };
        for it in items.as_array().into_iter().flatten() {
            if it["separator"] == true {
                next(&mut section);
            } else if let Some(title) = it["section"].as_str() {
                next(&mut section);
                menu.append_section(Some(title), &self.menu(&it["items"]));
            } else if it["items"].is_array() && it["enabled"] != false {
                section.append_submenu(Some(&label(it)), &self.menu(&it["items"]));
            } else {
                section.append_item(&self.item(it));
            }
        }
        next(&mut section);
        menu
    }

    fn item(&self, it: &Value) -> gio::MenuItem {
        let name = format!("i{}", self.made.replace(self.made.get() + 1));
        let choice = it["choice"] == true;
        let action = match it["checked"].as_bool() {
            Some(on) if choice => gio::SimpleAction::new_stateful(&name, Some(glib::VariantTy::BOOLEAN), &on.to_variant()),
            Some(on) => gio::SimpleAction::new_stateful(&name, None, &on.to_variant()),
            None => gio::SimpleAction::new(&name, None),
        };
        action.set_enabled(it["enabled"] != false);
        let (on, run, item) = (self.on.clone(), self.run.clone(), it.clone());
        action.connect_activate(move |_, _| {
            if item["confirm"].is_object() {
                let (run, item) = (run.clone(), item.clone());
                ask_confirm(on.upgrade().as_ref(), &item["confirm"].clone(), move || run(&item));
            } else {
                run(&item);
            }
        });
        self.actions.add_action(&action);
        let out = gio::MenuItem::new(Some(&label(it)), None);
        out.set_action_and_target_value(Some(&format!("menu.{name}")), choice.then(|| true.to_variant()).as_ref());
        if let Some(keys) = crate::shortcuts::shown(text(it, "id")).filter(|_| it["keys"].is_string()) {
            out.set_attribute_value("accel", Some(&keys.to_variant()));
        }
        out
    }
}

/// An item's label. (GTK reads one underscore as the mark of a mnemonic.)
fn label(it: &Value) -> String {
    text(it, "label").replace('_', "__")
}

fn build(on: &impl IsA<gtk::Widget>, items: &Value, run: Run) -> (gio::Menu, gio::SimpleActionGroup) {
    let b = Build { on: on.clone().upcast().downgrade(), actions: gio::SimpleActionGroup::new(), run, made: Cell::new(0) };
    (b.menu(items), b.actions)
}

/// A menu at (x, y) of `on`, let go when it closes.
pub fn popup(on: &impl IsA<gtk::Widget>, items: &Value, (x, y): (f64, f64), run: impl Fn(&Value) + 'static) -> gtk::PopoverMenu {
    let (menu, actions) = build(on, items, Rc::new(run));
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.insert_action_group("menu", Some(&actions));
    pop.set_parent(on);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_has_arrow(false);
    pop.set_halign(gtk::Align::Start);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
    pop
}

/// The menu of a button, asked for each time it opens.
pub fn hang(button: &gtk::MenuButton, items: impl Fn() -> Value + 'static, run: impl Fn(&Value) + 'static) {
    let run: Run = Rc::new(run);
    button.set_create_popup_func(move |b| {
        let (menu, actions) = build(b, &items(), run.clone());
        b.insert_action_group("menu", Some(&actions));
        b.set_menu_model(Some(&menu));
    });
}

/// The menu of a button that is loaded each time it opens (`ask`: the call whose "items" they are), with the word `wait` until
/// it is there.
pub fn hang_loaded(button: &gtk::MenuButton, wait: &'static str, ask: impl Fn() -> Value + 'static, run: impl Fn(&Value) + 'static) {
    let run: Run = Rc::new(run);
    let pop = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
    button.set_popover(Some(&pop));
    let fill = move |pop: &gtk::PopoverMenu, items: &Value| {
        let (menu, actions) = build(pop, items, run.clone());
        pop.insert_action_group("menu", Some(&actions));
        pop.set_menu_model(Some(&menu));
    };
    pop.connect_show(move |pop| {
        fill(pop, &json!([{"label": w(wait), "enabled": false}]));
        let (pop, fill, ask) = (pop.clone(), fill.clone(), ask());
        glib::spawn_future_local(async move {
            let got = crate::ci::blocking(move || chartizer_ffi::call(&ask)).await.unwrap_or_default();
            fill(&pop, &got["items"]);
        });
    });
}

/// The menu of a widget: a right click on it, or a long press.
pub fn on(widget: &impl IsA<gtk::Widget>, items: impl Fn() -> Value + 'static, run: impl Fn(&Value) + 'static) {
    let run: Run = Rc::new(run);
    pressed(widget, move |w, at| {
        let run = run.clone();
        popup(w, &items(), at, move |it| run(it));
    });
}

/// Runs `open` with the widget and the point of a right click on it, or of a long press.
pub fn pressed(on: &impl IsA<gtk::Widget>, open: impl Fn(&gtk::Widget, (f64, f64)) + 'static) {
    let open = Rc::new(open);
    let right = gtk::GestureClick::builder().button(3).build();
    let o = open.clone();
    right.connect_pressed(move |g, _, x, y| if let Some(w) = g.widget() { o(&w, (x, y)) });
    on.add_controller(right);
    let long = gtk::GestureLongPress::new();
    long.connect_pressed(move |g, x, y| if let Some(w) = g.widget() { open(&w, (x, y)) });
    on.add_controller(long);
}

// MARK: - Questions

/// Asks for a name ({"title","message"?,"name","placeholder"?}).
pub fn ask_name(on: &impl IsA<gtk::Widget>, ask: &Value, done: impl Fn(String) + 'static) {
    let entry = gtk::Entry::builder().text(text(ask, "name")).placeholder_text(text(ask, "placeholder")).activates_default(true).build();
    let d = adw::AlertDialog::builder().heading(text(ask, "title")).body(text(ask, "message")).extra_child(&entry).build();
    d.add_responses(&[("cancel", w("cancel")), ("save", w("save"))]);
    d.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("save"));
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| if r == "save" { done(entry.text().into()) });
    d.present(Some(on));
}

/// Asks a "confirm" question ({"title","message","button"}); `then` runs on the destructive answer.
pub fn ask_confirm(on: Option<&impl IsA<gtk::Widget>>, confirm: &Value, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::builder().heading(text(confirm, "title")).body(text(confirm, "message")).build();
    d.add_responses(&[("cancel", w("cancel")), ("ok", confirm["button"].as_str().unwrap_or(w("ok")))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| if r == "ok" { then() });
    d.present(on);
}

/// The question a desk's answer asks before a step ("ask" for a name, "confirm"), then that step (`act`: its op and
/// arguments).
pub fn ask_step(on: &impl IsA<gtk::Widget>, r: &Value, act: impl Fn(&str, Value) + 'static) {
    if r["ask"].is_object() {
        let op = text(&r["ask"], "op").to_string();
        ask_name(on, &r["ask"], move |n| act(&op, json!({"name": n})));
    } else if r["confirm"].is_object() {
        let op = text(&r["confirm"], "op").to_string();
        ask_confirm(Some(on), &r["confirm"], move || act(&op, json!({})));
    }
}
