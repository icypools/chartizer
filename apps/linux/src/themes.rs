//! Custom themes (Theme.swift CustomThemes, ThemeEditor.swift): made from a theme family, every color editable,
//! rename, duplicate, reset, delete, export to a file and import from one. The core keeps them (its `theme*` calls).
//! Debug hooks: CHARTIZER_THEME_DEMO=1 (a sample custom theme, picked, not saved), CHARTIZER_POPUP=theme-edit.

use crate::app::{pref, set_prefs};
use crate::widgets::{list, text};
use crate::{prefs, w, Ui};
use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

fn call(v: Value) -> Value {
    chartizer_ffi::call(&v)
}

/// Runs an edit (a theme just made is picked, a deleted one in use falls back to Paper). An error shows as a toast and
/// gives None.
fn edit(dialog: &adw::PreferencesDialog, req: Value) -> Option<Value> {
    let r = call(req);
    if let Some(e) = r["error"].as_str() {
        dialog.add_toast(crate::toast(e));
        return None;
    }
    Some(r)
}

/// The id of the theme an edit made.
fn made(r: &Value) -> Option<String> {
    r["theme"]["id"].as_str().map(String::from)
}

fn refill_later(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, then_edit: Option<String>) {
    let (d, ui) = (dialog.clone(), ui.clone());
    glib::idle_add_local_once(move || {
        prefs::fill(&d, &ui);
        if let Some(id) = then_edit {
            editor(&d, &ui, id);
        }
    });
}

/// The Settings window's "Custom Themes" group: each theme (opens its editor), a new one from a family, import.
pub fn group(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(w("themes.customThemes")).description(w("themes.customHelp")).build();
    for t in list(&call(json!({"fn": "themesList"})), "themes") {
        let id = text(t, "id").to_string();
        let row = adw::ActionRow::builder().use_markup(false).title(text(t, "name")).subtitle(w("themes.customTheme")).activatable(true).build();
        for (v, word) in [("light", "themes.light"), ("dark", "themes.dark")] {
            let sw = gtk::Box::builder().width_request(16).height_request(16).valign(gtk::Align::Center).build();
            sw.set_tooltip_text(Some(w(word)));
            swatch(&sw, text(&t[v], "background"), text(&t[v], "up"));
            row.add_suffix(&sw);
        }
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (d, ui) = (dialog.clone(), ui.clone());
        row.connect_activated(move |_| editor(&d, &ui, id.clone()));
        g.add(&row);
    }
    // New theme from a family (built-in or custom).
    let choices = ui.cmd(json!({"cmd":"choices"}));
    let fams: Vec<(String, String)> = list(&choices, "families").map(|f| (text(f, "id").to_string(), text(f, "name").to_string())).collect();
    let names: Vec<&str> = fams.iter().map(|f| f.1.as_str()).collect();
    let from = adw::ComboRow::builder().use_markup(false).title(w("themes.newFrom")).model(&gtk::StringList::new(&names)).build();
    if let Some(i) = list(&choices, "families").position(|f| f["current"] == true) {
        from.set_selected(i as u32);
    }
    let create = gtk::Button::builder().label(w("create")).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    {
        let (d, ui, from) = (dialog.clone(), ui.clone(), from.clone());
        create.connect_clicked(move |_| {
            let base = fams.get(from.selected() as usize).map(|f| f.0.clone());
            if let Some(r) = edit(&d, json!({"fn":"themeCreate","from": base})) {
                refill_later(&d, &ui, made(&r));
            }
        });
    }
    from.add_suffix(&create);
    g.add(&from);
    let import = gtk::Button::builder().label(w("themes.import")).css_classes(["flat"]).build();
    {
        let (d, ui) = (dialog.clone(), ui.clone());
        import.connect_clicked(move |_| import_file(&d, &ui));
    }
    g.set_header_suffix(Some(&import));
    g
}

/// A small two-color square: background with an up-candle stripe.
fn swatch(b: &gtk::Box, bg: &str, up: &str) {
    crate::widgets::style(b, &format!("box {{ background: linear-gradient(90deg, {bg} 60%, {up} 60%); border-radius: 4px; border: 1px solid alpha(currentColor, 0.25); }}"));
}

fn json_filter() -> gio::ListStore {
    let f = gtk::FileFilter::new();
    f.set_name(Some(w("themes.fileType")));
    f.add_suffix("json");
    f.add_mime_type("application/json");
    let l = gio::ListStore::new::<gtk::FileFilter>();
    l.append(&f);
    l
}

fn import_file(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    let fd = gtk::FileDialog::builder().title(w("themes.importTitle")).filters(&json_filter()).build();
    let (d, ui2) = (dialog.clone(), ui.clone());
    fd.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let Some(theme) = file.path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            d.add_toast(crate::toast(w("themes.readFailed")));
            return;
        };
        if let Some(r) = edit(&d, json!({"fn":"themeImport","text": theme})) {
            d.add_toast(crate::toast(&w("themes.imported").replace("{name}", text(&r["theme"], "name"))));
            refill_later(&d, &ui2, made(&r));
        }
    });
}

fn export_file(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, id: &str) {
    let r = call(json!({"fn":"themeExport","id": id}));
    let (Some(text), Some(name)) = (r["text"].as_str().map(str::to_string), r["name"].as_str()) else { return };
    let fd = gtk::FileDialog::builder().title(w("themes.exportTitle")).initial_name(format!("{name}.json")).filters(&json_filter()).build();
    let d = dialog.clone();
    fd.save(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        match file.path().map(|p| std::fs::write(p, &text)) {
            Some(Ok(())) => d.add_toast(crate::toast(w("themes.exported"))),
            _ => d.add_toast(crate::toast(w("themes.saveFailed"))),
        }
    });
}

/// Deletes a theme ("delete") or resets its colors ("reset") once confirmed, then runs `then`.
fn ask_first(what: &'static str, dialog: &adw::PreferencesDialog, id: &str, then: impl Fn() + 'static) {
    let (d, id) = (dialog.clone(), id.to_string());
    let all = call(json!({"fn": "themesList"}));
    let Some(t) = list(&all, "themes").find(|t| t["id"] == id.as_str()) else { return };
    crate::lists::ask_confirm(dialog, &t["ask"][what], move || {
        let run = if what == "delete" { "themeDelete" } else { "themeReset" };
        if edit(&d, json!({"fn": run, "id": id})).is_some() {
            then();
        }
    });
}

/// A tile's menu (the core's), on a right click or a long press; its actions run in Settings > Appearance.
fn tile_menu(tile: &gtk::Button, ui: &Rc<Ui>, f: &Value) {
    let a = gio::SimpleAction::new("run", Some(glib::VariantTy::STRING));
    let (ui, at, id) = (ui.clone(), tile.downgrade(), text(f, "id").to_string());
    a.connect_activate(move |_, v| {
        let act = v.and_then(|v| v.get::<String>()).unwrap_or_default();
        if let Some(p) = at.upgrade().and_then(|b| b.ancestor(gtk::Popover::static_type())).and_downcast::<gtk::Popover>() {
            p.popdown();
        }
        let (ui, id) = (ui.clone(), id.clone());
        glib::idle_add_local_once(move || {
            let d = prefs::open_dialog(&ui);
            d.set_visible_page_name("appearance");
            match act.as_str() {
                "edit" => editor(&d, &ui, id),
                "duplicate" => if let Some(r) = edit(&d, json!({"fn": "themeDuplicate", "id": id})) {
                    refill_later(&d, &ui, made(&r));
                },
                "export" => export_file(&d, &ui, &id),
                "delete" => {
                    let (d2, ui2) = (d.clone(), ui.clone());
                    ask_first("delete", &d, &id, move || refill_later(&d2, &ui2, None));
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
pub fn open_editor_hook(ui: &Rc<Ui>) {
    let choices = ui.cmd(json!({"cmd": "choices"}));
    let current = list(&choices, "families").find(|f| f["current"] == true).map_or("", |f| text(f, "id"));
    let all = call(json!({"fn": "themesList"}));
    let id = list(&all, "themes").find(|t| t["id"] == current).or_else(|| list(&all, "themes").next()).map(|t| text(t, "id").to_string());
    let Some(id) = id.or_else(|| made(&call(json!({"fn": "themeDemo"})))) else { return };
    let d = prefs::open_dialog(ui);
    editor(&d, ui, id);
}

/// The editor, as a page over the Settings window. Changes save as they're made; editing a variant shows it on the
/// chart (the appearance switches while editing and goes back when the editor closes).
pub fn editor(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, id: String) {
    let page = adw::NavigationPage::builder().title(w("themes.edit")).build();
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    tb.add_top_bar(&header);
    page.set_child(Some(&tb));
    let dark = Rc::new(Cell::new(adw::StyleManager::default().is_dark()));
    let saved_appearance = pref("appearance");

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
        let (d, ui, id) = (dialog.clone(), ui.clone(), id.clone());
        item(
            w("duplicate"),
            Box::new(move || {
                if let Some(r) = edit(&d, json!({"fn":"themeDuplicate","id": id})) {
                    d.pop_subpage();
                    let (d, ui) = (d.clone(), ui.clone());
                    let Some(nid) = made(&r) else { return };
                    crate::ci::after(std::time::Duration::from_millis(300), move || editor(&d, &ui, nid));
                }
            }),
        );
    }
    {
        let (d, ui, id) = (dialog.clone(), ui.clone(), id.clone());
        item(w("themes.export"), Box::new(move || export_file(&d, &ui, &id)));
    }
    let content: Rc<dyn Fn()> = {
        let (d, ui, id, tb, dark, page) = (dialog.clone(), ui.clone(), id.clone(), tb.clone(), dark.clone(), page.clone());
        Rc::new(move || fill_editor(&d, &ui, &id, &tb, &dark, &page))
    };
    {
        let (d, id, content) = (dialog.clone(), id.clone(), content.clone());
        item(
            w("themes.reset"),
            Box::new(move || {
                let content = content.clone();
                ask_first("reset", &d, &id, move || content());
            }),
        );
    }
    {
        let (d, id) = (dialog.clone(), id.clone());
        item(
            w("themes.delete"),
            Box::new(move || {
                let d2 = d.clone();
                ask_first("delete", &d, &id, move || {
                    d2.pop_subpage();
                });
            }),
        );
    }
    let mb = gtk::MenuButton::builder().icon_name("view-more-symbolic").popover(&pop).tooltip_text(w("themes.actions")).build();
    header.pack_end(&mb);
    content();

    // Closing: the appearance as it was, and the Settings page with any new name.
    {
        let (d, ui) = (dialog.clone(), ui.clone());
        page.connect_hidden(move |_| {
            if pref("appearance") != saved_appearance {
                set_prefs(json!({"appearance": saved_appearance}));
            }
            refill_later(&d, &ui, None);
        });
    }
    dialog.push_subpage(&page);
}

#[allow(clippy::too_many_arguments)]
fn fill_editor(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, id: &str, tb: &adw::ToolbarView, dark: &Rc<Cell<bool>>, page: &adw::NavigationPage) {
    let all = call(json!({"fn": "themesList"}));
    let Some(t) = list(&all, "themes").find(|t| t["id"] == id) else {
        dialog.pop_subpage();
        return;
    };
    page.set_title(text(t, "name"));
    let vkey = if dark.get() { "dark" } else { "light" };
    let variant = &t[vkey];
    let p = adw::PreferencesPage::new();

    let top = adw::PreferencesGroup::builder().description(w("themes.note")).build();
    let name = adw::EntryRow::builder().use_markup(false).title(w("name")).text(text(t, "name")).build();
    {
        let (d, id, page) = (dialog.clone(), id.to_string(), page.clone());
        let saved = std::cell::RefCell::new(name.text().to_string());
        let rename = Rc::new(move |e: &adw::EntryRow| {
            if e.text().as_str() == saved.borrow().as_str() {
                return;
            }
            if let Some(r) = edit(&d, json!({"fn":"themeRename","id": id,"name": e.text().to_string()})) {
                let n = text(&r["theme"], "name");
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
    let which = adw::ComboRow::builder().use_markup(false).title(w("themes.editing")).model(&gtk::StringList::new(&[w("themes.light"), w("themes.dark")])).selected(dark.get() as u32).build();
    {
        let (d, ui, id, tb, dark, page) = (dialog.clone(), ui.clone(), id.to_string(), tb.clone(), dark.clone(), page.clone());
        which.connect_selected_notify(move |r| {
            let want = r.selected() == 1;
            dark.set(want);
            if adw::StyleManager::default().is_dark() != want {
                set_prefs(json!({"appearance": if want { "dark" } else { "light" }}));
            }
            let (d, ui, id, tb, dark, page) = (d.clone(), ui.clone(), id.clone(), tb.clone(), dark.clone(), page.clone());
            glib::idle_add_local_once(move || fill_editor(&d, &ui, &id, &tb, &dark, &page));
        });
    }
    top.add(&which);
    let choices = ui.cmd(json!({"cmd": "choices"}));
    let in_use = list(&choices, "families").any(|f| f["id"] == *id && f["picked"] == true);
    let use_row = adw::ActionRow::builder().use_markup(false).title(w("themes.use")).subtitle(w(if in_use { "themes.inUseBoth" } else { "themes.useHelp" })).build();
    if !in_use {
        let b = gtk::Button::builder().label(w("themes.useButton")).valign(gtk::Align::Center).build();
        let (l, dk, row) = (t["light"]["id"].clone(), t["dark"]["id"].clone(), use_row.clone());
        b.connect_clicked(move |b| {
            set_prefs(json!({"lightTheme": l, "darkTheme": dk}));
            row.set_subtitle(w("themes.inUseBoth"));
            b.set_visible(false);
        });
        use_row.add_suffix(&b);
    }
    top.add(&use_row);
    let mono = adw::SwitchRow::builder().use_markup(false).title(w("themes.monospaced")).active(variant["monospaced"].as_bool().unwrap_or(false)).build();
    {
        let (d, id, dark) = (dialog.clone(), id.to_string(), dark.clone());
        mono.connect_active_notify(move |r| {
            edit(&d, json!({"fn":"themeSetMonospaced","id": id, "dark": dark.get(), "on": r.is_active()}));
        });
    }
    top.add(&mono);
    p.add(&top);

    let set_color = {
        let (d, id, dark) = (dialog.clone(), id.to_string(), dark.clone());
        Rc::new(move |key: &str, c: String| {
            edit(&d, json!({"fn":"themeSetColor","id": id,"dark": dark.get(),"key": key,"color": c}));
        })
    };
    for grp in list(&all, "colorKeys") {
        let g = adw::PreferencesGroup::builder().title(crate::esc(text(grp, "group"))).build();
        let keys: Vec<(String, String)> = list(grp, "keys").map(|k| (text(k, "key").to_string(), text(k, "title").to_string())).collect();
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
pub fn picker(ui: &Rc<Ui>, changed: Rc<dyn Fn()>) -> gtk::Box {
    crate::widgets::css(".theme-tile { padding: 3px; } .theme-tile .theme-art { border-radius: 6px; border: 1px solid alpha(currentColor, 0.25); } .theme-tile.picked .theme-art { border: 2px solid @accent_color; } .theme-tile.picked label { color: @accent_color; } .theme-half { border: 2px solid transparent; } .theme-half.picked { border-color: @accent_color; }");
    let choices = ui.cmd(json!({"cmd":"choices"}));
    let mode = pref("appearance");
    let out = gtk::Box::new(gtk::Orientation::Vertical, 8);
    out.append(&gtk::Label::builder().label(w("theme")).xalign(0.0).css_classes(["heading"]).build());
    // Appearance: one of three, side by side.
    let modes = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).homogeneous(true).css_classes(["linked"]).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for a in list(&choices, "appearances") {
        let (id, title) = (a[0].as_str().unwrap_or("").to_string(), a[1].as_str().unwrap_or(""));
        let b = gtk::ToggleButton::builder().label(title).active(mode == id.as_str()).build();
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => first = Some(b.clone()),
        }
        let changed = changed.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                set_prefs(json!({"appearance": id}));
                changed();
            }
        });
        modes.append(&b);
    }
    out.append(&modes);
    out.append(&gtk::Label::builder().label(choices["note"].as_str().unwrap_or_default()).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).build());
    let grid = gtk::Grid::builder().column_spacing(6).row_spacing(6).column_homogeneous(true).build();
    for (i, f) in list(&choices, "families").enumerate() {
        let (light, dark) = (text(f, "light").to_string(), text(f, "dark").to_string());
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
        tile_menu(&b, ui, f);
        let changed = changed.clone();
        b.connect_clicked(move |_| {
            set_prefs(json!({"lightTheme": light, "darkTheme": dark}));
            changed();
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    out.append(&grid);
    let reset = gtk::Button::builder().label(w("themes.resetToTheme")).tooltip_text(w("themes.resetToThemeHelp")).css_classes(["flat"]).halign(gtk::Align::Start).build();
    let ui = ui.clone();
    reset.connect_clicked(move |_| {
        ui.cmd(json!({"cmd": "resetColors"}));
        changed();
    });
    out.append(&reset);
    out
}
