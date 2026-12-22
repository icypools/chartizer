//! Settings sync through a folder the devices share (a cloud service's or any other): the same files and format on every
//! platform. The engine is
//! the core's (cz_call `sync*`, chartizer-ffi/src/sync_call.rs); this file runs it on start, a few seconds after a
//! local save, every two minutes and on "Sync Now", reads back what changed, and draws the Settings page.
//! Debug hooks: CHARTIZER_SYNC_DIR (the folder to use), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync.

use crate::{config_dir, Shared, Ui};
use adw::prelude::*;
use chartizer_core::layouts::LayoutFile;
use chartizer_core::watchlist::WatchlistFile;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// The core's count of saves and notices (chartizer_core::userfile::wait) when the last pass ended: the pass's own
    /// writes don't start another.
    static PASS_DONE: Cell<u64> = const { Cell::new(0) };
    /// Updates the Settings page's status line (while it is open).
    static ON_STATUS: RefCell<Option<Rc<dyn Fn(&Value)>>> = const { RefCell::new(None) };
}

fn local_dir() -> String {
    config_dir().display().to_string()
}

fn call(mut v: Value) -> Value {
    v["localDir"] = json!(local_dir());
    chartizer_ffi::call(&v)
}

pub fn status() -> Value {
    call(json!({"fn": "syncStatus"}))
}

fn notify(s: &Value) {
    if let Some(f) = ON_STATUS.with(|c| c.borrow().clone()) {
        f(s);
    }
}

/// At start: a first pass when on; then a pass two seconds after the local files were last saved (the core says when:
/// `userfile::wait`, no timer while nothing is saved) and every two minutes. The same wait shows the user-file
/// notices (a damaged file moved aside, a save that failed) as they come.
pub fn init(state: &Shared, ui: &Rc<Ui>) {
    run(state, ui);
    glib::spawn_future_local(async move {
        let wait = |since: u64, secs: u64| gio::spawn_blocking(move || chartizer_core::userfile::wait(since, std::time::Duration::from_secs(secs)));
        let mut since = chartizer_core::userfile::events();
        loop {
            let Ok(n) = wait(since, 600).await else { break };
            show_notices();
            if n == since {
                continue;
            }
            since = n;
            // A local save: synced once the files have been still for two seconds.
            loop {
                let Ok(m) = wait(since, 2).await else { return };
                show_notices();
                if m == since {
                    break;
                }
                since = m;
            }
            if since > PASS_DONE.with(Cell::get) && status()["enabled"] == true {
                if let Some((s, u)) = crate::windows::all().into_iter().next() {
                    run(&s, &u);
                }
            }
        }
    });
    glib::timeout_add_seconds_local(120, || {
        if let Some((s, u)) = crate::windows::all().into_iter().next() {
            run(&s, &u);
        }
        glib::ControlFlow::Continue
    });
}

/// The user-file notices so far, as toasts that stay until closed, in the window in front (else the first).
fn show_notices() {
    let notices = chartizer_core::userfile::take_notices();
    if notices.is_empty() {
        return;
    }
    let tabs = crate::windows::all();
    let Some((_, ui)) = tabs.iter().find(|(_, u)| u.window.is_active() && crate::windows::is_shown(u)).or(tabs.first()) else { return };
    for n in notices {
        ui.toast.add_toast(adw::Toast::builder().title(n.as_str()).use_markup(false).timeout(0).build());
    }
}

/// One pass (off the main thread: the folder may be on a network drive), then the changed files read back in.
pub fn run(state: &Shared, ui: &Rc<Ui>) {
    if RUNNING.with(|r| r.replace(true)) {
        return;
    }
    let dir = local_dir();
    let (state, ui) = (state.clone(), ui.clone());
    glib::spawn_future_local(async move {
        let r = crate::ci::blocking(move || chartizer_ffi::call(&json!({"fn": "syncNow", "localDir": dir}))).await.unwrap_or(Value::Null);
        RUNNING.with(|x| x.set(false));
        PASS_DONE.with(|p| p.set(chartizer_core::userfile::events()));
        let names: Vec<String> = r["reload"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
        reload(&state, &ui, &names);
        notify(&r);
    });
}

fn read(name: &str) -> Option<String> {
    crate::user_read(config_dir().join(name))
}

/// Reads synced files back in after a pass brought changes from another device (Store.reloadSynced).
pub(crate) fn reload(state: &Shared, ui: &Rc<Ui>, names: &[String]) {
    if names.is_empty() {
        return;
    }
    let has = |n: &str| names.iter().any(|x| x == n);
    if has("watchlists.json") {
        if let Some(f) = read("watchlists.json").and_then(|t| WatchlistFile::parse(&t)) {
            state.borrow_mut().lists = f;
            crate::fill_list(state, ui);
            crate::lists::rebuild_menu(state, ui);
            crate::refresh_quotes(state, ui);
            crate::windows::lists_changed(state);
        }
    }
    if has("layouts.json") {
        state.borrow_mut().grid.layouts = LayoutFile::parse(&read("layouts.json").unwrap_or_default());
        crate::windows::layouts_changed(state);
    }
    if has("portfolios.json") {
        crate::portfolios::init();
    }
    if has("themes.json") {
        crate::themes::load();
    }
    if has("prefs.json") {
        if let Some(v) = read("prefs.json").and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            crate::prefs::apply_all(state, &v);
            crate::prefs::load_study_defaults(state);
            crate::prefs::apply_appearance(state);
            crate::prefs::refresh_dependents(state, ui);
        }
    }
    if has("chart.json") {
        if let Some(v) = read("chart.json").and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            state.borrow_mut().s.apply_settings(&v);
            if let Some(f) = ui.refresh_studies.borrow().clone() {
                f();
            }
        }
    }
    if has("prefs.json") || has("strategies.json") {
        crate::options::refresh();
    }
    let dark = adw::StyleManager::default().is_dark();
    {
        let mut st = state.borrow_mut();
        let st = &mut *st;
        st.s.set_dark(dark);
        for c in &mut st.grid.cells {
            c.set_dark(dark);
        }
    }
    ui.area.queue_draw();
}

/// "Reset to Defaults": sync back to off (the picked folder is kept).
pub fn reset() {
    call(json!({"fn": "syncSet", "reset": true}));
}

/// The page's words, the core's (settings_ui.rs `sync_words`).
fn w(k: &str) -> String {
    thread_local!(static WORDS: Value = chartizer_core::settings_ui::sync_words("linux"));
    WORDS.with(|v| v[k].as_str().unwrap_or(k).to_string())
}

/// The core's status line with the time as this device writes it.
fn describe(s: &Value) -> String {
    let t = s["lastSync"].as_f64().and_then(|t| glib::DateTime::from_unix_local(t as i64).ok()).and_then(|t| t.format("%H:%M").ok());
    s["text"].as_str().unwrap_or("").replace("{time}", t.as_deref().unwrap_or(""))
}

/// The Sync page of the Settings window.
pub fn page(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesPage {
    let s = status();
    let page = adw::PreferencesPage::builder().title(w("title")).name("sync").icon_name("emblem-synchronizing-symbolic").build();
    let group = adw::PreferencesGroup::builder()
        .title(w("title"))
        .description(crate::esc(&w("footer")))
        .build();
    let on = adw::SwitchRow::builder().use_markup(false).title(w("on")).active(s["enabled"] == true).build();
    let folder = adw::ActionRow::builder().use_markup(false).title(w("folder")).subtitle(s["folder"].as_str().map_or_else(|| w("noFolder"), String::from)).subtitle_selectable(true).build();
    let choose = gtk::MenuButton::builder().label(w("choose")).valign(gtk::Align::Center).build();
    folder.add_suffix(&choose);
    if s["envFolder"] == true {
        choose.set_sensitive(false);
        choose.set_tooltip_text(Some(&w("envFolder")));
    }
    let line = adw::ActionRow::builder().use_markup(false).title(w("status")).subtitle(describe(&s)).build();
    let now = gtk::Button::builder().label(w("now")).valign(gtk::Align::Center).build();
    line.add_suffix(&now);
    let show: Rc<dyn Fn(&Value)> = {
        let (line, folder, now, on) = (line.clone(), folder.clone(), now.clone(), on.clone());
        Rc::new(move |s: &Value| {
            line.set_subtitle(&describe(s));
            folder.set_subtitle(&s["folder"].as_str().map_or_else(|| w("noFolder"), String::from));
            now.set_sensitive(s["enabled"] == true && !s["folder"].is_null());
            if on.is_active() != (s["enabled"] == true) {
                on.set_active(s["enabled"] == true);
            }
        })
    };
    show(&s);
    ON_STATUS.with(|c| *c.borrow_mut() = Some(show.clone()));
    {
        // The status line stops updating when the window closes.
        dialog.connect_closed(|_| ON_STATUS.with(|c| *c.borrow_mut() = None));
    }
    let set: Rc<dyn Fn(&str)> = {
        let (ui, state, show) = (ui.clone(), state.clone(), show.clone());
        Rc::new(move |path: &str| {
            show(&call(json!({"fn": "syncSet", "folder": path})));
            run(&state, &ui);
        })
    };
    let pick: Rc<dyn Fn(Option<&str>)> = {
        let (ui, set) = (ui.clone(), set.clone());
        Rc::new(move |start: Option<&str>| {
            let fd = gtk::FileDialog::builder().title(w("pickTitle")).modal(true).build();
            if let Some(p) = start {
                fd.set_initial_folder(Some(&gio::File::for_path(p)));
            }
            let set = set.clone();
            fd.select_folder(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                let Ok(f) = res else { return };
                let Some(p) = f.path() else { return };
                set(&p.display().to_string());
            });
        })
    };
    {
        let (state, ui, show, pick) = (state.clone(), ui.clone(), show.clone(), pick.clone());
        on.connect_active_notify(move |r| {
            let s = status();
            if (s["enabled"] == true) == r.is_active() {
                return;
            }
            let s = call(json!({"fn": "syncSet", "enabled": r.is_active()}));
            show(&s);
            if r.is_active() {
                if s["folder"].is_null() {
                    pick(None);
                } else {
                    run(&state, &ui);
                }
            }
        });
    }
    // The cloud services' folders on this computer (the core's `cloud_places`), then any other.
    {
        let menu = gio::Menu::new();
        let group = gio::SimpleActionGroup::new();
        let add = |to: &gio::Menu, id: String, title: &str, run: Box<dyn Fn()>| {
            let a = gio::SimpleAction::new(&id, None);
            a.connect_activate(move |_, _| run());
            group.add_action(&a);
            to.append(Some(title), Some(&format!("place.{id}")));
        };
        let services = gio::Menu::new();
        let r = call(json!({"fn": "syncPlaces", "platform": "linux", "home": glib::home_dir().display().to_string()}));
        for (k, p) in r["places"].as_array().into_iter().flatten().enumerate() {
            let (title, path) = (p["title"].as_str().unwrap_or("").to_string(), p["path"].as_str().unwrap_or("").to_string());
            if p["pick"] == true {
                let pick = pick.clone();
                add(&services, format!("p{k}"), &format!("{title}…"), Box::new(move || pick(Some(&path))));
            } else {
                let set = set.clone();
                add(&services, format!("p{k}"), &title, Box::new(move || set(&path)));
            }
        }
        let other = gio::Menu::new();
        add(&other, "other".into(), &w("otherFolder"), Box::new(move || pick(None)));
        menu.append_section(None, &services);
        menu.append_section(None, &other);
        choose.set_menu_model(Some(&menu));
        choose.insert_action_group("place", Some(&group));
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        now.connect_clicked(move |_| run(&state, &ui));
    }
    group.add(&on);
    group.add(&folder);
    group.add(&line);
    page.add(&group);
    page.add(&file_group(state, ui));
    page
}

/// Runs AI control's export_settings / import_settings (the core's bundle, the Mac's file) on this app's folder.
fn bundle(command: &str, path: &str) -> Value {
    chartizer_ffi::control::run(None, &json!({"command": command, "args": {"path": path}, "state": {"localDir": local_dir()}}))
}

/// Exports the synced files to one file, or merges one in (nothing here is dropped). Returns the status line.
pub(crate) fn export_to(path: &str) -> String {
    let r = bundle("export_settings", path);
    if r["ok"] == true { w("exported") } else { r["error"].as_str().map_or_else(|| w("exportFailed"), String::from) }
}

pub(crate) fn import_from(state: &Shared, ui: &Rc<Ui>, path: &str) -> String {
    let r = bundle("import_settings", path);
    if r["ok"] != true {
        return r["error"].as_str().map_or_else(|| w("importFailed"), String::from);
    }
    let names: Vec<String> = r["result"]["changed"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
    reload(state, ui, &names);
    chartizer_core::settings_ui::import_status(&names)
}

/// "Export Settings…" / "Import…": the sync fallback, one JSON file the Mac and iPhone read too.
fn file_group(state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(w("fileTitle")).description(w("fileFooter")).build();
    let row = adw::ActionRow::builder().use_markup(false).title(w("file")).build();
    let export = gtk::Button::builder().label(w("export")).valign(gtk::Align::Center).build();
    let import = gtk::Button::builder().label(w("import")).valign(gtk::Align::Center).build();
    row.add_suffix(&export);
    row.add_suffix(&import);
    let json_filter = || {
        let f = gtk::FileFilter::new();
        f.set_name(Some("JSON"));
        f.add_suffix("json");
        let l = gio::ListStore::new::<gtk::FileFilter>();
        l.append(&f);
        l
    };
    {
        let (ui, row) = (ui.clone(), row.clone());
        export.connect_clicked(move |_| {
            let fd = gtk::FileDialog::builder().title(w("exportTitle")).initial_name(format!("{}.json", w("fileName"))).filters(&json_filter()).modal(true).build();
            let row = row.clone();
            fd.save(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    row.set_subtitle(&export_to(&p.display().to_string()));
                }
            });
        });
    }
    {
        let (state, ui, row) = (state.clone(), ui.clone(), row.clone());
        import.connect_clicked(move |_| {
            let fd = gtk::FileDialog::builder().title(w("importTitle")).filters(&json_filter()).modal(true).build();
            let (state, ui2, row) = (state.clone(), ui.clone(), row.clone());
            fd.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    row.set_subtitle(&import_from(&state, &ui2, &p.display().to_string()));
                }
            });
        });
    }
    group.add(&row);
    group
}
