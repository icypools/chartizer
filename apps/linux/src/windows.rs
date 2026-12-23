//! The app's windows and their tabs. The core has them (chartizer-ffi windows.rs: which are open, their charts, their size,
//! which share a tab strip and which tab is in front); each is a page of an AdwTabView here, those of a group in one
//! native window with a tab bar from two tabs (`arrange`).

use crate::Ui;
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    /// The open tabs, in the core's order (AI control's window numbers).
    static OPEN: RefCell<Vec<Rc<Ui>>> = const { RefCell::new(Vec::new()) };
    /// The tab last in front.
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
    /// The pages move by the core's word: it isn't told of it.
    static ARRANGING: Cell<bool> = const { Cell::new(false) };
}

pub fn all() -> Vec<Rc<Ui>> {
    OPEN.with_borrow(|w| w.clone())
}

pub fn find(id: &str) -> Option<Rc<Ui>> {
    OPEN.with_borrow(|w| w.iter().find(|u| u.id == id).cloned())
}

/// The tab in front, or last there.
pub fn front() -> Option<Rc<Ui>> {
    LAST.with_borrow(|id| find(id)).or_else(|| all().first().cloned())
}

/// The native windows as the core has them now: a new tab opens, a closed one goes, each window shows the tab in front.
pub fn arrange(open: &[Value]) {
    let id = |o: &Value| o["id"].as_str().unwrap_or("").to_string();
    let was = ARRANGING.replace(true);
    for gone in all().into_iter().filter(|u| open.iter().all(|o| id(o) != u.id)) {
        forget(&gone);
        if gone.tabs.n_pages() > 1 { gone.tabs.close_page(&gone.page()) } else { gone.window.close() }
    }
    for o in open {
        let group = o["tabGroup"].as_str().map(String::from);
        let ui = find(&id(o)).unwrap_or_else(|| {
            let beside = all().into_iter().find(|u| group.is_some() && *u.group.borrow() == group);
            let ui = crate::build_tab(&id(o), beside.as_ref());
            if beside.is_none() {
                wire(&ui);
            }
            OPEN.with_borrow_mut(|w| w.push(ui.clone()));
            ui
        });
        ui.group.replace(group);
    }
    OPEN.set(open.iter().filter_map(|o| find(&id(o))).collect());
    for o in open {
        let Some(ui) = find(&id(o)) else { continue };
        let place = all().iter().filter(|u| u.tabs == ui.tabs).position(|u| Rc::ptr_eq(u, &ui)).unwrap_or(0) as i32;
        if ui.tabs.page_position(&ui.page()) != place {
            ui.tabs.reorder_page(&ui.page(), place);
        }
        let comes = o["tabShown"] != false && !is_shown(&ui);
        if comes {
            ui.tabs.set_selected_page(&ui.page());
        }
        if comes || !ui.window.is_visible() {
            ui.window.present();
        }
        follow_shown(&ui.tabs);
    }
    ARRANGING.set(was);
}

fn forget(ui: &Rc<Ui>) {
    OPEN.with_borrow_mut(|w| w.retain(|u| !Rc::ptr_eq(u, ui)));
}

/// The tabs of a native window, in the strip's order.
fn tabs_of(tabs: &adw::TabView) -> Vec<Rc<Ui>> {
    (0..tabs.n_pages()).filter_map(|k| of(&tabs.nth_page(k))).collect()
}

fn of(page: &adw::TabPage) -> Option<Rc<Ui>> {
    let child = page.child();
    all().into_iter().find(|u| u.root.upcast_ref::<gtk::Widget>() == &child)
}

/// Whether this tab is the one its window shows.
pub fn is_shown(ui: &Ui) -> bool {
    ui.tabs.selected_page().is_some_and(|p| p.child() == *ui.root.upcast_ref::<gtk::Widget>())
}

/// What only the app knows of a tab, told to the core.
fn place(ui: &Ui, mut v: Value) {
    v["fn"] = json!("windowPlace");
    ui.here(v);
}

/// Which tab of a window is on the screen and in front; only its keyboard shortcuts are live.
fn follow_shown(tabs: &adw::TabView) {
    for ui in tabs_of(tabs) {
        let shown = is_shown(&ui);
        ui.shortcuts.set_scope(if shown { gtk::ShortcutScope::Global } else { gtk::ShortcutScope::Local });
        let front = shown && ui.window.is_active();
        if front {
            LAST.with_borrow_mut(|l| *l = ui.id.clone());
        }
        let now = (front, shown && !ui.window.is_suspended());
        if ui.seen.replace(Some(now)) != Some(now) {
            place(&ui, json!({"front": now.0, "visible": now.1}));
        }
    }
}

/// A native window tells the core what the person does with it and its tabs.
fn wire(ui: &Rc<Ui>) {
    let (tabs, window) = (&ui.tabs, &ui.window);
    tabs.connect_selected_page_notify(|t| {
        follow_shown(t);
        if let Some(ui) = t.selected_page().and_then(|p| of(&p)).filter(|_| !ARRANGING.get()) {
            ui.here(json!({"fn": "windowShow"}));
        }
    });
    tabs.connect_page_reordered(|t, _, _| {
        if let (Some(ui), false) = (tabs_of(t).first(), ARRANGING.get()) {
            place(ui, json!({"tabs": tabs_of(t).iter().map(|u| u.id.clone()).collect::<Vec<_>>()}));
        }
    });
    tabs.connect_close_page(|t, page| {
        let Some(ui) = of(page) else { return glib::Propagation::Proceed };
        if t.n_pages() > 1 {
            forget(&ui);
            ui.here(json!({"fn": "windowClose"}));
            return glib::Propagation::Proceed;
        }
        // The last tab goes with its window.
        t.close_page_finish(page, false);
        glib::idle_add_local_once(move || ui.window.close());
        glib::Propagation::Stop
    });
    let t = tabs.clone();
    window.connect_close_request(move |_| {
        let mine = tabs_of(&t);
        // The app ends with its last window, and opens it again next time with all its tabs.
        let last = all().len() == mine.len();
        for ui in &mine {
            forget(ui);
            if !last {
                ui.here(json!({"fn": "windowClose"}));
            }
        }
        glib::Propagation::Proceed
    });
    for of in ["is-active", "suspended"] {
        let t = tabs.clone();
        window.connect_notify_local(Some(of), move |_, _| follow_shown(&t));
    }
    for side in ["default-width", "default-height"] {
        let t = tabs.clone();
        window.connect_notify_local(Some(side), move |w, _| {
            for ui in tabs_of(&t) {
                place(&ui, json!({"frame": [0, 0, w.default_width(), w.default_height()]}));
            }
        });
    }
}

/// A new window with a copy of the active chart, or a tab beside this one.
pub fn open(ui: &Ui, tab: bool, symbol: Option<&str>) {
    chartizer_ffi::call(&json!({"fn": "windowOpen", "from": ui.id, "tab": tab, "symbol": symbol, "dark": adw::StyleManager::default().is_dark()}));
}

/// Shows a tab and brings its window to the front.
pub fn select(ui: &Ui) {
    ui.tabs.set_selected_page(&ui.page());
    ui.window.present();
}

/// Takes back the last change, the person's or an agent's (or does it again), in the tab it was made in.
pub fn undo(ui: &Ui, redo: bool) {
    let r = ui.here(json!({"fn": "undo", "redo": redo}));
    if let Some(of) = r["window"].as_str().filter(|id| *id != ui.id).and_then(find) {
        select(&of);
    }
    if let Some(t) = r["text"].as_str() {
        let t = crate::toast(t);
        t.set_timeout(2);
        ui.toast.add_toast(t);
    }
}
