//! The Sync page of Settings: a folder the devices share (a cloud service's or any other), the same files and format on
//! every platform. The core syncs (chartizer-ffi sync_call.rs).
//! Debug hooks: CHARTIZER_SYNC_DIR (the folder to use), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync.

use crate::widgets::{list, text};
use crate::Ui;
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

fn status() -> Value {
    chartizer_ffi::call(&json!({"fn": "syncStatus"}))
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
    text(s, "text").replace("{time}", t.as_deref().unwrap_or(""))
}

/// The Sync page of the Settings window.
pub fn page(ui: &Rc<Ui>) -> adw::PreferencesPage {
    let s = status();
    let page = adw::PreferencesPage::builder().title(w("title")).name("sync").icon_name("emblem-synchronizing-symbolic").build();
    let group = adw::PreferencesGroup::builder()
        .title(w("title"))
        .description(crate::esc(&w("footer")))
        .build();
    let on = adw::SwitchRow::builder().use_markup(false).title(w("on")).active(s["enabled"] == true).build();
    let folder = adw::ActionRow::builder().use_markup(false).title(w("folder")).subtitle(text(&s, "folderText")).subtitle_selectable(true).build();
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
            folder.set_subtitle(text(s, "folderText"));
            now.set_sensitive(s["canSync"] == true);
            if on.is_active() != (s["enabled"] == true) {
                on.set_active(s["enabled"] == true);
            }
        })
    };
    show(&s);
    let again = show.clone();
    crate::app::follow(&line, "sync", move || again(&status()));
    let set: Rc<dyn Fn(&str)> = {
        let show = show.clone();
        Rc::new(move |path: &str| show(&chartizer_ffi::call(&json!({"fn": "syncSet", "folder": path}))))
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
    let ask = pick.clone();
    on.connect_active_notify(move |r| {
        if (status()["enabled"] == true) == r.is_active() {
            return;
        }
        let s = chartizer_ffi::call(&json!({"fn": "syncSet", "enabled": r.is_active()}));
        show(&s);
        if r.is_active() && s["canSync"] != true {
            ask(None);
        }
    });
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
        let r = chartizer_ffi::call(&json!({"fn": "syncPlaces", "platform": "linux", "home": glib::home_dir()}));
        for (k, p) in list(&r, "places").enumerate() {
            let (title, path) = (text(p, "title").to_string(), text(p, "path").to_string());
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
    // (Off the UI thread: the folder may be on a network drive.)
    now.connect_clicked(|_| _ = glib::spawn_future_local(crate::ci::blocking(|| chartizer_ffi::call(&json!({"fn": "syncNow"})))));
    group.add(&on);
    group.add(&folder);
    group.add(&line);
    page.add(&group);
    page.add(&file_group(ui));
    page
}

/// The synced files in one file. Answers the status line.
fn export_to(path: &std::path::Path) -> String {
    match std::fs::write(path, text(&chartizer_ffi::call(&json!({"fn": "syncExport"})), "text")) {
        Ok(()) => w("exported"),
        Err(_) => w("exportFailed"),
    }
}

/// Merges such a file in (nothing here is dropped).
pub fn import_from(path: impl AsRef<std::path::Path>) -> String {
    let Ok(file) = std::fs::read_to_string(path) else { return w("importFailed") };
    let r = chartizer_ffi::call(&json!({"fn": "syncImport", "text": file}));
    r["error"].as_str().unwrap_or(text(&r, "text")).to_string()
}

/// "Export Settings…" / "Import…": the sync fallback, one JSON file the Mac and iPhone read too.
fn file_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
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
                    row.set_subtitle(&export_to(&p));
                }
            });
        });
    }
    {
        let (ui, row) = (ui.clone(), row.clone());
        import.connect_clicked(move |_| {
            let fd = gtk::FileDialog::builder().title(w("importTitle")).filters(&json_filter()).modal(true).build();
            let row = row.clone();
            fd.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    row.set_subtitle(&import_from(&p));
                }
            });
        });
    }
    group.add(&row);
    group
}
