//! Settings > Data Sources: brokerage accounts as read-only market-data sources. The page, its rows and texts, what each
//! step of a sign-in does next and the keep-alive are the core's (chartizer-ffi/src/broker_call.rs).
//!
//! Secrets: the core names them (`brokerStores`); each is one item in the Secret Service (GNOME Keyring / KWallet, through
//! libsecret's D-Bus API). They are read at start and handed to the core in memory, and what an answer lists as `saves`
//! is written back (`call`). Never in settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in the
//! system browser; nothing here shows a web view.
//! Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the keyring is neither read nor written;
//! CHARTIZER_FAKE_ENDED=<broker id> with CHARTIZER_DEMO shows a sign-in the broker ended, for a capture of the bar.

use crate::{config_dir, env, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// A core call whose changed secrets go to the keyring: off the UI thread when it may have some (the Secret Service may
/// ask to unlock the keyring). A failed save becomes the answer's message.
fn call(mut v: Value) -> Value {
    v["localDir"] = json!(config_dir().display().to_string());
    let r = chartizer_ffi::call(&v);
    match store(&r["saves"]) {
        Ok(()) => r,
        Err(e) => chartizer_ffi::call(&json!({"fn": "brokerSaveFailed", "broker": v["broker"], "reason": e})),
    }
}

/// Writes the core's `saves` to the keyring; null deletes the item.
pub(crate) fn store(saves: &Value) -> Result<(), String> {
    if env("CHARTIZER_DEMO").is_some() {
        return Ok(());
    }
    for s in saves.as_array().into_iter().flatten() {
        let e = keyring::Entry::new(&service(), s["account"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
        match s["secret"].as_str().map_or_else(|| e.delete_credential(), |v| e.set_password(v)) {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn stores() -> Value {
    chartizer_ffi::call(&json!({"fn": "brokerStores"}))
}

fn service() -> String {
    stores()["service"].as_str().unwrap_or("").to_string()
}

/// At start: the order from prefs.json and the secrets from the keyring, then the keep-alive (off the UI thread).
pub fn init() {
    if env("CHARTIZER_DEMO").is_some() {
        call(json!({"fn": "brokerLoad", "fakeEnded": env("CHARTIZER_FAKE_ENDED")}));
        return;
    }
    std::thread::spawn(|| {
        let (st, service) = (stores(), service());
        let read = |a: &str| keyring::Entry::new(&service, a).ok()?.get_password().ok();
        let stored: Map<String, Value> = st["accounts"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).filter_map(|a| Some((a.to_string(), json!(read(a)?)))).collect();
        call(json!({"fn": "brokerLoad", "stored": stored}));
        // The keep-alive, on this thread: at start, then as often as the core says (it may wait for the network).
        loop {
            let next = call(json!({"fn": "brokerTick"}))["nextTick"].as_f64().unwrap_or(crate::PAUSE);
            // Asleep until then, or until `tick_now` (no wake-ups in between).
            let g = TICK_NOW.lock().unwrap_or_else(|e| e.into_inner());
            let (mut g, _) = TICK_WAKE.wait_timeout_while(g, std::time::Duration::from_secs_f64(next), |now| !*now).unwrap_or_else(|e| e.into_inner());
            *g = false;
        }
    });
}

/// Set to run the keep-alive's next tick at once (a gateway reconnect just started).
static TICK_NOW: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
static TICK_WAKE: std::sync::Condvar = std::sync::Condvar::new();

fn tick_now() {
    *TICK_NOW.lock().unwrap_or_else(|e| e.into_inner()) = true;
    TICK_WAKE.notify_all();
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
    /// The list changed (its new answer).
    done: Rc<dyn Fn(&Value)>,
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
            (s.say)(v["message"].as_str().unwrap_or(""));
            if let Some(u) = v["open"].as_str() {
                let say = s.say.clone();
                gtk::UriLauncher::new(u).launch(s.at.root().and_downcast::<gtk::Window>().as_ref(), gio::Cancellable::NONE, move |r| {
                    if r.is_err() {
                        say(&w("noPage"));
                    }
                });
            }
            if v["paste"] == true {
                (s.paste)(v["codeLabel"].as_str().unwrap_or(""));
            }
            if v["tick"] == true {
                tick_now();
            }
            if v["form"] == true {
                (s.form)();
            }
            if v["done"] == true {
                (s.done)(&v["list"]);
            }
        });
    }
}

/// The "Reconnect <broker>" bar for the top of a window: shown while the core has a prompt (a broker ended a sign-in
/// and the person hasn't closed it for that end), with Reconnect (the broker's page in the browser, then one paste
/// field, a wait for the IBKR gateway, or Settings for a new key) and Close.
///
/// `warning` is the red mark beside the chart's source label (feeds::chart_source_label) once the bar was closed:
/// "E*TRADE not connected", opening Settings → Data Sources.
pub fn reconnect_bar(open_settings: Rc<dyn Fn()>, warning: &gtk::Button) -> gtk::Revealer {
    {
        let open = open_settings.clone();
        warning.connect_clicked(move |_| open());
    }
    let warning = warning.clone();
    let rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).build();
    let bar = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).margin_start(12).margin_end(12).margin_top(6).margin_bottom(6).css_classes(["toolbar"]).build();
    let icon = gtk::Image::from_icon_name("dialog-warning-symbolic");
    let text = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).build();
    let reconnect = gtk::Button::builder().css_classes(["suggested-action"]).valign(gtk::Align::Center).build();
    let code = gtk::Entry::builder().visible(false).width_chars(24).valign(gtk::Align::Center).build();
    let finish = gtk::Button::builder().label(w("finish")).visible(false).valign(gtk::Align::Center).build();
    let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text(crate::w("closeUntilSignIn")).build();
    for w in [icon.upcast_ref::<gtk::Widget>(), text.upcast_ref(), code.upcast_ref(), finish.upcast_ref(), reconnect.upcast_ref(), close.upcast_ref()] {
        bar.append(w);
    }
    rev.set_child(Some(&bar));
    let broker: Rc<RefCell<String>> = Rc::default();
    let show = {
        let (rev, text, reconnect, code, finish, broker) = (rev.clone(), text.clone(), reconnect.clone(), code.clone(), finish.clone(), broker.clone());
        move |p: &Value| {
            let id = p["broker"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                rev.set_reveal_child(false);
                broker.borrow_mut().clear();
                return;
            }
            if *broker.borrow() != id {
                *broker.borrow_mut() = id;
                text.set_label(p["text"].as_str().unwrap_or(""));
                reconnect.set_label(p["button"].as_str().unwrap_or(""));
                reconnect.set_visible(true);
                code.set_visible(false);
                finish.set_visible(false);
            }
            rev.set_reveal_child(true);
        }
    };
    let draw = move |r: &Value| {
        show(&r["prompt"]);
        warning.set_label(r["warning"].as_str().unwrap_or(""));
        warning.set_visible(r["warning"].is_string());
        r["nextPoll"].as_f64().unwrap_or(crate::PAUSE) as u32
    };
    let poll = move || draw(&run_quick(json!({"fn": "brokerPrompt"})));
    poll_again(poll(), rev.downgrade(), Rc::new(poll.clone()));
    {
        let (broker, poll) = (broker.clone(), poll.clone());
        close.connect_clicked(move |_| {
            run_quick(json!({"fn": "brokerDismissPrompt", "broker": broker.borrow().clone()}));
            poll();
        });
    }
    let steps = Steps {
        at: rev.clone().upcast(),
        say: Rc::new(move |s| text.set_label(s)),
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
        done: Rc::new(move |_| {
            poll();
        }),
    };
    {
        let (broker, steps) = (broker.clone(), steps.clone());
        reconnect.connect_clicked(move |b| steps.run("reconnect", &broker.borrow(), Value::Null, b));
    }
    finish.connect_clicked(move |b| steps.run("finish", &broker.borrow(), json!({"code": code.text().to_string()}), b));
    rev
}

/// The bar's next look at the brokers in `secs`, then as often as each answer says, until its tab closes; nothing is
/// asked while its window is minimised.
fn poll_again(secs: u32, rev: glib::WeakRef<gtk::Revealer>, poll: Rc<dyn Fn() -> u32>) {
    glib::timeout_add_seconds_local_once(secs, move || {
        let Some(win) = rev.upgrade().and_then(|r| r.root()).and_downcast::<gtk::Window>() else { return };
        let next = if win.is_suspended() { secs } else { poll() };
        poll_again(next, rev, poll);
    });
}

fn open_url(ui: &Ui, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), gio::Cancellable::NONE, |_| {});
}

/// A core call that needs no network, on the UI thread; what it saves goes to the keyring on a thread of its own.
fn run_quick(mut v: Value) -> Value {
    v["localDir"] = json!(config_dir().display().to_string());
    let r = chartizer_ffi::call(&v);
    if r["saves"].as_array().is_some_and(|a| !a.is_empty()) {
        let saves = r["saves"].clone();
        std::thread::spawn(move || {
            let _ = store(&saves);
        });
    }
    r
}

/// A blocking core call on a worker thread, then `done` on the UI thread.
fn run(req: Value, done: impl FnOnce(Value) + 'static) {
    glib::spawn_future_local(async move {
        let r = crate::ci::blocking(move || call(req)).await.unwrap_or(Value::Null);
        done(r);
    });
}

/// The page's words, the core's (settings_ui.rs `data_words`).
fn w(k: &str) -> String {
    thread_local!(static WORDS: Value = chartizer_core::settings_ui::data_words("linux"));
    WORDS.with(|v| v[k].as_str().unwrap_or(k).to_string())
}

/// The Data sources page of the Settings window.
pub fn page(_dialog: &adw::PreferencesDialog, _state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::builder().title(w("title")).name("data").icon_name("network-server-symbolic").build();
    let list = run_quick(json!({"fn": "brokerList"}));
    let group = adw::PreferencesGroup::builder().title(w("brokers")).description(crate::esc(&w("footer"))).build();
    let reset_btn = gtk::Button::builder().label(w("resetOrder")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    group.set_header_suffix(Some(&reset_btn));
    page.add(&group);
    let rows: Rc<RefCell<Vec<gtk::Widget>>> = Rc::default();
    let open: Rc<RefCell<Option<String>>> = Rc::default();
    let refill: Rc<RefCell<Option<Rc<dyn Fn(&Value)>>>> = Rc::default();
    let f: Rc<dyn Fn(&Value)> = {
        let (group, rows, open, ui, refill) = (group.clone(), rows.clone(), open.clone(), ui.clone(), refill.clone());
        Rc::new(move |l: &Value| {
            for w in rows.borrow_mut().drain(..) {
                group.remove(&w);
            }
            let again = refill.borrow().clone();
            for r in l["sources"].as_array().into_iter().flatten() {
                // The section's heading above its first row: "Connected" (ranked), "Not connected".
                if let Some(h) = r["heading"].as_str() {
                    let head = adw::ActionRow::builder().use_markup(false).title(h).activatable(false).css_classes(["heading"]).build();
                    group.add(&head);
                    rows.borrow_mut().push(head.upcast());
                }
                let w = broker_row(r, l, &ui, &open, again.clone());
                group.add(&w);
                rows.borrow_mut().push(w.upcast());
            }
        })
    };
    *refill.borrow_mut() = Some(f.clone());
    f(&list);
    reset_btn.connect_clicked(move |_| f(&run_quick(json!({"fn": "brokerResetOrder"}))));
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
        crate::logos::forget();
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
    let ask = |f: &str| chartizer_ffi::call(&json!({"fn": f, "dir": config_dir().display().to_string()}))["text"].as_str().unwrap_or("").to_string();
    let text = ask("swift.userFilesAside");
    let row = adw::ActionRow::builder().use_markup(false).title(&text).visible(!text.is_empty()).build();
    let remove = gtk::Button::builder().label(w("asideRemove")).tooltip_text(w("asideTip")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    row.add_suffix(&remove);
    let weak = row.downgrade();
    remove.connect_clicked(move |b| {
        let d = adw::AlertDialog::new(Some(&w("asideAsk")), Some(&w("asideDetail")));
        d.add_responses(&[("cancel", w("cancel").as_str()), ("remove", w("remove").as_str())]);
        d.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("cancel"));
        d.set_close_response("cancel");
        let weak = weak.clone();
        d.connect_response(None, move |_, r| {
            if r == "remove" {
                let text = ask("swift.userFilesAsideRemove");
                if let Some(row) = weak.upgrade() {
                    row.set_title(&text);
                    row.set_visible(!text.is_empty());
                }
            }
        });
        d.present(Some(b));
    });
    row
}

/// FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key.
fn fred_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let st = chartizer_ffi::call(&json!({"fn": "fredStatus"}));
    let group = adw::PreferencesGroup::builder().title(w("fred")).description(crate::esc(st["blurb"].as_str().unwrap_or(""))).build();
    let row = adw::PasswordEntryRow::builder().use_markup(false).title(st["title"].as_str().unwrap_or("")).show_apply_button(true).build();
    let remove = gtk::Button::builder().label(w("remove")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    let get = gtk::Button::builder().label(w("fredGet")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    group.set_header_suffix(Some(&get));
    row.add_suffix(&remove);
    let note = gtk::Label::builder().xalign(0.0).css_classes(["caption", "dim-label"]).margin_top(6).build();
    let show = {
        let (note, remove) = (note.clone(), remove.clone());
        move |st: &Value| {
            note.set_label(st["message"].as_str().unwrap_or(""));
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
    let (ui, page_url) = (ui.clone(), st["keyPage"].as_str().unwrap_or("").to_string());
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

/// The broker list `l` with why the change to `id` didn't go through (`problem`) in its row, which opens to show it.
fn said(mut l: Value, id: &str, open: &RefCell<Option<String>>) -> Value {
    let problem = l["problem"].take();
    if let Some(r) = l["sources"].as_array_mut().into_iter().flatten().find(|r| problem.is_string() && r["id"] == id) {
        r["message"] = problem;
        *open.borrow_mut() = Some(id.to_string());
    }
    l
}

/// One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.
fn broker_row(r: &Value, l: &Value, ui: &Rc<Ui>, open: &Rc<RefCell<Option<String>>>, refill: Option<Rc<dyn Fn(&Value)>>) -> adw::ExpanderRow {
    let id = r["id"].as_str().unwrap_or("").to_string();
    let st = &r["status"];
    let row = adw::ExpanderRow::builder().use_markup(false)
        .title(r["name"].as_str().unwrap_or(""))
        .subtitle(st["label"].as_str().unwrap_or(""))
        .expanded(open.borrow().as_deref() == Some(id.as_str()))
        .build();
    row.add_css_class(status_class(&st["tone"]));
    let reload = {
        let refill = refill.clone();
        move |v: &Value| {
            if let Some(f) = &refill {
                f(v);
            }
        }
    };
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
    let text = |k: &str| r["texts"][k].as_str().unwrap_or("").to_string();
    let tip = text(if switchable { "use" } else { "connectFirst" });
    let on = gtk::Switch::builder().active(r["enabled"] == true).sensitive(switchable).valign(gtk::Align::Center).tooltip_text(tip).build();
    {
        let (id, reload, open) = (id.clone(), reload.clone(), open.clone());
        on.connect_state_set(move |_, v| {
            reload(&said(run_quick(json!({"fn": "brokerSetEnabled", "broker": id, "enabled": v})), &id, &open));
            glib::Propagation::Proceed
        });
    }
    row.add_prefix(&on);

    let help = gtk::MenuButton::builder().icon_name("help-about-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(text("helpTip")).build();
    help.set_popover(Some(&help_popover(r, ui)));
    // One suffix, so they keep this order (the row puts each new suffix in front of the others).
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    // Only the "Connected" section is ranked: the others have no arrows.
    for (icon, delta, tip, enabled) in [("go-up-symbolic", -1, w("up"), r["canUp"] == true), ("go-down-symbolic", 1, w("down"), r["canDown"] == true)] {
        if r["position"].is_null() {
            break;
        }
        let b = gtk::Button::builder().icon_name(icon).valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(tip).sensitive(enabled).build();
        let (id, reload, open) = (id.clone(), reload.clone(), open.clone());
        b.connect_clicked(move |_| reload(&said(run_quick(json!({"fn": "brokerMove", "broker": id, "delta": delta})), &id, &open)));
        tools.append(&b);
    }
    tools.append(&help);
    row.add_suffix(&tools);

    // The setup, inside the expander.
    let blurb = gtk::Label::builder().label(r["blurb"].as_str().unwrap_or("")).wrap(true).xalign(0.0).css_classes(["dim-label"]).build();
    let caps = gtk::Label::builder().label(text("serves")).wrap(true).xalign(0.0).css_classes(["caption"]).build();
    let intro = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_start(12).margin_end(12).margin_top(8).margin_bottom(8).build();
    intro.append(&blurb);
    intro.append(&caps);
    if r["testedLive"] != true {
        let warn = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        warn.append(&gtk::Label::builder().label(w("untested")).css_classes(["warning", "caption"]).build());
        warn.append(&gtk::LinkButton::with_label(l["issuesUrl"].as_str().unwrap_or(""), &w("reportIssues")));
        intro.append(&warn);
    }
    row.add_row(&intro);

    // Inputs: plain, masked (never shown again: the core keeps only what the keyring returns) or switches.
    let inputs: Rc<RefCell<Vec<(String, gtk::Widget)>>> = Rc::default();
    for fl in r["fields"].as_array().into_iter().flatten() {
        let key = fl["key"].as_str().unwrap_or("").to_string();
        let label = fl["label"].as_str().unwrap_or("");
        let w: gtk::Widget = match fl["kind"].as_str().unwrap_or("") {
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
    say(r["message"].as_str().unwrap_or(""));
    let code = adw::EntryRow::builder().use_markup(false).title(r["codeLabel"].as_str().unwrap_or("")).visible(r["signingIn"] == true).build();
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
        done: Rc::new(reload),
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
    button(r["reconnectLabel"].as_str().unwrap_or("").into(), &["suggested-action"], r["reconnect"] == true, "reconnect");
    button(r["connectLabel"].as_str().unwrap_or("").into(), &["suggested-action"], true, "connect");
    button(w("test"), &[], set_up, "test");
    button(text("disconnect"), &["destructive-action"], set_up, "disconnect");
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
    let text = |k: &str| r["texts"][k].as_str().unwrap_or("").to_string();
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).width_request(340).build();
    b.append(&gtk::Label::builder().label(text("helpTitle")).xalign(0.0).css_classes(["heading"]).build());
    for s in r["steps"].as_array().into_iter().flatten() {
        b.append(&gtk::Label::builder().label(s.as_str().unwrap_or("")).wrap(true).max_width_chars(48).xalign(0.0).build());
    }
    let go = gtk::Button::builder().label(text("devPage")).build();
    {
        let (ui, url) = (ui.clone(), r["setupUrl"].as_str().unwrap_or("").to_string());
        go.connect_clicked(move |_| open_url(&ui, &url));
    }
    b.append(&go);
    b.append(&gtk::Label::builder().label(w("helpFooter")).wrap(true).max_width_chars(48).xalign(0.0).css_classes(["dim-label", "caption"]).build());
    gtk::Popover::builder().child(&b).build()
}
