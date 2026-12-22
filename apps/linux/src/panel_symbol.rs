//! A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher): click it to search for
//! another symbol and switch the panel to it in place. The chart follows, so closing the panel shows the same symbol.
//! Before typing it lists the current watchlist; local matches show at once, online ones after a pause.

use crate::search::{arrow_keys, choice, keep_pick, request};
use crate::{Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The title button: `label` with a chevron; `pick` switches the panel (after the chart has switched).
pub fn switcher(state: &Shared, ui: &Rc<Ui>, symbol: &str, label: &impl IsA<gtk::Widget>, pick: impl Fn(String) + 'static) -> gtk::MenuButton {
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).build();
    inner.append(label);
    inner.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    let entry = gtk::SearchEntry::builder().placeholder_text(crate::w("switchPrompt")).search_delay(chartizer_core::list_ui::SEARCH_PAUSE_MS as u32).build();
    let caption = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).build();
    let results = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).selection_mode(gtk::SelectionMode::Browse).build();
    let scroll = gtk::ScrolledWindow::builder().child(&results).min_content_height(300).min_content_width(360).hscrollbar_policy(gtk::PolicyType::Never).build();
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(10).margin_bottom(10).margin_start(10).margin_end(10).build();
    body.append(&entry);
    body.append(&caption);
    body.append(&scroll);
    let pop = gtk::Popover::builder().child(&body).build();
    let button = gtk::MenuButton::builder().child(&inner).popover(&pop).css_classes(["flat"]).tooltip_text(crate::w("switchSymbol")).build();
    let current = symbol.to_string();
    // The text the list shows the matches of, and the symbol the arrow keys moved to.
    let shown: Rc<RefCell<String>> = Rc::default();
    let moved: Rc<RefCell<Option<String>>> = Rc::default();
    let pick: Rc<dyn Fn(String)> = {
        let (state, ui, pop) = (state.clone(), ui.clone(), pop.clone());
        Rc::new(move |s: String| {
            pop.popdown();
            if state.borrow().s.symbol != s {
                crate::lists::show_symbol(&state, &ui, &s);
            }
            pick(s);
        })
    };
    // The core's rows (list_ui.rs `search_view`): the shown list before typing, then the matches.
    let show: Rc<dyn Fn(&str, Value)> = {
        let (results, shown, caption) = (results.clone(), shown.clone(), caption.clone());
        Rc::new(move |q: &str, v: Value| {
            while let Some(c) = results.first_child() {
                results.remove(&c);
            }
            for h in v["hits"].as_array().into_iter().flatten() {
                let text = |k: &str| h[k].as_str().unwrap_or("");
                let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_top(3).margin_bottom(3).build();
                row.append(&crate::logos::widget(text("symbol"), 18));
                row.append(&gtk::Label::builder().label(text("display")).css_classes(["heading"]).build());
                row.append(&gtk::Label::builder().label(text("name")).css_classes(["dim-label"]).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).xalign(0.0).build());
                if text("symbol") == current {
                    row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                let row = gtk::ListBoxRow::builder().child(&row).name(text("symbol")).build();
                results.append(&row);
            }
            if let Some(r) = results.row_at_index(v["pick"].as_i64().unwrap_or(0) as i32) {
                results.select_row(Some(&r));
            }
            let list = v["caption"].as_str().unwrap_or("");
            caption.set_text(list);
            caption.set_visible(!list.is_empty());
            *shown.borrow_mut() = q.to_string();
        })
    };
    let token = Rc::new(Cell::new(0u64));
    let look: Rc<dyn Fn(String)> = {
        let (state, moved) = (state.clone(), moved.clone());
        Rc::new(move |q: String| {
            token.set(token.get() + 1);
            *moved.borrow_mut() = None;
            show(&q, chartizer_ffi::call(&request(&state, json!({"q": q, "panel": true}))));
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
        entry.connect_search_changed(move |e| look(e.text().trim().to_uppercase()));
    }
    {
        let (state, pick, results) = (state.clone(), pick.clone(), results.clone());
        entry.connect_activate(move |e| {
            let q = e.text().trim().to_uppercase();
            let picked = results.selected_row().filter(|_| *shown.borrow() == q).map(|r| r.widget_name().to_string());
            if let Some(s) = choice(&state, &q, picked) {
                pick(s);
            }
        });
    }
    arrow_keys(&entry, &results, &moved);
    results.connect_row_activated(move |_, r| pick(r.widget_name().to_string()));
    {
        let entry = entry.clone();
        pop.connect_show(move |_| {
            entry.set_text("");
            look(String::new());
            entry.grab_focus();
        });
    }
    // Debug hook CHARTIZER_PANEL_SWITCH=1: the switcher opened (CI screenshots).
    if crate::env("CHARTIZER_PANEL_SWITCH").is_some() {
        let b = button.clone();
        crate::ci::after(std::time::Duration::from_millis(3000), move || b.popup());
    }
    button
}
