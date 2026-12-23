//! The Settings window: the core's sections and rows (settings_ui.rs), the themes, data sources, sync and AI control
//! pages, with "Reset to Defaults". Each choice is a key of prefs.json (app::set_prefs); every window follows.

use crate::app::{pref, set_prefs};
use crate::widgets::{list, text};
use crate::{env, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::rc::Rc;

/// Always light / dark, or the system's mode.
pub fn appearance() {
    if env("CHARTIZER_DARK").is_some() {
        return;
    }
    adw::StyleManager::default().set_color_scheme(match pref("appearance").as_str() {
        Some("light") => adw::ColorScheme::ForceLight,
        Some("dark") => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    });
}

fn combo(title: &str, items: &[(String, String)], current: &str) -> adw::ComboRow {
    let names: Vec<&str> = items.iter().map(|(_, n)| n.as_str()).collect();
    let row = adw::ComboRow::builder().use_markup(false).title(title).model(&gtk::StringList::new(&names)).build();
    if let Some(i) = items.iter().position(|(id, _)| id == current) {
        row.set_selected(i as u32);
    }
    row
}

/// Opens the Settings window.
pub fn open(ui: &Rc<Ui>) {
    open_dialog(ui);
}

/// Settings at the chart's time zone picker (the corner button under the price axis).
pub fn open_zone(ui: &Rc<Ui>) {
    let dialog = open_dialog(ui);
    dialog.set_visible_page_name("chart");
    zone_page(&dialog, ui);
}

thread_local! {
    /// The Settings window while it is open: there is one, whichever chart it was opened from.
    static OPEN: std::cell::RefCell<Option<adw::PreferencesDialog>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn opened() -> Option<adw::PreferencesDialog> {
    OPEN.with_borrow(Clone::clone)
}

/// The Settings window, brought to the front when it is open already.
pub(crate) fn open_dialog(ui: &Rc<Ui>) -> adw::PreferencesDialog {
    if let Some(d) = opened() {
        if let Some(w) = d.root().and_downcast::<gtk::Window>() {
            w.present();
        }
        return d;
    }
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title(crate::w("settings"));
    fill(&dialog, ui);
    OPEN.set(Some(dialog.clone()));
    dialog.connect_closed(|_| {
        OPEN.take();
    });
    dialog.present(Some(&ui.window));
    dialog
}

/// The pages read again, once the control that asked is done, on the page shown.
fn refill(d: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    let (d, ui) = (d.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        let page = d.visible_page_name();
        fill(&d, &ui);
        if let Some(n) = page {
            d.set_visible_page_name(&n);
        }
    });
}

pub(crate) fn fill(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    while let Some(p) = dialog.visible_page() {
        dialog.remove(&p);
    }
    let p = ui.cmd(json!({"cmd":"prefs"}));

    // The Mac's sections and the rows of its General, Appearance and Chart pages, from the core (settings_ui.rs).
    let core = chartizer_ffi::call(&json!({"fn": "settingsUi", "platform": "linux"}));
    let title = |id: &str| list(&core, "sections").find(|x| x["id"] == id).map_or(id, |x| text(x, "title")).to_string();
    let page_of = |id: &str, icon: &str| adw::PreferencesPage::builder().title(title(id)).name(id).icon_name(icon).build();
    let general = page_of("general", "emblem-system-symbolic");
    let appearance = page_of("appearance", "applications-graphics-symbolic");
    let chart = page_of("chart", "x-office-presentation-symbolic");
    let ai = page_of("ai", "system-run-symbolic");
    for (id, page) in [("general", &general), ("appearance", &appearance), ("chart", &chart)] {
        let def = &core["pages"][id];
        let group = adw::PreferencesGroup::new();
        if let Some(f) = def["footer"].as_str() {
            group.set_description(Some(f));
        }
        for r in list(def, "rows") {
            group.add(&core_row(r, &p, dialog, ui));
        }
        page.add(&group);
    }
    appearance.add(&crate::themes::group(dialog, ui));
    ai.add(&crate::control::settings_group());
    let reset = adw::PreferencesGroup::new();
    let btn = gtk::Button::builder().label(crate::w("resetToDefaultsMore")).halign(gtk::Align::Center).css_classes(["destructive-action", "pill"]).build();
    {
        let (ui, d) = (ui.clone(), dialog.clone());
        let confirm = core["reset"].clone();
        btn.connect_clicked(move |_| {
            let (d2, ui) = (d.clone(), ui.clone());
            crate::lists::ask_confirm(&d, &confirm, move || reset_all(&d2, &ui));
        });
    }
    reset.add(&btn);
    general.add(&reset);
    for s in list(&core, "sections") {
        match text(s, "id") {
            "general" => dialog.add(&general),
            "appearance" => dialog.add(&appearance),
            "chart" => dialog.add(&chart),
            "data" => dialog.add(&crate::sources::page(ui)),
            "sync" => dialog.add(&crate::sync::page(ui)),
            _ => dialog.add(&ai),
        }
    }
}

/// Reset to Defaults, once the person said yes.
fn reset_all(d: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    ui.here(json!({"fn": "reset"}));
    crate::control::set_enabled(false);
    for u in crate::windows::all() {
        crate::lists::fit_width(&u.split, None);
    }
    refill(d, ui);
}

/// One of the core's rows (settings_ui.rs) as a libadwaita row bound to its prefs key; the help is the subtitle.
fn core_row(r: &Value, p: &Value, dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> gtk::Widget {
    let (key, label, help) = (text(r, "key").to_string(), text(r, "label"), text(r, "help"));
    let ui = ui.clone();
    match text(r, "kind") {
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(help).active(p[&key] == true).build();
            row.connect_active_notify(move |w| set_prefs(json!({ key.as_str(): w.is_active() })));
            row.upcast()
        }
        "choice" => {
            let items: Vec<(String, String)> = list(r, "choices").map(|c| (c[0].as_str().unwrap_or("").into(), c[1].as_str().unwrap_or("").into())).collect();
            let refills = r["refills"] == true;
            let row = combo(label, &items, text(p, &key));
            row.set_sensitive(r["enabled"] != false);
            let d = dialog.clone();
            row.connect_selected_notify(move |w| {
                if let Some((id, _)) = items.get(w.selected() as usize) {
                    if ui.cmd(json!({"cmd": "prefs"}))[&key] == id.as_str() {
                        return;
                    }
                    set_prefs(json!({ key.as_str(): id }));
                    // The appearance rules out one theme row or the other: the rows read again.
                    if refills {
                        refill(&d, &ui);
                    }
                }
            });
            row.upcast()
        }
        "stepper" => {
            let row = adw::SpinRow::with_range(r["min"].as_f64().unwrap_or(0.0), r["max"].as_f64().unwrap_or(0.0), 1.0);
            // "Right Margin: 6 bars", the core's text, as on the Mac.
            let title = |r: &Value, v: f64| chartizer_core::settings_ui::stepper_label(r, v as i64);
            row.set_subtitle(help);
            row.set_value(p[&key].as_f64().unwrap_or(0.0));
            row.set_title(&title(r, row.value()));
            let r = r.clone();
            row.connect_value_notify(move |w| w.set_title(&title(&r, w.value())));
            row.connect_value_notify(move |w| set_prefs(json!({ key.as_str(): w.value() })));
            row.upcast()
        }
        "timeZone" => {
            let row = adw::ActionRow::builder().use_markup(false).title(label).subtitle(text(p, "timeZoneTitle")).activatable(true).build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let d = dialog.clone();
            row.connect_activated(move |_| zone_page(&d, &ui));
            row.upcast()
        }
        _ => gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(),
    }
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
    let mine = adw::SwitchRow::builder().use_markup(false).title(chartizer_core::timezones::also_mine()).active(pref("chart.showLocalTime") == true).build();
    mine.connect_active_notify(|r| set_prefs(json!({"chart.showLocalTime": r.is_active()})));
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
            let (choices, current) = (ui.cmd(json!({"cmd": "choices", "query": q})), pref("chart.timeZone"));
            for part in list(&choices, "timeZones") {
                if let Some(t) = part["title"].as_str() {
                    rows.append(&gtk::Label::builder().label(t).xalign(0.0).margin_start(12).margin_top(12).margin_bottom(6).css_classes(["heading", "dim-label"]).build());
                }
                for z in list(part, "rows") {
                    let id = text(z, "id").to_string();
                    let row = adw::ActionRow::builder().use_markup(false).title(text(z, "title")).activatable(true).build();
                    if current == id.as_str() {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let dialog = dialog.clone();
                    row.connect_activated(move |_| {
                        set_prefs(json!({"chart.timeZone": id}));
                        dialog.pop_subpage();
                    });
                    rows.append(&row);
                }
            }
        })
    };
    show("");
    entry.connect_search_changed(move |e| show(&e.text()));
    {
        let (d, ui) = (dialog.clone(), ui.clone());
        page.connect_hidden(move |_| refill(&d, &ui));
    }
    dialog.push_subpage(&page);
}
