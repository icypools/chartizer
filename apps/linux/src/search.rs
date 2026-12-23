//! Symbol search under the header's field (Store.searchSymbols): built-in instruments and the watchlists at once,
//! then Yahoo's search of every instrument type. Each hit opens the chart, or adds to the watchlist or compares.

use crate::{compare, lists, Shared, Ui};
use adw::prelude::*;
use chartizer_core::list_ui;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The matches of a symbol field: the core's own at once, the online ones behind (list_ui.rs `search_view`).
pub struct Matches {
    state: Shared,
    results: gtk::ListBox,
    /// A panel's switcher or a form's field, not the header's search.
    panel: bool,
    row: Box<dyn Fn(&Value) -> gtk::ListBoxRow>,
    /// Runs once an answer's rows are in the list.
    drawn: Box<dyn Fn(&Value)>,
    /// The text the list shows the matches of.
    shown: RefCell<String>,
    /// The symbol the arrow keys moved to for that text (none: Enter opens the top row).
    moved: RefCell<Option<String>>,
    asked: Cell<u64>,
}

impl Matches {
    pub fn new(state: &Shared, results: &gtk::ListBox, panel: bool, row: impl Fn(&Value) -> gtk::ListBoxRow + 'static, drawn: impl Fn(&Value) + 'static) -> Rc<Matches> {
        Rc::new(Matches { state: state.clone(), results: results.clone(), panel, row: Box::new(row), drawn: Box::new(drawn), shown: RefCell::default(), moved: RefCell::default(), asked: Cell::new(0) })
    }

    fn show(&self, q: &str, v: &Value) {
        self.results.remove_all();
        for h in crate::widgets::list(v, "hits") {
            self.results.append(&(self.row)(h));
        }
        if let Some(r) = self.results.row_at_index(v["pick"].as_i64().unwrap_or(0) as i32) {
            self.results.select_row(Some(&r));
        }
        *self.shown.borrow_mut() = q.to_string();
        (self.drawn)(v);
    }

    /// Answers still on their way show nothing.
    pub fn stop(&self) -> u64 {
        self.asked.set(self.asked.get() + 1);
        self.asked.get()
    }

    /// No matches at all, for a field that was emptied.
    pub fn clear(&self) {
        self.stop();
        self.show("", &Value::Null);
    }

    /// Shows the matches of `q`.
    pub fn look(self: &Rc<Self>, q: &str) {
        let t = self.stop();
        *self.moved.borrow_mut() = None;
        let ask = |online: bool| json!({"fn": "searchView", "q": q, "panel": self.panel, "online": online, "platform": "linux", "file": self.state.borrow().lists.to_json()});
        self.show(q, &chartizer_ffi::call(&ask(false)));
        if q.is_empty() {
            return;
        }
        let (m, q, online) = (self.clone(), q.to_string(), ask(true));
        glib::spawn_future_local(async move {
            let r = crate::ci::blocking(move || chartizer_ffi::call(&online)).await;
            if let (true, Ok(mut v)) = (m.asked.get() == t, r) {
                // The row the arrow keys moved to meanwhile stays picked.
                let symbols: Vec<&str> = crate::widgets::list(&v, "hits").filter_map(|h| h["symbol"].as_str()).collect();
                let at = chartizer_core::search::pick_after_update(m.moved.borrow().as_deref(), &symbols);
                v["pick"] = json!(at);
                m.show(&q, &v);
            }
        });
    }

    /// The symbol Enter opens for the typed text: the selected row's when the list shows the matches of that text.
    pub fn choice(&self, q: &str) -> Option<String> {
        let picked = self.results.selected_row().filter(|_| *self.shown.borrow() == q).map(|r| r.widget_name().to_string());
        let file = self.state.borrow().lists.to_json();
        chartizer_ffi::call(&json!({"fn": "searchChoice", "q": q, "picked": picked, "file": file}))["symbol"].as_str().map(String::from)
    }

    /// ↑ / ↓ in `entry` move the selection without leaving the field.
    pub fn arrow_keys(self: &Rc<Self>, entry: &gtk::SearchEntry) {
        let keys = gtk::EventControllerKey::new();
        let m = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = match key {
                gtk::gdk::Key::Down => 1,
                gtk::gdk::Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            };
            let i = m.results.selected_row().map(|r| r.index()).unwrap_or(-1) + step;
            if let Some(r) = m.results.row_at_index(i.max(0)) {
                m.results.select_row(Some(&r));
                *m.moved.borrow_mut() = Some(r.widget_name().to_string());
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
    }
}

/// Closes the header's search and puts the symbol back.
pub fn close(ui: &Ui) {
    ui.search.set_text("");
    crate::toolbar::search_done(ui);
}

fn row(state: &Shared, ui: &Rc<Ui>, h: &Value) -> gtk::ListBoxRow {
    let text = |k: &str| h[k].as_str().unwrap_or("");
    let symbol = text("symbol").to_string();
    let sym = gtk::Label::builder().label(text("display")).xalign(0.0).css_classes(["heading"]).width_chars(10).build();
    let name = gtk::Label::builder().label(text("name")).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(26).max_width_chars(34).build();
    let exch = gtk::Label::builder().label(text("where")).css_classes(["dim-label", "caption"]).build();
    let b = gtk::Box::builder().spacing(10).margin_top(4).margin_bottom(4).margin_start(6).margin_end(4).build();
    b.append(&crate::logos::widget(&symbol, 18));
    b.append(&sym);
    b.append(&lists::badge(&h["delay"]));
    if !text("lists").is_empty() {
        b.append(&gtk::Image::builder().icon_name("view-list-symbolic").pixel_size(12).tooltip_text(text("lists")).css_classes(["dim-label"]).build());
    }
    b.append(&name);
    b.append(&exch);
    // The +: a section of the shown list or its end, or another list (list_ui.rs `add_menu`); a check once it is in.
    let m = list_ui::menu(&state.borrow().lists, &json!({"menu": "add", "symbol": symbol}));
    let tip = m["tip"].as_str().unwrap_or("");
    if m["inList"] == true {
        b.append(&gtk::Image::builder().icon_name("object-select-symbolic").tooltip_text(tip).margin_start(9).margin_end(9).build());
    } else {
        let menu = lists::list_menu(ui, "list-pick", &m["items"], &json!({"symbol": symbol}));
        b.append(&gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text(tip).css_classes(["flat", "circular"]).menu_model(&menu).build());
    }
    let cmp = gtk::Button::builder().label("vs").tooltip_text(crate::w("compareWithChart")).css_classes(["flat"]).build();
    {
        let (state, ui, s) = (state.clone(), ui.clone(), symbol.clone());
        cmp.connect_clicked(move |_| {
            compare::add_or_say(&state, &ui, &s);
            close(&ui);
        });
    }
    b.append(&cmp);
    let r = gtk::ListBoxRow::builder().child(&b).build();
    r.set_widget_name(&symbol);
    r
}

/// Wires the header's search field: results as you type, Enter or a click opens the chart.
pub fn install(state: &Shared, ui: &Rc<Ui>, entry: &gtk::SearchEntry) {
    let results = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::Browse).build();
    let scroll = gtk::ScrolledWindow::builder().child(&results).min_content_width(560).max_content_height(460).propagate_natural_height(true).propagate_natural_width(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let status = gtk::Label::builder().css_classes(["dim-label", "caption"]).xalign(0.0).margin_start(4).build();
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    body.append(&scroll);
    body.append(&status);
    // Not autohide: typing stays in the field while the results show (as a completion list does); it closes on
    // Escape, on a choice, when the field is cleared or loses focus. Its arrow points at the field, so the list reads
    // as the field's popover, not a panel stuck to the window's corner.
    let pop = gtk::Popover::builder().child(&body).autohide(false).has_arrow(true).build();
    pop.set_parent(entry);
    pop.set_position(gtk::PositionType::Bottom);
    pop.set_halign(gtk::Align::Start);
    // Tickers read best in capitals: what is typed shows in uppercase at once (name searches ignore case).
    entry.connect_changed(|e| {
        let (text, upper) = (e.text().to_string(), e.text().to_uppercase());
        // Only when the capitals have as many characters (ß would move the caret).
        if text != upper && text.chars().count() == upper.chars().count() {
            let at = e.position();
            e.set_text(&upper);
            e.set_position(at);
        }
    });
    let matches = {
        let (st, u, pop) = (state.clone(), ui.clone(), pop.clone());
        Matches::new(state, &results, false, move |h| row(&st, &u, h), move |v| {
            status.set_text(crate::widgets::text(v, "note"));
            // Answers that come after the tab closed (or while it is hidden) show nothing.
            if !pop.parent().is_some_and(|w| w.is_mapped()) {
                return;
            }
            if pop.is_visible() {
                pop.present(); // re-size to the new rows
            } else {
                pop.popup();
            }
            if crate::env("CHARTIZER_SEARCH").is_some() {
                eprintln!("search: {} hits, popover visible {}", crate::widgets::list(v, "hits").count(), pop.is_visible());
            }
        })
    };
    {
        let (matches, pop) = (matches.clone(), pop.clone());
        entry.connect_search_changed(move |e| {
            let q = e.text().trim().to_string();
            if crate::env("CHARTIZER_SEARCH").is_some() {
                eprintln!("search: changed to {q:?}");
            }
            if q.is_empty() {
                matches.stop();
                pop.popdown();
            } else {
                matches.look(&q);
            }
        });
    }
    let open: Rc<dyn Fn(String)> = {
        let (state, ui, pop, matches) = (state.clone(), ui.clone(), pop.clone(), matches.clone());
        Rc::new(move |s: String| {
            matches.stop();
            pop.popdown();
            close(&ui);
            lists::show_symbol(&state, &ui, &s);
        })
    };
    {
        let open = open.clone();
        results.connect_row_activated(move |_, r| open(r.widget_name().to_string()));
    }
    // The symbol Enter means now.
    let chosen: Rc<dyn Fn() -> Option<String>> = {
        let (matches, entry) = (matches.clone(), entry.downgrade());
        Rc::new(move || matches.choice(entry.upgrade()?.text().trim()))
    };
    {
        let (open, chosen) = (open.clone(), chosen.clone());
        entry.connect_activate(move |_| if let Some(s) = chosen() { open(s) });
    }
    // Enter with a modifier (the core's shortcuts): compare with it, or add it to the shown list.
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (state, ui, pop) = (state.clone(), ui.clone(), pop.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            let compare = crate::shortcuts::pressed("searchCompare", key, mods);
            if !compare && !crate::shortcuts::pressed("searchAdd", key, mods) {
                return glib::Propagation::Proceed;
            }
            if let Some(s) = chosen() {
                lists::run_item(&state, &ui, json!({"id": if compare { "compare" } else { "add" }, "symbol": s}));
                if compare {
                    close(&ui);
                }
                if ui.search.text().is_empty() {
                    pop.popdown();
                }
            }
            glib::Propagation::Stop
        });
        entry.add_controller(keys);
    }
    matches.arrow_keys(entry);
    {
        let (pop, ui) = (pop.clone(), ui.clone());
        entry.connect_stop_search(move |e| {
            pop.popdown();
            e.set_text("");
            crate::toolbar::search_done(&ui);
            ui.area.grab_focus();
        });
    }
    let focus = gtk::EventControllerFocus::new();
    {
        let (pop, matches, ui, entry) = (pop.clone(), matches.clone(), ui.clone(), entry.clone());
        focus.connect_leave(move |_| {
            // Leaving for one of the popover's own buttons keeps it: those close it themselves.
            let (pop, matches, t, ui, entry) = (pop.clone(), matches.clone(), matches.asked.get(), ui.clone(), entry.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                if matches.asked.get() == t && !pop.has_focus() && pop.focus_child().is_none() {
                    pop.popdown();
                    if !entry.has_focus() && entry.focus_child().is_none() {
                        entry.set_text("");
                        crate::toolbar::search_done(&ui);
                    }
                }
            });
        });
    }
    entry.add_controller(focus);
}
