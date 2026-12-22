//! Symbol search under the header's field (Store.searchSymbols): built-in instruments and the watchlists at once,
//! then Yahoo's search of every instrument type. Each hit opens the chart, or adds to the watchlist or compares.

use crate::{compare, lists, Shared, Ui};
use adw::prelude::*;
use chartizer_core::list_ui;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The call for what a search shows (the core's list_ui.rs `search_view`): `v` holds `q`, `panel` and `online` (then it
/// blocks on the network).
pub fn request(state: &Shared, v: Value) -> Value {
    let mut q = v;
    q["fn"] = json!("searchView");
    q["platform"] = json!("linux");
    q["file"] = json!(state.borrow().lists.to_json());
    q
}

/// The symbol Enter opens: `picked` is the selected row's, when the list shows what is typed.
pub fn choice(state: &Shared, q: &str, picked: Option<String>) -> Option<String> {
    let file = state.borrow().lists.to_json();
    chartizer_ffi::call(&json!({"fn": "searchChoice", "q": q, "picked": picked, "file": file}))["symbol"].as_str().map(String::from)
}

/// The row the arrow keys moved to while `v` was asked for stays picked.
pub fn keep_pick(v: &mut Value, moved: &Rc<RefCell<Option<String>>>) {
    let symbols: Vec<&str> = v["hits"].as_array().into_iter().flatten().filter_map(|h| h["symbol"].as_str()).collect();
    let at = chartizer_core::search::pick_after_update(moved.borrow().as_deref(), &symbols);
    v["pick"] = json!(at);
}

/// ↑ / ↓ in `entry` move the selection of `results` without leaving the field; `moved` keeps the symbol they moved to.
pub fn arrow_keys(entry: &gtk::SearchEntry, results: &gtk::ListBox, moved: &Rc<RefCell<Option<String>>>) {
    let keys = gtk::EventControllerKey::new();
    let (results, moved) = (results.clone(), moved.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let i = results.selected_row().map(|r| r.index()).unwrap_or(-1) + step;
        if let Some(r) = results.row_at_index(i.max(0)) {
            results.select_row(Some(&r));
            *moved.borrow_mut() = Some(r.widget_name().to_string());
        }
        glib::Propagation::Stop
    });
    entry.add_controller(keys);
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
    // The text the list shows the matches of.
    let shown: Rc<RefCell<String>> = Rc::default();
    let token = Rc::new(Cell::new(0u64));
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
    // The symbol the arrow keys moved the pick to for the query being typed (None: Enter opens the top row).
    let moved: Rc<RefCell<Option<String>>> = Rc::default();
    let show: Rc<dyn Fn(&str, Value)> = {
        let (state, ui, results, pop, shown, status) = (state.clone(), ui.clone(), results.clone(), pop.clone(), shown.clone(), status.clone());
        Rc::new(move |q: &str, v: Value| {
            while let Some(c) = results.first_child() {
                results.remove(&c);
            }
            for h in v["hits"].as_array().into_iter().flatten() {
                results.append(&row(&state, &ui, h));
            }
            // The top row, unless the arrows moved the pick for this query.
            if let Some(r) = results.row_at_index(v["pick"].as_i64().unwrap_or(0) as i32) {
                results.select_row(Some(&r));
            }
            status.set_text(v["formula"]["hint"].as_str().or(v["status"].as_str()).unwrap_or(""));
            *shown.borrow_mut() = q.to_string();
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
                eprintln!("search: {} hits, popover visible {}", v["hits"].as_array().map_or(0, Vec::len), pop.is_visible());
            }
        })
    };
    {
        let (state, show, token, pop, moved) = (state.clone(), show.clone(), token.clone(), pop.clone(), moved.clone());
        entry.connect_search_changed(move |e| {
            let q = e.text().trim().to_string();
            *moved.borrow_mut() = None;
            if crate::env("CHARTIZER_SEARCH").is_some() {
                eprintln!("search: changed to {q:?}");
            }
            token.set(token.get() + 1);
            if q.is_empty() {
                pop.popdown();
                return;
            }
            show(&q, chartizer_ffi::call(&request(&state, json!({"q": q}))));
            let (state, show, token, moved, t) = (state.clone(), show.clone(), token.clone(), moved.clone(), token.get());
            glib::spawn_future_local(async move {
                let ask = request(&state, json!({"q": q, "online": true}));
                let r = crate::ci::blocking(move || chartizer_ffi::call(&ask)).await;
                if let (true, Ok(mut v)) = (token.get() == t, r) {
                    keep_pick(&mut v, &moved);
                    show(&q, v);
                }
            });
        });
    }
    let open: Rc<dyn Fn(String)> = {
        let (state, ui, pop, token) = (state.clone(), ui.clone(), pop.clone(), token.clone());
        Rc::new(move |s: String| {
            token.set(token.get() + 1);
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
        let (state, results, entry) = (state.clone(), results.clone(), entry.downgrade());
        Rc::new(move || {
            let q = entry.upgrade()?.text().trim().to_string();
            let picked = results.selected_row().filter(|_| *shown.borrow() == q).map(|r| r.widget_name().to_string());
            choice(&state, &q, picked).filter(|_| !q.is_empty())
        })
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
                let id = if compare { "compare".to_string() } else { format!("add:{}|", state.borrow().lists.current().id) };
                lists::run_item(&state, &ui, json!({"id": id, "symbol": s}));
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
    arrow_keys(entry, &results, &moved);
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
        let (pop, token, ui, entry) = (pop.clone(), token.clone(), ui.clone(), entry.clone());
        focus.connect_leave(move |_| {
            // Leaving for one of the popover's own buttons keeps it: those close it themselves.
            let (pop, token, t, ui, entry) = (pop.clone(), token.clone(), token.get(), ui.clone(), entry.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                if token.get() == t && !pop.has_focus() && pop.focus_child().is_none() {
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
