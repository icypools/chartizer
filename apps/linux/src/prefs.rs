//! The Settings window: the core's sections and rows (settings_ui.rs), with the themes and the data sources' and sync's own
//! pages, and "Reset to Defaults". Each choice is a key of prefs.json (app::set_prefs); every window follows.

use crate::app::set_prefs;
use crate::widgets::{list, text};
use crate::{env, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Always light / dark, or the system's mode; while a theme is edited, the variant shown.
pub fn appearance() {
    let now = chartizer_ffi::call(&json!({"fn": "themeNow"}));
    adw::StyleManager::default().set_color_scheme(match text(&now, "appearance") {
        _ if env("CHARTIZER_DARK").is_some() => adw::ColorScheme::ForceDark,
        "light" => adw::ColorScheme::ForceLight,
        "dark" => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    });
}

/// Settings at the chart's time zone picker (the corner button under the price axis).
pub fn open_zone(ui: &Rc<Ui>) {
    ui.run("settings:chart", Value::Null);
    if let Some(d) = opened() {
        zone_page(&d, ui);
    }
}

thread_local! {
    /// The Settings window while it is open: there is one, whichever chart it was opened from.
    static OPEN: RefCell<Option<adw::PreferencesDialog>> = const { RefCell::new(None) };
    /// While its pages are made anew: what shows meanwhile isn't a section the person went to.
    static FILLING: Cell<bool> = const { Cell::new(false) };
}

pub fn opened() -> Option<adw::PreferencesDialog> {
    OPEN.with_borrow(Clone::clone)
}

/// Opens the Settings window on the section last shown, or brings it to the front when it is open already.
pub fn open(ui: &Rc<Ui>) -> adw::PreferencesDialog {
    if let Some(d) = opened() {
        if let Some(w) = d.root().and_downcast::<gtk::Window>() {
            w.present();
        }
        d.set_visible_page_name(text(&ui.here(json!({"fn": "settingsUi"})), "section"));
        return d;
    }
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title(crate::w("settings"));
    fill(&dialog, ui);
    dialog.connect_visible_page_name_notify(|d| if let Some(n) = d.visible_page_name().filter(|_| !FILLING.get()) {
        chartizer_ffi::call(&json!({"fn": "windowRun", "id": format!("settings:{n}")}));
    });
    OPEN.set(Some(dialog.clone()));
    dialog.connect_closed(|_| {
        OPEN.take();
    });
    dialog.present(Some(&ui.window));
    dialog
}

/// The pages read again, once the control that asked is done.
pub fn refill(d: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    let (d, ui) = (d.clone(), ui.clone());
    glib::idle_add_local_once(move || fill(&d, &ui));
}

fn fill(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    FILLING.set(true);
    while let Some(p) = dialog.visible_page() {
        dialog.remove(&p);
    }
    let core = ui.here(json!({"fn": "settingsUi"}));
    for s in list(&core, "sections") {
        let id = text(s, "id");
        let page = match id {
            "data" => crate::sources::page(ui),
            "sync" => crate::sync::page(ui),
            _ => settings_page(s, dialog, ui),
        };
        match id {
            "general" => page.add(&reset_button(&core["reset"], dialog, ui)),
            "appearance" => page.add(&crate::themes::group(dialog, ui)),
            _ => {}
        }
        dialog.add(&page);
    }
    dialog.set_visible_page_name(text(&core, "section"));
    FILLING.set(false);
}

/// A section that is nothing but settings: its rows follow them, whoever changes one.
fn settings_page(s: &Value, dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> adw::PreferencesPage {
    let id = text(s, "id").to_string();
    let icon = match id.as_str() {
        "general" => "emblem-system-symbolic",
        "appearance" => "applications-graphics-symbolic",
        "chart" => "x-office-presentation-symbolic",
        _ => "system-run-symbolic",
    };
    let page = adw::PreferencesPage::builder().title(text(s, "title")).name(&id).icon_name(icon).build();
    let group = adw::PreferencesGroup::builder().description(crate::esc(text(s, "footer"))).build();
    let rows: Vec<Row> = list(s, "rows").filter_map(|r| core_row(r, dialog, ui)).collect();
    rows.iter().for_each(|r| group.add(&r.0));
    let u = ui.clone();
    crate::app::follow(&group, "prefs", move || {
        let core = u.here(json!({"fn": "settingsUi"}));
        for s in list(&core, "sections").filter(|s| s["id"] == id.as_str()) {
            rows.iter().zip(list(s, "rows")).for_each(|(row, r)| {
                row.0.set_sensitive(r["enabled"] != false);
                row.1(r);
            });
        }
    });
    page.add(&group);
    page
}

/// A row, and what puts the setting on it.
type Row = (gtk::Widget, Box<dyn Fn(&Value)>);

/// Reset to Defaults, once the person said yes.
fn reset_button(confirm: &Value, dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let btn = gtk::Button::builder().label(crate::w("resetToDefaultsMore")).halign(gtk::Align::Center).css_classes(["destructive-action", "pill"]).build();
    let (d, ui, confirm) = (dialog.clone(), ui.clone(), confirm.clone());
    btn.connect_clicked(move |_| {
        let ui = ui.clone();
        crate::menus::ask_confirm(Some(&d), &confirm, move || _ = ui.here(json!({"fn": "reset"})));
    });
    group.add(&btn);
    group
}

/// One of the core's rows (settings_ui.rs) as a libadwaita row bound to its prefs key; the help is the subtitle.
fn core_row(r: &Value, dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> Option<Row> {
    let (key, label, help) = (text(r, "key").to_string(), text(r, "label"), text(r, "help"));
    let (row, show): Row = match text(r, "kind") {
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(help).build();
            let w = row.clone();
            let show = move |r: &Value| w.set_active(r["value"] == true);
            show(r);
            row.connect_active_notify(move |w| set_prefs(json!({ key.as_str(): w.is_active() })));
            (row.upcast(), Box::new(show))
        }
        "choice" => {
            let (ids, names): (Vec<Value>, Vec<&str>) = list(r, "choices").map(|c| (c[0].clone(), c[1].as_str().unwrap_or(""))).unzip();
            let row = adw::ComboRow::builder().use_markup(false).title(label).model(&gtk::StringList::new(&names)).build();
            let (w, all) = (row.clone(), ids.clone());
            let show = move |r: &Value| w.set_selected(all.iter().position(|id| *id == r["value"]).unwrap_or(0) as u32);
            show(r);
            row.connect_selected_notify(move |w| set_prefs(json!({ key.as_str(): ids.get(w.selected() as usize) })));
            (row.upcast(), Box::new(show))
        }
        "stepper" => {
            // "Right Margin: 6 bars".
            let row = adw::SpinRow::with_range(r["min"].as_f64().unwrap_or(0.0), r["max"].as_f64().unwrap_or(0.0), 1.0);
            row.set_subtitle(help);
            let w = row.clone();
            let show = move |r: &Value| {
                w.set_title(text(r, "text"));
                w.set_value(r["value"].as_f64().unwrap_or(0.0));
            };
            show(r);
            row.connect_value_notify(move |w| set_prefs(json!({ key.as_str(): w.value() })));
            (row.upcast(), Box::new(show))
        }
        "timeZone" => {
            let row = adw::ActionRow::builder().use_markup(false).title(label).activatable(true).build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let w = row.clone();
            let show = move |r: &Value| w.set_subtitle(text(r, "text"));
            show(r);
            let (d, ui) = (dialog.clone(), ui.clone());
            row.connect_activated(move |_| zone_page(&d, &ui));
            (row.upcast(), Box::new(show))
        }
        _ => return None,
    };
    row.set_sensitive(r["enabled"] != false);
    Some((row, show))
}

/// The switch for this device's times too, then exchange, UTC, Local, recent zones, and every zone with a search field.
fn zone_page(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    let page = adw::NavigationPage::builder().title(crate::w("timeZone")).build();
    let tb = adw::ToolbarView::new();
    tb.add_top_bar(&adw::HeaderBar::new());
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_top(6);
    let entry = gtk::SearchEntry::builder().placeholder_text(crate::w("searchZones")).build();
    let rows = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder().child(&rows).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let zones = ui.cmd(json!({"cmd": "timeZones"}));
    let mine = adw::SwitchRow::builder().use_markup(false).title(text(&zones, "also")).active(zones["showsLocal"] == true).build();
    let u = ui.clone();
    mine.connect_active_notify(move |_| u.run("showLocalTime", Value::Null));
    let own = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    own.append(&mine);
    b.append(&own);
    b.append(&gtk::Label::builder().label(crate::w("zonesNote")).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    b.append(&entry);
    b.append(&scroll);
    tb.set_content(Some(&b));
    page.set_child(Some(&tb));
    let show: Rc<dyn Fn(&str)> = {
        let (ui, rows, dialog) = (ui.clone(), rows.clone(), dialog.clone());
        Rc::new(move |q: &str| {
            rows.remove_all();
            for part in list(&ui.cmd(json!({"cmd": "timeZones", "query": q})), "sections") {
                if let Some(t) = part["title"].as_str() {
                    rows.append(&gtk::Label::builder().label(t).xalign(0.0).margin_start(12).margin_top(12).margin_bottom(6).css_classes(["heading", "dim-label"]).build());
                }
                for z in list(part, "rows") {
                    let id = text(z, "id").to_string();
                    let row = adw::ActionRow::builder().use_markup(false).title(text(z, "title")).activatable(true).build();
                    if z["on"] == true {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let (ui, dialog) = (ui.clone(), dialog.clone());
                    row.connect_activated(move |_| {
                        ui.run(&id, Value::Null);
                        dialog.pop_subpage();
                    });
                    rows.append(&row);
                }
            }
        })
    };
    show("");
    entry.connect_search_changed(move |e| show(&e.text()));
    dialog.push_subpage(&page);
}
