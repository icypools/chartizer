//! Settings > Data sources: brokerage accounts as read-only market-data sources (DataSourcesView.swift). The brokers,
//! their order and on / off, status, help, Connect / Sign in / Disconnect come from the core (cz_call `broker*`,
//! chartizer-ffi/src/broker_call.rs), which also routes quotes, charts and option chains to them.
//!
//! Secrets: each broker's credential is one item in the Secret Service (GNOME Keyring / KWallet, through libsecret's
//! D-Bus API; service "Chartizer", account "broker.<id>"). It is read at start and handed to the core in memory, and
//! written when a connect or sign-in returns a new one. Never in settings files, the sync folder, logs or MCP.
//! Sign-ins open the broker's page in the system browser; nothing here shows a web view.
//! The optional FRED API key (FRED's series need it here: FRED's free download doesn't answer this app) is one more item,
//! account "fred.key", handed to the core (cz_call `fredSetKey`, chartizer-ffi/src/fred_call.rs) the same way.
//! Sign-ins that end (chartizer-data broker/reconnect.rs decides; this renders): a keep-alive thread (`brokerTick`), a
//! "Reconnect <broker>" bar at the top of each window while the core has a prompt (`reconnect_bar`), and Reconnect in
//! the broker's row. Credentials the core changes (a renewal's last use, an ended sign-in, a dismissed prompt) come
//! back as `saves` and go to the keyring.
//! Debug hook: CHARTIZER_POPUP=data-sources. With CHARTIZER_DEMO the keyring is not read (nothing connected);
//! CHARTIZER_FAKE_ENDED=<broker id> with CHARTIZER_DEMO hands the core a dummy credential (never stored) whose sign-in
//! the broker ended, for a capture of the bar.

use crate::{config_dir, env, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::rc::Rc;

const SERVICE: &str = "Chartizer";
const BROKERS: [&str; 10] = ["etrade", "tastytrade", "schwab", "tradier", "alpaca", "ibkr", "public", "webull", "tradestation", "moomoo"];

fn call(mut v: Value) -> Value {
    v["localDir"] = json!(config_dir().display().to_string());
    chartizer_ffi::call(&v)
}

fn entry(id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("broker.{id}")).ok()
}

fn store_get(id: &str) -> Option<String> {
    entry(id)?.get_password().ok().filter(|s| !s.is_empty())
}

fn store_set(id: &str, secret: &str) -> Result<(), String> {
    entry(id).ok_or("no secret service")?.set_password(secret).map_err(|e| format!("Couldn't save to the keyring: {e}"))
}

fn fred_entry() -> Option<keyring::Entry> {
    let st = chartizer_ffi::call(&json!({"fn": "fredStatus"}));
    keyring::Entry::new(SERVICE, st["account"].as_str().unwrap_or("fred.key")).ok()
}

pub(crate) fn store_delete(id: &str) {
    if let Some(e) = entry(id) {
        let _ = e.delete_credential();
    }
}

/// At start: the order from prefs.json, and each broker's credential from the keyring (off the UI thread: the Secret
/// Service may ask to unlock the keyring).
pub fn init() {
    if env("CHARTIZER_DEMO").is_some() {
        let mut m = Map::new();
        if let Some(id) = env("CHARTIZER_FAKE_ENDED").filter(|id| BROKERS.contains(&id.as_str())) {
            let dummy = json!({"consumerKey": "dummy", "consumerSecret": "dummy", "token": "dummy", "tokenSecret": "dummy", "appKey": "dummy",
                "appSecret": "dummy", "refreshToken": "dummy", "clientSecret": "dummy", "keyID": "dummy", "secret": "dummy",
                "gateway": "https://localhost:5000", "signInEnded": "1"});
            m.insert(id, Value::String(dummy.to_string()));
        }
        call(json!({"fn": "brokerLoad", "credentials": m}));
        return;
    }
    std::thread::spawn(|| {
        let mut m = Map::new();
        for id in BROKERS {
            if let Some(s) = store_get(id) {
                m.insert(id.into(), Value::String(s));
            }
        }
        call(json!({"fn": "brokerLoad", "credentials": m}));
        if let Some(k) = fred_entry().and_then(|e| e.get_password().ok()).filter(|k| !k.is_empty()) {
            chartizer_ffi::call(&json!({"fn": "fredSetKey", "key": k}));
        }
        // The keep-alive, on this thread: at start, then as often as the core says (it may wait for the network).
        loop {
            let r = call(json!({"fn": "brokerTick"}));
            store_saves(&r);
            let next = r["nextTick"].as_f64().unwrap_or(60.0).clamp(1.0, 600.0);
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

/// The credentials the core changed (`saves`), into the keyring. Called off the UI thread or spawns one.
fn store_saves(r: &Value) {
    for s in r["saves"].as_array().into_iter().flatten() {
        if let (Some(id), Some(c)) = (s["broker"].as_str(), s["credential"].as_str()) {
            if env("CHARTIZER_DEMO").is_some() {
                continue;
            }
            if let Err(e) = store_set(id, c) {
                eprintln!("chartizer: {e}");
            }
        }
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
    let close = gtk::Button::builder().icon_name("window-close-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text("Close until this broker ends a later sign-in (Settings → Data sources still has Reconnect)").build();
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
                reconnect.set_label(p["button"].as_str().unwrap_or("Reconnect"));
                reconnect.set_visible(true);
                code.set_visible(false);
                finish.set_visible(false);
            }
            rev.set_reveal_child(true);
        }
    };
    let poll = {
        let show = show.clone();
        move || {
            let r = call(json!({"fn": "brokerPrompt"}));
            if r["saves"].as_array().is_some_and(|a| !a.is_empty()) {
                std::thread::spawn(move || store_saves(&r));
                return;
            }
            show(&r["prompt"]);
            warning.set_label(r["warning"].as_str().unwrap_or(""));
            warning.set_visible(r["warning"].is_string());
        }
    };
    poll();
    {
        // Until the bar's tab closes (each tab has its own bar); nothing asked while its window is minimised.
        let (poll, w) = (poll.clone(), rev.downgrade());
        glib::timeout_add_seconds_local(3, move || {
            let Some(rev) = w.upgrade() else { return glib::ControlFlow::Break };
            let Some(win) = rev.root().and_downcast::<gtk::Window>() else { return glib::ControlFlow::Break };
            if !win.is_suspended() {
                poll();
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let (broker, poll) = (broker.clone(), poll.clone());
        close.connect_clicked(move |_| {
            let r = call(json!({"fn": "brokerDismissPrompt", "broker": broker.borrow().clone()}));
            std::thread::spawn(move || store_saves(&r));
            poll();
        });
    }
    {
        let (broker, text, code, finish, rev2) = (broker.clone(), text.clone(), code.clone(), finish.clone(), rev.clone());
        reconnect.connect_clicked(move |b| {
            b.set_sensitive(false);
            let (b, text, code, finish, rev2, open_settings) = (b.clone(), text.clone(), code.clone(), finish.clone(), rev2.clone(), open_settings.clone());
            run(json!({"fn": "brokerReconnect", "broker": broker.borrow().clone()}), move |v| {
                b.set_sensitive(true);
                if let Some(e) = v["error"].as_str() {
                    return text.set_label(e);
                }
                if let Some(u) = v["authorizeUrl"].as_str() {
                    let parent = rev2.root().and_downcast::<gtk::Window>();
                    gtk::UriLauncher::new(u).launch(parent.as_ref(), gio::Cancellable::NONE, |_| {});
                }
                text.set_label(v["prompt"].as_str().unwrap_or(""));
                match v["finish"].as_str() {
                    Some("paste") => {
                        b.set_visible(false);
                        code.set_placeholder_text(v["codeLabel"].as_str());
                        code.set_visible(true);
                        finish.set_visible(true);
                        code.grab_focus();
                    }
                    Some("auto") => tick_now(),
                    _ => open_settings(),
                }
            });
        });
    }
    {
        let (broker, text, code2) = (broker.clone(), text.clone(), code.clone());
        finish.connect_clicked(move |f| {
            f.set_sensitive(false);
            let (f, text, poll) = (f.clone(), text.clone(), poll.clone());
            let id = broker.borrow().clone();
            run(json!({"fn": "brokerFinishOAuth", "broker": id.clone(), "code": code2.text().to_string()}), move |v| {
                f.set_sensitive(true);
                if let Some(e) = v["error"].as_str() {
                    return text.set_label(e);
                }
                saved(&id, &v, &|s: &str| text.set_label(s));
                poll();
            });
        });
    }
    rev
}

/// "Reset to Defaults": the shipped order, every broker off (connections are kept).
pub fn reset() {
    call(json!({"fn": "brokerResetOrder"}));
}

fn open_url(ui: &Ui, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), gio::Cancellable::NONE, |_| {});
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
    let page = adw::PreferencesPage::builder().title(w("title")).name("data-sources").icon_name("network-server-symbolic").build();
    let list = call(json!({"fn": "brokerList"}));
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
    reset_btn.connect_clicked(move |_| f(&call(json!({"fn": "brokerResetOrder"}))));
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
    let row = adw::PasswordEntryRow::builder().use_markup(false).title(st["title"].as_str().unwrap_or("FRED API Key")).show_apply_button(true).build();
    let remove = gtk::Button::builder().label(w("remove")).valign(gtk::Align::Center).css_classes(["flat", "destructive-action"]).build();
    let get = gtk::Button::builder().label(w("fredGet")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    group.set_header_suffix(Some(&get));
    row.add_suffix(&remove);
    let note = gtk::Label::builder().xalign(0.0).css_classes(["caption", "dim-label"]).margin_top(6).build();
    let show = {
        let (note, remove) = (note.clone(), remove.clone());
        move |has: bool| {
            note.set_label(&w(if has { "fredSaved" } else { "fredNone" }));
            remove.set_visible(has);
        }
    };
    show(st["hasKey"].as_bool().unwrap_or(false));
    let save = {
        let (show, note) = (show.clone(), note.clone());
        move |key: String| {
            let (show, note) = (show.clone(), note.clone());
            run(json!({"fn": "fredSetKey", "key": key.clone()}), move |r| {
                show(r["hasKey"].as_bool().unwrap_or(false));
                // Into the keyring off the UI thread (the Secret Service may ask to unlock it); a failure is shown.
                glib::spawn_future_local(async move {
                    let stored = crate::ci::blocking(move || {
                        let e = fred_entry().ok_or_else(|| "no secret service".to_string())?;
                        match if key.is_empty() { e.delete_credential() } else { e.set_password(&key) } {
                            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                            Err(e) => Err(e.to_string()),
                        }
                    })
                    .await
                    .unwrap_or_else(|_| Err("the keyring call failed".into()));
                    if let Err(e) = stored {
                        note.set_label(&format!("Couldn't save to the keyring: {e}. The key is used until Chartizer quits."));
                    }
                });
            });
        }
    };
    {
        let save = save.clone();
        row.connect_apply(move |r| {
            let k = r.text().trim().to_string();
            r.set_text("");
            if !k.is_empty() {
                save(k);
            }
        });
    }
    remove.connect_clicked(move |_| save(String::new()));
    let (ui, page_url) = (ui.clone(), st["keyPage"].as_str().unwrap_or("https://fredaccount.stlouisfed.org/apikeys").to_string());
    get.connect_clicked(move |_| open_url(&ui, &page_url));
    group.add(&row);
    group.add(&note);
    group
}

fn status_class(state: &str) -> &'static str {
    match state {
        "connected" => "success",
        "notSetUp" => "dim-label",
        _ => "error",
    }
}

/// One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup.
fn broker_row(r: &Value, l: &Value, ui: &Rc<Ui>, open: &Rc<RefCell<Option<String>>>, refill: Option<Rc<dyn Fn(&Value)>>) -> adw::ExpanderRow {
    let id = r["id"].as_str().unwrap_or("").to_string();
    let title = r["title"].as_str().unwrap_or("").to_string();
    let st = &r["status"];
    let row = adw::ExpanderRow::builder().use_markup(false)
        .title(match r["position"].as_u64() {
            Some(n) => format!("{n}. {title}"),
            None => title.clone(),
        })
        .subtitle(st["label"].as_str().unwrap_or(""))
        .expanded(open.borrow().as_deref() == Some(id.as_str()))
        .build();
    row.add_css_class(status_class(st["state"].as_str().unwrap_or("")));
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
        let (id, reload) = (id.clone(), reload.clone());
        on.connect_state_set(move |_, v| {
            reload(&call(json!({"fn": "brokerSetEnabled", "broker": id, "enabled": v})));
            glib::Propagation::Proceed
        });
    }
    row.add_prefix(&on);

    let help = gtk::MenuButton::builder().icon_name("help-about-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(text("helpTip")).build();
    help.set_popover(Some(&help_popover(r, ui)));
    row.add_suffix(&help);
    // Only the "Connected" section is ranked: the others have no arrows.
    let (pos, count) = (r["position"].as_u64(), l["ranked"].as_u64().unwrap_or(0));
    for (icon, delta, tip, enabled) in [("go-up-symbolic", -1, w("up"), pos > Some(1)), ("go-down-symbolic", 1, w("down"), pos < Some(count))] {
        if pos.is_none() {
            break;
        }
        let b = gtk::Button::builder().icon_name(icon).valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text(tip).sensitive(enabled).build();
        let (id, reload) = (id.clone(), reload.clone());
        b.connect_clicked(move |_| reload(&call(json!({"fn": "brokerMove", "broker": id, "delta": delta}))));
        row.add_suffix(&b);
    }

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
        let w: gtk::Widget = match fl["kind"].as_str().unwrap_or("text") {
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
    let code = adw::EntryRow::builder().use_markup(false).title(r["codeLabel"].as_str().unwrap_or("Code")).visible(r["signingIn"] == true).build();
    let finish = gtk::Button::builder().label(w("finish")).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    code.add_suffix(&finish);
    let buttons = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).margin_start(12).margin_end(12).margin_top(8).margin_bottom(8).build();
    let connect = gtk::Button::builder().label(r["connectLabel"].as_str().unwrap_or("Connect")).css_classes(["suggested-action"]).build();
    buttons.append(&connect);
    let connected = st["state"] != "notSetUp";
    let test = gtk::Button::builder().label(w("test")).visible(connected).build();
    buttons.append(&test);
    let disconnect = gtk::Button::builder().label(text("disconnect")).css_classes(["destructive-action"]).visible(connected).build();
    buttons.append(&disconnect);

    // Connected before, the broker ended the sign-in: Reconnect with the keys already saved (no form to fill).
    let again = gtk::Button::builder().label(r["reconnectLabel"].as_str().unwrap_or("Reconnect")).css_classes(["suggested-action"]).visible(r["signIn"] == "needsReconnect").build();
    buttons.prepend(&again);
    {
        let (id, ui, say, code) = (id.clone(), ui.clone(), say.clone(), code.clone());
        again.connect_clicked(move |b| {
            b.set_sensitive(false);
            say(&w("working"));
            let (b, ui, say, code) = (b.clone(), ui.clone(), say.clone(), code.clone());
            run(json!({"fn": "brokerReconnect", "broker": id}), move |v| {
                b.set_sensitive(true);
                if let Some(e) = v["error"].as_str() {
                    return say(e);
                }
                if let Some(u) = v["authorizeUrl"].as_str() {
                    open_url(&ui, u);
                }
                if v["finish"] == "paste" {
                    code.set_visible(true);
                }
                if v["finish"] == "auto" {
                    tick_now();
                }
                say(v["prompt"].as_str().unwrap_or(""));
            });
        });
    }
    let oauth = matches!(r["flow"].as_str(), Some("oauth1" | "oauth2"));
    {
        let (id, ui, say, code, reload, values, connect2) = (id.clone(), ui.clone(), say.clone(), code.clone(), reload.clone(), values.clone(), connect.clone());
        connect.connect_clicked(move |_| {
            connect2.set_sensitive(false);
            say(&w("working"));
            let (id, ui, say, code, reload, connect2) = (id.clone(), ui.clone(), say.clone(), code.clone(), reload.clone(), connect2.clone());
            let f = if oauth { "brokerBeginOAuth" } else { "brokerConnect" };
            run(json!({"fn": f, "broker": id, "values": values()}), move |v| {
                connect2.set_sensitive(true);
                if let Some(e) = v["error"].as_str() {
                    return say(e);
                }
                if oauth {
                    if let Some(u) = v["authorizeUrl"].as_str() {
                        open_url(&ui, u);
                    }
                    code.set_visible(true);
                    return say(v["prompt"].as_str().unwrap_or(""));
                }
                saved(&id, &v, &say);
                reload(&call(json!({"fn": "brokerList"})));
            });
        });
    }
    {
        let (id, say, reload, code2, finish2) = (id.clone(), say.clone(), reload.clone(), code.clone(), finish.clone());
        finish.connect_clicked(move |_| {
            finish2.set_sensitive(false);
            let (id, say, reload, finish2) = (id.clone(), say.clone(), reload.clone(), finish2.clone());
            run(json!({"fn": "brokerFinishOAuth", "broker": id, "code": code2.text().to_string()}), move |v| {
                finish2.set_sensitive(true);
                if let Some(e) = v["error"].as_str() {
                    return say(e);
                }
                saved(&id, &v, &say);
                reload(&call(json!({"fn": "brokerList"})));
            });
        });
    }
    {
        // The answer and the new status, without rebuilding the rows (the message stays).
        let (id, say, weak) = (id.clone(), say.clone(), row.downgrade());
        test.connect_clicked(move |_| {
            say(&w("testing"));
            let (say, weak) = (say.clone(), weak.clone());
            run(json!({"fn": "brokerTest", "broker": id}), move |v| {
                say(v["message"].as_str().or(v["error"].as_str()).unwrap_or(""));
                if let Some(row) = weak.upgrade() {
                    row.set_subtitle(v["status"]["label"].as_str().unwrap_or(""));
                    for c in ["success", "dim-label", "error"] {
                        row.remove_css_class(c);
                    }
                    row.add_css_class(status_class(v["status"]["state"].as_str().unwrap_or("")));
                }
            });
        });
    }
    {
        let (id, reload) = (id.clone(), reload.clone());
        disconnect.connect_clicked(move |_| {
            let v = call(json!({"fn": "brokerDisconnect", "broker": id}));
            if v["deleteCredential"] == true {
                let id = id.clone();
                std::thread::spawn(move || store_delete(&id));
            }
            reload(&call(json!({"fn": "brokerList"})));
        });
    }
    row.add_row(&code);
    row.add_row(&buttons);
    row.add_row(&message);
    row
}

/// A new credential from the core: into the keyring (off the UI thread), and the message.
fn saved(id: &str, v: &Value, say: &impl Fn(&str)) {
    say(v["message"].as_str().unwrap_or("Connected."));
    if let Some(c) = v["credential"].as_str() {
        let (id, c) = (id.to_string(), c.to_string());
        std::thread::spawn(move || {
            if let Err(e) = store_set(&id, &c) {
                eprintln!("chartizer: {e}");
            }
        });
    }
}

/// The help popover: how to get API access, step by step.
fn help_popover(r: &Value, ui: &Rc<Ui>) -> gtk::Popover {
    let text = |k: &str| r["texts"][k].as_str().unwrap_or("").to_string();
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).width_request(340).build();
    b.append(&gtk::Label::builder().label(text("helpTitle")).xalign(0.0).css_classes(["heading"]).build());
    for (k, s) in r["steps"].as_array().into_iter().flatten().enumerate() {
        b.append(&gtk::Label::builder().label(format!("{}. {}", k + 1, s.as_str().unwrap_or(""))).wrap(true).max_width_chars(48).xalign(0.0).build());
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
