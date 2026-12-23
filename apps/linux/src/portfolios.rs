//! Portfolios: the saved ones (a click charts one, the pencil edits it) and the editor: name, start, holdings, rules,
//! the weights check and what it's worth now. Its state and every rule are the core's (portfolio_desk.rs): the window
//! sends what was done and draws the answer.

use crate::widgets::{list, text};
use crate::{app, menus, Ui};
use adw::prelude::*;
use gtk::{glib, pango};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Desk {
    ui: Rc<Ui>,
    win: adw::Dialog,
    title: adw::WindowTitle,
    running: gtk::Spinner,
    side: gtk::ListBox,
    body: gtk::Box,
    /// Duplicate and delete, and beside Chart what is to be saved.
    tools: gtk::Box,
    saves: gtk::Box,
    chart: gtk::Button,
    last: RefCell<Value>,
    /// What changes while the form is typed in.
    live: RefCell<Option<Live>>,
    syncing: Cell<bool>,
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
    /// A step (portfolio_desk.rs `act`) and its answer drawn, and again when what it needs from the network is in.
    fn act(self: &Rc<Self>, op: &str, mut args: Value) {
        if self.syncing.get() {
            return;
        }
        (args["fn"], args["op"]) = (json!("portfolioDo"), json!(op));
        let r = self.ui.here(args);
        // It went to the chart.
        if r["open"].is_string() {
            self.win.close();
            return;
        }
        self.syncing.set(true);
        self.show(&r);
        self.syncing.set(false);
        let d = self.clone();
        menus::ask_step(&self.win, &r, move |op, args| d.act(op, args));
    }

    fn show(self: &Rc<Self>, r: &Value) {
        let old = self.last.replace(r.clone());
        self.title.set_title(text(r, "title"));
        self.title.set_subtitle(text(r, "badge"));
        self.running.set_spinning(r["running"] == true);
        if old["portfolios"] != r["portfolios"] || old["draftName"] != r["draftName"] {
            self.fill_side(r);
        }
        if old["actions"] != r["actions"] || old["dirty"] != r["dirty"] {
            self.fill_actions(r);
        }
        self.chart.set_sensitive(r["canChart"] == true);
        if old["form"] != r["form"] {
            self.fill_form(&r["editor"]);
        }
        self.refresh(r);
    }

    fn fill_side(self: &Rc<Self>, r: &Value) {
        self.side.remove_all();
        for p in list(r, "portfolios") {
            let row = adw::ActionRow::builder().use_markup(false).title(text(p, "name")).subtitle(text(p, "summary")).title_lines(1).subtitle_lines(1).activatable(true).tooltip_text(text(p, "chartHelp")).build();
            if let Some(g) = p["gainText"].as_str() {
                let l = gtk::Label::builder().css_classes(["numeric", "caption"]).build();
                l.set_markup(&format!("<span foreground='{}'>{g}</span>", color(&p["up"])));
                row.add_suffix(&l);
            }
            let edit = gtk::Button::builder().icon_name("document-edit-symbolic").tooltip_text(text(p, "editHelp")).css_classes(["flat"]).valign(gtk::Align::Center).build();
            let (d, id) = (self.clone(), p["id"].clone());
            edit.connect_clicked(move |_| d.act("edit", json!({"id": id})));
            row.add_suffix(&edit);
            row.set_widget_name(text(p, "id"));
            let (d, items, id) = (self.clone(), p["menu"].clone(), p["id"].clone());
            menus::on(&row, move || items.clone(), move |it| d.act("menu", json!({"item": it["id"], "id": id})));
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

    /// What can be done with the open one: the core's items, saving as words beside Chart while something changed, the
    /// others as icons.
    fn fill_actions(self: &Rc<Self>, r: &Value) {
        [&self.tools, &self.saves].into_iter().for_each(crate::widgets::clear);
        for it in list(r, "actions") {
            let save = ["save", "revert"].contains(&text(it, "id"));
            if save && r["dirty"] != true {
                continue;
            }
            let b = gtk::Button::builder().sensitive(it["enabled"] != false).build();
            if save {
                b.set_label(text(it, "label"));
                self.saves.prepend(&b);
            } else {
                b.set_icon_name(if it["id"] == "delete" { "user-trash-symbolic" } else { "edit-copy-symbolic" });
                b.set_tooltip_text(Some(text(it, "label")));
                self.tools.append(&b);
            }
            let (d, id) = (self.clone(), it["id"].clone());
            b.connect_clicked(move |_| d.act("menu", json!({"item": id})));
        }
    }

    fn fill_form(self: &Rc<Self>, e: &Value) {
        crate::widgets::clear(&self.body);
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
        let d = self.clone();
        about.add(&crate::dates::row(&e["startDate"], move |t| d.act("set", json!({"start": t}))));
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
        let (matches, _) = crate::panel_symbol::suggest(&f, None, pick, shown);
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
            face.append(&gtk::Label::new(Some(text(h, "shown"))));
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
        crate::widgets::clear(&l.now);
        if e["now"].is_object() {
            l.now.append(&now_group(&e["now"]));
        }
    }
}

fn color(up: &Value) -> &'static str {
    crate::lists::move_color(if *up == true { 1 } else { -1 }, adw::StyleManager::default().is_dark())
}

/// The core's table (a row a holding: weight at the start, now, P&L), then the value line.
fn now_group(n: &Value) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(crate::w("now")).description(crate::esc(text(n, "note"))).build();
    let cells = |texts: [&str; 3], up: &Value| {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        for (i, t) in texts.iter().enumerate() {
            let l = gtk::Label::builder().label(*t).xalign(1.0).width_chars(if i == 2 { 10 } else { 8 }).css_classes(["numeric"]).build();
            if up.is_null() || i == 0 {
                l.add_css_class("dim-label");
            } else if i == 2 {
                l.set_markup(&format!("<span foreground='{}'>{}</span>", color(up), crate::esc(t)));
            }
            b.append(&l);
        }
        b
    };
    let head = adw::ActionRow::builder().use_markup(false).title("").build();
    let c = |i: usize| n["columns"][i].as_str().unwrap_or("");
    head.add_suffix(&cells([c(0), c(1), c(2)], &Value::Null));
    g.add(&head);
    for r in list(n, "rows") {
        let row = adw::ActionRow::builder().use_markup(false).title(text(r, "symbol")).build();
        row.add_suffix(&cells([text(r, "start"), text(r, "now"), text(r, "pnl")], &r["up"]));
        g.add(&row);
    }
    let r = adw::ActionRow::builder().use_markup(false).title(crate::w("portfolioValue")).css_classes(["heading"]).build();
    r.add_suffix(&gtk::Label::builder().label(text(n, "valueLine")).css_classes(["numeric", "heading"]).build());
    g.add(&r);
    g
}

pub fn open(ui: &Rc<Ui>) {
    let win = crate::panel_dialog(ui, crate::w("portfolios"), 980, 720);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(crate::w("portfolios"), "");
    header.set_title_widget(Some(&title));
    let new_btn = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(crate::w("newPortfolio")).build();
    let from = gtk::MenuButton::builder().icon_name("view-list-symbolic").tooltip_text(crate::w("newPortfolioHelp")).build();
    let row = || gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let (tools, saves) = (row(), row());
    let chart = gtk::Button::builder().label(crate::w("openChart")).css_classes(["suggested-action"]).build();
    header.pack_start(&new_btn);
    header.pack_start(&from);
    header.pack_start(&tools);
    header.pack_end(&chart);
    header.pack_end(&saves);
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
        ui: ui.clone(),
        win: win.clone(),
        title,
        running,
        side: side.clone(),
        body,
        tools,
        saves,
        chart: chart.clone(),
        last: RefCell::new(Value::Null),
        live: RefCell::new(None),
        syncing: Cell::new(false),
    });
    {
        let d = desk.clone();
        side.connect_row_activated(move |_, row| d.act("chart", json!({"id": row.widget_name().as_str()})));
    }
    for (button, op) in [(&new_btn, "new"), (&chart, "chart")] {
        let d = desk.clone();
        button.connect_clicked(move |_| d.act(op, json!({})));
    }
    // From a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
    let (d, r) = (desk.clone(), desk.clone());
    menus::hang(&from, move || d.last.borrow()["from"].clone(), move |it| r.act("menu", json!({"item": it["id"]})));
    {
        let ui = ui.clone();
        win.connect_closed(move |_| _ = ui.here(json!({"fn": "portfolioDo", "op": "close"})));
    }
    win.present(Some(&ui.window));
    desk.act("open", json!({}));
    app::follow(&tb, &format!("portfolios/{}", ui.id), move || desk.act("", json!({})));
}
