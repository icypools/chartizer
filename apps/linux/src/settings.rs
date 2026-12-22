//! Indicator settings and the moving-average editor: an adw preferences dialog with a page for each. Edits go through
//! the core's `Session::command` and are saved to chart.json (the Swift app's Study / MovingAverage shapes).

use crate::{config_dir, w, Shared, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

pub fn load(state: &Shared) {
    if let Some(v) = crate::user_read(config_dir().join("chart.json")).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        state.borrow_mut().s.apply_settings(&v);
    }
}

/// The chart's settings, saved: with its window, and the first window's in chart.json too.
pub fn save(state: &Shared) {
    if crate::windows::number(state) == 1 {
        let d = config_dir();
        let _ = std::fs::create_dir_all(&d);
        // Written over the old file: keys another device synced (the Mac's settings.json) are kept.
        let old = crate::user_read(d.join("chart.json")).unwrap_or_default();
        crate::user_write(d.join("chart.json"), chartizer_core::sync::overlay(&old, &state.borrow().s.settings_json()));
    }
    crate::grid::save_windows();
    crate::undo::changed();
}

fn cmd(state: &Shared, ui: &Rc<Ui>, v: Value) -> Value {
    cmd_then(state, ui, v, || ())
}

/// A command; `loaded` runs once the chart has the data the change needs.
fn cmd_then(state: &Shared, ui: &Rc<Ui>, v: Value, loaded: impl Fn() + 'static) -> Value {
    let out = state.borrow_mut().s.command(&v);
    save(state);
    // A profile's period or net volume's venues may need data the chart doesn't have yet.
    let active = state.borrow().grid.active;
    crate::load::chart_then(state, ui, active, "extras", loaded);
    ui.area.queue_draw();
    out
}

pub(crate) fn rgba(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(&hex[..7.min(hex.len())]).unwrap_or(gdk::RGBA::BLACK)
}

pub(crate) fn hex(c: &gdk::RGBA) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", b(c.red()), b(c.green()), b(c.blue()))
}

pub(crate) fn color_button(hex_value: &str, changed: impl Fn(String) + 'static) -> gtk::ColorDialogButton {
    let b = gtk::ColorDialogButton::builder().dialog(&gtk::ColorDialog::builder().with_alpha(false).build()).rgba(&rgba(hex_value)).valign(gtk::Align::Center).halign(gtk::Align::Start).build();
    b.connect_rgba_notify(move |b| changed(hex(&b.rgba())));
    b
}

/// The dialog, opened on `page` ("studies" or "averages"), or for one legend line only ("st:<id>", "ma").
pub fn open(state: &Shared, ui: &Rc<Ui>, page: &str) {
    let dialog = adw::PreferencesDialog::builder().title(crate::w("chartSettings")).search_enabled(false).build();
    let studies = adw::PreferencesPage::builder().title(crate::w("indicators")).icon_name("emblem-system-symbolic").name("studies").build();
    let averages = adw::PreferencesPage::builder().title(crate::w("movingAverages")).icon_name("view-list-symbolic").name("averages").build();
    let only = page.strip_prefix("st:");
    if let Some(id) = only {
        dialog.set_title(state.borrow().s.studies.iter().find(|r| r.id == id).map(|r| r.study.kind.name()).unwrap_or(crate::w("indicators")));
    } else if page == "ma" {
        dialog.set_title(crate::w("movingAverages"));
    }
    if page != "ma" {
        dialog.add(&studies);
        fill_studies_into(state, ui, &studies, &Rc::new(Default::default()), only);
    }
    if only.is_none() {
        dialog.add(&averages);
        fill_averages(state, ui, &averages);
    }
    if only.is_none() && page != "ma" {
        dialog.set_visible_page_name(page);
    }
    dialog.present(Some(&ui.window));
}

type Groups = Rc<std::cell::RefCell<Vec<adw::PreferencesGroup>>>;

fn clear(page: &adw::PreferencesPage, groups: &mut Vec<adw::PreferencesGroup>) {
    for g in groups.drain(..) {
        page.remove(&g);
    }
}

/// The indicators' groups; with `only` (an id), that indicator's alone, and the dialog closes once it's removed.
fn fill_studies_into(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups, only: Option<&str>) {
    let (page, groups) = (page.clone(), groups.clone());
    let only = only.map(str::to_string);
        clear(&page, &mut groups.borrow_mut());
        let list = state.borrow_mut().s.command(&json!({"cmd":"studies"}));
        let items: Vec<Value> = list.as_array().into_iter().flatten().filter(|s| only.as_deref().is_none_or(|id| s["id"] == id)).cloned().collect();
        // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
        let builtins: Vec<Value> = state.borrow().s.builtins_json().as_array().cloned().unwrap_or_default().into_iter().filter(|b| b["on"] == true && only.is_none()).collect();
        for b in &builtins {
            let key = b["key"].as_str().unwrap_or_default().to_string();
            let g = adw::PreferencesGroup::builder()
                .title(crate::esc(b["title"].as_str().unwrap_or_default()))
                .description(b["detail"].as_str().unwrap_or_default())
                .build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text(w("removeIndicator")).build();
            g.set_header_suffix(Some(&remove));
            let shown = adw::SwitchRow::builder().use_markup(false).title(w("shown")).active(b["hidden"] != true).build();
            {
                let (state, ui, key) = (state.clone(), ui.clone(), key.clone());
                shown.connect_active_notify(move |_| crate::series::run(&state, &ui, "toggleHidden", &key));
            }
            g.add(&shown);
            {
                let only = only.clone();
                let (state, ui, key, page2, groups2) = (state.clone(), ui.clone(), key.clone(), page.clone(), groups.clone());
                remove.connect_clicked(move |_| {
                    crate::series::run(&state, &ui, &format!("remove:{key}"), "");
                    let (state, ui, page, groups, only) = (state.clone(), ui.clone(), page2.clone(), groups2.clone(), only.clone());
                    glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups, only.as_deref()));
                });
            }
            page.add(&g);
            groups.borrow_mut().push(g);
        }
        if items.is_empty() && only.is_some() {
            if let Some(d) = page.ancestor(adw::PreferencesDialog::static_type()).and_downcast::<adw::PreferencesDialog>() {
                d.close();
            }
        } else if items.is_empty() && builtins.is_empty() {
            let g = adw::PreferencesGroup::builder().description(w("noIndicators")).build();
            page.add(&g);
            groups.borrow_mut().push(g);
        }
        for st in items {
            let id = st["id"].as_str().unwrap_or_default().to_string();
            // The core's page (study_ui.rs): sections and rows in the Mac's order and words.
            let pg = state.borrow_mut().s.command(&json!({"cmd": "studyPage", "id": id}));
            if pg["waits"] == true {
                again_when_loaded(state, &page, &id, {
                    let (state, ui, page, groups, only) = (state.clone(), ui.clone(), page.clone(), groups.clone(), only.clone());
                    move || fill_studies_into(&state, &ui, &page, &groups, only.as_deref())
                });
            }
            let g = adw::PreferencesGroup::builder().title(crate::esc(pg["title"].as_str().unwrap_or_default()))
                .description(pg["footer"].as_str().unwrap_or_default()).build();
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            // "Save as My Default", and Reset to my default / to the shipped default (DefaultButtons on the Mac).
            let d = &pg["defaults"];
            let save_default = gtk::Button::builder().label(d["save"].as_str().unwrap_or_default()).css_classes(["flat"]).tooltip_text(d["saveHelp"].as_str().unwrap_or_default()).build();
            let to_mine = gtk::Button::builder().label(d["mineTitle"].as_str().unwrap_or_default()).css_classes(["flat"]).visible(d["mine"].is_string()).build();
            let to_shipped = gtk::Button::builder().label(d["shipped"].as_str().unwrap_or_default()).css_classes(["flat"]).build();
            let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
            menu.append(&to_mine);
            menu.append(&to_shipped);
            let popover = gtk::Popover::builder().child(&menu).build();
            let reset = gtk::MenuButton::builder().label(d["reset"].as_str().unwrap_or_default()).css_classes(["flat"]).tooltip_text(d["resetHelp"].as_str().unwrap_or_default()).popover(&popover).build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text(pg["remove"].as_str().unwrap_or_default()).build();
            actions.append(&save_default);
            actions.append(&reset);
            actions.append(&remove);
            g.set_header_suffix(Some(&actions));
            page.add(&g);
            groups.borrow_mut().push(g.clone());
            for (k, sec) in pg["sections"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                // The first section shares the indicator's group (its title and buttons); the others get their own.
                let sg = if k == 0 { g.clone() } else {
                    let sg = adw::PreferencesGroup::builder().title(sec["title"].as_str().unwrap_or_default()).build();
                    page.add(&sg);
                    groups.borrow_mut().push(sg.clone());
                    sg
                };
                for r in sec["rows"].as_array().cloned().unwrap_or_default() {
                    let (state2, ui2, page2, groups2, only2) = (state.clone(), ui.clone(), page.clone(), groups.clone(), only.clone());
                    page_row(state, ui, &id, &r, &sg, Rc::new(move || {
                        let (state, ui, page, groups, only) = (state2.clone(), ui2.clone(), page2.clone(), groups2.clone(), only2.clone());
                        glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups, only.as_deref()));
                    }));
                }
            }
            {
                let (state, ui, id) = (state.clone(), ui.clone(), id.clone());
                let (to_mine2, saved) = (to_mine.clone(), d["saved"].as_str().unwrap_or_default().to_string());
                save_default.connect_clicked(move |b| {
                    let r = state.borrow_mut().s.command(&json!({"cmd":"saveStudyDefault","id":id}));
                    crate::prefs::set_study_defaults(&state, &r["defaults"]);
                    b.set_label(&saved);
                    to_mine2.set_visible(true);
                    ui.area.queue_draw();
                });
            }
            for (button, to) in [(&to_mine, "mine"), (&to_shipped, "shipped")] {
                let only = only.clone();
                let (state, ui, id, page2, groups2, popover) = (state.clone(), ui.clone(), id.clone(), page.clone(), groups.clone(), popover.clone());
                button.connect_clicked(move |_| {
                    popover.popdown();
                    let r = cmd(&state, &ui, json!({"cmd":"resetStudy","id":id,"to":to}));
                    crate::prefs::set_study_defaults(&state, &r["defaults"]);
                    let (state, ui, page, groups, only) = (state.clone(), ui.clone(), page2.clone(), groups2.clone(), only.clone());
                    glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups, only.as_deref()));
                });
            }
            {
                let only = only.clone();
                let (state, ui, id, page2, groups2) = (state.clone(), ui.clone(), id.clone(), page.clone(), groups.clone());
                remove.connect_clicked(move |_| {
                    crate::series::run(&state, &ui, &format!("remove:st:{id}"), "");
                    {
                        let (state, ui, page, groups, only) = (state.clone(), ui.clone(), page2.clone(), groups2.clone(), only.clone());
                        glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups, only.as_deref()));
                    }
                });
            }
        }
}

/// Runs `refill` once the data the indicator's page waits for has come, while the page is open.
fn again_when_loaded(state: &Shared, page: &adw::PreferencesPage, id: &str, refill: impl Fn() + 'static) {
    let (state, page, id) = (state.clone(), page.downgrade(), id.to_string());
    glib::timeout_add_seconds_local(1, move || {
        if page.upgrade().is_none_or(|p| p.root().is_none()) {
            return glib::ControlFlow::Break;
        }
        if state.borrow_mut().s.command(&json!({"cmd": "studyPage", "id": id}))["waits"] == true {
            return glib::ControlFlow::Continue;
        }
        refill();
        glib::ControlFlow::Break
    });
}

/// One row of the core's page with GNOME's controls; an edit goes back as the core's `studyEdit`. `refill` draws the
/// page again, for a row others come and go with, or whose notes follow the data it loads.
fn page_row(state: &Shared, ui: &Rc<Ui>, id: &str, r: &Value, g: &adw::PreferencesGroup, refill: Rc<dyn Fn()>) {
    let send = {
        let (state, ui, id, row) = (state.clone(), ui.clone(), id.to_string(), r["id"].as_str().unwrap_or_default().to_string());
        let (redraw, loads) = (r["redraw"] == true, r["loads"] == true);
        Rc::new(move |value: Value, field: Option<&str>| {
            let refill2 = refill.clone();
            let page = cmd_then(&state, &ui, json!({"cmd": "studyEdit", "id": id, "row": row, "value": value, "field": field}), move || if loads { refill2() });
            if redraw {
                refill();
            }
            page
        })
    };
    let label = r["label"].as_str().unwrap_or_default();
    let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
    match r["kind"].as_str().unwrap_or_default() {
        "number" | "percent" | "stepper" => {
            let adj = gtk::Adjustment::new(f("value"), f("min"), f("max"), r["step"].as_f64().unwrap_or(1.0), 10.0, 0.0);
            let row = adw::SpinRow::builder().use_markup(false).title(label).adjustment(&adj).digits(r["digits"].as_u64().unwrap_or(0) as u32).build();
            if let Some(h) = r["hint"].as_str() {
                row.set_subtitle(h);
            }
            // "Default 14" comes and goes with the number.
            let id = r["id"].clone();
            row.connect_value_notify(move |x| {
                let page = send(json!(x.value()), None);
                let mut rows = page["sections"].as_array().into_iter().flatten().flat_map(|s| s["rows"].as_array().into_iter().flatten());
                x.set_subtitle(rows.find(|r| r["id"] == id).and_then(|r| r["hint"].as_str()).unwrap_or(""));
            });
            g.add(&row);
        }
        "choice" => g.add(&choice_row(label, &r["options"], &r["value"], move |v| {
            send(v, None);
        })),
        "line" => {
            let debug = std::env::var("CHARTIZER_POPUP").is_ok();
            let row = adw::ExpanderRow::builder().use_markup(false).title(label).show_enable_switch(true).enable_expansion(r["shown"] != false).build();
            {
                let send = send.clone();
                row.connect_enable_expansion_notify(move |x| {
                    send(json!(x.enables_expansion()), Some("shown"));
                });
            }
            let color = adw::ActionRow::builder().use_markup(false).title(w("color")).build();
            {
                let send = send.clone();
                color.add_suffix(&color_button(r["color"].as_str().unwrap_or("#2962FF"), move |c| {
                    send(json!(c), Some("color"));
                }));
            }
            row.add_row(&color);
            if r["sized"] != false {
                let width = adw::SpinRow::builder().use_markup(false).title(w("width")).digits(1)
                    .adjustment(&gtk::Adjustment::new(f("width"), f("minWidth"), f("maxWidth"), f("widthStep"), 1.0, 0.0)).build();
                let send = send.clone();
                width.connect_value_notify(move |x| {
                    send(json!(x.value()), Some("width"));
                });
                row.add_row(&width);
            }
            if r["dashable"] == true {
                let dashed = adw::SwitchRow::builder().use_markup(false).title(w("dashed")).active(r["dashed"] == true).build();
                let send = send.clone();
                dashed.connect_active_notify(move |x| {
                    send(json!(x.is_active()), Some("dashed"));
                });
                row.add_row(&dashed);
            }
            row.set_expanded(debug && g.first_child().is_none());
            g.add(&row);
        }
        "levels" => {
            let row = adw::EntryRow::builder().use_markup(false).title(label).text(r["text"].as_str().unwrap_or_default()).show_apply_button(true)
                .tooltip_text(r["help"].as_str().unwrap_or_default()).build();
            let shown = gtk::Switch::builder().active(r["shown"] != false).valign(gtk::Align::Center).build();
            {
                let send = send.clone();
                shown.connect_active_notify(move |x| {
                    send(json!(x.is_active()), None);
                });
            }
            row.add_suffix(&shown);
            row.connect_apply(move |x| {
                send(json!(x.text().to_string()), None);
            });
            g.add(&row);
        }
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(r["detail"].as_str().unwrap_or_default()).active(r["value"] == true).build();
            row.connect_active_notify(move |x| {
                send(json!(x.is_active()), None);
            });
            g.add(&row);
        }
        "toggles" => {
            for it in r["items"].as_array().into_iter().flatten() {
                let row = adw::SwitchRow::builder().use_markup(false).title(it["long"].as_str().unwrap_or_default()).active(it["value"] == true).build();
                let (state, ui, id, item) = (state.clone(), ui.clone(), id.to_string(), it["id"].clone());
                row.connect_active_notify(move |x| {
                    cmd(&state, &ui, json!({"cmd": "studyEdit", "id": id, "row": item, "value": x.is_active()}));
                });
                g.add(&row);
            }
        }
        "date" => {
            let (min, max) = (r["min"].as_f64().map_or(i64::MIN, |t| t as i64), r["max"].as_f64().map_or(i64::MAX, |t| t as i64));
            g.add(&crate::dates::row(label, f("value") as i64, r["time"] == true, min..=max, move |t| {
                send(json!(t), None);
            }));
        }
        "heading" | "caption" => {
            let l = gtk::Label::builder().label(label).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).margin_top(9).margin_bottom(6).build();
            if r["kind"] == "heading" {
                l.set_css_classes(&["heading"]);
            }
            g.add(&l);
        }
        "note" => {
            g.add(&adw::ActionRow::builder().use_markup(false).title(label).css_classes(["dim-label"]).build());
        }
        _ => {}
    }
}

/// A combo row over the core's `[{value, title}]` options, showing the titles; `changed` gets the chosen value.
fn choice_row(title: &str, options: &Value, current: &Value, changed: impl Fn(Value) + 'static) -> adw::ComboRow {
    let opts = options.as_array().cloned().unwrap_or_default();
    let titles: Vec<String> = opts.iter().map(|o| o["title"].as_str().unwrap_or_default().to_string()).collect();
    let values: Vec<Value> = opts.iter().map(|o| o["value"].clone()).collect();
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder().use_markup(false).title(title).model(&gtk::StringList::new(&refs)).build();
    row.set_selected(values.iter().position(|v| v == current).unwrap_or(0) as u32);
    row.connect_selected_notify(move |x| {
        if let Some(v) = values.get(x.selected() as usize) {
            changed(v.clone());
        }
    });
    row
}

thread_local! {
    /// The averages opened in the editor: they stay open when the page is drawn again.
    static OPENED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::default();
}

fn fill_averages(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage) {
    OPENED.take();
    fill_averages_into(state, ui, page, &Rc::new(Default::default()));
}

fn fill_averages_into(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups) {
    let (page, groups) = (page.clone(), groups.clone());
    clear(&page, &mut groups.borrow_mut());
    // The core's editor (averages_ui.rs): the Mac's rows, words and rules; every change goes back as a command and
    // the page is drawn again when the list itself changed.
    let pg = state.borrow_mut().s.command(&json!({"cmd": "averagesPage"}));
    let refill: Rc<dyn Fn()> = {
        let (state, ui, page, groups) = (state.clone(), ui.clone(), page.clone(), groups.clone());
        Rc::new(move || {
            let (state, ui, page, groups) = (state.clone(), ui.clone(), page.clone(), groups.clone());
            glib::idle_add_local_once(move || fill_averages_into(&state, &ui, &page, &groups));
        })
    };
    let run: Rc<dyn Fn(Value, bool)> = {
        let (state, ui, refill) = (state.clone(), ui.clone(), refill.clone());
        Rc::new(move |v: Value, structural: bool| {
            let r = cmd(&state, &ui, v);
            if r["prefs"].is_object() {
                crate::prefs::set_file_prefs(&state, &r["prefs"]);
            }
            if structural {
                refill();
            }
        })
    };
    let word = |k: &str| pg["words"][k].as_str().unwrap_or_default().to_string();
    let g = adw::PreferencesGroup::builder().title(pg["title"].as_str().unwrap_or_default()).description(pg["empty"].as_str().or(pg["help"].as_str()).unwrap_or_default()).build();
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let d = &pg["defaults"];
    let save_default = gtk::Button::builder().label(d["save"].as_str().unwrap_or_default()).css_classes(["flat"]).tooltip_text(d["saveHelp"].as_str().unwrap_or_default()).build();
    let to_mine = gtk::Button::builder().label(d["mineTitle"].as_str().unwrap_or_default()).css_classes(["flat"]).visible(d["mine"].is_string()).build();
    let to_shipped = gtk::Button::builder().label(d["shipped"].as_str().unwrap_or_default()).css_classes(["flat"]).build();
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu.append(&to_mine);
    menu.append(&to_shipped);
    let popover = gtk::Popover::builder().child(&menu).build();
    let reset = gtk::MenuButton::builder().label(d["reset"].as_str().unwrap_or_default()).css_classes(["flat"]).tooltip_text(d["resetHelp"].as_str().unwrap_or_default()).popover(&popover).build();
    let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text(pg["add"].as_str().unwrap_or_default()).build();
    actions.append(&save_default);
    actions.append(&reset);
    actions.append(&add);
    g.set_header_suffix(Some(&actions));
    {
        let (run, saved, to_mine) = (run.clone(), d["saved"].as_str().unwrap_or_default().to_string(), to_mine.clone());
        save_default.connect_clicked(move |b| {
            run(json!({"cmd": "saveAveragesDefault"}), false);
            b.set_label(&saved);
            to_mine.set_visible(true);
        });
    }
    for (button, to) in [(&to_mine, "mine"), (&to_shipped, "shipped")] {
        let (run, popover) = (run.clone(), popover.clone());
        button.connect_clicked(move |_| {
            popover.popdown();
            run(json!({"cmd": "resetAverages", "to": to}), true);
        });
    }
    {
        let run = run.clone();
        add.connect_clicked(move |_| run(json!({"cmd": "averageAdd"}), true));
    }
    let rows = pg["rows"].as_array().cloned().unwrap_or_default();
    for (i, ma) in rows.iter().enumerate() {
        let id = ma["id"].as_str().unwrap_or_default().to_string();
        let row = adw::ExpanderRow::builder().use_markup(false).title(ma["title"].as_str().unwrap_or_default()).show_enable_switch(true)
            .enable_expansion(ma["shown"] != false).build();
        let set: Rc<dyn Fn(&str, Value)> = {
            let (run, id, redraw) = (run.clone(), id.clone(), pg["redraw"].as_array().cloned().unwrap_or_default());
            Rc::new(move |field: &str, value: Value| run(json!({"cmd": "averagesEdit", "id": id, "field": field, "value": value}), redraw.iter().any(|f| f == field)))
        };
        {
            let set = set.clone();
            row.connect_enable_expansion_notify(move |x| set("shown", json!(x.enables_expansion())));
        }
        let color = {
            let set = set.clone();
            color_button(ma["color"].as_str().unwrap_or("#2962FF"), move |c| set("color", json!(c)))
        };
        color.set_tooltip_text(Some(&word("color")));
        let del = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text(word("remove")).build();
        {
            let (run, id) = (run.clone(), id.clone());
            del.connect_clicked(move |_| run(json!({"cmd": "averageRemove", "id": id}), true));
        }
        row.add_prefix(&color);
        row.add_suffix(&del);
        {
            let set = set.clone();
            row.add_row(&choice_row(&word("type"), &pg["kinds"], &ma["kind"], move |v| set("kind", v)));
        }
        let r = &pg["ranges"];
        let rf = |k: &str, i: usize| r[k][i].as_f64().unwrap_or(0.0);
        let spin = |title: String, value: f64, k: &str, step: f64, digits: u32| {
            adw::SpinRow::builder().use_markup(false).title(title).digits(digits).adjustment(&gtk::Adjustment::new(value, rf(k, 0), rf(k, 1), step, 10.0 * step, 0.0)).build()
        };
        let len = spin(word("length"), ma["length"].as_f64().unwrap_or(20.0), "length", 1.0, 0);
        {
            let set = set.clone();
            len.connect_value_notify(move |x| set("length", json!(x.value())));
        }
        row.add_row(&len);
        {
            let set = set.clone();
            row.add_row(&choice_row(&word("source"), &pg["sources"], &ma["source"], move |v| set("source", v)));
        }
        let off = spin(word("offset"), ma["offset"].as_f64().unwrap_or(0.0), "offset", 1.0, 0);
        off.set_subtitle(&word("offsetHelp"));
        {
            let set = set.clone();
            off.connect_value_notify(move |x| set("offset", json!(x.value())));
        }
        row.add_row(&off);
        let width = spin(word("width"), ma["width"].as_f64().unwrap_or(1.2), "width", rf("width", 2), 1);
        {
            let set = set.clone();
            width.connect_value_notify(move |x| set("width", json!(x.value())));
        }
        row.add_row(&width);
        let dashed = adw::SwitchRow::builder().use_markup(false).title(word("dashed")).active(ma["dashed"] == true).build();
        {
            let set = set.clone();
            dashed.connect_active_notify(move |x| set("dashed", json!(x.is_active())));
        }
        row.add_row(&dashed);
        row.set_expanded(OPENED.with_borrow(|o| o.contains(&id)) || i == 0 && std::env::var("CHARTIZER_POPUP").is_ok());
        row.connect_expanded_notify(move |x| {
            OPENED.with_borrow_mut(|o| if x.is_expanded() { o.insert(id.clone()) } else { o.remove(&id) });
        });
        g.add(&row);
    }
    page.add(&g);
    groups.borrow_mut().push(g);
}
