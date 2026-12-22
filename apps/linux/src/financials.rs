//! The Financials window (FinancialsView): an overview (valuation, next report, revenue and EPS by quarter), the
//! earnings cards (EPS adjusted or GAAP, revenue; reported vs estimate by quarter or year, with surprises), the
//! consensus fan (Estimates), dividends per share with recent payments, and the income statement. The core fetches
//! and merges the data (chartizer_data::financials, ::dividends) and draws the charts (fin_view).

use crate::{env, paint, Shared, Ui};
use adw::prelude::*;
use chartizer_core::fin_view;
use chartizer_core::chart::Op;
use chartizer_core::events::ChartEvent;
use chartizer_core::financials::{Financials, Split};
use chartizer_core::symbols::display;
use gtk::glib;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The window's words, the core's (fin_view.rs `words`).
fn w(key: &str) -> String {
    thread_local!(static WORDS: Value = fin_view::words(false, None));
    WORDS.with(|v| v[key].as_str().unwrap_or(key).to_string())
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    open_on(state, ui, None);
}

/// The same, on a tab ("overview", "earnings", "estimates", "dividends", "statements"; AI control's open_panel `tab`).
pub fn open_on(state: &Shared, ui: &Rc<Ui>, tab: Option<String>) {
    let symbol = state.borrow().s.symbol.clone();
    let win = crate::panel_dialog(ui, &format!("{} · {}", display(&symbol), w("title")), 920, 780);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let switcher = adw::ViewSwitcher::builder().stack(&adw::ViewStack::new()).policy(adw::ViewSwitcherPolicy::Wide).build();
    header.set_title_widget(Some(&switcher));
    // The company's logo and ticker.
    let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    who.append(&crate::logos::widget(&symbol, 20));
    who.append(&gtk::Label::builder().label(display(&symbol)).css_classes(["heading"]).build());
    // Click the ticker to switch the window to another symbol (on the same tab).
    let switch = {
        let (state, ui, win, switcher) = (state.clone(), ui.clone(), win.clone(), switcher.clone());
        crate::panel_symbol::switcher(&state.clone(), &ui.clone(), &symbol, &who, move |_| {
            let tab = switcher.stack().and_then(|s| s.visible_child_name()).map(|n| n.to_string());
            win.close();
            open_on(&state, &ui, tab);
        })
    };
    header.pack_start(&switch);
    tb.add_top_bar(&header);
    let spinner = gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    tb.set_content(Some(&spinner));
    win.set_child(Some(&tb));
    win.present(Some(&ui.window));
    let demo = env("CHARTIZER_DEMO").is_some();
    let dark = adw::StyleManager::default().is_dark();
    // While a fresh copy loads: a small spinner in the header (the cached copy is already showing) or the big one.
    let refreshing = gtk::Spinner::builder().spinning(true).tooltip_text(w("refreshing")).visible(false).build();
    header.pack_end(&refreshing);
    glib::spawn_future_local(async move {
        // The copy kept from the last time, shown at once (no network).
        let s1 = symbol.clone();
        let cached = if demo { None } else { crate::ci::blocking(move || chartizer_data::financials_cached(&s1).map(|(f, _)| (f, chartizer_data::dividends_cached(&s1).unwrap_or_default()))).await.ok().flatten() };
        let shown = cached.is_some();
        if let Some((f, divs)) = cached {
            fill(&win, &tb, &switcher, f, divs, dark, tab.as_deref());
            refreshing.set_visible(true);
        }
        let s2 = symbol.clone();
        let res = crate::ci::blocking(move || {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            if demo {
                Ok((fin_view::demo(now), fin_view::demo_dividends(now)))
            } else {
                let s3 = s2.clone();
                let divs = std::thread::spawn(move || chartizer_data::dividends(&s3));
                let f = chartizer_data::financials(&s2).map_err(|e| e.to_string());
                f.map(|f| (f, divs.join().unwrap_or_default()))
            }
        })
        .await;
        refreshing.set_visible(false);
        match res {
            Ok(Ok((f, divs))) => fill(&win, &tb, &switcher, f, divs, dark, tab.as_deref()),
            // A failed refresh keeps the cached copy.
            Ok(Err(_)) if shown => {}
            Ok(Err(e)) => {
                let page = adw::StatusPage::builder().icon_name("x-office-spreadsheet-symbolic").title(fin_view::none_for(&symbol)).description(glib::markup_escape_text(&e).to_string()).build();
                tb.set_content(Some(&page));
            }
            Err(_) => {}
        }
    });
}

/// Shows the financials' tabs (again, with fresher data: the tab in view stays; else `tab`, as AI control asked).
fn fill(win: &adw::Dialog, tb: &adw::ToolbarView, switcher: &adw::ViewSwitcher, f: Financials, (divs, splits): (Vec<ChartEvent>, Vec<Split>), dark: bool, tab: Option<&str>) {
    if let Some(n) = &f.name {
        win.set_title(&format!("{n} · {}", w("title")));
    }
    let was = switcher.stack().and_then(|s| s.visible_child_name()).filter(|_| tb.content().is_some_and(|c| c.is::<adw::ViewStack>()));
    let stack = adw::ViewStack::new();
    let f = Rc::new(f);
    // The tab in view, the one asked for, else the one last used ("fin.tab").
    let saved = crate::options::prefs_map().get("fin.tab").and_then(|v| v.as_str().map(String::from));
    let words = fin_view::words(false, was.as_deref().or(tab).map(String::from).or(env("CHARTIZER_FIN_TAB")).or(saved).as_deref());
    let data = Rc::new((divs, splits));
    for t in words["tabs"].as_array().into_iter().flatten() {
        let (id, name) = (t[0].as_str().unwrap_or(""), t[1].as_str().unwrap_or(""));
        let (page, icon) = match id {
            "overview" => (overview(&f, dark), "view-grid-symbolic"),
            "estimates" => (estimates(&f, dark), "x-office-presentation-symbolic"),
            "dividends" => (dividends(&f, data.clone(), dark), "x-office-calendar-symbolic"),
            "statements" => (statements(&f), "view-list-symbolic"),
            _ => (earnings(&f, dark), "view-paged-symbolic"),
        };
        // The statement has its own source line (SEC filings).
        if id != "statements" {
            page.append(&caption(fin_view::source_note(&f)));
        }
        stack.add_titled_with_icon(&scrolled(&page), Some(id), name, icon);
    }
    stack.set_visible_child_name(words["tab"].as_str().unwrap_or("earnings"));
    stack.connect_visible_child_name_notify(|s| {
        if let Some(t) = s.visible_child_name() {
            crate::options::set_pref("fin.tab", Some(Value::from(t.as_str())));
        }
    });
    switcher.set_stack(Some(&stack));
    tb.set_content(Some(&stack));
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder().maximum_size(1000).child(child).margin_top(12).margin_bottom(18).margin_start(16).margin_end(16).build();
    gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build()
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
fn chart_area(height: i32, ops: impl Fn(f64) -> Vec<chartizer_core::chart::Op> + 'static) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_height(height).hexpand(true).build();
    a.set_draw_func(move |_, cr, w, _| paint::paint(cr, &ops(w as f64)));
    a
}

/// Hover shades the column under the pointer and shows its numbers in a tooltip: `items` are the chart's columns, each
/// with its "tip" (lines of [text, tone]).
fn hover_tips(area: &gtk::DrawingArea, hover: Rc<Cell<Option<usize>>>, items: impl Fn() -> Value + 'static) {
    let motion = gtk::EventControllerMotion::new();
    {
        let (hover, area) = (hover.clone(), area.clone());
        motion.connect_motion(move |_, x, _| {
            let items = items();
            let n = items.as_array().map(|a| a.len()).unwrap_or(0);
            let w = area.width() as f64 - fin_view::AXIS_W;
            let i = if x < w && n > 0 { Some((x / (w / n as f64)) as usize) } else { None };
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

/// The core's rows under a chart. Each value sits under its bar: the cells share the plot's width evenly, and the row's
/// title has the axis's.
fn fill_rows(table: &gtk::Grid, rows: &Value) {
    clear_grid(table);
    for (r, row) in rows.as_array().into_iter().flatten().enumerate() {
        let cells = gtk::Box::builder().homogeneous(true).hexpand(true).build();
        for cell in row["cells"].as_array().into_iter().flatten() {
            let l = gtk::Label::builder().css_classes(["caption", "numeric"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
            toned(&l, cell);
            cells.append(&l);
        }
        table.attach(&cells, 0, r as i32, 1, 1);
        let t = gtk::Label::builder().label(row["title"].as_str().unwrap_or("")).css_classes(["caption", "dim-label"]).xalign(0.0).margin_start(6);
        let t = t.width_request(fin_view::AXIS_W as i32 - 6).max_width_chars(1).ellipsize(gtk::pango::EllipsizeMode::End).build();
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

fn overview(f: &Rc<Financials>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let v = fin_view::overview(f, 400.0, dark, false, None);
    let stats = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).min_children_per_line(2).max_children_per_line(4).column_spacing(12).row_spacing(12).homogeneous(true).build();
    for s in v["stats"].as_array().into_iter().flatten() {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        b.append(&caption(s[0].as_str().unwrap_or("")));
        b.append(&gtk::Label::builder().label(s[1].as_str().unwrap_or("—")).xalign(0.0).css_classes(["title-4", "numeric"]).build());
        stats.insert(&b, -1);
    }
    root.append(&stats);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.set_homogeneous(true);
    for chart in fin_view::overview_charts(f, false) {
        let (c, inner) = card(chart.title);
        if chart.groups.is_empty() {
            inner.append(&caption(chart.empty));
        } else {
            let hover = Rc::new(Cell::new(None::<usize>));
            let chart = Rc::new(chart);
            let area = {
                let (chart, hover) = (chart.clone(), hover.clone());
                chart_area(170, move |w| chart.ops(w, dark, hover.get()))
            };
            let items = v["charts"].as_array().into_iter().flatten().find(|x| x["title"] == chart.title).map(|x| x["groups"].clone()).unwrap_or_default();
            hover_tips(&area, hover, move || items.clone());
            inner.append(&area);
        }
        row.append(&c);
    }
    root.append(&row);
    if let Some(n) = v["next"].as_object() {
        let (c, inner) = card(n["title"].as_str().unwrap_or(""));
        for l in n["lines"].as_array().into_iter().flatten() {
            inner.append(&gtk::Label::builder().label(l.as_str().unwrap_or("")).xalign(0.0).css_classes(["numeric"]).build());
        }
        root.append(&c);
    }
    root
}

fn earnings(f: &Rc<Financials>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    root.append(&metric_card(f, "eps", dark));
    root.append(&metric_card(f, "revenue", dark));
    root
}

/// A metric card (MetricCard): title, basis, earlier / later, quarterly / annual; the chart; Reported / Estimate /
/// Surprise rows under their bars; a note.
fn metric_card(f: &Rc<Financials>, which: &'static str, dark: bool) -> gtk::Box {
    let f = f.clone();
    bar_card(Rc::new(move |a, b, s, w, hover| fin_view::metric_parts(&f, which, a, b, s, fin_view::window(a, false), w, dark, hover, false)))
}

/// What a bar card shows for (annual, basis, shift, width, hover): the card's JSON and the chart's ops.
type BarParts = Rc<dyn Fn(bool, usize, usize, f64, Option<usize>) -> (Value, Vec<Op>)>;

/// A bar card in the metric card's shape (earnings cards, dividends per share).
fn bar_card(make: BarParts) -> gtk::Box {
    let annual = Rc::new(Cell::new(env("CHARTIZER_FIN_ANNUAL").is_some()));
    let basis = Rc::new(Cell::new(0usize));
    let shift = Rc::new(Cell::new(0usize));
    let hover = Rc::new(Cell::new(None::<usize>));
    let view = Rc::new(RefCell::new(Value::Null));
    let title = make(false, 0, 0, 600.0, None).0["title"].as_str().unwrap_or("").to_string();
    let (c, inner) = card(&title);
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
    let parts: Rc<dyn Fn(f64) -> (Value, Vec<Op>)> = {
        let (annual, basis, shift, hover) = (annual.clone(), basis.clone(), shift.clone(), hover.clone());
        Rc::new(move |w| make(annual.get(), basis.get(), shift.get(), w, hover.get()))
    };
    let compute: Rc<dyn Fn(f64) -> Value> = {
        let parts = parts.clone();
        Rc::new(move |w| parts(w).0)
    };
    let area = gtk::DrawingArea::builder().content_height(210).hexpand(true).build();
    {
        let (parts, view) = (parts.clone(), view.clone());
        area.set_draw_func(move |_, cr, w, _| {
            let (v, ops) = parts(w as f64);
            paint::paint(cr, &ops);
            *view.borrow_mut() = v;
        });
    }
    let table = gtk::Grid::builder().row_spacing(4).build();
    inner.append(&area);
    inner.append(&table);
    let note = caption("");
    inner.append(&note);
    let refresh: Rc<dyn Fn()> = {
        let (view, compute, table, note, area, earlier, later, basis_box, legend, basis) = (view.clone(), compute.clone(), table.clone(), note.clone(), area.clone(), earlier.clone(), later.clone(), basis_box.clone(), legend.clone(), basis.clone());
        let me: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let me2 = me.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            let v = compute(area.width().max(600) as f64);
            fill_rows(&table, &v["rows"]);
            note.set_text(v["note"].as_str().unwrap_or(""));
            note.set_visible(!v["note"].is_null());
            let marks = legend_markup(&v["legend"], "■");
            legend.set_visible(!marks.is_empty());
            legend.set_markup(&marks);
            earlier.set_sensitive(!v["earlier"].is_null());
            later.set_sensitive(!v["later"].is_null());
            *view.borrow_mut() = v.clone();
            basis.set(v["basis"].as_u64().unwrap_or(0) as usize);
            // The basis toggle (Adjusted / GAAP), rebuilt when the choices change.
            let bases: Vec<String> = v["bases"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(String::from)).collect();
            while let Some(ch) = basis_box.first_child() {
                basis_box.remove(&ch);
            }
            if bases.len() > 1 {
                let mut first: Option<gtk::ToggleButton> = None;
                for (k, name) in bases.iter().enumerate() {
                    let t = gtk::ToggleButton::with_label(name);
                    if let Some(g) = &first {
                        t.set_group(Some(g));
                    } else {
                        first = Some(t.clone());
                    }
                    t.set_active(k == basis.get());
                    let (basis, me) = (basis.clone(), me2.clone());
                    t.connect_toggled(move |t| {
                        if t.is_active() && basis.get() != k {
                            basis.set(k);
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
    hover_tips(&area, hover, move || view.borrow()["groups"].clone());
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

fn clear_grid(g: &gtk::Grid) {
    while let Some(ch) = g.first_child() {
        g.remove(&ch);
    }
}

/// Estimates (EstimatesTab): EPS or revenue, quarterly or annual; the actual line and the consensus fan; Actual /
/// Average / High / Low / # est. under each point; where the consensus comes from.
fn estimates(f: &Rc<Financials>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let revenue = Rc::new(Cell::new(false));
    let annual = Rc::new(Cell::new(env("CHARTIZER_FIN_ANNUAL").is_some()));
    let hover = Rc::new(Cell::new(None::<usize>));
    let view = Rc::new(RefCell::new(Value::Null));
    let (c, inner) = card("");
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    inner.append(&bar);
    let empty = gtk::Label::builder().css_classes(["dim-label"]).height_request(120).build();
    let legend = gtk::Label::builder().use_markup(true).xalign(0.0).css_classes(["caption"]).build();
    let area = gtk::DrawingArea::builder().content_height(260).hexpand(true).build();
    {
        let (f, revenue, annual, hover, view) = (f.clone(), revenue.clone(), annual.clone(), hover.clone(), view.clone());
        area.set_draw_func(move |_, cr, w, _| {
            let (v, ops) = fin_view::estimates_parts(&f, revenue.get(), annual.get(), w as f64, dark, hover.get(), false);
            paint::paint(cr, &ops);
            *view.borrow_mut() = v;
        });
    }
    let table = gtk::Grid::builder().row_spacing(4).build();
    let note = caption("");
    for w in [empty.upcast_ref::<gtk::Widget>(), legend.upcast_ref(), area.upcast_ref(), table.upcast_ref(), note.upcast_ref()] {
        inner.append(w);
    }
    let refresh: Rc<dyn Fn()> = {
        let (f, revenue, annual, table, note, area, empty, legend) = (f.clone(), revenue.clone(), annual.clone(), table.clone(), note.clone(), area.clone(), empty.clone(), legend.clone());
        Rc::new(move || {
            let (v, _) = fin_view::estimates_parts(&f, revenue.get(), annual.get(), area.width().max(600) as f64, dark, None, false);
            let is_empty = !v["empty"].is_null();
            empty.set_visible(is_empty);
            empty.set_text(v["empty"].as_str().unwrap_or(""));
            legend.set_markup(&legend_markup(&v["legend"], "━"));
            for w in [legend.upcast_ref::<gtk::Widget>(), area.upcast_ref(), table.upcast_ref(), note.upcast_ref()] {
                w.set_visible(!is_empty);
            }
            fill_rows(&table, &v["rows"]);
            note.set_text(v["footnote"].as_str().unwrap_or(""));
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
    hover_tips(&area, hover, move || view.borrow()["points"].clone());
    root.append(&c);
    root
}

/// Dividends: yield, annual amount, payout ratio and the next dates; dividends per share by quarter or year (adjusted
/// to today's shares or as paid); the last eight payments, specials marked.
fn dividends(f: &Rc<Financials>, data: Rc<(Vec<ChartEvent>, Vec<Split>)>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let v = fin_view::dividends_parts(f, &data.0, &data.1, false, 0, 0, 10, 600.0, dark, None, now).0;
    if let Some(e) = v["empty"].as_str() {
        root.append(&adw::StatusPage::builder().icon_name("x-office-calendar-symbolic").title(e).build());
        return root;
    }
    let stats = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).min_children_per_line(2).max_children_per_line(5).column_spacing(12).row_spacing(12).homogeneous(true).build();
    for s in v["stats"].as_array().into_iter().flatten() {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        b.append(&caption(s[0].as_str().unwrap_or("")));
        b.append(&gtk::Label::builder().label(s[1].as_str().unwrap_or("—")).xalign(0.0).css_classes(["title-4", "numeric"]).build());
        stats.insert(&b, -1);
    }
    root.append(&stats);
    {
        let (f, data) = (f.clone(), data.clone());
        root.append(&bar_card(Rc::new(move |a, b, s, w, hover| fin_view::dividends_parts(&f, &data.0, &data.1, a, b, s, fin_view::window(a, false), w, dark, hover, now))));
    }
    let (c, inner) = card(&w("recent"));
    let g = gtk::Grid::builder().column_spacing(24).row_spacing(4).build();
    for (i, h) in ["exDate", "amount"].iter().enumerate() {
        g.attach(&gtk::Label::builder().label(w(h)).xalign(0.0).css_classes(["dim-label"]).build(), i as i32, 0, 1, 1);
    }
    for (r, d) in v["recent"].as_array().into_iter().flatten().enumerate() {
        let row = r as i32 + 1;
        g.attach(&gtk::Label::builder().label(d["date"].as_str().unwrap_or("")).xalign(0.0).build(), 0, row, 1, 1);
        g.attach(&gtk::Label::builder().label(d["amount"].as_str().unwrap_or("")).xalign(1.0).css_classes(["numeric"]).build(), 1, row, 1, 1);
        if d["special"].as_bool() == Some(true) {
            g.attach(&gtk::Label::builder().use_markup(true).label(format!("<span foreground='#FF9800' weight='bold' size='small'>{}</span>", crate::esc(&w("special")))).xalign(0.0).build(), 2, row, 1, 1);
        }
    }
    inner.append(&g);
    root.append(&c);
    root
}

/// Statements (StatementsTab): the income statement by quarter or year, margins under their lines, losses in red.
fn statements(f: &Rc<Financials>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let (c, inner) = card(fin_view::statements(f, false, false)["title"].as_str().unwrap_or(""));
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    head.set_hexpand(true);
    bar.append(&head);
    inner.append(&bar);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    inner.append(&body);
    let fill: Rc<dyn Fn(bool)> = {
        let (f, body) = (f.clone(), body.clone());
        Rc::new(move |annual| {
            while let Some(ch) = body.first_child() {
                body.remove(&ch);
            }
            let v = fin_view::statements(&f, annual, false);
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
            for (r, row) in v["rows"].as_array().into_iter().flatten().enumerate() {
                let strong = row["strong"].as_bool() == Some(true);
                let y = r as i32 + 2;
                let t = gtk::Label::builder().label(row["title"].as_str().unwrap_or("")).xalign(0.0).build();
                t.add_css_class(if strong { "heading" } else { "dim-label" });
                g.attach(&t, 0, y, 1, 1);
                for (i, cell) in row["cells"].as_array().into_iter().flatten().enumerate() {
                    let l = gtk::Label::builder().xalign(1.0).css_classes(["numeric"]).build();
                    toned(&l, cell);
                    g.attach(&l, i as i32 + 1, y, 1, 1);
                }
            }
            body.append(&g);
            body.append(&caption(v["footnote"].as_str().unwrap_or("")));
        })
    };
    {
        let fill = fill.clone();
        bar.append(&pair(&w("quarterly"), &w("annual"), env("CHARTIZER_FIN_ANNUAL").is_some(), move |a| fill(a)));
    }
    fill(env("CHARTIZER_FIN_ANNUAL").is_some());
    root.append(&c);
    root
}
