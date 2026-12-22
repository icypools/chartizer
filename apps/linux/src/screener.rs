//! The stock screener window: the saved and built-in screens on the left; a screen's universe, filters and sort, and the
//! matches of its last run on the right. A click on a match charts it and closes the window; the matches can go to a
//! watchlist. Its state and every rule are the core's (screener_desk.rs): the window sends what was done and draws the
//! answer. Saved screens live in prefs.json ("screener.screens"), which AI control's screen tools write too.
//! Debug hooks: CHARTIZER_POPUP=screener opens it; CHARTIZER_SCREENER=<screen name> opens it on that screen.

use crate::{env, load, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib, pango};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const SYMBOL_W: i32 = 250;
const CELL_W: i32 = 84;

/// The screener's words from the core (screener.rs `WORDS`).
fn w(k: &str) -> &str {
    chartizer_core::screener::word(k)
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn list<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v[k].as_array().into_iter().flatten()
}

struct Desk {
    state: Shared,
    ui: Rc<Ui>,
    id: String,
    title: adw::WindowTitle,
    side: gtk::ListBox,
    form: gtk::Box,
    status: gtk::Box,
    results: gtk::Box,
    actions: glib::WeakRef<gio::SimpleActionGroup>,
    last: RefCell<Value>,
    syncing: Cell<bool>,
}

impl Desk {
    /// A step (screener_desk.rs `act`) and its answer drawn; a run follows in the background.
    fn act(self: &Rc<Self>, op: &str, args: Value) {
        if self.syncing.get() {
            return;
        }
        let typing = matches!(op, "min" | "max" | "choice");
        let mut req = json!({"fn": "screenerDo", "desk": self.id, "op": op, "have": self.last.borrow()["tableKey"]});
        if !typing {
            req["prefs"] = json!(crate::prefs::text());
            req["lists"] = self.state.borrow().lists.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name, "symbols": w.symbols})).collect();
        }
        if let (Some(r), Some(a)) = (req.as_object_mut(), args.as_object()) {
            r.extend(a.clone());
        }
        let r = chartizer_ffi::call(&req);
        crate::prefs::write_keys(&r["prefs"]);
        if r["listEdit"].is_object() {
            crate::lists::edit(&self.state, &self.ui, r["listEdit"].clone());
        }
        self.syncing.set(true);
        self.show(&r, typing);
        self.syncing.set(false);
        if r["load"] == true {
            let d = self.clone();
            glib::spawn_future_local(async move {
                let req = json!({"fn": "screenerRun", "desk": d.id});
                let _ = crate::ci::blocking(move || chartizer_ffi::call(&req)).await;
                d.act("", json!({}));
            });
        }
    }

    /// Each part is drawn again only when it changed; never the form for a bound or a choice being set in it.
    fn show(self: &Rc<Self>, r: &Value, typing: bool) {
        let old = self.last.replace(r.clone());
        self.title.set_title(text(r, "title"));
        self.title.set_subtitle(text(r, "badge"));
        if old["sections"] != r["sections"] {
            fill_side(self, r);
        }
        if !typing && old["editor"] != r["editor"] {
            fill_form(self, &r["editor"]);
        }
        for (name, on) in [("save", "canSave"), ("revert", "canRevert")] {
            if let Some(a) = self.actions.upgrade().and_then(|g| g.lookup_action(name)).and_downcast::<gio::SimpleAction>() {
                a.set_enabled(r[on] == true);
            }
        }
        fill_status(self, r);
        if r["tableKey"].is_null() || r["table"].is_object() {
            fill_results(self, r);
        }
    }
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    open_on(state, ui, env("CHARTIZER_SCREENER"));
}

/// Opens the window on a screen by name (an agent's open_panel query), else on the first one, and runs it.
pub fn open_on(state: &Shared, ui: &Rc<Ui>, screen: Option<String>) {
    let win = crate::panel_dialog(ui, w("screener"), 1080, 740);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(w("screener"), "");
    header.set_title_widget(Some(&title));
    let new_btn = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(w("newScreen")).build();
    header.pack_start(&new_btn);
    let run_btn = gtk::Button::builder().label(w("runShort")).css_classes(["suggested-action"]).tooltip_text(w("run")).build();
    header.pack_end(&run_btn);
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(crate::w("screenerActions")).build();
    let menu = gio::Menu::new();
    menu.append(Some(w("save")), Some("sc.save"));
    menu.append(Some(w("saveAs")), Some("sc.save-as"));
    menu.append(Some(w("revert")), Some("sc.revert"));
    menu.append(Some(w("rename")), Some("sc.rename"));
    menu.append(Some(w("delete")), Some("sc.delete"));
    let reset = gio::Menu::new();
    reset.append(Some(w("reset")), Some("sc.reset"));
    menu.append_section(None, &reset);
    more.set_menu_model(Some(&menu));
    header.pack_end(&more);
    tb.add_top_bar(&header);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).build();
    let side = gtk::ScrolledWindow::builder().child(&list).width_request(240).hscrollbar_policy(gtk::PolicyType::Never).build();
    let form = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(10).margin_start(14).margin_end(14).build();
    let status = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).margin_start(14).margin_end(14).margin_bottom(6).build();
    let results = gtk::Box::builder().orientation(gtk::Orientation::Vertical).vexpand(true).build();
    let right = gtk::Box::new(gtk::Orientation::Vertical, 8);
    right.append(&form);
    right.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    right.append(&status);
    right.append(&results);
    let paned = gtk::Paned::builder().start_child(&side).end_child(&right).position(240).shrink_start_child(false).build();
    tb.set_content(Some(&paned));
    win.set_child(Some(&tb));

    let actions = gio::SimpleActionGroup::new();
    let desk = Rc::new(Desk {
        state: state.clone(),
        ui: ui.clone(),
        id: crate::windows::key(state).to_string(),
        title,
        side: list.clone(),
        form,
        status,
        results,
        actions: actions.downgrade(),
        last: RefCell::new(Value::Null),
        syncing: Cell::new(false),
    });
    {
        let d = desk.clone();
        list.connect_row_activated(move |_, row| d.act("pick", json!({"id": row.widget_name().as_str()})));
    }
    for (b, op) in [(&run_btn, "run"), (&new_btn, "new")] {
        let d = desk.clone();
        b.connect_clicked(move |_| d.act(op, json!({})));
    }
    let add = |name: &str, f: fn(&Rc<Desk>)| {
        let a = gio::SimpleAction::new(name, None);
        let d = desk.clone();
        a.connect_activate(move |_, _| f(&d));
        actions.add_action(&a);
    };
    fn save_as(d: &Rc<Desk>) {
        let initial = text(&d.last.borrow(), "copyName").to_string();
        let d2 = d.clone();
        crate::lists::ask_name(&d.ui, w("saveTitle"), &initial, move |name| d2.act("saveAs", json!({"name": name})));
    }
    add("save", |d| {
        let saved = d.last.borrow()["saved"] == true;
        if saved { d.act("save", json!({})) } else { save_as(d) }
    });
    add("save-as", save_as);
    add("revert", |d| d.act("revert", json!({})));
    // The core says why a built-in screen isn't renamed or deleted.
    fn rename(d: &Rc<Desk>) {
        let (saved, name) = (d.last.borrow()["saved"] == true, text(&d.last.borrow(), "name").to_string());
        if !saved {
            return d.act("rename", json!({}));
        }
        let d2 = d.clone();
        crate::lists::ask_name(&d.ui, w("renameTitle"), &name, move |name| d2.act("rename", json!({"name": name})));
    }
    add("rename", rename);
    fn delete(d: &Rc<Desk>) {
        let (saved, title) = (d.last.borrow()["saved"] == true, d.last.borrow()["deleteTitle"].clone());
        if !saved {
            return d.act("delete", json!({}));
        }
        let d2 = d.clone();
        crate::lists::ask_confirm(&d.ui, &json!({"title": title, "button": w("deleteButton")}), move || d2.act("delete", json!({})));
    }
    add("delete", delete);
    add("reset", |d| {
        let d2 = d.clone();
        crate::lists::ask_confirm(&d.ui, &json!({"title": w("resetTitle"), "message": w("resetBody"), "button": w("resetButton")}), move || d2.act("reset", json!({})));
    });
    // A screen's own menu ("<action>|<id>"): it is picked first.
    {
        let a = gio::SimpleAction::new("screen", Some(glib::VariantTy::STRING));
        let d = desk.clone();
        a.connect_activate(move |_, v| {
            let t = v.and_then(|v| v.get::<String>()).unwrap_or_default();
            let Some((act, id)) = t.split_once('|') else { return };
            d.act("pick", json!({"id": id, "run": act == "run"}));
            match act {
                "duplicate" => save_as(&d),
                "rename" => rename(&d),
                "delete" => delete(&d),
                _ => {}
            }
        });
        actions.add_action(&a);
    }
    win.insert_action_group("sc", Some(&actions));
    // The matches' menus are the watchlist's.
    win.insert_action_group("win", Some(&ui.actions));
    {
        let id = desk.id.clone();
        win.connect_closed(move |_| {
            chartizer_ffi::call(&json!({"fn": "screenerDo", "desk": id, "op": "close"}));
        });
    }
    win.present(Some(&ui.window));
    desk.act("open", json!({"name": screen, "demo": env("CHARTIZER_DEMO").is_some()}));
}

fn fill_side(desk: &Rc<Desk>, r: &Value) {
    let side = &desk.side;
    side.remove_all();
    for g in list(r, "sections") {
        let l = gtk::Label::builder().label(text(g, "title")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_top(8).margin_start(6).build();
        side.append(&gtk::ListBoxRow::builder().child(&l).activatable(false).selectable(false).build());
        for s in list(g, "screens") {
            let b = gtk::Box::new(gtk::Orientation::Vertical, 1);
            b.append(&gtk::Label::builder().label(text(s, "name")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
            b.append(&gtk::Label::builder().label(text(s, "summary")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build());
            let row = gtk::ListBoxRow::builder().child(&b).tooltip_text(text(s, "summary")).build();
            row.set_widget_name(text(s, "id"));
            let menu = crate::lists::core_menu(&s["menu"], &|it| Some(("sc.screen".into(), format!("{}|{}", it["id"].as_str()?, text(s, "id")))));
            crate::lists::menu_on(&row, move |row, x, y| crate::lists::popup_menu(row, &menu, x, y));
            side.append(&row);
            if s["selected"] == true {
                side.select_row(Some(&row));
            }
        }
    }
}

/// `[{id, label}]` as a drop-down that sends its pick as `set`.
fn choice(d: &Rc<Desk>, e: &Value, all: &str, key: &'static str) -> gtk::DropDown {
    let items: Vec<(String, String)> = list(e, all).map(|u| (text(u, "id").to_string(), text(u, "label").to_string())).collect();
    let dd = gtk::DropDown::from_strings(&items.iter().map(|u| u.1.as_str()).collect::<Vec<_>>());
    dd.set_selected(items.iter().position(|u| e[key] == u.0.as_str()).unwrap_or(0) as u32);
    let d = d.clone();
    dd.connect_selected_notify(move |dd| {
        if let Some(u) = items.get(dd.selected() as usize) {
            d.act("set", json!({key: u.0}));
        }
    });
    dd
}

fn fill_form(desk: &Rc<Desk>, e: &Value) {
    let form = &desk.form;
    while let Some(c) = form.first_child() {
        form.remove(&c);
    }
    if e.is_null() {
        return;
    }
    // Universe and sort: two groups side by side, one under the other in a narrow window.
    let top = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(2).column_spacing(8).row_spacing(6).build();
    let what = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let order = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).halign(gtk::Align::End).build();
    let uni = choice(desk, e, "universes", "universe");
    uni.set_tooltip_text(Some(w("universeHelp")));
    what.append(&uni);
    // The bars the technical filters are worked out on.
    let tf = choice(desk, e, "timeframes", "timeframe");
    tf.set_tooltip_text(Some(w("technicalsHelp")));
    what.append(&tf);
    order.append(&gtk::Label::builder().label(w("sortBy")).css_classes(["dim-label"]).build());
    order.append(&choice(desk, e, "sorts", "sort"));
    let dir = gtk::DropDown::from_strings(&[w("highest"), w("lowest")]);
    dir.set_selected(if e["desc"] == false { 1 } else { 0 });
    {
        let d = desk.clone();
        dir.connect_selected_notify(move |s| d.act("set", json!({"desc": s.selected() == 0})));
    }
    order.append(&dir);
    for group in [&what, &order] {
        top.append(&gtk::FlowBoxChild::builder().child(group).focusable(false).build());
    }
    form.append(&top);

    // The filters: a grid, so the boxes line up under each other and the names give way first when the window is narrow.
    let rows = gtk::Grid::builder().row_spacing(4).column_spacing(8).build();
    let mut n = 0;
    for (i, f) in list(e, "filters").enumerate() {
        n += 1;
        let at = i as i32;
        rows.attach(&gtk::Label::builder().label(text(f, "label")).xalign(0.0).width_request(90).ellipsize(pango::EllipsizeMode::End).tooltip_text(text(f, "label")).build(), 0, at, 1, 1);
        if f["choice"] == true {
            let mb = gtk::MenuButton::builder().label(text(f, "text")).tooltip_text(w("choose")).build();
            let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
            for c in list(f, "choices") {
                let cb = gtk::CheckButton::builder().label(text(c, "label")).active(c["on"] == true).build();
                let (d, mb, c) = (desk.clone(), mb.downgrade(), c["label"].clone());
                cb.connect_toggled(move |b| {
                    d.act("choice", json!({"i": i, "v": c, "on": b.is_active()}));
                    let f = d.last.borrow()["editor"]["filters"][i].clone();
                    if let Some(mb) = mb.upgrade() {
                        mb.set_label(text(&f, "text"));
                    }
                    // The last one stays on.
                    b.set_active(list(&f, "choices").any(|x| x["label"] == c && x["on"] == true));
                });
                pb.append(&cb);
            }
            mb.set_popover(Some(&gtk::Popover::builder().child(&pb).build()));
            mb.set_halign(gtk::Align::Start);
            rows.attach(&mb, 1, at, 2, 1);
        } else {
            let bounds = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            for (key, help) in [("min", "minHelp"), ("max", "maxHelp")] {
                let entry = gtk::Entry::builder().text(text(f, key)).placeholder_text(w(key)).width_chars(7).max_width_chars(9).tooltip_text(w(help)).build();
                let d = desk.clone();
                entry.connect_changed(move |t| d.act(key, json!({"i": i, "v": t.text().as_str()})));
                let d = desk.clone();
                entry.connect_activate(move |_| d.act("run", json!({})));
                bounds.append(&entry);
                if key == "min" {
                    bounds.append(&gtk::Label::builder().label(w("to")).css_classes(["dim-label"]).build());
                }
            }
            rows.attach(&bounds, 1, at, 1, 1);
            let hint = text(f, "hint");
            rows.attach(&gtk::Label::builder().label(hint).xalign(0.0).ellipsize(pango::EllipsizeMode::End).tooltip_text(hint).css_classes(["caption", "dim-label"]).build(), 2, at, 1, 1);
        }
        let rm = gtk::Button::builder().icon_name("list-remove-symbolic").css_classes(["flat"]).tooltip_text(w("removeFilter")).hexpand(true).halign(gtk::Align::End).build();
        let d = desk.clone();
        rm.connect_clicked(move |_| d.act("removeFilter", json!({"i": i})));
        rows.attach(&rm, 3, at, 1, 1);
    }
    if n == 0 {
        form.append(&gtk::Label::builder().label(w("noFilters")).xalign(0.0).css_classes(["dim-label"]).build());
    }
    form.append(&gtk::ScrolledWindow::builder().child(&rows).hscrollbar_policy(gtk::PolicyType::Never).min_content_height((n * 38).clamp(0, 230)).propagate_natural_height(true).max_content_height(230).build());

    // Add a filter: the fields not used yet, by group.
    let add = gtk::MenuButton::builder().label(w("addFilter")).halign(gtk::Align::Start).tooltip_text(w("addFilterHelp")).build();
    let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&gtk::ScrolledWindow::builder().child(&pb).hscrollbar_policy(gtk::PolicyType::Never).min_content_height(380).min_content_width(360).build()).build();
    for g in list(e, "addFilter") {
        pb.append(&gtk::Label::builder().label(text(g, "title")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_top(6).margin_start(8).build());
        for f in list(g, "fields") {
            menu_row(&pb, &pop, desk, text(f, "label"), "addFilter", json!({"id": f["id"]}));
        }
    }
    add.set_popover(Some(&pop));
    form.append(&add);
}

/// A row of a popover: a step of the desk's.
fn menu_row(pb: &gtk::Box, pop: &gtk::Popover, desk: &Rc<Desk>, label: &str, op: &'static str, args: Value) {
    let b = gtk::Button::builder().css_classes(["flat"]).child(&gtk::Label::builder().label(label).xalign(0.0).build()).build();
    let (d, pop) = (desk.clone(), pop.downgrade());
    b.connect_clicked(move |_| {
        if let Some(p) = pop.upgrade() {
            p.popdown();
        }
        d.act(op, args.clone());
    });
    pb.append(&b);
}

/// The line above the matches: how many, why a run failed or what was added, and Add to Watchlist.
fn fill_status(desk: &Rc<Desk>, r: &Value) {
    let status = &desk.status;
    while let Some(c) = status.first_child() {
        status.remove(&c);
    }
    status.append(&gtk::Label::builder().label(text(r, "status")).css_classes(["heading"]).build());
    if r["running"] == true {
        status.append(&gtk::Spinner::builder().spinning(true).build());
    }
    if !text(r, "problem").is_empty() {
        status.append(&gtk::Label::builder().label(text(r, "problem")).xalign(0.0).wrap(true).css_classes(["error"]).build());
    } else if !text(r, "note").is_empty() {
        status.append(&gtk::Label::builder().label(text(r, "note")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).css_classes(["dim-label"]).build());
    }
    let to_list = gtk::MenuButton::builder().label(w("addToWatchlist")).hexpand(true).halign(gtk::Align::End).sensitive(r["canAdd"] == true).tooltip_text(w("addToHelp")).build();
    let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&pb).build();
    for l in list(r, "addTo") {
        menu_row(&pb, &pop, desk, text(l, "label"), "addMatches", json!({"list": l["id"]}));
    }
    to_list.set_popover(Some(&pop));
    status.append(&to_list);
}

fn fill_results(desk: &Rc<Desk>, r: &Value) {
    let root = &desk.results;
    while let Some(c) = root.first_child() {
        root.remove(&c);
    }
    let res = &r["table"];
    if res.is_null() {
        return;
    }

    // The column headers: a click sorts by that column and runs the screen again.
    let cell = |text: &str, w: i32, x: f32| gtk::Label::builder().label(text).xalign(x).width_request(w).ellipsize(pango::EllipsizeMode::End).build();
    let head = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(14).margin_end(14).build();
    let sym_head = cell(w("symbol"), SYMBOL_W, 0.0);
    sym_head.add_css_class("caption-heading");
    sym_head.add_css_class("dim-label");
    head.append(&sym_head);
    for c in list(res, "columns") {
        let arrow = match text(c, "arrow") {
            "up" => " ▲",
            "down" => " ▼",
            _ => "",
        };
        let l = cell(&format!("{}{arrow}", text(c, "label")), CELL_W - 8, 1.0);
        l.add_css_class("caption-heading");
        let b = gtk::Button::builder().child(&l).css_classes(["flat"]).width_request(CELL_W).tooltip_text(text(c, "help")).build();
        let (d, id) = (desk.clone(), c["id"].clone());
        b.connect_clicked(move |_| d.act("sortBy", json!({"id": id})));
        head.append(&b);
    }
    // The headers and rows scroll sideways together when the columns need more than the window has.
    let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
    table.append(&head);

    let dark = adw::StyleManager::default().is_dark();
    let (up, down) = (crate::lists::move_color(1, dark), crate::lists::move_color(-1, dark));
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    for row_v in list(res, "rows") {
        let sym = row_v["symbol"].as_str().unwrap_or("").to_string();
        let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(14).margin_end(14).margin_top(3).margin_bottom(3).build();
        let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).width_request(SYMBOL_W).build();
        who.append(&crate::logos::widget(&sym, 18));
        who.append(&gtk::Label::builder().label(&sym).xalign(0.0).css_classes(["heading"]).build());
        who.append(&gtk::Label::builder().label(text(row_v, "name")).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build());
        row.append(&who);
        for (i, c) in list(row_v, "cells").enumerate() {
            let l = cell("", CELL_W, 1.0);
            l.add_css_class("numeric");
            let text = crate::esc(c.as_str().unwrap_or(""));
            match row_v["tones"][i].as_i64().unwrap_or(0) {
                t if t > 0 => l.set_markup(&format!("<span foreground=\"{up}\">{text}</span>")),
                t if t < 0 => l.set_markup(&format!("<span foreground=\"{down}\">{text}</span>")),
                _ => l.set_markup(&text),
            }
            row.append(&l);
        }
        let plus = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).hexpand(true).halign(gtk::Align::End).tooltip_text(text(row_v, "addHelp")).build();
        {
            let (state, ui, sym) = (desk.state.clone(), desk.ui.clone(), sym.clone());
            plus.connect_clicked(move |_| crate::lists::edit(&state, &ui, json!({"op": "add", "symbol": sym})));
        }
        row.append(&plus);
        let lr = gtk::ListBoxRow::builder().child(&row).tooltip_text(text(row_v, "chartHelp")).build();
        lr.set_widget_name(&sym);
        {
            let (state, ui) = (desk.state.clone(), desk.ui.clone());
            crate::lists::menu_on(&lr, move |row, x, y| {
                let items = chartizer_core::list_ui::menu(&state.borrow().lists, &json!({"menu": "match", "symbol": sym}))["items"].take();
                crate::lists::popup_menu(row, &crate::lists::list_menu(&ui, "list-pick", &items, &json!({"symbol": sym})), x, y);
            });
        }
        rows.append(&lr);
    }
    {
        let (state, ui) = (desk.state.clone(), desk.ui.clone());
        rows.connect_row_activated(move |_, row| {
            state.borrow_mut().s.symbol = row.widget_name().to_string();
            load(&state, &ui);
            if let Some(d) = row.ancestor(adw::Dialog::static_type()).and_downcast::<adw::Dialog>() {
                d.close();
            }
        });
    }
    if r["canAdd"] != true {
        root.append(&adw::StatusPage::builder().icon_name("edit-find-symbolic").title(w("empty")).description(w("emptyBody")).vexpand(true).build());
    } else {
        table.append(&gtk::ScrolledWindow::builder().child(&rows).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
        root.append(&gtk::ScrolledWindow::builder().child(&table).vscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    }
    if !text(r, "notes").is_empty() {
        root.append(&gtk::Label::builder().label(text(r, "notes")).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).margin_start(14).margin_end(14).margin_top(6).margin_bottom(8).build());
    }
}
