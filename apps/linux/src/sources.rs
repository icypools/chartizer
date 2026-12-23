//! Settings > Data Sources: brokerage accounts as read-only market-data sources. The page, its rows and texts, what each
//! step of a sign-in does next and the keep-alive are the core's (chartizer-ffi/src/broker_call.rs).
//!
//! Secrets: the core names them (`brokerStores`); each is one item in the Secret Service (GNOME Keyring / KWallet, through
//! libsecret's D-Bus API). They are read at start and handed to the core in memory, and what it tells of them later is
//! written back (`keep_secrets`). Never in settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in
//! the system browser; nothing here shows a web view.
//! Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the keyring is neither read nor written;
//! CHARTIZER_FAKE_ENDED=<broker id> with CHARTIZER_DEMO shows a sign-in the broker ended, for a capture of the bar.

use crate::widgets::{list, text};
use crate::{app, env, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::rc::Rc;

fn stores() -> Value {
    chartizer_ffi::call(&json!({"fn": "brokerStores"}))
}

/// Writes the core's `saves` to the keyring (null deletes the item), off the UI thread: the Secret Service may ask to
/// unlock it. The core is told of one it didn't take.
pub fn keep_secrets(saves: &Value) {
    let Some(saves) = saves.as_array().filter(|s| !s.is_empty()).cloned() else { return };
    std::thread::spawn(move || {
        let st = stores();
        for s in &saves {
            let account = text(s, "account");
            let saved = keyring::Entry::new(text(&st, "service"), account).and_then(|e| s["secret"].as_str().map_or_else(|| e.delete_credential(), |v| e.set_password(v)));
            if let Err(e) = saved.or_else(|e| if matches!(e, keyring::Error::NoEntry) { Ok(()) } else { Err(e) }) {
                chartizer_ffi::call(&json!({"fn": "secretFailed", "account": account, "reason": e.to_string()}));
            }
        }
    });
}

/// At start: the stored sign-ins from the keyring; the core keeps them alive from then on.
pub fn init() {
    if app::demo() {
        chartizer_ffi::call(&json!({"fn": "brokerLoad", "fakeEnded": env("CHARTIZER_FAKE_ENDED")}));
        return;
    }
    std::thread::spawn(|| {
        let st = stores();
        let read = |a: &str| keyring::Entry::new(text(&st, "service"), a).ok()?.get_password().ok();
        let stored: Map<String, Value> = list(&st, "accounts").filter_map(Value::as_str).filter_map(|a| Some((a.to_string(), json!(read(a)?)))).collect();
        chartizer_ffi::call(&json!({"fn": "brokerLoad", "stored": stored}));
    });
}

/// What a step's answer changes on the page or the bar that asked for it.
#[derive(Clone)]
struct Steps {
    /// Anchors the browser's launch.
    at: gtk::Widget,
    say: Rc<dyn Fn(&str)>,
    /// Shows the field for what the broker's page gives back, with its label.
    paste: Rc<dyn Fn(&str)>,
    /// Opens Settings → Data Sources.
    form: Rc<dyn Fn()>,
}

impl Steps {
    /// Runs one `brokerDo` step off the UI thread and does what its answer says; `button` is off meanwhile.
    fn run(&self, act: &str, broker: &str, more: Value, button: &gtk::Button) {
        let mut req = json!({"fn": "brokerDo", "act": act, "broker": broker});
        for (k, v) in more.as_object().into_iter().flatten() {
            req[k] = v.clone();
        }
        (self.say)(&w(if act == "test" { "testing" } else { "working" }));
        button.set_sensitive(false);
        let (s, button) = (self.clone(), button.clone());
        run(req, move |v| {
            button.set_sensitive(true);
            (s.say)(text(&v, "message"));
            if let Some(u) = v["open"].as_str() {
                let say = s.say.clone();
                gtk::UriLauncher::new(u).launch(s.at.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |r| {
                    if r.is_err() {
                        say(&w("noPage"));
                    }
                });
            }
            if v["paste"] == true {
                (s.paste)(text(&v, "codeLabel"));
            }
            if v["form"] == true {
                (s.form)();
            }
        });
    }
}

thread_local! {
    /// What the core last told of the brokers ("prompt", "warning"), and each tab's bar that shows it.
    static BROKERS: RefCell<Value> = const { RefCell::new(Value::Null) };
    static BARS: RefCell<Vec<(glib::WeakRef<gtk::Revealer>, Rc<dyn Fn(&Value)>)>> = RefCell::default();
}

/// The core's news of the brokers, in every tab.
pub fn show_brokers(v: &Value) {
    BROKERS.replace(v.clone());
    BARS.with_borrow_mut(|b| b.retain(|b| b.0.upgrade().is_some()));
    BARS.with_borrow(Clone::clone).iter().for_each(|b| b.1(v));
}

/// The "Reconnect <broker>" bar for the top of a tab: shown while the core has a prompt (a broker ended a sign-in
/// and the person hasn't closed it for that end), with Reconnect (the broker's page in the browser, then one paste
/// field, a wait for the IBKR gateway, or Settings for a new key) and Close. `warning` is the red mark beside the chart's
/// source label once the bar was closed: "E*TRADE not connected", opening Settings → Data Sources.
pub fn reconnect_bar(ui: &Rc<Ui>, warning: &gtk::Button) -> gtk::Revealer {
    let open_settings: Rc<dyn Fn()> = {
        let ui = Rc::downgrade(ui);
        Rc::new(move || if let Some(ui) = ui.upgrade() { crate::prefs::open_dialog(&ui).set_visible_page_name("data") })
    };
    let open = open_settings.clone();
    warning.connect_clicked(move |_| open());
    let rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).build();
    let bar = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).margin_start(12).margin_end(12).margin_top(6).margin_bottom(6).css_classes(["toolbar"]).build();
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let words = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).build();
    let reconnect = gtk::Button::builder().css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    let code = gtk::Entry::builder().visible(false).width_chars(24).valign(gtk::Align::Center).build();
    let finish = gtk::Button::builder().label(w("finish")).visible(false).valign(gtk::Align::Center).build();
    let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text(crate::w("closeUntilSignIn")).build();
    for w in [icon.upcast_ref::<gtk::Widget>(), words.upcast_ref(), code.upcast_ref(), finish.upcast_ref(), reconnect.upcast_ref(), close.upcast_ref()] {
        bar.append(w);
    }
    rev.set_child(Some(&bar));
    let broker: Rc<RefCell<String>> = Rc::default();
    let draw: Rc<dyn Fn(&Value)> = {
        let (rev, words, reconnect, code, finish, broker, warning) = (rev.downgrade(), words.clone(), reconnect.clone(), code.clone(), finish.clone(), broker.clone(), warning.clone());
        Rc::new(move |v: &Value| {
            let Some(rev) = rev.upgrade() else { return };
            warning.set_label(text(v, "warning"));
            warning.set_visible(v["warning"].is_string());
            let p = &v["prompt"];
            rev.set_reveal_child(p.is_object());
            if *broker.borrow() != text(p, "broker") {
                broker.replace(text(p, "broker").into());
                words.set_label(text(p, "text"));
                reconnect.set_label(text(p, "button"));
                reconnect.set_visible(true);
                code.set_visible(false);
                finish.set_visible(false);
            }
        })
    };
    draw(&BROKERS.with_borrow(Clone::clone));
    BARS.with_borrow_mut(|b| b.push((rev.downgrade(), draw)));
    let of = broker.clone();
    close.connect_clicked(move |_| _ = chartizer_ffi::call(&json!({"fn": "brokerDismissPrompt", "broker": *of.borrow()})));
    let steps = Steps {
        at: rev.clone().upcast(),
        say: Rc::new(move |s| words.set_label(s)),
        paste: {
            let (reconnect, code, finish) = (reconnect.clone(), code.clone(), finish.clone());
            Rc::new(move |label| {
                reconnect.set_visible(false);
                code.set_placeholder_text(Some(label));
                code.set_visible(true);
                finish.set_visible(true);
                code.grab_focus();
            })
        },
        form: open_settings,
    };
    {
        let (broker, steps) = (broker.clone(), steps.clone());
        reconnect.connect_clicked(move |b| steps.run("reconnect", &broker.borrow(), Value::Null, b));
    }
    finish.connect_clicked(move |b| steps.run("finish", &broker.borrow(), json!({"code": code.text().to_string()}), b));
    rev
}

fn open_url(ui: &Ui, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), gio::Cancellable::NONE, |_| {});
}

/// A blocking core call on a worker thread, then `done` on the UI thread.
fn run(req: Value, done: impl FnOnce(Value) + 'static) {
    glib::spawn_future_local(async move {
        let r = crate::ci::blocking(move || chartizer_ffi::call(&req)).await.unwrap_or(Value::Null);
        done(r);
    });
}

/// The page's words, the core's (settings_ui.rs `data_words`).
fn w(k: &str) -> String {
    thread_local!(static WORDS: Value = chartizer_core::settings_ui::data_words("linux"));
    WORDS.with(|v| v[k].as_str().unwrap_or(k).to_string())
}

/// The Data sources page of the Settings window.
pub fn page(ui: &Rc<Ui>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title(w("title")).name("data").icon_name("network-server-symbolic").build();
    let group = adw::PreferencesGroup::builder().title(w("brokers")).description(crate::esc(&w("footer"))).build();
    let reset_btn = gtk::Button::builder().label(w("resetOrder")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    group.set_header_suffix(Some(&reset_btn));
    page.add(&group);
    let rows: Rc<RefCell<Vec<gtk::Widget>>> = Rc::default();
    let open: Rc<RefCell<Option<String>>> = Rc::default();
    let fill = {
        let (group, ui) = (group.clone(), ui.clone());
        move || {
            for w in rows.borrow_mut().drain(..) {
                group.remove(&w);
            }
            let l = chartizer_ffi::call(&json!({"fn": "brokerList"}));
            for r in list(&l, "sources") {
                // The section's heading above its first row: "Connected" (ranked), "Not connected".
                if let Some(h) = r["heading"].as_str() {
                    let head = adw::ActionRow::builder().use_markup(false).title(h).activatable(false).css_classes(["heading"]).build();
                    group.add(&head);
                    rows.borrow_mut().push(head.upcast());
                }
                let w = broker_row(r, &l, &ui, &open);
                group.add(&w);
                rows.borrow_mut().push(w.upcast());
            }
        }
    };
    fill();
    // (A row's own button may have asked: filled again once its click is over.)
    app::follow(&group, "sources", move || {
        let fill = fill.clone();
        glib::idle_add_local_once(fill);
    });
    reset_btn.connect_clicked(|_| _ = chartizer_ffi::call(&json!({"fn": "brokerResetOrder"})));
    page.add(&adw::PreferencesGroup::builder().title(w("freeTitle")).description(crate::esc(&w("free"))).build());
    page.add(&fred_group(ui));
    page.add(&cache_group());
    page
}

/// The cache folder (financials, events, SEC series, logos, market lists): its size and "Clear Cache". Settings,
/// layouts and watchlists aren't in it.
fn cache_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(w("cache")).description(crate::esc(&w("cacheFooter"))).build();
    let row = adw::ActionRow::builder().use_markup(false).title(w("cached")).build();
    let clear = gtk::Button::builder().label(w("clearCache")).tooltip_text(w("clearCacheTip")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    row.add_suffix(&clear);
    let show = {
        let row = row.clone();
        move || row.set_subtitle(chartizer_ffi::call(&json!({"fn": "cacheStatus"}))["text"].as_str().unwrap_or(""))
    };
    show();
    clear.connect_clicked(move |_| {
        chartizer_ffi::call(&json!({"fn": "cacheClear"}));
        show();
    });
    group.add(&row);
    group.add(&damaged_row());
    group
}

/// Damaged copies of the user's files kept aside in the settings folder (chartizer_core::userfile: only the newest per
/// file, gone after 30 days): a line while any is left, and Remove after a confirmation. "Clear Cache" doesn't touch
/// them; AI control can't remove them.
fn damaged_row() -> adw::ActionRow {
    let ask = |f: &str| chartizer_ffi::call(&json!({"fn": f}));
    let aside = ask("swift.userFilesAside");
    let title = text(&aside, "text");
    let row = adw::ActionRow::builder().use_markup(false).title(title).visible(!title.is_empty()).build();
    let remove = gtk::Button::builder().label(w("asideRemove")).tooltip_text(w("asideTip")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    row.add_suffix(&remove);
    let weak = row.downgrade();
    remove.connect_clicked(move |b| {
        let weak = weak.clone();
        crate::lists::ask_confirm(b, &aside["ask"], move || {
            let left = ask("swift.userFilesAsideRemove");
            let text = text(&left, "text");
            if let Some(row) = weak.upgrade() {
                row.set_title(text);
                row.set_visible(!text.is_empty());
            }
        });
    });
    row
}

/// FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key.
fn fred_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let st = chartizer_ffi::call(&json!({"fn": "fredStatus"}));
    let group = adw::PreferencesGroup::builder().title(w("fred")).description(crate::esc(text(&st, "blurb"))).build();
    let row = adw::PasswordEntryRow::builder().use_markup(false).title(text(&st, "title")).show_apply_button(true).build();
    let remove = gtk::Button::builder().label(w("remove")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    let get = gtk::Button::builder().label(w("fredGet")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    group.set_header_suffix(Some(&get));
    row.add_suffix(&remove);
    let note = gtk::Label::builder().xalign(0.0).css_classes(["caption", "dim-label"]).margin_top(6).build();
    let show = {
        let (note, remove) = (note.clone(), remove.clone());
        move |st: &Value| {
            note.set_label(text(st, "message"));
            remove.set_visible(st["hasKey"] == true);
        }
    };
    show(&st);
    let save = move |key: String| {
        let show = show.clone();
        run(json!({"fn": "fredSetKey", "key": key}), move |st| show(&st));
    };
    {
        let save = save.clone();
        row.connect_apply(move |r| {
            let k = r.text().to_string();
            r.set_text("");
            if !k.trim().is_empty() {
                save(k);
            }
        });
    }
    remove.connect_clicked(move |_| save(String::new()));
    let (ui, page_url) = (ui.clone(), text(&st, "keyPage").to_string());
    get.connect_clicked(move |_| open_url(&ui, &page_url));
    group.add(&row);
    group.add(&note);
    group
}

fn status_class(tone: &Value) -> &'static str {
    match tone.as_str() {
        Some("good") => "success",
        Some("bad") => "error",
        _ => "dim-label",
    }
}

/// One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.
fn broker_row(r: &Value, l: &Value, ui: &Rc<Ui>, open: &Rc<RefCell<Option<String>>>) -> adw::ExpanderRow {
    let id = text(r, "id").to_string();
    if r["refused"] == true {
        *open.borrow_mut() = Some(id.clone());
    }
    let st = &r["status"];
    let row = adw::ExpanderRow::builder().use_markup(false)
        .title(text(r, "name"))
        .subtitle(text(st, "label"))
        .expanded(open.borrow().as_deref() == Some(id.as_str()))
        .build();
    row.add_css_class(status_class(&st["tone"]));
    {
        let open = open.clone();
        let id = id.clone();
        row.connect_expanded_notify(move |r| {
            if r.is_expanded() {
                *open.borrow_mut() = Some(id.clone());
            } else if open.borrow().as_deref() == Some(id.as_str()) {
                *open.borrow_mut() = None;
            }
        });
    }

    // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
    let switchable = r["switchable"] == true;
    let words = |k: &str| text(&r["texts"], k).to_string();
    let tip = words(if switchable { "use" } else { "connectFirst" });
    let on = gtk::Switch::builder().active(r["enabled"] == true).sensitive(switchable).valign(gtk::Align::Center).tooltip_text(tip).build();
    let of = id.clone();
    on.connect_state_set(move |_, v| {
        chartizer_ffi::call(&json!({"fn": "brokerSetEnabled", "broker": of, "enabled": v}));
        glib::Propagation::Proceed
    });
    row.add_prefix(&on);

    let help = gtk::MenuButton::builder().icon_name("help-about-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(words("helpTip")).build();
    help.set_popover(Some(&help_popover(r, ui)));
    // One suffix, so they keep this order (the row puts each new suffix in front of the others).
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    // Only the "Connected" section is ranked: the others have no arrows.
    for (icon, delta, tip, enabled) in [("go-up-symbolic", -1, w("up"), r["canUp"] == true), ("go-down-symbolic", 1, w("down"), r["canDown"] == true)] {
        if r["position"].is_null() {
            break;
        }
        let b = gtk::Button::builder().icon_name(icon).valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(tip).sensitive(enabled).build();
        let id = id.clone();
        b.connect_clicked(move |_| _ = chartizer_ffi::call(&json!({"fn": "brokerMove", "broker": id, "delta": delta})));
        tools.append(&b);
    }
    tools.append(&help);
    row.add_suffix(&tools);

    // The setup, inside the expander.
    let blurb = gtk::Label::builder().label(text(r, "blurb")).wrap(true).xalign(0.0).css_classes(["dim-label"]).build();
    let caps = gtk::Label::builder().label(words("serves")).wrap(true).xalign(0.0).css_classes(["caption"]).build();
    let intro = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_start(12).margin_end(12).margin_top(8).margin_bottom(8).build();
    intro.append(&blurb);
    intro.append(&caps);
    if r["testedLive"] != true {
        let warn = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        warn.append(&gtk::Label::builder().label(w("untested")).css_classes(["warning", "caption"]).build());
        warn.append(&gtk::LinkButton::with_label(text(l, "issuesUrl"), &w("reportIssues")));
        intro.append(&warn);
    }
    row.add_row(&intro);

    // Inputs: plain, masked (never shown again: the core keeps only what the keyring returns) or switches.
    let inputs: Rc<RefCell<Vec<(String, gtk::Widget)>>> = Rc::default();
    for fl in r["fields"].as_array().into_iter().flatten() {
        let key = text(fl, "key").to_string();
        let label = text(fl, "label");
        let w: gtk::Widget = match text(fl, "kind") {
            "secret" => adw::PasswordEntryRow::builder().use_markup(false).title(label).build().upcast(),
            "toggle" => adw::SwitchRow::builder().use_markup(false).title(label).build().upcast(),
            _ => {
                let e = adw::EntryRow::builder().use_markup(false).title(label).build();
                if let Some(p) = fl["placeholder"].as_str().filter(|p| !p.is_empty()) {
                    e.set_text(p);
                }
                e.upcast()
            }
        };
        row.add_row(&w);
        inputs.borrow_mut().push((key, w));
    }
    let values = {
        let inputs = inputs.clone();
        move || -> Value {
            let mut m = Map::new();
            for (k, w) in inputs.borrow().iter() {
                if let Some(s) = w.downcast_ref::<adw::SwitchRow>() {
                    m.insert(k.clone(), json!(s.is_active()));
                } else if let Some(e) = w.downcast_ref::<adw::EntryRow>() {
                    m.insert(k.clone(), json!(e.text().to_string()));
                }
            }
            Value::Object(m)
        }
    };

    let message = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["caption"]).margin_start(12).margin_end(12).visible(false).build();
    let say = {
        let message = message.clone();
        move |s: &str| {
            message.set_label(s);
            message.set_visible(!s.is_empty());
        }
    };
    say(text(r, "message"));
    let code = adw::EntryRow::builder().use_markup(false).title(text(r, "codeLabel")).visible(r["signingIn"] == true).build();
    let finish = gtk::Button::builder().label(w("finish")).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    code.add_suffix(&finish);
    let steps = Steps {
        at: row.clone().upcast(),
        say: Rc::new(say),
        paste: {
            let code = code.clone();
            Rc::new(move |_| code.set_visible(true))
        },
        // In Settings already: the form is above the button.
        form: Rc::new(|| {}),
    };
    // Four of them (an ended sign-in) are wider than the dialog: they go on to a second line.
    let buttons = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(4).column_spacing(8).row_spacing(8).halign(gtk::Align::Start).margin_start(12).margin_end(12).margin_top(8).margin_bottom(8).build();
    let button = |label: String, class: &[&str], shows: bool, act: &'static str| {
        let b = gtk::Button::builder().label(label).css_classes(class.to_vec()).build();
        let (steps, id, values) = (steps.clone(), id.clone(), values.clone());
        b.connect_clicked(move |b| steps.run(act, &id, json!({"values": if act == "connect" { values() } else { Value::Null }}), b));
        // Only the buttons shown take a place, and Tab goes from button to button.
        buttons.append(&gtk::FlowBoxChild::builder().child(&b).visible(shows).focusable(false).build());
    };
    let set_up = r["setUp"] == true;
    // Connected before, the broker ended the sign-in: Reconnect with the keys already saved (no form to fill).
    button(text(r, "reconnectLabel").into(), &["suggested-action"], r["reconnect"] == true, "reconnect");
    button(text(r, "connectLabel").into(), &["suggested-action"], true, "connect");
    button(w("test"), &[], set_up, "test");
    button(words("disconnect"), &["destructive-action"], set_up, "disconnect");
    {
        let (id, code) = (id.clone(), code.clone());
        finish.connect_clicked(move |b| steps.run("finish", &id, json!({"code": code.text().to_string()}), b));
    }
    row.add_row(&code);
    row.add_row(&buttons);
    row.add_row(&message);
    row
}

/// The help popover: how to get API access, step by step.
fn help_popover(r: &Value, ui: &Rc<Ui>) -> gtk::Popover {
    let words = |k: &str| text(&r["texts"], k).to_string();
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).width_request(340).build();
    b.append(&gtk::Label::builder().label(words("helpTitle")).xalign(0.0).css_classes(["heading"]).build());
    for s in r["steps"].as_array().into_iter().flatten() {
        b.append(&gtk::Label::builder().label(s.as_str().unwrap_or("")).wrap(true).max_width_chars(48).xalign(0.0).build());
    }
    let go = gtk::Button::builder().label(words("devPage")).build();
    {
        let (ui, url) = (ui.clone(), text(r, "setupUrl").to_string());
        go.connect_clicked(move |_| open_url(&ui, &url));
    }
    b.append(&go);
    b.append(&gtk::Label::builder().label(w("helpFooter")).wrap(true).max_width_chars(48).xalign(0.0).css_classes(["dim-label", "caption"]).build());
    gtk::Popover::builder().child(&b).build()
}
