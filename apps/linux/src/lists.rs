//! The watchlist beside the chart: the core's view of the shown list (list_ui.rs `view`), its menus and edits (`listMenu`,
//! `listRun`, `listApply`), and its rows' prices, names and tick flashes as the core tells them (app.rs `take`).

use crate::widgets::{list, text};
use crate::{app, flags, logos, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// A row's place in the whole list, what it is of, and what live prices update in place.
pub struct Row {
    index: usize,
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

/// One edit of the lists (watchlist.rs `apply`); every tab shows it once the core tells.
fn edit(op: Value) {
    chartizer_ffi::call(&json!({"fn": "listApply", "op": op}));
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
    let mut v = ui.here(json!({"fn": "listView", "platform": "linux"}));
    v["flagged"] = flags::view()["flags"].take();
    if *ui.list_view.borrow() == v {
        return;
    }
    ui.list_view.replace(v.clone());
    ui.list_button.set_label(text(&v, "name"));
    ui.add_button.set_tooltip_text(v["add"]["label"].as_str());
    let items = menu_items(ui, json!({"menu": "lists", "choices": true}));
    ui.list_button.set_menu_model(Some(&list_menu(ui, "list-pick", &items, &json!({}))));
    show_tabs(ui, &v);
    ui.list.remove_all();
    if v["count"] == 0 {
        let empty = adw::StatusPage::builder().icon_name("view-list-symbolic").title(text(&v, "emptyTitle")).description(crate::esc(text(&v, "emptyText"))).css_classes(["compact"]).build();
        ui.list.set_placeholder(Some(&empty));
    }
    let rows: Vec<Row> = list(&v, "rows").map(|r| if r["section"].is_string() { header(ui, r) } else { ticker(r, v["flagged"][text(r, "symbol").to_uppercase()]["hex"].as_str()) }).collect();
    for (k, r) in rows.iter().enumerate() {
        ui.list.append(&r.row);
        let u = ui.clone();
        menu_on(&r.row, move |_, x, y| open_row_menu(&u, k, x, y));
        // The Portfolios list follows the saved portfolios: its rows have a menu (Edit Portfolio…) but don't move.
        if v["readOnly"] != true {
            let (index, row) = (r.index, r.row.clone());
            movable(&r.row, "row", index, move |from, y| {
                let below = y > row.height() as f64 / 2.0;
                edit(json!({"op": "move", "from": from, "to": index + below as usize}));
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
    hb.append(&gtk::Label::builder().label(&sec).xalign(0.0).css_classes(["caption-heading", "dim-label"]).build());
    let row = gtk::ListBoxRow::builder().child(&hb).activatable(false).selectable(false).tooltip_text(crate::w(if hidden { "expandSection" } else { "collapseSection" })).build();
    let click = gtk::GestureClick::builder().button(1).build();
    let (u, s) = (ui.clone(), sec.clone());
    click.connect_released(move |_, _, _, _| {
        run_item(&u, json!({"id": "toggle", "section": s}));
    });
    row.add_controller(click);
    let l = gtk::Label::default;
    Row { index: r["index"].as_u64().unwrap_or(0) as usize, symbol: String::new(), section: Some(sec), row, price: l(), change: l(), subtitle: l(), ext: l(), delay: l() }
}

/// A ticker over its name ("Corn · Dec 2026" for futures), then its price and change; `flag`: the color of its marker.
fn ticker(r: &Value, flag: Option<&str>) -> Row {
    let symbol = text(r, "symbol").to_string();
    let hb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_start(12).margin_end(12).margin_top(3).margin_bottom(3).build();
    // The marker at the row's left edge (the logo stays where it is on the other rows).
    if let Some(hex) = flag {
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
    Row { index: r["index"].as_u64().unwrap_or(0) as usize, symbol, section: None, row, price, change, subtitle, ext, delay }
}

/// The rows' prices, names and marks as the core last told them (`only`: of these symbols); a row without a price says why.
pub fn fill_rows(ui: &Ui, only: Option<&[String]>) {
    let dark = adw::StyleManager::default().is_dark();
    for r in ui.rows.borrow().iter().filter(|r| r.section.is_none() && only.is_none_or(|o| o.contains(&r.symbol))) {
        let Some(q) = app::row(&r.symbol) else { continue };
        let why = q["missing"].as_str();
        r.price.set_label(if why.is_some() { "—" } else { text(&q, "price") });
        r.change.set_markup(&change_markup(&q, dark));
        for (l, t) in [(&r.ext, why.unwrap_or(text(&q, "ext"))), (&r.subtitle, text(&q, "name"))] {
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
        (1, _) => chartizer_core::fin_view::GREEN,
        (-1, _) => chartizer_core::fin_view::RED,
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

/// The row above or below the chart's symbol on the chart.
pub fn step(ui: &Rc<Ui>, back: bool) {
    ui.here(json!({"fn": "listStep", "symbol": ui.symbol(), "back": back}));
    ui.show_now();
    if let Some(r) = ui.list.selected_row() {
        r.grab_focus();
    }
}

// MARK: - Menus

/// A watchlist menu's items for what is asked about.
pub fn menu_items(ui: &Ui, mut ask: Value) -> Value {
    ask["fn"] = json!("listMenu");
    ui.here(ask)["items"].take()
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

/// Runs a watchlist menu's item: `{"id", "symbol"?, "section"?, "list"?, "confirm"?}`, after the question it comes with. The
/// core does it (list_ui.rs `run`, effects.rs); what comes back says what is left to show. False when it wasn't done (it
/// says why).
pub fn run_item(ui: &Rc<Ui>, mut v: Value) -> bool {
    let confirm = v["confirm"].take();
    if confirm.is_object() {
        let u = ui.clone();
        ask_confirm(&ui.window, &confirm, move || {
            run_item(&u, v.clone());
        });
        return true;
    }
    v["fn"] = json!("listRun");
    let r = ui.here(v.clone());
    if r["ask"].is_object() {
        let u = ui.clone();
        ask_name(ui, text(&r["ask"], "title"), text(&r["ask"], "name"), move |n| {
            let mut v = v.clone();
            v["name"] = json!(n);
            run_item(&u, v);
        });
        return true;
    }
    if let Some(why) = r["problem"].as_str() {
        ui.toast.add_toast(crate::toast(why));
    }
    if r["done"] == true || r["open"].is_string() {
        crate::search::close(ui);
    }
    // It shows on the chart: the panel over it closes.
    if let Some(d) = ui.window.visible_dialog().filter(|_| r["close"] == true) {
        d.close();
    }
    match r["panel"].as_str() {
        Some("search") => crate::toolbar::search(ui, Some("")),
        Some("portfolio") => crate::portfolios::open(ui),
        Some("flagColors") => flags::colors_dialog(ui),
        _ => {}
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
        let id = ids[k].clone();
        b.connect_clicked(move |_| edit(json!({"op": "select", "id": id})));
        let right = gtk::GestureClick::builder().button(3).build();
        let (u, id, on_tab) = (ui.clone(), ids[k].clone(), b.clone());
        right.connect_pressed(move |_, _, x, y| {
            let items = menu_items(&u, json!({"menu": "tab", "list": id}));
            popup_menu(&on_tab, &list_menu(&u, "list-pick", &items, &json!({"list": id})), x, y);
        });
        b.add_controller(right);
        // Drag sideways onto another tab: the list moves to its place.
        let all = ids.clone();
        movable(&b, "list", k, move |from, _| {
            if let Some(id) = all.get(from) {
                edit(json!({"op": "moveList", "id": id, "by": k as i64 - from as i64}));
            }
        });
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

/// A menu at (x, y) of `on`, let go when it closes.
pub fn popup_menu(on: &impl IsA<gtk::Widget>, menu: &gio::Menu, x: f64, y: f64) -> gtk::PopoverMenu {
    let pop = gtk::PopoverMenu::from_model(Some(menu));
    pop.set_parent(on);
    pop.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.set_has_arrow(false);
    pop.set_halign(gtk::Align::Start);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
    pop
}

/// Runs `open` with the widget and the point of a right click on it, or of a long press.
pub fn menu_on<R>(on: &impl IsA<gtk::Widget>, open: impl Fn(&gtk::Widget, f64, f64) -> R + Clone + 'static) {
    let right = gtk::GestureClick::builder().button(3).build();
    let o = open.clone();
    right.connect_pressed(move |g, _, x, y| if let Some(w) = g.widget() { o(&w, x, y); });
    on.add_controller(right);
    let long = gtk::GestureLongPress::new();
    long.connect_pressed(move |g, x, y| if let Some(w) = g.widget() { open(&w, x, y); });
    on.add_controller(long);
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

/// The question a desk's answer asks before a step ("ask" for a name, "confirm"), then that step (`act`: its op and
/// arguments).
pub fn ask_step(ui: &Rc<Ui>, r: &Value, act: impl Fn(&str, Value) + 'static) {
    let op = |q: &Value| q["op"].as_str().unwrap_or("").to_string();
    if r["ask"].is_object() {
        let (q, op) = (&r["ask"], op(&r["ask"]));
        ask_name(ui, q["title"].as_str().unwrap_or(""), q["name"].as_str().unwrap_or(""), move |n| act(&op, json!({"name": n})));
    } else if r["confirm"].is_object() {
        let op = op(&r["confirm"]);
        ask_confirm(&ui.window, &r["confirm"], move || act(&op, json!({})));
    }
}

/// Asks a core menu item's "confirm" question ({title, message, button}); `then` runs on the destructive answer.
pub fn ask_confirm(on: &impl IsA<gtk::Widget>, confirm: &Value, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::builder().heading(confirm["title"].as_str().unwrap_or("")).body(confirm["message"].as_str().unwrap_or("")).build();
    d.add_responses(&[("cancel", crate::w("cancel")), ("ok", confirm["button"].as_str().unwrap_or(crate::w("ok")))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| if r == "ok" { then() });
    d.present(Some(on));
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

/// The window's actions behind the watchlist's menus (each item's target is what `run_item` takes), and the list's clicks
/// and keys.
pub fn install(ui: &Rc<Ui>) {
    let ty = Some(glib::VariantTy::STRING);
    let given = |v: Option<&glib::Variant>| v.and_then(|v| v.get::<String>()).unwrap_or_default();
    // The stateful ones mark the shown list, a row's contract and the chart's contract.
    for (name, marks) in [("list-item", false), ("list-pick", true), ("row-pick", true), ("chart-contract", true)] {
        let a = if marks { gio::SimpleAction::new_stateful(name, ty, &"".to_variant()) } else { gio::SimpleAction::new(name, ty) };
        let u = ui.clone();
        a.connect_activate(move |_, v| match name {
            "chart-contract" => _ = u.does(json!({"op": "symbol", "symbol": given(v)})),
            _ => _ = run_item(&u, serde_json::from_str(&given(v)).unwrap_or_default()),
        });
        ui.actions.add_action(&a);
    }
    // Right-click below the rows: the list's own menu.
    let right = gtk::GestureClick::builder().button(3).build();
    let u = ui.clone();
    right.connect_pressed(move |_, _, x, y| {
        if u.list.row_at_y(y as i32).is_none() {
            popup_menu(&u.list, &list_menu(&u, "list-pick", &menu_items(&u, json!({"menu": "area"})), &json!({})), x, y);
        }
    });
    ui.list.add_controller(right);
    let u = ui.clone();
    ui.list.connect_row_activated(move |_, row| {
        if let Some(s) = symbol_of(&u, row) {
            u.does(json!({"op": "symbol", "symbol": s}));
        }
    });
    // Its own keys: the row above or below on the chart, the selected symbol's flag, and remove it.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let u = ui.clone();
    keys.connect_key_pressed(move |_, key, _, mods| {
        let is = |id: &str| crate::shortcuts::pressed(id, key, mods);
        if is("previousSymbol") || is("nextSymbol") {
            step(&u, is("previousSymbol"));
            return glib::Propagation::Stop;
        }
        let (flag, remove) = (is("flag"), is("removeRow"));
        let Some(sym) = u.list.selected_row().and_then(|r| symbol_of(&u, &r)).filter(|_| flag || remove) else { return glib::Propagation::Proceed };
        let u = u.clone();
        glib::idle_add_local_once(move || {
            if flag {
                crate::flags::toggle(&sym);
            } else {
                run_item(&u, json!({"id": "remove", "symbol": sym}));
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
            run_item(&u, json!({"id": id}));
        }
    });
}

/// The menu of a row, the core's (list_ui.rs): a ticker's or a section header's. Rows are dragged to reorder.
pub fn open_row_menu(ui: &Rc<Ui>, k: usize, x: f64, y: f64) {
    let Some((row, ask, about)) = ui.rows.borrow().get(k).map(|r| match &r.section {
        Some(s) => (r.row.clone(), json!({"menu": "section", "section": s}), json!({"section": s})),
        None => (r.row.clone(), json!({"menu": "row", "symbol": r.symbol, "drag": true}), json!({"symbol": r.symbol})),
    }) else { return };
    popup_menu(&row, &list_menu(ui, "row-pick", &menu_items(ui, ask), &about), x, y);
}

/// The toolbar's contract menu for the chart's symbol, its own contract marked; None for anything but a future with others.
pub fn contract_menu(ui: &Rc<Ui>, symbol: &str) -> Option<gio::Menu> {
    let items = menu_items(ui, json!({"menu": "contract", "symbol": symbol}));
    let on = items.as_array().filter(|i| !i.is_empty())?.iter().find(|i| i["checked"] == true).map(|i| text(i, "id"));
    if let Some(a) = ui.actions.lookup_action("chart-contract") {
        a.change_state(&on.unwrap_or_default().to_variant());
    }
    Some(core_menu(&items, &|it| Some(("win.chart-contract".into(), text(it, "id").to_string()))))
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
            if run_item(&u, json!({"id": id, "symbol": sym})) {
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
