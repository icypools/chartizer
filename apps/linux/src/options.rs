//! The Options window (OptionsView): the chain for one expiry (calls | strike | puts, ITM shading, the spot line, the
//! ATM row) and a strategy builder (presets, legs from the chain: click a side to buy, right-click to sell; the payoff
//! chart at expiry and on a date, IV shift, stats). Everything comes from the core's optionsView call.

use crate::{env, paint, Shared, Ui};
use adw::prelude::*;
use chartizer_core::options::PayoffView;
use chartizer_core::session::ops_from_str;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct St {
    symbol: String,
    demo: bool,
    dark: bool,
    expiry: Option<f64>,
    /// The strategy as sent back: a preset to build, or legs.
    strategy: Value,
    days: f64,
    iv_shift: f64,
    hover: Option<f64>,
    width: f64,
    last: Value,
}

impl St {
    fn request(&self) -> Value {
        json!({
            "fn": "optionsView", "symbol": self.symbol, "demo": self.demo, "dark": self.dark, "expiry": self.expiry,
            "strategy": self.strategy, "daysForward": self.days, "ivShift": self.iv_shift, "hover": self.hover,
            "w": self.width.max(300.0), "h": 260.0,
            "columns": columns(), "twoSidedOnly": two_sided(),
        })
    }
}

/// prefs.json, where the chain's columns and the two-sided filter are kept (the Mac's keys).
pub fn prefs_map() -> serde_json::Map<String, Value> {
    crate::user_read(crate::config_dir().join("prefs.json")).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default()
}

pub fn set_pref(key: &str, v: Option<Value>) {
    let mut m = prefs_map();
    match v {
        Some(v) => m.insert(key.into(), v),
        None => m.remove(key),
    };
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("prefs.json"), chartizer_core::prefs::file_text(&m));
    crate::undo::changed();
}

/// The chain's columns each side ("options.columns"; the shipped ones by default).
fn columns() -> Vec<String> {
    prefs_map()
        .get("options.columns")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_else(|| chartizer_core::options_view::DEFAULT_COLUMNS.iter().map(|s| s.to_string()).collect())
}

fn two_sided() -> bool {
    prefs_map().get("options.twoSided").and_then(Value::as_bool).unwrap_or(chartizer_core::options_view::DEFAULT_TWO_SIDED_ONLY)
}

/// The Columns button's popover (OptionsView's columnsPicker): each column, the two-sided filter, Reset to defaults.
fn columns_button(sh: &Shared2) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).build();
    let pop = gtk::Popover::builder().child(&body).build();
    // Filled each time it opens (and again after Reset to defaults).
    let fill: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let (body, sh, me2) = (body.clone(), sh.clone(), Rc::downgrade(&fill));
        {
            *fill.borrow_mut() = Some(Rc::new(move || {
                while let Some(c) = body.first_child() {
                    body.remove(&c);
                }
                body.append(&gtk::Label::builder().label("Columns (Each Side)").css_classes(["heading"]).xalign(0.0).build());
                let cur = columns();
                for (key, title) in chartizer_core::options_view::COLUMNS {
                    let b = gtk::CheckButton::builder().label(*title).active(cur.iter().any(|c| c == key)).build();
                    let sh = sh.clone();
                    b.connect_toggled(move |b| {
                        let mut c = columns();
                        c.retain(|x| x != key);
                        if b.is_active() {
                            c.push(key.to_string());
                        }
                        let ordered: Vec<&str> = chartizer_core::options_view::COLUMNS.iter().map(|x| x.0).filter(|k| c.iter().any(|x| x == k)).collect();
                        set_pref("options.columns", Some(json!(ordered)));
                        refresh(&sh);
                    });
                    body.append(&b);
                }
                body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                let two = gtk::CheckButton::builder()
                    .label("Only strikes with both a call and a put")
                    .tooltip_text("Index weeklies list many strikes on one side only; hiding them keeps each row a call and a put")
                    .active(two_sided())
                    .build();
                {
                    let sh = sh.clone();
                    two.connect_toggled(move |b| {
                        set_pref("options.twoSided", Some(json!(b.is_active())));
                        refresh(&sh);
                    });
                }
                body.append(&two);
                body.append(&gtk::Label::builder().label("Empty columns (no volume or open interest from the source) are hidden.").css_classes(["caption", "dim-label"]).wrap(true).max_width_chars(36).xalign(0.0).build());
                body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                let reset = gtk::Button::builder().label("Reset to Defaults").halign(gtk::Align::Start).build();
                {
                    let (sh, me) = (sh.clone(), me2.clone());
                    reset.connect_clicked(move |_| {
                        set_pref("options.columns", None);
                        set_pref("options.twoSided", None);
                        refresh(&sh);
                        if let Some(f) = me.upgrade().and_then(|m| m.borrow().clone()) {
                            f();
                        }
                    });
                }
                body.append(&reset);
            }));
        }
    }
    {
        let fill = fill.clone();
        pop.connect_show(move |_| {
            if let Some(f) = fill.borrow().clone() {
                f();
            }
        });
    }
    gtk::MenuButton::builder().label("Columns").tooltip_text("Choose the columns, greeks included").popover(&pop).build()
}

struct Parts {
    title: adw::WindowTitle,
    expiry: gtk::DropDown,
    chain: gtk::ScrolledWindow,
    legs: gtk::ListBox,
    payoff: gtk::DrawingArea,
    stats: gtk::Grid,
    days: gtk::Scale,
    days_label: gtk::Label,
    iv: gtk::Scale,
    iv_label: gtk::Label,
    note: gtk::Label,
    strategy_box: gtk::Box,
    empty: adw::StatusPage,
    stack: gtk::Stack,
    syncing: std::cell::Cell<bool>,
}

type Shared2 = (Rc<RefCell<St>>, Rc<Parts>);

thread_local! {
    /// The open Options window, for AI control's strategies to show in.
    static OPEN: RefCell<Option<(std::rc::Weak<RefCell<St>>, std::rc::Weak<Parts>)>> = const { RefCell::new(None) };
}

/// The strategy AI control's builder holds, as the view's request takes it (None before any, or without legs).
fn builder_strategy() -> Option<(String, Value)> {
    let b = chartizer_ffi::call(&json!({"fn": "optionsBuilder"}));
    let s = &b["strategy"];
    let legs: Vec<Value> = s["legs"].as_array()?.iter().map(|l| json!({"kind": l["kind"], "quantity": l["quantity"], "strike": l["strike"], "expiry": l["expiry"], "price": l["price"], "iv": l["iv"]})).collect();
    if legs.is_empty() {
        return None;
    }
    Some((s["symbol"].as_str().unwrap_or("").to_string(), json!({"name": s["name"], "legs": legs, "view": s["view"]})))
}

/// AI control built or loaded a strategy: shown in the open Options window, else the window opens with it.
pub fn show_builder(ui: &Rc<Ui>) {
    let open = OPEN.with(|o| o.borrow().as_ref().and_then(|(a, b)| Some((a.upgrade()?, b.upgrade()?))));
    match open {
        Some(sh) => {
            if let Some((sym, strategy)) = builder_strategy() {
                let mut st = sh.0.borrow_mut();
                if !sym.is_empty() && sym != st.symbol {
                    st.symbol = sym;
                    st.expiry = None;
                }
                st.strategy = strategy;
            }
            refresh(&sh);
        }
        None => {
            let _ = WidgetExt::activate_action(&ui.split, "win.options", None);
        }
    }
}

/// Saves the window's strategy under a name (strategies.json, through AI control's save_strategy so the file is the
/// Mac's), or loads / deletes a saved one.
fn strategies(command: &str, name: &str) -> Value {
    let path = crate::config_dir().join("strategies.json");
    let r = chartizer_ffi::control::run(None, &json!({"command": command, "args": {"name": name}, "state": {"localDir": crate::config_dir(), "strategies": crate::user_read(&path).unwrap_or_default(), "shellUndo": true}}));
    if let Some(text) = r["changes"]["strategies"].as_str() {
        let _ = std::fs::create_dir_all(crate::config_dir());
        crate::user_write(&path, text);
        crate::undo::changed();
    }
    r
}

/// The "Saved" button: each saved strategy (name · symbol · first expiry) with Load and Delete.
fn saved_button(sh: &Shared2) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let fill: Rc<dyn Fn()> = {
        let (body, sh, pop) = (body.clone(), sh.clone(), pop.downgrade());
        Rc::new(move || {
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            let text = crate::user_read(crate::config_dir().join("strategies.json")).unwrap_or_default();
            let list = chartizer_core::strategies::parse(&text).unwrap_or_default();
            if list.is_empty() {
                body.append(&gtk::Label::builder().label("No saved strategies").css_classes(["dim-label"]).build());
            }
            for s in list {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let first = s.legs.iter().filter(|l| l.kind != "U").map(|l| l.expiry).min();
                let label = format!(
                    "{} · {}{}",
                    s.name,
                    chartizer_core::symbols::display(&s.symbol),
                    first.map(|t| format!(" · {}", chartizer_core::option_chain::label(t as f64))).unwrap_or_default()
                );
                row.append(&gtk::Label::builder().label(&label).hexpand(true).xalign(0.0).build());
                let load = gtk::Button::builder().label("Load").css_classes(["flat"]).build();
                let delete = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Delete").css_classes(["flat"]).build();
                {
                    let (sh, name, pop) = (sh.clone(), s.name.clone(), pop.clone());
                    load.connect_clicked(move |_| {
                        let r = strategies("load_strategy", &name);
                        if r["ok"] == true {
                            if let Some((sym, strategy)) = builder_strategy() {
                                let mut st = sh.0.borrow_mut();
                                if !sym.is_empty() && sym != st.symbol {
                                    st.symbol = sym;
                                    st.expiry = None;
                                }
                                st.strategy = strategy;
                                st.days = 0.0;
                            }
                            refresh(&sh);
                        }
                        if let Some(p) = pop.upgrade() {
                            p.popdown();
                        }
                    });
                }
                {
                    let (name, pop) = (s.name.clone(), pop.clone());
                    delete.connect_clicked(move |_| {
                        strategies("delete_strategy", &name);
                        if let Some(p) = pop.upgrade() {
                            p.popdown();
                        }
                    });
                }
                row.append(&load);
                row.append(&delete);
                body.append(&row);
            }
        })
    };
    pop.connect_show(move |_| fill());
    gtk::MenuButton::builder().label("Saved").tooltip_text("Strategies you saved: load or delete").popover(&pop).build()
}

/// "Save…": names the strategy (its own name to start with) and saves it.
fn save_dialog(sh: &Shared2, parent: &impl IsA<gtk::Widget>) {
    let entry = gtk::Entry::builder().text(sh.0.borrow().last["strategy"]["name"].as_str().unwrap_or("")).activates_default(true).build();
    let d = adw::AlertDialog::builder().heading("Save Strategy").body("Saved on this computer, in strategies.json.").extra_child(&entry).build();
    d.add_responses(&[("cancel", "Cancel"), ("save", "Save")]);
    d.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("save"));
    d.connect_response(None, move |_, r| {
        let name = entry.text().trim().to_string();
        if r == "save" && !name.is_empty() {
            strategies("save_strategy", &name);
        }
    });
    let _ = sh;
    d.present(Some(parent));
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    let symbol = state.borrow().s.symbol.clone();
    let st = Rc::new(RefCell::new(St {
        symbol,
        demo: env("CHARTIZER_DEMO").is_some(),
        dark: adw::StyleManager::default().is_dark(),
        strategy: env("CHARTIZER_OPTIONS_PRESET").map(|p| json!({"preset": p})).unwrap_or(Value::Null),
        width: 440.0,
        ..Default::default()
    }));
    let win = crate::panel_dialog(ui, "Options", 1400, 820);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new("Options", "");
    // The underlying's logo beside its title.
    let titled = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).build();
    titled.append(&crate::logos::widget(&st.borrow().symbol, 20));
    titled.append(&title);
    let title_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.set_title_widget(Some(&title_slot));
    let expiry = gtk::DropDown::from_strings(&[]);
    expiry.set_tooltip_text(Some("Expiry"));
    header.pack_start(&expiry);
    let presets = gtk::MenuButton::builder().label("Strategies").tooltip_text("Build a strategy around the money").build();
    header.pack_end(&presets);
    tb.add_top_bar(&header);

    let chain = gtk::ScrolledWindow::builder().hexpand(true).vexpand(true).build();
    let side = gtk::Box::new(gtk::Orientation::Vertical, 10);
    side.set_margin_top(12);
    side.set_margin_bottom(12);
    side.set_margin_start(12);
    side.set_margin_end(12);
    side.set_width_request(460);
    let empty = adw::StatusPage::builder().icon_name("view-list-bullet-symbolic").title("No strategy yet").description("Pick one from Strategies, or click a call or put to buy it (right-click to sell).").build();
    empty.add_css_class("compact");
    let strategy_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let legs = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let payoff = gtk::DrawingArea::builder().content_height(260).hexpand(true).build();
    let days = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 30.0, 1.0);
    let days_label = gtk::Label::builder().xalign(0.0).css_classes(["caption"]).build();
    let iv = gtk::Scale::with_range(gtk::Orientation::Horizontal, -50.0, 50.0, 1.0);
    iv.set_value(0.0);
    let iv_label = gtk::Label::builder().xalign(0.0).css_classes(["caption"]).build();
    let stats = gtk::Grid::builder().column_spacing(16).row_spacing(4).column_homogeneous(true).build();
    let note = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build();
    let clear = gtk::Button::builder().label("Clear").css_classes(["flat"]).halign(gtk::Align::End).build();
    let legs_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    legs_head.append(&gtk::Label::builder().label("Legs").css_classes(["heading"]).hexpand(true).xalign(0.0).build());
    legs_head.append(&clear);
    strategy_box.append(&legs_head);
    strategy_box.append(&legs);
    strategy_box.append(&payoff);
    strategy_box.append(&days_label);
    strategy_box.append(&days);
    strategy_box.append(&iv_label);
    strategy_box.append(&iv);
    strategy_box.append(&stats);
    strategy_box.append(&note);
    let stack = gtk::Stack::new();
    stack.add_named(&empty, Some("empty"));
    stack.add_named(&strategy_box, Some("strategy"));
    side.append(&stack);
    let side_scroll = gtk::ScrolledWindow::builder().child(&side).hscrollbar_policy(gtk::PolicyType::Never).build();
    // The chain on the left and the strategy on the right; in a dialog too narrow for both side by side (a small
    // window), the strategy goes under the chain.
    let wide = win.content_width() >= 1100;
    let paned = if wide {
        gtk::Paned::builder().orientation(gtk::Orientation::Horizontal).position(win.content_width() - 470)
    } else {
        gtk::Paned::builder().orientation(gtk::Orientation::Vertical).position(win.content_height() * 11 / 20)
    }
    .start_child(&chain)
    .end_child(&side_scroll)
    .resize_end_child(!wide)
    .shrink_end_child(!wide)
    .build();
    tb.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
    win.set_child(Some(&tb));
    win.present(Some(&ui.window));

    let parts = Rc::new(Parts { title, expiry: expiry.clone(), chain, legs, payoff: payoff.clone(), stats, days: days.clone(), days_label, iv: iv.clone(), iv_label, note, strategy_box, empty, stack, syncing: Default::default() });
    let sh: Shared2 = (st.clone(), parts.clone());
    OPEN.with(|o| *o.borrow_mut() = Some((Rc::downgrade(&st), Rc::downgrade(&parts))));
    // The strategy AI control built (or the last one here), unless a preset was asked for.
    if st.borrow().strategy.is_null() {
        if let Some((sym, strategy)) = builder_strategy() {
            let mut s = st.borrow_mut();
            if !sym.is_empty() {
                s.symbol = sym;
            }
            s.strategy = strategy;
        }
    }
    // Click the title to switch the window to another symbol in place (its chain; the strategy starts over).
    {
        let (sh2, titled2) = (sh.clone(), titled.clone());
        let switch = crate::panel_symbol::switcher(state, ui, &st.borrow().symbol.clone(), &titled, move |s| {
            {
                let mut st = sh2.0.borrow_mut();
                if st.symbol == s {
                    return;
                }
                st.symbol = s.clone();
                st.expiry = None;
                st.strategy = Value::Null;
                st.days = 0.0;
                st.last = Value::Null;
            }
            if let Some(logo) = titled2.first_child() {
                titled2.remove(&logo);
            }
            titled2.prepend(&crate::logos::widget(&s, 20));
            refresh(&sh2);
        });
        title_slot.append(&switch);
    }
    let saved = saved_button(&sh);
    header.pack_end(&saved);
    // Debug hook CHARTIZER_OPTIONS_SAVE=<name>: once loaded, the strategy saved under that name and the Saved menu
    // opened (CI screenshots).
    if let Some(name) = env("CHARTIZER_OPTIONS_SAVE") {
        let saved = saved.clone();
        crate::ci::after(std::time::Duration::from_millis(4000), move || {
            strategies("save_strategy", &name);
            saved.popup();
        });
    }
    {
        let save = gtk::Button::builder().label("Save…").css_classes(["flat"]).halign(gtk::Align::End).build();
        let (sh2, w) = (sh.clone(), win.clone());
        save.connect_clicked(move |_| save_dialog(&sh2, &w));
        legs_head.insert_child_after(&save, legs_head.first_child().as_ref());
    }
    let cols = columns_button(&sh);
    header.pack_end(&cols);
    if env("CHARTIZER_OPTIONS_COLUMNS").is_some() {
        let cols = cols.clone();
        crate::ci::after(std::time::Duration::from_millis(2500), move || cols.popup());
    }

    // The presets menu, grouped.
    let menu = gio::Menu::new();
    for g in chartizer_core::options_view::presets_json().as_array().into_iter().flatten() {
        let section = gio::Menu::new();
        for p in g["presets"].as_array().into_iter().flatten() {
            let name = p["name"].as_str().unwrap_or("");
            section.append(Some(name), Some(&format!("opt.preset::{name}")));
        }
        menu.append_section(g["group"].as_str(), &section);
    }
    presets.set_menu_model(Some(&menu));
    let actions = gio::SimpleActionGroup::new();
    // Stateful: the menu marks the strategy shown (apply keeps the state).
    let act = gio::SimpleAction::new_stateful("preset", Some(glib::VariantTy::STRING), &"".to_variant());
    {
        let sh = sh.clone();
        act.connect_activate(move |a, p| {
            if let Some(name) = p.and_then(|p| p.get::<String>()) {
                a.set_state(&name.to_variant());
                sh.0.borrow_mut().strategy = json!({"preset": name});
                sh.0.borrow_mut().days = 0.0;
                refresh(&sh);
            }
        });
    }
    actions.add_action(&act);
    win.insert_action_group("opt", Some(&actions));

    {
        let sh = sh.clone();
        clear.connect_clicked(move |_| {
            sh.0.borrow_mut().strategy = Value::Null;
            refresh(&sh);
        });
    }
    {
        let sh = sh.clone();
        expiry.connect_selected_notify(move |d| {
            if sh.1.syncing.get() {
                return;
            }
            let t = sh.0.borrow().last["chain"]["expiries"].get(d.selected() as usize).and_then(|e| e["t"].as_f64());
            if let Some(t) = t {
                sh.0.borrow_mut().expiry = Some(t);
                refresh(&sh);
            }
        });
    }
    {
        let sh = sh.clone();
        days.connect_value_changed(move |s| {
            if sh.1.syncing.get() {
                return;
            }
            sh.0.borrow_mut().days = s.value().round();
            refresh(&sh);
        });
    }
    {
        let sh = sh.clone();
        iv.connect_value_changed(move |s| {
            if sh.1.syncing.get() {
                return;
            }
            sh.0.borrow_mut().iv_shift = s.value().round() / 100.0;
            refresh(&sh);
        });
    }
    {
        let st = st.clone();
        payoff.set_draw_func(move |_, cr, _, _| {
            let ops = ops_from_str(st.borrow().last["payoff"]["ops"].as_str().unwrap_or("[]"));
            paint::paint(cr, &ops);
        });
    }
    {
        let sh = sh.clone();
        payoff.connect_resize(move |_, w, _| {
            if (sh.0.borrow().width - w as f64).abs() > 1.0 {
                sh.0.borrow_mut().width = w as f64;
                refresh(&sh);
            }
        });
    }
    let motion = gtk::EventControllerMotion::new();
    {
        let sh = sh.clone();
        motion.connect_motion(move |_, x, _| {
            sh.0.borrow_mut().hover = Some(x);
            refresh(&sh);
        });
    }
    {
        let sh = sh.clone();
        motion.connect_leave(move |_| {
            sh.0.borrow_mut().hover = None;
            refresh(&sh);
        });
    }
    payoff.add_controller(motion);
    install_payoff_gestures(&sh, &payoff);
    let first = Rc::new(std::cell::Cell::new(true));
    let tb2 = tb.clone();
    let paned2 = paned.clone();
    load(&sh, move |sh, ok| {
        if first.replace(false) {
            if ok {
                tb2.set_content(Some(&paned2));
            } else {
                let err = sh.0.borrow().last["error"].as_str().unwrap_or("").to_string();
                tb2.set_content(Some(&adw::StatusPage::builder().icon_name("dialog-information-symbolic").title("No options for this symbol").description(glib::markup_escape_text(&err).to_string()).build()));
            }
        }
    });
}

thread_local! {
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn refresh(sh: &Shared2) {
    load(sh, |_, _| {});
}

/// Fetches in the background (the chain is cached for a minute), one request at a time; the latest state wins.
fn load(sh: &Shared2, done: impl Fn(&Shared2, bool) + 'static) {
    if BUSY.with(|b| b.replace(true)) {
        AGAIN.with(|a| a.set(true));
        return;
    }
    let req = sh.0.borrow().request();
    let sh = sh.clone();
    glib::spawn_future_local(async move {
        let r = crate::ci::blocking(move || chartizer_ffi::call(&req)).await.unwrap_or(Value::Null);
        BUSY.with(|b| b.set(false));
        let ok = r["error"].is_null() && !r.is_null();
        if ok {
            sh.0.borrow_mut().last = r;
            apply(&sh);
        } else if sh.0.borrow().last.is_null() {
            sh.0.borrow_mut().last = r;
        }
        done(&sh, ok);
        if AGAIN.with(|a| a.replace(false)) {
            refresh(&sh);
        }
    });
}

/// The payoff chart's zoom (PayoffChart): the strategy's view, else the range the chart shows now.
fn payoff_view(st: &St) -> Option<PayoffView> {
    let v = &st.strategy["view"];
    if let (Some(lo), Some(hi)) = (v["lo"].as_f64(), v["hi"].as_f64()) {
        return Some(PayoffView { lo, hi, pnl_lo: v["pnlLo"].as_f64(), pnl_hi: v["pnlHi"].as_f64() });
    }
    let r = &st.last["payoff"]["priceRange"];
    Some(PayoffView { lo: r[0].as_f64()?, hi: r[1].as_f64()?, pnl_lo: None, pnl_hi: None })
}

fn set_payoff_view(sh: &Shared2, v: Option<PayoffView>) {
    sh.0.borrow_mut().strategy["view"] = v.map(|v| json!({"lo": v.lo, "hi": v.hi, "pnlLo": v.pnl_lo, "pnlHi": v.pnl_hi})).unwrap_or(Value::Null);
    refresh(sh);
}

/// Zoom and pan like the main chart (the core's payoff_* math): the wheel zooms around the pointer, sideways scroll
/// or a drag pans, a drag on the price axis zooms it, one on the P&L axis scales P&L, a double-click resets.
fn install_payoff_gestures(sh: &Shared2, payoff: &gtk::DrawingArea) {
    use chartizer_core::options_view as ov;
    let pointer = Rc::new(std::cell::Cell::new(0.0f64));
    let rect = |st: &St| {
        let r = &st.last["payoff"]["rect"];
        (r[0].as_f64().unwrap_or(0.0), r[1].as_f64().unwrap_or(0.0), r[2].as_f64().unwrap_or(1.0).max(1.0), r[3].as_f64().unwrap_or(1.0).max(1.0))
    };
    let spot = |st: &St| st.last["payoff"]["spot"].as_f64().unwrap_or(0.0);
    let motion = gtk::EventControllerMotion::new();
    {
        let pointer = pointer.clone();
        motion.connect_motion(move |_, x, _| pointer.set(x));
    }
    payoff.add_controller(motion);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    {
        let (sh, pointer) = (sh.clone(), pointer.clone());
        scroll.connect_scroll(move |c, dx, dy| {
            let next = {
                let st = sh.0.borrow();
                let Some(v) = payoff_view(&st) else { return glib::Propagation::Proceed };
                let (x, _, w, _) = rect(&st);
                let precise = c.unit() == gtk::gdk::ScrollUnit::Surface;
                let frac = ((pointer.get() - x) / w).clamp(0.0, 1.0);
                match ov::payoff_scrolled(dx, dy, precise, frac, w, v.lo, v.hi) {
                    (Some(dp), _) => ov::payoff_panned(&v, dp, spot(&st)),
                    (None, Some((f, px))) => ov::payoff_zoomed(&v, f, px, spot(&st)),
                    _ => return glib::Propagation::Proceed,
                }
            };
            set_payoff_view(&sh, Some(next));
            glib::Propagation::Stop
        });
    }
    payoff.add_controller(scroll);
    // 0: pan, 1: price axis, 2: P&L axis; with the view and the P&L range the drag began with.
    let drag_start: Rc<RefCell<Option<(u8, PayoffView, f64, f64)>>> = Rc::new(RefCell::new(None));
    let drag = gtk::GestureDrag::new();
    {
        let (sh, ds) = (sh.clone(), drag_start.clone());
        drag.connect_drag_begin(move |_, x, y| {
            let st = sh.0.borrow();
            let Some(v) = payoff_view(&st) else { return };
            let (rx, ry, _, rh) = rect(&st);
            let mode = if x < rx { 2 } else if y > ry + rh { 1 } else { 0 };
            let pr = &st.last["payoff"]["pnlRange"];
            *ds.borrow_mut() = Some((mode, v, pr[0].as_f64().unwrap_or(0.0), pr[1].as_f64().unwrap_or(1.0)));
        });
    }
    {
        let (sh, ds) = (sh.clone(), drag_start.clone());
        drag.connect_drag_update(move |_, dx, dy| {
            let Some((mode, v, lo, hi)) = ds.borrow().clone() else { return };
            if dx.abs() + dy.abs() < 2.0 {
                return;
            }
            let next = {
                let st = sh.0.borrow();
                let (_, _, w, h) = rect(&st);
                let sp = spot(&st);
                match mode {
                    0 => ov::payoff_dragged(&v, dx / w, dy / h, sp),
                    1 => ov::payoff_price_axis_dragged(&v, dx, sp),
                    _ => ov::payoff_pnl_axis_dragged(&v, dy, lo, hi, sp),
                }
            };
            set_payoff_view(&sh, Some(next));
        });
    }
    {
        let ds = drag_start.clone();
        drag.connect_drag_end(move |_, _, _| *ds.borrow_mut() = None);
    }
    payoff.add_controller(drag);
    let click = gtk::GestureClick::new();
    {
        let sh = sh.clone();
        click.connect_pressed(move |_, n, _, _| {
            if n == 2 {
                set_payoff_view(&sh, None);
            }
        });
    }
    payoff.add_controller(click);
    // Debug hook CHARTIZER_PAYOFF_ZOOM=<factor>: once loaded, the payoff zoomed by it around the middle (CI).
    if let Some(f) = env("CHARTIZER_PAYOFF_ZOOM").and_then(|f| f.parse::<f64>().ok()) {
        let sh = sh.clone();
        crate::ci::after(std::time::Duration::from_millis(4000), move || {
            let next = {
                let st = sh.0.borrow();
                payoff_view(&st).map(|v| ov::payoff_zoomed(&v, f, (v.lo + v.hi) / 2.0, spot(&st)))
            };
            if next.is_some() {
                set_payoff_view(&sh, next);
            }
        });
    }
}

fn apply(sh: &Shared2) {
    let (st, p) = (&sh.0, &sh.1);
    let v = st.borrow().last.clone();
    let c = &v["chain"];
    p.syncing.set(true);
    p.title.set_title(c["title"].as_str().unwrap_or("Options"));
    p.title.set_subtitle(&format!("{}  ·  {}  ·  {}", c["underlyingText"].as_str().unwrap_or(""), c["atmIvText"].as_str().unwrap_or(""), c["sourceLine"].as_str().unwrap_or("")));
    let exps: Vec<String> = c["expiries"].as_array().into_iter().flatten().map(|e| format!("{}  ({})", e["label"].as_str().unwrap_or(""), e["dteText"].as_str().unwrap_or(""))).collect();
    let refs: Vec<&str> = exps.iter().map(String::as_str).collect();
    p.expiry.set_model(Some(&gtk::StringList::new(&refs)));
    if let Some(i) = c["expiries"].as_array().and_then(|a| a.iter().position(|e| e["selected"].as_bool() == Some(true))) {
        p.expiry.set_selected(i as u32);
    }
    // A preset becomes its legs, so later edits keep them.
    if v["strategy"]["legs"].is_array() {
        let legs: Vec<Value> = v["strategy"]["legs"].as_array().unwrap().iter().map(|l| json!({"kind": l["kind"], "quantity": l["quantity"], "strike": l["strike"], "expiry": l["expiry"], "price": l["price"], "iv": l["iv"]})).collect();
        let view = st.borrow().strategy["view"].clone();
        st.borrow_mut().strategy = json!({"name": v["strategy"]["name"], "legs": legs, "view": view});
    }
    // The window's strategy is the one AI control's builder commands see (the Mac's Options window shares it).
    {
        let s = st.borrow();
        let set = if v["strategy"]["legs"].as_array().is_some_and(|a| !a.is_empty()) {
            let mut strategy = v["strategy"].clone();
            strategy["view"] = s.strategy["view"].clone();
            json!({"strategy": strategy, "spot": c["underlying"], "daysForward": s.days, "ivShift": s.iv_shift})
        } else {
            Value::Null
        };
        chartizer_ffi::call(&json!({"fn": "optionsBuilder", "set": set}));
    }
    p.chain.set_child(Some(&chain_grid(sh, c)));
    // Strategy side.
    let pay = &v["payoff"];
    p.stack.set_visible_child_name(if pay.is_null() { "empty" } else { "strategy" });
    while let Some(r) = p.legs.first_child() {
        p.legs.remove(&r);
    }
    for (i, l) in v["strategy"]["legs"].as_array().into_iter().flatten().enumerate() {
        let row = adw::ActionRow::builder()
            .title(format!("<span foreground='{}'><b>{}</b></span>  {} {}", l["quantityColor"].as_str().unwrap_or("#787B86"), crate::esc(l["quantityText"].as_str().unwrap_or("")), crate::esc(l["kindName"].as_str().unwrap_or("")), crate::esc(l["strikeText"].as_str().unwrap_or(""))))
            .subtitle(crate::esc(&format!("{}  ·  {}{}", l["expiryLabel"].as_str().unwrap_or(""), l["priceText"].as_str().unwrap_or(""), l["ivText"].as_str().filter(|s| !s.is_empty()).map(|s| format!("  ·  IV {s}%")).unwrap_or_default())))
            .use_markup(true)
            .build();
        // The leg's strike and expiry, picked from what the chain lists (the strikes its table shows; a leg may sit on
        // another expiry than the chain's: calendars). The core prices the leg again (no price or IV sent).
        if l["kind"].as_str() != Some("U") {
            let strike = l["strike"].as_f64().unwrap_or(0.0);
            let mut ks: Vec<(f64, String)> = c["rows"].as_array().into_iter().flatten().filter_map(|r| Some((r["strike"].as_f64()?, r["strikeText"].as_str()?.to_string()))).collect();
            if !ks.iter().any(|k| k.0 == strike) {
                ks.push((strike, l["strikeText"].as_str().unwrap_or("").to_string()));
                ks.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
            let es: Vec<(f64, String)> = c["expiries"].as_array().into_iter().flatten().filter_map(|e| Some((e["t"].as_f64()?, e["label"].as_str()?.to_string()))).collect();
            let day = l["expiryDay"].as_str().unwrap_or("").to_string();
            let es_sel = c["expiries"].as_array().and_then(|a| a.iter().position(|e| e["day"].as_str() == Some(day.as_str())));
            for (which, items, sel, tip) in [("strike", ks.clone(), ks.iter().position(|k| k.0 == strike), "Strike"), ("expiry", es, es_sel, "Expiry of this leg")] {
                if items.is_empty() {
                    continue;
                }
                let names: Vec<&str> = items.iter().map(|k| k.1.as_str()).collect();
                let dd = gtk::DropDown::builder().model(&gtk::StringList::new(&names)).valign(gtk::Align::Center).tooltip_text(tip).build();
                if let Some(k) = sel {
                    dd.set_selected(k as u32);
                }
                let sh2 = sh.clone();
                dd.connect_selected_notify(move |d| {
                    let Some(v) = items.get(d.selected() as usize).map(|k| k.0) else { return };
                    {
                        let mut st = sh2.0.borrow_mut();
                        let Some(leg) = st.strategy["legs"].as_array_mut().and_then(|a| a.get_mut(i)) else { return };
                        if leg[which].as_f64() == Some(v) {
                            return;
                        }
                        leg[which] = json!(v);
                        if let Some(o) = leg.as_object_mut() {
                            o.remove("price");
                            o.remove("iv");
                        }
                    }
                    refresh(&sh2);
                });
                row.add_suffix(&dd);
            }
        }
        let rm = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Remove this leg").valign(gtk::Align::Center).css_classes(["flat"]).build();
        let sh2 = sh.clone();
        rm.connect_clicked(move |_| {
            if let Some(a) = sh2.0.borrow_mut().strategy["legs"].as_array_mut() {
                if i < a.len() {
                    a.remove(i);
                }
            }
            refresh(&sh2);
        });
        row.add_suffix(&rm);
        p.legs.append(&row);
    }
    if !pay.is_null() {
        p.days.set_range(0.0, pay["maxDays"].as_f64().unwrap_or(30.0).max(1.0));
        p.days.set_value(pay["daysForward"].as_f64().unwrap_or(0.0));
        p.days_label.set_text(&format!("P&L on {} (orange)", pay["dateLabel"].as_str().unwrap_or("")));
        p.iv.set_value(pay["ivShift"].as_f64().unwrap_or(0.0) * 100.0);
        p.iv_label.set_text(&format!("IV shift {}", pay["ivShiftText"].as_str().unwrap_or("")));
        while let Some(ch) = p.stats.first_child() {
            p.stats.remove(&ch);
        }
        for (i, r) in pay["rows"].as_array().into_iter().flatten().enumerate() {
            let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
            b.append(&gtk::Label::builder().label(r[0].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption", "dim-label"]).build());
            b.append(&gtk::Label::builder().label(r[1].as_str().unwrap_or("")).xalign(0.0).css_classes(["numeric", "heading"]).build());
            p.stats.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
        }
        p.note.set_text(pay["note"].as_str().unwrap_or(""));
        p.payoff.queue_draw();
    }
    let _ = &p.strategy_box;
    let _ = &p.empty;
    p.syncing.set(false);
}

/// Calls | strike | puts. Each side's cells are one click target: click buys, right-click sells.
fn chain_grid(sh: &Shared2, c: &Value) -> gtk::Widget {
    let dark = sh.0.borrow().dark;
    let cols: Vec<(String, String)> = c["columns"].as_array().into_iter().flatten().map(|x| (x["key"].as_str().unwrap_or("").to_string(), x["title"].as_str().unwrap_or("").to_string())).collect();
    let n = cols.len() as i32;
    let grid = gtk::Grid::builder().column_spacing(0).row_spacing(0).margin_start(8).margin_end(8).margin_top(4).margin_bottom(8).build();
    let tint = c[if dark { "itmTintDark" } else { "itmTint" }].as_str().unwrap_or("#FFF5D1").to_string();
    let head = |t: &str| gtk::Label::builder().label(t).css_classes(["caption-heading", "dim-label"]).xalign(1.0).margin_start(10).margin_end(4).build();
    grid.attach(&gtk::Label::builder().label("Calls").css_classes(["heading"]).build(), 0, 0, n, 1);
    grid.attach(&gtk::Label::builder().label("Puts").css_classes(["heading"]).build(), n + 1, 0, n, 1);
    for (i, (_, t)) in cols.iter().enumerate() {
        grid.attach(&head(t), i as i32, 1, 1, 1);
        grid.attach(&head(t), n + 1 + (n - 1 - i as i32), 1, 1, 1);
    }
    grid.attach(&gtk::Label::builder().label("Strike").css_classes(["caption-heading"]).margin_start(14).margin_end(14).build(), n, 1, 1, 1);
    let spot = c["spotIndex"].as_u64().unwrap_or(0) as usize;
    let mut r = 2;
    for (k, row) in c["rows"].as_array().into_iter().flatten().enumerate() {
        if k == spot {
            let line = gtk::Label::builder().label(c["spotText"].as_str().unwrap_or("")).css_classes(["caption-heading", "accent"]).build();
            let sep = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            sep.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).css_classes(["accent-line"]).build());
            sep.append(&line);
            sep.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
            grid.attach(&sep, 0, r, 2 * n + 1, 1);
            r += 1;
        }
        for (side, key, itm) in [("call", "C", row["callItm"].as_bool() == Some(true)), ("put", "P", row["putItm"].as_bool() == Some(true))] {
            let cell = &row[side];
            let bx = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            bx.set_homogeneous(false);
            let mut css = format!("box {{ padding: 3px 0; }}");
            if itm {
                css = format!("box {{ background: {tint}; padding: 3px 0; }}");
            }
            if cell["inStrategy"].as_bool() == Some(true) {
                css = format!("box {{ background: alpha(#2962FF, 0.22); padding: 3px 0; }}");
            }
            let prov = gtk::CssProvider::new();
            prov.load_from_string(&css);
            #[allow(deprecated)]
            bx.style_context().add_provider(&prov, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            let order: Vec<usize> = if side == "call" { (0..cols.len()).collect() } else { (0..cols.len()).rev().collect() };
            for ci in order {
                let key2 = &cols[ci].0;
                let t = cell["text"][key2.as_str()].as_str().unwrap_or("");
                let l = gtk::Label::builder().label(if cell.is_null() { "" } else { t }).xalign(1.0).css_classes(["caption", "numeric"]).width_chars(7).margin_start(10).margin_end(4).build();
                if key2 == "change" && !cell.is_null() {
                    l.set_markup(&format!("<span foreground='{}'>{}</span>", cell["changeColor"].as_str().unwrap_or("#787B86"), glib::markup_escape_text(t)));
                }
                if key2 == "iv" || key2 == "volume" || key2 == "oi" {
                    l.add_css_class("dim-label");
                }
                bx.append(&l);
            }
            if !cell.is_null() {
                bx.set_tooltip_text(Some(&format!("{} · right-click: {}", cell["buyHint"].as_str().unwrap_or(""), cell["sellHint"].as_str().unwrap_or(""))));
                let click = gtk::GestureClick::builder().button(0).build();
                let (sh2, strike, key) = (sh.clone(), row["strike"].as_f64().unwrap_or(0.0), key.to_string());
                let expiry = c["expiry"]["t"].as_f64();
                click.connect_pressed(move |g, _, _, _| {
                    let q = if g.current_button() == 3 { -1 } else { 1 };
                    add_leg(&sh2, &key, q, strike, expiry);
                });
                bx.add_controller(click);
            }
            let col = if side == "call" { 0 } else { n + 1 };
            grid.attach(&bx, col, r, n, 1);
        }
        let strike = gtk::Label::builder().label(row["strikeText"].as_str().unwrap_or("")).css_classes(if row["atm"].as_bool() == Some(true) { vec!["heading", "numeric", "accent"] } else { vec!["heading", "numeric"] }).margin_start(14).margin_end(14).build();
        grid.attach(&strike, n, r, 1, 1);
        r += 1;
    }
    grid.upcast()
}

fn add_leg(sh: &Shared2, kind: &str, q: i64, strike: f64, expiry: Option<f64>) {
    {
        let mut st = sh.0.borrow_mut();
        if !st.strategy["legs"].is_array() {
            st.strategy = json!({"name": "Custom", "legs": []});
        }
        let legs = st.strategy["legs"].as_array_mut().unwrap();
        // The same contract again: change its quantity (removing it at zero).
        if let Some(i) = legs.iter().position(|l| l["kind"] == kind && l["strike"].as_f64() == Some(strike) && l["expiry"].as_f64() == expiry) {
            let nq = legs[i]["quantity"].as_i64().unwrap_or(0) + q;
            if nq == 0 {
                legs.remove(i);
            } else {
                legs[i]["quantity"] = json!(nq);
            }
        } else {
            legs.push(json!({"kind": kind, "quantity": q, "strike": strike, "expiry": expiry}));
        }
    }
    refresh(sh);
}
