//! A symbol field with its matches under it (`suggest`): local ones show at once, online ones after a pause; Enter, a
//! click or the arrow keys pick one. A panel's title (Financials, Options, futures curve) opens it to switch the panel
//! in place (PanelSymbolSwitcher): the chart follows, so closing the panel shows the same symbol, and before typing it
//! lists the current watchlist. Compare, the watchlist's + and a portfolio's holdings use it too.

use crate::search::{arrow_keys, choice, keep_pick, request};
use crate::{Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A field for `suggest`.
pub fn entry(hint: &str) -> gtk::SearchEntry {
    gtk::SearchEntry::builder().placeholder_text(hint).search_delay(chartizer_core::list_ui::SEARCH_PAUSE_MS as u32).build()
}

/// The matches of `entry`, to put under it, and the call that shows those of a text. `pick` gets the symbol chosen;
/// `shown` runs after each update (are there rows?). `current`: a panel's symbol, for a switcher: marked, with the
/// watchlist listed before typing.
pub fn suggest(state: &Shared, entry: &gtk::SearchEntry, current: Option<&str>, pick: impl Fn(String) + 'static, shown: impl Fn(bool) + 'static) -> (gtk::Box, Rc<dyn Fn(String)>) {
    let listed = current.is_some();
    let current = current.unwrap_or("").to_string();
    let caption = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).wrap(true).max_width_chars(36).visible(false).build();
    let results = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::Browse).build();
    let scroll = gtk::ScrolledWindow::builder().child(&results).min_content_width(if listed { 360 } else { 300 }).hscrollbar_policy(gtk::PolicyType::Never).build();
    if listed {
        scroll.set_min_content_height(300);
    } else {
        scroll.set_max_content_height(220);
        scroll.set_propagate_natural_height(true);
        scroll.set_visible(false);
        // A click on a match leaves the focus in the field.
        scroll.set_can_focus(false);
    }
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    body.append(&caption);
    body.append(&scroll);
    // The text the list shows the matches of, and the symbol the arrow keys moved to.
    let query: Rc<RefCell<String>> = Rc::default();
    let moved: Rc<RefCell<Option<String>>> = Rc::default();
    let pick: Rc<dyn Fn(String)> = Rc::new(pick);
    // The core's rows (list_ui.rs `search_view`).
    let show: Rc<dyn Fn(&str, Value)> = {
        let (results, query) = (results.clone(), query.clone());
        Rc::new(move |q: &str, v: Value| {
            results.remove_all();
            for h in v["hits"].as_array().into_iter().flatten() {
                let text = |k: &str| h[k].as_str().unwrap_or("");
                let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_top(3).margin_bottom(3).build();
                row.append(&crate::logos::widget(text("symbol"), 18));
                row.append(&gtk::Label::builder().label(text("display")).css_classes(["heading"]).build());
                row.append(&crate::lists::badge(&h["delay"]));
                row.append(&gtk::Label::builder().label(text("name")).css_classes(["dim-label"]).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).xalign(0.0).build());
                if text("symbol") == current {
                    row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                results.append(&gtk::ListBoxRow::builder().child(&row).name(text("symbol")).build());
            }
            if let Some(r) = results.row_at_index(v["pick"].as_i64().unwrap_or(0) as i32) {
                results.select_row(Some(&r));
            }
            let any = results.first_child().is_some();
            scroll.set_visible(any || listed);
            // The list's name, what a formula is, or why there are no matches.
            let said = v["formula"]["hint"].as_str().or(if any { v["caption"].as_str() } else { v["status"].as_str() }).unwrap_or("");
            caption.set_text(said);
            caption.set_visible(!said.is_empty());
            *query.borrow_mut() = q.to_string();
            shown(any);
        })
    };
    let token = Rc::new(Cell::new(0u64));
    let look: Rc<dyn Fn(String)> = {
        let (state, moved) = (state.clone(), moved.clone());
        Rc::new(move |q: String| {
            token.set(token.get() + 1);
            *moved.borrow_mut() = None;
            if q.is_empty() && !listed {
                return show(&q, Value::Null);
            }
            show(&q, chartizer_ffi::call(&request(&state, json!({"q": q, "panel": listed}))));
            if q.is_empty() {
                return;
            }
            let (state, show, token, moved, t) = (state.clone(), show.clone(), token.clone(), moved.clone(), token.get());
            glib::spawn_future_local(async move {
                let ask = request(&state, json!({"q": q, "online": true}));
                let r = crate::ci::blocking(move || chartizer_ffi::call(&ask)).await;
                if let (true, Ok(mut v)) = (token.get() == t, r) {
                    keep_pick(&mut v, &moved);
                    show(&q, v);
                }
            });
        })
    };
    {
        let look = look.clone();
        entry.connect_search_changed(move |e| {
            let q = e.text().trim().to_uppercase();
            // Text put in by the app (a saved holding's) asks for nothing.
            if q.is_empty() || e.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) {
                look(q);
            }
        });
    }
    {
        let (state, pick, results) = (state.clone(), pick.clone(), results.clone());
        entry.connect_activate(move |e| {
            let q = e.text().trim().to_uppercase();
            let picked = results.selected_row().filter(|_| *query.borrow() == q).map(|r| r.widget_name().to_string());
            if let Some(s) = choice(&state, &q, picked) {
                pick(s);
            }
        });
    }
    arrow_keys(entry, &results, &moved);
    results.connect_row_activated(move |_, r| {
        // After the click: the pick may empty the list.
        let (pick, s) = (pick.clone(), r.widget_name().to_string());
        glib::idle_add_local_once(move || pick(s));
    });
    entry.connect_stop_search(|e| {
        if let Some(p) = e.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
            p.popdown();
        }
    });
    (body, look)
}

/// The title button: `label` with a chevron; `pick` switches the panel (after the chart has switched).
pub fn switcher(state: &Shared, ui: &Rc<Ui>, symbol: &str, label: &impl IsA<gtk::Widget>, pick: impl Fn(String) + 'static) -> gtk::MenuButton {
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).build();
    inner.append(label);
    inner.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    let entry = entry(crate::w("switchPrompt"));
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(10).margin_bottom(10).margin_start(10).margin_end(10).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let button = gtk::MenuButton::builder().child(&inner).popover(&pop).css_classes(["flat"]).tooltip_text(crate::w("switchSymbol")).build();
    let (matches, look) = {
        let (state2, ui, pop) = (state.clone(), ui.clone(), pop.clone());
        let pick = move |s: String| {
            pop.popdown();
            if state2.borrow().s.symbol != s {
                crate::lists::show_symbol(&state2, &ui, &s);
            }
            pick(s);
        };
        suggest(state, &entry, Some(symbol), pick, |_| ())
    };
    body.append(&entry);
    body.append(&matches);
    pop.connect_show(move |_| {
        entry.set_text("");
        look(String::new());
        entry.grab_focus();
    });
    // Debug hook CHARTIZER_PANEL_SWITCH=1: the switcher opened (CI screenshots).
    if crate::env("CHARTIZER_PANEL_SWITCH").is_some() {
        let b = button.clone();
        crate::ci::after(std::time::Duration::from_millis(3000), move || b.popup());
    }
    button
}
