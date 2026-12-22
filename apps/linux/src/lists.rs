//! Watchlist editing in the sidebar: the list menu (switch, new, rename, delete, add section), the add-symbol popover,
//! row menus (right-click or long-press) and drag-to-reorder. Every edit goes through the core's
//! `WatchlistFile::apply`, the same operations the Windows and Android apps send.
//!
//! Live quotes (CryptoStream.swift, Store's quote polling): the core's stream (`cz_call stream*`) keeps the list's
//! symbols live (venue websockets for crypto, polling for the rest, faster while the window is in front); a 250 ms
//! timer reads it, updates each row's price and change in place, and flashes the price that ticked (a rounded patch behind it,
//! tinted green or red, then half as much, then fading out: the Mac's tickFlash) unless Settings > "Flash Price Changes" is off.
//! Debug hooks: CHARTIZER_FLASH=SYMBOL (keeps that row lit for screenshots), CHARTIZER_LIST_SYMBOLS=A,B,C (the current
//! list shows these symbols, not saved).

use crate::{env, fill_list, refresh_quotes, save_lists, Shared, Ui};
use adw::prelude::*;
use chartizer_core::format::fmt;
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
        if matches!(op["op"].as_str(), Some("add" | "select" | "newList")) {
            refresh_quotes(state, ui);
        }
    }
}

/// Several edits as one change (the screener's matches into a list): saved and redrawn once.
pub fn edit_many(state: &Shared, ui: &Rc<Ui>, ops: &[Value]) {
    let changed = {
        let mut st = state.borrow_mut();
        ops.iter().fold(false, |c, op| st.lists.apply(op) || c)
    };
    if changed {
        save_lists(&state.borrow().lists);
        crate::windows::lists_changed(state);
        fill_list(state, ui);
        rebuild_menu(state, ui);
        refresh_quotes(state, ui);
    }
}

/// The sidebar title: the current list's name, opening the list menu.
pub fn rebuild_menu(state: &Shared, ui: &Rc<Ui>) {
    let st = state.borrow();
    let cur = st.lists.current();
    ui.list_button.set_label(&cur.name);
    if let Some(a) = ui.actions.lookup_action("select-list").and_downcast::<gio::SimpleAction>() {
        a.set_state(&cur.id.to_variant());
    }
    // The core's watchlists menu (menus.rs), the same items on every platform; the actions act on the shown list
    // (delete-list asks first, as the item's "confirm" says).
    let items = chartizer_core::menus::watchlists(&json!({"lists": lists_json(&st), "current": cur.id, "choices": true}));
    ui.list_button.set_menu_model(Some(&core_menu(&items, &list_target)));
    drop(st);
    rebuild_tabs(state, ui);
}

fn lists_json(st: &crate::State) -> Value {
    Value::Array(st.lists.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name})).collect())
}

/// The watchlists and tab menus' items as the window's actions on the shown list.
fn list_target(id: &str) -> Option<(&'static str, String)> {
    Some(match id {
        _ if id.starts_with("list:") => ("win.select-list", id[5..].to_string()),
        "addSection" => ("win.add-section", String::new()),
        "newList" => ("win.new-list", String::new()),
        "renameList" => ("win.rename-list", String::new()),
        "deleteList" => ("win.delete-list", String::new()),
        "moveLeft" => ("win.list-up", String::new()),
        "moveRight" => ("win.list-down", String::new()),
        _ => return None,
    })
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
                tab_menu(&state, &b2, &id, x, y);
            });
        }
        b.add_controller(right);
        // Drag sideways onto another tab: the list moves to its place.
        let drag = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
        drag.connect_prepare(move |_, _, _| Some(gtk::gdk::ContentProvider::for_value(&(k as u32).to_value())));
        b.add_controller(drag);
        let drop = gtk::DropTarget::new(u32::static_type(), gtk::gdk::DragAction::MOVE);
        {
            let (state, ui) = (state.clone(), ui.clone());
            drop.connect_drop(move |_, v, _, _| {
                let Ok(from) = v.get::<u32>() else { return false };
                let id = state.borrow().lists.watchlists.get(from as usize).map(|w| w.id.clone());
                if let Some(id) = id.filter(|_| from as usize != k) {
                    edit(&state, &ui, json!({"op":"moveList","id":id,"by": k as i64 - from as i64}));
                }
                true
            });
        }
        b.add_controller(drop);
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

fn tab_menu(state: &Shared, tab: &gtk::Button, id: &str, x: f64, y: f64) {
    let items = chartizer_core::menus::list_tab(&json!({"lists": lists_json(&state.borrow()), "id": id}));
    let menu = core_menu(&items, &list_target);
    let pop = gtk::PopoverMenu::from_model(Some(&menu));
    pop.set_parent(tab);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_has_arrow(false);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

// MARK: - Collapsed sections

thread_local! {
    static TAB_STYLE: Cell<bool> = const { Cell::new(false) };
    /// CHARTIZER_COLLAPSE=SECTION,…: collapsed for this run only (CI screenshots).
    static HOOK_COLLAPSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

const COLLAPSED_KEY: &str = "watchlist.collapsed";

fn prefs_map() -> serde_json::Map<String, Value> {
    crate::user_read(crate::config_dir().join("prefs.json")).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default()
}

/// The collapsed sections, as "<list id>|<SECTION>" (prefs.json "watchlist.collapsed", the Mac's key; AI control's
/// collapse_section writes it too).
pub fn collapsed() -> HashSet<String> {
    let mut out: HashSet<String> = prefs_map().get(COLLAPSED_KEY).and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    HOOK_COLLAPSED.with(|h| out.extend(h.borrow().iter().cloned()));
    out
}

pub fn collapse_key(state: &Shared, section: &str) -> String {
    format!("{}|{}", state.borrow().lists.current().id, section.to_uppercase())
}

/// Collapses or expands a section of the shown list (saved in prefs.json).
pub fn toggle_collapsed(state: &Shared, ui: &Rc<Ui>, section: &str) {
    let k = collapse_key(state, section);
    if HOOK_COLLAPSED.with(|h| h.borrow_mut().remove(&k)) {
        fill_list(state, ui);
        stream_set(state, ui);
        return;
    }
    let mut m = prefs_map();
    let mut cur: Vec<String> = m.get(COLLAPSED_KEY).and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    if cur.contains(&k) {
        cur.retain(|x| *x != k);
    } else {
        cur.push(k);
    }
    if cur.is_empty() {
        m.remove(COLLAPSED_KEY);
    } else {
        m.insert(COLLAPSED_KEY.into(), json!(cur));
    }
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("prefs.json"), chartizer_core::prefs::file_text(&m));
    crate::undo::changed();
    fill_list(state, ui);
    // An expanded section's rows are asked for now; a collapsed one's stop.
    stream_set(state, ui);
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

fn new_id() -> String {
    watchlist::uuid_from(crate::random_bytes())
}

/// Window actions behind the list menu and the row menus.
pub fn install_actions(state: &Shared, ui: &Rc<Ui>) {
    let win = &ui.actions;
    let add = |name: &str, ty: Option<&glib::VariantTy>, f: Box<dyn Fn(Option<&glib::Variant>)>| {
        let a = gio::SimpleAction::new(name, ty);
        a.connect_activate(move |_, v| f(v));
        win.add_action(&a);
    };
    let s = |v: Option<&glib::Variant>| v.and_then(|v| v.get::<String>()).unwrap_or_default();
    macro_rules! with {
        ($body:expr) => {{
            let (state, ui) = (state.clone(), ui.clone());
            Box::new(move |v: Option<&glib::Variant>| $body(&state, &ui, v))
        }};
    }
    let str_ty = Some(glib::VariantTy::STRING);
    {
        // Stateful: the menu marks the shown list (rebuild_menu keeps the state).
        let a = gio::SimpleAction::new_stateful("select-list", str_ty, &state.borrow().lists.current().id.to_variant());
        let f = with!(|st: &Shared, ui: &Rc<Ui>, v| edit(st, ui, json!({"op":"select","id":s(v)})));
        a.connect_activate(move |_, v| f(v));
        win.add_action(&a);
    }
    add("new-list", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let (st, ui2) = (st.clone(), ui.clone());
        ask_name(ui, crate::w("newWatchlist"), "", move |n| edit(&st, &ui2, json!({"op":"newList","name":n,"id":new_id()})));
    }));
    add("rename-list", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let (id, name) = { let b = st.borrow(); (b.lists.current().id.clone(), b.lists.current().name.clone()) };
        let (st, ui2) = (st.clone(), ui.clone());
        ask_name(ui, crate::w("renameWatchlist"), &name, move |n| edit(&st, &ui2, json!({"op":"renameList","id":id,"name":n})));
    }));
    add("delete-list", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let (id, items) = { let b = st.borrow(); (b.lists.current().id.clone(), chartizer_core::menus::watchlists(&json!({"lists": lists_json(&b), "current": b.lists.current().id}))) };
        let confirm = items.as_array().into_iter().flatten().find(|i| i["id"] == "deleteList").map(|i| i["confirm"].clone()).unwrap_or_default();
        let (st, ui2) = (st.clone(), ui.clone());
        ask_confirm(ui, &confirm, move || edit(&st, &ui2, json!({"op":"deleteList","id":id})));
    }));
    add("list-up", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let id = st.borrow().lists.current().id.clone();
        edit(st, ui, json!({"op":"moveList","id":id,"by":-1}))
    }));
    add("list-down", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let id = st.borrow().lists.current().id.clone();
        edit(st, ui, json!({"op":"moveList","id":id,"by":1}))
    }));
    add("add-section", None, with!(|st: &Shared, ui: &Rc<Ui>, _v| {
        let (st, ui2) = (st.clone(), ui.clone());
        ask_name(ui, crate::w("newSection"), "", move |n| edit(&st, &ui2, json!({"op":"addSection","name":n})));
    }));
    {
        // A future's contract menus (toolbar and row): stateful, so the menu marks the contract shown.
        let a = gio::SimpleAction::new_stateful("chart-contract", str_ty, &"".to_variant());
        let f = with!(|st: &Shared, ui: &Rc<Ui>, v| {
            st.borrow_mut().s.symbol = s(v);
            crate::load(st, ui);
        });
        a.connect_activate(move |_, v| f(v));
        win.add_action(&a);
        // "ROW\nCONTRACT": the row's symbol replaced in place; the chart follows when it shows that row.
        let a = gio::SimpleAction::new_stateful("row-contract", str_ty, &"".to_variant());
        let f = with!(|st: &Shared, ui: &Rc<Ui>, v| {
            let raw = s(v);
            let Some((row, to)) = raw.split_once('\n') else { return };
            if row == to {
                return;
            }
            edit(st, ui, json!({"op":"replace","symbol":row,"with":to}));
            refresh_quotes(st, ui);
            if st.borrow().s.symbol == row {
                st.borrow_mut().s.symbol = to.to_string();
                crate::load(st, ui);
            }
        });
        a.connect_activate(move |_, v| f(v));
        win.add_action(&a);
        ROW_CONTRACT.with(|r| r.borrow_mut().push(a));
    }
    add("remove-symbol", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| edit(st, ui, json!({"op":"remove","symbol":s(v)}))));
    // "SYMBOL\nSECTION" (empty section: end of the list).
    add("to-section", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| {
        let raw = s(v);
        let (sym, sec) = raw.split_once('\n').unwrap_or((&raw, ""));
        let sec = if sec.is_empty() { Value::Null } else { json!(sec) };
        edit(st, ui, json!({"op":"moveToSection","symbol":sym,"section":sec}))
    }));
    add("compare-row", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| {
        crate::compare::add(st, ui, &s(v));
    }));
    add("section-above", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| {
        let before = s(v);
        let (st, ui2) = (st.clone(), ui.clone());
        ask_name(ui, crate::w("newSection"), "", move |n| edit(&st, &ui2, json!({"op":"addSection","name":n,"before":before})));
    }));
    add("rename-section", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| {
        let old = s(v);
        let (st, ui2) = (st.clone(), ui.clone());
        let o2 = old.clone();
        ask_name(ui, crate::w("renameSection"), &old, move |n| edit(&st, &ui2, json!({"op":"renameSection","old":o2,"name":n})));
    }));
    add("toggle-section", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| toggle_collapsed(st, ui, &s(v))));
    add("remove-section", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| edit(st, ui, json!({"op":"removeSection","name":s(v)}))));
    add("delete-section", str_ty, with!(|st: &Shared, ui: &Rc<Ui>, v| edit(st, ui, json!({"op":"deleteSection","name":s(v)}))));
}

/// The row's menu, the core's (menus.rs): a ticker's or a section header's.
fn row_menu(state: &Shared, index: usize) -> gio::Menu {
    let st = state.borrow();
    let w = st.lists.current();
    let sym = &w.symbols[index];
    if let Some(sec) = watchlist::section(sym) {
        // The core's section menu (menus.rs), the same items on every platform.
        let folded = collapsed().contains(&format!("{}|{}", w.id, sec.to_uppercase()));
        let items = chartizer_core::menus::section_header(&json!({"name": sec, "collapsed": folded}));
        let sec = sec.to_string();
        let target = |id: &str| -> Option<(&'static str, String)> {
            Some(match id {
                "toggle" => ("win.toggle-section", sec.clone()),
                "rename" => ("win.rename-section", sec.clone()),
                "addSection" => ("win.add-section", String::new()),
                "removeSection" => ("win.remove-section", sec.clone()),
                "deleteSection" => ("win.delete-section", sec.clone()),
                _ => return None,
            })
        };
        return core_menu(&items, &target);
    }
    // A ticker: the core's row menu (menus.rs), the same items as every platform's. Rows are dragged to reorder.
    let flags = crate::flags::view();
    let list = json!({"id": w.id, "symbols": w.symbols});
    let items = chartizer_core::menus::row(&json!({"symbol": sym, "list": list, "drag": true, "flags": flags}));
    let sym = sym.clone();
    drop(st);
    let target = |id: &str| -> Option<(&'static str, String)> {
        let (head, arg) = id.split_once(':').unwrap_or((id, ""));
        Some(match head {
            "compare" => ("win.compare-row", sym.clone()),
            "flag" => ("win.flag", format!("{sym}\n{arg}")),
            "flagColors" => ("win.flag-colors", String::new()),
            "unflag" => ("win.unflag", sym.clone()),
            "unflagAll" => ("win.unflag-all", String::new()),
            "editPortfolio" => ("win.portfolios", String::new()),
            "contract" => ("win.row-contract", format!("{sym}\n{arg}")),
            "section" => ("win.to-section", format!("{sym}\n{arg}")),
            "addSectionAbove" => ("win.section-above", sym.clone()),
            "remove" => ("win.remove-symbol", sym.clone()),
            _ => return None,
        })
    };
    // The row's own contract is the stateful action's state, which the menu marks.
    let current = items.as_array().into_iter().flatten().filter(|i| i["id"] == "contract").flat_map(|i| i["items"].as_array().cloned().unwrap_or_default())
        .find(|c| c["checked"] == true).and_then(|c| c["id"].as_str().and_then(|id| target(id)).map(|t| t.1));
    if let Some(cur) = current {
        ROW_CONTRACT.with(|a| a.borrow().iter().for_each(|a| a.change_state(&cur.to_variant())));
    }
    core_menu(&items, &target)
}

/// A menu the core defines (menus.rs) as a GTK menu model: a separator starts a section, a disabled item is greyed
/// out (an action the window doesn't have: GTK greys out a whole action, not one item), a checked one is marked
/// (stateful actions mark their own).
/// Asks a core menu item's "confirm" question ({title, message, button}); `then` runs on the destructive answer.
pub fn ask_confirm(ui: &Rc<Ui>, confirm: &Value, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::builder().heading(confirm["title"].as_str().unwrap_or("")).body(confirm["message"].as_str().unwrap_or("")).build();
    d.add_responses(&[("cancel", crate::w("cancel")), ("ok", confirm["button"].as_str().unwrap_or("OK"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| if r == "ok" { then() });
    d.present(Some(&ui.window));
}

pub fn core_menu(items: &Value, target: &dyn Fn(&str) -> Option<(&'static str, String)>) -> gio::Menu {
    let menu = gio::Menu::new();
    let mut sec = gio::Menu::new();
    for it in items.as_array().into_iter().flatten() {
        if it["separator"] == true {
            menu.append_section(None, &sec);
            sec = gio::Menu::new();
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
        let Some((action, arg)) = target(it["id"].as_str().unwrap_or("")) else { continue };
        // Stateful actions (a row's contract, the shown list) mark their own item.
        let label = if it["checked"] == true && !["win.row-contract", "win.select-list", "win.layout-select", "win.layout-include-symbol"].contains(&action) { format!("✓ {label}") } else { label.to_string() };
        let i = gio::MenuItem::new(Some(&label), None);
        if arg.is_empty() {
            i.set_detailed_action(action);
        } else {
            i.set_action_and_target_value(Some(action), Some(&arg.to_variant()));
        }
        sec.append_item(&i);
    }
    menu.append_section(None, &sec);
    menu
}

thread_local! {
    /// Each window's "row-contract" action: a row's menu sets their state to the row's own contract, which it marks.
    static ROW_CONTRACT: RefCell<Vec<gio::SimpleAction>> = const { RefCell::new(Vec::new()) };
}

/// A future's contract menu (the core's `contract_choices`): the front, next and third month, then the dated
/// contracts, each activating `action` with `target(symbol)`; with it, the target of the symbol's own contract (the
/// action's state, so the menu marks it). None for anything that isn't a future with other contracts.
pub fn contract_menu(symbol: &str, action: &str, target: impl Fn(&str) -> String) -> Option<(gio::Menu, String)> {
    let choices = chartizer_core::futures::contract_choices(symbol, chartizer_core::names::now());
    if choices.is_empty() {
        return None;
    }
    let menu = gio::Menu::new();
    for continuous in [true, false] {
        let sec = gio::Menu::new();
        for c in choices.iter().filter(|c| c.continuous == continuous) {
            let detail = c.detail.as_ref().map(|d| format!(" · {d}")).unwrap_or_default();
            let i = gio::MenuItem::new(Some(&format!("{}{detail} ({})", c.label, c.symbol)), None);
            i.set_action_and_target_value(Some(action), Some(&target(&c.symbol).to_variant()));
            sec.append_item(&i);
        }
        menu.append_section(None, &sec);
    }
    let current = choices.iter().find(|c| c.current).map(|c| target(&c.symbol)).unwrap_or_default();
    Some((menu, current))
}


pub fn open_row_menu(state: &Shared, row: &gtk::ListBoxRow, index: usize, x: f64, y: f64) {
    let pop = gtk::PopoverMenu::from_model(Some(&row_menu(state, index)));
    pop.set_parent(row);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_has_arrow(false);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// Right-click / long-press menu and drag-to-reorder for one row.
pub fn decorate_row(state: &Shared, ui: &Rc<Ui>, row: &gtk::ListBoxRow, index: usize) {
    let open = {
        let (state, row2) = (state.clone(), row.clone());
        move |x: f64, y: f64| open_row_menu(&state, &row2, index, x, y)
    };
    let right = gtk::GestureClick::builder().button(3).build();
    {
        let open = open.clone();
        right.connect_pressed(move |_, _, x, y| open(x, y));
    }
    row.add_controller(right);
    let long = gtk::GestureLongPress::new();
    long.connect_pressed(move |_, x, y| open(x, y));
    row.add_controller(long);
    // The Portfolios list follows the saved portfolios: its rows have a menu (Edit Portfolio…) but don't move.
    if state.borrow().lists.current().is_portfolios() {
        return;
    }

    let drag = gtk::DragSource::builder().actions(gtk::gdk::DragAction::MOVE).build();
    drag.connect_prepare(move |_, _, _| Some(gtk::gdk::ContentProvider::for_value(&(index as u32).to_value())));
    row.add_controller(drag);
    let drop = gtk::DropTarget::new(u32::static_type(), gtk::gdk::DragAction::MOVE);
    {
        let (state, ui, row2) = (state.clone(), ui.clone(), row.clone());
        drop.connect_drop(move |_, v, _, y| {
            let Ok(from) = v.get::<u32>() else { return false };
            let below = y > row2.height() as f64 / 2.0;
            let to = index + below as usize;
            if from as usize != index {
                edit(&state, &ui, json!({"op":"move","from":from,"to":to}));
            }
            true
        });
    }
    row.add_controller(drop);
}

/// The + button's popover: a symbol field and, when the list has sections, where to put it.
pub fn add_popover(state: &Shared, ui: &Rc<Ui>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let vb = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vb.set_margin_top(10);
    vb.set_margin_bottom(10);
    vb.set_margin_start(10);
    vb.set_margin_end(10);
    let entry = gtk::Entry::builder().placeholder_text(crate::w("symbolOrFormula")).width_chars(20).build();
    let sections = gtk::DropDown::from_strings(&[]);
    let add = gtk::Button::builder().label("Add").css_classes(["suggested-action"]).build();
    vb.append(&gtk::Label::builder().label(crate::w("addToWatchlist")).xalign(0.0).css_classes(["heading"]).build());
    vb.append(&entry);
    vb.append(&sections);
    vb.append(&add);
    pop.set_child(Some(&vb));
    {
        let (state, sections) = (state.clone(), sections.clone());
        pop.connect_show(move |_| {
            let secs = state.borrow().lists.current().sections();
            let mut items: Vec<String> = secs.iter().map(|s| chartizer_core::words::named("inNamed", &chartizer_core::menus::section_title(s))).collect();
            items.push(crate::w("atTheEnd").into());
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            sections.set_model(Some(&gtk::StringList::new(&refs)));
            sections.set_selected(0);
            sections.set_visible(!secs.is_empty());
        });
    }
    let go = {
        let (state, ui, entry, sections, pop) = (state.clone(), ui.clone(), entry.clone(), sections.clone(), pop.clone());
        move || {
            let sym = entry.text().to_string();
            if sym.trim().is_empty() {
                return;
            }
            let secs = state.borrow().lists.current().sections();
            let sec = secs.get(sections.selected() as usize).cloned();
            edit(&state, &ui, json!({"op":"add","symbol":sym,"section":sec}));
            entry.set_text("");
            pop.popdown();
        }
    };
    {
        let go = go.clone();
        entry.connect_activate(move |_| go());
    }
    add.connect_clicked(move |_| go());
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
pub fn set_ext(l: &gtk::Label, q: &Quote, _dark: bool) {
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

/// A move's color: the theme's up green, down red, or the dim text color when it rounds to nothing.
pub fn move_color(dir: i64, dark: bool) -> &'static str {
    match (dir.signum(), dark) {
        (1, false) => "#089981",
        (1, true) => "#4CC2A8",
        (-1, false) => "#F23645",
        (-1, true) => "#F7707B",
        (_, false) => "#787B86",
        (_, true) => "#9598A1",
    }
}

/// A row without a quote: a dash, and the core's reason under it when it gave one.
pub fn show_missing(sym: &str, price: &gtk::Label, ext: &gtk::Label) {
    let Some(why) = MISSING.with(|m| m.borrow().get(sym).cloned()) else { return };
    price.set_label("—");
    ext.set_label(&why);
    ext.set_visible(true);
}

/// The "D" (delayed, orange) / "EOD" (end of day, dim) badge after each ticker, with its tooltip (FeedDelay.swift's
/// DelayBadge; the core's feed delays in symbolNames).
pub fn delay_badges(symbols: &[String]) -> HashMap<String, (String, bool, String)> {
    let r = chartizer_ffi::call(&json!({"fn":"symbolNames","symbols":symbols,"futuresNames":true}));
    let mut out = HashMap::new();
    for (sym, e) in r.as_object().into_iter().flatten() {
        let d = &e["delay"];
        if let Some(b) = d["badge"].as_str() {
            out.insert(sym.clone(), (b.to_string(), d["kind"] == "delayed", d["tooltip"].as_str().unwrap_or("").to_string()));
        }
    }
    out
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

/// The same, for a row being built. A plain stock or ETF has none: its logo says what it is, and the row's width
/// goes to the ticker and the prices (WatchRow.subtitle on the Mac).
pub fn row_subtitle(symbol: &str, show_futures_names: bool) -> String {
    let now = chartizer_core::names::now();
    let company = matches!(chartizer_core::logo::kind(symbol, now), chartizer_core::logo::LogoKind::Remote { .. }) && chartizer_core::symbols::crypto_product(symbol).is_none();
    if company && !(show_futures_names && chartizer_core::names::futures_label(symbol, now).is_some()) {
        return String::new();
    }
    chartizer_core::names::subtitle(symbol, show_futures_names, now)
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
    let up = style["up"].as_str().unwrap_or("#089981");
    let down = style["down"].as_str().unwrap_or("#F23645");
    let strength = style["strength"].as_f64().unwrap_or(0.35);
    let half = strength * style["half"].as_f64().unwrap_or(0.45);
    let ms = style["stepMs"].as_u64().unwrap_or(180);
    let css = format!(
        ".tick-price {{ padding: 1px 6px; margin: 0 -6px; border-radius: 7px; transition: background-color {ms}ms ease-out; }}
row.flash-up-1 .tick-price {{ background-color: alpha({up}, {strength}); transition: none; }}
row.flash-up-2 .tick-price {{ background-color: alpha({up}, {half}); }}
row.flash-down-1 .tick-price {{ background-color: alpha({down}, {strength}); transition: none; }}
row.flash-down-2 .tick-price {{ background-color: alpha({down}, {half}); }}"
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
        let mut charts = vec![st.s.symbol.clone()];
        for c in &st.grid.cells {
            if !charts.contains(&c.symbol) {
                charts.push(c.symbol.clone());
            }
        }
        (st.lists.current().symbols.clone(), collapsed, charts)
    };
    let demo = env("CHARTIZER_DEMO").is_some();
    let flash = state.borrow().s.prefs.flash_ticks;
    LAST_FLASH.with(|f| f.set(Some(flash)));
    // A minimised (suspended) or hidden window asks for nothing and streams nothing until it shows again.
    let visible = !ui.window.is_suspended();
    chartizer_ffi::call(&json!({"fn":"streamSet","symbols":syms,"collapsed":collapsed,"charts":charts,"active":ui.window.is_active(),"visible":visible,"demo":demo,"flash":flash}));
    if demo {
        seed_demo(&list_symbols(state));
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
        let (state, ui) = (state.clone(), ui.clone());
        glib::spawn_future_local(async move {
            loop {
                // Not counted by ci::blocking: it waits for as long as nothing changes.
                let Ok(r) = gio::spawn_blocking(|| chartizer_ffi::call(&json!({"fn":"streamWait","ms":60_000}))).await else { break };
                apply(&state, &ui, &r);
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
fn apply(state: &Shared, ui: &Rc<Ui>, r: &Value) {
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
            crate::reload_if_stale(&st, &u);
        }
    }
    if !changed.is_empty() {
        update_rows(state, ui, &changed);
        // The other windows keep the same quotes (the rows themselves are shared by symbol).
        let qs: Vec<(String, Quote)> = { let st = state.borrow(); changed.iter().filter_map(|s| st.quotes.get(s).map(|q| (s.clone(), q.clone()))).collect() };
        for (o, _) in crate::windows::others(state) {
            o.borrow_mut().quotes.extend(qs.iter().cloned());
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
        let ms = r["style"]["stepMs"].as_u64().unwrap_or(180);
        for (sym, dir) in f {
            flash(sym, dir == "up", ms);
        }
    }
}

/// Puts the latest quote (and name, which the quote may have brought) into each row of these symbols.
fn update_rows(state: &Shared, _ui: &Rc<Ui>, syms: &[String]) {
    let dark = state.borrow().s.chart.theme.dark;
    for sym in syms {
        let Some(q) = state.borrow().quotes.get(sym).cloned() else { continue };
        let sub = subtitle(state, sym);
        ROWS.with(|r| {
            for w in r.borrow().get(sym).into_iter().flatten() {
                w.price.set_label(&fmt(q.price));
                set_ext(&w.ext, &q, dark);
                w.change.set_markup(&change_markup(&q, dark));
                w.subtitle.set_label(&sub);
                w.subtitle.set_visible(!sub.is_empty());
            }
        });
    }
    crate::toolbar::quote(state, _ui);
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

fn set_level(sym: &str, class: Option<String>) {
    ROWS.with(|r| {
        for w in r.borrow().get(sym).into_iter().flatten() {
            for c in FLASH_CLASSES {
                w.row.remove_css_class(c);
            }
            if let Some(c) = &class {
                w.row.add_css_class(c);
            }
        }
    });
}

/// Debug hook CHARTIZER_LIST_SYMBOLS=A,B,C: the current list shows these (in memory only).
pub fn list_symbols_hook(state: &Shared) {
    let Some(l) = env("CHARTIZER_LIST_SYMBOLS") else { return };
    let syms: Vec<String> = l.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut st = state.borrow_mut();
    let i = st.lists.current_index();
    st.lists.watchlists[i].symbols = syms;
}
