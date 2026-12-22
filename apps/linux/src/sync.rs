//! Settings sync through a folder the devices share (a cloud service's or any other): the same files and format on every
//! platform. The engine is
//! the core's (cz_call `sync*`, chartizer-ffi/src/sync_call.rs); this file runs it on start, when the core says a
//! pass is due and on "Sync Now", reads back what changed, and draws the Settings page.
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

/// At start: a first pass; then whenever the core says one is due (`syncWait`: after a save, and every two minutes).
/// The same wait brings the user-file notices (a damaged file moved aside, a save that failed).
pub fn init(state: &Shared, ui: &Rc<Ui>) {
    run(state, ui);
    glib::spawn_future_local(async move {
        while let Ok(r) = gio::spawn_blocking(|| chartizer_ffi::call(&json!({"fn": "syncWait", "localDir": local_dir()}))).await {
            show_notices(&r["notices"]);
            if r["due"].is_string() {
                if let Some((s, u)) = crate::windows::all().into_iter().next() {
                    run(&s, &u);
                }
            }
        }
    });
}

/// The user-file notices, as toasts that stay until closed, in the window in front (else the first).
fn show_notices(notices: &Value) {
    let notices: Vec<&str> = notices.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if notices.is_empty() {
        return;
    }
    let tabs = crate::windows::all();
    let Some((_, ui)) = tabs.iter().find(|(_, u)| u.window.is_active() && crate::windows::is_shown(u)).or(tabs.first()) else { return };
    for n in notices {
        ui.toast.add_toast(adw::Toast::builder().title(n).use_markup(false).timeout(0).build());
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
        crate::prefs::apply_all(state, &json!({}));
    }
    if has("prefs.json") {
        crate::prefs::reread(state, ui);
    }
    if has("chart.json") {
        // The first window's chart, whichever asked (settings::save).
        let first = crate::windows::all().into_iter().next();
        if let (Some(v), Some((s, u))) = (read("chart.json").and_then(|t| serde_json::from_str::<Value>(&t).ok()), first) {
            s.borrow_mut().s.apply_settings(&v);
            crate::grid::sync_ui(&s, &u);
            crate::load::active(&s, &u, "compares");
            crate::load::active(&s, &u, "extras");
            crate::grid::save_windows();
        }
    }
    if has("prefs.json") || has("strategies.json") {
        crate::options::refresh();
    }
    // What came in is no edit of the person's, and older steps keep it.
    chartizer_ffi::call(&json!({"fn": "syncShown", "names": names}));
    for (s, _) in crate::windows::all() {
        crate::undo::rebase(&s);
    }
    ui.area.queue_draw();
}

/// The page's words, the core's (settings_ui.rs `sync_words`).
fn w(k: &str) -> String {
    thread_local!(static WORDS: Value = chartizer_core::settings_ui::sync_words("linux"));
    WORDS.with(|v| v[k].as_str().unwrap_or(k).to_string())
}

/// The desktop's clock, 12 or 24 hours.
fn clock() -> &'static str {
    const DESKTOP: &str = "org.gnome.desktop.interface";
    let known = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(DESKTOP, true)).is_some();
    if known && gio::Settings::new(DESKTOP).string("clock-format") == "12h" { "%-I:%M %p" } else { "%H:%M" }
}

/// The core's status line with the time as this device writes it.
fn describe(s: &Value) -> String {
    let t = s["lastSync"].as_f64().and_then(|t| glib::DateTime::from_unix_local(t as i64).ok()).and_then(|t| t.format(clock()).ok());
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
    let folder = adw::ActionRow::builder().use_markup(false).title(w("folder")).subtitle(s["folderText"].as_str().unwrap_or("")).subtitle_selectable(true).build();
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
            folder.set_subtitle(s["folderText"].as_str().unwrap_or(""));
            now.set_sensitive(s["canSync"] == true);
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
                if s["canSync"] != true {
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
                add(&services, format!("p{k}"), &title, Box::new(move || pick(Some(&path))));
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

/// Exports the synced files to one file, or merges one in (nothing here is dropped). Returns the status line.
pub(crate) fn export_to(path: &str) -> String {
    let text = call(json!({"fn": "syncExport"}));
    match std::fs::write(path, text["text"].as_str().unwrap_or("")) {
        Ok(()) => w("exported"),
        Err(_) => w("exportFailed"),
    }
}

pub(crate) fn import_from(state: &Shared, ui: &Rc<Ui>, path: &str) -> String {
    let Ok(text) = std::fs::read_to_string(path) else { return w("importFailed") };
    let r = call(json!({"fn": "syncImport", "text": text}));
    if let Some(e) = r["error"].as_str() {
        return e.to_string();
    }
    let names: Vec<String> = r["reload"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
    reload(state, ui, &names);
    r["text"].as_str().unwrap_or("").to_string()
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
