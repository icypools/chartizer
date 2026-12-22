//! Several windows and window tabs (File ▸ New Window / New Tab on the Mac: Ctrl+N, Ctrl+T and the main menu here,
//! and the AI's new_window / new_tab). Each tab has its own chart (or grid of charts), starting as a copy of the one
//! it was opened from; a window's tabs are an AdwTabView with a tab bar from two tabs. The watchlists, prefs.json
//! and the quote stream are shared: an edit in one tab shows in the others. The windows still open when the app
//! quits come back with their tabs (grid.json, core saved_windows.rs). AI control, the undo shortcuts and the keyboard
//! shortcuts follow the tab in front. Tabs and windows are numbered together, in the order they opened.

use crate::{Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static WINDOWS: RefCell<Vec<(Shared, Rc<Ui>)>> = const { RefCell::new(Vec::new()) };
}

/// A tab's key (its state's address), for per-tab tables.
pub fn key(state: &Shared) -> usize {
    Rc::as_ptr(state) as usize
}

/// Every open tab, in the order they were opened (window numbers for AI control are 1-based in this order).
pub fn all() -> Vec<(Shared, Rc<Ui>)> {
    WINDOWS.with(|w| w.borrow().clone())
}

/// The tabs other than this one.
pub fn others(state: &Shared) -> Vec<(Shared, Rc<Ui>)> {
    all().into_iter().filter(|(s, _)| !Rc::ptr_eq(s, state)).collect()
}

/// Window number (1-based) of a state.
pub fn number(state: &Shared) -> usize {
    all().iter().position(|(s, _)| Rc::ptr_eq(s, state)).map(|i| i + 1).unwrap_or(1)
}

/// A tab by number.
pub fn get(n: usize) -> Option<(Shared, Rc<Ui>)> {
    all().get(n.checked_sub(1)?).cloned()
}

/// The tab shown in a window.
fn shown_in(tabs: &adw::TabView) -> Option<(Shared, Rc<Ui>)> {
    let child = tabs.selected_page()?.child();
    all().into_iter().find(|(_, u)| u.root.upcast_ref::<gtk::Widget>() == &child)
}

/// The tabs of one window, in tab-bar order.
pub fn tabs_of(ui: &Ui) -> Vec<(Shared, Rc<Ui>)> {
    let pages = ui.tabs.pages();
    let mut v = vec![];
    for i in 0..pages.n_items() {
        if let Some(p) = pages.item(i).and_downcast::<adw::TabPage>() {
            if let Some(t) = all().into_iter().find(|(_, u)| u.root.upcast_ref::<gtk::Widget>() == &p.child()) {
                v.push(t);
            }
        }
    }
    v
}

/// Forgets the tabs that are `gone`, and their live prices.
fn forget(gone: impl Fn(&Rc<Ui>) -> bool) {
    WINDOWS.with(|w| {
        w.borrow_mut().retain(|(s, u)| {
            let closed = gone(u);
            if closed {
                chartizer_ffi::call(&serde_json::json!({"fn": "streamClose", "window": key(s).to_string()}));
            }
            !closed
        })
    });
}

/// Whether this tab is the one its window shows.
pub fn is_shown(ui: &Ui) -> bool {
    ui.tabs.selected_page().is_some_and(|p| p.child() == *ui.root.upcast_ref::<gtk::Widget>())
}

/// The tab in front follows AI control and the undo shortcuts; only the shown tab's keyboard shortcuts are live.
pub fn focus(state: &Shared, ui: &Rc<Ui>) {
    crate::control::set_ctx(state, ui);
    crate::undo::set_app(state, ui);
}

fn sync_shortcuts(tabs: &adw::TabView) {
    let shown = shown_in(tabs);
    for (s, u) in all() {
        if u.tabs == *tabs {
            let on = shown.as_ref().is_some_and(|(s2, _)| Rc::ptr_eq(s2, &s));
            u.shortcuts.set_scope(if on { gtk::ShortcutScope::Global } else { gtk::ShortcutScope::Local });
        }
    }
}

/// A new tab is registered: it is in front. The first tab of a window wires the window: the tab shown follows
/// selection and focus; closing the last tab closes the window.
pub fn add(state: &Shared, ui: &Rc<Ui>) {
    WINDOWS.with(|w| w.borrow_mut().push((state.clone(), ui.clone())));
    if ui.tabs.n_pages() == 1 {
        let tabs = ui.tabs.clone();
        ui.tabs.connect_selected_page_notify(move |t| {
            sync_shortcuts(t);
            if let Some((s, u)) = shown_in(t) {
                focus(&s, &u);
            }
            // Only the tab shown streams.
            for (s, u) in all().into_iter().filter(|(_, u)| u.tabs == *t) {
                crate::lists::stream_set(&s, &u);
            }
        });
        ui.window.connect_is_active_notify(move |w| {
            if w.is_active() {
                if let Some((s, u)) = shown_in(&tabs) {
                    focus(&s, &u);
                }
            }
        });
        ui.tabs.connect_close_page(|t, page| {
            let child = page.child();
            forget(|u| u.root.upcast_ref::<gtk::Widget>() == &child);
            if t.n_pages() <= 1 {
                if let Some(w) = t.root().and_downcast::<gtk::Window>() {
                    glib::idle_add_local_once(move || w.close());
                }
            }
            refocus();
            glib::Propagation::Proceed
        });
        ui.tabs.connect_page_reordered(|_, _, _| crate::grid::save_windows());
        let tabs = ui.tabs.clone();
        ui.window.connect_close_request(move |_| {
            forget(|u| u.tabs == tabs);
            refocus();
            glib::Propagation::Proceed
        });
    }
    sync_shortcuts(&ui.tabs);
    focus(state, ui);
    // (The first tab's own grid is saved once it is restored.)
    if all().len() > 1 {
        crate::grid::save_windows();
    }
}

/// After a close: the first tab left takes AI control, and is the one chart.json keeps.
fn refocus() {
    if let Some((s, u)) = all().first() {
        focus(s, u);
        crate::settings::save(s);
    }
}

fn app() -> adw::Application {
    all().first().and_then(|(_, u)| u.window.application()).and_downcast::<adw::Application>().expect("app")
}

/// A window opened from this tab: the same chart, its own from now on.
pub fn open(state: &Shared) -> (Shared, Rc<Ui>) {
    crate::build_window(&app(), Some(state))
}

/// A tab opened next to this one, in its window.
pub fn open_tab(state: &Shared, ui: &Rc<Ui>) -> (Shared, Rc<Ui>) {
    let (s, u) = crate::build_tab(&app(), Some(state), Some(ui));
    select(&u);
    (s, u)
}

/// Shows a tab and brings its window to the front.
pub fn select(ui: &Rc<Ui>) {
    ui.tabs.set_selected_page(&ui.page());
    ui.window.present();
}

/// Closes a tab (its window when it is the last one).
pub fn close(ui: &Rc<Ui>) {
    // Gone from the list at once (the window itself may close a moment later).
    forget(|u| Rc::ptr_eq(u, ui));
    refocus();
    if ui.tabs.n_pages() > 1 {
        ui.tabs.close_page(&ui.page());
    } else {
        ui.window.close();
    }
}

/// The saved layouts changed in one tab: the others have them too (they share the one file, and would write theirs over
/// it at their next edit).
pub fn layouts_changed(from: &Shared) {
    for (s, _) in others(from) {
        let f = from.borrow().grid.layouts.clone();
        s.borrow_mut().grid.layouts = f;
    }
}

/// The watchlists changed in one tab: the others show them too.
pub fn lists_changed(from: &Shared) {
    for (s, u) in others(from) {
        // At once: an undo step may be measured before they are drawn.
        let f = from.borrow().lists.clone();
        s.borrow_mut().lists = f;
        glib::idle_add_local_once(move || {
            crate::fill_list(&s, &u);
            crate::lists::rebuild_menu(&s, &u);
            crate::lists::rebuild_tabs(&s, &u);
            crate::lists::stream_set(&s, &u);
        });
    }
}
