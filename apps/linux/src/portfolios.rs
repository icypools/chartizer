//! Portfolios (PortfolioView): the saved list (a click shows one; Chart opens it as "PF:NAME"), and the editor:
//! name, holdings (symbol, weight, long / short, currency), start date and value, rebalancing, dividends, base
//! currency, the weights check and what it's worth now. portfolios.json is in the Swift shape; the core applies every
//! edit (portfolioEdit) and keeps the Portfolios watchlist in step.

use crate::{config_dir, fill_list, load, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

fn path() -> std::path::PathBuf {
    config_dir().join("portfolios.json")
}

pub fn read() -> String {
    crate::user_read(path()).unwrap_or_default()
}

/// At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes.
pub fn init() {
    chartizer_ffi::call(&json!({"fn": "setPortfolios", "file": read()}));
}

struct Ed {
    file: String,
    id: Option<String>,
    view: Value,
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    let ed = Rc::new(RefCell::new(Ed { file: read(), id: None, view: Value::Null }));
    // Opened on a portfolio chart: that one.
    let sym = state.borrow().s.symbol.clone();
    if sym.to_uppercase().starts_with("PF") {
        let v = chartizer_ffi::call(&json!({"fn": "portfolioView", "file": ed.borrow().file, "symbol": sym}));
        ed.borrow_mut().id = v["id"].as_str().map(String::from);
    }
    let win = crate::panel_dialog(ui, crate::w("portfolios"), 980, 720);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let new_btn = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(crate::w("newPortfolio")).build();
    header.pack_start(&new_btn);
    // New from a watchlist: its symbols, equally weighted.
    let from_btn = gtk::MenuButton::builder().icon_name("view-list-symbolic").tooltip_text(crate::w("newPortfolioHelp")).build();
    header.pack_start(&from_btn);
    let chart_btn = gtk::Button::builder().label(crate::w("chart")).css_classes(["suggested-action"]).tooltip_text(crate::w("chartPortfolio")).build();
    header.pack_end(&chart_btn);
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(crate::w("duplicateOrDelete")).build();
    let menu = gio::Menu::new();
    menu.append(Some(crate::w("duplicate")), Some("pf.duplicate"));
    menu.append(Some(crate::w("deleteMore")), Some("pf.delete"));
    more.set_menu_model(Some(&menu));
    header.pack_end(&more);
    tb.add_top_bar(&header);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).build();
    let side = gtk::ScrolledWindow::builder().child(&list).width_request(230).build();
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scroll = gtk::ScrolledWindow::builder().child(&body).hexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let paned = gtk::Paned::builder().start_child(&side).end_child(&scroll).position(230).shrink_start_child(false).build();
    tb.set_content(Some(&paned));
    win.set_child(Some(&tb));
    win.present(Some(&ui.window));

    let render: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let r: Rc<dyn Fn()> = {
        let (ed, list, body, state, ui, render2) = (ed.clone(), list.clone(), body.clone(), state.clone(), ui.clone(), render.clone());
        Rc::new(move || {
            let v = {
                let e = ed.borrow();
                chartizer_ffi::call(&json!({"fn": "portfolioView", "file": e.file, "id": e.id}))
            };
            if v["error"].is_string() {
                while let Some(c) = body.first_child() {
                    body.remove(&c);
                }
                body.append(&adw::StatusPage::builder().icon_name("folder-symbolic").title(crate::w("portfoliosEmpty")).build());
                return;
            }
            ed.borrow_mut().id = v["id"].as_str().map(String::from);
            ed.borrow_mut().view = v.clone();
            // The list.
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let mut sel = None;
            for p in v["portfolios"].as_array().into_iter().flatten() {
                let row = adw::ActionRow::builder().use_markup(false).title(p["name"].as_str().unwrap_or("")).subtitle(p["summary"].as_str().unwrap_or("")).build();
                if let Some(g) = p["gain"].as_f64() {
                    let l = gtk::Label::builder().css_classes(["numeric", "caption"]).build();
                    l.set_markup(&format!("<span foreground='{}'>{}</span>", crate::lists::move_color(if g >= 0.0 { 1 } else { -1 }, false), p["gainText"].as_str().unwrap_or("")));
                    row.add_suffix(&l);
                }
                let lr = gtk::ListBoxRow::builder().child(&row).name(p["id"].as_str().unwrap_or("")).build();
                list.append(&lr);
                if p["id"] == v["id"] {
                    sel = Some(lr);
                }
            }
            list.select_row(sel.as_ref());
            let me = render2.borrow().clone().unwrap();
            editor(&state, &ui, &ed, &body, &v, me);
        })
    };
    *render.borrow_mut() = Some(r.clone());
    r();
    // Currencies and the value now need the network: fetch, then show again.
    {
        let (ed, r) = (ed.clone(), r.clone());
        let (file, id) = (ed.borrow().file.clone(), ed.borrow().id.clone());
        glib::spawn_future_local(async move {
            let _ = crate::ci::blocking(move || chartizer_ffi::call(&json!({"fn": "portfolioView", "file": file, "id": id, "fetch": true}))).await;
            r();
        });
    }
    {
        let (ed, r) = (ed.clone(), r.clone());
        list.connect_row_activated(move |_, row| {
            ed.borrow_mut().id = Some(row.widget_name().to_string());
            r();
        });
    }
    {
        let (state, ui, ed, r) = (state.clone(), ui.clone(), ed.clone(), r.clone());
        new_btn.connect_clicked(move |_| {
            edit(&state, &ui, &ed, json!({"op": "new"}));
            r();
        });
    }
    {
        let pop = gtk::Popover::new();
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let names: Vec<String> = state.borrow().lists.watchlists.iter().filter(|l| !chartizer_core::portfolios::equal_holdings(&l.symbols).is_empty()).map(|l| l.name.clone()).collect();
        for name in names {
            let item = gtk::Button::builder().label(&name).css_classes(["flat"]).build();
            let (state, ui, ed, r, pop2) = (state.clone(), ui.clone(), ed.clone(), r.clone(), pop.clone());
            item.connect_clicked(move |_| {
                pop2.popdown();
                edit(&state, &ui, &ed, json!({"op": "new", "watchlist": name}));
                r();
            });
            b.append(&item);
        }
        // The sector baskets: the S&P 500's stocks of one sector, weighted by market cap from their quotes.
        b.append(&gtk::Label::builder().label(crate::w("sectorBaskets")).xalign(0.0).css_classes(["dim-label", "caption"]).margin_top(6).margin_start(8).build());
        for basket in chartizer_core::baskets::BASKETS.iter().filter(|x| x.2) {
            let item = gtk::Button::builder().label(basket.1).css_classes(["flat"]).build();
            let (state, ui, ed, r, pop2, id) = (state.clone(), ui.clone(), ed.clone(), r.clone(), pop.clone(), basket.0);
            item.connect_clicked(move |_| {
                pop2.popdown();
                let (state, ui, ed, r) = (state.clone(), ui.clone(), ed.clone(), r.clone());
                glib::spawn_future_local(async move {
                    let demo = std::env::var("CHARTIZER_DEMO").is_ok();
                    let h = crate::ci::blocking(move || chartizer_ffi::call(&json!({"fn": "basketHoldings", "basket": id, "demo": demo}))).await.unwrap_or(Value::Null);
                    if h["holdings"].is_array() {
                        edit(&state, &ui, &ed, json!({"op": "new", "name": h["name"], "holdings": h["holdings"]}));
                        r();
                    }
                });
            });
            b.append(&item);
        }
        pop.set_child(Some(&gtk::ScrolledWindow::builder().child(&b).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(460).build()));
        from_btn.set_popover(Some(&pop));
    }
    {
        let (state, ui, ed, win) = (state.clone(), ui.clone(), ed.clone(), win.clone());
        chart_btn.connect_clicked(move |_| {
            if let Some(s) = ed.borrow().view["symbol"].as_str() {
                state.borrow_mut().s.symbol = s.to_string();
                load(&state, &ui);
                win.close();
            }
        });
    }
    let actions = gio::SimpleActionGroup::new();
    let dup = gio::SimpleAction::new("duplicate", None);
    {
        let (state, ui, ed, r) = (state.clone(), ui.clone(), ed.clone(), r.clone());
        dup.connect_activate(move |_, _| {
            let id = ed.borrow().id.clone();
            edit(&state, &ui, &ed, json!({"op": "duplicate", "id": id}));
            r();
        });
    }
    actions.add_action(&dup);
    let del = gio::SimpleAction::new("delete", None);
    {
        let (state, ui, ed, r, win) = (state.clone(), ui.clone(), ed.clone(), r.clone(), win.clone());
        del.connect_activate(move |_, _| {
            let name = ed.borrow().view["name"].as_str().unwrap_or("").to_string();
            let d = adw::AlertDialog::new(Some(&chartizer_core::words::named("deleteNamed", &name)), Some(crate::w("portfolioDeleteText")));
            d.add_responses(&[("cancel", crate::w("cancel")), ("delete", crate::w("delete"))]);
            d.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
            let (state, ui, ed, r) = (state.clone(), ui.clone(), ed.clone(), r.clone());
            d.connect_response(None, move |_, resp| {
                if resp == "delete" {
                    let id = ed.borrow().id.clone();
                    edit(&state, &ui, &ed, json!({"op": "delete", "id": id}));
                    r();
                }
            });
            d.present(Some(&win));
        });
    }
    actions.add_action(&del);
    win.insert_action_group("pf", Some(&actions));
}

/// Applies an edit: saves portfolios.json, follows the id, and saves the watchlists when the Portfolios list changed.
fn edit(state: &Shared, ui: &Rc<Ui>, ed: &Rc<RefCell<Ed>>, op: Value) -> Option<String> {
    let lists = state.borrow().lists.to_json();
    let r = chartizer_ffi::call(&json!({"fn": "portfolioEdit", "file": ed.borrow().file, "op": op, "watchlists": lists}));
    if let Some(e) = r["error"].as_str() {
        ui.toast.add_toast(crate::toast(e));
        return Some(e.to_string());
    }
    if r["changed"].as_bool() == Some(true) {
        let f = r["file"].as_str().unwrap_or("").to_string();
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(path(), &f);
        crate::undo::changed();
        ed.borrow_mut().file = f;
    }
    if let Some(id) = r["id"].as_str() {
        ed.borrow_mut().id = Some(id.to_string());
    }
    if let Some(w) = r["watchlists"].as_str().and_then(chartizer_core::watchlist::WatchlistFile::parse) {
        crate::save_lists(&w);
        state.borrow_mut().lists = w;
        crate::windows::lists_changed(state);
        fill_list(state, ui);
    }
    None
}

fn editor(state: &Shared, ui: &Rc<Ui>, ed: &Rc<RefCell<Ed>>, body: &gtk::Box, v: &Value, again: Rc<dyn Fn()>) {
    while let Some(c) = body.first_child() {
        body.remove(&c);
    }
    let page = adw::PreferencesPage::new();
    let id = v["id"].as_str().unwrap_or("").to_string();
    let op = {
        let (state, ui, ed, again) = (state.clone(), ui.clone(), ed.clone(), again.clone());
        Rc::new(move |o: Value, redraw: bool| {
            edit(&state, &ui, &ed, o);
            if redraw {
                let a = again.clone();
                glib::idle_add_local_once(move || a());
            }
        })
    };

    // Name and symbol.
    let g = adw::PreferencesGroup::builder().title(crate::w("portfolio")).description(crate::esc(&format!("{}  ·  {}", chartizer_core::words::named("chartsAs", v["symbol"].as_str().unwrap_or("")), chartizer_core::words::named("geoIndex", v["geoSymbol"].as_str().unwrap_or(""))))).build();
    let name = adw::EntryRow::builder().use_markup(false).title(crate::w("name")).text(v["name"].as_str().unwrap_or("")).show_apply_button(true).build();
    {
        let (op, id) = (op.clone(), id.clone());
        name.connect_apply(move |e| op(json!({"op": "rename", "id": id, "name": e.text().to_string()}), true));
    }
    g.add(&name);
    page.add(&g);

    // Start and rules. The start is a calendar day: the core's startDay (a start saved at midnight UTC is that day in
    // every zone; typed days are saved so).
    let sg = adw::PreferencesGroup::builder().title(crate::w("startAndRules")).build();
    let start = adw::EntryRow::builder().use_markup(false).title(crate::w("startDate")).text(v["startDay"].as_str().unwrap_or("")).show_apply_button(true).build();
    {
        let (op, id) = (op.clone(), id.clone());
        start.connect_apply(move |e| op(json!({"op": "set", "id": id, "start": e.text().to_string()}), true));
    }
    {
        let (op, id, start2) = (op.clone(), id.clone(), start.clone());
        start.add_suffix(&crate::dates::presets_button(move |t| {
            let d = crate::dates::format(t, false);
            start2.set_text(&d);
            op(json!({"op": "set", "id": id, "start": d}), true);
        }));
    }
    sg.add(&start);
    let sv = adw::SpinRow::with_range(1.0, 1e12, 1000.0);
    sv.set_title(crate::w("startingValue"));
    sv.set_value(v["startValue"].as_f64().unwrap_or(10000.0));
    {
        let (op, id) = (op.clone(), id.clone());
        sv.connect_value_notify(move |s| op(json!({"op": "set", "id": id, "startValue": s.value()}), true));
    }
    sg.add(&sv);
    let opts: Vec<(String, String)> = v["rebalanceOptions"].as_array().into_iter().flatten().map(|o| (o["value"].as_str().unwrap_or("").to_string(), o["title"].as_str().unwrap_or("").to_string())).collect();
    let titles: Vec<&str> = opts.iter().map(|o| o.1.as_str()).collect();
    let reb = adw::ComboRow::builder().use_markup(false).title(crate::w("rebalance")).model(&gtk::StringList::new(&titles)).build();
    reb.set_selected(opts.iter().position(|o| v["rebalance"].as_str() == Some(o.0.as_str())).unwrap_or(0) as u32);
    {
        let (op, id, opts) = (op.clone(), id.clone(), opts.clone());
        reb.connect_selected_notify(move |c| op(json!({"op": "set", "id": id, "rebalance": opts.get(c.selected() as usize).map(|o| o.0.clone())}), true));
    }
    sg.add(&reb);
    let div = adw::SwitchRow::builder().use_markup(false).title(crate::w("reinvest")).subtitle(crate::w("reinvestHelp")).active(v["dividends"].as_bool() == Some(true)).build();
    {
        let (op, id) = (op.clone(), id.clone());
        div.connect_active_notify(move |s| op(json!({"op": "set", "id": id, "dividends": s.is_active()}), true));
    }
    sg.add(&div);
    let curs: Vec<String> = v["currencies"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect();
    let cref: Vec<&str> = curs.iter().map(String::as_str).collect();
    let base = adw::ComboRow::builder().use_markup(false).title(crate::w("baseCurrency")).model(&gtk::StringList::new(&cref)).build();
    base.set_selected(curs.iter().position(|c| v["base"].as_str() == Some(c.as_str())).unwrap_or(0) as u32);
    {
        let (op, id, curs) = (op.clone(), id.clone(), curs.clone());
        base.connect_selected_notify(move |c| op(json!({"op": "set", "id": id, "base": curs.get(c.selected() as usize)}), true));
    }
    sg.add(&base);
    page.add(&sg);

    // Holdings.
    let hg = adw::PreferencesGroup::builder().title(crate::w("holdings")).description(crate::esc(v["weightSummary"].as_str().unwrap_or(""))).build();
    let add = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(crate::w("addHolding")).css_classes(["flat"]).build();
    {
        let (op, id) = (op.clone(), id.clone());
        add.connect_clicked(move |_| op(json!({"op": "addHolding", "id": id}), true));
    }
    hg.set_header_suffix(Some(&add));
    for (i, h) in v["holdings"].as_array().into_iter().flatten().enumerate() {
        let row = adw::ActionRow::builder().use_markup(false).build();
        let sym = gtk::Entry::builder().text(h["symbol"].as_str().unwrap_or("")).placeholder_text(crate::w("symbol")).width_chars(12).valign(gtk::Align::Center).build();
        {
            let (op, id) = (op.clone(), id.clone());
            sym.connect_activate(move |e| op(json!({"op": "setHolding", "id": id, "holding": i, "symbol": e.text().to_string()}), true));
        }
        let w = gtk::SpinButton::with_range(0.0, 1000.0, 1.0);
        w.set_digits(1);
        w.set_value(h["weight"].as_f64().unwrap_or(0.0));
        w.set_valign(gtk::Align::Center);
        {
            let (op, id) = (op.clone(), id.clone());
            w.connect_value_changed(move |s| op(json!({"op": "setHolding", "id": id, "holding": i, "weight": s.value()}), true));
        }
        let side = gtk::DropDown::from_strings(&[crate::w("sideLong"), crate::w("sideShort")]);
        side.set_selected(if h["short"].as_bool() == Some(true) { 1 } else { 0 });
        side.set_valign(gtk::Align::Center);
        {
            let (op, id) = (op.clone(), id.clone());
            side.connect_selected_notify(move |d| op(json!({"op": "setHolding", "id": id, "holding": i, "short": d.selected() == 1}), true));
        }
        let mut subtitle = vec![h["display"].as_str().unwrap_or("").to_string()];
        if let Some(c) = h["shown"].as_str().filter(|c| !c.is_empty()) {
            subtitle.push(c.to_string());
        }
        row.set_title(&subtitle.join("  ·  "));
        row.add_prefix(&sym);
        row.add_suffix(&w);
        row.add_suffix(&gtk::Label::new(Some("%")));
        row.add_suffix(&side);
        let rm = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(crate::w("removeHolding")).css_classes(["flat"]).valign(gtk::Align::Center).build();
        {
            let (op, id) = (op.clone(), id.clone());
            rm.connect_clicked(move |_| op(json!({"op": "removeHolding", "id": id, "holding": i}), true));
        }
        row.add_suffix(&rm);
        hg.add(&row);
    }
    for p in v["problems"].as_array().into_iter().flatten() {
        let l = gtk::Label::builder().label(p.as_str().unwrap_or("")).xalign(0.0).wrap(true).css_classes(["error", "caption"]).margin_top(6).build();
        hg.add(&l);
    }
    page.add(&hg);


    // Now: the core's table (a row a holding: weight at the start, now, P&L), then the value line.
    if let Some(n) = v["now"].as_object() {
        let ng = adw::PreferencesGroup::builder().title(crate::w("now")).build();
        let cols: Vec<String> = n.get("columns").and_then(|c| c.as_array()).into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect();
        let cells = |texts: &[&str], dim: bool, up: Option<bool>| {
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            for (i, t) in texts.iter().enumerate() {
                let l = gtk::Label::builder().label(*t).xalign(1.0).width_chars(if i == 2 { 10 } else { 8 }).css_classes(["numeric"]).build();
                if dim || (i == 0 && up.is_some()) { l.add_css_class("dim-label"); }
                if i == 2 { if let Some(u) = up { l.add_css_class(if u { "success" } else { "error" }); } }
                b.append(&l);
            }
            b
        };
        let colref: Vec<&str> = cols.iter().map(String::as_str).collect();
        let head = adw::ActionRow::builder().use_markup(false).title("").build();
        head.add_suffix(&cells(&colref, true, None));
        ng.add(&head);
        for r in n.get("rows").and_then(|r| r.as_array()).into_iter().flatten() {
            let row = adw::ActionRow::builder().use_markup(false).title(r["symbol"].as_str().unwrap_or("")).build();
            let t = |k: &str| r[k].as_str().unwrap_or("").to_string();
            let (s0, s1, s2) = (t("start"), t("now"), t("pnl"));
            row.add_suffix(&cells(&[&s0, &s1, &s2], false, Some(r["up"] != false)));
            ng.add(&row);
        }
        if let Some(line) = n.get("valueLine").and_then(|x| x.as_str()) {
            let r = adw::ActionRow::builder().use_markup(false).title(crate::w("portfolioValue")).css_classes(["heading"]).build();
            r.add_suffix(&gtk::Label::builder().label(line).css_classes(["numeric", "heading"]).build());
            ng.add(&r);
        }
        if let Some(note) = n.get("note").and_then(|x| x.as_str()) {
            ng.set_description(Some(&crate::esc(note)));
        }
        page.add(&ng);
    }
    body.append(&page);
    // Debug hook CHARTIZER_SCROLL=bottom (as on the iPhone): the editor scrolled to its end, for captures of "Now".
    if std::env::var("CHARTIZER_SCROLL").as_deref() == Ok("bottom") {
        if let Some(sw) = page.first_child().and_downcast::<gtk::ScrolledWindow>() {
            glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
                let a = sw.vadjustment();
                a.set_value(a.upper());
            });
        }
    }
    let _ = state;
    let _ = ui;
}
