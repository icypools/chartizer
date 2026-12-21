//! Indicator settings and the moving-average editor: an adw preferences dialog with a page for each. Edits go through
//! the core's `Session::command` and are saved to chart.json (the Swift app's Study / MovingAverage shapes).

use crate::{config_dir, Shared, Ui};
use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{json, Value};
use std::rc::Rc;

pub fn load(state: &Shared) {
    if let Some(v) = crate::user_read(config_dir().join("chart.json")).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        state.borrow_mut().s.apply_settings(&v);
    }
}

pub fn save(state: &Shared) {
    let d = config_dir();
    let _ = std::fs::create_dir_all(&d);
    // Written over the old file: keys another device synced (the Mac's settings.json) are kept.
    let old = crate::user_read(d.join("chart.json")).unwrap_or_default();
    crate::user_write(d.join("chart.json"), chartizer_core::sync::overlay(&old, &state.borrow().s.settings_json()));
    crate::undo::changed();
}

fn cmd(state: &Shared, ui: &Rc<Ui>, v: Value) -> Value {
    let out = state.borrow_mut().s.command(&v);
    save(state);
    // A profile's period or net volume's venues may need data the chart doesn't have yet.
    crate::extras::load_active(state, ui);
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
    let b = gtk::ColorDialogButton::builder().dialog(&gtk::ColorDialog::builder().with_alpha(false).build()).rgba(&rgba(hex_value)).valign(gtk::Align::Center).build();
    b.connect_rgba_notify(move |b| changed(hex(&b.rgba())));
    b
}

/// The dialog, opened on `page` ("studies" or "averages").
pub fn open(state: &Shared, ui: &Rc<Ui>, page: &str) {
    let dialog = adw::PreferencesDialog::builder().title("Chart Settings").search_enabled(false).build();
    let studies = adw::PreferencesPage::builder().title("Indicators").icon_name("emblem-system-symbolic").name("studies").build();
    let averages = adw::PreferencesPage::builder().title("Moving Averages").icon_name("view-list-symbolic").name("averages").build();
    dialog.add(&studies);
    dialog.add(&averages);
    fill_studies(state, ui, &studies);
    fill_averages(state, ui, &averages);
    dialog.set_visible_page_name(page);
    dialog.present(Some(&ui.window));
}

type Groups = Rc<std::cell::RefCell<Vec<adw::PreferencesGroup>>>;

fn clear(page: &adw::PreferencesPage, groups: &mut Vec<adw::PreferencesGroup>) {
    for g in groups.drain(..) {
        page.remove(&g);
    }
}

fn fill_studies(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage) {
    fill_studies_into(state, ui, page, &Rc::new(Default::default()));
}

fn fill_studies_into(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups) {
    let (page, groups) = (page.clone(), groups.clone());
        clear(&page, &mut groups.borrow_mut());
        let list = state.borrow_mut().s.command(&json!({"cmd":"studies"}));
        let items = list.as_array().cloned().unwrap_or_default();
        // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
        let builtins: Vec<Value> = state.borrow().s.builtins_json().as_array().cloned().unwrap_or_default().into_iter().filter(|b| b["on"] == true).collect();
        for b in &builtins {
            let key = b["key"].as_str().unwrap_or_default().to_string();
            let g = adw::PreferencesGroup::builder()
                .title(crate::esc(b["title"].as_str().unwrap_or_default()))
                .description(if key == "ma" { "Each average is set on the Moving averages page." } else { "Volume bars at the bottom of the price chart (removed, the price uses the space)." })
                .build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text("Remove Indicator").build();
            g.set_header_suffix(Some(&remove));
            let shown = adw::SwitchRow::builder().use_markup(false).title("Shown").active(b["hidden"] != true).build();
            {
                let (state, ui, key) = (state.clone(), ui.clone(), key.clone());
                shown.connect_active_notify(move |r| {
                    {
                        let mut st = state.borrow_mut();
                        st.s.prefs.set_hidden(&key, !r.is_active());
                        st.s.recompute();
                    }
                    crate::prefs::save(&state);
                    ui.area.queue_draw();
                });
            }
            g.add(&shown);
            {
                let (state, ui, key, page2, groups2) = (state.clone(), ui.clone(), key.clone(), page.clone(), groups.clone());
                remove.connect_clicked(move |_| {
                    let prefs = {
                        let mut st = state.borrow_mut();
                        let hidden = st.s.prefs.hidden.clone();
                        st.s.set_builtin(&key, false, None);
                        hidden != st.s.prefs.hidden
                    };
                    if prefs {
                        crate::prefs::save(&state);
                    }
                    save(&state);
                    crate::grid::sync_ui(&state, &ui);
                    let (state, ui, page, groups) = (state.clone(), ui.clone(), page2.clone(), groups2.clone());
                    glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups));
                });
            }
            page.add(&g);
            groups.borrow_mut().push(g);
        }
        if items.is_empty() && builtins.is_empty() {
            let g = adw::PreferencesGroup::builder().title("No indicators").description("Add indicators from the Indicators menu; their inputs, colors and sources are set here.").build();
            page.add(&g);
            groups.borrow_mut().push(g);
        }
        for st in items {
            let id = st["id"].as_str().unwrap_or_default().to_string();
            let g = adw::PreferencesGroup::builder().title(crate::esc(st["kind"].as_str().unwrap_or_default())).build();
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            // "Save as My Default", and Reset to my default / to the shipped default (DefaultButtons on the Mac).
            let saved = state.borrow_mut().s.command(&json!({"cmd":"studyDefault","id":id}))["saved"] == true;
            let save_default = gtk::Button::builder().label("Save as My Default").css_classes(["flat"]).tooltip_text("New indicators of this kind start with these settings").build();
            let to_mine = gtk::Button::builder().label("To My Default").css_classes(["flat"]).visible(saved).build();
            let to_shipped = gtk::Button::builder().label("To Shipped Default").css_classes(["flat"]).build();
            let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
            menu.append(&to_mine);
            menu.append(&to_shipped);
            let popover = gtk::Popover::builder().child(&menu).build();
            let reset = gtk::MenuButton::builder().label("Reset").css_classes(["flat"]).tooltip_text("Back to your default or the shipped one").popover(&popover).build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text("Remove Indicator").build();
            actions.append(&save_default);
            actions.append(&reset);
            actions.append(&remove);
            g.set_header_suffix(Some(&actions));
            // VWAP's anchor and bands come first (what the person sets most).
            vwap_rows(state, ui, &id, &st, &g);
            let params = st["params"].as_array().cloned().unwrap_or_default();
            let values: Rc<std::cell::RefCell<Vec<f64>>> = Rc::new(std::cell::RefCell::new(params.iter().map(|p| p["value"].as_f64().unwrap_or(0.0)).collect()));
            for (i, p) in params.iter().enumerate() {
                let v = p["value"].as_f64().unwrap_or(0.0);
                let int = v.fract() == 0.0 && p["default"].as_f64().unwrap_or(0.0).fract() == 0.0;
                let adj = gtk::Adjustment::new(v, if int { 1.0 } else { 0.01 }, 5000.0, if int { 1.0 } else { 0.1 }, 10.0, 0.0);
                let row = adw::SpinRow::builder().use_markup(false).title(p["name"].as_str().unwrap_or_default()).adjustment(&adj).digits(if int { 0 } else { 2 }).build();
                let (state, ui, id, values) = (state.clone(), ui.clone(), id.clone(), values.clone());
                row.connect_value_notify(move |r| {
                    values.borrow_mut()[i] = r.value();
                    cmd(&state, &ui, json!({"cmd":"updateStudy","id":id,"params":*values.borrow()}));
                });
                g.add(&row);
            }
            let color_row = adw::ActionRow::builder().use_markup(false).title("Color").build();
            {
                let (state, ui, id) = (state.clone(), ui.clone(), id.clone());
                color_row.add_suffix(&color_button(st["color"].as_str().unwrap_or("#2962FF"), move |c| {
                    cmd(&state, &ui, json!({"cmd":"updateStudy","id":id,"color":c}));
                }));
            }
            g.add(&color_row);
            if let Some(sources) = st["sources"].as_array() {
                let names: Vec<String> = sources.iter().filter_map(|s| s.as_str().map(String::from)).collect();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let row = adw::ComboRow::builder().use_markup(false).title("Source").model(&gtk::StringList::new(&refs)).build();
                row.set_selected(names.iter().position(|n| Some(n.as_str()) == st["source"].as_str()).unwrap_or(0) as u32);
                let (state, ui, id) = (state.clone(), ui.clone(), id.clone());
                row.connect_selected_notify(move |r| {
                    if let Some(n) = names.get(r.selected() as usize) {
                        cmd(&state, &ui, json!({"cmd":"updateStudy","id":id,"source":n}));
                    }
                });
                g.add(&row);
            }
            style_rows(state, ui, &id, &st, &g);
            profile_rows(state, ui, &id, &st, &g);
            net_volume_rows(state, ui, &id, &st, &g);
            {
                let (state, ui, id) = (state.clone(), ui.clone(), id.clone());
                let to_mine2 = to_mine.clone();
                save_default.connect_clicked(move |b| {
                    let r = state.borrow_mut().s.command(&json!({"cmd":"saveStudyDefault","id":id}));
                    crate::prefs::set_study_defaults(&state, &r["defaults"]);
                    b.set_label("Saved");
                    to_mine2.set_visible(true);
                    ui.area.queue_draw();
                });
            }
            for (button, to) in [(&to_mine, "mine"), (&to_shipped, "shipped")] {
                let (state, ui, id, page2, groups2, popover) = (state.clone(), ui.clone(), id.clone(), page.clone(), groups.clone(), popover.clone());
                button.connect_clicked(move |_| {
                    popover.popdown();
                    let r = cmd(&state, &ui, json!({"cmd":"resetStudy","id":id,"to":to}));
                    crate::prefs::set_study_defaults(&state, &r["defaults"]);
                    let (state, ui, page, groups) = (state.clone(), ui.clone(), page2.clone(), groups2.clone());
                    glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups));
                });
            }
            {
                let (state, ui, id, page2, groups2) = (state.clone(), ui.clone(), id.clone(), page.clone(), groups.clone());
                remove.connect_clicked(move |_| {
                    cmd(&state, &ui, json!({"cmd":"removeStudy","id":id}));
                    {
                        let (state, ui, page, groups) = (state.clone(), ui.clone(), page2.clone(), groups2.clone());
                        glib::idle_add_local_once(move || fill_studies_into(&state, &ui, &page, &groups));
                    }
                });
            }
            page.add(&g);
            groups.borrow_mut().push(g);
        }
}

/// A combo row over `names` that sends `key: name` for the indicator when changed.
fn combo(title: &str, names: Vec<String>, current: Option<&str>, changed: impl Fn(&str) + 'static) -> adw::ComboRow {
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder().use_markup(false).title(title).model(&gtk::StringList::new(&refs)).build();
    row.set_selected(names.iter().position(|n| Some(n.as_str()) == current).unwrap_or(0) as u32);
    row.connect_selected_notify(move |r| {
        if let Some(n) = names.get(r.selected() as usize) {
            changed(n);
        }
    });
    row
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// MA type, offset, precision, each output line (visible, color, width, dashed) and the guide levels.
fn style_rows(state: &Shared, ui: &Rc<Ui>, id: &str, st: &Value, g: &adw::PreferencesGroup) {
    let send = {
        let (state, ui, id) = (state.clone(), ui.clone(), id.to_string());
        Rc::new(move |mut v: Value| {
            v["cmd"] = json!("updateStudy");
            v["id"] = json!(id);
            cmd(&state, &ui, v);
        })
    };
    if st["maTypes"].is_array() {
        let send = send.clone();
        g.add(&combo("Moving average", strings(&st["maTypes"]), st["maType"].as_str(), move |n| send(json!({"maType": n}))));
    }
    if let Some(o) = st["offset"].as_i64() {
        let row = adw::SpinRow::builder().use_markup(false).title("Offset").subtitle("Bars to shift the lines by").adjustment(&gtk::Adjustment::new(o as f64, -500.0, 500.0, 1.0, 10.0, 0.0)).build();
        let send = send.clone();
        row.connect_value_notify(move |r| send(json!({"offset": r.value() as i64})));
        g.add(&row);
    }
    if !st["overlay"].as_bool().unwrap_or(true) {
        let mut names = vec!["Automatic".to_string()];
        names.extend((0..=8).map(|p| format!("{p} decimals")));
        let cur = st["precision"].as_u64().map(|p| format!("{p} decimals")).unwrap_or("Automatic".into());
        let send = send.clone();
        g.add(&combo("Precision", names, Some(&cur), move |n| {
            send(json!({"precision": n.split(' ').next().and_then(|d| d.parse::<u64>().ok())}))
        }));
    }
    let debug = std::env::var("CHARTIZER_POPUP").is_ok();
    for (k, l) in st["lines"].as_array().cloned().unwrap_or_default().into_iter().enumerate() {
        let name = l["name"].as_str().unwrap_or_default().to_string();
        let row = adw::ExpanderRow::builder().use_markup(false).title(&name).subtitle("Line").show_enable_switch(true).enable_expansion(!l["hidden"].as_bool().unwrap_or(false)).build();
        {
            let (send, name) = (send.clone(), name.clone());
            row.connect_enable_expansion_notify(move |r| send(json!({"lines": {&name: {"hidden": !r.enables_expansion()}}})));
        }
        let color = adw::ActionRow::builder().use_markup(false).title("Color").build();
        {
            let (send, name) = (send.clone(), name.clone());
            color.add_suffix(&color_button(l["color"].as_str().unwrap_or("#2962FF"), move |c| send(json!({"lines": {&name: {"color": c}}}))));
        }
        row.add_row(&color);
        let width = adw::SpinRow::builder().use_markup(false).title("Width").digits(1).adjustment(&gtk::Adjustment::new(l["width"].as_f64().unwrap_or(1.2), 0.5, 6.0, 0.5, 1.0, 0.0)).build();
        {
            let (send, name) = (send.clone(), name.clone());
            width.connect_value_notify(move |r| send(json!({"lines": {&name: {"width": r.value()}}})));
        }
        row.add_row(&width);
        if l["dashable"].as_bool().unwrap_or(false) {
            let dashed = adw::SwitchRow::builder().use_markup(false).title("Dashed").active(l["dashed"].as_bool().unwrap_or(false)).build();
            let (send, name) = (send.clone(), name.clone());
            dashed.connect_active_notify(move |r| send(json!({"lines": {&name: {"dashed": r.is_active()}}})));
            row.add_row(&dashed);
        }
        row.set_expanded(debug && k == 0);
        g.add(&row);
    }
    if let Some(levels) = st["levels"].as_array() {
        let text = levels.iter().filter_map(Value::as_f64).map(|v| format!("{v}")).collect::<Vec<_>>().join(", ");
        let row = adw::EntryRow::builder().use_markup(false).title("Levels (Comma-Separated)").text(&text).show_apply_button(true).build();
        {
            let send = send.clone();
            row.connect_apply(move |r| {
                let lv: Vec<f64> = r.text().split(',').filter_map(|x| x.trim().parse().ok()).collect();
                send(json!({"levels": lv}));
            });
        }
        g.add(&row);
        let show = adw::SwitchRow::builder().use_markup(false).title("Show Levels").active(st["showLevels"].as_bool().unwrap_or(true)).build();
        {
            let send = send.clone();
            show.connect_active_notify(move |r| send(json!({"showLevels": r.is_active()})));
        }
        g.add(&show);
        let fill = adw::SwitchRow::builder().use_markup(false).title("Shade Between Levels").active(st["levelFill"].as_bool().unwrap_or(false)).build();
        fill.connect_active_notify(move |r| send(json!({"levelFill": r.is_active()})));
        g.add(&fill);
    }
}

/// Volume profiles: the fixed period (or automatic) and the drawing options (VPOptions).
fn profile_rows(state: &Shared, ui: &Rc<Ui>, id: &str, st: &Value, g: &adw::PreferencesGroup) {
    let send = {
        let (state, ui, id) = (state.clone(), ui.clone(), id.to_string());
        Rc::new(move |mut v: Value| {
            v["cmd"] = json!("updateStudy");
            v["id"] = json!(id);
            cmd(&state, &ui, v);
        })
    };
    if let Some(periods) = st["periods"].as_array() {
        let mut names = vec![String::new()];
        let mut titles = vec!["Automatic".to_string()];
        for p in periods {
            names.push(p["name"].as_str().unwrap_or("").to_string());
            titles.push(p["title"].as_str().unwrap_or("").to_string());
        }
        let cur = st["period"].as_str().and_then(|c| names.iter().position(|n| n == c)).map(|i| titles[i].clone());
        let send = send.clone();
        g.add(&combo("Period", titles.clone(), Some(cur.as_deref().unwrap_or("Automatic")), move |t| {
            let k = titles.iter().position(|x| x == t).unwrap_or(0);
            send(json!({"period": names[k]}));
        }));
    }
    let vp = &st["vp"];
    if !vp.is_object() {
        return;
    }
    let styles = vec!["Filled".to_string(), "Outline".to_string(), "Filled and outline".to_string()];
    let ids = ["filled", "outline", "both"];
    let cur_style = vp["style"].as_str().unwrap_or(if vp["outline"] == true { "both" } else { "filled" });
    let cur = ids.iter().position(|s| *s == cur_style).map(|i| styles[i].clone());
    {
        let (send, styles2) = (send.clone(), styles.clone());
        g.add(&combo("Style", styles, cur.as_deref(), move |t| {
            let k = styles2.iter().position(|x| x == t).unwrap_or(0);
            send(json!({"vp": {"style": ids[k]}}));
        }));
    }
    let width = adw::SpinRow::builder().use_markup(false).title("Outline Width").digits(1).adjustment(&gtk::Adjustment::new(vp["outlineWidth"].as_f64().unwrap_or(1.0), 0.5, 4.0, 0.5, 1.0, 0.0)).build();
    {
        let send = send.clone();
        width.connect_value_notify(move |r| send(json!({"vp": {"outlineWidth": r.value()}})));
    }
    g.add(&width);
    let fixed = st["periods"].is_array();
    let mut switches = vec![
        ("left", "Bars on the left"),
        ("split", "Split up and down volume"),
        ("poc", "Point of Control"),
        ("valueArea", "Value area"),
        ("extendPOC", "Extend point of control"),
        ("labels", "Labels"),
    ];
    if fixed {
        switches.extend([("extendVA", "Extend value area"), ("priorLevels", "Previous period high and low"), ("openLines", "Period Open Lines"), ("stats", "Stats")]);
    }
    for (key, title) in switches {
        let row = adw::SwitchRow::builder().use_markup(false).title(title).active(vp[key].as_bool().unwrap_or(false)).build();
        let send = send.clone();
        row.connect_active_notify(move |r| send(json!({"vp": {key: r.is_active()}})));
        g.add(&row);
    }
}

/// VWAP (VWAPSettings): the anchor (automatic, a period, the bars in view or from a date), the ±σ bands and the inner
/// band's fill.
fn vwap_rows(state: &Shared, ui: &Rc<Ui>, id: &str, st: &Value, g: &adw::PreferencesGroup) {
    let vw = &st["vwap"];
    if !vw.is_object() {
        return;
    }
    let send = {
        let (state, ui, id) = (state.clone(), ui.clone(), id.to_string());
        Rc::new(move |v: Value| { cmd(&state, &ui, json!({"cmd":"updateStudy","id":id,"vwap":v})); })
    };
    let anchors: Vec<(String, String)> = vw["anchors"].as_array().map(|a| a.iter().map(|x| (x[0].as_str().unwrap_or("").to_string(), x[1].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
    let raw = vw["anchor"].as_str().unwrap_or("");
    let cur = if raw.starts_with("t:") { "date" } else { raw };
    let titles: Vec<String> = anchors.iter().map(|a| a.1.clone()).collect();
    let cur_title = anchors.iter().find(|a| a.0 == cur).map(|a| a.1.clone());
    // "From": the anchor's date (and time on intraday charts), local time.
    let from = adw::EntryRow::builder().use_markup(false).title("From (YYYY-MM-DD HH:MM)").show_apply_button(true).visible(cur == "date").build();
    if let Some(t) = vw["date"].as_f64() {
        if let Ok(d) = glib::DateTime::from_unix_local(t as i64) {
            from.set_text(&d.format("%Y-%m-%d %H:%M").map(|s| s.to_string()).unwrap_or_default());
        }
    }
    {
        let send = send.clone();
        from.connect_apply(move |r| {
            let text = r.text();
            let mut parts = text.trim().split([' ', 'T']);
            let date: Vec<i32> = parts.next().unwrap_or("").split('-').filter_map(|x| x.parse().ok()).collect();
            let time: Vec<i32> = parts.next().unwrap_or("0:0").split(':').filter_map(|x| x.parse().ok()).collect();
            if date.len() != 3 {
                r.add_css_class("error");
                return;
            }
            r.remove_css_class("error");
            let (h, m) = (time.first().copied().unwrap_or(0), time.get(1).copied().unwrap_or(0));
            if let Ok(d) = glib::DateTime::from_local(date[0], date[1], date[2], h, m, 0.0) {
                send(json!({"anchor": format!("t:{}", d.to_unix())}));
            }
        });
    }
    {
        let (send, from2) = (send.clone(), from.clone());
        from.add_suffix(&crate::dates::presets_button(move |t| {
            from2.set_text(&crate::dates::format(t, true));
            send(json!({"anchor": format!("t:{t}")}));
        }));
    }
    {
        let (send, from) = (send.clone(), from.clone());
        g.add(&combo("Anchor", titles, cur_title.as_deref(), move |t| {
            let Some(a) = anchors.iter().find(|a| a.1 == t) else { return };
            from.set_visible(a.0 == "date");
            send(json!({"anchor": if a.0.is_empty() { Value::Null } else { json!(a.0) }}));
        }));
    }
    g.add(&from);
    let bands: Rc<std::cell::RefCell<Vec<bool>>> = Rc::new(std::cell::RefCell::new((0..3).map(|k| vw["bands"][k] == true).collect()));
    for k in 0..3 {
        let m = vw["multiples"][k].as_f64().unwrap_or((k + 1) as f64);
        let row = adw::SwitchRow::builder().use_markup(false).title(format!("Band ±{m}σ")).active(bands.borrow()[k]).build();
        let (send, bands) = (send.clone(), bands.clone());
        row.connect_active_notify(move |r| {
            bands.borrow_mut()[k] = r.is_active();
            send(json!({"bands": *bands.borrow()}));
        });
        g.add(&row);
    }
    let fill = adw::SwitchRow::builder().use_markup(false).title("Band Fill").subtitle("Inner Band").active(vw["fill"] == true).build();
    {
        let send = send.clone();
        fill.connect_active_notify(move |r| send(json!({"fill": r.is_active()})));
    }
    g.add(&fill);
}

/// Net dollar volume: the mode, which venues count, the outlier filter, and the venues' note as the group's caption.
fn net_volume_rows(state: &Shared, ui: &Rc<Ui>, id: &str, st: &Value, g: &adw::PreferencesGroup) {
    let nv = &st["nv"];
    if !nv.is_object() {
        return;
    }
    let send = {
        let (state, ui, id) = (state.clone(), ui.clone(), id.to_string());
        Rc::new(move |mut v: Value| {
            v["cmd"] = json!("updateStudy");
            v["id"] = json!(id);
            cmd(&state, &ui, v);
        })
    };
    let modes: Vec<(String, String)> = st["nvModes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| match m {
            Value::Array(a) => (a.first().and_then(Value::as_str).unwrap_or("").to_string(), a.get(1).and_then(Value::as_str).unwrap_or("").to_string()),
            _ => (m["name"].as_str().unwrap_or("").to_string(), m["title"].as_str().unwrap_or("").to_string()),
        })
        .collect();
    if !modes.is_empty() {
        let titles: Vec<String> = modes.iter().map(|m| m.1.clone()).collect();
        let cur = modes.iter().find(|m| Some(m.0.as_str()) == nv["mode"].as_str()).map(|m| m.1.clone());
        let send = send.clone();
        g.add(&combo("Mode", titles, cur.as_deref(), move |t| {
            if let Some(m) = modes.iter().find(|m| m.1 == t) {
                send(json!({"nv": {"mode": m.0}}));
            }
        }));
    }
    for (key, title, subtitle) in [
        ("allVenues", "All Venues", "Sum the coin's volume across exchanges"),
        ("perps", "Include perpetual futures", ""),
        ("dropOutliers", "Drop Outliers", "Leave out a venue's bar far above the others (wash trading)"),
    ] {
        let row = adw::SwitchRow::builder().use_markup(false).title(title).subtitle(subtitle).active(nv[key].as_bool().unwrap_or(false)).build();
        let send = send.clone();
        row.connect_active_notify(move |r| send(json!({"nv": {key: r.is_active()}})));
        g.add(&row);
    }
    let data = state.borrow_mut().s.command(&json!({"cmd":"netVolume","id":id}));
    let note = data["note"].as_str().map(String::from).unwrap_or_else(|| if data["loaded"] == true { String::new() } else { "Loading venue data…".into() });
    if !note.is_empty() {
        g.set_description(Some(&crate::esc(&note)));
    }
    // Each venue counted or left out by hand, with a switch to leave it out (or back in).
    let excluded: Vec<String> = strings(&nv["excluded"]);
    let mut venues: Vec<String> = vec![];
    for r in data["venues"].as_array().into_iter().flatten() {
        for v in r["counted"].as_array().into_iter().flatten().chain(r["leftOut"].as_array().into_iter().flatten()) {
            if let Some(v) = v.as_str() {
                if !venues.iter().any(|x| x == v) {
                    venues.push(v.to_string());
                }
            }
        }
    }
    for v in &excluded {
        if !venues.contains(v) {
            venues.push(v.clone());
        }
    }
    if venues.is_empty() {
        return;
    }
    let row = adw::ExpanderRow::builder().use_markup(false).title("Venues").subtitle(format!("{} counted", venues.iter().filter(|v| !excluded.contains(v)).count())).build();
    let excluded = Rc::new(std::cell::RefCell::new(excluded));
    for v in venues {
        let sw = adw::SwitchRow::builder().use_markup(false).title(&v).active(!excluded.borrow().contains(&v)).build();
        let (send, excluded) = (send.clone(), excluded.clone());
        sw.connect_active_notify(move |r| {
            {
                let mut e = excluded.borrow_mut();
                e.retain(|x| x != &v);
                if !r.is_active() {
                    e.push(v.clone());
                }
            }
            send(json!({"nv": {"excluded": *excluded.borrow()}}));
        });
        row.add_row(&sw);
    }
    g.add(&row);
}

fn fill_averages(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage) {
    fill_averages_into(state, ui, page, &Rc::new(Default::default()));
}

fn fill_averages_into(state: &Shared, ui: &Rc<Ui>, page: &adw::PreferencesPage, groups: &Groups) {
    let (page, groups) = (page.clone(), groups.clone());
        clear(&page, &mut groups.borrow_mut());
        let kinds: Vec<String> = state.borrow_mut().s.command(&json!({"cmd":"maKinds"})).as_array().map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect()).unwrap_or_default();
        let list = Rc::new(std::cell::RefCell::new(state.borrow_mut().s.command(&json!({"cmd":"averages"})).as_array().cloned().unwrap_or_default()));
        let g = adw::PreferencesGroup::builder().title("Moving Averages").description("Drawn on the price chart, in this order.").build();
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let add = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).tooltip_text("Add Moving Average").build();
        let reset = gtk::Button::builder().label("Reset to Defaults").css_classes(["flat"]).build();
        actions.append(&reset);
        actions.append(&add);
        g.set_header_suffix(Some(&actions));
        let push: Rc<dyn Fn(bool)> = {
            let (state, ui, list, page2, groups2) = (state.clone(), ui.clone(), list.clone(), page.clone(), groups.clone());
            Rc::new(move |structural| {
                cmd(&state, &ui, json!({"cmd":"setAverages","averages":*list.borrow()}));
                if structural {
                    {
                        let (state, ui, page, groups) = (state.clone(), ui.clone(), page2.clone(), groups2.clone());
                        glib::idle_add_local_once(move || fill_averages_into(&state, &ui, &page, &groups));
                    }
                }
            })
        };
        let n = list.borrow().len();
        for i in 0..n {
            let ma = list.borrow()[i].clone();
            let title = |m: &Value| format!("{} {}", m["kind"].as_str().unwrap_or(""), m["length"]);
            let row = adw::ExpanderRow::builder().use_markup(false).title(title(&ma)).build();
            let set: Rc<dyn Fn(&str, Value)> = {
                let (list, push, row) = (list.clone(), push.clone(), row.clone());
                Rc::new(move |k: &str, v: Value| {
                    list.borrow_mut()[i][k] = v;
                    row.set_title(&title(&list.borrow()[i]));
                    push(false);
                })
            };
            let color = {
                let set = set.clone();
                color_button(ma["colorHex"].as_str().unwrap_or("#2962FF"), move |c| set("colorHex", json!(c)))
            };
            let del = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).valign(gtk::Align::Center).tooltip_text("Remove").build();
            {
                let (list, push) = (list.clone(), push.clone());
                del.connect_clicked(move |_| {
                    list.borrow_mut().remove(i);
                    push(true);
                });
            }
            row.add_prefix(&color);
            row.add_suffix(&del);
            {
                let set = set.clone();
                row.add_row(&combo("Type", kinds.clone(), ma["kind"].as_str(), move |k| set("kind", json!(k))));
            }
            let len = adw::SpinRow::builder().use_markup(false).title("Length").adjustment(&gtk::Adjustment::new(ma["length"].as_f64().unwrap_or(20.0), 1.0, 2000.0, 1.0, 10.0, 0.0)).build();
            {
                let set = set.clone();
                len.connect_value_notify(move |r| set("length", json!(r.value() as u64)));
            }
            row.add_row(&len);
            {
                let set = set.clone();
                let sources: Vec<String> = ["close", "open", "high", "low", "hl2", "hlc3", "ohlc4"].iter().map(|s| s.to_string()).collect();
                row.add_row(&combo("Source", sources, Some(ma["source"].as_str().unwrap_or("close")), move |s| set("source", json!(s))));
            }
            let off = adw::SpinRow::builder().use_markup(false).title("Offset").adjustment(&gtk::Adjustment::new(ma["offset"].as_f64().unwrap_or(0.0), -500.0, 500.0, 1.0, 10.0, 0.0)).build();
            {
                let set = set.clone();
                off.connect_value_notify(move |r| set("offset", json!(r.value() as i64)));
            }
            row.add_row(&off);
            let width = adw::SpinRow::builder().use_markup(false).title("Width").digits(1).adjustment(&gtk::Adjustment::new(ma["width"].as_f64().unwrap_or(1.2), 0.5, 6.0, 0.5, 1.0, 0.0)).build();
            {
                let set = set.clone();
                width.connect_value_notify(move |r| set("width", json!(r.value())));
            }
            row.add_row(&width);
            let dashed = adw::SwitchRow::builder().use_markup(false).title("Dashed").active(ma["dashed"].as_bool().unwrap_or(false)).build();
            {
                let set = set.clone();
                dashed.connect_active_notify(move |r| set("dashed", json!(r.is_active())));
            }
            row.add_row(&dashed);
            row.set_expanded(i == 0 && std::env::var("CHARTIZER_POPUP").is_ok());
            g.add(&row);
        }
        {
            let (list, push) = (list.clone(), push.clone());
            add.connect_clicked(move |_| {
                list.borrow_mut().push(json!({"kind":"SMA","length":20,"colorHex":"#2962FF"}));
                push(true);
            });
        }
        {
            let (state, ui, page2, groups2) = (state.clone(), ui.clone(), page.clone(), groups.clone());
            reset.connect_clicked(move |_| {
                cmd(&state, &ui, json!({"cmd":"resetAverages"}));
                {
                    let (state, ui, page, groups) = (state.clone(), ui.clone(), page2.clone(), groups2.clone());
                    glib::idle_add_local_once(move || fill_averages_into(&state, &ui, &page, &groups));
                }
            });
        }
        page.add(&g);
        groups.borrow_mut().push(g);
}
