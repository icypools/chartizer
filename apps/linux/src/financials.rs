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

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    open_on(state, ui, None);
}

/// The same, on a tab ("overview", "earnings", "estimates", "dividends", "statements"; AI control's open_panel `tab`).
pub fn open_on(state: &Shared, ui: &Rc<Ui>, tab: Option<String>) {
    let symbol = state.borrow().s.symbol.clone();
    let win = adw::Window::builder().title(format!("{} · Financials", display(&symbol))).default_width(920).default_height(780).transient_for(&ui.window).build();
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let stack = adw::ViewStack::new();
    let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build();
    header.set_title_widget(Some(&switcher));
    // The company's logo and ticker.
    let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    who.append(&crate::logos::widget(&symbol, 20));
    who.append(&gtk::Label::builder().label(display(&symbol)).css_classes(["heading"]).build());
    // Click the ticker to switch the window to another symbol (on the same tab).
    let switch = {
        let (state, ui, win, stack) = (state.clone(), ui.clone(), win.clone(), stack.clone());
        crate::panel_symbol::switcher(&state.clone(), &ui.clone(), &symbol, &who, move |_| {
            let tab = stack.visible_child_name().map(|n| n.to_string());
            win.close();
            open_on(&state, &ui, tab);
        })
    };
    header.pack_start(&switch);
    tb.add_top_bar(&header);
    let spinner = gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    tb.set_content(Some(&spinner));
    win.set_content(Some(&tb));
    win.present();
    let demo = env("CHARTIZER_DEMO").is_some();
    let dark = adw::StyleManager::default().is_dark();
    // While a fresh copy loads: a small spinner in the header (the cached copy is already showing) or the big one.
    let refreshing = gtk::Spinner::builder().spinning(true).tooltip_text("Refreshing…").visible(false).build();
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
                let page = adw::StatusPage::builder().icon_name("x-office-spreadsheet-symbolic").title(format!("No financials available for {}", display(&symbol))).description(glib::markup_escape_text(&e).to_string()).build();
                tb.set_content(Some(&page));
            }
            Err(_) => {}
        }
    });
    let _ = stack;
}

/// Shows the financials' tabs (again, with fresher data: the tab in view stays; else `tab`, as AI control asked).
fn fill(win: &adw::Window, tb: &adw::ToolbarView, switcher: &adw::ViewSwitcher, f: Financials, (divs, splits): (Vec<ChartEvent>, Vec<Split>), dark: bool, tab: Option<&str>) {
    if let Some(n) = &f.name {
        win.set_title(Some(&format!("{n} · Financials")));
    }
    let was = switcher.stack().and_then(|s| s.visible_child_name()).filter(|_| tb.content().is_some_and(|c| c.is::<adw::ViewStack>()));
    let stack = adw::ViewStack::new();
    let f = Rc::new(f);
    stack.add_titled_with_icon(&scrolled(&overview(&f, dark)), Some("overview"), "Overview", "view-grid-symbolic");
    stack.add_titled_with_icon(&scrolled(&earnings(&f, dark)), Some("earnings"), "Earnings", "view-paged-symbolic");
    stack.add_titled_with_icon(&scrolled(&estimates(&f, dark)), Some("estimates"), "Estimates", "x-office-presentation-symbolic");
    stack.add_titled_with_icon(&scrolled(&dividends(&f, Rc::new((divs, splits)), dark)), Some("dividends"), "Dividends", "x-office-calendar-symbolic");
    stack.add_titled_with_icon(&scrolled(&statements(&f)), Some("statements"), "Statements", "view-list-symbolic");
    let fin_tab = env("CHARTIZER_FIN_TAB");
    match was.as_deref().or(tab).or(fin_tab.as_deref()) {
        Some(t @ ("overview" | "earnings" | "estimates" | "dividends" | "statements")) => stack.set_visible_child_name(t),
        _ => stack.set_visible_child_name("earnings"),
    }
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

fn overview(f: &Rc<Financials>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let v = fin_view::overview(f, 400.0, dark, false);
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
    for (title, which) in [("Revenue (quarterly)", 0), ("EPS, adjusted (quarterly)", 1)] {
        let (c, inner) = card(title);
        let all = if which == 0 {
            fin_view::groups(&f.quarterly, false, false, |p| (p.revenue, p.rev_est.as_ref().and_then(|e| e.avg)))
        } else {
            fin_view::groups(&f.quarterly, false, false, |p| (p.eps_actual, p.eps_est.as_ref().and_then(|e| e.avg)))
        };
        let g: Vec<fin_view::BarGroup> = all[all.len().saturating_sub(8)..].to_vec();
        if g.is_empty() {
            inner.append(&caption(if which == 0 { "No revenue data" } else { "No EPS data" }));
        } else {
            let fm = if which == 0 { fin_view::Format::Compact } else { fin_view::Format::Eps };
            inner.append(&chart_area(170, move |w| fin_view::bar_chart(&g, fm, w, 170.0, dark, None, true)));
        }
        row.append(&c);
    }
    root.append(&row);
    if let Some(n) = v["next"].as_object() {
        let (c, inner) = card(n["title"].as_str().unwrap_or("Next report"));
        for l in n["lines"].as_array().into_iter().flatten() {
            inner.append(&gtk::Label::builder().label(l.as_str().unwrap_or("")).xalign(0.0).css_classes(["numeric"]).build());
        }
        root.append(&c);
    }
    root.append(&caption(fin_view::source_note(f)));
    root
}

fn earnings(f: &Rc<Financials>, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    root.append(&metric_card(f, "eps", dark));
    root.append(&metric_card(f, "revenue", dark));
    root.append(&caption(fin_view::source_note(f)));
    root
}

/// A metric card (MetricCard): title, basis, earlier / later, quarterly / annual; the chart; Reported / Estimate /
/// Surprise rows under their bars; a note.
fn metric_card(f: &Rc<Financials>, which: &'static str, dark: bool) -> gtk::Box {
    let f = f.clone();
    bar_card(if which == "eps" { "EPS" } else { "Revenue" }, Rc::new(move |a, b, s, window, w, hover| fin_view::metric_parts(&f, which, a, b, s, window, w, dark, hover, false)))
}

/// What a bar card shows for (annual, basis, shift, window, width, hover): the card's JSON and the chart's ops.
type BarParts = Rc<dyn Fn(bool, usize, usize, usize, f64, Option<usize>) -> (Value, Vec<Op>)>;

/// A bar card in the metric card's shape (earnings cards, dividends per share).
fn bar_card(title: &str, make: BarParts) -> gtk::Box {
    let annual = Rc::new(Cell::new(env("CHARTIZER_FIN_ANNUAL").is_some()));
    let basis = Rc::new(Cell::new(0usize));
    let shift = Rc::new(Cell::new(0usize));
    let hover = Rc::new(Cell::new(None::<usize>));
    let view = Rc::new(RefCell::new(Value::Null));
    let (c, inner) = card(title);
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.append(&head);
    let basis_box = gtk::Box::builder().css_classes(["linked"]).build();
    bar.append(&basis_box);
    let spacer = gtk::Box::builder().hexpand(true).build();
    bar.append(&spacer);
    let earlier = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Earlier periods").css_classes(["flat"]).build();
    let later = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text("Later periods").css_classes(["flat"]).build();
    bar.append(&earlier);
    bar.append(&later);
    let period = gtk::Box::builder().css_classes(["linked"]).build();
    let q = gtk::ToggleButton::with_label("Quarterly");
    let y = gtk::ToggleButton::with_label("Annual");
    y.set_group(Some(&q));
    if annual.get() { y.set_active(true) } else { q.set_active(true) }
    period.append(&q);
    period.append(&y);
    bar.append(&period);
    inner.append(&bar);
    let legend = gtk::Label::builder().use_markup(true).xalign(0.0).css_classes(["caption"]).label("<span foreground='#2962FF'>■</span> Reported    <span foreground='#B2B5BE'>■</span> Estimate").build();
    inner.append(&legend);
    let window = 10usize;
    let parts: Rc<dyn Fn(f64) -> (Value, Vec<Op>)> = {
        let (annual, basis, shift, hover) = (annual.clone(), basis.clone(), shift.clone(), hover.clone());
        Rc::new(move |w| make(annual.get(), basis.get(), shift.get(), window, w, hover.get()))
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
    let table = gtk::Grid::builder().column_homogeneous(true).row_spacing(4).margin_end(fin_view::AXIS_W as i32).build();
    inner.append(&area);
    inner.append(&table);
    let note = caption("");
    inner.append(&note);
    let refresh: Rc<dyn Fn()> = {
        let (compute, table, note, area, earlier, later, basis_box, legend, basis) = (compute.clone(), table.clone(), note.clone(), area.clone(), earlier.clone(), later.clone(), basis_box.clone(), legend.clone(), basis.clone());
        let me: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let me2 = me.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            let v = compute(area.width().max(600) as f64);
            while let Some(ch) = table.first_child() {
                table.remove(&ch);
            }
            let gs = v["groups"].as_array().cloned().unwrap_or_default();
            let mut rows = vec![("Reported", "reportedText")];
            if v["showEstimate"].as_bool() == Some(true) {
                rows.push(("Estimate", "estimateText"));
            }
            if v["showSurprise"].as_bool() == Some(true) {
                rows.push(("Surprise", "surpriseText"));
            }
            for (r, (title, key)) in rows.iter().enumerate() {
                for (i, g) in gs.iter().enumerate() {
                    let text = g[*key].as_str().unwrap_or("—");
                    let l = gtk::Label::builder().label(text).css_classes(["caption", "numeric"]).build();
                    if *key == "surpriseText" {
                        if let Some(s) = g["surprise"].as_f64() {
                            l.set_markup(&format!("<span foreground='{}'>{}</span>", if s >= 0.0 { fin_view::GREEN } else { fin_view::RED }, crate::esc(text)));
                        }
                    } else if *key == "estimateText" || g[*key].is_null() {
                        l.add_css_class("dim-label");
                    }
                    table.attach(&l, i as i32, r as i32, 1, 1);
                }
                let t = gtk::Label::builder().label(*title).css_classes(["caption", "dim-label"]).xalign(0.0).margin_start(6).build();
                table.attach(&t, gs.len() as i32, r as i32, 1, 1);
            }
            note.set_text(v["note"].as_str().unwrap_or(""));
            note.set_visible(!v["note"].is_null());
            legend.set_visible(v["showEstimate"].as_bool() == Some(true));
            earlier.set_sensitive(v["shift"].as_u64() < v["maxShift"].as_u64());
            later.set_sensitive(v["shift"].as_u64().unwrap_or(0) > 0);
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
    {
        let (shift, refresh) = (shift.clone(), refresh.clone());
        earlier.connect_clicked(move |_| {
            shift.set(shift.get() + window / 2);
            refresh();
        });
    }
    {
        let (shift, refresh) = (shift.clone(), refresh.clone());
        later.connect_clicked(move |_| {
            shift.set(shift.get().saturating_sub(window / 2));
            refresh();
        });
    }
    {
        let (annual, shift, refresh) = (annual.clone(), shift.clone(), refresh.clone());
        y.connect_toggled(move |b| {
            annual.set(b.is_active());
            shift.set(0);
            refresh();
        });
    }
    // Hover shades the group under the pointer and shows its numbers in a tooltip.
    let motion = gtk::EventControllerMotion::new();
    {
        let (hover, area2, view) = (hover.clone(), area.clone(), view.clone());
        motion.connect_motion(move |_, x, _| {
            let n = view.borrow()["groups"].as_array().map(|a| a.len()).unwrap_or(0);
            let w = area2.width() as f64 - fin_view::AXIS_W;
            let i = if x < w && n > 0 { Some((x / (w / n as f64)) as usize) } else { None };
            if i != hover.get() {
                hover.set(i);
                let tip = i.and_then(|i| view.borrow()["groups"].get(i).cloned()).map(|g| {
                    let mut s = g["label"].as_str().unwrap_or("").to_string();
                    if g["forecast"].as_bool() == Some(true) {
                        s += " (forecast)";
                    }
                    for (k, t) in [("reportedText", "Reported"), ("estimateText", "Estimate"), ("surpriseText", "Surprise")] {
                        if let Some(v) = g[k].as_str() {
                            s += &format!("\n{t}  {v}");
                        }
                    }
                    s
                });
                area2.set_tooltip_text(tip.as_deref());
                area2.queue_draw();
            }
        });
    }
    {
        let (hover, area2) = (hover.clone(), area.clone());
        motion.connect_leave(move |_| {
            hover.set(None);
            area2.queue_draw();
        });
    }
    area.add_controller(motion);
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
    let (c, inner) = card("Estimates");
    let head = inner.first_child().unwrap();
    inner.remove(&head);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    inner.append(&bar);
    let empty = gtk::Label::builder().label("No estimates available").css_classes(["dim-label"]).height_request(120).build();
    let legend = gtk::Label::builder()
        .use_markup(true)
        .xalign(0.0)
        .css_classes(["caption"])
        .label(format!("<span foreground='#2962FF'>━</span> Actual    <span foreground='#FF9800'>╍</span> Average estimate    <span foreground='{}'>┅</span> High    <span foreground='{}'>┅</span> Low", fin_view::GREEN, fin_view::RED))
        .build();
    let area = gtk::DrawingArea::builder().content_height(260).hexpand(true).build();
    {
        let (f, revenue, annual, hover, view) = (f.clone(), revenue.clone(), annual.clone(), hover.clone(), view.clone());
        area.set_draw_func(move |_, cr, w, _| {
            let (v, ops) = fin_view::estimates_parts(&f, revenue.get(), annual.get(), w as f64, dark, hover.get(), false);
            paint::paint(cr, &ops);
            *view.borrow_mut() = v;
        });
    }
    let table = gtk::Grid::builder().column_homogeneous(true).row_spacing(4).margin_end(fin_view::AXIS_W as i32).build();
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
            for w in [legend.upcast_ref::<gtk::Widget>(), area.upcast_ref(), table.upcast_ref(), note.upcast_ref()] {
                w.set_visible(!is_empty);
            }
            clear_grid(&table);
            let rows = v["rows"].as_array().cloned().unwrap_or_default();
            for (r, row) in rows.iter().enumerate() {
                let cells = row["cells"].as_array().cloned().unwrap_or_default();
                for (i, cell) in cells.iter().enumerate() {
                    let l = gtk::Label::builder().label(cell.as_str().unwrap_or("—")).css_classes(["caption", "numeric"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
                    if cell.is_null() {
                        l.add_css_class("dim-label");
                    }
                    table.attach(&l, i as i32, r as i32, 1, 1);
                }
                let t = gtk::Label::builder().label(row["title"].as_str().unwrap_or("")).css_classes(["caption", "dim-label"]).xalign(0.0).margin_start(6).build();
                table.attach(&t, cells.len() as i32, r as i32, 1, 1);
            }
            note.set_text(v["footnote"].as_str().unwrap_or(""));
            area.queue_draw();
        })
    };
    {
        let (revenue, refresh) = (revenue.clone(), refresh.clone());
        bar.append(&pair("EPS", "Revenue", false, move |r| {
            revenue.set(r);
            refresh();
        }));
    }
    bar.append(&gtk::Box::builder().hexpand(true).build());
    {
        let (annual, refresh) = (annual.clone(), refresh.clone());
        bar.append(&pair("Quarterly", "Annual", annual.get(), move |a| {
            annual.set(a);
            refresh();
        }));
    }
    refresh();
    // Hover: a dashed line at the point under the pointer and its numbers in a tooltip.
    let motion = gtk::EventControllerMotion::new();
    {
        let (hover, area2, view) = (hover.clone(), area.clone(), view.clone());
        motion.connect_motion(move |_, x, _| {
            let n = view.borrow()["points"].as_array().map(|a| a.len()).unwrap_or(0);
            let w = area2.width() as f64 - fin_view::AXIS_W;
            let i = if x < w && n > 0 { Some((x / (w / n as f64)) as usize) } else { None };
            if i != hover.get() {
                hover.set(i);
                let tip = i.and_then(|i| view.borrow()["points"][i]["tip"].as_str().map(String::from));
                area2.set_tooltip_text(tip.as_deref());
                area2.queue_draw();
            }
        });
    }
    {
        let (hover, area2) = (hover.clone(), area.clone());
        motion.connect_leave(move |_| {
            hover.set(None);
            area2.queue_draw();
        });
    }
    area.add_controller(motion);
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
        root.append(&bar_card("Dividends per share", Rc::new(move |a, b, s, window, w, hover| fin_view::dividends_parts(&f, &data.0, &data.1, a, b, s, window, w, dark, hover, now))));
    }
    let (c, inner) = card("Recent dividends");
    let g = gtk::Grid::builder().column_spacing(24).row_spacing(4).build();
    for (i, h) in ["Ex-date", "Amount"].iter().enumerate() {
        g.attach(&gtk::Label::builder().label(*h).xalign(0.0).css_classes(["dim-label"]).build(), i as i32, 0, 1, 1);
    }
    for (r, d) in v["recent"].as_array().into_iter().flatten().enumerate() {
        let row = r as i32 + 1;
        g.attach(&gtk::Label::builder().label(d["date"].as_str().unwrap_or("")).xalign(0.0).build(), 0, row, 1, 1);
        g.attach(&gtk::Label::builder().label(d["amount"].as_str().unwrap_or("")).xalign(1.0).css_classes(["numeric"]).build(), 1, row, 1, 1);
        if d["special"].as_bool() == Some(true) {
            g.attach(&gtk::Label::builder().use_markup(true).label("<span foreground='#FF9800' weight='bold' size='small'>Special</span>").xalign(0.0).build(), 2, row, 1, 1);
        }
    }
    inner.append(&g);
    root.append(&c);
    root
}

/// Statements (StatementsTab): the income statement by quarter or year, margins under their lines, losses in red.
fn statements(f: &Rc<Financials>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let (c, inner) = card("Income statement");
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
                    let text = cell["text"].as_str().unwrap_or("—");
                    let l = gtk::Label::builder().label(text).xalign(1.0).css_classes(["numeric"]).build();
                    if cell["negative"].as_bool() == Some(true) {
                        l.set_markup(&format!("<span foreground='{}'>{}</span>", fin_view::RED, glib::markup_escape_text(text)));
                    } else if cell["text"].is_null() || !strong {
                        l.add_css_class("dim-label");
                    }
                    g.attach(&l, i as i32 + 1, y, 1, 1);
                }
            }
            body.append(&g);
            body.append(&caption(v["footnote"].as_str().unwrap_or("")));
        })
    };
    {
        let fill = fill.clone();
        bar.append(&pair("Quarterly", "Annual", env("CHARTIZER_FIN_ANNUAL").is_some(), move |a| fill(a)));
    }
    fill(env("CHARTIZER_FIN_ANNUAL").is_some());
    root.append(&c);
    root
}
