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
    let studies = adw::PreferencesPage::builder().title(w("indicators")).icon_name("emblem-system-symbolic").name("studies").build();
    let averages = adw::PreferencesPage::builder().title(w("movingAverages")).icon_name("view-list-symbolic").name("averages").build();
    let only = page.strip_prefix("st:");
    if let Some(id) = only {
        dialog.set_title(ui.with(|s| s.studies.iter().find(|r| r.id == id).map(|r| r.study.kind.name())).flatten().unwrap_or(w("indicators")));
    } else if page == "ma" {
        dialog.set_title(w("movingAverages"));
    }
    if page != "ma" {
        dialog.add(&studies);
        fill_studies_into(ui, &studies, &Rc::new(Default::default()), only);
    }
    if only.is_none() {
        dialog.add(&averages);
        fill_averages(ui, &averages);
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
fn fill_studies_into(ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups, only: Option<&str>) {
    clear(page, &mut groups.borrow_mut());
    let add = |g: &adw::PreferencesGroup| {
        page.add(g);
        groups.borrow_mut().push(g.clone());
    };
    let refill = {
        let (ui, page, groups, only) = (ui.clone(), page.clone(), groups.clone(), only.map(str::to_string));
        later(move || fill_studies_into(&ui, &page, &groups, only.as_deref()))
    };
    let trash = |tip: &str| gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text(tip).build();
    let all = ui.cmd(json!({"cmd": "studies"}));
    let items: Vec<&Value> = all.as_array().into_iter().flatten().filter(|s| only.is_none_or(|id| s["id"] == id)).collect();
    // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
    let builtins = ui.cmd(json!({"cmd": "builtins"}));
    let builtins: Vec<&Value> = builtins.as_array().into_iter().flatten().filter(|b| b["on"] == true && only.is_none()).collect();
    for b in &builtins {
        let key = text(b, "key").to_string();
        let g = adw::PreferencesGroup::builder().title(crate::esc(text(b, "title"))).description(text(b, "detail")).build();
        let remove = trash(w("removeIndicator"));
        g.set_header_suffix(Some(&remove));
        let shown = adw::SwitchRow::builder().use_markup(false).title(w("shown")).active(b["hidden"] != true).build();
        let (u, k) = (ui.clone(), key.clone());
        shown.connect_active_notify(move |_| crate::series::run(&u, "toggleHidden", &k));
        g.add(&shown);
        let (ui, refill) = (ui.clone(), refill.clone());
        remove.connect_clicked(move |_| {
            crate::series::run(&ui, &format!("remove:{key}"), "");
            refill();
        });
        add(&g);
    }
    if items.is_empty() && only.is_some() {
        if let Some(d) = page.ancestor(adw::PreferencesDialog::static_type()).and_downcast::<adw::PreferencesDialog>() {
            d.close();
        }
    } else if items.is_empty() && builtins.is_empty() {
        add(&adw::PreferencesGroup::builder().description(w("noIndicators")).build());
    }
    for id in items.iter().map(|s| text(s, "id").to_string()) {
        // The core's page: sections and rows in the Mac's order and words.
        let pg = ui.cmd(json!({"cmd": "studyPage", "id": id}));
        let g = adw::PreferencesGroup::builder().title(crate::esc(text(&pg, "title"))).description(text(&pg, "footer")).build();
        if pg["waits"] == true {
            // It is drawn again once the data it waits for has come.
            let (ui, id, refill) = (ui.clone(), id.clone(), refill.clone());
            crate::app::follow(&g, "charts", move || if ui.cmd(json!({"cmd": "studyPage", "id": id}))["waits"] != true {
                refill();
            });
        }
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let (save_default, reset) = {
            let (u, i) = (ui.clone(), id.clone());
            let (ui, id, refill) = (ui.clone(), id.clone(), refill.clone());
            crate::widgets::default_buttons(&pg["defaults"], move || _ = u.cmd(json!({"cmd": "saveStudyDefault", "id": i})), move |to| {
                ui.cmd(json!({"cmd": "resetStudy", "id": id, "to": to}));
                refill();
            })
        };
        let remove = trash(text(&pg, "remove"));
        actions.append(&save_default);
        actions.append(&reset);
        actions.append(&remove);
        g.set_header_suffix(Some(&actions));
        add(&g);
        for (k, sec) in list(&pg, "sections").enumerate() {
            // The first section shares the indicator's group (its title and buttons); the others get their own.
            let sg = if k == 0 { g.clone() } else { adw::PreferencesGroup::builder().title(text(sec, "title")).build() };
            if k > 0 {
                add(&sg);
            }
            for r in list(sec, "rows") {
                page_row(ui, &id, r, &sg, refill.clone());
            }
        }
        let (ui, refill) = (ui.clone(), refill.clone());
        remove.connect_clicked(move |_| {
            crate::series::run(&ui, &format!("remove:st:{id}"), "");
            refill();
        });
    }
}

/// One row of the core's page with GNOME's controls; an edit goes back as the core's `studyEdit`. `refill` draws the
/// page again, for a row others come and go with, or whose notes follow the data it loads.
fn page_row(ui: &Rc<Ui>, id: &str, r: &Value, g: &adw::PreferencesGroup, refill: Rc<dyn Fn()>) {
    let send = {
        let (ui, id, row) = (ui.clone(), id.to_string(), r["id"].clone());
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
            if let Some(h) = r["hint"].as_str() {
                row.set_subtitle(h);
            }
            // "Default 14" comes and goes with the number.
            let id = r["id"].clone();
            row.connect_value_notify(move |x| {
                let page = send(json!(x.value()), None);
                let mut rows = list(&page, "sections").flat_map(|s| list(s, "rows"));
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
            row.set_expanded(debug && g.first_child().is_none());
            g.add(&row);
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
            g.add(&row);
        }
        "toggle" => {
            let row = adw::SwitchRow::builder().use_markup(false).title(label).subtitle(text(r, "detail")).active(r["value"] == true).build();
            row.connect_active_notify(move |x| {
                send(json!(x.is_active()), None);
            });
            g.add(&row);
        }
        "toggles" => {
            for it in list(r, "items") {
                let row = adw::SwitchRow::builder().use_markup(false).title(text(it, "long")).active(it["value"] == true).build();
                let (ui, id, item) = (ui.clone(), id.to_string(), it["id"].clone());
                row.connect_active_notify(move |x| _ = ui.cmd(json!({"cmd": "studyEdit", "id": id, "row": item, "value": x.is_active()})));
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

fn fill_averages(ui: &Rc<Ui>, page: &adw::PreferencesPage) {
    OPENED.take();
    fill_averages_into(ui, page, &Rc::new(Default::default()));
}

fn fill_averages_into(ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups) {
    clear(page, &mut groups.borrow_mut());
    // Every change goes back as a command; the page is drawn again when the list itself changed.
    let pg = ui.cmd(json!({"cmd": "averagesPage"}));
    let run: Rc<dyn Fn(Value, bool)> = {
        let (u, page, groups) = (ui.clone(), page.clone(), groups.clone());
        let refill = later(move || fill_averages_into(&u, &page, &groups));
        let ui = ui.clone();
        Rc::new(move |v: Value, structural: bool| {
            ui.cmd(v);
            if structural {
                refill();
            }
        })
    };
    let word = |k: &str| text(&pg["words"], k).to_string();
    let g = adw::PreferencesGroup::builder().title(text(&pg, "title")).description(pg["empty"].as_str().or(pg["help"].as_str()).unwrap_or_default()).build();
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let (save_default, reset) = {
        let (save, reset) = (run.clone(), run.clone());
        crate::widgets::default_buttons(&pg["defaults"], move || save(json!({"cmd": "saveAveragesDefault"}), false), move |to| reset(json!({"cmd": "resetAverages", "to": to}), true))
    };
    let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text(text(&pg, "add")).build();
    actions.append(&save_default);
    actions.append(&reset);
    actions.append(&add);
    g.set_header_suffix(Some(&actions));
    {
        let run = run.clone();
        add.connect_clicked(move |_| run(json!({"cmd": "averageAdd"}), true));
    }
    for (i, ma) in list(&pg, "rows").enumerate() {
        let id = text(ma, "id").to_string();
        let row = adw::ExpanderRow::builder().use_markup(false).title(text(ma, "title")).show_enable_switch(true)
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
            color_button(text(ma, "color"), move |c| set("color", json!(c)))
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
        let len = spin(word("length"), ma["length"].as_f64().unwrap_or(0.0), "length", 1.0, 0);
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
        let width = spin(word("width"), ma["width"].as_f64().unwrap_or(0.0), "width", rf("width", 2), 1);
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
