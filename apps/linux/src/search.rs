//! Symbol search under the header's field (Store.searchSymbols): built-in instruments and the watchlists at once,
//! then Yahoo's search of every instrument type. Each hit opens the chart, or adds to the watchlist or compares.

use crate::{compare, lists, load, Shared, Ui};
use adw::prelude::*;
use chartizer_core::search::SearchHit;
use gtk::glib;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn watchlist_symbols(state: &Shared) -> Vec<String> {
    let st = state.borrow();
    let mut v: Vec<String> = st.lists.watchlists.iter().flat_map(|w| w.symbols.iter().cloned()).collect();
    v.dedup();
    v
}

fn row(state: &Shared, ui: &Rc<Ui>, h: &SearchHit, pop: &gtk::Popover, entry: &gtk::SearchEntry) -> gtk::ListBoxRow {
    let display = chartizer_core::symbols::display(&h.symbol);
    let sym = gtk::Label::builder().label(&display).xalign(0.0).css_classes(["heading"]).width_chars(10).build();
    let name = gtk::Label::builder().label(&h.name).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).width_chars(26).max_width_chars(34).build();
    let exch = gtk::Label::builder()
        .label(if h.kind.is_empty() { h.exchange.clone() } else { format!("{} · {}", h.exchange, h.kind) })
        .css_classes(["dim-label", "caption"])
        .build();
    let in_list = state.borrow().lists.current().symbols.contains(&h.symbol.to_uppercase());
    let add = gtk::Button::builder()
        .icon_name(if in_list { "object-select-symbolic" } else { "list-add-symbolic" })
        .tooltip_text(if in_list { "In the watchlist" } else { "Add to the watchlist" })
        .sensitive(!in_list)
        .css_classes(["flat", "circular"])
        .build();
    let cmp = gtk::Button::builder().label("vs").tooltip_text("Compare with the chart").css_classes(["flat"]).build();
    {
        let (state, ui, s, pop) = (state.clone(), ui.clone(), h.symbol.clone(), pop.clone());
        add.connect_clicked(move |b| {
            lists::edit(&state, &ui, json!({"op":"add","symbol":s}));
            b.set_icon_name("object-select-symbolic");
            b.set_sensitive(false);
            let _ = &pop;
        });
    }
    {
        let (state, ui, s, pop, entry) = (state.clone(), ui.clone(), h.symbol.clone(), pop.clone(), entry.clone());
        cmp.connect_clicked(move |_| {
            compare::add(&state, &ui, &s);
            pop.popdown();
            entry.set_text("");
        });
    }
    let b = gtk::Box::builder().spacing(10).margin_top(4).margin_bottom(4).margin_start(6).margin_end(4).build();
    b.append(&sym);
    b.append(&name);
    b.append(&exch);
    b.append(&add);
    b.append(&cmp);
    let r = gtk::ListBoxRow::builder().child(&b).build();
    r.set_widget_name(&h.symbol);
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
    let hits: Rc<RefCell<Vec<SearchHit>>> = Rc::default();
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
    let moved: Rc<std::cell::RefCell<Option<String>>> = Rc::new(std::cell::RefCell::new(None));
    let show: Rc<dyn Fn(Vec<SearchHit>, bool)> = {
        let (state, ui, results, pop, entry, hits, status, moved) = (state.clone(), ui.clone(), results.clone(), pop.clone(), entry.clone(), hits.clone(), status.clone(), moved.clone());
        Rc::new(move |list: Vec<SearchHit>, done: bool| {
            while let Some(c) = results.first_child() {
                results.remove(&c);
            }
            for h in &list {
                results.append(&row(&state, &ui, h, &pop, &entry));
            }
            // The top row, unless the arrows moved the pick for this query (search.rs `pick_after_update`).
            let syms: Vec<&str> = list.iter().map(|h| h.symbol.as_str()).collect();
            let at = chartizer_core::search::pick_after_update(moved.borrow().as_deref(), &syms);
            if let Some(r) = results.row_at_index(at as i32) {
                results.select_row(Some(&r));
            }
            status.set_text(match (list.is_empty(), done) {
                (_, false) => "Searching…",
                (true, true) => "No matches. Enter charts the text as typed (formulas too: AAPL/MSFT).",
                (false, true) => "Enter opens the selected one · ↑↓ to move",
            });
            *hits.borrow_mut() = list;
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
                eprintln!("search: {} hits, done {done}, popover visible {}", hits.borrow().len(), pop.is_visible());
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
            let wl = watchlist_symbols(&state);
            show(chartizer_data::search(&q, &wl, false), false);
            let (show, token, t) = (show.clone(), token.clone(), token.get());
            glib::spawn_future_local(async move {
                let r = crate::ci::blocking(move || chartizer_data::search(&q, &wl, true)).await;
                if token.get() == t {
                    if let Ok(list) = r {
                        show(list, true);
                    }
                }
            });
        });
    }
    let open: Rc<dyn Fn(String)> = {
        let (state, ui, pop, entry, token) = (state.clone(), ui.clone(), pop.clone(), entry.clone(), token.clone());
        Rc::new(move |s: String| {
            token.set(token.get() + 1);
            pop.popdown();
            entry.set_text("");
            crate::toolbar::search_done(&ui);
            state.borrow_mut().s.symbol = s.to_uppercase();
            load(&state, &ui);
        })
    };
    {
        let open = open.clone();
        results.connect_row_activated(move |_, r| open(r.widget_name().to_string()));
    }
    {
        let (open, results) = (open.clone(), results.clone());
        entry.connect_activate(move |e| {
            let typed = e.text().trim().to_string();
            if typed.is_empty() {
                return;
            }
            match results.selected_row() {
                Some(r) if !r.widget_name().is_empty() => open(r.widget_name().to_string()),
                _ => open(typed),
            }
        });
    }
    // ↑ / ↓ move the selection without leaving the field.
    let keys = gtk::EventControllerKey::new();
    {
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
                *moved.borrow_mut() = Some(r.widget_name().to_string()).filter(|n| !n.is_empty());
            }
            glib::Propagation::Stop
        });
    }
    entry.add_controller(keys);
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
