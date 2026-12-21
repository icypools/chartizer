//! The header bar's pieces that follow the Mac's toolbar (DetailView in App.swift): the chart's symbol with its logo
//! (a click turns it into the search field), the panel buttons (Financials, Options, Portfolio, Screener, and Curve
//! for a future), the watchlist toggle, and the quote with reload at the right. A narrow window gives up room in
//! steps (`fit`, the Mac's `fit` levels): the panels' labels become icons, then Indicators' and Layout's, and the quote
//! shortens, then the starred timeframes fold into their picker, then the panel buttons leave one by one from the end
//! (Curve first), as GNOME apps move what doesn't fit into the main menu, which lists every panel, and last the chart
//! type picker (Style has it too). What still doesn't fit scrolls sideways.

use crate::{lists, load, logos, Shared, Ui};
use adw::prelude::*;
use chartizer_core::format::fmt;
use chartizer_core::names::now;
use chartizer_core::symbols::display;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CSS: &str = "
.bar-quote { padding: 0 6px; }
.bar-symbol { font-weight: bold; }
headerbar .bar-group { margin-left: 6px; }
";

/// The main menu, the window's buttons and the header's spacing and padding, before the header is built.
const END_ROOM: i32 = 120;
/// The header's padding and spacing around its two ends.
const END_PADDING: i32 = 24;
/// The level where everything has folded but the panel buttons, which then leave one level at a time.
const FOLDED: u32 = 4;
/// The chart type picker goes after the panels (Style has the same picker).
pub const TYPE_GONE: u32 = FOLDED + 6;
/// The last level.
const MAX_LEVEL: u32 = TYPE_GONE;

pub struct Toolbar {
    /// The row of controls at the header's left.
    pub start: gtk::Box,
    /// "symbol" (the button) or "search" (the field).
    pub stack: gtk::Stack,
    logo: gtk::Box,
    name: gtk::Label,
    badge: gtk::Label,
    /// A future's other contracts (front, next, third month and the dated ones); hidden for anything else.
    pub contract: gtk::MenuButton,
    pub quote: gtk::Label,
    pub reload: gtk::Button,
    pub watch: gtk::ToggleButton,
    pub panels: gtk::Box,
    /// The panel buttons in order (Financials, Options, Portfolio, Screener, Curve).
    panel_buttons: Vec<gtk::Button>,
    /// Whether the chart's symbol has a futures curve (the Curve button shows only then).
    has_curve: Cell<bool>,
    /// Labels beside an icon, each hidden from its level on.
    labels: RefCell<Vec<(gtk::Widget, u32)>>,
    /// What the bar has folded (0: nothing).
    pub level: Cell<u32>,
    /// The header's width at the last fit, and whether one is queued.
    width: Cell<i32>,
    queued: Cell<bool>,
    shown: RefCell<String>,
}

/// A 16 × 16 icon drawn with the widget's foreground color (the panels have no icon in every icon theme).
pub fn icon(kind: &'static str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(16).content_height(16).valign(gtk::Align::Center).build();
    a.set_draw_func(move |a, cr, _, _| {
        let c = a.color();
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
        cr.set_line_width(1.4);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let rect = |x: f64, y: f64, w: f64, h: f64, r: f64| {
            cr.new_sub_path();
            cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
            cr.close_path();
        };
        match kind {
            // Bars rising over a baseline.
            "financials" => {
                for (x, h) in [(2.0, 5.0), (6.5, 8.0), (11.0, 11.0)] {
                    rect(x, 13.5 - h, 3.0, h, 0.8);
                }
                let _ = cr.fill();
                cr.move_to(1.0, 15.0);
                cr.line_to(15.0, 15.0);
            }
            // A chain: a table of calls and puts around the strikes.
            "options" => {
                rect(1.2, 2.2, 13.6, 11.6, 2.0);
                for y in [6.0, 10.0] {
                    cr.move_to(1.2, y);
                    cr.line_to(14.8, y);
                }
                for x in [5.8, 10.2] {
                    cr.move_to(x, 2.2);
                    cr.line_to(x, 13.8);
                }
            }
            // A briefcase.
            "portfolio" => {
                rect(1.2, 4.7, 13.6, 9.1, 1.8);
                cr.move_to(5.5, 4.7);
                cr.line_to(5.5, 3.2);
                cr.line_to(10.5, 3.2);
                cr.line_to(10.5, 4.7);
                cr.move_to(1.2, 8.8);
                cr.line_to(14.8, 8.8);
            }
            // A saved window: a frame split in two.
            "layout" => {
                cr.rectangle(1.5, 2.5, 13.0, 11.0);
                cr.move_to(8.0, 2.5);
                cr.line_to(8.0, 13.5);
            }
            // A funnel.
            "screener" => {
                cr.move_to(1.5, 2.5);
                cr.line_to(14.5, 2.5);
                cr.line_to(9.6, 8.4);
                cr.line_to(9.6, 13.6);
                cr.line_to(6.4, 12.0);
                cr.line_to(6.4, 8.4);
                cr.close_path();
            }
            // A term structure: points joined, over the axes.
            "curve" => {
                cr.move_to(1.5, 1.5);
                cr.line_to(1.5, 14.5);
                cr.line_to(14.5, 14.5);
                let _ = cr.stroke();
                cr.move_to(3.5, 11.5);
                cr.curve_to(6.5, 10.5, 8.0, 5.5, 14.0, 3.5);
            }
            // An oscillator's wave.
            _ => {
                cr.move_to(1.2, 8.0);
                cr.curve_to(3.4, 0.5, 5.6, 0.5, 8.0, 8.0);
                cr.curve_to(10.4, 15.5, 12.6, 15.5, 14.8, 8.0);
            }
        }
        let _ = cr.stroke();
    });
    a
}

/// An icon with a label after it: a header button's child.
fn content(icon: &impl IsA<gtk::Widget>, text: &str) -> (gtk::Box, gtk::Label) {
    let b = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).build();
    let l = gtk::Label::new(Some(text));
    b.append(icon);
    b.append(&l);
    (b, l)
}

impl Toolbar {
    /// The widgets, before the window's state exists (`install` wires them). `search` is the header's field.
    pub fn new(search: &gtk::SearchEntry) -> Toolbar {
        thread_local! {
            static STYLED: Cell<bool> = const { Cell::new(false) };
        }
        if !STYLED.with(|s| s.replace(true)) {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(CSS);
            if let Some(d) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
        }
        let logo = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let name = gtk::Label::builder().css_classes(["bar-symbol"]).build();
        let badge = gtk::Label::builder().use_markup(true).valign(gtk::Align::Start).visible(false).build();
        let sb = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).build();
        sb.append(&gtk::Image::from_icon_name("system-search-symbolic"));
        sb.append(&logo);
        sb.append(&name);
        sb.append(&badge);
        let symbol = gtk::Button::builder().child(&sb).tooltip_text("Symbol search (Ctrl+K, or just start typing)").build();
        let stack = gtk::Stack::builder().hhomogeneous(false).transition_type(gtk::StackTransitionType::Crossfade).transition_duration(90).valign(gtk::Align::Center).build();
        stack.add_named(&symbol, Some("symbol"));
        stack.add_named(search, Some("search"));
        {
            let (stack, search) = (stack.clone(), search.clone());
            symbol.connect_clicked(move |_| {
                stack.set_visible_child_name("search");
                search.grab_focus();
            });
        }
        let contract = gtk::MenuButton::builder()
            .icon_name("pan-down-symbolic")
            .tooltip_text("Switch contract: front month, next month or a dated contract")
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        contract.update_property(&[gtk::accessible::Property::Label("Switch contract")]);
        let labels: RefCell<Vec<(gtk::Widget, u32)>> = RefCell::default();
        let panels = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(2).css_classes(["bar-group"]).build();
        let panel = |kind: &'static str, text: &str, tip: &str, action: &str| {
            let (c, l) = content(&icon(kind), text);
            labels.borrow_mut().push((l.upcast(), 1));
            let b = gtk::Button::builder().child(&c).tooltip_text(tip).action_name(action).css_classes(["flat"]).build();
            panels.append(&b);
            b
        };
        let financials = panel("financials", "Financials", "Earnings, revenue, P/E (Ctrl+E)", "win.financials");
        let options = panel("options", "Options", "Options chain and strategy builder (Ctrl+O)", "win.options");
        let portfolio = panel("portfolio", "Portfolio", "Portfolios: chart a basket of holdings from a start date", "win.portfolios");
        let screener = panel("screener", "Screener", "Stock screener: filter US stocks, ETFs or a watchlist on price, volume, fundamentals and technicals (Ctrl+Shift+S)", "win.screener");
        let curve = panel("curve", "Curve", "Futures curve: every contract month, vs 1W / 1M / 3M / 1Y ago", "win.curve");
        let quote = gtk::Label::builder().use_markup(true).css_classes(["numeric", "bar-quote"]).build();
        let reload = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text("Reload the chart (Ctrl+R)").build();
        let watch = gtk::ToggleButton::builder().icon_name("sidebar-show-right-symbolic").tooltip_text("Show or hide the watchlist").active(true).build();
        let panel_buttons = vec![financials.clone(), options.clone(), portfolio, screener, curve];
        Toolbar { start: gtk::Box::new(gtk::Orientation::Horizontal, 4), stack, logo, name, badge, contract, quote, reload, watch, panels, panel_buttons, has_curve: Cell::new(false), labels, level: Cell::new(0), width: Cell::new(0), queued: Cell::new(false), shown: RefCell::default() }
    }

    /// A button's label that goes at `level` (Indicators, Layout).
    pub fn fold_at(&self, label: &impl IsA<gtk::Widget>, level: u32) {
        self.labels.borrow_mut().push((label.clone().upcast(), level));
    }

    /// An icon and a label for a header button; the label goes at `level`.
    pub fn labelled(&self, icon: &impl IsA<gtk::Widget>, text: &str, level: u32) -> gtk::Box {
        let (b, l) = content(icon, text);
        self.fold_at(&l, level);
        b
    }
}

/// The search field in place of the symbol, focused; with `text` typed into it.
pub fn search(ui: &Ui, text: Option<&str>) {
    ui.bar.stack.set_visible_child_name("search");
    ui.search.grab_focus();
    if let Some(t) = text {
        ui.search.set_text(t);
        ui.search.set_position(-1);
    }
}

/// The symbol back in place of the search field (a choice was made, Escape, or the field lost focus).
pub fn search_done(ui: &Ui) {
    ui.bar.stack.set_visible_child_name("symbol");
}

/// The symbol button, the panels a symbol has and the quote, for the active chart.
pub fn refresh(state: &Shared, ui: &Rc<Ui>) {
    let symbol = state.borrow().s.symbol.clone();
    let bar = &ui.bar;
    if *bar.shown.borrow() != symbol {
        while let Some(c) = bar.logo.first_child() {
            bar.logo.remove(&c);
        }
        bar.logo.append(&logos::widget(&symbol, 18));
        bar.name.set_label(&display(&symbol));
        match lists::delay_badges(std::slice::from_ref(&symbol)).get(&symbol) {
            Some((b, delayed, tip)) => {
                bar.badge.set_markup(&format!("<span size='x-small' weight='bold'{}>{b}</span>", if *delayed { " foreground='#FF9800'" } else { "" }));
                bar.badge.set_tooltip_text(Some(tip));
                bar.badge.set_visible(true);
            }
            None => bar.badge.set_visible(false),
        }
        let at = now();
        // A future: its contract menu beside the symbol, the chart's own contract marked.
        let contracts = lists::contract_menu(&symbol, "win.chart-contract", |c| c.to_string());
        bar.contract.set_visible(contracts.is_some());
        if let Some((menu, current)) = contracts {
            if let Some(a) = ui.actions.lookup_action("chart-contract") {
                a.change_state(&current.to_variant());
            }
            bar.contract.set_menu_model(Some(&menu));
        }
        // As on the Mac: Financials and Options greyed out where they don't apply, the curve only for a future with one.
        // The window's actions, so the main menu and the shortcuts follow too (the buttons take their state).
        let enable = |name: &str, on: bool| {
            if let Some(a) = ui.window.lookup_action(name).and_downcast::<gtk::gio::SimpleAction>() {
                a.set_enabled(on);
            }
        };
        enable("financials", chartizer_core::symbols::has_financials(&symbol, at));
        enable("options", !matches!(chartizer_core::option_chain::OptionVenue::of(&symbol, at), chartizer_core::option_chain::OptionVenue::None));
        bar.has_curve.set(crate::curve::spec_of(&symbol).is_some());
        enable("curve", bar.has_curve.get());
        apply_panels(&bar.panel_buttons, bar.has_curve.get(), bar.level.get());
        *bar.shown.borrow_mut() = symbol;
        lists::select_current(state, ui);
        refit(ui);
    }
    quote(state, ui);
}

/// The quote at the bar's right: the last price, the day's change and percent in the up / down color.
pub fn quote(state: &Shared, ui: &Rc<Ui>) {
    let st = state.borrow();
    let text = match st.quotes.get(&st.s.symbol) {
        Some(q) => {
            let (dark, pc, ch) = (st.s.chart.theme.dark, q.change_percent(), q.price - q.previous_close);
            let c = if pc >= 0.0 { if dark { "#4CC2A8" } else { "#089981" } } else if dark { "#F7707B" } else { "#F23645" };
            let change = match ui.bar.level.get() {
                0..=1 => format!("{}{} ({pc:+.2}%)", if ch >= 0.0 { "+" } else { "−" }, fmt(ch.abs())),
                _ => format!("{pc:+.2}%"),
            };
            format!("<b>{}</b>  <span foreground=\"{c}\">{change}</span>", fmt(q.price))
        }
        None => String::new(),
    };
    drop(st);
    let had = ui.bar.quote.is_visible();
    ui.bar.quote.set_visible(!text.is_empty());
    if ui.bar.quote.label() != text {
        ui.bar.quote.set_markup(&text);
    }
    if had != ui.bar.quote.is_visible() {
        refit(ui);
    }
}

/// Wires the buttons and follows the header's width.
pub fn install(state: &Shared, ui: &Rc<Ui>, ruler: &gtk::DrawingArea) {
    {
        let (state, ui) = (state.clone(), ui.clone());
        ui.clone().bar.reload.connect_clicked(move |_| load(&state, &ui));
    }
    {
        let ui2 = ui.clone();
        ui.bar.watch.connect_toggled(move |b| {
            if ui2.split.shows_sidebar() != b.is_active() {
                ui2.split.set_show_sidebar(b.is_active());
            }
        });
        let ui2 = ui.clone();
        ui.split.connect_show_sidebar_notify(move |s| {
            if ui2.bar.watch.is_active() != s.shows_sidebar() {
                ui2.bar.watch.set_active(s.shows_sidebar());
            }
        });
    }
    // The ruler is as wide as the header: a new width fits the bar again.
    {
        let ui2 = Rc::downgrade(ui);
        ruler.connect_resize(move |_, w, _| {
            let Some(ui) = ui2.upgrade() else { return };
            if ui.bar.width.replace(w) != w {
                refit(&ui);
            }
        });
    }
}

/// Fits the bar again, once the pending changes are in (a new width, a symbol with a Curve button, the quote).
pub fn refit(ui: &Rc<Ui>) {
    if ui.bar.queued.replace(true) {
        return;
    }
    let ui = ui.clone();
    glib::idle_add_local_once(move || {
        ui.bar.queued.set(false);
        fit(&ui);
    });
}

/// The roomiest level whose natural width fits the header.
fn fit(ui: &Rc<Ui>) {
    let width = ui.bar.width.get();
    if width <= 0 {
        return;
    }
    let state = crate::windows::all().into_iter().find(|(_, u)| Rc::ptr_eq(u, ui)).map(|(s, _)| s);
    // The header's own natural width is no guide: it keeps its two sides equal around the (empty) title.
    let nat = |w: &gtk::Widget| if w.is_visible() { w.measure(gtk::Orientation::Horizontal, -1).1 } else { 0 };
    // The header's end as it is (the quote, reload, the main menu and the window's own buttons, which the desktop's
    // theme sizes: Ubuntu's are wider than Adwaita's), plus the header's padding and spacing.
    let end = ui.bar.reload.parent();
    let fits = || {
        let end = match &end {
            Some(e) => nat(e) + END_PADDING,
            None => nat(ui.bar.quote.upcast_ref()) + nat(ui.bar.reload.upcast_ref()) + END_ROOM,
        };
        nat(ui.bar.start.upcast_ref()) + end <= width
    };
    let mut level = 0;
    loop {
        apply(ui, level);
        if let Some(state) = &state {
            quote(state, ui);
        }
        if level == MAX_LEVEL || fits() {
            break;
        }
        level += 1;
    }
    // Folded timeframes: as many starred ones back as the room left takes (never in place of a panel button).
    if (3..=FOLDED).contains(&level) && fits() {
        ui.tf.grow(fits);
    }
}

fn apply(ui: &Ui, level: u32) {
    ui.bar.level.set(level);
    for (l, at) in ui.bar.labels.borrow().iter() {
        l.set_visible(level < *at);
    }
    ui.tf.set_compact(level >= 3);
    apply_panels(&ui.bar.panel_buttons, ui.bar.has_curve.get(), level);
}

/// Shows the panel buttons the level leaves: past `FOLDED`, one fewer per level from the end (their entries stay in
/// the main menu).
fn apply_panels(buttons: &[gtk::Button], has_curve: bool, level: u32) {
    let gone = level.saturating_sub(FOLDED) as usize;
    let mut shown: Vec<&gtk::Button> = buttons.iter().filter(|b| has_curve || b.action_name().as_deref() != Some("win.curve")).collect();
    for b in buttons {
        b.set_visible(false);
    }
    shown.truncate(shown.len().saturating_sub(gone));
    for b in shown {
        b.set_visible(true);
    }
}
