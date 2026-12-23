//! The Options window (OptionsView): the chain for one expiry (calls | strike | puts, ITM shading, the spot line, the
//! ATM row) and a strategy builder (presets, legs from the chain: click a bid to sell, an ask to buy; the payoff chart
//! at expiry and on a date, IV change, stats). Its state, its words and every step are the core's (options_desk.rs):
//! the window sends what was done and draws the answer.

use crate::widgets::text;
use crate::{app, env, paint, w, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Parts {
    title: adw::WindowTitle,
    /// The symbol's logo beside it.
    titled: gtk::Box,
    busy: gtk::Spinner,
    expiry: gtk::DropDown,
    /// The columns' titles over the chain (they stay as it scrolls down, and move with it sideways).
    head: gtk::ScrolledWindow,
    chain: gtk::ScrolledWindow,
    /// The strikes stepper, All Strikes and Columns above the chain.
    chain_bar: gtk::Box,
    strikes_label: gtk::Label,
    fewer: gtk::Button,
    more: gtk::Button,
    all: gtk::CheckButton,
    /// The strategy's name over its legs, and the Add Leg menu.
    name: gtk::Label,
    add_leg: gtk::MenuButton,
    legs: gtk::ListBox,
    /// The payoff chart and what goes with it (hidden without a price to work it out from).
    results: gtk::Box,
    payoff: gtk::DrawingArea,
    zoomed: gtk::Label,
    stats: gtk::Grid,
    days: gtk::Scale,
    days_label: gtk::Label,
    iv: gtk::Scale,
    iv_label: gtk::Label,
    note: gtk::Label,
    stack: gtk::Stack,
}

/// An open window: its widgets and the core's last answer.
struct Desk {
    ui: Rc<Ui>,
    parts: Parts,
    last: RefCell<Value>,
    /// The controls are being set, not used.
    syncing: Cell<bool>,
    /// The expiry menu's dates.
    expiries: RefCell<Vec<Value>>,
    /// The chain the table was last scrolled to the money for.
    centered: RefCell<String>,
    /// The window's content once the chain is there.
    first: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl Desk {
    /// A step (options_desk.rs `act`) and its answer drawn, and again when what must be fetched is in.
    fn act(self: &Rc<Self>, op: &str, mut args: Value) {
        if self.syncing.get() {
            return;
        }
        (args["fn"], args["op"]) = (json!("optionsDo"), json!(op));
        args["have"] = self.last.borrow()["table"].clone();
        let r = self.ui.here(args);
        self.syncing.set(true);
        self.show(&r);
        self.syncing.set(false);
        // Why it wasn't saved.
        if let Some(why) = r["failed"].as_str() {
            let d = adw::AlertDialog::builder().body(why).build();
            d.add_responses(&[("ok", w("ok"))]);
            d.present(Some(&self.parts.stack));
        }
    }

    fn show(self: &Rc<Self>, r: &Value) {
        let p = &self.parts;
        let old = self.last.replace(r.clone());
        p.title.set_title(text(r, "title"));
        p.title.set_subtitle(text(r, "subtitle"));
        p.busy.set_spinning(r["load"] == true);
        if let Some(f) = self.first.borrow_mut().take_if(|_| r["load"] != true) {
            f();
        }
        // A strategy of another symbol (a saved one, or AI control's): the title is on it, as the chart is.
        if r["symbol"].is_string() && old["symbol"] != r["symbol"] {
            if let Some(logo) = p.titled.first_child() {
                p.titled.remove(&logo);
            }
            p.titled.prepend(&crate::logos::widget(text(r, "symbol"), 20));
        }
        let set = &r["settings"];
        p.strikes_label.set_text(text(set, "strikesText"));
        p.strikes_label.set_sensitive(set["allStrikes"] != true);
        p.fewer.set_sensitive(set["canFewer"] == true);
        p.more.set_sensitive(set["canMore"] == true);
        p.all.set_label(Some(text(set, "allStrikesText")));
        p.all.set_active(set["allStrikes"] == true);
        // The table, the legs and the rest are drawn again only when they changed (a hover or a slider doesn't change
        // them), so an entry being typed in and the scroll position stay.
        if r["chain"].is_object() {
            apply_chain(self, &r["chain"]);
        }
        p.chain_bar.set_visible(!r["table"].is_null());
        p.head.set_visible(!r["table"].is_null());
        p.expiry.set_visible(!r["table"].is_null());
        if r["table"].is_null() && (old["note"] != r["note"] || !old["table"].is_null()) {
            p.chain.set_child(r["note"].as_str().map(|why| adw::StatusPage::builder().icon_name("dialog-information-symbolic").description(crate::esc(why)).css_classes(["compact"]).build()).as_ref());
        }
        if old["strategy"] != r["strategy"] {
            apply_legs(self, r);
        }
        let pay = &r["payoff"];
        p.stack.set_visible_child_name(if r["empty"].is_string() { "empty" } else { "strategy" });
        p.results.set_visible(!pay.is_null());
        if pay.is_null() {
            return;
        }
        let iv = pay["ivRange"].as_f64().unwrap_or(1.0);
        p.iv.set_range(-iv, iv);
        p.days.set_range(0.0, pay["maxDays"].as_f64().unwrap_or(1.0));
        p.days.set_value(pay["days"].as_f64().unwrap_or(0.0));
        p.days_label.set_text(&format!("{}  {}", w("options.date"), text(pay, "dateLabel")));
        p.iv.set_value(pay["ivPercent"].as_f64().unwrap_or(0.0));
        p.iv_label.set_text(&format!("{}  {}", w("options.ivChange"), text(pay, "ivShiftText")));
        if old["payoff"]["rows"] != pay["rows"] {
            crate::widgets::clear(&p.stats);
            for (i, r) in pay["rows"].as_array().into_iter().flatten().enumerate() {
                let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
                b.append(&gtk::Label::builder().label(r[0].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption", "dim-label"]).build());
                let value = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["numeric", "heading"]).build();
                match r[2].as_str() {
                    Some(color) => value.set_markup(&format!("<span foreground='{color}'>{}</span>", crate::esc(r[1].as_str().unwrap_or("")))),
                    None => value.set_text(r[1].as_str().unwrap_or("")),
                }
                b.append(&value);
                p.stats.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
            }
        }
        p.zoomed.set_visible(pay["zoomed"].is_string());
        p.note.set_text(text(pay, "note"));
        p.payoff.queue_draw();
    }
}

/// The Columns button's popover (OptionsView's columnsPicker): each column, the two-sided filter, Reset to Defaults.
/// Filled each time it opens (and again after a reset).
fn fill_columns(d: &Rc<Desk>, body: &gtk::Box) {
    crate::widgets::clear(body);
    let set = d.last.borrow()["settings"].clone();
    let check = |label: &str, on: bool, op: &'static str, args: Value| {
        let b = gtk::CheckButton::builder().label(label).active(on).build();
        let (d, body) = (d.clone(), body.downgrade());
        b.connect_toggled(move |b| {
            let mut a = args.clone();
            a["on"] = json!(b.is_active());
            d.act(op, a);
            // The last column can't be turned off.
            let (d, body) = (d.clone(), body.clone());
            glib::idle_add_local_once(move || {
                if let Some(b) = body.upgrade() {
                    fill_columns(&d, &b);
                }
            });
        });
        b
    };
    body.append(&gtk::Label::builder().label(w("options.columnsTitle")).css_classes(["heading"]).xalign(0.0).build());
    for c in set["columns"].as_array().into_iter().flatten() {
        let b = check(text(c, "title"), c["on"] == true, "column", json!({"key": c["key"]}));
        b.set_sensitive(c["enabled"] == true);
        body.append(&b);
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let two = check(w("options.twoSided"), set["twoSided"] == true, "twoSided", json!({}));
    two.set_tooltip_text(Some(w("options.twoSidedHint")));
    body.append(&two);
    body.append(&gtk::Label::builder().label(w("options.emptyColumns")).css_classes(["caption", "dim-label"]).wrap(true).max_width_chars(36).xalign(0.0).build());
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let reset = gtk::Button::builder().label(w("resetToDefaults")).halign(gtk::Align::Start).build();
    let (d, b) = (d.clone(), body.clone());
    reset.connect_clicked(move |_| {
        d.act("resetChain", json!({}));
        fill_columns(&d, &b);
    });
    body.append(&reset);
}

/// The Saved menu: each saved strategy (name · symbol · first expiry) with Load and Delete.
fn fill_saved(d: &Rc<Desk>, body: &gtk::Box, pop: &glib::WeakRef<gtk::Popover>) {
    crate::widgets::clear(body);
    let list = d.last.borrow()["saved"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        body.append(&gtk::Label::builder().label(w("options.noSaved")).css_classes(["dim-label"]).build());
    }
    for s in list {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&gtk::Label::builder().label(text(&s, "label")).hexpand(true).xalign(0.0).build());
        let load = gtk::Button::builder().label(w("options.load")).css_classes(["flat"]).build();
        let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(w("delete")).css_classes(["flat"]).build();
        for (b, op) in [(load, "load"), (delete, "delete")] {
            let (d, id, pop) = (d.clone(), s["id"].clone(), pop.clone());
            b.connect_clicked(move |_| {
                d.act(op, json!({"id": id}));
                if let Some(p) = pop.upgrade() {
                    p.popdown();
                }
            });
            row.append(&b);
        }
        body.append(&row);
    }
}

/// A button whose popover is filled when it opens.
fn filled_button(label: &str, tip: &str, fill: impl Fn(&gtk::Box, &glib::WeakRef<gtk::Popover>) + 'static) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).build();
    let pop = gtk::Popover::builder().child(&body).build();
    pop.connect_show(move |p| fill(&body, &p.downgrade()));
    gtk::MenuButton::builder().label(w(label)).tooltip_text(w(tip)).popover(&pop).build()
}

/// "Save…": names the strategy (its own name to start with) and saves it.
fn save_dialog(d: &Rc<Desk>, parent: &impl IsA<gtk::Widget>) {
    let entry = gtk::Entry::builder().text(d.last.borrow()["strategy"]["name"].as_str().unwrap_or("")).activates_default(true).build();
    let dialog = adw::AlertDialog::builder().heading(w("options.saveTitle")).body(w("options.saveNote")).extra_child(&entry).build();
    dialog.add_responses(&[("cancel", w("cancel")), ("save", w("save"))]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    let d = d.clone();
    dialog.connect_response(None, move |_, r| {
        if r == "save" {
            d.act("save", json!({"name": entry.text().as_str()}));
        }
    });
    dialog.present(Some(parent));
}

/// The strategy's width beside the chain (prefs.json).
const STRATEGY_WIDTH: &str = "options.strategyWidth";
const WIDTHS: (f64, f64) = chartizer_core::options_desk::STRATEGY_WIDTHS;

fn strategy_width() -> i32 {
    app::pref(STRATEGY_WIDTH).as_f64().unwrap_or_default().clamp(WIDTHS.0, WIDTHS.1) as i32
}

/// Saves the strategy's width once the divider has been dragged.
fn keep_strategy_width(paned: &gtk::Paned) {
    let queued = Rc::new(Cell::new(false));
    paned.connect_position_notify(move |p| {
        // Not when a layout moves it.
        let held = p.display().default_seat().and_then(|s| s.pointer()).is_some_and(|d| d.modifier_state().contains(gtk::gdk::ModifierType::BUTTON1_MASK));
        if !held || queued.replace(true) {
            return;
        }
        let (p, queued) = (p.clone(), queued.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
            queued.set(false);
            let width = ((p.width() - p.position()) as f64).clamp(WIDTHS.0, WIDTHS.1);
            app::set_prefs(json!({STRATEGY_WIDTH: width}));
        });
    });
}

pub fn open(ui: &Rc<Ui>) {
    open_on(ui, false);
}

/// On the strategy AI control built, whatever its symbol.
pub fn open_builder(ui: &Rc<Ui>) {
    open_on(ui, true);
}

fn open_on(ui: &Rc<Ui>, builder: bool) {
    let symbol = ui.symbol();
    let win = crate::panel_dialog(ui, w("options"), 1400, 820);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(w("options"), "");
    // The underlying's logo beside its title.
    let titled = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    titled.append(&crate::logos::widget("", 20));
    titled.append(&title);
    let title_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.set_title_widget(Some(&title_slot));
    let expiry = gtk::DropDown::from_strings(&[]);
    expiry.set_tooltip_text(Some(w("options.expiry")));
    header.pack_start(&expiry);
    let reload = gtk::Button::builder().icon_name("view-refresh-symbolic").tooltip_text(w("options.reload")).build();
    header.pack_start(&reload);
    let busy = gtk::Spinner::new();
    header.pack_start(&busy);
    let add_leg = gtk::MenuButton::builder().label(w("options.addLeg")).tooltip_text(w("options.addLegHint")).build();
    header.pack_end(&add_leg);
    let presets = gtk::MenuButton::builder().label(w("options.strategies")).tooltip_text(w("options.strategiesHint")).build();
    header.pack_end(&presets);
    tb.add_top_bar(&header);

    let chain = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).build();
    let chain_bar = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_top(8).margin_bottom(4).margin_start(8).margin_end(8).build();
    let strikes_label = gtk::Label::builder().css_classes(["caption", "numeric"]).build();
    let head = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::External).vscrollbar_policy(gtk::PolicyType::Never).hadjustment(&chain.hadjustment()).build();
    let chain_side = gtk::Box::new(gtk::Orientation::Vertical, 0);
    chain_side.append(&chain_bar);
    chain_side.append(&head);
    chain_side.append(&chain);
    let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
    side.set_margin_top(12);
    side.set_margin_bottom(12);
    side.set_margin_start(12);
    side.set_margin_end(12);
    let empty = adw::StatusPage::builder().icon_name("view-list-bullet-symbolic").title(w("options.strategy")).description(w("options.empty")).build();
    empty.add_css_class("compact");
    let strategy_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let legs = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let payoff = gtk::DrawingArea::builder().content_height(260).hexpand(true).build();
    let days = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
    let days_label = gtk::Label::builder().xalign(0.0).css_classes(["caption"]).build();
    let iv = gtk::Scale::with_range(gtk::Orientation::Horizontal, -1.0, 1.0, 1.0);
    let iv_label = gtk::Label::builder().xalign(0.0).css_classes(["caption"]).build();
    let stats = gtk::Grid::builder().column_spacing(16).row_spacing(4).column_homogeneous(true).build();
    let note = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build();
    let clear = gtk::Button::builder().label(w("options.clear")).css_classes(["flat"]).halign(gtk::Align::End).build();
    let legs_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let name = gtk::Label::builder().css_classes(["heading"]).hexpand(true).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    legs_head.append(&name);
    legs_head.append(&clear);
    strategy_box.append(&legs_head);
    strategy_box.append(&legs);
    let zoomed = gtk::Label::builder().label(w("options.zoomedHint")).xalign(0.0).css_classes(["caption", "dim-label"]).visible(false).build();
    let results = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for x in [payoff.upcast_ref::<gtk::Widget>(), zoomed.upcast_ref(), days_label.upcast_ref(), days.upcast_ref(), iv_label.upcast_ref(), iv.upcast_ref(), stats.upcast_ref(), note.upcast_ref()] {
        results.append(x);
    }
    strategy_box.append(&results);
    let stack = gtk::Stack::new();
    stack.add_named(&empty, Some("empty"));
    stack.add_named(&strategy_box, Some("strategy"));
    side.append(&stack);
    let side_scroll = gtk::ScrolledWindow::builder().child(&side).hscrollbar_policy(gtk::PolicyType::Never).build();
    // The chain on the left and the strategy on the right; in a dialog too narrow for both side by side (a small
    // window), the strategy goes under the chain.
    let wide = win.content_width() >= 1100;
    let paned = if wide {
        chain_side.set_width_request(420);
        gtk::Paned::builder().orientation(gtk::Orientation::Horizontal).position(win.content_width() - strategy_width())
    } else {
        gtk::Paned::builder().orientation(gtk::Orientation::Vertical).position(win.content_height() * 11 / 20)
    }
    .start_child(&chain_side)
    .end_child(&side_scroll)
    .resize_end_child(!wide)
    .shrink_start_child(!wide)
    .shrink_end_child(!wide)
    .build();
    if wide {
        keep_strategy_width(&paned);
    }
    tb.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
    win.set_child(Some(&tb));
    win.present(Some(&ui.window));

    let fewer = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text(w("options.fewer")).build();
    let more = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(w("options.more")).build();
    let all = gtk::CheckButton::builder().tooltip_text(w("options.allStrikesHint")).build();
    let d = Rc::new(Desk {
        ui: ui.clone(),
        parts: Parts {
            title, titled: titled.clone(), busy, expiry: expiry.clone(), head, chain, chain_bar: chain_bar.clone(), strikes_label: strikes_label.clone(), fewer: fewer.clone(), more: more.clone(), all: all.clone(),
            name, add_leg, legs, results, payoff: payoff.clone(), zoomed, stats, days: days.clone(), days_label, iv: iv.clone(), iv_label, note, stack,
        },
        last: Default::default(),
        syncing: Default::default(),
        expiries: Default::default(),
        centered: Default::default(),
        first: RefCell::new(Some(Box::new({
            let (tb, paned) = (tb.clone(), paned.clone());
            move || tb.set_content(Some(&paned))
        }))),
    });
    {
        // The window keeps its desk alive, and nothing else does once it closes.
        let keep = RefCell::new(Some(d.clone()));
        win.connect_closed(move |_| if let Some(d) = keep.take() { d.act("close", json!({})) });
    }
    // Click the title to switch the window to another symbol in place (its chain; the strategy starts over).
    {
        let d = d.clone();
        title_slot.append(&crate::panel_symbol::switcher(ui, &symbol, &titled, move |s| d.act("symbol", json!({"symbol": s}))));
    }
    let saved = {
        let d = d.clone();
        filled_button("options.saved", "options.savedHint", move |body, pop| fill_saved(&d, body, pop))
    };
    header.pack_end(&saved);
    let cols = {
        let d = d.clone();
        filled_button("options.columns", "options.columnsHint", move |body, _| fill_columns(&d, body))
    };
    {
        let save = gtk::Button::builder().label(w("options.save")).css_classes(["flat"]).halign(gtk::Align::End).build();
        let (d, w) = (d.clone(), win.clone());
        save.connect_clicked(move |_| save_dialog(&d, &w));
        legs_head.insert_child_after(&save, legs_head.first_child().as_ref());
    }
    // ±N Strikes with − and +, or all of them.
    let steps = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).css_classes(["linked"]).build();
    steps.append(&fewer);
    steps.append(&more);
    chain_bar.append(&strikes_label);
    chain_bar.append(&steps);
    chain_bar.append(&all);
    chain_bar.append(&gtk::Box::builder().hexpand(true).build());
    chain_bar.append(&cols);
    for (b, op, args) in [(&fewer, "strikes", json!({"d": -1})), (&more, "strikes", json!({"d": 1})), (&reload, "reload", json!({})), (&clear, "clear", json!({}))] {
        let d = d.clone();
        b.connect_clicked(move |_| d.act(op, args.clone()));
    }
    {
        let d = d.clone();
        all.connect_toggled(move |b| d.act("allStrikes", json!({"on": b.is_active()})));
    }
    presets.set_popover(Some(&presets_popover(&d)));
    // Add Leg's items (its shares item follows the symbol's multiplier: `apply_legs` fills the menu).
    let actions = gio::SimpleActionGroup::new();
    let act = gio::SimpleAction::new("addLeg", Some(glib::VariantTy::STRING));
    {
        let d = d.clone();
        act.connect_activate(move |_, p| {
            if let Some(id) = p.and_then(|p| p.get::<String>()) {
                d.act("add", json!({"id": id}));
            }
        });
    }
    actions.add_action(&act);
    win.insert_action_group("opt", Some(&actions));
    {
        let d = d.clone();
        expiry.connect_selected_notify(move |x| {
            let t = d.expiries.borrow().get(x.selected() as usize).cloned();
            if let Some(t) = t {
                d.act("expiry", json!({"t": t}));
            }
        });
    }
    for (scale, op) in [(&days, "days"), (&iv, "ivShift")] {
        let d = d.clone();
        scale.connect_value_changed(move |s| d.act(op, json!({"v": s.value()})));
    }
    install_payoff(&d, &payoff);
    {
        let d = d.clone();
        crate::on_dark_change(&win, move |dark| d.act("", json!({"dark": dark})));
    }
    // Debug hooks: CHARTIZER_OPTIONS_PRESET=<name> builds that strategy; for CI's screenshots, once loaded,
    // CHARTIZER_OPTIONS_SAVE=<name> saves it and opens the Saved menu, CHARTIZER_OPTIONS_COLUMNS opens the columns and
    // CHARTIZER_PAYOFF_ZOOM=<factor> zooms the payoff chart around its middle.
    let later = |ms: u64, f: Box<dyn FnOnce()>| crate::ci::after(std::time::Duration::from_millis(ms), f);
    if let Some(name) = env("CHARTIZER_OPTIONS_SAVE") {
        let d = d.clone();
        later(4000, Box::new(move || {
            d.act("save", json!({"name": name}));
            saved.popup();
        }));
    }
    if env("CHARTIZER_OPTIONS_COLUMNS").is_some() {
        later(2500, Box::new(move || cols.popup()));
    }
    if let Some(f) = env("CHARTIZER_PAYOFF_ZOOM").and_then(|f| f.parse::<f64>().ok()) {
        let d = d.clone();
        later(4000, Box::new(move || d.act("payoffZoom", json!({"factor": f}))));
    }
    d.act("open", json!({"symbol": symbol, "builder": builder, "preset": env("CHARTIZER_OPTIONS_PRESET"), "dark": adw::StyleManager::default().is_dark(), "w": 440.0, "h": 260.0}));
    let again = || {
        let d = Rc::downgrade(&d);
        move || if let Some(d) = d.upgrade() { d.act("", json!({})) }
    };
    app::follow(&tb, &format!("options/{}", ui.id), again());
    app::follow(&tb, "strategies", again());
    let (split, read) = (paned.downgrade(), again());
    app::follow(&tb, "prefs", move || {
        if let Some(p) = split.upgrade().filter(|_| wide) {
            p.set_position(p.width() - strategy_width());
        }
        read();
    });
}

/// The ready-made strategies by group, each with what it is for.
fn presets_popover(d: &Rc<Desk>) -> gtk::Popover {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&gtk::ScrolledWindow::builder().child(&body).hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(520).width_request(380).build()).build();
    for g in chartizer_ffi::call(&json!({"fn": "optionsPresets"}))["presets"].as_array().into_iter().flatten() {
        body.append(&gtk::Label::builder().label(text(g, "group")).css_classes(["caption-heading", "dim-label"]).xalign(0.0).margin_start(6).build());
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["navigation-sidebar"]).build();
        for p in g["presets"].as_array().into_iter().flatten() {
            let name = text(p, "name").to_string();
            let row = adw::ActionRow::builder().title(crate::esc(&name)).subtitle(crate::esc(text(p, "blurb"))).activatable(true).build();
            let (d, pop) = (d.clone(), pop.downgrade());
            row.connect_activated(move |_| {
                d.act("preset", json!({"name": name}));
                if let Some(p) = pop.upgrade() {
                    p.popdown();
                }
            });
            list.append(&row);
        }
        body.append(&list);
    }
    pop
}

/// The payoff chart: the core draws it, and its gestures go to the core as they come (scroll, drag, pinch, a
/// double-click fits it again), as the main chart's do.
fn install_payoff(d: &Rc<Desk>, payoff: &gtk::DrawingArea) {
    {
        let d = Rc::downgrade(d);
        payoff.set_draw_func(move |_, cr, _, _| {
            if let Some(d) = d.upgrade() {
                paint::text(cr, &d.last.borrow()["payoff"]["ops"]);
            }
        });
    }
    {
        let d = d.clone();
        payoff.connect_resize(move |_, w, h| {
            let d = d.clone();
            // After this layout pass.
            glib::idle_add_local_once(move || d.act("", json!({"w": w, "h": h})));
        });
    }
    let pointer = Rc::new(Cell::new(0.0f64));
    let motion = gtk::EventControllerMotion::new();
    {
        let (d, pointer) = (d.clone(), pointer.clone());
        motion.connect_motion(move |_, x, _| {
            if pointer.replace(x) != x {
                d.act("hover", json!({"x": x}));
            }
        });
    }
    {
        let d = d.clone();
        motion.connect_leave(move |_| d.act("hover", json!({"x": null})));
    }
    payoff.add_controller(motion);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    {
        let (d, pointer) = (d.clone(), pointer.clone());
        scroll.connect_scroll(move |c, dx, dy| {
            d.act("payoffWheel", json!({"x": pointer.get(), "dx": dx, "dy": dy, "precise": c.unit() == gtk::gdk::ScrollUnit::Surface}));
            glib::Propagation::Stop
        });
    }
    payoff.add_controller(scroll);
    let drag = gtk::GestureDrag::new();
    {
        let d = d.clone();
        drag.connect_drag_begin(move |_, x, y| d.act("payoffDown", json!({"x": x, "y": y})));
    }
    {
        let d = d.clone();
        drag.connect_drag_update(move |g, dx, dy| {
            if let Some((x, y)) = g.start_point().filter(|_| dx.abs() + dy.abs() >= 2.0) {
                d.act("payoffDrag", json!({"x": x + dx, "y": y + dy}));
            }
        });
    }
    {
        let d = d.clone();
        drag.connect_drag_end(move |_, _, _| d.act("payoffUp", json!({})));
    }
    payoff.add_controller(drag);
    let pinch = gtk::GestureZoom::new();
    {
        let (d, pointer) = (d.clone(), pointer.clone());
        pinch.connect_scale_changed(move |g, m| {
            let x = g.bounding_box_center().map(|c| c.0).unwrap_or(pointer.get());
            d.act("payoffPinch", json!({"m": m, "x": x}));
        });
    }
    {
        let d = d.clone();
        pinch.connect_end(move |_, _| d.act("payoffPinchEnd", json!({})));
    }
    payoff.add_controller(pinch);
    let click = gtk::GestureClick::new();
    {
        let d = d.clone();
        click.connect_pressed(move |_, n, _, _| {
            if n == 2 {
                d.act("payoffReset", json!({}));
            }
        });
    }
    payoff.add_controller(click);
}

/// The expiries and the chain table.
fn apply_chain(d: &Rc<Desk>, c: &Value) {
    let p = &d.parts;
    let exps: Vec<&str> = c["expiries"].as_array().into_iter().flatten().map(|e| text(e, "text")).collect();
    *d.expiries.borrow_mut() = c["expiries"].as_array().into_iter().flatten().map(|e| e["t"].clone()).collect();
    p.expiry.set_model(Some(&gtk::StringList::new(&exps)));
    if let Some(i) = c["expiries"].as_array().and_then(|a| a.iter().position(|e| e["selected"] == true)) {
        p.expiry.set_selected(i as u32);
    }
    let (head, grid, money) = chain_grid(d, c);
    p.head.set_child(Some(&head));
    p.chain.set_child(Some(&grid));
    // Another expiry (or all strikes) opens at the money.
    let key = c["center"].to_string();
    if d.centered.replace(key.clone()) != key {
        if let Some(row) = money {
            let (scroll, grid) = (p.chain.clone(), grid.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                if let Some(b) = row.compute_bounds(&grid) {
                    let a = scroll.vadjustment();
                    a.set_value((b.y() as f64 - a.page_size() / 2.0).max(0.0));
                }
            });
        }
    }
}

/// The strategy's name, the Add Leg menu, and each leg: − quantity +, what it is, its strike and expiry (from what the
/// chain lists), then its price and IV to type in.
fn apply_legs(d: &Rc<Desk>, v: &Value) {
    let p = &d.parts;
    p.name.set_text(v["strategy"]["title"].as_str().unwrap_or(""));
    let menu = gio::Menu::new();
    for i in v["strategy"]["addLeg"].as_array().into_iter().flatten() {
        menu.append(i[1].as_str(), Some(&format!("opt.addLeg::{}", i[0].as_str().unwrap_or(""))));
    }
    p.add_leg.set_menu_model(Some(&menu));
    // An entry being typed in keeps its focus and text when another edit's answer draws the legs again.
    let typing = p.legs.root().and_then(|r| r.focus()).and_then(|f| f.ancestor(gtk::Entry::static_type())).and_downcast::<gtk::Entry>().map(|e| (e.widget_name(), e.text(), e.position()));
    p.legs.remove_all();
    for (i, l) in v["strategy"]["legs"].as_array().into_iter().flatten().enumerate() {
        let row = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(8).margin_bottom(8).margin_start(10).margin_end(10).build();
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let small = |icon: &str, tip: &str, op: &'static str, e: Value| {
            let b = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).css_classes(["flat", "circular"]).build();
            let d = d.clone();
            b.connect_clicked(move |_| d.act(op, e.clone()));
            b
        };
        top.append(&small("list-remove-symbolic", w("options.fewer"), "bump", json!({"i": i, "d": -1})));
        let qty = gtk::Label::builder().width_chars(4).css_classes(["numeric"]).build();
        qty.set_markup(&format!("<span foreground='{}'><b>{}</b></span>", text(l, "quantityColor"), crate::esc(text(l, "quantityText"))));
        top.append(&qty);
        top.append(&small("list-add-symbolic", w("options.more"), "bump", json!({"i": i, "d": 1})));
        top.append(&gtk::Label::builder().label(text(l, "kindName")).hexpand(true).xalign(0.0).build());
        for (op, list, sel, tip) in [("strike", "strikes", "strikeIndex", w("options.strikeHint")), ("expiryOf", "expiries", "expiryIndex", w("options.expiryHint"))] {
            let items: Vec<(f64, String)> = l[list].as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_f64()?, x[1].as_str()?.to_string()))).collect();
            if items.is_empty() {
                // Without a chain a leg's expiry is only shown; shares have neither.
                if op == "expiryOf" && l["option"] == true {
                    top.append(&gtk::Label::builder().label(text(l, "expiryLabel")).css_classes(["dim-label"]).build());
                }
                continue;
            }
            let names: Vec<&str> = items.iter().map(|k| k.1.as_str()).collect();
            let dd = gtk::DropDown::builder().model(&gtk::StringList::new(&names)).valign(gtk::Align::Center).tooltip_text(tip).build();
            dd.set_selected(l[sel].as_u64().map(|k| k as u32).unwrap_or(gtk::INVALID_LIST_POSITION));
            let d = d.clone();
            dd.connect_selected_notify(move |dd| {
                if let Some(v) = items.get(dd.selected() as usize) {
                    d.act(op, json!({"i": i, "v": v.0}));
                }
            });
            top.append(&dd);
        }
        top.append(&small("user-trash-symbolic", w("options.removeLeg"), "remove", json!({"i": i})));
        row.append(&top);
        let values = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mut fields = vec![("price", w("options.price"), "priceText", "")];
        if l["option"] == true {
            fields.push(("iv", w("options.iv"), "ivText", "%"));
        }
        for (op, title, text, unit) in fields {
            let text = l[text].as_str().unwrap_or("").to_string();
            let e = gtk::Entry::builder().text(&text).width_chars(8).max_width_chars(8).xalign(1.0).input_purpose(gtk::InputPurpose::Number).css_classes(["numeric"]).build();
            e.set_widget_name(&format!("leg-{op}-{i}"));
            e.update_property(&[gtk::accessible::Property::Label(&title)]);
            let d = d.clone();
            // Return, or leaving the field; the core reads what was typed (and leaves the leg as it was if it can't).
            let commit = Rc::new(move |e: &gtk::Entry| {
                let now = e.text().to_string();
                if now != text {
                    e.set_text(&text);
                    d.act(op, json!({"i": i, "v": now}));
                }
            });
            {
                let commit = commit.clone();
                e.connect_activate(move |e| commit(e));
            }
            let focus = gtk::EventControllerFocus::new();
            {
                let e = e.downgrade();
                focus.connect_leave(move |_| {
                    if let Some(e) = e.upgrade().filter(|e| e.root().is_some()) {
                        commit(&e);
                    }
                });
            }
            e.add_controller(focus);
            values.append(&gtk::Label::builder().label(title).css_classes(["caption", "dim-label"]).build());
            values.append(&e);
            if !unit.is_empty() {
                values.append(&gtk::Label::builder().label(unit).css_classes(["caption", "dim-label"]).build());
            }
            if let Some((_, text, at)) = typing.as_ref().filter(|t| t.0 == e.widget_name()) {
                let (e, text, at) = (e.clone(), text.clone(), *at);
                glib::idle_add_local_once(move || {
                    e.grab_focus();
                    e.set_text(&text);
                    e.set_position(at);
                });
            }
        }
        row.append(&values);
        p.legs.append(&gtk::ListBoxRow::builder().child(&row).activatable(false).build());
    }
}

/// Calls | strike | puts: the columns' titles, the rows (each column as wide in both), and the row at the money. A click
/// on a bid sells one, on an ask buys one.
fn chain_grid(d: &Rc<Desk>, c: &Value) -> (gtk::Grid, gtk::Grid, Option<gtk::Widget>) {
    let cols: Vec<&Value> = c["columns"].as_array().into_iter().flatten().collect();
    let n = cols.len() as i32;
    let new_grid = || gtk::Grid::builder().halign(gtk::Align::Center).margin_start(8).margin_end(8).margin_top(4).margin_bottom(8).build();
    let (top, grid) = (new_grid(), new_grid());
    let widths: Vec<gtk::SizeGroup> = (0..2 * n + 1).map(|_| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal)).collect();
    let (tint, accent) = (text(c, "itmTint"), text(c, "accent"));
    let head = |t: &str, at: i32| {
        let l = gtk::Label::builder().label(t).css_classes(["caption-heading", "dim-label"]).xalign(1.0).margin_start(10).margin_end(4).build();
        widths[at as usize].add_widget(&l);
        top.attach(&l, at, 1, 1, 1);
    };
    top.attach(&gtk::Label::builder().label(w("options.calls")).css_classes(["heading"]).build(), 0, 0, n, 1);
    top.attach(&gtk::Label::builder().label(w("options.puts")).css_classes(["heading"]).build(), n + 1, 0, n, 1);
    for (i, x) in cols.iter().enumerate() {
        let t = text(x, "title");
        head(t, i as i32);
        head(t, 2 * n - i as i32);
    }
    let strikes = gtk::Label::builder().label(w("options.strike")).css_classes(["caption-heading"]).margin_start(14).margin_end(14).build();
    widths[n as usize].add_widget(&strikes);
    top.attach(&strikes, n, 1, 1, 1);
    let spot = c["spotIndex"].as_u64().unwrap_or(0) as usize;
    let rows = c["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
    let spot_line = |r: i32| {
        let sep = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        sep.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).css_classes(["accent-line"]).build());
        sep.append(&gtk::Label::builder().label(text(c, "spotText")).css_classes(["caption-heading", "accent"]).build());
        sep.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
        grid.attach(&sep, 0, r, 2 * n + 1, 1);
    };
    let mut money = None;
    let mut r = 0;
    for (k, row) in rows.iter().enumerate() {
        if k == spot {
            spot_line(r);
            r += 1;
        }
        for (side, kind, at) in [("call", "C", 0), ("put", "P", n + 1)] {
            let cell = &row[side];
            let bx = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            let fill = if cell["held"] == true { format!("background: alpha({accent}, 0.22); ") } else if cell["itm"] == true { format!("background: {tint}; ") } else { String::new() };
            crate::widgets::style(&bx, &format!("box {{ {fill}padding: 3px 0; }}"));
            let mut order: Vec<usize> = (0..cols.len()).collect();
            if side == "put" {
                order.reverse();
            }
            for i in order {
                let t = cell["text"][i].as_str().unwrap_or("");
                let l = gtk::Label::builder().label(t).xalign(1.0).css_classes(["caption", "numeric"]).width_chars(7).margin_start(10).margin_end(4).build();
                let color = cell["color"][i].as_str();
                if let Some(color) = color {
                    l.set_markup(&format!("<span foreground='{color}'>{}</span>", crate::esc(t)));
                }
                let tap = cols[i]["tap"].as_i64().unwrap_or(0);
                if let (true, Some(color)) = (tap != 0 && !cell.is_null(), color) {
                    crate::widgets::style(&l, &format!("label {{ background: alpha({color}, 0.08); border-radius: 3px; }} label:hover {{ background: alpha({color}, 0.24); }}"));
                    l.set_cursor_from_name(Some("pointer"));
                    l.set_tooltip_text(cell["hint"][i].as_str());
                    let click = gtk::GestureClick::new();
                    let (d, e) = (d.clone(), json!({"kind": kind, "strike": row["strike"], "quantity": tap}));
                    click.connect_pressed(move |_, _, _, _| d.act("quote", e.clone()));
                    l.add_controller(click);
                }
                widths[if side == "put" { 2 * n as usize - i } else { i }].add_widget(&l);
                bx.append(&l);
            }
            grid.attach(&bx, at, r, n, 1);
        }
        let atm = row["atm"] == true;
        let strike = gtk::Label::builder().label(text(row, "strikeText")).css_classes(if atm { vec!["heading", "numeric", "accent"] } else { vec!["heading", "numeric"] }).margin_start(14).margin_end(14).build();
        widths[n as usize].add_widget(&strike);
        grid.attach(&strike, n, r, 1, 1);
        if atm {
            money = Some(strike.upcast());
        }
        r += 1;
    }
    if spot >= rows.len() {
        spot_line(r);
    }
    (top, grid, money)
}

