//! The watchlist beside the chart: the core's view of the shown list (list_ui.rs `view`), its menus and what each item, key
//! or drag does (`listMenu`, `listRun`), and its rows' prices, names and tick flashes as the core tells them (app.rs `take`).

use crate::widgets::{list, text};
use crate::{app, flags, logos, menus, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What a row is of, and what live prices update in place.
pub struct Row {
    symbol: String,
    section: Option<String>,
    row: gtk::ListBoxRow,
    price: gtk::Label,
    change: gtk::Label,
    subtitle: gtk::Label,
    /// "post 231.40" under the price; or why there is none.
    ext: gtk::Label,
    delay: gtk::Label,
}

// MARK: - Width

/// The list as wide as the core has it (`to`: as dragged) in a window this wide.
pub fn fit_width(split: &adw::OverlaySplitView, to: Option<f64>) {
    let total = split.width();
    if total > 0 {
        let w = chartizer_ffi::call(&json!({"fn": "watchlistWidth", "total": total, "to": to}))["width"].as_f64().unwrap_or_default();
        split.set_min_sidebar_width(w);
        split.set_max_sidebar_width(w);
        split.set_sidebar_width_fraction(1.0);
    }
}

/// The sidebar with a strip along its left edge to drag it wider or narrower.
pub fn resizable(side: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let strip = gtk::Box::builder().width_request(6).halign(gtk::Align::Start).build();
    strip.set_cursor_from_name(Some("col-resize"));
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_update(|g, dx, _| {
        let Some(strip) = g.widget() else { return };
        let Some(split) = strip.ancestor(adw::OverlaySplitView::static_type()).and_downcast::<adw::OverlaySplitView>() else { return };
        // (The strip moves along with the sidebar.)
        if let Some(edge) = strip.compute_point(&split, &gtk::graphene::Point::new(dx as f32, 0.0)) {
            fit_width(&split, Some((split.width() as f32 - edge.x()) as f64));
        }
    });
    drag.connect_drag_end(|_, _, _| crate::windows::all().iter().for_each(|u| fit_width(&u.split, None)));
    strip.add_controller(drag);
    let over = gtk::Overlay::builder().child(side).build();
    over.add_overlay(&strip);
    over
}

// MARK: - The rows

/// The shown list as the core has it now.
pub fn show(ui: &Rc<Ui>) {
    let v = ui.here(json!({"fn": "listView"}));
    if *ui.list_view.borrow() == v {
        return;
    }
    ui.list_view.replace(v.clone());
    ui.list_button.set_label(text(&v, "name"));
    ui.add_button.set_tooltip_text(v["add"]["label"].as_str());
    show_tabs(ui, &v);
    ui.list.remove_all();
    if v["count"] == 0 {
        let empty = adw::StatusPage::builder().icon_name("view-list-symbolic").title(text(&v, "emptyTitle")).description(crate::esc(text(&v, "emptyText"))).css_classes(["compact"]).build();
        ui.list.set_placeholder(Some(&empty));
    }
    let rows: Vec<Row> = list(&v, "rows").map(|r| if r["section"].is_string() { header(ui, r) } else { ticker(r) }).collect();
    for (k, r) in rows.iter().enumerate() {
        ui.list.append(&r.row);
        let u = ui.clone();
        menus::pressed(&r.row, move |_, at| open_row_menu(&u, k, at));
        // The Portfolios list follows the saved portfolios: its rows have a menu (Edit Portfolio…) but don't move.
        if v["readOnly"] != true {
            let (u, row) = (ui.clone(), r.row.clone());
            movable(&r.row, "row", k, move |from, y| {
                let below = y > row.height() as f64 / 2.0;
                run_item(&u, json!("moveRows"), &json!({"from": [from], "to": k + below as usize}));
            });
        }
    }
    ui.rows.replace(rows);
    fill_rows(ui, None);
    select_current(ui);
}

/// A section's header: a chevron and the name; a click collapses or expands it.
fn header(ui: &Rc<Ui>, r: &Value) -> Row {
    let (sec, hidden) = (text(r, "section").to_string(), r["collapsed"] == true);
    let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).margin_top(10).margin_start(8).build();
    hb.append(&gtk::Image::builder().icon_name(if hidden { "pan-end-symbolic" } else { "pan-down-symbolic" }).pixel_size(12).css_classes(["dim-label"]).build());
    hb.append(&gtk::Label::builder().label(text(r, "title")).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
    let row = gtk::ListBoxRow::builder().child(&hb).activatable(false).selectable(false).tooltip_text(crate::w(if hidden { "expandSection" } else { "collapseSection" })).build();
    let click = gtk::GestureClick::builder().button(1).build();
    let (u, s) = (ui.clone(), sec.clone());
    click.connect_released(move |_, _, _, _| _ = run_item(&u, json!("toggle"), &json!({"section": s})));
    row.add_controller(click);
    let l = gtk::Label::default;
    Row { symbol: String::new(), section: Some(sec), row, price: l(), change: l(), subtitle: l(), ext: l(), delay: l() }
}

/// A ticker over its name ("Corn · Dec 2026" for futures), then its price and change.
fn ticker(r: &Value) -> Row {
    let symbol = text(r, "symbol").to_string();
    let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_start(12).margin_end(12).margin_top(3).margin_bottom(3).build();
    // The marker at the row's left edge (the logo stays where it is on the other rows).
    if let Some(hex) = r["flag"].as_str() {
        hb.set_margin_start(1);
        hb.append(&flags::marker(hex));
    }
    hb.append(&logos::widget(&symbol, 20));
    let names = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let top = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(3).build();
    top.append(&gtk::Label::builder().label(text(r, "display")).xalign(0.0).width_chars(5).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build());
    let delay = badge(&Value::Null);
    top.append(&delay);
    let subtitle = gtk::Label::builder().xalign(0.0).visible(false).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build();
    names.append(&top);
    names.append(&subtitle);
    hb.append(&names);
    let price = gtk::Label::builder().xalign(1.0).halign(gtk::Align::End).css_classes(["numeric", "tick-price"]).build();
    let ext = gtk::Label::builder().xalign(1.0).visible(false).css_classes(["caption", "dim-label", "numeric"]).build();
    let last = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    last.append(&price);
    last.append(&ext);
    let change = gtk::Label::builder().xalign(1.0).width_chars(CHANGE_CHARS).css_classes(["numeric"]).build();
    hb.append(&last);
    hb.append(&change);
    let row = gtk::ListBoxRow::builder().child(&hb).build();
    Row { symbol, section: None, row, price, change, subtitle, ext, delay }
}

/// The rows' prices, names and marks as the core last told them (`only`: of these symbols).
pub fn fill_rows(ui: &Ui, only: Option<&[String]>) {
    let dark = adw::StyleManager::default().is_dark();
    for r in ui.rows.borrow().iter().filter(|r| r.section.is_none() && only.is_none_or(|o| o.contains(&r.symbol))) {
        let Some(q) = app::row(&r.symbol) else { continue };
        r.price.set_label(text(&q, "price"));
        r.change.set_markup(&change_markup(&q, dark));
        for (l, t) in [(&r.ext, text(&q, "ext")), (&r.subtitle, text(&q, "name"))] {
            l.set_label(t);
            l.set_visible(!t.is_empty());
        }
        set_badge(&r.delay, &q["delay"]);
        r.row.set_tooltip_text(q["tip"].as_str());
    }
}

/// A move's color: the core's up green or down red, or the dim text color when it rounds to nothing.
pub fn move_color(dir: i64, dark: bool) -> &'static str {
    match (dir.signum(), dark) {
        (1, _) => chartizer_core::theme::palette::UP,
        (-1, _) => chartizer_core::theme::palette::DOWN,
        _ => chartizer_core::format::secondary(dark),
    }
}

/// A quote's change in its color, with the pre / post-market move under it, lined up with "post 814.25" under the price.
pub fn change_markup(q: &Value, dark: bool) -> String {
    let part = |t: &str, dir: &str, size: &str| format!("<span{size} foreground=\"{}\">{}</span>", move_color(q[dir].as_i64().unwrap_or(0), dark), text(q, t));
    let day = part("change", "dir", "");
    if q["extChange"].is_string() { format!("{day}\n{}", part("extChange", "extDir", " size=\"small\"")) } else { day }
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
pub fn select_current(ui: &Ui) {
    let symbol = ui.symbol();
    match ui.rows.borrow().iter().find(|r| r.symbol == symbol && r.section.is_none()) {
        Some(r) if ui.list.selected_row().as_ref() != Some(&r.row) => ui.list.select_row(Some(&r.row)),
        Some(_) => {}
        None => ui.list.unselect_all(),
    }
}

/// The symbol of a row of the list.
pub fn symbol_of(ui: &Ui, row: &gtk::ListBoxRow) -> Option<String> {
    ui.rows.borrow().get(row.index() as usize).filter(|r| r.section.is_none()).map(|r| r.symbol.clone())
}

// MARK: - Menus

/// A watchlist menu's items; `about`: what it is of (a row's symbol, a section, a list).
pub fn menu_items(ui: &Ui, menu: &str, about: &Value) -> Value {
    let mut ask = about.clone();
    (ask["fn"], ask["menu"]) = (json!("listMenu"), json!(menu));
    ui.here(ask)["items"].take()
}

/// Runs a watchlist menu's item, a key or a drag (list_ui.rs `run`) on what it is about; the core does it, and what comes
/// back says what is left to show. False when it wasn't done (it says why).
pub fn run_item(ui: &Rc<Ui>, id: Value, about: &Value) -> bool {
    let mut v = about.clone();
    (v["fn"], v["id"]) = (json!("listRun"), id.clone());
    let r = ui.here(v);
    if r["ask"].is_object() {
        let (u, about) = (ui.clone(), about.clone());
        menus::ask_name(&ui.window, &r["ask"], move |n| {
            let mut about = about.clone();
            about["name"] = json!(n);
            run_item(&u, id.clone(), &about);
        });
        return true;
    }
    if let Some(why) = r["problem"].as_str() {
        ui.toast.add_toast(crate::toast(why));
    }
    if r["done"] == true {
        crate::search::close(ui);
    }
    // It shows on the chart: the panel over it closes.
    if let Some(d) = ui.window.visible_dialog().filter(|_| r["close"] == true) {
        d.close();
    }
    match r["panel"].as_str() {
        Some("flagColors") => flags::colors_dialog(ui),
        Some(p) => ui.open(p, &Value::Null),
        None => {}
    }
    r["problem"].is_null()
}

// MARK: - Tab strip

const TAB_CSS: &str = "
.list-tabs button.list-tab { border-radius: 999px; min-height: 22px; padding: 0 10px; font-size: 0.9em; background-color: alpha(currentColor, 0.10); }
.list-tabs button.list-tab.current { background-color: @window_fg_color; color: @window_bg_color; font-weight: bold; }
";

/// The lists side by side above the rows (the Mac's tab strip): a click shows a list, a drag sideways reorders,
/// right-click for its menu (the core's: Move Left, Move Right, Rename…, Delete).
fn show_tabs(ui: &Rc<Ui>, v: &Value) {
    crate::widgets::css(TAB_CSS);
    crate::widgets::clear(&ui.list_tabs);
    let ids: Rc<Vec<String>> = Rc::new(list(v, "lists").map(|l| text(l, "id").to_string()).collect());
    for (k, l) in list(v, "lists").enumerate() {
        let on = l["id"] == v["id"];
        let b = gtk::Button::builder().label(text(l, "name")).css_classes(["flat", "list-tab"]).tooltip_text(crate::w("rowHelp")).build();
        if on {
            b.add_css_class("current");
        }
        let (u, id) = (ui.clone(), format!("list:{}", ids[k]));
        b.connect_clicked(move |_| _ = run_item(&u, json!(id), &json!({})));
        let (u, r, of) = (ui.clone(), ui.clone(), json!({"list": ids[k]}));
        let about = of.clone();
        menus::on(&b, move || menu_items(&u, "tab", &of), move |it| _ = run_item(&r, it["id"].clone(), &about));
        // Drag sideways onto another tab: the list moves to its place.
        let (u, all) = (ui.clone(), ids.clone());
        movable(&b, "list", k, move |from, _| _ = run_item(&u, json!("moveList"), &json!({"list": all.get(from), "to": k})));
        ui.list_tabs.append(&b);
        if on {
            // The shown list's tab scrolled into view.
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

/// The list's clicks and keys, and its menus.
pub fn install(ui: &Rc<Ui>) {
    let (u, r) = (ui.clone(), ui.clone());
    menus::hang(&ui.list_button, move || menu_items(&u, "lists", &json!({})), move |it| _ = run_item(&r, it["id"].clone(), &json!({})));
    // Right-click below the rows: the list's own menu.
    let u = ui.clone();
    menus::pressed(&ui.list, move |on, at| {
        if u.list.row_at_y(at.1 as i32).is_none() {
            let r = u.clone();
            menus::popup(on, &menu_items(&u, "area", &json!({})), at, move |it| _ = run_item(&r, it["id"].clone(), &json!({})));
        }
    });
    let u = ui.clone();
    ui.list.connect_row_activated(move |_, row| {
        if let Some(s) = symbol_of(&u, row) {
            u.does(json!({"op": "symbol", "symbol": s}));
        }
    });
    // Its own keys, by the core's names: the row above or below, the picked one's flag, and remove it.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let u = ui.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(id) = ["previousSymbol", "nextSymbol", "flag", "removeRow"].into_iter().find(|id| crate::shortcuts::pressed(id, key, mods)) else {
            return glib::Propagation::Proceed;
        };
        // After the key: the rows may be made anew.
        let u = u.clone();
        glib::idle_add_local_once(move || {
            let symbol = u.list.selected_row().and_then(|r| symbol_of(&u, &r));
            run_item(&u, json!(id), &json!({"symbol": symbol}));
            u.show_now();
            if let Some(r) = u.list.selected_row() {
                r.grab_focus();
            }
        });
        glib::Propagation::Stop
    });
    ui.list.add_controller(keys);
    // The + button: what the core gives it for the shown list, a symbol to add (the popover) or a new portfolio.
    let pop = add_popover(ui);
    pop.set_parent(&ui.add_button);
    let u = ui.clone();
    ui.add_button.connect_clicked(move |_| {
        let id = u.list_view.borrow()["add"]["id"].clone();
        if id == "addSymbol" {
            pop.popup();
        } else {
            run_item(&u, id, &json!({}));
        }
    });
}

/// The menu of a row, the core's (list_ui.rs): a ticker's or a section header's.
pub fn open_row_menu(ui: &Rc<Ui>, k: usize, at: (f64, f64)) {
    let Some((row, menu, about)) = ui.rows.borrow().get(k).map(|r| match &r.section {
        Some(s) => (r.row.clone(), "section", json!({"section": s})),
        None => (r.row.clone(), "row", json!({"symbol": r.symbol})),
    }) else { return };
    let u = ui.clone();
    menus::popup(&row, &menu_items(ui, menu, &about), at, move |it| _ = run_item(&u, it["id"].clone(), &about));
}

/// The + button's popover: a symbol field and, when the list has sections, where to put it.
fn add_popover(ui: &Rc<Ui>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let vb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(10).margin_bottom(10).margin_start(10).margin_end(10).build();
    let field = crate::panel_symbol::entry(crate::w("symbolOrFormula"));
    let sections = gtk::DropDown::from_strings(&[]);
    let add = gtk::Button::builder().label(crate::w("add")).css_classes(["suggested-action"]).build();
    vb.append(&gtk::Label::builder().label(crate::w("addToWatchlist")).xalign(0.0).css_classes(["heading"]).build());
    vb.append(&field);
    vb.append(&sections);
    vb.append(&add);
    pop.set_child(Some(&vb));
    let (u, to) = (ui.clone(), sections.clone());
    pop.connect_show(move |_| {
        let v = u.list_view.borrow();
        let labels: Vec<&str> = list(&v, "places").map(|p| text(p, "label")).collect();
        to.set_model(Some(&gtk::StringList::new(&labels)));
        to.set_selected(0);
        to.set_visible(labels.len() > 1);
    });
    let matches = {
        let (u, entry, pop) = (ui.clone(), field.clone(), pop.clone());
        let pick = move |sym: String| {
            let id = u.list_view.borrow()["places"][sections.selected() as usize]["id"].clone();
            if run_item(&u, id, &json!({"symbol": sym})) {
                entry.set_text("");
                pop.popdown();
            }
        };
        crate::panel_symbol::suggest(&field, None, pick, |_| ()).0
    };
    vb.insert_child_after(&matches, Some(&field));
    add.connect_clicked(move |_| field.emit_by_name::<()>("activate", &[]));
    pop
}

// MARK: - Tick flashes

thread_local! {
    /// Each symbol's latest flash, so an older one's steps stop when a new tick comes.
    static FLASH: RefCell<HashMap<String, u64>> = RefCell::default();
}

const FLASH_CLASSES: [&str; 4] = ["flash-up-1", "flash-up-2", "flash-down-1", "flash-down-2"];

fn install_css(style: &Value) {
    let up = style["up"].as_str().unwrap_or("");
    let down = style["down"].as_str().unwrap_or("");
    let strength = style["strength"].as_f64().unwrap_or(0.0);
    let half = strength * style["half"].as_f64().unwrap_or(0.0);
    let ms = style["stepMs"].as_u64().unwrap_or(0);
    crate::widgets::css(&format!(
        ".tick-price {{ padding: 1px 6px; margin: 0 -6px; border-radius: 7px; transition: background-color {ms}ms ease-out; }}
.tick-price.flash-up-1 {{ background-color: alpha({up}, {strength}); transition: none; }}
.tick-price.flash-up-2 {{ background-color: alpha({up}, {half}); }}
.tick-price.flash-down-1 {{ background-color: alpha({down}, {strength}); transition: none; }}
.tick-price.flash-down-2 {{ background-color: alpha({down}, {half}); }}"
    ));
}

/// The prices that just moved: a rounded patch behind each, tinted green or red for a step, then half as much, then
/// fading out (the CSS transition). Debug hook CHARTIZER_FLASH=SYMBOL keeps that one lit.
pub fn flash(news: &Value) {
    let Some(f) = news["flash"].as_object().filter(|f| !f.is_empty()) else { return };
    install_css(&news["style"]);
    let step = std::time::Duration::from_millis(news["style"]["stepMs"].as_u64().unwrap_or(0));
    for (sym, dir) in f {
        let turn = FLASH.with_borrow_mut(|g| {
            let n = g.entry(sym.clone()).or_default();
            *n += 1;
            *n
        });
        let (sym, dir) = (sym.clone(), dir.as_str().unwrap_or_default().to_string());
        set_level(&sym, Some(&format!("flash-{dir}-1")));
        if crate::env("CHARTIZER_FLASH").as_deref() == Some(sym.as_str()) {
            continue;
        }
        let latest = move |s: &str| FLASH.with_borrow(|g| g.get(s) == Some(&turn));
        glib::timeout_add_local_once(step, move || {
            if !latest(&sym) {
                return;
            }
            set_level(&sym, Some(&format!("flash-{dir}-2")));
            glib::timeout_add_local_once(step, move || {
                if latest(&sym) {
                    set_level(&sym, None);
                }
            });
        });
    }
}

/// The step's tint behind the symbol's prices: its rows' and the header's.
fn set_level(sym: &str, class: Option<&str>) {
    for ui in crate::windows::all() {
        let rows = ui.rows.borrow();
        let header = (ui.symbol() == sym).then_some(&ui.bar.price);
        for p in rows.iter().filter(|r| r.symbol == sym).map(|r| &r.price).chain(header) {
            FLASH_CLASSES.iter().for_each(|c| p.remove_css_class(c));
            if let Some(c) = class {
                p.add_css_class(c);
            }
        }
    }
}
