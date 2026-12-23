//! Symbol search under the header's field (Store.searchSymbols): built-in instruments and the watchlists at once,
//! then Yahoo's search of every instrument type. Each hit opens the chart, or adds to the watchlist or compares.

use crate::{compare, lists, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The matches of a symbol field as its text changes (pages.rs `searchView`): those the core has at once, the online ones
/// when they come.
pub struct Matches {
    desk: String,
    results: gtk::ListBox,
    /// A panel's switcher or a form's field, not the header's search.
    panel: bool,
    row: Box<dyn Fn(&Value) -> gtk::ListBoxRow>,
    /// Runs once an answer's rows are in the list.
    drawn: Box<dyn Fn(&Value)>,
    /// The text looked for (none: nothing is).
    text: RefCell<Option<String>>,
    /// The symbol the arrow keys moved to for that text (none: Enter opens the top row).
    moved: RefCell<Option<String>>,
    /// Counts the texts looked for.
    turn: Cell<u64>,
}

impl Matches {
    pub fn new(results: &gtk::ListBox, panel: bool, row: impl Fn(&Value) -> gtk::ListBoxRow + 'static, drawn: impl Fn(&Value) + 'static) -> Rc<Matches> {
        thread_local! {
            static FIELDS: Cell<u32> = const { Cell::new(0) };
        }
        let desk = format!("search {}", FIELDS.replace(FIELDS.get() + 1));
        let m = Rc::new(Matches { desk: desk.clone(), results: results.clone(), panel, row: Box::new(row), drawn: Box::new(drawn), text: RefCell::default(), moved: RefCell::default(), turn: Cell::new(0) });
        let shown = Rc::downgrade(&m);
        crate::app::follow(results, &format!("search/{desk}"), move || if let Some(m) = shown.upgrade() { m.show() });
        m
    }

    fn show(&self) {
        let Some(q) = self.text.borrow().clone() else { return };
        let v = chartizer_ffi::call(&json!({"fn": "searchView", "desk": self.desk, "q": q, "panel": self.panel, "platform": "linux"}));
        self.fill(&v);
    }

    fn fill(&self, v: &Value) {
        self.results.remove_all();
        for h in crate::widgets::list(v, "hits") {
            self.results.append(&(self.row)(h));
        }
        // The row the arrow keys moved to stays picked when the online matches come.
        let moved = self.moved.borrow();
        let at = crate::widgets::list(v, "hits").position(|h| h["symbol"].as_str() == moved.as_deref()).unwrap_or(0);
        if let Some(r) = self.results.row_at_index(at as i32) {
            self.results.select_row(Some(&r));
        }
        (self.drawn)(v);
    }

    /// Answers still on their way show nothing.
    pub fn stop(&self) {
        self.turn.set(self.turn.get() + 1);
        self.text.replace(None);
    }

    /// No matches at all, for a field that was emptied.
    pub fn clear(&self) {
        self.stop();
        self.fill(&Value::Null);
    }

    /// Shows the matches of `q`.
    pub fn look(&self, q: &str) {
        self.stop();
        self.moved.replace(None);
        self.text.replace(Some(q.to_string()));
        self.show();
    }

    /// The symbol Enter opens for the typed text: the selected row's when the list shows the matches of that text.
    pub fn choice(&self, q: &str) -> Option<String> {
        let picked = self.results.selected_row().filter(|_| self.text.borrow().as_deref() == Some(q)).map(|r| r.widget_name().to_string());
        chartizer_ffi::call(&json!({"fn": "searchChoice", "desk": self.desk, "q": q, "picked": picked}))["symbol"].as_str().map(String::from)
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

fn row(ui: &Rc<Ui>, h: &Value) -> gtk::ListBoxRow {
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
    let m = ui.here(json!({"fn": "listMenu", "menu": "add", "symbol": symbol}));
    let tip = m["tip"].as_str().unwrap_or("");
    if m["inList"] == true {
        b.append(&gtk::Image::builder().icon_name("object-select-symbolic").tooltip_text(tip).margin_start(9).margin_end(9).build());
    } else {
        let menu = lists::list_menu(ui, "list-pick", &m["items"], &json!({"symbol": symbol}));
        b.append(&gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text(tip).css_classes(["flat", "circular"]).menu_model(&menu).build());
    }
    let cmp = gtk::Button::builder().label("vs").tooltip_text(crate::w("compareWithChart")).css_classes(["flat"]).build();
    {
        let (ui, s) = (ui.clone(), symbol.clone());
        cmp.connect_clicked(move |_| {
            compare::add_or_say(&ui, &s);
            close(&ui);
        });
    }
    b.append(&cmp);
    let r = gtk::ListBoxRow::builder().child(&b).build();
    r.set_widget_name(&symbol);
    r
}

/// Wires the header's search field: results as you type, Enter or a click opens the chart.
pub fn install(ui: &Rc<Ui>) {
    let entry = &ui.search;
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
        let (u, pop) = (ui.clone(), pop.clone());
        Matches::new(&results, false, move |h| row(&u, h), move |v| {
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
        let (ui, pop, matches) = (ui.clone(), pop.clone(), matches.clone());
        Rc::new(move |s: String| {
            matches.stop();
            pop.popdown();
            close(&ui);
            ui.does(json!({"op": "symbol", "symbol": s}));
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
        let (ui, pop) = (ui.clone(), pop.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            let compare = crate::shortcuts::pressed("searchCompare", key, mods);
            if !compare && !crate::shortcuts::pressed("searchAdd", key, mods) {
                return glib::Propagation::Proceed;
            }
            if let Some(s) = chosen() {
                lists::run_item(&ui, json!({"id": if compare { "compare" } else { "add" }, "symbol": s}));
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
            let (pop, matches, t, ui, entry) = (pop.clone(), matches.clone(), matches.turn.get(), ui.clone(), entry.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                if matches.turn.get() == t && !pop.has_focus() && pop.focus_child().is_none() {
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
