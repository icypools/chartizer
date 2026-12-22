//! Custom themes (Theme.swift CustomThemes, ThemeEditor.swift): made from a theme family, every color editable,
//! rename, duplicate, reset, delete, export to a file and import from one. The themes live in the core (cz_call
//! `theme*` functions) and are saved to themes.json beside prefs.json, in the Mac app's shape.
//! Debug hooks: CHARTIZER_THEME_DEMO=1 (a sample custom theme, picked, not saved), CHARTIZER_POPUP=theme-edit.

use crate::{config_dir, env, prefs, Shared, Ui};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

fn path() -> std::path::PathBuf {
    config_dir().join("themes.json")
}

/// A word of the theme list and editor, the core's (theme.rs `ui_words`).
fn w(k: &str) -> String {
    chartizer_core::theme::ui_words()[k].as_str().unwrap_or_default().to_string()
}

fn call(v: Value) -> Value {
    chartizer_ffi::call(&v)
}

/// themes.json at start.
pub fn load() {
    let file = crate::user_read(path()).unwrap_or_else(|| "[]".into());
    call(json!({"fn":"themesLoad","file": file}));
}

/// Debug hook: CHARTIZER_THEME_DEMO=1 adds a sample custom theme and picks it (CI screenshots; not saved).
pub fn demo_hook(state: &Shared) {
    if env("CHARTIZER_THEME_DEMO").is_none() {
        return;
    }
    let r = call(json!({"fn":"themeDemo"}));
    prefs::apply_all(state, &r["prefs"]);
}

/// Runs an edit: saves themes.json and redraws the charts (a theme just made is picked, a deleted one in use falls
/// back to Paper). Errors
/// show as a toast and give None.
fn edit(state: &Shared, ui: &Rc<Ui>, dialog: &adw::PreferencesDialog, req: Value) -> Option<Value> {
    let r = call(req);
    if let Some(e) = r["error"].as_str() {
        dialog.add_toast(crate::toast(e));
        return None;
    }
    if let Some(f) = r["file"].as_str() {
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(path(), f);
        crate::undo::changed();
    }
    prefs::set(state, ui, if r["prefs"].is_object() { r["prefs"].clone() } else { json!({}) });
    ui.area.queue_draw();
    Some(r)
}

fn refill_later(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>, then_edit: Option<String>) {
    let (d, state, ui) = (dialog.clone(), state.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        prefs::fill(&d, &state, &ui);
        if let Some(id) = then_edit {
            editor(&d, &state, &ui, id);
        }
    });
}

/// The Settings window's "Custom Themes" group: each theme (opens its editor), a new one from a family, import.
pub fn group(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(w("customThemes")).description(w("customHelp")).build();
    let list = call(json!({"fn":"themesList"}));
    for t in list["themes"].as_array().into_iter().flatten() {
        let id = t["id"].as_str().unwrap_or("").to_string();
        let row = adw::ActionRow::builder().use_markup(false).title(t["name"].as_str().unwrap_or("")).subtitle(w("customTheme")).activatable(true).build();
        for v in ["light", "dark"] {
            let sw = gtk::Box::builder().width_request(16).height_request(16).valign(gtk::Align::Center).build();
            sw.set_tooltip_text(Some(&w(v)));
            swatch(&sw, t[v]["background"].as_str().unwrap_or("#FFFFFF"), t[v]["up"].as_str().unwrap_or("#089981"));
            row.add_suffix(&sw);
        }
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (d, state, ui) = (dialog.clone(), state.clone(), ui.clone());
        row.connect_activated(move |_| editor(&d, &state, &ui, id.clone()));
        g.add(&row);
    }
    // New theme from a family (built-in or custom).
    let choices = state.borrow_mut().s.command(&json!({"cmd":"choices"}));
    let fams: Vec<(String, String)> = choices["families"].as_array().into_iter().flatten().map(|f| (f["id"].as_str().unwrap_or("").to_string(), f["name"].as_str().unwrap_or("").to_string())).collect();
    let names: Vec<&str> = fams.iter().map(|f| f.1.as_str()).collect();
    let from = adw::ComboRow::builder().use_markup(false).title(w("newFrom")).model(&gtk::StringList::new(&names)).build();
    if let Some(i) = choices["families"].as_array().and_then(|a| a.iter().position(|f| f["current"] == true)) {
        from.set_selected(i as u32);
    }
    let create = gtk::Button::builder().label(w("create")).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    {
        let (d, state, ui, from) = (dialog.clone(), state.clone(), ui.clone(), from.clone());
        create.connect_clicked(move |_| {
            let base = fams.get(from.selected() as usize).map(|f| f.0.clone()).unwrap_or_else(|| "paper".into());
            if let Some(r) = edit(&state, &ui, &d, json!({"fn":"themeCreate","name": w("defaultName"),"from": base})) {
                refill_later(&d, &state, &ui, r["theme"]["id"].as_str().map(str::to_string));
            }
        });
    }
    from.add_suffix(&create);
    g.add(&from);
    let import = gtk::Button::builder().label(w("import")).css_classes(["flat"]).build();
    {
        let (d, state, ui) = (dialog.clone(), state.clone(), ui.clone());
        import.connect_clicked(move |_| import_file(&d, &state, &ui));
    }
    g.set_header_suffix(Some(&import));
    g
}

/// A small two-color square: background with an up-candle stripe.
fn swatch(b: &gtk::Box, bg: &str, up: &str) {
    let css = gtk::CssProvider::new();
    css.load_from_string(&format!("box {{ background: linear-gradient(90deg, {bg} 60%, {up} 60%); border-radius: 4px; border: 1px solid alpha(currentColor, 0.25); }}"));
    #[allow(deprecated)]
    b.style_context().add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

fn json_filter() -> gio::ListStore {
    let f = gtk::FileFilter::new();
    f.set_name(Some(&w("fileType")));
    f.add_suffix("json");
    f.add_mime_type("application/json");
    let l = gio::ListStore::new::<gtk::FileFilter>();
    l.append(&f);
    l
}

fn import_file(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>) {
    let fd = gtk::FileDialog::builder().title(w("importTitle")).filters(&json_filter()).build();
    let (d, state, ui2) = (dialog.clone(), state.clone(), ui.clone());
    fd.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(text) = file.path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            d.add_toast(crate::toast(&w("readFailed")));
            return;
        };
        if let Some(r) = edit(&state, &ui2, &d, json!({"fn":"themeImport","text": text})) {
            d.add_toast(crate::toast(&w("imported").replace("{name}", r["theme"]["name"].as_str().unwrap_or(""))));
            refill_later(&d, &state, &ui2, r["theme"]["id"].as_str().map(str::to_string));
        }
    });
}

fn export_file(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, id: &str) {
    let r = call(json!({"fn":"themeExport","id": id}));
    let (Some(text), Some(name)) = (r["text"].as_str().map(str::to_string), r["name"].as_str()) else { return };
    let fd = gtk::FileDialog::builder().title(w("exportTitle")).initial_name(format!("{name}.json")).filters(&json_filter()).build();
    let d = dialog.clone();
    fd.save(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        match file.path().map(|p| std::fs::write(p, &text)) {
            Some(Ok(())) => d.add_toast(crate::toast(&w("exported"))),
            _ => d.add_toast(crate::toast(&w("saveFailed"))),
        }
    });
}

fn confirm(dialog: &adw::PreferencesDialog, heading: &str, body: &str, action: &str, then: impl Fn() + 'static) {
    let a = adw::AlertDialog::new(Some(heading), Some(body));
    let cancel = w("cancel");
    a.add_responses(&[("cancel", cancel.as_str()), ("ok", action)]);
    a.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    a.set_default_response(Some("cancel"));
    a.connect_response(None, move |_, r| {
        if r == "ok" {
            then();
        }
    });
    a.present(Some(dialog));
}

/// Deletes a theme once confirmed, then runs `then`.
fn ask_delete(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>, id: &str, then: impl Fn() + 'static) {
    let (d, state, ui, id) = (dialog.clone(), state.clone(), ui.clone(), id.to_string());
    let name = call(json!({"fn": "themesList"}))["themes"].as_array().and_then(|a| a.iter().find(|t| t["id"] == id.as_str()).and_then(|t| t["name"].as_str().map(String::from))).unwrap_or_default();
    confirm(dialog, &w("deleteTitle").replace("{name}", &name), &w("deleteBody"), &w("deleteButton"), move || {
        if edit(&state, &ui, &d, json!({"fn":"themeDelete","id": id})).is_some() {
            then();
        }
    });
}

/// A tile's menu (the core's), on a right click or a long press; its actions run in Settings > Appearance.
fn tile_menu(tile: &gtk::Button, state: &Shared, ui: &Rc<Ui>, f: &Value) {
    let a = gio::SimpleAction::new("run", Some(glib::VariantTy::STRING));
    let text = |k: &str| f[k].as_str().unwrap_or("").to_string();
    let (state, ui, at, id, name) = (state.clone(), ui.clone(), tile.downgrade(), text("id"), text("name"));
    a.connect_activate(move |_, v| {
        let act = v.and_then(|v| v.get::<String>()).unwrap_or_default();
        if let Some(p) = at.upgrade().and_then(|b| b.ancestor(gtk::Popover::static_type())).and_downcast::<gtk::Popover>() {
            p.popdown();
        }
        let (state, ui, id, name) = (state.clone(), ui.clone(), id.clone(), name.clone());
        glib::idle_add_local_once(move || {
            let d = prefs::open_dialog(&state, &ui);
            d.set_visible_page_name("appearance");
            let made = |req: Value| {
                if let Some(r) = edit(&state, &ui, &d, req) {
                    refill_later(&d, &state, &ui, r["theme"]["id"].as_str().map(str::to_string));
                }
            };
            match act.as_str() {
                "edit" => editor(&d, &state, &ui, id),
                "duplicate" => made(json!({"fn":"themeDuplicate","id": id})),
                "customize" => made(json!({"fn":"themeCreate","name": w("copyName").replace("{name}", &name),"from": id})),
                "export" => export_file(&d, &ui, &id),
                "delete" => {
                    let (d2, state2, ui2) = (d.clone(), state.clone(), ui.clone());
                    ask_delete(&d, &state, &ui, &id, move || refill_later(&d2, &state2, &ui2, None));
                }
                _ => {}
            }
        });
    });
    let group = gio::SimpleActionGroup::new();
    group.add_action(&a);
    tile.insert_action_group("tile", Some(&group));
    let menu = crate::lists::core_menu(&f["menu"], &|it| Some(("tile.run".into(), it["id"].as_str()?.to_string())));
    crate::lists::menu_on(tile, move |tile, x, y| crate::lists::popup_menu(tile, &menu, x, y));
}

/// Debug hook (CHARTIZER_POPUP=theme-edit): Settings with the editor open on the theme in use if custom, else the
/// first custom theme, else the sample theme.
pub fn open_editor_hook(state: &Shared, ui: &Rc<Ui>) {
    let current = state.borrow().s.chart.theme.family().to_string();
    let list = call(json!({"fn":"themesList"}));
    let ids: Vec<String> = list["themes"].as_array().into_iter().flatten().filter_map(|t| t["id"].as_str().map(str::to_string)).collect();
    let id = if ids.contains(&current) {
        current
    } else if let Some(f) = ids.first() {
        f.clone()
    } else {
        call(json!({"fn":"themeDemo"}))["theme"]["id"].as_str().unwrap_or("").to_string()
    };
    let d = prefs::open_dialog(state, ui);
    editor(&d, state, ui, id);
}

/// The editor, as a page over the Settings window. Changes save as they're made; editing a variant shows it on the
/// chart (the appearance switches while editing and goes back when the editor closes).
pub fn editor(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>, id: String) {
    let page = adw::NavigationPage::builder().title(w("edit")).build();
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    tb.add_top_bar(&header);
    page.set_child(Some(&tb));
    let dark = Rc::new(Cell::new(state.borrow().s.is_dark()));
    let saved_appearance = state.borrow().s.prefs.appearance.clone();

    // Menu: duplicate, export, reset colors, delete.
    let pop = gtk::Popover::new();
    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    pop.set_child(Some(&menu));
    let item = |label: &str, f: Box<dyn Fn()>| {
        let b = gtk::Button::builder().label(label).css_classes(["flat"]).build();
        if let Some(l) = b.child().and_downcast::<gtk::Label>() {
            l.set_xalign(0.0);
        }
        let pop = pop.clone();
        b.connect_clicked(move |_| {
            pop.popdown();
            f();
        });
        menu.append(&b);
    };
    {
        let (d, state, ui, id) = (dialog.clone(), state.clone(), ui.clone(), id.clone());
        item(
            &w("duplicate"),
            Box::new(move || {
                if let Some(r) = edit(&state, &ui, &d, json!({"fn":"themeDuplicate","id": id})) {
                    d.pop_subpage();
                    let (d, state, ui) = (d.clone(), state.clone(), ui.clone());
                    let nid = r["theme"]["id"].as_str().unwrap_or("").to_string();
                    crate::ci::after(std::time::Duration::from_millis(300), move || editor(&d, &state, &ui, nid));
                }
            }),
        );
    }
    {
        let (d, ui, id) = (dialog.clone(), ui.clone(), id.clone());
        item(&w("export"), Box::new(move || export_file(&d, &ui, &id)));
    }
    let content: Rc<dyn Fn()> = {
        let (d, state, ui, id, tb, dark, page) = (dialog.clone(), state.clone(), ui.clone(), id.clone(), tb.clone(), dark.clone(), page.clone());
        Rc::new(move || fill_editor(&d, &state, &ui, &id, &tb, &dark, &page))
    };
    {
        let (d, state, ui, id, content) = (dialog.clone(), state.clone(), ui.clone(), id.clone(), content.clone());
        item(
            &w("reset"),
            Box::new(move || {
                let (d2, state, ui, id, content) = (d.clone(), state.clone(), ui.clone(), id.clone(), content.clone());
                confirm(&d, &w("resetTitle"), &w("resetBody"), &w("resetButton"), move || {
                    if edit(&state, &ui, &d2, json!({"fn":"themeReset","id": id})).is_some() {
                        content();
                    }
                });
            }),
        );
    }
    {
        let (d, state, ui, id) = (dialog.clone(), state.clone(), ui.clone(), id.clone());
        item(
            &w("delete"),
            Box::new(move || {
                let d2 = d.clone();
                ask_delete(&d, &state, &ui, &id, move || {
                    d2.pop_subpage();
                });
            }),
        );
    }
    let mb = gtk::MenuButton::builder().icon_name("view-more-symbolic").popover(&pop).tooltip_text(w("actions")).build();
    header.pack_end(&mb);
    content();

    // Closing: the appearance as it was, and the Settings page with any new name.
    {
        let (d, state, ui) = (dialog.clone(), state.clone(), ui.clone());
        page.connect_hidden(move |_| {
            if state.borrow().s.prefs.appearance != saved_appearance {
                prefs::set(&state, &ui, json!({"appearance": saved_appearance}));
            }
            refill_later(&d, &state, &ui, None);
        });
    }
    dialog.push_subpage(&page);
}

#[allow(clippy::too_many_arguments)]
fn fill_editor(dialog: &adw::PreferencesDialog, state: &Shared, ui: &Rc<Ui>, id: &str, tb: &adw::ToolbarView, dark: &Rc<Cell<bool>>, page: &adw::NavigationPage) {
    let list = call(json!({"fn":"themesList"}));
    let Some(t) = list["themes"].as_array().into_iter().flatten().find(|t| t["id"] == id).cloned() else {
        dialog.pop_subpage();
        return;
    };
    page.set_title(t["name"].as_str().unwrap_or_default());
    let vkey = if dark.get() { "dark" } else { "light" };
    let variant = &t[vkey];
    let p = adw::PreferencesPage::new();

    let top = adw::PreferencesGroup::builder().description(w("note")).build();
    let name = adw::EntryRow::builder().use_markup(false).title(w("name")).text(t["name"].as_str().unwrap_or("")).build();
    {
        let (d, state, ui, id, page) = (dialog.clone(), state.clone(), ui.clone(), id.to_string(), page.clone());
        let saved = std::cell::RefCell::new(name.text().to_string());
        let rename = Rc::new(move |e: &adw::EntryRow| {
            if e.text().as_str() == saved.borrow().as_str() {
                return;
            }
            if let Some(r) = edit(&state, &ui, &d, json!({"fn":"themeRename","id": id,"name": e.text().to_string()})) {
                let n = r["theme"]["name"].as_str().unwrap_or("");
                *saved.borrow_mut() = n.to_string();
                e.set_text(n);
                page.set_title(n);
            }
        });
        // Saved with Enter, when the field is left, and when the editor closes.
        let r = rename.clone();
        name.connect_entry_activated(move |e| r(e));
        let focus = gtk::EventControllerFocus::new();
        let (r, e) = (rename.clone(), name.downgrade());
        focus.connect_leave(move |_| if let Some(e) = e.upgrade() { r(&e) });
        name.add_controller(focus);
        name.connect_unmap(move |e| rename(e));
    }
    top.add(&name);
    let which = adw::ComboRow::builder().use_markup(false).title(w("editing")).model(&gtk::StringList::new(&[&w("light"), &w("dark")])).selected(dark.get() as u32).build();
    {
        let (d, state, ui, id, tb, dark, page) = (dialog.clone(), state.clone(), ui.clone(), id.to_string(), tb.clone(), dark.clone(), page.clone());
        which.connect_selected_notify(move |r| {
            let want = r.selected() == 1;
            dark.set(want);
            if state.borrow().s.is_dark() != want {
                prefs::set(&state, &ui, json!({"appearance": if want { "dark" } else { "light" }}));
            }
            let (d, state, ui, id, tb, dark, page) = (d.clone(), state.clone(), ui.clone(), id.clone(), tb.clone(), dark.clone(), page.clone());
            glib::idle_add_local_once(move || fill_editor(&d, &state, &ui, &id, &tb, &dark, &page));
        });
    }
    top.add(&which);
    let in_use = {
        let s = &state.borrow().s;
        s.prefs.light_theme == t["light"]["id"].as_str().unwrap_or("") && s.prefs.dark_theme == t["dark"]["id"].as_str().unwrap_or("")
    };
    let use_row = adw::ActionRow::builder().use_markup(false).title(w("use")).subtitle(w(if in_use { "inUseBoth" } else { "useHelp" })).build();
    if !in_use {
        let b = gtk::Button::builder().label(w("useButton")).valign(gtk::Align::Center).build();
        let (state, ui, l, dk, row) = (state.clone(), ui.clone(), t["light"]["id"].clone(), t["dark"]["id"].clone(), use_row.clone());
        b.connect_clicked(move |b| {
            prefs::set(&state, &ui, json!({"lightTheme": l, "darkTheme": dk}));
            row.set_subtitle(&w("inUseBoth"));
            b.set_visible(false);
        });
        use_row.add_suffix(&b);
    }
    top.add(&use_row);
    let mono = adw::SwitchRow::builder().use_markup(false).title(w("monospaced")).active(variant["monospaced"].as_bool().unwrap_or(false)).build();
    {
        let (d, state, ui, id, dark) = (dialog.clone(), state.clone(), ui.clone(), id.to_string(), dark.clone());
        mono.connect_active_notify(move |r| {
            edit(&state, &ui, &d, json!({"fn":"themeSetMonospaced","id": id,"dark": dark.get(),"on": r.is_active()}));
        });
    }
    top.add(&mono);
    p.add(&top);

    let set_color = {
        let (d, state, ui, id, dark) = (dialog.clone(), state.clone(), ui.clone(), id.to_string(), dark.clone());
        Rc::new(move |key: &str, c: String| {
            edit(&state, &ui, &d, json!({"fn":"themeSetColor","id": id,"dark": dark.get(),"key": key,"color": c}));
        })
    };
    for grp in list["colorKeys"].as_array().into_iter().flatten() {
        let title = grp["group"].as_str().unwrap_or("");
        let g = adw::PreferencesGroup::builder().title(crate::esc(title)).build();
        let keys: Vec<(String, String)> = grp["keys"].as_array().into_iter().flatten().map(|k| (k["key"].as_str().unwrap_or("").to_string(), k["title"].as_str().unwrap_or("").to_string())).collect();
        // Moving averages and series: a row of swatches; the named colors: one row each.
        if grp["swatches"] == true {
            let flow = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(8).min_children_per_line(4).column_spacing(6).row_spacing(6).build();
            for (k, kt) in keys {
                let set_color = set_color.clone();
                let key = k.clone();
                let b = crate::settings::color_button(variant["colors"][&k].as_str().unwrap_or("#888888"), move |c| set_color(&key, c));
                b.set_tooltip_text(Some(&kt));
                flow.insert(&b, -1);
            }
            g.add(&flow);
        } else {
            for (k, kt) in keys {
                let row = adw::ActionRow::builder().use_markup(false).title(kt.as_str()).build();
                let set_color = set_color.clone();
                let key = k.clone();
                row.add_suffix(&crate::settings::color_button(variant["colors"][&k].as_str().unwrap_or("#888888"), move |c| set_color(&key, c)));
                g.add(&row);
            }
        }
        p.add(&g);
    }
    tb.set_content(Some(&p));
}

/// A theme's small sample chart, the core's drawing.
fn preview(id: &str) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::builder().content_width(62).content_height(44).hexpand(true).build();
    if let Some(t) = chartizer_core::theme::lookup(id) {
        a.set_draw_func(move |_, cr, w, h| crate::paint::paint(cr, &chartizer_core::theme_preview::ops(&t, w as f64, h as f64)));
    }
    a
}

/// The theme picker of the chart style settings (ThemePicker): the appearance (system, light, dark), then every
/// theme as a tile, its light variant on the left and its dark one on the right; a click picks both. `changed` runs
/// after a pick (the popover fills itself again). Custom themes are made and edited in Settings > Appearance.
pub fn picker(state: &Shared, ui: &Rc<Ui>, changed: Rc<dyn Fn()>) -> gtk::Box {
    thread_local! { static CSS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    if !CSS.with(|c| c.replace(true)) {
        let p = gtk::CssProvider::new();
        p.load_from_string(".theme-tile { padding: 3px; } .theme-tile .theme-art { border-radius: 6px; border: 1px solid alpha(currentColor, 0.25); } .theme-tile.picked .theme-art { border: 2px solid @accent_color; } .theme-tile.picked label { color: @accent_color; } .theme-half { border: 2px solid transparent; } .theme-half.picked { border-color: @accent_color; }");
        if let Some(d) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    }
    let choices = state.borrow_mut().s.command(&json!({"cmd":"choices"}));
    let mode = state.borrow().s.prefs.appearance.clone();
    let out = gtk::Box::new(gtk::Orientation::Vertical, 8);
    out.append(&gtk::Label::builder().label(w("theme")).xalign(0.0).css_classes(["heading"]).build());
    // Appearance: one of three, side by side.
    let modes = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).homogeneous(true).css_classes(["linked"]).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for a in choices["appearances"].as_array().into_iter().flatten() {
        let (id, title) = (a[0].as_str().unwrap_or("").to_string(), a[1].as_str().unwrap_or(""));
        let b = gtk::ToggleButton::builder().label(title).active(mode == id).build();
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => first = Some(b.clone()),
        }
        let (state, ui, changed) = (state.clone(), ui.clone(), changed.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                prefs::set(&state, &ui, json!({"appearance": id}));
                changed();
            }
        });
        modes.append(&b);
    }
    out.append(&modes);
    out.append(&gtk::Label::builder().label(choices["note"].as_str().unwrap_or_default()).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).build());
    let grid = gtk::Grid::builder().column_spacing(6).row_spacing(6).column_homogeneous(true).build();
    for (i, f) in choices["families"].as_array().into_iter().flatten().enumerate() {
        let (light, dark) = (f["light"].as_str().unwrap_or("").to_string(), f["dark"].as_str().unwrap_or("").to_string());
        let name = f["name"].as_str().unwrap_or("");
        let art = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).homogeneous(true).overflow(gtk::Overflow::Hidden).css_classes(["theme-art"]).build();
        // The light theme and the dark one can be of two families: each half in use has its own outline then.
        for (id, half) in [(&light, "lightPicked"), (&dark, "darkPicked")] {
            let p = preview(id);
            p.add_css_class("theme-half");
            if f[half] == true && f["picked"] != true {
                p.add_css_class("picked");
            }
            art.append(&p);
        }
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 3);
        tile.append(&art);
        tile.append(&gtk::Label::builder().label(name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption"]).build());
        let b = gtk::Button::builder().child(&tile).tooltip_text(f["tile"].as_str().unwrap_or_default()).css_classes(["flat", "theme-tile"]).build();
        if f["picked"] == true {
            b.add_css_class("picked");
        }
        tile_menu(&b, state, ui, f);
        let (state, ui, changed) = (state.clone(), ui.clone(), changed.clone());
        b.connect_clicked(move |_| {
            prefs::set(&state, &ui, json!({"lightTheme": light, "darkTheme": dark}));
            changed();
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    out.append(&grid);
    let reset = gtk::Button::builder().label(w("resetToTheme")).tooltip_text(w("resetToThemeHelp")).css_classes(["flat"]).halign(gtk::Align::Start).build();
    let (state, ui) = (state.clone(), ui.clone());
    reset.connect_clicked(move |_| {
        state.borrow_mut().s.command(&json!({"cmd": "resetColors"}));
        crate::settings::save(&state);
        crate::grid::sync_ui(&state, &ui);
        changed();
    });
    out.append(&reset);
    out
}
