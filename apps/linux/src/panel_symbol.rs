//! A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher): click it to search for
//! another symbol and switch the panel to it in place. The chart follows, so closing the panel shows the same symbol.
//! Before typing it lists the current watchlist; local matches show at once, online ones after a pause.

use crate::{Shared, Ui};
use adw::prelude::*;
use chartizer_core::search::SearchHit;
use chartizer_core::symbols::display;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The title button: `label` with a chevron; `pick` switches the panel (after the chart has switched).
pub fn switcher(state: &Shared, ui: &Rc<Ui>, symbol: &str, label: &impl IsA<gtk::Widget>, pick: impl Fn(String) + 'static) -> gtk::MenuButton {
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).build();
    inner.append(label);
    inner.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    let entry = gtk::SearchEntry::builder().placeholder_text(crate::w("switchPrompt")).build();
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
    let hits: Rc<RefCell<Vec<SearchHit>>> = Rc::default();
    let pick: Rc<dyn Fn(String)> = {
        let (state, ui, pop) = (state.clone(), ui.clone(), pop.clone());
        Rc::new(move |s: String| {
            pop.popdown();
            let s = s.to_uppercase();
            if state.borrow().s.symbol != s {
                state.borrow_mut().s.symbol = s.clone();
                crate::load(&state, &ui);
            }
            pick(s);
        })
    };
    let show: Rc<dyn Fn(Vec<SearchHit>)> = {
        let (results, hits, current) = (results.clone(), hits.clone(), current.clone());
        Rc::new(move |list: Vec<SearchHit>| {
            while let Some(c) = results.first_child() {
                results.remove(&c);
            }
            for h in &list {
                let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_top(3).margin_bottom(3).build();
                row.append(&crate::logos::widget(&h.symbol, 18));
                row.append(&gtk::Label::builder().label(display(&h.symbol)).css_classes(["heading"]).build());
                row.append(&gtk::Label::builder().label(&h.name).css_classes(["dim-label"]).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).xalign(0.0).build());
                if h.symbol == current {
                    row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                results.append(&row);
            }
            if let Some(first) = results.row_at_index(0) {
                results.select_row(Some(&first));
            }
            *hits.borrow_mut() = list;
        })
    };
    let watchlist = {
        let state = state.clone();
        move || -> (String, Vec<SearchHit>) {
            let st = state.borrow();
            let w = st.lists.current();
            (
                w.name.clone(),
                w.symbols.iter().filter(|s| !s.starts_with("###")).map(|s| SearchHit { symbol: s.clone(), name: chartizer_core::names::describe(s, chartizer_core::names::now()).map(|d| d.0).unwrap_or_default(), exchange: String::new(), kind: String::new() }).collect(),
            )
        }
    };
    let token = Rc::new(Cell::new(0u64));
    {
        let (state, show, caption, token, watchlist) = (state.clone(), show.clone(), caption.clone(), token.clone(), watchlist.clone());
        entry.connect_search_changed(move |e| {
            let q = e.text().trim().to_uppercase();
            token.set(token.get() + 1);
            if q.is_empty() {
                let (name, list) = watchlist();
                caption.set_text(&name);
                caption.set_visible(true);
                show(list);
                return;
            }
            caption.set_visible(false);
            let wl: Vec<String> = state.borrow().lists.watchlists.iter().flat_map(|w| w.symbols.iter().cloned()).collect();
            show(chartizer_data::search(&q, &wl, false));
            let (show, token, t) = (show.clone(), token.clone(), token.get());
            glib::spawn_future_local(async move {
                glib::timeout_future(std::time::Duration::from_millis(150)).await;
                if token.get() != t {
                    return;
                }
                let r = crate::ci::blocking(move || chartizer_data::search(&q, &wl, true)).await;
                if let (true, Ok(list)) = (token.get() == t, r) {
                    show(list);
                }
            });
        });
    }
    {
        let (pick, hits, results) = (pick.clone(), hits.clone(), results.clone());
        entry.connect_activate(move |e| {
            let sel = results.selected_row().map(|r| r.index() as usize);
            let s = sel.and_then(|i| hits.borrow().get(i).map(|h| h.symbol.clone())).unwrap_or_else(|| e.text().trim().to_string());
            if !s.is_empty() {
                pick(s);
            }
        });
    }
    {
        let results2 = results.clone();
        let key = gtk::EventControllerKey::new();
        key.connect_key_pressed(move |_, k, _, _| {
            let i = results2.selected_row().map(|r| r.index()).unwrap_or(0);
            let next = match k {
                gtk::gdk::Key::Down => i + 1,
                gtk::gdk::Key::Up => (i - 1).max(0),
                _ => return glib::Propagation::Proceed,
            };
            if let Some(r) = results2.row_at_index(next) {
                results2.select_row(Some(&r));
            }
            glib::Propagation::Stop
        });
        entry.add_controller(key);
    }
    {
        let (pick, hits) = (pick.clone(), hits.clone());
        results.connect_row_activated(move |_, r| {
            if let Some(h) = hits.borrow().get(r.index() as usize).cloned() {
                pick(h.symbol);
            }
        });
    }
    {
        let (entry, caption, show) = (entry.clone(), caption.clone(), show.clone());
        pop.connect_show(move |_| {
            entry.set_text("");
            let (name, list) = watchlist();
            caption.set_text(&name);
            caption.set_visible(true);
            show(list);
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
