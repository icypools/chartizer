//! Indicator settings and the moving-average editor: an adw preferences dialog with a page for each, the core's pages
//! (study_ui.rs, averages_ui.rs) with GNOME's controls. An edit is a command on the tab's chart.

use crate::widgets::{list, text};
use crate::{w, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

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

/// Runs `f` once the click or edit that asked for it is over.
fn later(f: impl Fn() + Clone + 'static) -> Rc<dyn Fn()> {
    Rc::new(move || _ = glib::idle_add_local_once(f.clone()))
}

/// The dialog, opened on `page` ("studies" or "averages"), or for one legend line only ("st:<id>", "ma").
pub fn open(ui: &Rc<Ui>, page: &str) {
    let dialog = adw::PreferencesDialog::builder().title(w("chartSettings")).search_enabled(false).build();
    let add = |name: &str, title: &str, icon: &str, only: Option<&str>| {
        let page = adw::PreferencesPage::builder().title(w(title)).icon_name(icon).name(name).build();
        dialog.add(&page);
        fill(ui, &page, &Rc::default(), only);
    };
    if let Some(key) = Some(page).filter(|p| *p == "ma" || p.starts_with("st:")) {
        let id = key.trim_start_matches("st:");
        dialog.set_title(text(&ui.cmd(json!({"cmd": "studyPage", "id": id})), "title"));
        add(key, "indicators", "emblem-system-symbolic", Some(id));
    } else {
        add("studies", "indicators", "emblem-system-symbolic", None);
        add("averages", "movingAverages", "view-list-symbolic", Some("ma"));
        dialog.set_visible_page_name(page);
    }
    dialog.present(Some(&ui.window));
}

type Groups = Rc<std::cell::RefCell<Vec<adw::PreferencesGroup>>>;

/// The groups of what is on the chart; `only`: of that indicator ("ma": the moving averages), and the dialog closes once
/// it is removed.
fn fill(ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups, only: Option<&str>) {
    for g in groups.borrow_mut().drain(..) {
        page.remove(&g);
    }
    let add = |g: &adw::PreferencesGroup| {
        page.add(g);
        groups.borrow_mut().push(g.clone());
    };
    let refill = {
        let (ui, page, groups, only) = (ui.clone(), page.clone(), groups.clone(), only.map(str::to_string));
        later(move || fill(&ui, &page, &groups, only.as_deref()))
    };
    if let Some(id) = only {
        let pg = ui.cmd(json!({"cmd": "studyPage", "id": id}));
        if pg["error"].is_null() {
            study(ui, id, &pg, &refill, &add);
        } else if let Some(d) = page.ancestor(adw::PreferencesDialog::static_type()).and_downcast::<adw::PreferencesDialog>() {
            d.close();
        }
        return;
    }
    // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
    let builtins = ui.cmd(json!({"cmd": "builtins"}));
    for b in builtins.as_array().into_iter().flatten().filter(|b| b["on"] == true) {
        let key = text(b, "key");
        let g = adw::PreferencesGroup::builder().title(crate::esc(text(b, "title"))).description(text(b, "detail")).build();
        g.set_header_suffix(Some(&trash(ui, &json!({"id": format!("remove:{key}"), "label": w("removeIndicator")}), &refill)));
        let shown = adw::SwitchRow::builder().use_markup(false).title(w("shown")).active(b["hidden"] != true).build();
        let (u, about) = (ui.clone(), json!({"key": key}));
        shown.connect_active_notify(move |_| u.run("toggleHidden", about.clone()));
        g.add(&shown);
        add(&g);
    }
    for s in ui.cmd(json!({"cmd": "studies"})).as_array().into_iter().flatten() {
        let id = text(s, "id");
        study(ui, id, &ui.cmd(json!({"cmd": "studyPage", "id": id})), &refill, &add);
    }
    if groups.borrow().is_empty() {
        add(&adw::PreferencesGroup::builder().description(w("noIndicators")).build());
    }
}

/// A button that runs an item which removes something ({"id","label"}).
fn trash(ui: &Rc<Ui>, item: &Value, refill: &Rc<dyn Fn()>) -> gtk::Button {
    let b = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text(text(item, "label")).build();
    let (ui, id, refill) = (ui.clone(), text(item, "id").to_string(), refill.clone());
    b.connect_clicked(move |_| {
        ui.run(&id, Value::Null);
        refill();
    });
    b
}

/// The core's page of an indicator (study_ui.rs) or the moving averages (averages_ui.rs), as groups.
fn study(ui: &Rc<Ui>, id: &str, pg: &Value, refill: &Rc<dyn Fn()>, add: &dyn Fn(&adw::PreferencesGroup)) {
    let averages = pg["items"].is_array();
    let about = if averages { pg["empty"].as_str().unwrap_or(text(pg, "help")) } else { text(pg, "footer") };
    let g = adw::PreferencesGroup::builder().title(crate::esc(text(pg, "title"))).description(about).build();
    if pg["waits"] == true {
        // It is drawn again once the data it waits for has come.
        let (ui, id, refill) = (ui.clone(), id.to_string(), refill.clone());
        crate::app::follow(&g, "charts", move || if ui.cmd(json!({"cmd": "studyPage", "id": id}))["waits"] != true {
            refill();
        });
    }
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let (save_default, reset) = {
        let (u, i) = (ui.clone(), id.to_string());
        let (ui, id, refill) = (ui.clone(), id.to_string(), refill.clone());
        crate::widgets::default_buttons(&pg["defaults"], move || _ = u.cmd(json!({"cmd": "saveStudyDefault", "id": i})), move |to| {
            ui.cmd(json!({"cmd": "resetStudy", "id": id, "to": to}));
            refill();
        })
    };
    actions.append(&save_default);
    actions.append(&reset);
    if averages {
        let b = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text(text(pg, "add")).build();
        let (ui, refill) = (ui.clone(), refill.clone());
        b.connect_clicked(move |_| {
            ui.cmd(json!({"cmd": "averageAdd"}));
            refill();
        });
        actions.append(&b);
    } else {
        actions.append(&trash(ui, &pg["remove"], refill));
    }
    g.set_header_suffix(Some(&actions));
    add(&g);
    for (k, m) in list(pg, "items").enumerate() {
        g.add(&average(ui, m, k == 0, refill));
    }
    for (k, sec) in list(pg, "sections").enumerate() {
        // The first section shares the indicator's group (its title and buttons); the others get their own.
        let sg = if k == 0 { g.clone() } else { adw::PreferencesGroup::builder().title(text(sec, "title")).build() };
        if k > 0 {
            add(&sg);
        }
        for r in list(sec, "rows") {
            page_row(ui, id, r, &|row| sg.add(row), refill);
        }
    }
}

thread_local! {
    /// The averages opened in the editor: they stay open when the page is drawn again.
    static OPENED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::default();
}

/// One moving average: shown or not, its color and its rows folded under its title.
fn average(ui: &Rc<Ui>, m: &Value, first: bool, refill: &Rc<dyn Fn()>) -> adw::ExpanderRow {
    let id = text(m, "id").to_string();
    let edit = {
        let (ui, id) = (ui.clone(), id.clone());
        move |field: &str, value: Value| _ = ui.cmd(json!({"cmd": "studyEdit", "id": "ma", "row": id, "field": field, "value": value}))
    };
    let row = adw::ExpanderRow::builder().use_markup(false).title(text(m, "title")).show_enable_switch(true).enable_expansion(m["shown"] != false).build();
    let e = edit.clone();
    row.connect_enable_expansion_notify(move |x| e("shown", json!(x.enables_expansion())));
    let color = color_button(text(m, "color"), move |c| edit("color", json!(c)));
    color.set_tooltip_text(Some(w("color")));
    row.add_prefix(&color);
    row.add_suffix(&trash(ui, &m["remove"], refill));
    for r in list(m, "rows") {
        page_row(ui, "ma", r, &|x| row.add_row(x), refill);
    }
    row.set_expanded(OPENED.with_borrow(|o| o.contains(&id)) || first && crate::env("CHARTIZER_POPUP").is_some());
    row.connect_expanded_notify(move |x| {
        OPENED.with_borrow_mut(|o| if x.is_expanded() { o.insert(id.clone()) } else { o.remove(&id) });
    });
    row
}

/// One row of the core's page with GNOME's controls; an edit goes back as the core's `studyEdit`. `refill` draws the
/// page again, for a row others come and go with, or whose notes follow the data it loads.
fn page_row(ui: &Rc<Ui>, id: &str, r: &Value, add: &dyn Fn(&gtk::Widget), refill: &Rc<dyn Fn()>) {
    let send = {
        let (ui, id, row, refill) = (ui.clone(), id.to_string(), r["id"].clone(), refill.clone());
        // (The page a load answers says it waits, and is drawn again after it.)
        let redraw = r["redraw"] == true || r["loads"] == true;
        Rc::new(move |value: Value, field: Option<&str>| {
            let page = ui.cmd(json!({"cmd": "studyEdit", "id": id, "row": row, "value": value, "field": field}));
            if redraw {
                refill();
            }
            page
        })
    };
    let label = text(r, "label");
    let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
    match text(r, "kind") {
        "number" | "percent" | "stepper" => {
            let adj = gtk::Adjustment::new(f("value"), f("min"), f("max"), r["step"].as_f64().unwrap_or(1.0), 10.0, 0.0);
            let row = adw::SpinRow::builder().use_markup(false).title(label).adjustment(&adj).digits(r["digits"].as_u64().unwrap_or(0) as u32).build();
            row.set_subtitle(r["hint"].as_str().unwrap_or(text(r, "help")));
            // "Default 14" comes and goes with the number.
            let id = r["id"].clone();
            row.connect_value_notify(move |x| {
                let page = send(json!(x.value()), None);
                let mut rows = list(&page, "sections").flat_map(|s| list(s, "rows"));
                if let Some(now) = rows.find(|r| r["id"] == id) {
                    x.set_subtitle(text(now, "hint"));
                }
            });
            add(row.upcast_ref());
        }
        "choice" => add(choice_row(label, &r["options"], &r["value"], move |v| _ = send(v, None)).upcast_ref()),
        "line" => {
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
                color.add_suffix(&color_button(text(r, "color"), move |c| {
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
            add(row.upcast_ref());
        }
        "levels" => {
            let row = adw::EntryRow::builder().use_markup(false).title(label).text(text(r, "text")).show_apply_button(true)
                .tooltip_text(text(r, "help")).build();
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
            add(row.upcast_ref());
        }
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(text(r, "detail")).active(r["value"] == true).build();
            row.connect_active_notify(move |x| {
                send(json!(x.is_active()), None);
            });
            add(row.upcast_ref());
        }
        "toggles" => {
            for it in list(r, "items") {
                let row = adw::SwitchRow::builder().use_markup(false).title(text(it, "long")).active(it["value"] == true).build();
                let (ui, id, item) = (ui.clone(), id.to_string(), it["id"].clone());
                row.connect_active_notify(move |x| _ = ui.cmd(json!({"cmd": "studyEdit", "id": id, "row": item, "value": x.is_active()})));
                add(row.upcast_ref());
            }
        }
        "date" => add(crate::dates::row(r, move |t| _ = send(t.clone(), None)).upcast_ref()),
        "heading" | "caption" => {
            let l = gtk::Label::builder().label(label).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).margin_top(9).margin_bottom(6).build();
            if r["kind"] == "heading" {
                l.set_css_classes(&["heading"]);
            }
            add(l.upcast_ref());
        }
        "note" => add(adw::ActionRow::builder().use_markup(false).title(label).css_classes(["dim-label"]).build().upcast_ref()),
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
