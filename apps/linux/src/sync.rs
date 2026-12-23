//! The Sync page of Settings: a folder the devices share (a cloud service's or any other), the same files and format on
//! every platform. The core syncs and says what there is to sync with (chartizer-ffi sync_call.rs).
//! Debug hooks: CHARTIZER_SYNC_DIR (the folder to use), CHARTIZER_SYNC=1 (on for this run), CHARTIZER_POPUP=sync.

use crate::widgets::{json_files, text};
use crate::{menus, w, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// The Sync page of the Settings window.
pub fn page(ui: &Rc<Ui>) -> adw::PreferencesPage {
    let status = || chartizer_ffi::call(&json!({"fn": "syncStatus"}));
    let s = status();
    let page = adw::PreferencesPage::builder().title(w("sync.title")).name("sync").icon_name("emblem-synchronizing-symbolic").build();
    let group = adw::PreferencesGroup::builder()
        .title(w("sync.title"))
        .description(crate::esc(w("sync.footer")))
        .build();
    let on = adw::SwitchRow::builder().use_markup(false).title(w("sync.on")).active(s["enabled"] == true).build();
    let folder = adw::ActionRow::builder().use_markup(false).title(w("sync.folder")).subtitle_selectable(true).build();
    let choose = gtk::MenuButton::builder().label(w("sync.choose")).valign(gtk::Align::Center).build();
    folder.add_suffix(&choose);
    if s["envFolder"] == true {
        choose.set_sensitive(false);
        choose.set_tooltip_text(Some(w("sync.envFolder")));
    }
    let line = adw::ActionRow::builder().use_markup(false).title(w("sync.status")).build();
    let now = gtk::Button::builder().label(w("sync.now")).valign(gtk::Align::Center).build();
    line.add_suffix(&now);
    let show: Rc<dyn Fn(&Value)> = {
        let (line, folder, now, on) = (line.clone(), folder.clone(), now.clone(), on.clone());
        Rc::new(move |s: &Value| {
            line.set_subtitle(text(s, "text"));
            folder.set_subtitle(text(s, "folderText"));
            folder.set_tooltip_text(s["folderTip"].as_str());
            now.set_sensitive(s["canSync"] == true);
            // Where and how it stands, while it is on.
            let enabled = s["enabled"] == true;
            [&folder, &line].iter().for_each(|r| r.set_visible(enabled));
            on.set_active(enabled);
        })
    };
    show(&s);
    let again = show.clone();
    crate::app::follow(&group, "sync", move || again(&status()));
    // What a change answers: the status, and maybe a folder to pick first.
    let took: Rc<dyn Fn(Value)> = {
        let ui = ui.clone();
        Rc::new(move |s: Value| {
            show(&s);
            let ask = &s["ask"];
            if !ask.is_object() {
                return;
            }
            let fd = gtk::FileDialog::builder().title(text(ask, "title")).modal(true).build();
            if let Some(p) = ask["at"].as_str() {
                fd.set_initial_folder(Some(&gio::File::for_path(p)));
            }
            let show = show.clone();
            fd.select_folder(Some(&ui.window), gio::Cancellable::NONE, move |res| {
                if let Some(p) = res.ok().and_then(|f| f.path()) {
                    show(&chartizer_ffi::call(&json!({"fn": "syncSet", "folder": p.display().to_string()})));
                }
            });
        })
    };
    let t = took.clone();
    on.connect_active_notify(move |r| if (status()["enabled"] == true) != r.is_active() {
        t(chartizer_ffi::call(&json!({"fn": "syncSet", "enabled": r.is_active()})));
    });
    // The cloud services' folders on this computer, then any other.
    menus::hang(&choose, || chartizer_ffi::call(&json!({"fn": "syncChoices"}))["items"].take(), move |it| took(chartizer_ffi::call(&json!({"fn": "syncChoose", "id": it["id"]}))));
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
        Ok(()) => w("sync.exported"),
        Err(_) => w("sync.exportFailed"),
    }
    .into()
}

/// Merges such a file in (nothing here is dropped).
pub fn import_from(path: impl AsRef<std::path::Path>) -> String {
    let Ok(file) = std::fs::read_to_string(path) else { return w("sync.importFailed").into() };
    let r = chartizer_ffi::call(&json!({"fn": "syncImport", "text": file}));
    r["error"].as_str().unwrap_or(text(&r, "text")).to_string()
}

/// "Export Settings…" / "Import…": the sync fallback, one JSON file the Mac and iPhone read too.
fn file_group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(w("sync.fileTitle")).description(w("sync.fileFooter")).build();
    let row = adw::ActionRow::builder().use_markup(false).title(w("sync.file")).build();
    let export = gtk::Button::builder().label(w("sync.export")).valign(gtk::Align::Center).build();
    let import = gtk::Button::builder().label(w("sync.import")).valign(gtk::Align::Center).build();
    row.add_suffix(&export);
    row.add_suffix(&import);
    {
        let (ui, row) = (ui.clone(), row.clone());
        export.connect_clicked(move |_| {
            let fd = gtk::FileDialog::builder().title(w("sync.exportTitle")).initial_name(format!("{}.json", w("sync.fileName"))).filters(&json_files(w("sync.fileName"))).modal(true).build();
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
            let fd = gtk::FileDialog::builder().title(w("sync.importTitle")).filters(&json_files(w("sync.fileName"))).modal(true).build();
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
