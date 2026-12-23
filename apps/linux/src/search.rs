//! Symbol search under the header's field: the core's matches (list_ui.rs `search_view`), those it has at once, then the
//! online ones. Each opens the chart, joins it as a compare or goes to a watchlist (`listRun`).

use crate::widgets::text;
use crate::{lists, menus, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The matches of a symbol field as its text changes (pages.rs `searchView`), with a desk of their own in the core, which
/// knows the row the arrow keys are on.
pub struct Matches {
    desk: String,
    results: gtk::ListBox,
    /// "panel": a panel's switcher, "form": a form's field; null: the header's search.
    field: Value,
    row: Box<dyn Fn(&Value) -> gtk::ListBoxRow>,
    /// Runs once an answer's rows are in the list.
    drawn: Box<dyn Fn(&Value)>,
    /// The text looked for (none: nothing is).
    text: RefCell<Option<String>>,
    /// Counts the texts looked for.
    turn: Cell<u64>,
}

impl Matches {
    pub fn new(results: &gtk::ListBox, field: Value, row: impl Fn(&Value) -> gtk::ListBoxRow + 'static, drawn: impl Fn(&Value) + 'static) -> Rc<Matches> {
        thread_local! {
            static FIELDS: Cell<u32> = const { Cell::new(0) };
        }
        let desk = format!("field {}", FIELDS.replace(FIELDS.get() + 1));
        let m = Rc::new(Matches { desk: desk.clone(), results: results.clone(), field, row: Box::new(row), drawn: Box::new(drawn), text: RefCell::default(), turn: Cell::new(0) });
        let shown = Rc::downgrade(&m);
        crate::app::follow(results, &format!("search/{desk}"), move || if let Some(m) = shown.upgrade() { m.show(None) });
        m
    }

    /// The rows as the core has them now, after a step of the arrow keys.
    fn show(&self, step: Option<i32>) {
        let Some(q) = self.text.borrow().clone() else { return };
        let v = chartizer_ffi::call(&json!({"fn": "searchView", "desk": self.desk, "q": q, "field": self.field, "step": step}));
        if step.is_none() {
            self.results.remove_all();
            for h in crate::widgets::list(&v, "hits") {
                self.results.append(&(self.row)(h));
            }
        }
        if let Some(r) = v["pick"].as_i64().and_then(|k| self.results.row_at_index(k as i32)) {
            self.results.select_row(Some(&r));
        }
        if step.is_none() {
            (self.drawn)(&v);
        }
    }

    /// Answers still on their way show nothing.
    pub fn stop(&self) {
        self.turn.set(self.turn.get() + 1);
        self.text.replace(None);
    }

    /// Shows the matches of `q`.
    pub fn look(&self, q: &str) {
        self.stop();
        self.text.replace(Some(q.to_string()));
        self.show(None);
    }

    /// The symbol Enter opens for the typed text.
    pub fn choice(&self, q: &str) -> Option<String> {
        chartizer_ffi::call(&json!({"fn": "searchChoice", "desk": self.desk, "q": q}))["symbol"].as_str().map(String::from)
    }

    /// ↑ / ↓ in `entry` move the selection without leaving the field.
    pub fn arrow_keys(self: &Rc<Self>, entry: &gtk::SearchEntry) {
        let keys = gtk::EventControllerKey::new();
        let m = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            m.show(Some(match key {
                gtk::gdk::Key::Down => 1,
                gtk::gdk::Key::Up => -1,
                _ => return glib::Propagation::Proceed,
            }));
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
    let symbol = text(h, "symbol").to_string();
    let sym = gtk::Label::builder().label(text(h, "display")).xalign(0.0).css_classes(["heading"]).width_chars(10).build();
    let name = gtk::Label::builder().label(text(h, "name")).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(26).max_width_chars(34).build();
    let exch = gtk::Label::builder().label(text(h, "where")).css_classes(["dim-label", "caption"]).build();
    let b = gtk::Box::builder().spacing(10).margin_top(4).margin_bottom(4).margin_start(6).margin_end(4).build();
    b.append(&crate::logos::widget(&symbol, 18));
    b.append(&sym);
    b.append(&lists::badge(&h["delay"]));
    if !text(h, "lists").is_empty() {
        b.append(&gtk::Image::builder().icon_name("view-list-symbolic").pixel_size(12).tooltip_text(text(h, "lists")).css_classes(["dim-label"]).build());
    }
    b.append(&name);
    b.append(&exch);
    // The +: a section of the shown list or its end, or another list (list_ui.rs `add_menu`); a check once it is in.
    let tip = text(h, "addTip");
    if h["inList"] == true {
        b.append(&gtk::Image::builder().icon_name("object-select-symbolic").tooltip_text(tip).margin_start(9).margin_end(9).build());
    } else {
        let add = gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text(tip).css_classes(["flat", "circular"]).build();
        let (u, r, about) = (ui.clone(), ui.clone(), json!({"symbol": symbol}));
        let of = about.clone();
        menus::hang(&add, move || lists::menu_items(&u, "add", &of), move |it| _ = lists::run_item(&r, it["id"].clone(), &about));
        b.append(&add);
    }
    let cmp = gtk::Button::builder().label(crate::w("versus")).tooltip_text(crate::w("compareWithChart")).css_classes(["flat"]).build();
    let (u, about) = (ui.clone(), json!({"symbol": symbol}));
    cmp.connect_clicked(move |_| _ = lists::run_item(&u, json!("compare"), &about));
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
        Matches::new(&results, Value::Null, move |h| row(&u, h), move |v| {
            status.set_text(text(v, "note"));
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
            let q = e.text();
            if crate::env("CHARTIZER_SEARCH").is_some() {
                eprintln!("search: changed to {:?}", q.as_str());
            }
            if q.trim().is_empty() {
                matches.stop();
                pop.popdown();
            } else {
                matches.look(&q);
            }
        });
    }
    // The search is over once the core did what was asked: the field empties (lists.rs `run_item`), and with it the matches.
    let u = ui.clone();
    results.connect_row_activated(move |_, r| _ = lists::run_item(&u, json!("open"), &json!({"symbol": r.widget_name().as_str()})));
    // Enter opens the picked row; with a modifier (the core's shortcuts) it is compared with, or added to the shown list.
    let enter = {
        let (matches, ui) = (matches.clone(), ui.clone());
        move |id: &str| if let Some(s) = matches.choice(&ui.search.text()) { lists::run_item(&ui, json!(id), &json!({"symbol": s})); }
    };
    let e = enter.clone();
    entry.connect_activate(move |_| e("open"));
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, mods| {
        let is = |id: &str| crate::shortcuts::pressed(id, key, mods);
        enter(if is("searchCompare") { "compare" } else if is("searchAdd") { "add" } else { return glib::Propagation::Proceed });
        glib::Propagation::Stop
    });
    entry.add_controller(keys);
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
