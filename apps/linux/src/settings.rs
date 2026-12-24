//! Indicator settings and the moving-average editor: an adw preferences dialog with a page for each, the core's pages
//! (study_ui.rs, averages_ui.rs) with GNOME's controls. An edit is a command on the tab's chart.

use crate::widgets::{list, text};
use crate::{w, Ui};
use adw::prelude::*;
use gtk::{gdk, glib::{self, clone}};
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

/// The dialog with the settings of everything on the chart, or of one legend line only (`page`: "st:<id>", "ma").
pub fn open(ui: &Rc<Ui>, page: &str) {
    let dialog = adw::PreferencesDialog::builder().search_enabled(false).build();
    let body = adw::PreferencesPage::new();
    dialog.add(&body);
    let groups = Groups::default();
    fill(ui, &dialog, &body, &groups, Some(page).filter(|p| *p != "studies"));
    dialog.connect_closed(move |_| groups.borrow_mut().clear());
    dialog.present(Some(&ui.window));
}

type Groups = Rc<std::cell::RefCell<Vec<adw::PreferencesGroup>>>;

/// The core's pages as groups; the dialog of a single one closes once that is removed.
fn fill(ui: &Rc<Ui>, dialog: &adw::PreferencesDialog, body: &adw::PreferencesPage, groups: &Groups, only: Option<&str>) {
    for g in groups.borrow_mut().drain(..) {
        body.remove(&g);
    }
    let add = |g: &adw::PreferencesGroup| {
        body.add(g);
        groups.borrow_mut().push(g.clone());
    };
    let one = only.map(str::to_string);
    let refill = later(clone!(#[strong] ui, #[weak] dialog, #[weak] body, #[strong] groups, move || fill(&ui, &dialog, &body, &groups, one.as_deref())));
    let v = ui.cmd(json!({"cmd": "studyPages", "only": only}));
    dialog.set_title(text(&v, "title"));
    for pg in list(&v, "pages") {
        study(ui, pg, &refill, &add);
    }
    if groups.borrow().is_empty() {
        if only.is_some() {
            dialog.close();
        } else {
            add(&adw::PreferencesGroup::builder().description(text(&v, "empty")).build());
        }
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

/// One of the pages as it is edited: which it is, what draws it anew, and what follows an edit at once (its default's buttons).
struct Page {
    ui: Rc<Ui>,
    id: String,
    refill: Rc<dyn Fn()>,
    said: Box<dyn Fn(&Value)>,
}

impl Page {
    /// The core's `studyEdit` of a row; the page as it is then.
    fn edit(&self, row: &Value, value: Value, field: Option<&str>) -> Value {
        let page = self.ui.cmd(json!({"cmd": "studyEdit", "id": self.id, "row": row, "value": value, "field": field}));
        (self.said)(&page);
        page
    }
}

/// The core's page of an indicator (study_ui.rs) or the moving averages (averages_ui.rs), as groups.
fn study(ui: &Rc<Ui>, pg: &Value, refill: &Rc<dyn Fn()>, add: &dyn Fn(&adw::PreferencesGroup)) {
    let id = text(pg, "id").to_string();
    let about = pg["empty"].as_str().or(pg["help"].as_str()).unwrap_or(text(pg, "footer"));
    let g = adw::PreferencesGroup::builder().title(crate::esc(text(pg, "title"))).description(about).build();
    if pg["waits"] == true {
        // It is drawn again once the data it waits for has come.
        let (ui, id, refill) = (ui.clone(), id.clone(), refill.clone());
        crate::app::follow(&g, "charts", move || if ui.cmd(json!({"cmd": "studyPage", "id": id}))["waits"] != true {
            refill();
        });
    }
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let mut said: Box<dyn Fn(&Value)> = Box::new(|_| {});
    if pg["defaults"].is_object() {
        let (ui, id, refill) = (ui.clone(), id.clone(), refill.clone());
        let (buttons, follow) = crate::widgets::default_buttons(&pg["defaults"], move |to| {
            ui.cmd(match to {
                Some(to) => json!({"cmd": "resetStudy", "id": id, "to": to}),
                None => json!({"cmd": "saveStudyDefault", "id": id}),
            });
            refill();
        });
        actions.append(&buttons);
        said = Box::new(move |page| follow(&page["defaults"]));
    }
    let page = Rc::new(Page { ui: ui.clone(), id, refill: refill.clone(), said });
    if pg["items"].is_array() {
        let b = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text(text(pg, "add")).build();
        let (ui, refill) = (ui.clone(), refill.clone());
        b.connect_clicked(move |_| {
            ui.cmd(json!({"cmd": "averageAdd"}));
            refill();
        });
        actions.append(&b);
    }
    if pg["remove"].is_object() {
        actions.append(&trash(ui, &pg["remove"], refill));
    }
    g.set_header_suffix(Some(&actions));
    add(&g);
    for (k, m) in list(pg, "items").enumerate() {
        g.add(&average(&page, m, k == 0));
    }
    for (k, sec) in list(pg, "sections").enumerate() {
        // The first section shares the indicator's group (its title and buttons); the others get their own.
        let sg = if k == 0 { g.clone() } else { adw::PreferencesGroup::builder().title(text(sec, "title")).build() };
        if k > 0 {
            add(&sg);
        }
        for r in list(sec, "rows") {
            page_row(&page, r, &|row| sg.add(row));
        }
    }
}

thread_local! {
    /// The averages opened in the editor: they stay open when the page is drawn again.
    static OPENED: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::default();
}

/// One moving average: shown or not, its color and its rows folded under its title.
fn average(page: &Rc<Page>, m: &Value, first: bool) -> adw::ExpanderRow {
    let id = text(m, "id").to_string();
    let edit = {
        let (page, id) = (page.clone(), m["id"].clone());
        move |field: &str, value: Value| _ = page.edit(&id, value, Some(field))
    };
    let row = adw::ExpanderRow::builder().use_markup(false).title(text(m, "title")).show_enable_switch(true).enable_expansion(m["shown"] != false).build();
    let e = edit.clone();
    row.connect_enable_expansion_notify(move |x| e("shown", json!(x.enables_expansion())));
    let color = color_button(text(m, "color"), move |c| edit("color", json!(c)));
    color.set_tooltip_text(Some(w("color")));
    row.add_prefix(&color);
    row.add_suffix(&trash(&page.ui, &m["remove"], &page.refill));
    for r in list(m, "rows") {
        page_row(page, r, &|x| row.add_row(x));
    }
    row.set_expanded(OPENED.with_borrow(|o| o.contains(&id)) || first && crate::env("CHARTIZER_POPUP").is_some());
    row.connect_expanded_notify(move |x| {
        OPENED.with_borrow_mut(|o| if x.is_expanded() { o.insert(id.clone()) } else { o.remove(&id) });
    });
    row
}

/// One row of the core's page with GNOME's controls. The page is drawn again for a row others come and go with, or whose
/// notes follow the data it loads.
fn page_row(page: &Rc<Page>, r: &Value, add: &dyn Fn(&gtk::Widget)) {
    let send = {
        let (page, row) = (page.clone(), r["id"].clone());
        // (The page a load answers says it waits, and is drawn again after it.)
        let redraw = r["redraw"] == true || r["loads"] == true;
        Rc::new(move |value: Value, field: Option<&str>| {
            let now = page.edit(&row, value, field);
            if redraw {
                (page.refill)();
            }
            now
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
                let (page, item) = (page.clone(), it["id"].clone());
                row.connect_active_notify(move |x| _ = page.edit(&item, json!(x.is_active()), None));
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
