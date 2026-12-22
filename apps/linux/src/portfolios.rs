//! Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings, rules,
//! the weights check and what it's worth now. Its state and every rule are the core's (portfolio_desk.rs): the window
//! sends what was done and draws the answer. portfolios.json is in the shape every platform shares.

use crate::{config_dir, load, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib, pango};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn path() -> std::path::PathBuf {
    config_dir().join("portfolios.json")
}

pub fn read() -> String {
    crate::user_read(path()).unwrap_or_default()
}

/// At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes.
pub fn init() {
    chartizer_ffi::call(&json!({"fn": "portfoliosChanged", "new": read()}));
}

/// The portfolios' new text, saved; the watchlists, the layouts and the chart follow (portfolios.rs `follow`).
pub fn save(state: &Shared, ui: &Rc<Ui>, text: &str) {
    let layouts = state.borrow().grid.layouts.text();
    let r = chartizer_ffi::call(&json!({"fn": "portfoliosChanged", "old": read(), "new": text, "layouts": layouts}));
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(path(), text);
    if let Some(l) = r["layouts"].as_str() {
        crate::user_write(config_dir().join("layouts.json"), l);
        state.borrow_mut().grid.layouts = chartizer_core::layouts::LayoutFile::parse(l);
        crate::windows::layouts_changed(state);
    }
    crate::undo::changed();
    crate::lists::edit(state, ui, r["listEdit"].clone());
    if r["chart"].is_object() {
        chart(state, ui, r["chart"].clone());
    }
}

/// What the portfolios do to the chart (the session's "portfolio").
fn chart(state: &Shared, ui: &Rc<Ui>, mut v: Value) {
    v["cmd"] = json!("portfolio");
    let r = state.borrow_mut().s.command(&v);
    let to = r["load"].as_str();
    if let Some(sym) = to {
        state.borrow_mut().s.symbol = sym.to_string();
    }
    crate::settings::save(state);
    crate::compare::refresh(state, ui);
    if to.is_some() {
        load(state, ui);
    } else {
        crate::load::active(state, ui, "compares");
        crate::load::active(state, ui, "extras");
        ui.area.queue_draw();
    }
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
    win: adw::Dialog,
    title: adw::WindowTitle,
    running: gtk::Spinner,
    from: gtk::MenuButton,
    side: gtk::ListBox,
    body: gtk::Box,
    buttons: Buttons,
    last: RefCell<Value>,
    /// What changes while the form is typed in.
    live: RefCell<Option<Live>>,
    syncing: Cell<bool>,
}

struct Buttons {
    duplicate: gtk::Button,
    delete: gtk::Button,
    revert: gtk::Button,
    save: gtk::Button,
    chart: gtk::Button,
}

/// The parts of the form drawn again after every step.
struct Live {
    about: adw::PreferencesGroup,
    holdings: adw::PreferencesGroup,
    currencies: Vec<gtk::MenuButton>,
    names: Vec<adw::ActionRow>,
    problems: gtk::Label,
    now: gtk::Box,
    add_to: adw::ActionRow,
}

impl Desk {
    /// A step (portfolio_desk.rs `act`) and its answer drawn; what it needs from the network follows in the background.
    fn act(self: &Rc<Self>, op: &str, args: Value) {
        if self.syncing.get() {
            return;
        }
        let typing = matches!(op, "set" | "holding");
        let mut req = json!({"fn": "portfolioDo", "desk": self.id, "op": op});
        if !typing {
            let st = self.state.borrow();
            req["file"] = json!(read());
            req["lists"] = st.lists.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name, "symbols": w.symbols})).collect();
            req["list"] = json!(st.lists.current().id);
        }
        if let (Some(r), Some(a)) = (req.as_object_mut(), args.as_object()) {
            r.extend(a.clone());
        }
        let r = chartizer_ffi::call(&req);
        if let Some(f) = r["file"].as_str() {
            save(&self.state, &self.ui, f);
        }
        if r["listEdit"].is_object() {
            crate::lists::edit(&self.state, &self.ui, r["listEdit"].clone());
            return self.act("", json!({}));
        }
        if r["chart"].is_object() {
            chart(&self.state, &self.ui, json!({"chart": r["chart"]}));
            self.win.close();
            return;
        }
        self.syncing.set(true);
        self.show(&r);
        self.syncing.set(false);
        if r["load"] == true {
            let d = self.clone();
            glib::spawn_future_local(async move {
                let req = json!({"fn": "portfolioRun", "desk": d.id, "typing": typing});
                let _ = crate::ci::blocking(move || chartizer_ffi::call(&req)).await;
                if d.win.root().is_some() {
                    d.act("", json!({}));
                }
            });
        }
    }

    fn show(self: &Rc<Self>, r: &Value) {
        let old = self.last.replace(r.clone());
        self.title.set_title(text(r, "title"));
        self.title.set_subtitle(text(r, "badge"));
        self.running.set_spinning(r["running"] == true);
        if old["portfolios"] != r["portfolios"] || old["draftName"] != r["draftName"] {
            self.fill_side(r);
        }
        if old["from"] != r["from"] {
            self.fill_from(r);
        }
        let b = &self.buttons;
        let (saved, dirty) = (r["saved"] == true, r["dirty"] == true);
        b.duplicate.set_sensitive(saved);
        b.delete.set_sensitive(saved);
        b.revert.set_visible(saved && dirty);
        b.save.set_label(text(r, "saveLabel"));
        b.save.set_visible(dirty);
        b.save.set_sensitive(r["canSave"] == true);
        b.chart.set_sensitive(r["canChart"] == true);
        if old["form"] != r["form"] {
            self.fill_form(&r["editor"]);
        }
        self.refresh(r);
    }

    /// Deletes the open portfolio, once confirmed.
    fn ask_delete(self: &Rc<Self>) {
        let ask = json!({"title": self.last.borrow()["deleteTitle"], "message": self.last.borrow()["deleteText"], "button": crate::w("delete")});
        let d = self.clone();
        crate::lists::ask_confirm(&self.ui, &ask, move || d.act("delete", json!({})));
    }

    fn fill_side(self: &Rc<Self>, r: &Value) {
        self.side.remove_all();
        for p in list(r, "portfolios") {
            let row = adw::ActionRow::builder().use_markup(false).title(text(p, "name")).subtitle(text(p, "summary")).title_lines(1).subtitle_lines(1).activatable(true).tooltip_text(text(p, "chartHelp")).build();
            if let Some(g) = p["gainText"].as_str() {
                let l = gtk::Label::builder().css_classes(["numeric", "caption"]).build();
                l.set_markup(&format!("<span foreground='{}'>{g}</span>", crate::lists::move_color(if p["up"] == true { 1 } else { -1 }, false)));
                row.add_suffix(&l);
            }
            let edit = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(text(p, "editHelp")).css_classes(["flat"]).valign(gtk::Align::Center).build();
            let (d, id) = (self.clone(), p["id"].clone());
            edit.connect_clicked(move |_| d.act("edit", json!({"id": id})));
            row.add_suffix(&edit);
            row.set_widget_name(text(p, "id"));
            let menu = crate::lists::core_menu(&p["menu"], &|it| Some(("pf.row".into(), format!("{}|{}", it["id"].as_str()?, text(p, "id")))));
            crate::lists::menu_on(&row, move |row, x, y| crate::lists::popup_menu(row, &menu, x, y));
            self.side.append(&row);
            if p["selected"] == true {
                self.side.select_row(Some(&row));
            }
        }
        if let Some(n) = r["draftName"].as_str() {
            let l = gtk::Label::builder().label(n).xalign(0.0).ellipsize(pango::EllipsizeMode::End).css_classes(["dim-label"]).margin_top(8).margin_bottom(8).build();
            self.side.append(&gtk::ListBoxRow::builder().child(&l).activatable(false).selectable(false).build());
        }
    }

    /// New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
    fn fill_from(self: &Rc<Self>, r: &Value) {
        let pop = gtk::Popover::new();
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let add = |x: &Value, op: &'static str, key: &'static str| {
            let item = gtk::Button::builder().child(&gtk::Label::builder().label(text(x, "label")).xalign(0.0).build()).css_classes(["flat"]).build();
            let (d, pop, id) = (self.clone(), pop.downgrade(), x["id"].clone());
            item.connect_clicked(move |_| {
                if let Some(p) = pop.upgrade() {
                    p.popdown();
                }
                d.act(op, json!({key: id}));
            });
            b.append(&item);
        };
        for l in list(&r["from"], "lists") {
            add(l, "newFrom", "list");
        }
        b.append(&gtk::Label::builder().label(crate::w("sectorBaskets")).xalign(0.0).css_classes(["dim-label", "caption"]).margin_top(6).margin_start(8).build());
        for x in list(&r["from"], "baskets") {
            add(x, "newBasket", "id");
        }
        pop.set_child(Some(&gtk::ScrolledWindow::builder().child(&b).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(460).build()));
        self.from.set_popover(Some(&pop));
    }

    fn fill_form(self: &Rc<Self>, e: &Value) {
        while let Some(c) = self.body.first_child() {
            self.body.remove(&c);
        }
        *self.live.borrow_mut() = None;
        if e.is_null() {
            return;
        }
        let page = adw::PreferencesPage::new();
        let about = adw::PreferencesGroup::builder().title(text(e, "title")).build();
        // A row that sends `op` with its text as it is typed.
        let entry = |title: &str, value: &str, key: &'static str| {
            let row = adw::EntryRow::builder().use_markup(false).title(title).text(value).build();
            let d = self.clone();
            row.connect_changed(move |r| d.act("set", json!({key: r.text().as_str()})));
            row
        };
        about.add(&entry(crate::w("name"), text(e, "name"), "name"));
        // The start is a calendar day (the core's startDay), shown at this device's midnight.
        let day = |k: &str| {
            let day: Vec<i32> = text(e, k).split('-').filter_map(|x| x.parse().ok()).collect();
            match day[..] {
                [y, m, d] => glib::DateTime::from_local(y, m, d, 0, 0, 0.0).map(|t| t.to_unix()).unwrap_or(0),
                _ => 0,
            }
        };
        let d = self.clone();
        about.add(&crate::dates::row(crate::w("startDate"), day("startDay"), false, i64::MIN..=day("lastDay"), move |t| d.act("set", json!({"start": crate::dates::format(t, false)}))));
        about.add(&entry(crate::w("startingValue"), text(e, "startText"), "startValue"));
        let combo = |title: &str, all: &str, id: &'static str, label: &str, key: &'static str| {
            let items: Vec<(Value, &str)> = list(e, all).map(|o| (o[id].clone(), text(o, label))).collect();
            let row = adw::ComboRow::builder().use_markup(false).title(title).model(&gtk::StringList::new(&items.iter().map(|o| o.1).collect::<Vec<_>>())).build();
            row.set_selected(items.iter().position(|o| o.0 == e[key]).unwrap_or(0) as u32);
            let (d, ids) = (self.clone(), items.into_iter().map(|o| o.0).collect::<Vec<_>>());
            row.connect_selected_notify(move |c| {
                if let Some(v) = ids.get(c.selected() as usize) {
                    d.act("set", json!({key: v}));
                }
            });
            row
        };
        about.add(&combo(crate::w("baseCurrency"), "currencies", "id", "label", "base"));
        about.add(&combo(crate::w("rebalance"), "rebalanceOptions", "value", "title", "rebalance"));
        let switch = |title: &str, subtitle: &str, key: &'static str| {
            let row = adw::SwitchRow::builder().use_markup(false).title(title).subtitle(subtitle).active(e[key] == true).build();
            let d = self.clone();
            row.connect_active_notify(move |s| d.act("set", json!({key: s.is_active()})));
            row
        };
        about.add(&switch(crate::w("reinvest"), crate::w("reinvestHelp"), "dividends"));
        page.add(&about);

        let hg = adw::PreferencesGroup::builder().title(crate::w("holdings")).build();
        let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(crate::w("addHolding")).css_classes(["flat"]).build();
        let d = self.clone();
        add.connect_clicked(move |_| d.act("addHolding", json!({})));
        hg.set_header_suffix(Some(&add));
        let (mut currencies, mut names) = (vec![], vec![]);
        for (i, h) in list(e, "holdings").enumerate() {
            let row = adw::ActionRow::builder().use_markup(false).title_lines(1).build();
            row.add_prefix(&self.symbol_field(i, text(h, "symbol")));
            let weight = gtk::Entry::builder().text(text(h, "weightText")).placeholder_text("%").width_chars(7).max_width_chars(7).valign(gtk::Align::Center).build();
            let d = self.clone();
            weight.connect_changed(move |f| d.act("holding", json!({"i": i, "weight": f.text().as_str()})));
            gtk::prelude::EntryExt::set_alignment(&weight, 1.0);
            weight.set_tooltip_text(Some(crate::w("weight")));
            row.add_suffix(&weight);
            row.add_suffix(&gtk::Label::new(Some("%")));
            let side = gtk::DropDown::from_strings(&[crate::w("sideLong"), crate::w("sideShort")]);
            side.set_selected((h["short"] == true) as u32);
            side.set_valign(gtk::Align::Center);
            let d = self.clone();
            side.connect_selected_notify(move |s| d.act("holding", json!({"i": i, "short": s.selected() == 1})));
            row.add_suffix(&side);
            let cur = gtk::MenuButton::builder().css_classes(["flat"]).valign(gtk::Align::Center).build();
            row.add_suffix(&cur);
            let rm = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("removeHolding")).css_classes(["flat"]).valign(gtk::Align::Center).build();
            let d = self.clone();
            rm.connect_clicked(move |_| d.act("removeHolding", json!({"i": i})));
            row.add_suffix(&rm);
            hg.add(&row);
            currencies.push(cur);
            names.push(row);
        }
        let problems = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["error", "caption"]).margin_top(6).build();
        hg.add(&problems);
        page.add(&hg);
        let now = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let ng = adw::PreferencesGroup::new();
        ng.add(&now);
        page.add(&ng);

        let cg = adw::PreferencesGroup::builder().title(crate::w("chart")).description(crate::esc(crate::w("openChartNote"))).build();
        cg.add(&switch(crate::w("compareGeo"), "", "geo"));
        cg.add(&switch(crate::w("showNetVolume"), "", "netVolume"));
        let add_to = adw::ActionRow::builder().use_markup(false).activatable(true).build();
        add_to.add_prefix(&gtk::Image::from_icon_name("list-add-symbolic"));
        let d = self.clone();
        add_to.connect_activated(move |_| d.act("addToList", json!({})));
        cg.add(&add_to);
        page.add(&cg);
        self.body.append(&page);
        *self.live.borrow_mut() = Some(Live { about, holdings: hg, currencies, names, problems, now, add_to });
        // Debug hook CHARTIZER_SCROLL=bottom (as on the iPhone): the editor scrolled to its end, for captures of "Now".
        if crate::env("CHARTIZER_SCROLL").as_deref() == Some("bottom") {
            if let Some(sw) = page.first_child().and_downcast::<gtk::ScrolledWindow>() {
                glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
                    let a = sw.vadjustment();
                    a.set_value(a.upper());
                });
            }
        }
    }

    /// Holding `i`'s symbol, with its matches in a popover under the field while it is typed.
    fn symbol_field(self: &Rc<Self>, i: usize, value: &str) -> gtk::SearchEntry {
        let f = crate::panel_symbol::entry(crate::w("symbol"));
        f.set_text(value);
        f.set_width_chars(12);
        f.set_max_width_chars(12);
        f.set_valign(gtk::Align::Center);
        let d = self.clone();
        f.connect_changed(move |f| d.act("holding", json!({"i": i, "symbol": f.text().as_str()})));
        // Not autohide: typing stays in the field while the matches show.
        let pop = gtk::Popover::builder().autohide(false).build();
        pop.set_parent(&f);
        let picked: Rc<RefCell<String>> = Rc::default();
        let pick = {
            let (f, pop, picked) = (f.downgrade(), pop.downgrade(), picked.clone());
            move |s: String| {
                let (Some(f), Some(pop)) = (f.upgrade(), pop.upgrade()) else { return };
                pop.popdown();
                *picked.borrow_mut() = s.clone();
                f.set_text(&s);
                f.set_position(-1);
            }
        };
        let shown = {
            let (f, pop) = (f.downgrade(), pop.downgrade());
            move |any: bool| {
                let (Some(f), Some(pop)) = (f.upgrade(), pop.upgrade()) else { return };
                if !any || f.text().as_str() == picked.borrow().as_str() || !f.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) {
                    pop.popdown();
                } else if pop.is_visible() {
                    pop.present(); // re-size to the new rows
                } else {
                    pop.popup();
                }
            }
        };
        let (matches, _) = crate::panel_symbol::suggest(&self.state, &f, None, pick, shown);
        pop.set_child(Some(&matches));
        let focus = gtk::EventControllerFocus::new();
        let p = pop.downgrade();
        focus.connect_leave(move |_| if let Some(p) = p.upgrade() { p.popdown() });
        f.add_controller(focus);
        let p = pop.downgrade();
        f.connect_stop_search(move |_| if let Some(p) = p.upgrade() { p.popdown() });
        f.connect_destroy(move |_| pop.unparent());
        f
    }

    fn refresh(self: &Rc<Self>, r: &Value) {
        let e = &r["editor"];
        let live = self.live.borrow();
        let Some(l) = live.as_ref() else { return };
        l.about.set_title(&crate::esc(text(e, "title")));
        l.about.set_description(Some(&crate::esc(text(e, "chartsAs"))));
        // The weights' total, colored when they add up to more than there is.
        let weights = crate::esc(text(e, "weightSummary"));
        let weights = if e["overLong"] == true { format!("<span foreground='{}'>{weights}</span>", text(&chartizer_core::format::move_colors(), "warn")) } else { weights };
        l.holdings.set_description(Some(&format!("{weights}\n{}", crate::esc(crate::w("holdingsNote")))));
        let lines: Vec<&str> = list(e, "problems").filter_map(Value::as_str).collect();
        l.problems.set_label(&lines.join("\n"));
        l.problems.set_visible(!lines.is_empty());
        for (i, h) in list(e, "holdings").enumerate() {
            let (Some(row), Some(cur)) = (l.names.get(i), l.currencies.get(i)) else { continue };
            row.set_title(text(h, "display"));
            // A pin when the currency was set here, not taken from the quotes.
            let face = gtk::Box::builder().spacing(3).build();
            face.append(&gtk::Label::new(Some(h["shown"].as_str().unwrap_or("…"))));
            if h["pinned"] == true {
                face.append(&gtk::Image::builder().icon_name("view-pin-symbolic").pixel_size(10).build());
            }
            cur.set_child(Some(&face));
            cur.set_tooltip_text(Some(text(h, "currencyHelp")));
            if h["foreign"] == true { cur.add_css_class("accent") } else { cur.remove_css_class("accent") }
            let pop = gtk::Popover::new();
            let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let auto = json!({"id": null, "label": h["automatic"]});
            for c in std::iter::once(&auto).chain(list(e, "currencies")) {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                line.append(&gtk::Label::builder().label(text(c, "label")).xalign(0.0).hexpand(true).build());
                if c["id"] == h["currency"] {
                    line.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                let item = gtk::Button::builder().child(&line).css_classes(["flat"]).build();
                let (d, pop, id) = (self.clone(), pop.downgrade(), c["id"].clone());
                item.connect_clicked(move |_| {
                    if let Some(p) = pop.upgrade() {
                        p.popdown();
                    }
                    // After the click: the step replaces this menu.
                    let (d, id) = (d.clone(), id.clone());
                    glib::idle_add_local_once(move || d.act("holding", json!({"i": i, "currency": id})));
                });
                b.append(&item);
            }
            pop.set_child(Some(&gtk::ScrolledWindow::builder().child(&b).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(360).build()));
            cur.set_popover(Some(&pop));
        }
        l.add_to.set_visible(e["addToList"].is_string());
        l.add_to.set_title(text(e, "addToList"));
        while let Some(c) = l.now.first_child() {
            l.now.remove(&c);
        }
        if e["now"].is_object() {
            l.now.append(&now_group(&e["now"]));
        }
    }
}

/// The core's table (a row a holding: weight at the start, now, P&L), then the value line.
fn now_group(n: &Value) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(crate::w("now")).description(crate::esc(text(n, "note"))).build();
    let cells = |texts: [&str; 3], up: Option<bool>| {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        for (i, t) in texts.iter().enumerate() {
            let l = gtk::Label::builder().label(*t).xalign(1.0).width_chars(if i == 2 { 10 } else { 8 }).css_classes(["numeric"]).build();
            match up {
                None => l.add_css_class("dim-label"),
                Some(_) if i == 0 => l.add_css_class("dim-label"),
                Some(u) if i == 2 => l.set_markup(&format!("<span foreground='{}'>{}</span>", crate::lists::move_color(if u { 1 } else { -1 }, false), crate::esc(t))),
                _ => {}
            }
            b.append(&l);
        }
        b
    };
    let head = adw::ActionRow::builder().use_markup(false).title("").build();
    let c = |i: usize| n["columns"][i].as_str().unwrap_or("");
    head.add_suffix(&cells([c(0), c(1), c(2)], None));
    g.add(&head);
    for r in list(n, "rows") {
        let row = adw::ActionRow::builder().use_markup(false).title(text(r, "symbol")).build();
        row.add_suffix(&cells([text(r, "start"), text(r, "now"), text(r, "pnl")], Some(r["up"] != false)));
        g.add(&row);
    }
    let r = adw::ActionRow::builder().use_markup(false).title(crate::w("portfolioValue")).css_classes(["heading"]).build();
    r.add_suffix(&gtk::Label::builder().label(text(n, "valueLine")).css_classes(["numeric", "heading"]).build());
    g.add(&r);
    g
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    let win = crate::panel_dialog(ui, crate::w("portfolios"), 980, 720);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(crate::w("portfolios"), "");
    header.set_title_widget(Some(&title));
    let icon = |name: &str, tip: &str| gtk::Button::builder().icon_name(name).tooltip_text(tip).build();
    let new_btn = icon("list-add-symbolic", crate::w("newPortfolio"));
    let from = gtk::MenuButton::builder().icon_name("view-list-symbolic").tooltip_text(crate::w("newPortfolioHelp")).build();
    let buttons = Buttons {
        duplicate: icon("edit-copy-symbolic", crate::w("duplicate")),
        delete: icon("user-trash-symbolic", crate::w("delete")),
        revert: gtk::Button::builder().label(crate::w("revert")).build(),
        save: gtk::Button::new(),
        chart: gtk::Button::builder().label(crate::w("openChart")).css_classes(["suggested-action"]).build(),
    };
    header.pack_start(&new_btn);
    header.pack_start(&from);
    header.pack_start(&buttons.duplicate);
    header.pack_start(&buttons.delete);
    header.pack_end(&buttons.chart);
    header.pack_end(&buttons.save);
    header.pack_end(&buttons.revert);
    let running = gtk::Spinner::new();
    header.pack_end(&running);
    tb.add_top_bar(&header);
    let side = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).build();
    let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
    left.append(&gtk::ScrolledWindow::builder().child(&side).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    left.append(&gtk::Label::builder().label(crate::w("portfoliosNote")).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).margin_top(8).margin_bottom(10).margin_start(12).margin_end(12).build());
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scroll = gtk::ScrolledWindow::builder().child(&body).hexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    tb.set_content(Some(&gtk::Paned::builder().start_child(&left).end_child(&scroll).position(260).shrink_start_child(false).build()));
    win.set_child(Some(&tb));

    let desk = Rc::new(Desk {
        state: state.clone(),
        ui: ui.clone(),
        id: crate::windows::key(state).to_string(),
        win: win.clone(),
        title,
        running,
        from,
        side: side.clone(),
        body,
        buttons,
        last: RefCell::new(Value::Null),
        live: RefCell::new(None),
        syncing: Cell::new(false),
    });
    {
        let d = desk.clone();
        side.connect_row_activated(move |_, row| d.act("chart", json!({"id": row.widget_name().as_str()})));
    }
    let b = &desk.buttons;
    for (button, op) in [(&new_btn, "new"), (&b.duplicate, "duplicate"), (&b.revert, "revert"), (&b.save, "save"), (&b.chart, "chart")] {
        let d = desk.clone();
        button.connect_clicked(move |_| d.act(op, json!({})));
    }
    {
        let d = desk.clone();
        b.delete.connect_clicked(move |_| d.ask_delete());
    }
    // A row's own menu ("<action>|<id>"): what works on the open portfolio opens it first.
    {
        let a = gio::SimpleAction::new("row", Some(glib::VariantTy::STRING));
        let d = desk.clone();
        a.connect_activate(move |_, v| {
            let t = v.and_then(|v| v.get::<String>()).unwrap_or_default();
            let Some((act, id)) = t.split_once('|') else { return };
            if act == "chart" {
                return d.act("chart", json!({"id": id}));
            }
            d.act("edit", json!({"id": id}));
            match act {
                "duplicate" => d.act("duplicate", json!({})),
                "delete" => d.ask_delete(),
                _ => {}
            }
        });
        let group = gio::SimpleActionGroup::new();
        group.add_action(&a);
        win.insert_action_group("pf", Some(&group));
    }
    {
        let id = desk.id.clone();
        win.connect_closed(move |_| {
            chartizer_ffi::call(&json!({"fn": "portfolioDo", "desk": id, "op": "close"}));
        });
    }
    win.present(Some(&ui.window));
    // Opened on a portfolio's chart: that one.
    let mut at = state.borrow_mut().s.command(&json!({"cmd": "portfolio"}))["now"].take();
    at["demo"] = json!(crate::env("CHARTIZER_DEMO").is_some());
    desk.act("open", at);
}
