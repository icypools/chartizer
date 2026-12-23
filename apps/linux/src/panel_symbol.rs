//! A symbol field with its matches under it (`suggest`): local ones show at once, online ones after a pause; Enter, a
//! click or the arrow keys pick one. A panel's title (Financials, Options, futures curve) opens it to switch the panel
//! in place (PanelSymbolSwitcher): the chart follows, so closing the panel shows the same symbol, and before typing it
//! lists the current watchlist. Compare, the watchlist's + and a portfolio's holdings use it too.

use crate::search::Matches;
use crate::{Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::Value;
use std::rc::Rc;

/// A field for `suggest`.
pub fn entry(hint: &str) -> gtk::SearchEntry {
    gtk::SearchEntry::builder().placeholder_text(hint).search_delay(chartizer_core::list_ui::SEARCH_PAUSE_MS as u32).build()
}

/// The matches of `entry`, to put under it, and what asks for those of a text. `pick` gets the symbol chosen;
/// `shown` runs after each update (are there rows?). `current`: a panel's symbol, for a switcher: marked, with the
/// watchlist listed before typing.
pub fn suggest(state: &Shared, entry: &gtk::SearchEntry, current: Option<&str>, pick: impl Fn(String) + 'static, shown: impl Fn(bool) + 'static) -> (gtk::Box, Rc<Matches>) {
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
    let pick: Rc<dyn Fn(String)> = Rc::new(pick);
    let row = move |h: &Value| {
        let text = |k: &str| crate::widgets::text(h, k);
        let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_top(3).margin_bottom(3).build();
        row.append(&crate::logos::widget(text("symbol"), 18));
        row.append(&gtk::Label::builder().label(text("display")).css_classes(["heading"]).build());
        row.append(&crate::lists::badge(&h["delay"]));
        row.append(&gtk::Label::builder().label(text("name")).css_classes(["dim-label"]).ellipsize(gtk::pango::EllipsizeMode::End).hexpand(true).xalign(0.0).build());
        if text("symbol") == current {
            row.append(&gtk::Image::from_icon_name("object-select-symbolic"));
        }
        gtk::ListBoxRow::builder().child(&row).name(text("symbol")).build()
    };
    let matches = Matches::new(state, &results, true, row, move |v| {
        let any = crate::widgets::list(v, "hits").next().is_some();
        scroll.set_visible(any || listed);
        // The list's name, what a formula is, or why there are no matches.
        let note = crate::widgets::text(v, "note");
        caption.set_text(note);
        caption.set_visible(!note.is_empty());
        shown(any);
    });
    {
        let matches = matches.clone();
        entry.connect_search_changed(move |e| {
            let q = e.text().trim().to_uppercase();
            // Text put in by the app (a saved holding's) asks for nothing.
            if q.is_empty() && !listed {
                matches.clear();
            } else if q.is_empty() || e.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) {
                matches.look(&q);
            }
        });
    }
    {
        let (matches, pick) = (matches.clone(), pick.clone());
        entry.connect_activate(move |e| if let Some(s) = matches.choice(&e.text().trim().to_uppercase()) { pick(s) });
    }
    matches.arrow_keys(entry);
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
    (body, matches)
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
    let (list, matches) = {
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
    body.append(&list);
    pop.connect_show(move |_| {
        entry.set_text("");
        matches.look("");
        entry.grab_focus();
    });
    // Debug hook CHARTIZER_PANEL_SWITCH=1: the switcher opened (CI screenshots).
    if crate::env("CHARTIZER_PANEL_SWITCH").is_some() {
        let b = button.clone();
        crate::ci::after(std::time::Duration::from_millis(3000), move || b.popup());
    }
    button
}
