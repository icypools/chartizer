//! Watchlist editing in the sidebar: the list menu (switch, new, rename, delete, add section), the add-symbol popover,
//! row menus (right-click or long-press) and drag-to-reorder. Every edit goes through the core's
//! `WatchlistFile::apply`, the same operations the Windows and Android apps send.
//!
//! Live quotes (CryptoStream.swift, Store's quote polling): the core's stream (`cz_call stream*`) keeps the list's
//! symbols live (venue websockets for crypto, polling for the rest, faster while the window is in front); a 250 ms
//! timer reads it, updates each row's price and change in place, and flashes the price that ticked (a rounded patch behind it,
//! tinted green or red, then half as much, then fading out: the Mac's tickFlash) unless Settings > "Flash Price Changes" is off.
//! The header's price does the same.
//! Debug hooks: CHARTIZER_FLASH=SYMBOL (keeps that row lit for screenshots), CHARTIZER_LIST_SYMBOLS=A,B,C (the current
//! list shows these symbols, not saved).

use crate::{env, fill_list, refresh_quotes, save_lists, Shared, Ui};
use adw::prelude::*;
use chartizer_core::format::fmt;
use chartizer_core::list_ui;
use chartizer_core::watchlist;
use chartizer_data::Quote;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub fn edit(state: &Shared, ui: &Rc<Ui>, op: Value) {
    let changed = state.borrow_mut().lists.apply(&op);
    if changed {
        save_lists(&state.borrow().lists);
        crate::windows::lists_changed(state);
        fill_list(state, ui);
        rebuild_menu(state, ui);
        refresh_quotes(state, ui);
    }
}

/// Every tab's list again: a change they all show (a flag, a collapsed section).
pub fn fill_all() {
    for (s, u) in crate::windows::all() {
        fill_list(&s, &u);
    }
}

// MARK: - Width

thread_local! {
    /// The width the list was dragged to (chart.json `watchlistWidth`, on this device only), or None as shipped.
    static WIDTH: Cell<Option<f64>> = {
        let file = crate::user_read(crate::config_dir().join("chart.json")).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        Cell::new(chartizer_core::ui_state::saved_width(file.and_then(|v| v["watchlistWidth"].as_f64())))
    };
}

/// The list as wide as saved, within what the window leaves the chart; a share of the window as shipped.
pub fn fit_width(split: &adw::OverlaySplitView) {
    let (min, max, share) = match WIDTH.get() {
        Some(w) => {
            let (min, max) = limits(split);
            (min, if split.width() > 0 { w.clamp(min, max) } else { w }, 1.0)
        }
        None => (280.0, 380.0, 0.26),
    };
    split.set_min_sidebar_width(min);
    split.set_max_sidebar_width(max);
    split.set_sidebar_width_fraction(share);
}

fn limits(split: &adw::OverlaySplitView) -> (f64, f64) {
    chartizer_core::ui_state::list_limits(split.width() as f64)
}

/// Saves the width (None: as shipped again) and gives it to every tab.
pub fn save_width(w: Option<f64>) {
    WIDTH.set(w);
    let path = crate::config_dir().join("chart.json");
    let old = crate::user_read(&path).unwrap_or_default();
    crate::user_write(&path, chartizer_core::sync::overlay(&old, &json!({"watchlistWidth": w})));
    for (_, u) in crate::windows::all() {
        fit_width(&u.split);
    }
}

/// The sidebar with a strip along its left edge to drag it wider or narrower.
pub fn resizable(side: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let strip = gtk::Box::builder().width_request(6).halign(gtk::Align::Start).build();
    strip.set_cursor_from_name(Some("col-resize"));
    let drag = gtk::GestureDrag::new();
    // The width with the pointer `dx` from where the drag began (the strip moves along with the sidebar).
    let width = |g: &gtk::GestureDrag, dx: f64| {
        let strip = g.widget()?;
        let split = strip.ancestor(adw::OverlaySplitView::static_type()).and_downcast::<adw::OverlaySplitView>()?;
        let edge = strip.compute_point(&split, &gtk::graphene::Point::new(dx as f32, 0.0))?.x() as f64;
        let (min, max) = limits(&split);
        Some(((split.width() as f64 - edge).clamp(min, max), split))
    };
    drag.connect_drag_update(move |g, dx, _| {
        if let Some((w, split)) = width(g, dx) {
            WIDTH.set(Some(w));
            fit_width(&split);
        }
    });
    drag.connect_drag_end(|_, dx, _| {
        if dx != 0.0 {
            save_width(WIDTH.get());
        }
    });
    strip.add_controller(drag);
    let over = gtk::Overlay::builder().child(side).build();
    over.add_overlay(&strip);
    over
}

/// The sidebar title: the current list's name, opening the list menu.
pub fn rebuild_menu(state: &Shared, ui: &Rc<Ui>) {
    let st = state.borrow();
    let cur = st.lists.current();
    ui.list_button.set_label(&cur.name);
    ui.add_button.set_tooltip_text(list_ui::view(&st.lists, &[], "linux")["add"]["label"].as_str());
    // The core's watchlists menu (list_ui.rs), the same items on every platform.
    let items = list_ui::menu(&st.lists, &json!({"menu": "lists", "choices": true}))["items"].clone();
    ui.list_button.set_menu_model(Some(&list_menu(ui, "list-pick", &items, &json!({}))));
    drop(st);
    rebuild_tabs(state, ui);
}

/// A watchlist menu (list_ui.rs `menu`) whose items run by `run_item` with `about` (the row's symbol, the section, the
/// list). The shown list, or a row's own contract, is the state of the window's action `pick`, which marks it.
pub fn list_menu(ui: &Rc<Ui>, pick: &str, items: &Value, about: &Value) -> gio::Menu {
    let target = |it: &Value| {
        let mut v = about.clone();
        v["id"] = it["id"].clone();
        if it["confirm"].is_object() {
            v["confirm"] = it["confirm"].clone();
        }
        v.to_string()
    };
    let picks = |it: &Value| it["id"].as_str().is_some_and(|i| i.starts_with("list:") || i.starts_with("contract:")) && it.get("checked").is_some();
    let all = items.as_array().into_iter().flatten().flat_map(|i| std::iter::once(i).chain(i["items"].as_array().into_iter().flatten()));
    if let (Some(on), Some(a)) = (all.into_iter().find(|i| picks(i) && i["checked"] == true), ui.actions.lookup_action(pick)) {
        a.change_state(&target(on).to_variant());
    }
    core_menu(items, &|it| Some((if picks(it) { format!("win.{pick}") } else { "win.list-item".into() }, target(it))))
}

/// Runs a watchlist menu's item: `{"id", "symbol"?, "section"?, "list"?, "confirm"?}` (list_ui.rs `run`).
/// False when it wasn't done (it says why).
pub fn run_item(state: &Shared, ui: &Rc<Ui>, v: Value) -> bool {
    if v["confirm"].is_object() {
        let mut then = v.clone();
        then["confirm"] = Value::Null;
        let (state, ui2) = (state.clone(), ui.clone());
        ask_confirm(ui, &v["confirm"], move || {
            run_item(&state, &ui2, then.clone());
        });
        return true;
    }
    let r = {
        let st = state.borrow();
        let mut q = v.clone();
        q["charted"] = json!(st.s.symbol);
        list_ui::run(&st.lists, &q)
    };
    if r["ask"].is_object() {
        let (state, ui2, edit_op) = (state.clone(), ui.clone(), r["edit"].clone());
        ask_name(ui, r["ask"]["title"].as_str().unwrap_or(""), r["ask"]["name"].as_str().unwrap_or(""), move |n| {
            let mut op = edit_op.clone();
            op["name"] = json!(n);
            edit(&state, &ui2, op)
        });
        return true;
    }
    if r["edit"].is_object() {
        edit(state, ui, r["edit"].clone());
    }
    if r["flag"].is_object() {
        crate::flags::edit(r["flag"].clone());
    }
    if let Some(s) = r["toggle"].as_str() {
        toggle_collapsed(state, s);
    }
    if let Some(s) = r["compare"].as_str() {
        crate::compare::add_or_say(state, ui, s);
    }
    if let Some(why) = r["problem"].as_str() {
        ui.toast.add_toast(crate::toast(why));
    }
    if r["done"] == true || r["open"].is_string() {
        crate::search::close(ui);
    }
    if let Some(s) = r["show"].as_str().or(r["open"].as_str()) {
        show_symbol(state, ui, s);
    }
    // It shows on the chart: the panel over it closes.
    if let Some(d) = ui.window.visible_dialog().filter(|_| r["close"] == true) {
        d.close();
    }
    match r["panel"].as_str() {
        Some("search") => crate::toolbar::search(ui, Some("")),
        Some("portfolio") => crate::portfolios::open(state, ui),
        Some("flagColors") => crate::flags::colors_dialog(ui),
        _ => {}
    }
    r["problem"].is_null()
}

/// The row above or below the chart's symbol on the chart.
pub fn step(state: &Shared, ui: &Rc<Ui>, back: bool) {
    let to = {
        let st = state.borrow();
        list_ui::step(&st.lists, &collapsed(), &st.s.symbol, back)
    };
    if let Some(s) = to {
        show_symbol(state, ui, &s);
        if let Some(r) = ui.list.selected_row() {
            r.grab_focus();
        }
    }
}

/// The chart changed to `symbol`.
pub fn show_symbol(state: &Shared, ui: &Rc<Ui>, symbol: &str) {
    state.borrow_mut().s.symbol = symbol.to_uppercase();
    crate::load(state, ui);
}

// MARK: - Tab strip

const TAB_CSS: &str = "
.list-tabs button.list-tab { border-radius: 999px; min-height: 22px; padding: 0 10px; font-size: 0.9em; background-color: alpha(currentColor, 0.10); }
.list-tabs button.list-tab.current { background-color: @window_fg_color; color: @window_bg_color; font-weight: bold; }
";

/// The lists side by side above the rows (the Mac's tab strip): a click shows a list, a drag sideways reorders,
/// right-click for its menu (the core's: Move Left, Move Right, Rename…, Delete).
pub fn rebuild_tabs(state: &Shared, ui: &Rc<Ui>) {
    TAB_STYLE.with(|d| {
        if !d.replace(true) {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(TAB_CSS);
            if let Some(d) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
        }
    });
    let strip = &ui.list_tabs;
    while let Some(c) = strip.first_child() {
        strip.remove(&c);
    }
    let (lists, current): (Vec<(String, String)>, String) = {
        let st = state.borrow();
        (st.lists.watchlists.iter().map(|w| (w.id.clone(), w.name.clone())).collect(), st.lists.current().id.clone())
    };
    for (k, (id, name)) in lists.into_iter().enumerate() {
        let on = id == current;
        let b = gtk::Button::builder().label(&name).css_classes(["flat", "list-tab"]).tooltip_text(crate::w("rowHelp")).build();
        if on {
            b.add_css_class("current");
        }
        {
            let (state, ui, id) = (state.clone(), ui.clone(), id.clone());
            b.connect_clicked(move |_| edit(&state, &ui, json!({"op":"select","id":id})));
        }
        // Right-click: this list's menu.
        let right = gtk::GestureClick::builder().button(3).build();
        {
            let (state, ui, id, b2) = (state.clone(), ui.clone(), id.clone(), b.clone());
            right.connect_pressed(move |_, _, x, y| {
                if state.borrow().lists.current().id != id {
                    edit(&state, &ui, json!({"op":"select","id":id}));
                }
                let items = list_ui::menu(&state.borrow().lists, &json!({"menu": "tab", "list": id}))["items"].clone();
                popup_menu(&b2, &list_menu(&ui, "list-pick", &items, &json!({"list": id})), x, y);
            });
        }
        b.add_controller(right);
        // Drag sideways onto another tab: the list moves to its place.
        {
            let (state, ui) = (state.clone(), ui.clone());
            movable(&b, "list", k, move |from, _| {
                let id = state.borrow().lists.watchlists.get(from).map(|w| w.id.clone());
                if let Some(id) = id {
                    edit(&state, &ui, json!({"op":"moveList","id":id,"by": k as i64 - from as i64}));
                }
            });
        }
        strip.append(&b);
        if on {
            // The shown list's tab scrolled into view.
            let b = b.clone();
            glib::idle_add_local_once(move || {
                if let Some(v) = b.parent().and_then(|p| p.parent()).and_downcast::<gtk::Viewport>() {
                    v.scroll_to(&b, None);
                }
            });
        }
    }
}

/// Drags item `index` onto others of its `kind` ("list", "row"): `moved` gets the one dropped here and the drop's y.
fn movable(on: &impl IsA<gtk::Widget>, kind: &'static str, index: usize, moved: impl Fn(usize, f64) + 'static) {
    let drag = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
    drag.connect_prepare(move |_, _, _| Some(gtk::gdk::ContentProvider::for_value(&format!("{kind}:{index}").to_value())));
    on.add_controller(drag);
    let drop = gtk::DropTarget::new(String::static_type(), gtk::gdk::DragAction::MOVE);
    drop.connect_drop(move |_, v, _, y| {
        let from: Option<usize> = v.get::<String>().ok().and_then(|t| t.strip_prefix(kind)?.strip_prefix(':')?.parse().ok());
        let Some(from) = from else { return false };
        if from != index {
            moved(from, y);
        }
        true
    });
    on.add_controller(drop);
}

/// A menu at (x, y) of `on`, let go when it closes.
pub fn popup_menu(on: &impl IsA<gtk::Widget>, menu: &gio::Menu, x: f64, y: f64) {
    let pop = gtk::PopoverMenu::from_model(Some(menu));
    pop.set_parent(on);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_has_arrow(false);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// Runs `open` with the widget and the point of a right click on it, or of a long press.
pub fn menu_on(on: &impl IsA<gtk::Widget>, open: impl Fn(&gtk::Widget, f64, f64) + Clone + 'static) {
    let right = gtk::GestureClick::builder().button(3).build();
    let o = open.clone();
    right.connect_pressed(move |g, _, x, y| if let Some(w) = g.widget() { o(&w, x, y) });
    on.add_controller(right);
    let long = gtk::GestureLongPress::new();
    long.connect_pressed(move |g, x, y| if let Some(w) = g.widget() { open(&w, x, y) });
    on.add_controller(long);
}

// MARK: - Collapsed sections

thread_local! {
    static TAB_STYLE: Cell<bool> = const { Cell::new(false) };
    /// CHARTIZER_COLLAPSE=SECTION,…: collapsed for this run only (CI screenshots).
    static HOOK_COLLAPSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

const COLLAPSED_KEY: &str = "watchlist.collapsed";

/// The collapsed sections, as "<list id>|<SECTION>" (prefs.json "watchlist.collapsed", the Mac's key; AI control's
/// collapse_section writes it too).
pub fn collapsed() -> Vec<String> {
    let mut out: Vec<String> = saved_collapsed();
    HOOK_COLLAPSED.with(|h| out.extend(h.borrow().iter().cloned()));
    out
}

fn saved_collapsed() -> Vec<String> {
    crate::prefs::value(COLLAPSED_KEY).as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

pub fn collapse_key(state: &Shared, section: &str) -> String {
    watchlist::collapse_key(&state.borrow().lists.current().id, section)
}

/// Collapses or expands a section of the shown list (saved in prefs.json).
pub fn toggle_collapsed(state: &Shared, section: &str) {
    let k = collapse_key(state, section);
    if HOOK_COLLAPSED.with(|h| h.borrow_mut().remove(&k)) {
        fill_all();
        stream_all();
        return;
    }
    let cur = watchlist::set_collapsed(&state.borrow().lists.current().id, section, None, &saved_collapsed());
    crate::prefs::write_keys(&json!({COLLAPSED_KEY: cur}));
    fill_all();
    // An expanded section's rows are asked for now; a collapsed one's stop.
    stream_all();
}

/// Debug hook: CHARTIZER_COLLAPSE=SEMIS,… collapses those sections of the shown list for this run.
pub fn collapse_hook(state: &Shared) {
    if let Some(v) = env("CHARTIZER_COLLAPSE") {
        let keys: Vec<String> = v.split(',').map(|s| collapse_key(state, s.trim())).collect();
        HOOK_COLLAPSED.with(|h| h.borrow_mut().extend(keys));
    }
}

/// Asks for a name (new list, renames, sections) with a libadwaita dialog.
pub fn ask_name(ui: &Rc<Ui>, title: &str, initial: &str, done: impl Fn(String) + 'static) {
    let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
    let d = adw::AlertDialog::builder().heading(title).extra_child(&entry).build();
    d.add_responses(&[("cancel", crate::w("cancel")), ("save", crate::w("save"))]);
    d.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("save"));
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| {
        let t = entry.text().trim().to_string();
        if r == "save" && !t.is_empty() {
            done(t);
        }
    });
    d.present(Some(&ui.window));
}

/// The window's actions behind the watchlist's menus; each item's target is what `run_item` takes.
pub fn install_actions(state: &Shared, ui: &Rc<Ui>) {
    let ty = Some(glib::VariantTy::STRING);
    let text = |v: Option<&glib::Variant>| v.and_then(|v| v.get::<String>()).unwrap_or_default();
    // The stateful ones mark the shown list, a row's contract and the chart's contract.
    for (name, marks) in [("list-item", false), ("list-pick", true), ("row-pick", true), ("chart-contract", true)] {
        let a = if marks { gio::SimpleAction::new_stateful(name, ty, &"".to_variant()) } else { gio::SimpleAction::new(name, ty) };
        let (state, ui2) = (state.clone(), ui.clone());
        a.connect_activate(move |_, v| match name {
            "chart-contract" => show_symbol(&state, &ui2, &text(v)),
            _ => {
                run_item(&state, &ui2, serde_json::from_str(&text(v)).unwrap_or_default());
            }
        });
        ui.actions.add_action(&a);
    }
    // Right-click below the rows: the list's own menu.
    let right = gtk::GestureClick::builder().button(3).build();
    let (state, ui2) = (state.clone(), ui.clone());
    right.connect_pressed(move |_, _, x, y| {
        if ui2.list.row_at_y(y as i32).is_none() {
            let items = list_ui::menu(&state.borrow().lists, &json!({"menu": "area"}))["items"].clone();
            popup_menu(&ui2.list, &list_menu(&ui2, "list-pick", &items, &json!({})), x, y);
        }
    });
    ui.list.add_controller(right);
}

/// The row's menu, the core's (list_ui.rs): a ticker's or a section header's. Rows are dragged to reorder.
fn row_menu(state: &Shared, ui: &Rc<Ui>, index: usize) -> gio::Menu {
    let st = state.borrow();
    let sym = &st.lists.current().symbols[index];
    let (ask, about) = match watchlist::section(sym) {
        Some(sec) => (json!({"menu": "section", "section": sec, "collapsed": collapsed()}), json!({"section": sec})),
        None => (json!({"menu": "row", "symbol": sym, "drag": true, "prefs": crate::prefs::text()}), json!({"symbol": sym})),
    };
    list_menu(ui, "row-pick", &list_ui::menu(&st.lists, &ask)["items"], &about)
}

/// The question a desk's answer asks before a step ("ask" for a name, "confirm"), then that step (`act`: its op and
/// arguments).
pub fn ask_step(ui: &Rc<Ui>, r: &Value, act: impl Fn(&str, Value) + 'static) {
    let op = |q: &Value| q["op"].as_str().unwrap_or("").to_string();
    if r["ask"].is_object() {
        let (q, op) = (&r["ask"], op(&r["ask"]));
        ask_name(ui, q["title"].as_str().unwrap_or(""), q["name"].as_str().unwrap_or(""), move |n| act(&op, json!({"name": n})));
    } else if r["confirm"].is_object() {
        let op = op(&r["confirm"]);
        ask_confirm(ui, &r["confirm"], move || act(&op, json!({})));
    }
}

/// Asks a core menu item's "confirm" question ({title, message, button}); `then` runs on the destructive answer.
pub fn ask_confirm(ui: &Rc<Ui>, confirm: &Value, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::builder().heading(confirm["title"].as_str().unwrap_or("")).body(confirm["message"].as_str().unwrap_or("")).build();
    d.add_responses(&[("cancel", crate::w("cancel")), ("ok", confirm["button"].as_str().unwrap_or(crate::w("ok")))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| if r == "ok" { then() });
    d.present(Some(&ui.window));
}

/// A menu the core defines (menus.rs) as a GTK menu model: a separator starts a section, a titled group is one, a
/// disabled item is greyed out (an action the window doesn't have: GTK greys out a whole action, not one item), a
/// checked one is marked (stateful actions mark their own). `target`: an item's action and its target.
pub fn core_menu(items: &Value, target: &dyn Fn(&Value) -> Option<(String, String)>) -> gio::Menu {
    let menu = gio::Menu::new();
    let mut sec = gio::Menu::new();
    for it in items.as_array().into_iter().flatten() {
        if it["separator"] == true {
            menu.append_section(None, &sec);
            sec = gio::Menu::new();
            continue;
        }
        if let Some(title) = it["section"].as_str() {
            menu.append_section(Some(title), &core_menu(&it["items"], target));
            continue;
        }
        let label = it["label"].as_str().unwrap_or("");
        if it["enabled"] == false {
            sec.append_item(&gio::MenuItem::new(Some(label), Some("win.disabled-item")));
            continue;
        }
        if it.get("items").is_some() {
            sec.append_submenu(Some(label), &core_menu(&it["items"], target));
            continue;
        }
        let Some((action, arg)) = target(it) else { continue };
        let marks = ["win.row-pick", "win.list-pick", "win.chart-contract", "win.layout-select", "win.layout-include-symbol"].contains(&action.as_str());
        let label = if it["checked"] == true && !marks { format!("✓ {label}") } else { label.to_string() };
        let i = gio::MenuItem::new(Some(&label), None);
        if arg.is_empty() {
            i.set_detailed_action(&action);
        } else {
            i.set_action_and_target_value(Some(&action), Some(&arg.to_variant()));
        }
        sec.append_item(&i);
    }
    menu.append_section(None, &sec);
    menu
}

/// The toolbar's contract menu for the chart's symbol, its own contract marked; None for anything but a future with others.
pub fn contract_menu(state: &Shared, ui: &Rc<Ui>, symbol: &str) -> Option<gio::Menu> {
    let items = list_ui::menu(&state.borrow().lists, &json!({"menu": "contract", "symbol": symbol}))["items"].clone();
    let to = |it: &Value| it["id"].as_str().unwrap_or("").trim_start_matches("contract:").to_string();
    let on = items.as_array()?.iter().find(|i| i["checked"] == true).map(to);
    if let Some(a) = ui.actions.lookup_action("chart-contract") {
        a.change_state(&on.unwrap_or_default().to_variant());
    }
    items.as_array().filter(|i| !i.is_empty())?;
    Some(core_menu(&items, &|it| Some(("win.chart-contract".into(), to(it)))))
}

pub fn open_row_menu(state: &Shared, ui: &Rc<Ui>, row: &impl IsA<gtk::Widget>, index: usize, x: f64, y: f64) {
    popup_menu(row, &row_menu(state, ui, index), x, y);
}

/// Right-click / long-press menu and drag-to-reorder for one row.
pub fn decorate_row(state: &Shared, ui: &Rc<Ui>, row: &gtk::ListBoxRow, index: usize) {
    {
        let (state, ui) = (state.clone(), ui.clone());
        menu_on(row, move |row, x, y| open_row_menu(&state, &ui, row, index, x, y));
    }
    // The Portfolios list follows the saved portfolios: its rows have a menu (Edit Portfolio…) but don't move.
    if state.borrow().lists.current().is_portfolios() {
        return;
    }
    let (state, ui, row2) = (state.clone(), ui.clone(), row.clone());
    movable(row, "row", index, move |from, y| {
        let below = y > row2.height() as f64 / 2.0;
        edit(&state, &ui, json!({"op":"move","from":from,"to":index + below as usize}));
    });
}

/// The + button: what the core gives it for the shown list, a symbol to add (the popover) or a new portfolio.
pub fn install_add(state: &Shared, ui: &Rc<Ui>) {
    let pop = add_popover(state, ui);
    pop.set_parent(&ui.add_button);
    let (state, ui2) = (state.clone(), ui.clone());
    ui.add_button.connect_clicked(move |_| {
        let id = list_ui::view(&state.borrow().lists, &[], "linux")["add"]["id"].take();
        if id == "addSymbol" {
            pop.popup();
        } else {
            run_item(&state, &ui2, json!({"id": id}));
        }
    });
}

/// The + button's popover: a symbol field and, when the list has sections, where to put it.
fn add_popover(state: &Shared, ui: &Rc<Ui>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let vb = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vb.set_margin_top(10);
    vb.set_margin_bottom(10);
    vb.set_margin_start(10);
    vb.set_margin_end(10);
    let field = crate::panel_symbol::entry(crate::w("symbolOrFormula"));
    let sections = gtk::DropDown::from_strings(&[]);
    let add = gtk::Button::builder().label(crate::w("add")).css_classes(["suggested-action"]).build();
    vb.append(&gtk::Label::builder().label(crate::w("addToWatchlist")).xalign(0.0).css_classes(["heading"]).build());
    vb.append(&field);
    vb.append(&sections);
    vb.append(&add);
    pop.set_child(Some(&vb));
    {
        let (state, sections) = (state.clone(), sections.clone());
        pop.connect_show(move |_| {
            let v = list_ui::view(&state.borrow().lists, &[], "linux");
            let labels: Vec<&str> = v["places"].as_array().into_iter().flatten().filter_map(|p| p["label"].as_str()).collect();
            sections.set_model(Some(&gtk::StringList::new(&labels)));
            sections.set_selected(0);
            sections.set_visible(labels.len() > 1);
        });
    }
    let (matches, _) = {
        let (state2, ui, entry, sections, pop) = (state.clone(), ui.clone(), field.clone(), sections.clone(), pop.clone());
        let pick = move |sym: String| {
            let sec = list_ui::view(&state2.borrow().lists, &[], "linux")["places"][sections.selected() as usize]["section"].clone();
            let id = format!("add:{}|{}", state2.borrow().lists.current().id, sec.as_str().unwrap_or(""));
            if run_item(&state2, &ui, json!({"id": id, "symbol": sym})) {
                entry.set_text("");
                pop.popdown();
            }
        };
        crate::panel_symbol::suggest(state, &field, None, pick, |_| ())
    };
    vb.insert_child_after(&matches, Some(&field));
    add.connect_clicked(move |_| field.emit_by_name::<()>("activate", &[]));
    pop
}


// MARK: - Live quotes and tick flashes

/// A watchlist row's widgets that live quotes update in place.
#[derive(Clone)]
pub struct RowWidgets {
    pub row: gtk::ListBoxRow,
    pub price: gtk::Label,
    pub change: gtk::Label,
    pub subtitle: gtk::Label,
    /// "post 231.40" under the price.
    pub ext: gtk::Label,
}

/// The pre / post-market or overnight line under the price ("pre 231.40", "night 231.40"), hidden when the quote has
/// none. Its move against the day's close goes under the day's change (change_markup), as on the Mac.
pub fn set_ext(l: &gtk::Label, q: &Quote) {
    match quote_text(q)["ext"].as_str() {
        Some(x) => {
            l.set_label(x);
            l.set_visible(true);
        }
        None => l.set_visible(false),
    }
}

/// What a quote shows, as on every platform (the core's format.rs `quote_text`).
pub fn quote_text(q: &Quote) -> serde_json::Value {
    chartizer_core::format::quote_text(q.price, q.previous_close, q.ext, q.ext_label)
}

/// A move's color: the core's up green or down red, or the dim text color when it rounds to nothing.
pub fn move_color(dir: i64, dark: bool) -> &'static str {
    match (dir.signum(), dark) {
        (1, _) => chartizer_core::fin_view::GREEN,
        (-1, _) => chartizer_core::fin_view::RED,
        _ => chartizer_core::format::secondary(dark),
    }
}

/// A row without a quote: a dash, and the core's reason under it when it gave one.
pub fn show_missing(sym: &str, price: &gtk::Label, ext: &gtk::Label) {
    let Some(why) = MISSING.with(|m| m.borrow().get(sym).cloned()) else { return };
    price.set_label("—");
    ext.set_label(&why);
    ext.set_visible(true);
}

/// What the core says of each symbol's feed: `[symbol]["delay"]` is a badge for `set_badge`.
pub fn feed_delays(symbols: &[String]) -> Value {
    chartizer_ffi::call(&json!({"fn":"symbolNames","symbols":symbols,"futuresNames":true}))
}

/// Shows a feed's delay after a ticker: "D" (delayed, orange) or "EOD" (end of day, dim) with its tooltip; null hides it.
pub fn set_badge(l: &gtk::Label, delay: &Value) {
    let text = delay["badge"].as_str();
    l.set_visible(text.is_some());
    let color = delay["color"].as_str();
    l.set_markup(&format!("<span size='x-small' weight='bold'{}>{}</span>", color.map(|c| format!(" foreground='{c}'")).unwrap_or_default(), text.unwrap_or("")));
    l.set_tooltip_text(delay["tooltip"].as_str());
    if color.is_none() { l.add_css_class("dim-label") } else { l.remove_css_class("dim-label") }
}

/// A new label for a ticker's badge.
pub fn badge(delay: &Value) -> gtk::Label {
    let l = gtk::Label::builder().valign(gtk::Align::Start).build();
    set_badge(&l, delay);
    l
}

thread_local! {
    /// Symbol → why its row has no quote (streamPoll's "missing": "FRED key needed").
    static MISSING: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    static ROWS: RefCell<HashMap<String, Vec<RowWidgets>>> = RefCell::new(HashMap::new());
    /// Each symbol's latest flash, so an older one's steps stop when a new tick comes.
    static FLASH_GEN: RefCell<HashMap<String, u64>> = RefCell::new(HashMap::new());
    static CSS_DONE: Cell<bool> = const { Cell::new(false) };
    /// Demo mode: symbols given a generated quote already.
    static SEEDED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// CHARTIZER_FLASH: the row kept lit.
    static FROZEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The flash setting the stream was last given.
    static LAST_FLASH: Cell<Option<bool>> = const { Cell::new(None) };
}

const FLASH_CLASSES: [&str; 4] = ["flash-up-1", "flash-up-2", "flash-down-1", "flash-down-2"];

/// Forgets the rows taken out of their list (one tab's list is being rebuilt): the other tabs' rows stay, so their
/// prices keep updating.
pub fn clear_rows() {
    ROWS.with(|r| {
        let mut r = r.borrow_mut();
        for ws in r.values_mut() {
            ws.retain(|w| w.row.parent().is_some());
        }
        r.retain(|_, ws| !ws.is_empty());
    });
}

pub fn register_row(symbol: &str, w: RowWidgets) {
    w.price.add_css_class("tick-price");
    ROWS.with(|r| r.borrow_mut().entry(symbol.to_string()).or_default().push(w));
}

/// The change label's markup, in the theme's up / down colors.
pub fn change_markup(q: &Quote, dark: bool) -> String {
    let t = quote_text(q);
    let day = format!("<span foreground=\"{}\">{}</span>", move_color(t["dir"].as_i64().unwrap_or(0), dark), t["change"].as_str().unwrap_or(""));
    match t["extChange"].as_str() {
        // The pre / post-market move under it, lined up with "post 814.25" under the price.
        Some(x) => format!("{day}\n<span size=\"small\" foreground=\"{}\">{x}</span>", move_color(t["extDir"].as_i64().unwrap_or(0), dark)),
        None => day,
    }
}

/// The line under a ticker: "Corn · Dec 2026" for futures (Settings > "Show Futures Names"), else the name the core
/// knows ("" until a quote brought it).
pub fn subtitle(state: &Shared, symbol: &str) -> String {
    let show = state.borrow().s.prefs.show_futures_names;
    row_subtitle(symbol, show)
}

/// The same, for a row being built.
pub fn row_subtitle(symbol: &str, show_futures_names: bool) -> String {
    chartizer_core::names::subtitle(symbol, show_futures_names, false, chartizer_core::names::now())
}

/// "Symbol | Last | Chg%" over the rows, in the rows' columns.
pub fn column_header() -> gtk::Box {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_start(20).margin_end(20).margin_bottom(4).build();
    let l = |t: &str, x: f32| gtk::Label::builder().label(t).xalign(x).css_classes(["caption", "dim-label"]).build();
    let symbol = l(crate::w("symbol"), 0.0);
    symbol.set_hexpand(true);
    let chg = l(crate::w("changePercent"), 1.0);
    chg.set_width_chars(CHANGE_CHARS);
    b.append(&symbol);
    b.append(&l(crate::w("last"), 1.0));
    b.append(&chg);
    b
}

/// The change column's width in characters ("+12.34%").
pub const CHANGE_CHARS: i32 = 7;

/// Marks the chart's symbol's row (the Mac's soft highlight); no row when the list doesn't have it.
pub fn select_current(state: &Shared, ui: &Rc<Ui>) {
    let symbol = state.borrow().s.symbol.clone();
    let mut row = ui.list.first_child();
    while let Some(w) = row {
        if w.widget_name() == symbol.as_str() {
            if let Some(r) = w.downcast_ref::<gtk::ListBoxRow>() {
                if ui.list.selected_row().as_ref() != Some(r) {
                    ui.list.select_row(Some(r));
                }
            }
            return;
        }
        row = w.next_sibling();
    }
    ui.list.unselect_all();
}

fn install_css(style: &Value) {
    if CSS_DONE.with(|d| d.replace(true)) {
        return;
    }
    let up = style["up"].as_str().unwrap_or("");
    let down = style["down"].as_str().unwrap_or("");
    let strength = style["strength"].as_f64().unwrap_or(0.0);
    let half = strength * style["half"].as_f64().unwrap_or(0.0);
    let ms = style["stepMs"].as_u64().unwrap_or(0);
    let css = format!(
        ".tick-price {{ padding: 1px 6px; margin: 0 -6px; border-radius: 7px; transition: background-color {ms}ms ease-out; }}
.tick-price.flash-up-1 {{ background-color: alpha({up}, {strength}); transition: none; }}
.tick-price.flash-up-2 {{ background-color: alpha({up}, {half}); }}
.tick-price.flash-down-1 {{ background-color: alpha({down}, {strength}); transition: none; }}
.tick-price.flash-down-2 {{ background-color: alpha({down}, {half}); }}"
    );
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    if let Some(d) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
}

/// The watchlist's tickers (sections left out).
fn list_symbols(state: &Shared) -> Vec<String> {
    state.borrow().lists.current().symbols.iter().filter(|s| watchlist::section(s).is_none()).cloned().collect()
}

/// (Re)subscribes the stream to the watchlist: at start, when the list changes, when the window comes to the front
/// or goes behind, and when the flash setting changes.
pub fn stream_set(state: &Shared, ui: &Rc<Ui>) {
    // The list with its headers and the collapsed sections' names: the core leaves their rows out (nothing is asked
    // or streamed for a collapsed section until it is expanded). The charts' symbols stay live at the chart's pace.
    let (syms, collapsed, charts) = {
        let st = state.borrow();
        let id = st.lists.current().id.clone();
        let collapsed: Vec<String> = collapsed().into_iter().filter_map(|k| k.strip_prefix(&format!("{id}|")).map(str::to_string)).collect();
        // (The active chart's place in the grid holds a stand-in.)
        let mut charts = vec![st.s.symbol.clone()];
        for (_, c) in st.grid.cells.iter().enumerate().filter(|(i, _)| *i != st.grid.active) {
            if !charts.contains(&c.symbol) {
                charts.push(c.symbol.clone());
            }
        }
        (st.lists.current().symbols.clone(), collapsed, charts)
    };
    let demo = env("CHARTIZER_DEMO").is_some();
    let flash = state.borrow().s.prefs.flash_ticks;
    LAST_FLASH.with(|f| f.set(Some(flash)));
    // A minimised (suspended) window or a tab behind another asks for nothing until it shows again.
    let visible = !ui.window.is_suspended() && crate::windows::is_shown(ui);
    chartizer_ffi::call(&json!({"fn":"streamSet","window":crate::windows::key(state).to_string(),"symbols":syms,"collapsed":collapsed,"charts":charts,"active":ui.window.is_active(),"visible":visible,"demo":demo,"flash":flash}));
    if demo {
        seed_demo(&list_symbols(state));
    }
}

/// `stream_set` for every tab: a change they all show.
fn stream_all() {
    for (s, u) in crate::windows::all() {
        stream_set(&s, &u);
    }
}

/// After a prefs change: tells the stream when "Flash Price Changes" changed (not on every other setting).
pub fn sync_flash(state: &Shared, ui: &Rc<Ui>) {
    let flash = state.borrow().s.prefs.flash_ticks;
    if LAST_FLASH.with(|f| f.get()) != Some(flash) {
        stream_set(state, ui);
    }
}

/// Demo mode has no network: each ticker gets a generated quote once (the last two closes of generated bars).
fn seed_demo(syms: &[String]) {
    for s in syms {
        if !SEEDED.with(|x| x.borrow_mut().insert(s.clone())) {
            continue;
        }
        let seed = s.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
        let bars = chartizer_core::session::demo_bars(30, seed % 1000, chartizer_core::Interval::D1);
        if let [.., prev, last] = &bars[..] {
            // Debug hook: CHARTIZER_EXT=AAPL,… gives those tickers a post-market price too (CI screenshots).
            let ext = env("CHARTIZER_EXT").is_some_and(|e| e.split(',').any(|x| x.trim() == s));
            let mut q = json!({"fn":"streamInject","symbol":s,"price":last.close,"previousClose":prev.close});
            if ext {
                q["ext"] = json!((last.close * 1.0042 * 100.0).round() / 100.0);
                q["extLabel"] = json!("post");
            }
            chartizer_ffi::call(&q);
        }
    }
}

/// Starts the stream and its reader: a background wait (`streamWait`) that returns when a quote or a flash changed,
/// so nothing runs on the main loop while nothing changes.
pub fn start_stream(state: &Shared, ui: &Rc<Ui>) {
    stream_set(state, ui);
    {
        glib::spawn_future_local(async move {
            loop {
                // Not counted by ci::blocking: it waits for as long as nothing changes.
                let Ok(r) = gio::spawn_blocking(|| chartizer_ffi::call(&json!({"fn":"streamWait","ms":60_000}))).await else { break };
                // On a tab that is still open: the rows follow its theme.
                if let Some((state, _)) = crate::windows::all().first() {
                    apply(state, &r);
                }
            }
        });
    }
    // Debug hook: CHARTIZER_FLASH=SYMBOL keeps that row's flash lit (forced again now and then, in case the list was
    // rebuilt) so a screenshot catches it.
    if let Some(sym) = env("CHARTIZER_FLASH") {
        FROZEN.with(|f| *f.borrow_mut() = Some(sym.clone()));
        glib::timeout_add_local(std::time::Duration::from_millis(700), move || {
            chartizer_ffi::call(&json!({"fn":"streamFlash","symbol":sym,"up":true}));
            glib::ControlFlow::Continue
        });
    }
}

/// One answer of the stream: new quotes into the rows, then the flashes.
fn apply(state: &Shared, r: &Value) {
    let quoted: Vec<String> = r["quotes"].as_object().map(|q| q.keys().cloned().collect()).unwrap_or_default();
    crate::feeds::source_label_quoted(&quoted);
    let mut changed = vec![];
    {
        let mut st = state.borrow_mut();
        for (sym, q) in r["quotes"].as_object().into_iter().flatten() {
            let (Some(price), Some(prev)) = (q[0].as_f64(), q[1].as_f64()) else { continue };
            // The pre / post-market price, when the quote has one.
            let ext = q[2].as_f64();
            let ext_label = match q[3].as_str() {
                Some("pre") => Some("pre"),
                Some("post") => Some("post"),
                Some("night") => Some("night"),
                _ => None,
            };
            let same = st.quotes.get(sym).is_some_and(|o| o.price == price && o.previous_close == prev && o.ext == ext && o.ext_label == ext_label);
            if !same {
                st.quotes.insert(sym.clone(), Quote { price, previous_close: prev, ext, ext_label, ..Default::default() });
                changed.push(sym.clone());
            }
        }
    }
    // A chart's symbol ticked: the chart redraws (the core moves its newest bar or starts the next, live.rs), and an
    // intraday chart whose bars are a minute old reloads them quietly.
    if r["charts"].as_array().is_some_and(|c| !c.is_empty()) {
        for (st, u) in crate::windows::all() {
            u.area.queue_draw();
            crate::load::due(&st, &u);
        }
    }
    if !changed.is_empty() {
        update_rows(state, &changed);
        // The other windows keep the same quotes (the rows themselves are shared by symbol).
        let qs: Vec<(String, Quote)> = { let st = state.borrow(); changed.iter().filter_map(|s| st.quotes.get(s).map(|q| (s.clone(), q.clone()))).collect() };
        for (o, _) in crate::windows::others(state) {
            o.borrow_mut().quotes.extend(qs.iter().cloned());
        }
        for (s, u) in crate::windows::all() {
            crate::toolbar::quote(&s, &u);
        }
    }
    // Rows the core says will have no quote, and why: shown in their place until a quote comes.
    let missing: HashMap<String, String> = r["missing"].as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect();
    if MISSING.with(|m| *m.borrow() != missing) {
        MISSING.with(|m| *m.borrow_mut() = missing);
        let st = state.borrow();
        ROWS.with(|r| {
            for (sym, ws) in r.borrow().iter() {
                if !st.quotes.contains_key(sym) {
                    for w in ws {
                        show_missing(sym, &w.price, &w.ext);
                    }
                }
            }
        });
    }
    if let Some(f) = r["flash"].as_object().filter(|f| !f.is_empty()) {
        install_css(&r["style"]);
        let ms = r["style"]["stepMs"].as_u64().unwrap_or(0);
        for (sym, dir) in f {
            flash(sym, dir == "up", ms);
        }
    }
}

/// Puts the latest quote (and name, which the quote may have brought) into each row of these symbols.
fn update_rows(state: &Shared, syms: &[String]) {
    let dark = state.borrow().s.chart.theme.dark;
    for sym in syms {
        let Some(q) = state.borrow().quotes.get(sym).cloned() else { continue };
        let sub = subtitle(state, sym);
        ROWS.with(|r| {
            for w in r.borrow().get(sym).into_iter().flatten() {
                w.price.set_label(&fmt(q.price));
                set_ext(&w.ext, &q);
                w.change.set_markup(&change_markup(&q, dark));
                w.subtitle.set_label(&sub);
                w.subtitle.set_visible(!sub.is_empty());
            }
        });
    }
}

/// The flash: full tint for a step, half for a step, then a fade back (the CSS transition).
fn flash(sym: &str, up: bool, step_ms: u64) {
    let gen = FLASH_GEN.with(|g| {
        let mut g = g.borrow_mut();
        let n = g.get(sym).copied().unwrap_or(0) + 1;
        g.insert(sym.to_string(), n);
        n
    });
    let dir = if up { "up" } else { "down" };
    set_level(sym, Some(format!("flash-{dir}-1")));
    if FROZEN.with(|f| f.borrow().as_deref() == Some(sym)) {
        return;
    }
    let current = move |s: &str| FLASH_GEN.with(|g| g.borrow().get(s).copied() == Some(gen));
    let sym = sym.to_string();
    glib::timeout_add_local_once(std::time::Duration::from_millis(step_ms), move || {
        if !current(&sym) {
            return;
        }
        set_level(&sym, Some(format!("flash-{dir}-2")));
        glib::timeout_add_local_once(std::time::Duration::from_millis(step_ms), move || {
            if current(&sym) {
                set_level(&sym, None);
            }
        });
    });
}

/// The step's tint behind the symbol's prices: its rows' and the header's.
fn set_level(sym: &str, class: Option<String>) {
    let mut prices: Vec<gtk::Label> = ROWS.with(|r| r.borrow().get(sym).into_iter().flatten().map(|w| w.price.clone()).collect());
    prices.extend(crate::windows::all().into_iter().filter(|(s, _)| s.borrow().s.symbol == sym).map(|(_, u)| u.bar.price.clone()));
    for p in prices {
        for c in FLASH_CLASSES {
            p.remove_css_class(c);
        }
        if let Some(c) = &class {
            p.add_css_class(c);
        }
    }
}

/// Debug hook CHARTIZER_LIST_SYMBOLS=A,B,C: the current list shows these (in memory only).
pub fn list_symbols_hook(state: &Shared) {
    let Some(l) = env("CHARTIZER_LIST_SYMBOLS") else { return };
    let syms: Vec<String> = l.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut st = state.borrow_mut();
    let i = st.lists.current_index();
    st.lists.watchlists[i].symbols = syms;
}
