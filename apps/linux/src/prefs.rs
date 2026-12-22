//! The Settings window (SettingsView): appearance and chart themes, time zone, right margin, extended hours,
//! the watchlist's futures names and tick flash, with "Reset to Defaults". Values live in the core (`Session::prefs`) and are saved to prefs.json.

use crate::{config_dir, env, Shared, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::rc::Rc;

fn path() -> std::path::PathBuf {
    config_dir().join("prefs.json")
}

/// Runs a prefs command on every chart of a window (the active one and the grid's others).
fn each(state: &Shared, cmd: &Value) {
    let mut st = state.borrow_mut();
    let st = &mut *st;
    st.s.command(cmd);
    for c in &mut st.grid.cells {
        c.command(cmd);
    }
}

/// Every chart of every window takes the same prefs (there is one prefs.json).
pub fn apply_all(state: &Shared, v: &Value) {
    let cmd = json!({"cmd": "applyPrefs", "prefs": v});
    each(state, &cmd);
    for (s, ui) in crate::windows::others(state) {
        each(&s, &cmd);
        // The magnet's button.
        if let Some(f) = ui.refresh_tools.borrow().as_ref() {
            f();
        }
        // Extended hours.
        crate::scale::refresh(&s, &ui);
        ui.area.queue_draw();
    }
}

/// prefs.json at start (and the appearance it sets).
pub fn load(state: &Shared) {
    // Custom themes first, so prefs naming one of them keep it.
    crate::themes::load();
    each(state, &json!({"cmd": "readPrefs", "text": text()}));
    // Debug hook: CHARTIZER_PREFS, a prefs object applied at start (CI screenshots; not saved).
    if let Some(v) = env("CHARTIZER_PREFS").and_then(|j| serde_json::from_str::<Value>(&j).ok()) {
        each(state, &json!({"cmd": "applyPrefs", "prefs": v}));
    }
    crate::themes::demo_hook(state);
    apply_appearance(state);
}

/// prefs.json was written by something else (a sync, a reset, an agent): every window takes it as it is now.
pub fn reread(state: &Shared, ui: &Rc<Ui>) {
    let cmd = json!({"cmd": "readPrefs", "text": text()});
    for (s, _) in crate::windows::all() {
        each(&s, &cmd);
    }
    crate::draw_tools::refresh_folded();
    show(state, ui);
}

/// prefs.json's text now.
pub fn text() -> String {
    crate::user_read(path()).unwrap_or_default()
}

/// One of its keys as the core reads it: the saved value, else the default.
pub fn value(key: &str) -> Value {
    chartizer_core::prefs::values(&text(), &[key])[key].take()
}

/// The saved default per indicator kind and the saved average set into every chart: after an AI-control
/// change of the file.
pub fn load_study_defaults(state: &Shared) {
    apply_all(state, &chartizer_core::prefs::values(&text(), &["indicator.defaults", "indicator.movingAverages"]));
}

/// `write_keys`, and every chart has them too: the saved moving-average set of `saveAveragesDefault` / `resetAverages`.
pub fn set_file_prefs(state: &Shared, prefs: &Value) {
    write_keys(prefs);
    apply_all(state, prefs);
}

/// Writes these keys over prefs.json (the core's `prefsEdit`; null removes one).
pub fn write_keys(prefs: &Value) {
    if prefs.is_object() {
        take_text(chartizer_ffi::call(&json!({"fn": "prefsEdit", "prefs": text(), "set": prefs}))["prefs"].as_str());
    }
}

/// Saves the file's new text, as an edit the person can undo.
pub fn take_text(t: Option<&str>) {
    let Some(t) = t else { return };
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(path(), t);
    crate::undo::changed();
}

/// Writes the saved defaults a `saveStudyDefault` / `resetStudy` answer gives (null removes the key, as the Mac does)
/// and gives them to every chart, so new indicators there start from them too.
pub fn set_study_defaults(state: &Shared, defaults: &Value) {
    set_file_prefs(state, &json!({"indicator.defaults": if defaults.is_object() { defaults.clone() } else { Value::Null }}));
}

/// Saves the prefs the charts hold.
pub fn save(state: &Shared) {
    let p = state.borrow().s.prefs.to_json();
    write_keys(&p);
}

/// Always light / dark, or the system's mode.
pub fn apply_appearance(state: &Shared) {
    if env("CHARTIZER_DARK").is_some() {
        return;
    }
    let scheme = match state.borrow().s.prefs.appearance.as_str() {
        "light" => adw::ColorScheme::ForceLight,
        "dark" => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
}

pub(crate) fn set(state: &Shared, ui: &Rc<Ui>, v: Value) {
    let z = v.get("chart.timeZone").cloned();
    apply_all(state, &v);
    if let Some(z) = z {
        // The zone picked goes first in the recent ones.
        let r = state.borrow_mut().s.command(&json!({"cmd":"applyPrefs","prefs":{"chart.timeZone": z}}));
        let recents = r["chart.timeZoneRecents"].clone();
        apply_all(state, &json!({"chart.timeZoneRecents": recents}));
    }
    save(state);
    show(state, ui);
}

/// The appearance, and every window drawn again with the prefs its charts hold.
fn show(state: &Shared, ui: &Rc<Ui>) {
    apply_appearance(state);
    for (s, u) in crate::windows::all() {
        crate::apply_theme(&mut s.borrow_mut());
        u.area.queue_draw();
        if !Rc::ptr_eq(&s, state) {
            refresh_dependents(&s, &u);
        }
    }
    refresh_dependents(state, ui);
}

/// What shows prefs outside the chart: watchlist names, the stream's flash switch, timeframe chips, ETH toggle.
pub(crate) fn refresh_dependents(state: &Shared, ui: &Rc<Ui>) {
    crate::fill_list(state, ui);
    crate::lists::sync_flash(state, ui);
    crate::timeframes::refresh(state, ui);
    crate::scale::refresh(state, ui);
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
pub fn open(state: &Shared, ui: &Rc<Ui>) {
    open_dialog(state, ui);
}

/// Settings at the chart's time zone picker (the corner button under the price axis).
pub fn open_zone(state: &Shared, ui: &Rc<Ui>) {
    let dialog = open_dialog(state, ui);
    dialog.set_visible_page_name("chart");
    zone_page(&dialog, state, ui);
}

thread_local! {
    /// The Settings window while it is open: there is one, whichever chart it was opened from.
    static OPEN: std::cell::RefCell<Option<adw::PreferencesDialog>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn opened() -> Option<adw::PreferencesDialog> {
    OPEN.with_borrow(Clone::clone)
}

/// The Settings window, brought to the front when it is open already.
pub(crate) fn open_dialog(state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesDialog {
    if let Some(d) = opened() {
        if let Some(w) = d.root().and_downcast::<gtk::Window>() {
            w.present();
        }
        return d;
    }
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title(crate::w("settings"));
    fill(&dialog, state, ui);
    OPEN.set(Some(dialog.clone()));
    dialog.connect_closed(|_| {
        OPEN.take();
    });
    dialog.present(Some(&ui.window));
    dialog
}

/// The pages read again, once the control that asked is done, on the page shown.
fn refill(d: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    let (d, state, ui) = (d.clone(), state.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        let page = d.visible_page_name();
        fill(&d, &state, &ui);
        if let Some(n) = page {
            d.set_visible_page_name(&n);
        }
    });
}

pub(crate) fn fill(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    while let Some(p) = dialog.visible_page() {
        dialog.remove(&p);
    }
    let p = state.borrow_mut().s.command(&json!({"cmd":"prefs"}));
    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();

    // The Mac's sections and the rows of its General, Appearance and Chart pages, from the core (settings_ui.rs).
    let core = chartizer_ffi::call(&json!({"fn": "settingsUi", "platform": "linux", "prefs": {"appearance": s("appearance")}}));
    let title = |id: &str| {
        core["sections"].as_array().into_iter().flatten().find(|x| x["id"] == id).and_then(|x| x["title"].as_str()).unwrap_or(id).to_string()
    };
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
        for r in def["rows"].as_array().into_iter().flatten() {
            group.add(&core_row(r, &p, dialog, state, ui));
        }
        page.add(&group);
    }
    appearance.add(&crate::themes::group(dialog, state, ui));
    ai.add(&crate::control::settings_group());
    let reset = adw::PreferencesGroup::new();
    let btn = gtk::Button::builder().label(crate::w("resetToDefaultsMore")).halign(gtk::Align::Center).css_classes(["destructive-action", "pill"]).build();
    {
        let (state, ui, d) = (state.clone(), ui.clone(), dialog.clone());
        let confirm = core["reset"].clone();
        btn.connect_clicked(move |_| {
            let (parent, d, state, ui) = (d.clone(), d.clone(), state.clone(), ui.clone());
            let q = adw::AlertDialog::builder().heading(confirm["title"].as_str().unwrap_or("")).body(confirm["message"].as_str().unwrap_or("")).build();
            q.add_responses(&[("cancel", crate::w("cancel")), ("ok", confirm["button"].as_str().unwrap_or_default())]);
            q.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
            q.set_close_response("cancel");
            q.connect_response(None, move |_, r| if r == "ok" { reset_all(&d, &state, &ui) });
            q.present(Some(&parent));
        });
    }
    reset.add(&btn);
    general.add(&reset);
    for s in core["sections"].as_array().into_iter().flatten() {
        match s["id"].as_str().unwrap_or("") {
            "general" => dialog.add(&general),
            "appearance" => dialog.add(&appearance),
            "chart" => dialog.add(&chart),
            "data" => dialog.add(&crate::sources::page(dialog, state, ui)),
            "sync" => dialog.add(&crate::sync::page(dialog, state, ui)),
            _ => dialog.add(&ai),
        }
    }
}

/// Reset to Defaults, once the person said yes.
fn reset_all(d: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    crate::control::run_session(state, ui, json!({"command": "reset_settings"}), false);
    crate::control::set_enabled(false);
    let _ = crate::grid::run(state, ui, json!({"op": "defaults"}));
    crate::zoom::forget();
    crate::lists::save_width(None);
    let (d, state, ui) = (d.clone(), state.clone(), ui.clone());
    glib::idle_add_local_once(move || fill(&d, &state, &ui));
}

/// One of the core's rows (settings_ui.rs) as a libadwaita row bound to its prefs key; the help is the subtitle.
fn core_row(r: &Value, p: &Value, dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) -> gtk::Widget {
    let key = r["key"].as_str().unwrap_or("").to_string();
    let label = r["label"].as_str().unwrap_or("");
    let help = r["help"].as_str().unwrap_or("");
    let (state, ui) = (state.clone(), ui.clone());
    match r["kind"].as_str().unwrap_or("") {
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(help).active(p[&key].as_bool().unwrap_or(true)).build();
            row.connect_active_notify(move |w| set(&state, &ui, json!({ key.as_str(): w.is_active() })));
            row.upcast()
        }
        "choice" => {
            let items: Vec<(String, String)> =
                r["choices"].as_array().into_iter().flatten().map(|c| (c[0].as_str().unwrap_or("").into(), c[1].as_str().unwrap_or("").into())).collect();
            let refills = r["refills"] == true;
            let row = combo(label, &items, p[&key].as_str().unwrap_or(""));
            row.set_sensitive(r["enabled"] != false);
            let d = dialog.clone();
            row.connect_selected_notify(move |w| {
                if let Some((id, _)) = items.get(w.selected() as usize) {
                    if p_str(&state, &key) == *id {
                        return;
                    }
                    set(&state, &ui, json!({ key.as_str(): id }));
                    // The appearance rules out one theme row or the other: the rows read again.
                    if refills {
                        refill(&d, &state, &ui);
                    }
                }
            });
            row.upcast()
        }
        "stepper" => {
            let row = adw::SpinRow::with_range(r["min"].as_f64().unwrap_or(0.0), r["max"].as_f64().unwrap_or(50.0), 1.0);
            // "Right Margin: 6 bars", the core's text, as on the Mac.
            let text = |r: &Value, v: f64| chartizer_core::settings_ui::stepper_label(r, v as i64);
            row.set_subtitle(help);
            row.set_value(p[&key].as_f64().unwrap_or(6.0));
            row.set_title(&text(r, row.value()));
            let r = r.clone();
            row.connect_value_notify(move |w| w.set_title(&text(&r, w.value())));
            row.connect_value_notify(move |w| set(&state, &ui, json!({ key.as_str(): w.value() })));
            row.upcast()
        }
        "timeZone" => {
            let row = adw::ActionRow::builder().use_markup(false).title(label).subtitle(p["timeZoneTitle"].as_str().unwrap_or("")).activatable(true).build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let d = dialog.clone();
            row.connect_activated(move |_| zone_page(&d, &state, &ui));
            row.upcast()
        }
        _ => gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(),
    }
}

/// A string pref's current value in the session.
fn p_str(state: &Shared, key: &str) -> String {
    state.borrow_mut().s.command(&json!({"cmd":"prefs"}))[key].as_str().unwrap_or("").to_string()
}

/// The switch for this device's times too, then exchange, UTC, Local, recent zones, and every zone with a search field.
fn zone_page(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    let page = adw::NavigationPage::builder().title(crate::w("timeZone")).build();
    let tb = adw::ToolbarView::new();
    tb.add_top_bar(&adw::HeaderBar::new());
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_top(6);
    let entry = gtk::SearchEntry::builder().placeholder_text(crate::w("searchZones")).build();
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let mine = adw::SwitchRow::builder().use_markup(false).title(chartizer_core::timezones::also_mine()).active(state.borrow().s.prefs.show_local_time).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        mine.connect_active_notify(move |r| set(&state, &ui, json!({"chart.showLocalTime": r.is_active()})));
    }
    let own = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    own.append(&mine);
    b.append(&own);
    b.append(&gtk::Label::builder().label(crate::w("zonesNote")).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    b.append(&entry);
    b.append(&scroll);
    tb.set_content(Some(&b));
    page.set_child(Some(&tb));
    let show: Rc<dyn Fn(&str)> = {
        let (state, ui, list, dialog) = (state.clone(), ui.clone(), list.clone(), dialog.clone());
        Rc::new(move |q: &str| {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let (choices, current) = {
                let mut st = state.borrow_mut();
                (st.s.command(&json!({"cmd":"choices","query": q})), st.s.prefs.time_zone.clone())
            };
            for part in choices["timeZones"].as_array().into_iter().flatten() {
                if let Some(t) = part["title"].as_str() {
                    list.append(&gtk::Label::builder().label(t).xalign(0.0).margin_start(12).margin_top(12).margin_bottom(6).css_classes(["heading", "dim-label"]).build());
                }
                for z in part["rows"].as_array().into_iter().flatten() {
                    let id = z["id"].as_str().unwrap_or("").to_string();
                    let row = adw::ActionRow::builder().use_markup(false).title(z["title"].as_str().unwrap_or("")).activatable(true).build();
                    if id == current {
                        row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                    }
                    let (state, ui, dialog) = (state.clone(), ui.clone(), dialog.clone());
                    row.connect_activated(move |_| {
                        set(&state, &ui, json!({"chart.timeZone": id}));
                        dialog.pop_subpage();
                    });
                    list.append(&row);
                }
            }
        })
    };
    show("");
    entry.connect_search_changed(move |e| show(&e.text()));
    {
        let (d, state, ui) = (dialog.clone(), state.clone(), ui.clone());
        page.connect_hidden(move |_| refill(&d, &state, &ui));
    }
    dialog.push_subpage(&page);
}
