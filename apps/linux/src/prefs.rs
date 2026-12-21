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

/// Every chart (the active one and the grid's others) takes the same prefs.
pub fn apply_all(state: &Shared, v: &Value) {
    let mut st = state.borrow_mut();
    let st = &mut *st;
    st.s.apply_prefs(v);
    for c in &mut st.grid.cells {
        c.apply_prefs(v);
    }
}

/// prefs.json at start (and the appearance it sets).
pub fn load(state: &Shared) {
    // Custom themes first, so prefs naming one of them keep it.
    crate::themes::load();
    if let Some(v) = crate::user_read(path()).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        apply_all(state, &v);
    }
    // Debug hook: CHARTIZER_PREFS, a prefs object applied at start (CI screenshots; not saved).
    if let Some(v) = env("CHARTIZER_PREFS").and_then(|j| serde_json::from_str::<Value>(&j).ok()) {
        apply_all(state, &v);
    }
    crate::themes::demo_hook(state);
    apply_appearance(state);
}

/// prefs.json "indicator.defaults" (the saved default per indicator kind, "Save as My Default") into every chart;
/// none when the file has no such key. After a sync or an AI-control change of the file.
pub fn load_study_defaults(state: &Shared) {
    let v = crate::user_read(path()).and_then(|t| chartizer_core::prefs::parse_file(&t)).and_then(|mut m| m.remove("indicator.defaults")).unwrap_or(Value::Null);
    apply_all(state, &json!({"indicator.defaults": v}));
}

/// Writes the saved defaults a `saveStudyDefault` / `resetStudy` answer gives (null removes the key, as the Mac does)
/// and gives them to every chart, so new indicators there start from them too.
pub fn set_study_defaults(state: &Shared, defaults: &Value) {
    let mut m = crate::user_read(path()).and_then(|t| chartizer_core::prefs::parse_file(&t)).unwrap_or_default();
    if defaults.is_object() {
        m.insert("indicator.defaults".into(), defaults.clone());
    } else {
        m.remove("indicator.defaults");
    }
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(path(), chartizer_core::prefs::file_text(&m));
    apply_all(state, &json!({"indicator.defaults": defaults}));
    crate::undo::changed();
}

pub fn save(state: &Shared) {
    let d = config_dir();
    let _ = std::fs::create_dir_all(&d);
    let old = crate::user_read(path()).unwrap_or_default();
    crate::user_write(path(), state.borrow().s.prefs.merge_into(&old));
    crate::undo::changed();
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
    apply_appearance(state);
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

pub(crate) fn open_dialog(state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesDialog {
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title("Settings");
    fill(&dialog, state, ui);
    dialog.present(Some(&ui.window));
    dialog
}

pub(crate) fn fill(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    while let Some(p) = dialog.visible_page() {
        dialog.remove(&p);
    }
    let (p, choices) = {
        let mut st = state.borrow_mut();
        (st.s.command(&json!({"cmd":"prefs"})), st.s.command(&json!({"cmd":"choices"})))
    };
    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();

    // The Mac's sections, in its order: General, Appearance, Chart, Data sources, Sync, AI control.
    let general = adw::PreferencesPage::builder().title("General").name("general").icon_name("emblem-system-symbolic").build();
    let appearance = adw::PreferencesPage::builder().title("Appearance").name("appearance").icon_name("applications-graphics-symbolic").build();
    let chart = adw::PreferencesPage::builder().title("Chart").name("chart").icon_name("x-office-presentation-symbolic").build();
    let ai = adw::PreferencesPage::builder().title("AI Control").name("ai").icon_name("system-run-symbolic").build();
    let look = adw::PreferencesGroup::builder().description("Each light theme has a matching dark one. Match System follows the desktop's appearance.").build();
    let appearances: Vec<(String, String)> = choices["appearances"].as_array().into_iter().flatten().map(|a| (a[0].as_str().unwrap_or("").into(), a[1].as_str().unwrap_or("").into())).collect();
    let mode = combo("Appearance", &appearances, &s("appearance"));
    {
        let (state, ui, items) = (state.clone(), ui.clone(), appearances.clone());
        mode.connect_selected_notify(move |r| {
            if let Some((id, _)) = items.get(r.selected() as usize) {
                set(&state, &ui, json!({"appearance": id}));
            }
        });
    }
    look.add(&mode);
    for (key, dark, title) in [("lightTheme", false, "Light Theme"), ("darkTheme", true, "Dark Theme")] {
        let items: Vec<(String, String)> = choices["themes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["dark"].as_bool() == Some(dark))
            .map(|t| (t["id"].as_str().unwrap_or("").into(), t["name"].as_str().unwrap_or("").into()))
            .collect();
        let row = combo(title, &items, &s(key));
        let (state, ui) = (state.clone(), ui.clone());
        row.connect_selected_notify(move |r| {
            if let Some((id, _)) = items.get(r.selected() as usize) {
                set(&state, &ui, json!({ key: id }));
            }
        });
        look.add(&row);
    }
    appearance.add(&look);
    appearance.add(&crate::themes::group(dialog, state, ui));

    // Time: the chart's zone (search all zones), this device's time under it, empty bars on the right, extended hours
    // (bars, and the price line on daily and longer charts).
    let time = adw::PreferencesGroup::new();
    let zone = adw::ActionRow::builder().use_markup(false).title("Time Zone").subtitle(p["timeZoneTitle"].as_str().unwrap_or("")).activatable(true).build();
    zone.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (state, ui, d) = (state.clone(), ui.clone(), dialog.clone());
        zone.connect_activated(move |_| zone_page(&d, &state, &ui));
    }
    time.add(&zone);
    let local = adw::SwitchRow::builder().use_markup(false).title("Also Show My Time Zone").subtitle("Intraday charts, when it differs from the chart's").active(p["chart.showLocalTime"].as_bool().unwrap_or(true)).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        local.connect_active_notify(move |r| set(&state, &ui, json!({"chart.showLocalTime": r.is_active()})));
    }
    time.add(&local);
    let eth = adw::SwitchRow::builder().use_markup(false).title("Extended Hours").subtitle("Pre- and post-market bars on intraday stock charts").active(p["chart.eth"].as_bool().unwrap_or(true)).build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        eth.connect_active_notify(move |r| {
            set(&state, &ui, json!({"chart.eth": r.is_active()}));
            crate::load(&state, &ui);
        });
    }
    time.add(&eth);
    let events = adw::SwitchRow::builder().use_markup(false)
        .title("Earnings and Dividend Bubbles")
        .subtitle("The E and D bubbles along the bottom of the chart (also in the indicator picker)")
        .active(p["chart.events"].as_bool().unwrap_or(true))
        .build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        events.connect_active_notify(move |r| set(&state, &ui, json!({"chart.events": r.is_active()})));
    }
    time.add(&events);
    let ext_line = adw::SwitchRow::builder().use_markup(false)
        .title("Extended-Hours Price Line")
        .subtitle("Daily and longer charts: the pre-market / after-hours price as a dotted line with its own tag")
        .active(p["chart.extPriceLine"].as_bool().unwrap_or(true))
        .build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        ext_line.connect_active_notify(move |r| set(&state, &ui, json!({"chart.extPriceLine": r.is_active()})));
    }
    time.add(&ext_line);
    let margin = adw::SpinRow::with_range(0.0, 50.0, 1.0);
    margin.set_title("Right Margin");
    margin.set_subtitle("Empty bars after the last one");
    margin.set_value(p["chart.rightMargin"].as_f64().unwrap_or(6.0));
    {
        let (state, ui) = (state.clone(), ui.clone());
        margin.connect_value_notify(move |r| set(&state, &ui, json!({"chart.rightMargin": r.value()})));
    }
    time.add(&margin);
    chart.add(&time);

    // Watchlist: futures as "Corn · Dec 2026" under the ticker, and the tick flash.
    let wl = adw::PreferencesGroup::builder().description("Settings are saved on this computer, in the Chartizer folder of your configuration folder.").build();
    let futures = adw::SwitchRow::builder().use_markup(false)
        .title("Show Futures Names")
        .subtitle("The contract under the ticker, as “Corn · Dec 2026”")
        .active(p["watchlist.futuresNames"].as_bool().unwrap_or(true))
        .build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        futures.connect_active_notify(move |r| set(&state, &ui, json!({"watchlist.futuresNames": r.is_active()})));
    }
    wl.add(&futures);
    let flash = adw::SwitchRow::builder().use_markup(false)
        .title("Flash Price Changes")
        .subtitle("Tint a row green or red for a moment when its price ticks")
        .active(p["flashTicks"].as_bool().unwrap_or(true))
        .build();
    {
        let (state, ui) = (state.clone(), ui.clone());
        flash.connect_active_notify(move |r| set(&state, &ui, json!({"flashTicks": r.is_active()})));
    }
    wl.add(&flash);
    general.add(&wl);
    ai.add(&crate::control::settings_group());
    let reset = adw::PreferencesGroup::new();
    let btn = gtk::Button::builder().label("Reset to Defaults").halign(gtk::Align::Center).css_classes(["destructive-action", "pill"]).build();
    {
        let (state, ui, d) = (state.clone(), ui.clone(), dialog.clone());
        btn.connect_clicked(move |_| {
            let v = state.borrow_mut().s.command(&json!({"cmd":"resetPrefs"}));
            apply_all(&state, &v);
            // The saved indicator defaults go too (IndicatorDefaults.clearAll).
            set_study_defaults(&state, &Value::Null);
            crate::control::set_enabled(false);
            crate::sync::reset();
            crate::sources::reset();
            // The scale switches are chart settings: saved with chart.json.
            crate::settings::save(&state);
            set(&state, &ui, json!({}));
            let (d2, state, ui) = (d.clone(), state.clone(), ui.clone());
            glib::idle_add_local_once(move || fill(&d2, &state, &ui));
        });
    }
    reset.add(&btn);
    general.add(&reset);
    dialog.add(&general);
    dialog.add(&appearance);
    dialog.add(&chart);
    dialog.add(&crate::sources::page(dialog, state, ui));
    dialog.add(&crate::sync::page(dialog, state, ui));
    dialog.add(&ai);
}

/// Exchange, UTC, Local, recent zones, and every zone with a search field.
fn zone_page(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    let page = adw::NavigationPage::builder().title("Time Zone").build();
    let tb = adw::ToolbarView::new();
    tb.add_top_bar(&adw::HeaderBar::new());
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_top(6);
    let entry = gtk::SearchEntry::builder().placeholder_text("Search zones, cities or UTC+9").build();
    let list = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    b.append(&entry);
    b.append(&scroll);
    tb.set_content(Some(&b));
    page.set_child(Some(&tb));
    let refill: Rc<dyn Fn(&str)> = {
        let (state, ui, list, dialog) = (state.clone(), ui.clone(), list.clone(), dialog.clone());
        Rc::new(move |q: &str| {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let (choices, current) = {
                let mut st = state.borrow_mut();
                (st.s.command(&json!({"cmd":"choices","query": q})), st.s.prefs.time_zone.clone())
            };
            for z in choices["timeZones"].as_array().into_iter().flatten().take(400) {
                let id = z["id"].as_str().unwrap_or("").to_string();
                let row = adw::ActionRow::builder().use_markup(false).title(z["title"].as_str().unwrap_or("")).activatable(true).build();
                if id == current {
                    row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                }
                let (state, ui, dialog) = (state.clone(), ui.clone(), dialog.clone());
                row.connect_activated(move |_| {
                    set(&state, &ui, json!({"chart.timeZone": id}));
                    dialog.pop_subpage();
                    let (d2, state, ui) = (dialog.clone(), state.clone(), ui.clone());
                    glib::idle_add_local_once(move || fill(&d2, &state, &ui));
                });
                list.append(&row);
            }
        })
    };
    refill("");
    entry.connect_search_changed(move |e| refill(&e.text()));
    dialog.push_subpage(&page);
}
