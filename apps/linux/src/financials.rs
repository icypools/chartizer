//! The Financials window (FinancialsView): an overview (valuation, next report, revenue and EPS by quarter), the
//! earnings cards (EPS adjusted or GAAP, revenue; reported vs estimate by quarter or year, with surprises), the
//! consensus fan (Estimates), dividends per share with recent payments, and the income statement: the core's pages
//! (`finView`), which fetches the data and draws the charts.

use crate::widgets::{list, text};
use crate::{app, env, paint, Ui};
use adw::prelude::*;
use chartizer_core::fin_view;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The window's words, the core's (fin_view.rs `words`).
fn w(key: &str) -> String {
    thread_local!(static WORDS: Value = fin_view::words(false, None));
    WORDS.with(|v| v[key].as_str().unwrap_or(key).to_string())
}

/// A tab's page ("overview", "eps", "revenue", "estimates", "dividends", "statements") at a width, with what is picked
/// on it ("annual", "basis", "shift", "metric", "chart", "hover").
type Ask = Rc<dyn Fn(&str, f64, Value) -> Value>;

/// The window, on `tab` ("overview", "earnings", "estimates", "dividends", "statements") or the one last used.
pub fn open(ui: &Rc<Ui>, tab: Option<&str>) {
    let symbol = ui.symbol();
    let tab = tab.map(str::to_lowercase).or_else(|| env("CHARTIZER_FIN_TAB"));
    let words = chartizer_ffi::call(&json!({"fn": "finWords", "symbol": symbol, "tab": tab}));
    let page_of: Ask = {
        let symbol = symbol.clone();
        Rc::new(move |tab, w, mut q| {
            let dark = adw::StyleManager::default().is_dark();
            (q["fn"], q["symbol"], q["tab"], q["w"], q["dark"]) = (json!("finView"), json!(symbol), json!(tab), json!(w), json!(dark));
            chartizer_ffi::call(&q)
        })
    };
    let win = crate::panel_dialog(ui, text(&words, "windowTitle"), 920, 780);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let stack = adw::ViewStack::new();
    header.set_title_widget(Some(&adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build()));
    // The company's logo and ticker.
    let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    who.append(&crate::logos::widget(&symbol, 20));
    who.append(&gtk::Label::builder().label(chartizer_core::symbols::display(&symbol)).css_classes(["heading"]).build());
    // Click the ticker to switch the window to another symbol (on the same tab).
    let switch = {
        let (ui, win) = (ui.clone(), win.clone());
        crate::panel_symbol::switcher(&ui.clone(), &symbol, &who, move |_| {
            win.close();
            open(&ui, None);
        })
    };
    header.pack_start(&switch);
    // While a fresh copy loads: a small spinner in the header (the copy kept from the last time is already showing) or
    // the big one.
    let refreshing = gtk::Spinner::builder().spinning(true).tooltip_text(w("refreshing")).visible(false).build();
    header.pack_end(&refreshing);
    tb.add_top_bar(&header);
    tb.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
    win.set_child(Some(&tb));

    // Each tab's page, and what it was drawn from.
    let pages: Vec<(String, bool, adw::Clamp, RefCell<Value>)> = list(&words, "tabs").map(|t| {
        let id = t[0].as_str().unwrap_or("");
        let clamp = adw::Clamp::builder().maximum_size(1000).margin_top(12).margin_bottom(18).margin_start(16).margin_end(16).build();
        let page = gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let icon = match id {
            "overview" => "view-grid-symbolic",
            "estimates" => "x-office-presentation-symbolic",
            "dividends" => "x-office-calendar-symbolic",
            "statements" => "view-list-symbolic",
            _ => "view-paged-symbolic",
        };
        stack.add_titled_with_icon(&page, Some(id), t[1].as_str().unwrap_or(""), icon);
        (id.to_string(), t[2] == "source", clamp, RefCell::default())
    }).collect();
    stack.set_visible_child_name(text(&words, "tab"));
    stack.connect_visible_child_name_notify(|s| {
        chartizer_ffi::call(&json!({"fn": "finWords", "tab": s.visible_child_name().as_deref()}));
    });
    let read = {
        let (win, tb) = (win.downgrade(), tb.downgrade());
        move || {
            let (Some(win), Some(tb)) = (win.upgrade(), tb.upgrade()) else { return };
            let v = page_of("overview", 400.0, json!({}));
            if v["loading"] == true {
                return;
            }
            refreshing.set_visible(v["refreshing"] == true);
            if let Some(e) = v["error"].as_str() {
                let page = adw::StatusPage::builder().icon_name("x-office-spreadsheet-symbolic").title(text(&v, "heading")).description(crate::esc(e)).build();
                return tb.set_content(Some(&page));
            }
            win.set_title(text(&v, "windowTitle"));
            let data = |tab: &str| {
                let mut v = page_of(tab, 600.0, json!({}));
                (v["refreshing"], v["stale"]) = (Value::Null, Value::Null);
                v
            };
            // A tab whose numbers are the same stays as it is, with what is picked on it.
            for (id, source, at, was) in &pages {
                let now = if id == "earnings" { json!([data("eps"), data("revenue")]) } else { data(id) };
                if was.replace(now.clone()) == now {
                    continue;
                }
                let page = match id.as_str() {
                    "overview" => overview(&now, &page_of),
                    "estimates" => estimates(&page_of),
                    "dividends" => dividends(&now, &page_of),
                    "statements" => statements(&now, &page_of),
                    _ => {
                        let b = column();
                        b.append(&bar_card(&page_of, "eps"));
                        b.append(&bar_card(&page_of, "revenue"));
                        b
                    }
                };
                if *source {
                    page.append(&caption(text(&v, "source")));
                }
                at.set_child(Some(&page));
            }
            tb.set_content(Some(&stack));
        }
    };
    read();
    app::follow(&tb, "financials", read);
    win.present(Some(&ui.window));
}

fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, 18)
}

/// Whether the cards show years at first (a debug hook).
fn by_year() -> bool {
    env("CHARTIZER_FIN_ANNUAL").is_some()
}

fn card(title: &str) -> (gtk::Box, gtk::Box) {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.add_css_class("card");
    let inner = gtk::Box::new(gtk::Orientation::Vertical, 8);
    inner.set_margin_top(12);
    inner.set_margin_bottom(12);
    inner.set_margin_start(12);
    inner.set_margin_end(12);
    let t = gtk::Label::builder().label(title).halign(gtk::Align::Start).css_classes(["heading"]).build();
    inner.append(&t);
    b.append(&inner);
    (b, inner)
}

fn caption(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build()
}

/// A drawing area that asks the core for its draw list at its current width.
fn chart_area(height: &Value, ops: impl Fn(f64) -> Value + 'static) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_height(height.as_f64().unwrap_or_default() as i32).hexpand(true).build();
    a.set_draw_func(move |_, cr, w, _| paint::text(cr, &ops(w as f64)));
    a
}

/// Hover shades the column under the pointer and shows its numbers in a tooltip: `view`'s `key` are the chart's columns,
/// each with its "tip" (lines of [text, tone]).
fn hover_tips(area: &gtk::DrawingArea, hover: Rc<Cell<Option<usize>>>, key: &'static str, view: impl Fn() -> Value + 'static) {
    let motion = gtk::EventControllerMotion::new();
    {
        let (hover, area) = (hover.clone(), area.clone());
        motion.connect_motion(move |_, x, _| {
            let view = view();
            let items = &view[key];
            let n = items.as_array().map(|a| a.len()).unwrap_or(0);
            let i = fin_view::column_at(x, area.width() as f64, view["axisWidth"].as_f64().unwrap_or_default(), n);
            if i != hover.get() {
                hover.set(i);
                let tip = i.map(|i| items[i]["tip"].as_array().into_iter().flatten().filter_map(|l| l[0].as_str()).collect::<Vec<_>>().join("\n"));
                area.set_tooltip_text(tip.as_deref());
                area.queue_draw();
            }
        });
    }
    {
        let area = area.clone();
        motion.connect_leave(move |_| {
            hover.set(None);
            area.queue_draw();
        });
    }
    area.add_controller(motion);
}

/// The core's rows under a chart (`v`: its answer). Each value sits under its bar: the cells share the plot's width evenly, and the row's
/// title has the axis's.
fn fill_rows(table: &gtk::Grid, v: &Value) {
    crate::widgets::clear(table);
    for (r, row) in list(v, "rows").enumerate() {
        let cells = gtk::Box::builder().homogeneous(true).hexpand(true).build();
        for cell in list(row, "cells") {
            let l = gtk::Label::builder().css_classes(["caption", "numeric"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
            toned(&l, cell);
            cells.append(&l);
        }
        table.attach(&cells, 0, r as i32, 1, 1);
        let t = gtk::Label::builder().label(text(row, "title")).css_classes(["caption", "dim-label"]).xalign(0.0).margin_start(6);
        let t = t.width_request((v["axisWidth"].as_f64().unwrap_or_default() as i32 - 6).max(-1)).max_width_chars(1).ellipsize(gtk::pango::EllipsizeMode::End).build();
        table.attach(&t, 1, r as i32, 1, 1);
    }
}

/// A cell's text in its tone (fin_view.rs: "value", "secondary", "up", "down").
fn toned(l: &gtk::Label, cell: &Value) {
    let text = cell["text"].as_str().unwrap_or("—");
    match cell["tone"].as_str() {
        Some(t @ ("up" | "down")) => l.set_markup(&format!("<span foreground='{}'>{}</span>", if t == "up" { fin_view::GREEN } else { fin_view::RED }, crate::esc(text))),
        t => {
            l.set_text(text);
            if t == Some("secondary") {
                l.add_css_class("dim-label");
            }
        }
    }
}

/// The core's legend ([[title, color, dashed]]) as one line; `mark` for a plain entry.
fn legend_markup(legend: &Value, mark: &str) -> String {
    let one = |l: &Value| format!("<span foreground='{}'>{}</span> {}", l[1].as_str().unwrap_or("#888888"), if l[2].as_bool() == Some(true) { "╍" } else { mark }, crate::esc(l[0].as_str().unwrap_or("")));
    legend.as_array().into_iter().flatten().map(one).collect::<Vec<_>>().join("    ")
}

fn overview(v: &Value, page_of: &Ask) -> gtk::Box {
    let root = column();
    root.append(&crate::widgets::figures(&v["stats"], 4, 12));
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(16).homogeneous(true).build();
    for (k, chart) in list(v, "charts").enumerate() {
        let (c, inner) = card(text(chart, "title"));
        if let Some(none) = chart["empty"].as_str() {
            inner.append(&caption(none));
        } else {
            let hover = Rc::new(Cell::new(None::<usize>));
            let area = {
                let (page_of, hover) = (page_of.clone(), hover.clone());
                chart_area(&chart["height"], move |w| page_of("overview", w, json!({"chart": k, "hover": hover.get()}))["charts"][k]["ops"].take())
            };
            let chart = chart.clone();
            hover_tips(&area, hover, "groups", move || chart.clone());
            inner.append(&area);
        }
        row.append(&c);
    }
    root.append(&row);
    if v["next"].is_object() {
        let (c, inner) = card(text(&v["next"], "title"));
        for l in list(&v["next"], "lines") {
            inner.append(&gtk::Label::builder().label(l.as_str().unwrap_or("")).xalign(0.0).css_classes(["numeric"]).build());
        }
        root.append(&c);
    }
    root
}

/// A card of bars (MetricCard: earnings, dividends per share): title, basis, earlier / later, quarterly / annual; the
/// chart; Reported / Estimate / Surprise rows under their bars; a note.
fn bar_card(page_of: &Ask, tab: &'static str) -> gtk::Box {
    let annual = Rc::new(Cell::new(by_year()));
    let basis = Rc::new(Cell::new(0usize));
    let shift = Rc::new(Cell::new(0usize));
    let hover = Rc::new(Cell::new(None::<usize>));
    let view = Rc::new(RefCell::new(Value::Null));
    let start = page_of(tab, 600.0, json!({}));
    let (c, inner) = card(text(&start, "title"));
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.append(&head);
    let basis_box = gtk::Box::builder().css_classes(["linked"]).build();
    bar.append(&basis_box);
    let spacer = gtk::Box::builder().hexpand(true).build();
    bar.append(&spacer);
    let earlier = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(w("earlier")).css_classes(["flat"]).build();
    let later = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text(w("later")).css_classes(["flat"]).build();
    bar.append(&earlier);
    bar.append(&later);
    inner.append(&bar);
    let legend = gtk::Label::builder().use_markup(true).xalign(0.0).css_classes(["caption"]).build();
    inner.append(&legend);
    let compute: Rc<dyn Fn(f64) -> Value> = {
        let (page_of, annual, basis, shift, hover) = (page_of.clone(), annual.clone(), basis.clone(), shift.clone(), hover.clone());
        Rc::new(move |w| page_of(tab, w, json!({"annual": annual.get(), "basis": basis.get(), "shift": shift.get(), "hover": hover.get()})))
    };
    let area = {
        let (compute, view) = (compute.clone(), view.clone());
        chart_area(&start["height"], move |w| {
            let mut v = compute(w);
            let ops = v["ops"].take();
            view.replace(v);
            ops
        })
    };
    let table = gtk::Grid::builder().row_spacing(4).build();
    inner.append(&area);
    inner.append(&table);
    let note = caption("");
    inner.append(&note);
    let refresh: Rc<dyn Fn()> = {
        let (view, compute, table, note, area, earlier, later, basis_box, legend, basis) = (view.clone(), compute.clone(), table.clone(), note.clone(), area.clone(), earlier.clone(), later.clone(), basis_box.clone(), legend.clone(), basis.clone());
        let me: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let (me2, shift) = (me.clone(), shift.clone());
        let f: Rc<dyn Fn()> = Rc::new(move || {
            let v = compute(area.width().max(600) as f64);
            fill_rows(&table, &v);
            note.set_text(text(&v, "note"));
            note.set_visible(!v["note"].is_null());
            let marks = legend_markup(&v["legend"], "■");
            legend.set_visible(!marks.is_empty());
            legend.set_markup(&marks);
            earlier.set_sensitive(!v["earlier"].is_null());
            later.set_sensitive(!v["later"].is_null());
            *view.borrow_mut() = v.clone();
            // The basis toggle (Adjusted / GAAP), rebuilt when the choices change.
            let bases = chartizer_core::texts(&v["bases"]);
            crate::widgets::clear(&basis_box);
            if bases.len() > 1 {
                let mut first: Option<gtk::ToggleButton> = None;
                for (k, name) in bases.iter().enumerate() {
                    let t = gtk::ToggleButton::with_label(name);
                    if let Some(g) = &first {
                        t.set_group(Some(g));
                    } else {
                        first = Some(t.clone());
                    }
                    t.set_active(v["basis"] == k);
                    let (basis, shift, me) = (basis.clone(), shift.clone(), me2.clone());
                    t.connect_toggled(move |t| {
                        if t.is_active() {
                            basis.set(k);
                            shift.set(0);
                            if let Some(r) = me.borrow().as_ref() {
                                r();
                            }
                        }
                    });
                    basis_box.append(&t);
                }
            }
            area.queue_draw();
        });
        *me.borrow_mut() = Some(f.clone());
        f
    };
    refresh();
    // Each arrow goes where the core says ("earlier", "later").
    for (button, key) in [(&earlier, "earlier"), (&later, "later")] {
        let (shift, refresh, view) = (shift.clone(), refresh.clone(), view.clone());
        button.connect_clicked(move |_| {
            let to = view.borrow()[key].as_u64();
            if let Some(to) = to {
                shift.set(to as usize);
                refresh();
            }
        });
    }
    {
        let (annual, refresh) = (annual.clone(), refresh.clone());
        bar.append(&pair(&w("quarterly"), &w("annual"), annual.get(), move |a| {
            annual.set(a);
            shift.set(0);
            refresh();
        }));
    }
    hover_tips(&area, hover, "groups", move || view.borrow().clone());
    c
}

/// Two linked toggle buttons; `on_change(second)` when the choice changes.
fn pair(a: &str, b: &str, second: bool, on_change: impl Fn(bool) + 'static) -> gtk::Box {
    let bx = gtk::Box::builder().css_classes(["linked"]).valign(gtk::Align::Center).build();
    let (x, y) = (gtk::ToggleButton::with_label(a), gtk::ToggleButton::with_label(b));
    y.set_group(Some(&x));
    if second { y.set_active(true) } else { x.set_active(true) }
    y.connect_toggled(move |y| on_change(y.is_active()));
    bx.append(&x);
    bx.append(&y);
    bx
}

/// Estimates (EstimatesTab): EPS or revenue, quarterly or annual; the actual line and the consensus fan; Actual /
/// Average / High / Low / # est. under each point; where the consensus comes from.
fn estimates(page_of: &Ask) -> gtk::Box {
    let root = column();
    let revenue = Rc::new(Cell::new(false));
    let annual = Rc::new(Cell::new(by_year()));
    let hover = Rc::new(Cell::new(None::<usize>));
    let view = Rc::new(RefCell::new(Value::Null));
    let (c, inner) = card("");
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    inner.append(&bar);
    let empty = gtk::Label::builder().css_classes(["dim-label"]).height_request(120).build();
    let legend = gtk::Label::builder().use_markup(true).xalign(0.0).css_classes(["caption"]).build();
    let compute: Rc<dyn Fn(f64) -> Value> = {
        let (page_of, revenue, annual, hover) = (page_of.clone(), revenue.clone(), annual.clone(), hover.clone());
        Rc::new(move |w| page_of("estimates", w, json!({"metric": if revenue.get() { "revenue" } else { "eps" }, "annual": annual.get(), "hover": hover.get()})))
    };
    let area = {
        let (compute, view) = (compute.clone(), view.clone());
        chart_area(&compute(600.0)["height"], move |w| {
            let mut v = compute(w);
            let ops = v["ops"].take();
            view.replace(v);
            ops
        })
    };
    let table = gtk::Grid::builder().row_spacing(4).build();
    let note = caption("");
    for w in [empty.upcast_ref::<gtk::Widget>(), legend.upcast_ref(), area.upcast_ref(), table.upcast_ref(), note.upcast_ref()] {
        inner.append(w);
    }
    let refresh: Rc<dyn Fn()> = {
        let (table, note, area, empty, legend) = (table.clone(), note.clone(), area.clone(), empty.clone(), legend.clone());
        Rc::new(move || {
            let v = compute(area.width().max(600) as f64);
            let is_empty = !v["empty"].is_null();
            empty.set_visible(is_empty);
            empty.set_text(text(&v, "empty"));
            legend.set_markup(&legend_markup(&v["legend"], "━"));
            for w in [legend.upcast_ref::<gtk::Widget>(), area.upcast_ref(), table.upcast_ref(), note.upcast_ref()] {
                w.set_visible(!is_empty);
            }
            fill_rows(&table, &v);
            note.set_text(text(&v, "footnote"));
            area.queue_draw();
        })
    };
    {
        let (revenue, refresh) = (revenue.clone(), refresh.clone());
        bar.append(&pair(&w("eps"), &w("revenue"), false, move |r| {
            revenue.set(r);
            refresh();
        }));
    }
    bar.append(&gtk::Box::builder().hexpand(true).build());
    {
        let (annual, refresh) = (annual.clone(), refresh.clone());
        bar.append(&pair(&w("quarterly"), &w("annual"), annual.get(), move |a| {
            annual.set(a);
            refresh();
        }));
    }
    refresh();
    // Hover: a dashed line at the point under the pointer and its numbers in a tooltip.
    hover_tips(&area, hover, "points", move || view.borrow().clone());
    root.append(&c);
    root
}

/// Dividends: yield, annual amount, payout ratio and the next dates; dividends per share by quarter or year (adjusted
/// to today's shares or as paid); the recent payments, specials marked.
fn dividends(v: &Value, page_of: &Ask) -> gtk::Box {
    let root = column();
    if let Some(e) = v["empty"].as_str() {
        root.append(&adw::StatusPage::builder().icon_name("x-office-calendar-symbolic").title(e).build());
        return root;
    }
    root.append(&crate::widgets::figures(&v["stats"], 5, 12));
    root.append(&bar_card(page_of, "dividends"));
    let (c, inner) = card(&w("recent"));
    let g = gtk::Grid::builder().column_spacing(24).row_spacing(4).build();
    for (i, h) in ["exDate", "amount"].iter().enumerate() {
        g.attach(&gtk::Label::builder().label(w(h)).xalign(0.0).css_classes(["dim-label"]).build(), i as i32, 0, 1, 1);
    }
    for (r, d) in list(v, "recent").enumerate() {
        let row = r as i32 + 1;
        g.attach(&gtk::Label::builder().label(text(d, "date")).xalign(0.0).build(), 0, row, 1, 1);
        g.attach(&gtk::Label::builder().label(text(d, "amount")).xalign(1.0).css_classes(["numeric"]).build(), 1, row, 1, 1);
        if d["special"].as_bool() == Some(true) {
            g.attach(&gtk::Label::builder().use_markup(true).label(format!("<span foreground='{}' weight='bold' size='small'>{}</span>", chartizer_core::format::MARK, crate::esc(&w("special")))).xalign(0.0).build(), 2, row, 1, 1);
        }
    }
    inner.append(&g);
    root.append(&c);
    root
}

/// Statements (StatementsTab): the income statement by quarter or year, margins under their lines, losses in red.
fn statements(v: &Value, page_of: &Ask) -> gtk::Box {
    let root = column();
    let (c, inner) = card(text(v, "title"));
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.set_hexpand(true);
    bar.append(&head);
    inner.append(&bar);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    inner.append(&body);
    let fill: Rc<dyn Fn(bool)> = {
        let (page_of, body) = (page_of.clone(), body.clone());
        Rc::new(move |annual| {
            crate::widgets::clear(&body);
            let v = page_of("statements", 600.0, json!({"annual": annual}));
            if let Some(e) = v["empty"].as_str() {
                body.append(&gtk::Label::builder().label(e).css_classes(["dim-label"]).wrap(true).height_request(120).build());
                return;
            }
            let g = gtk::Grid::builder().column_spacing(10).row_spacing(6).build();
            let cols = v["columns"].as_array().cloned().unwrap_or_default();
            g.attach(&gtk::Label::builder().label("").width_request(140).build(), 0, 0, 1, 1);
            for (i, c) in cols.iter().enumerate() {
                let l = gtk::Label::builder().label(c.as_str().unwrap_or("")).xalign(1.0).hexpand(true).css_classes(["caption-heading", "dim-label"]).build();
                g.attach(&l, i as i32 + 1, 0, 1, 1);
            }
            g.attach(&gtk::Separator::new(gtk::Orientation::Horizontal), 0, 1, cols.len() as i32 + 1, 1);
            for (r, row) in list(&v, "rows").enumerate() {
                let strong = row["strong"].as_bool() == Some(true);
                let y = r as i32 + 2;
                let t = gtk::Label::builder().label(text(row, "title")).xalign(0.0).build();
                t.add_css_class(if strong { "heading" } else { "dim-label" });
                g.attach(&t, 0, y, 1, 1);
                for (i, cell) in list(row, "cells").enumerate() {
                    let l = gtk::Label::builder().xalign(1.0).css_classes(["numeric"]).build();
                    toned(&l, cell);
                    g.attach(&l, i as i32 + 1, y, 1, 1);
                }
            }
            body.append(&g);
            body.append(&caption(text(&v, "footnote")));
        })
    };
    {
        let fill = fill.clone();
        bar.append(&pair(&w("quarterly"), &w("annual"), by_year(), move |a| fill(a)));
    }
    fill(by_year());
    root.append(&c);
    root
}
