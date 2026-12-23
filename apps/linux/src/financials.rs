//! The Financials window: an overview, earnings, estimates, dividends and the income statement. The core has the data, the
//! words, what is picked and the charts (fin_desk.rs, its `finView` and `finCard`); this file lays them out.

use crate::widgets::{clear, list, text};
use crate::{app, paint, w, Ui};
use adw::prelude::*;
use gtk::pango::EllipsizeMode;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Window {
    ui: Rc<Ui>,
    symbol: String,
    win: adw::Dialog,
    body: adw::ToolbarView,
    refreshing: gtk::Spinner,
    stack: adw::ViewStack,
    /// The tab's page as it is drawn, and its cards.
    shown: RefCell<Value>,
    cards: RefCell<Vec<Rc<Card>>>,
}

/// The window, on the tab last used.
pub fn open(ui: &Rc<Ui>) {
    let symbol = ui.symbol();
    let v = chartizer_ffi::call(&json!({"fn": "finView", "symbol": symbol}));
    let win = crate::panel_dialog(ui, text(&v, "windowTitle"), 920, 780);
    let body = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let stack = adw::ViewStack::new();
    header.set_title_widget(Some(&adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build()));
    // The company's logo and ticker; a click switches the window to another symbol, on the same tab.
    let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    who.append(&crate::logos::widget(&symbol, 20));
    who.append(&gtk::Label::builder().label(chartizer_core::symbols::display(&symbol)).css_classes(["heading"]).build());
    let (u, d) = (ui.clone(), win.clone());
    header.pack_start(&crate::panel_symbol::switcher(ui, &symbol, &who, move |_| {
        d.close();
        open(&u);
    }));
    // While a fresh copy loads: a small spinner in the header (the kept one shows meanwhile) or the big one.
    let refreshing = gtk::Spinner::builder().spinning(true).tooltip_text(w("fin.refreshing")).visible(false).build();
    header.pack_end(&refreshing);
    body.add_top_bar(&header);
    body.set_content(Some(&spinner()));
    win.set_child(Some(&body));
    for t in list(&v, "tabs") {
        let id = t[0].as_str().unwrap_or("");
        let icon = match id {
            "overview" => "view-grid-symbolic",
            "estimates" => "x-office-presentation-symbolic",
            "dividends" => "x-office-calendar-symbolic",
            "statements" => "view-list-symbolic",
            _ => "view-paged-symbolic",
        };
        let clamp = adw::Clamp::builder().maximum_size(1000).margin_top(12).margin_bottom(18).margin_start(16).margin_end(16).build();
        let page = gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        stack.add_titled_with_icon(&page, Some(id), t[1].as_str().unwrap_or(""), icon);
    }
    stack.set_visible_child_name(text(&v, "tab"));
    let me = Rc::new(Window { ui: ui.clone(), symbol, win: win.clone(), body: body.clone(), refreshing, stack: stack.clone(), shown: RefCell::default(), cards: RefCell::default() });
    let m = me.clone();
    stack.connect_visible_child_name_notify(move |s| m.show(s.visible_child_name().as_deref()));
    me.show(None);
    app::follow(&body, "financials", move || me.show(None));
    let ui2 = ui.clone();
    win.connect_closed(move |_| _ = ui2.here(json!({"fn": "finClose"})));
    win.present(Some(&ui.window));
}

fn spinner() -> gtk::Spinner {
    gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()
}

fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, 18)
}

fn caption(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build()
}

fn card() -> (gtk::Box, gtk::Box) {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["card"]).build();
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    b.append(&inner);
    (b, inner)
}

fn titled(title: &str) -> (gtk::Box, gtk::Box) {
    let (b, inner) = card();
    inner.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build());
    (b, inner)
}

impl Window {
    /// The tab picked (None: the one the core has), drawn again where it changed.
    fn show(self: &Rc<Self>, tab: Option<&str>) {
        let mut v = chartizer_ffi::call(&json!({"fn": "finView", "symbol": self.symbol, "tab": tab}));
        self.refreshing.set_visible(v["refreshing"].take() == true);
        if v["loading"] == true {
            return;
        }
        if let Some(e) = v["error"].as_str() {
            let page = adw::StatusPage::builder().icon_name("x-office-spreadsheet-symbolic").title(text(&v, "heading")).description(crate::esc(e)).build();
            return self.body.set_content(Some(&page));
        }
        if self.body.content().as_ref() != Some(self.stack.upcast_ref()) {
            self.body.set_content(Some(&self.stack));
        }
        if *self.shown.borrow() == v {
            return self.cards.borrow().iter().for_each(|c| c.show(&c.ask(json!({}))));
        }
        self.shown.replace(v.clone());
        self.win.set_title(text(&v, "windowTitle"));
        let at = self.stack.child_by_name(text(&v, "tab")).and_downcast::<gtk::ScrolledWindow>().and_then(|p| p.child()).and_downcast::<gtk::Viewport>();
        if let Some(at) = at.and_then(|p| p.child()).and_downcast::<adw::Clamp>() {
            at.set_child(Some(&self.fill(&v)));
        }
    }

    fn fill(self: &Rc<Self>, v: &Value) -> gtk::Box {
        let root = column();
        if v["waiting"] == true {
            root.append(&spinner());
        }
        if let Some(e) = v["empty"].as_str() {
            root.append(&adw::StatusPage::builder().icon_name("x-office-calendar-symbolic").title(e).build());
        }
        let stats = v["stats"].as_array().map_or(0, Vec::len) as u32;
        if stats > 0 {
            root.append(&crate::widgets::figures(&v["stats"], if stats > 5 { 4 } else { stats }, 12));
        }
        let cards: Vec<Rc<Card>> = list(v, "cards").map(|id| Card::new(self, id.clone())).collect();
        // The overview's two side by side.
        let row = gtk::Box::builder().spacing(16).homogeneous(true).build();
        let pair = v["tab"] == "overview";
        cards.iter().for_each(|c| if pair { &row } else { &root }.append(&c.root));
        if pair {
            root.append(&row);
        }
        self.cards.replace(cards);
        if v["next"].is_object() {
            let (c, inner) = titled(text(&v["next"], "title"));
            for l in list(&v["next"], "lines") {
                inner.append(&gtk::Label::builder().label(l.as_str().unwrap_or("")).xalign(0.0).css_classes(["numeric"]).build());
            }
            root.append(&c);
        }
        if v["recent"].is_object() {
            let (c, inner) = titled(text(&v["recent"], "title"));
            inner.append(&recent(&v["recent"]));
            root.append(&c);
        }
        if let Some(s) = v["source"].as_str() {
            root.append(&caption(s));
        }
        root
    }
}

/// The last dividends, the special ones marked.
fn recent(v: &Value) -> gtk::Grid {
    let g = gtk::Grid::builder().column_spacing(24).row_spacing(4).build();
    for (i, h) in list(v, "columns").enumerate() {
        g.attach(&gtk::Label::builder().label(h.as_str().unwrap_or("")).xalign(0.0).css_classes(["dim-label"]).build(), i as i32, 0, 1, 1);
    }
    for (r, d) in list(v, "rows").enumerate() {
        let (row, said) = (r as i32 + 1, |i: usize| d[i].as_str().unwrap_or(""));
        g.attach(&gtk::Label::builder().label(said(0)).xalign(0.0).build(), 0, row, 1, 1);
        g.attach(&gtk::Label::builder().label(said(1)).xalign(1.0).css_classes(["numeric"]).build(), 1, row, 1, 1);
        if !said(2).is_empty() {
            g.attach(&gtk::Label::builder().use_markup(true).label(format!("<span foreground='{}' weight='bold' size='small'>{}</span>", chartizer_core::format::MARK, crate::esc(said(2)))).xalign(0.0).build(), 2, row, 1, 1);
        }
    }
    g
}

/// One card: its title, what can be picked on it, the chart with its legend and rows (or the statement), a note.
struct Card {
    ui: Rc<Ui>,
    symbol: String,
    id: Value,
    root: gtk::Box,
    title: gtk::Label,
    choice: Choice,
    steps: [(gtk::Button, &'static str); 2],
    periods: Choice,
    empty: gtk::Label,
    legend: gtk::Label,
    chart: gtk::Overlay,
    area: gtk::DrawingArea,
    tip: gtk::Label,
    table: gtk::Grid,
    note: gtk::Label,
    /// The core's answer as it is drawn, and the width it was made for.
    drawn: RefCell<Value>,
    width: Cell<i32>,
}

impl Card {
    fn new(of: &Window, id: Value) -> Rc<Card> {
        crate::widgets::css(".fin-tip { background: @popover_bg_color; color: @popover_fg_color; border: 1px solid alpha(currentColor, 0.15); border-radius: 6px; padding: 6px; }");
        let (root, inner) = card();
        let icon = |name: &str, word: &str| gtk::Button::builder().icon_name(name).tooltip_text(w(word)).css_classes(["flat"]).build();
        let area = gtk::DrawingArea::builder().hexpand(true).build();
        let me = Rc::new(Card {
            ui: of.ui.clone(),
            symbol: of.symbol.clone(),
            id,
            root,
            title: gtk::Label::builder().xalign(0.0).css_classes(["heading"]).build(),
            choice: Choice::default(),
            steps: [(icon("go-previous-symbolic", "fin.earlier"), "earlier"), (icon("go-next-symbolic", "fin.later"), "later")],
            periods: Choice::default(),
            empty: caption(""),
            legend: gtk::Label::builder().use_markup(true).xalign(0.0).css_classes(["caption"]).build(),
            chart: gtk::Overlay::builder().child(&area).build(),
            area,
            tip: gtk::Label::builder().halign(gtk::Align::Start).valign(gtk::Align::Start).margin_top(20).can_target(false).css_classes(["caption", "numeric", "fin-tip"]).build(),
            table: gtk::Grid::builder().row_spacing(4).build(),
            note: caption(""),
            drawn: RefCell::default(),
            width: Cell::new(600),
        });
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        bar.append(&me.title);
        bar.append(&me.choice.root);
        bar.append(&gtk::Box::builder().hexpand(true).build());
        for (b, way) in &me.steps {
            let (c, way) = (Rc::downgrade(&me), *way);
            b.connect_clicked(move |_| if let Some(c) = c.upgrade() { c.pick(json!({"step": way})) });
            bar.append(b);
        }
        bar.append(&me.periods.root);
        me.chart.add_overlay(&me.tip);
        for part in [bar.upcast_ref::<gtk::Widget>(), me.empty.upcast_ref(), me.legend.upcast_ref(), me.chart.upcast_ref(), me.table.upcast_ref(), me.note.upcast_ref()] {
            inner.append(part);
        }
        let c = Rc::downgrade(&me);
        me.area.set_draw_func(move |_, cr, width, _| {
            let Some(c) = c.upgrade() else { return };
            if c.width.replace(width) != width {
                c.drawn.replace(c.ask(json!({})));
            }
            paint::text(cr, &c.drawn.borrow()["ops"]);
        });
        // The column under the pointer shows its numbers in a bubble.
        let motion = gtk::EventControllerMotion::new();
        let c = Rc::downgrade(&me);
        motion.connect_motion(move |_, x, _| if let Some(c) = c.upgrade() { c.hover(json!(x)) });
        let c = Rc::downgrade(&me);
        motion.connect_leave(move |_| if let Some(c) = c.upgrade() { c.hover(Value::Null) });
        me.area.add_controller(motion);
        me.show(&me.ask(json!({})));
        me
    }

    /// The card after what `v` picks on it.
    fn ask(&self, mut v: Value) -> Value {
        (v["fn"], v["symbol"], v["card"], v["w"]) = (json!("finCard"), json!(self.symbol), self.id.clone(), json!(self.width.get()));
        self.ui.here(v)
    }

    fn pick(self: &Rc<Self>, v: Value) {
        self.show(&self.ask(v));
    }

    fn hover(&self, x: Value) {
        let v = self.ask(json!({"x": x}));
        if v["tip"] != self.drawn.borrow()["tip"] {
            self.draw(v);
        }
    }

    fn draw(&self, v: Value) {
        let lines: Vec<String> = list(&v, "tip").map(|l| toned(l[0].as_str().unwrap_or(""), l[1].as_str())).collect();
        self.tip.set_visible(!lines.is_empty());
        self.tip.set_markup(&lines.join("\n"));
        self.tip.set_margin_start(v["tipX"].as_f64().unwrap_or(0.0) as i32);
        self.drawn.replace(v);
        self.area.queue_draw();
    }

    fn show(self: &Rc<Self>, v: &Value) {
        self.title.set_text(text(v, "title"));
        self.choice.show(self, &v["choice"], "choice");
        self.periods.show(self, &v["periods"], "period");
        for (b, way) in &self.steps {
            b.set_visible(v["steps"].is_object());
            b.set_sensitive(v["steps"][way] == true);
        }
        let put = |l: &gtk::Label, t: &str| {
            l.set_visible(!t.is_empty());
            l.set_label(t);
        };
        put(&self.empty, text(v, "empty"));
        put(&self.note, text(v, "note"));
        let mark = |l: &Value| format!("<span foreground='{}'>{}</span> {}", l[1].as_str().unwrap_or(""), match l[2].as_str() { Some("square") => "■", Some("dashed") => "╍", _ => "━" }, crate::esc(l[0].as_str().unwrap_or("")));
        put(&self.legend, &list(v, "legend").map(mark).collect::<Vec<_>>().join("    "));
        self.chart.set_visible(v["ops"].is_string() && v["empty"].is_null());
        self.area.set_content_height(v["height"].as_f64().unwrap_or(0.0) as i32);
        clear(&self.table);
        if v["columns"].is_array() { self.statement(v) } else { self.rows(v) }
        self.draw(v.clone());
    }

    /// The core's rows under a chart. Each value sits under its bar: the cells share the plot's width evenly, and the
    /// row's title has the axis's.
    fn rows(&self, v: &Value) {
        let axis = v["axisWidth"].as_f64().unwrap_or(0.0) as i32;
        for (r, row) in list(v, "rows").enumerate() {
            let cells = gtk::Box::builder().homogeneous(true).hexpand(true).build();
            for c in list(row, "cells") {
                cells.append(&gtk::Label::builder().use_markup(true).label(cell(c)).css_classes(["caption", "numeric"]).ellipsize(EllipsizeMode::End).build());
            }
            self.table.attach(&cells, 0, r as i32, 1, 1);
            let t = gtk::Label::builder().label(text(row, "title")).css_classes(["caption", "dim-label"]).xalign(0.0).margin_start(6);
            self.table.attach(&t.width_request((axis - 6).max(-1)).max_width_chars(1).ellipsize(EllipsizeMode::End).build(), 1, r as i32, 1, 1);
        }
    }

    /// The income statement: margins under their lines, losses in red.
    fn statement(&self, v: &Value) {
        let g = gtk::Grid::builder().column_spacing(10).row_spacing(6).hexpand(true).build();
        g.attach(&gtk::Label::builder().width_request(140).build(), 0, 0, 1, 1);
        let mut across = 1;
        for c in list(v, "columns") {
            g.attach(&gtk::Label::builder().label(c.as_str().unwrap_or("")).xalign(1.0).hexpand(true).css_classes(["caption-heading", "dim-label"]).build(), across, 0, 1, 1);
            across += 1;
        }
        g.attach(&gtk::Separator::new(gtk::Orientation::Horizontal), 0, 1, across, 1);
        for (r, row) in list(v, "rows").enumerate() {
            let y = r as i32 + 2;
            g.attach(&gtk::Label::builder().label(text(row, "title")).xalign(0.0).css_classes([if row["strong"] == true { "heading" } else { "dim-label" }]).build(), 0, y, 1, 1);
            for (i, c) in list(row, "cells").enumerate() {
                g.attach(&gtk::Label::builder().use_markup(true).label(cell(c)).xalign(1.0).css_classes(["numeric"]).build(), i as i32 + 1, y, 1, 1);
            }
        }
        self.table.attach(&g, 0, 0, 1, 1);
    }
}

/// A text in the core's tone ("title", "value", "secondary", "up", "down").
fn toned(text: &str, tone: Option<&str>) -> String {
    let text = crate::esc(text);
    match tone {
        Some("up") => format!("<span foreground='{}'>{text}</span>", chartizer_core::theme::palette::UP),
        Some("down") => format!("<span foreground='{}'>{text}</span>", chartizer_core::theme::palette::DOWN),
        Some("secondary") => format!("<span alpha='60%'>{text}</span>"),
        Some("title") => format!("<b>{text}</b>"),
        _ => text.to_string(),
    }
}

fn cell(c: &Value) -> String {
    toned(text(c, "text"), c["tone"].as_str())
}

/// One of several, side by side ({"names","picked"}).
struct Choice {
    root: gtk::Box,
    names: RefCell<Value>,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { root: gtk::Box::builder().css_classes(["linked"]).valign(gtk::Align::Center).build(), names: RefCell::default() }
    }
}

impl Choice {
    fn show(&self, card: &Rc<Card>, c: &Value, op: &'static str) {
        self.root.set_visible(c.is_object());
        // (Its buttons stay while it says the same: the one pressed keeps the keyboard.)
        if self.names.replace(c["names"].clone()) != c["names"] {
            clear(&self.root);
            let mut first: Option<gtk::ToggleButton> = None;
            for (k, name) in list(c, "names").enumerate() {
                let b = gtk::ToggleButton::builder().label(name.as_str().unwrap_or("")).active(c["picked"] == k).build();
                match &first {
                    Some(f) => b.set_group(Some(f)),
                    None => first = Some(b.clone()),
                }
                let card = Rc::downgrade(card);
                b.connect_toggled(move |b| if let Some(c) = card.upgrade().filter(|_| b.is_active()) { c.pick(json!({op: k})) });
                self.root.append(&b);
            }
        }
    }
}
