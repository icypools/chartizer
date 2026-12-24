//! Themes: the picker, and the custom ones (made from a theme family, every color editable). The core keeps them and says
//! what each step leads to (look.rs `themes`, `themeEditor`, `themeDo`).
//! Debug hooks: CHARTIZER_THEME_DEMO=1 (a sample custom theme, picked, not saved), CHARTIZER_POPUP=theme-edit.

use crate::widgets::{json_files, list, text};
use crate::{menus, prefs, w, Ui};
use adw::prelude::*;
use gtk::{gio, glib::{self, clone}};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

fn call(name: &str, mut v: Value) -> Value {
    v["fn"] = json!(name);
    chartizer_ffi::call(&v)
}

/// A step of the core's, and what its answer asks for: something to say, a question first, a file to save, the editor
/// (`edit`: opens it on a theme).
fn act(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, op: &str, mut v: Value, edit: Rc<dyn Fn(&str)>) {
    v["op"] = json!(op);
    let r = call("themeDo", v.clone());
    if let Some(t) = r["error"].as_str().or(r["said"].as_str()) {
        dialog.add_toast(crate::toast(t));
    }
    if r["ask"].is_object() {
        let (d, ui, op, edit) = (dialog.clone(), ui.clone(), op.to_string(), edit.clone());
        v["sure"] = json!(true);
        menus::ask_confirm(Some(dialog), &r["ask"], move || act(&d, &ui, &op, v.clone(), edit.clone()));
    }
    if r["export"].is_object() {
        export_file(dialog, ui, &r["export"]);
    }
    if let Some(id) = r["edit"].as_str() {
        edit(id);
    }
}

/// The same from Settings, where the editor is a page over the others.
fn step(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, op: &str, v: Value) {
    let (d, u) = (dialog.clone(), ui.clone());
    act(dialog, ui, op, v, Rc::new(move |id| editor(&d, &u, id)));
}

/// The Settings window's "Custom Themes" group: each theme (opens its editor), a new one from a family, import.
pub fn group(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::builder().title(w("themes.customThemes")).description(w("themes.customHelp")).build();
    crate::app::follow(&g, "themes", clone!(#[weak] dialog, #[strong] ui, move || prefs::refill(&dialog, &ui)));
    let all = call("themes", json!({}));
    let families: Vec<Value> = list(&all, "families").cloned().collect();
    for f in families.iter().filter(|f| f["custom"] == true) {
        let row = adw::ActionRow::builder().use_markup(false).title(text(f, "name")).subtitle(w("themes.customTheme")).activatable(true).build();
        for (k, word) in ["themes.light", "themes.dark"].into_iter().enumerate() {
            let sw = gtk::Box::builder().width_request(16).height_request(16).valign(gtk::Align::Center).tooltip_text(w(word)).build();
            // Its background with an up candle's stripe.
            let c = |i: usize| f["swatches"][k][i].as_str().unwrap_or("");
            crate::widgets::style(&sw, &format!("box {{ background: linear-gradient(90deg, {} 60%, {} 60%); border-radius: 4px; border: 1px solid alpha(currentColor, 0.25); }}", c(0), c(1)));
            row.add_suffix(&sw);
        }
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let of = json!({"id": f["id"]});
        row.connect_activated(clone!(#[weak] dialog, #[strong] ui, move |_| step(&dialog, &ui, "edit", of.clone())));
        g.add(&row);
    }
    // New theme from a family (built-in or custom).
    let names: Vec<&str> = families.iter().map(|f| text(f, "name")).collect();
    let from = adw::ComboRow::builder().use_markup(false).title(w("themes.newFrom")).model(&gtk::StringList::new(&names)).build();
    from.set_selected(families.iter().position(|f| f["current"] == true).unwrap_or(0) as u32);
    let create = gtk::Button::builder().label(w("create")).valign(gtk::Align::Center).css_classes(["suggested-action"]).build();
    from.add_suffix(&create);
    create.connect_clicked(clone!(#[weak] dialog, #[strong] ui, #[weak] from, move |_| {
        step(&dialog, &ui, "new", json!({"from": families.get(from.selected() as usize).map(|f| &f["id"])}));
    }));
    g.add(&from);
    let import = gtk::Button::builder().label(w("themes.import")).css_classes(["flat"]).build();
    import.connect_clicked(clone!(#[weak] dialog, #[strong] ui, move |_| import_file(&dialog, &ui)));
    g.set_header_suffix(Some(&import));
    g
}

fn import_file(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>) {
    let fd = gtk::FileDialog::builder().title(w("themes.importTitle")).filters(&json_files(w("themes.fileType"))).build();
    let (d, u) = (dialog.clone(), ui.clone());
    fd.open(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        match file.path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(theme) => step(&d, &u, "import", json!({"text": theme})),
            None => d.add_toast(crate::toast(w("themes.readFailed"))),
        }
    });
}

fn export_file(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, file: &Value) {
    let fd = gtk::FileDialog::builder().title(w("themes.exportTitle")).initial_name(format!("{}.json", text(file, "name"))).filters(&json_files(w("themes.fileType"))).build();
    let (d, theme) = (dialog.clone(), text(file, "text").to_string());
    fd.save(Some(&ui.window), gio::Cancellable::NONE, move |res| {
        let Ok(file) = res else { return };
        let done = file.path().is_some_and(|p| std::fs::write(p, &theme).is_ok());
        d.add_toast(crate::toast(w(if done { "themes.exported" } else { "themes.saveFailed" })));
    });
}

/// A tile's menu (the core's), on a right click or a long press; its items run in Settings > Appearance.
fn tile_menu(tile: &gtk::Button, ui: &Rc<Ui>, f: &Value) {
    let (of, items) = (json!({"id": f["id"]}), f["menu"].clone());
    menus::on(tile, move || items.clone(), clone!(#[weak] ui, #[weak] tile, move |it| {
        if let Some(p) = tile.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>() {
            p.popdown();
        }
        let (of, op) = (of.clone(), text(it, "id").to_string());
        glib::idle_add_local_once(move || in_settings(&ui, &op, of));
    }));
}

/// Runs a step in Settings, opened on Appearance. (Debug hook CHARTIZER_POPUP=theme-edit: "edit" without a theme.)
pub fn in_settings(ui: &Rc<Ui>, op: &str, of: Value) {
    let d = prefs::open(ui);
    d.set_visible_page_name("appearance");
    step(&d, ui, op, of);
}

/// The editor, a page over the Settings window. Changes save as they're made, and the charts show the variant it is on
/// until it closes.
fn editor(dialog: &adw::PreferencesDialog, ui: &Rc<Ui>, id: &str) {
    let page = adw::NavigationPage::builder().title(w("themes.edit")).build();
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    tb.add_top_bar(&header);
    page.set_child(Some(&tb));
    let e = Rc::new(Editor { dialog: dialog.downgrade(), ui: ui.clone(), page: page.downgrade(), body: tb, id: RefCell::new(id.into()), shown: RefCell::default() });
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(w("themes.actions")).build();
    menus::hang(&more, clone!(#[weak] e, #[upgrade_or_default] move || { let items = e.shown.borrow()["menu"].clone(); items }), clone!(#[weak] e, move |it| e.act(text(it, "id"), json!({}))));
    header.pack_end(&more);
    e.show();
    for of in ["theme", "themes"] {
        crate::app::follow(&page, of, clone!(#[weak] e, move || e.show()));
    }
    // (The page keeps its state with this; what is on it refers to it weakly.)
    page.connect_hidden(move |_| _ = call("themeClose", json!({"id": *e.id.borrow()})));
    dialog.push_subpage(&page);
}

struct Editor {
    dialog: glib::WeakRef<adw::PreferencesDialog>,
    ui: Rc<Ui>,
    page: glib::WeakRef<adw::NavigationPage>,
    body: adw::ToolbarView,
    id: RefCell<String>,
    /// The core's page as it is drawn.
    shown: RefCell<Value>,
}

impl Editor {
    fn read(&self) -> Value {
        call("themeEditor", json!({"id": *self.id.borrow()}))
    }

    fn act(self: &Rc<Self>, op: &str, mut v: Value) {
        let Some(dialog) = self.dialog.upgrade() else { return };
        v["id"] = json!(*self.id.borrow());
        // A copy made here is the one edited next.
        let e = self.clone();
        act(&dialog, &self.ui, op, v, Rc::new(move |id| {
            call("themeClose", json!({"id": *e.id.borrow()}));
            e.id.replace(id.into());
            e.show();
        }));
    }

    /// The same for a control that shows its change itself: the page isn't drawn again for it.
    fn set(self: &Rc<Self>, op: &str, v: Value) {
        self.act(op, v);
        self.shown.replace(self.read());
    }

    fn show(self: &Rc<Self>) {
        let t = self.read();
        if t["gone"].is_string() {
            self.dialog.upgrade().inspect(|d| _ = d.pop_subpage());
        } else if *self.shown.borrow() != t {
            self.shown.replace(t.clone());
            self.fill(&t);
        }
    }

    fn fill(self: &Rc<Self>, t: &Value) {
        let Some(page) = self.page.upgrade() else { return };
        page.set_title(text(t, "name"));
        let p = adw::PreferencesPage::new();
        let top = adw::PreferencesGroup::builder().description(w("themes.note")).build();
        let name = adw::EntryRow::builder().use_markup(false).title(w("name")).text(text(t, "name")).build();
        let rename = Rc::new(clone!(#[weak(rename_to = me)] self, #[weak] page, move |n: &adw::EntryRow| {
            if n.text() == text(&me.shown.borrow(), "name") {
                return;
            }
            me.set("rename", json!({"name": n.text().as_str()}));
            let now = text(&me.shown.borrow(), "name").to_string();
            n.set_text(&now);
            page.set_title(&now);
        }));
        // Saved with Enter, when the field is left, and when the editor closes.
        name.connect_entry_activated(clone!(#[strong] rename, move |n| rename(n)));
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(clone!(#[strong] rename, #[weak] name, move |_| rename(&name)));
        name.add_controller(focus);
        name.connect_unmap(move |n| rename(n));
        top.add(&name);
        let (ids, names): (Vec<Value>, Vec<&str>) = list(t, "variants").map(|v| (v[0].clone(), v[1].as_str().unwrap_or(""))).unzip();
        let which = adw::ComboRow::builder().use_markup(false).title(w("themes.editing")).model(&gtk::StringList::new(&names)).build();
        which.set_selected(ids.iter().position(|v| *v == t["variant"]).unwrap_or(0) as u32);
        which.connect_selected_notify(clone!(#[weak(rename_to = me)] self, move |r| me.act("variant", json!({"value": ids.get(r.selected() as usize)}))));
        top.add(&which);
        let mono = adw::SwitchRow::builder().use_markup(false).title(w("themes.monospaced")).active(t["monospaced"] == true).build();
        mono.connect_active_notify(clone!(#[weak(rename_to = me)] self, move |r| me.set("monospaced", json!({"on": r.is_active()}))));
        top.add(&mono);
        p.add(&top);
        for grp in list(t, "groups") {
            let g = adw::PreferencesGroup::builder().title(crate::esc(text(grp, "group"))).build();
            // Moving averages and series: a row of swatches; the named colors: one row each.
            let flow = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(8).min_children_per_line(4).column_spacing(6).row_spacing(6).build();
            for k in list(grp, "keys") {
                let key = k["key"].clone();
                let b = crate::settings::color_button(text(k, "color"), clone!(#[weak(rename_to = me)] self, move |c| me.set("color", json!({"key": key, "color": c}))));
                if grp["swatches"] == true {
                    b.set_tooltip_text(Some(text(k, "title")));
                    flow.insert(&b, -1);
                } else {
                    let row = adw::ActionRow::builder().use_markup(false).title(text(k, "title")).build();
                    row.add_suffix(&b);
                    g.add(&row);
                }
            }
            if grp["swatches"] == true {
                g.add(&flow);
            }
            p.add(&g);
        }
        self.body.set_content(Some(&p));
    }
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
    let themes = call("themes", json!({}));
    let out = gtk::Box::new(gtk::Orientation::Vertical, 8);
    out.append(&gtk::Label::builder().label(w("theme")).xalign(0.0).css_classes(["heading"]).build());
    // Appearance: one of three, side by side.
    let modes = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).homogeneous(true).css_classes(["linked"]).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for a in list(&themes, "appearances") {
        let id = a[0].clone();
        let b = gtk::ToggleButton::builder().label(a[1].as_str().unwrap_or("")).active(themes["appearance"] == id).build();
        match &first {
            Some(f) => b.set_group(Some(f)),
            None => first = Some(b.clone()),
        }
        let changed = changed.clone();
        b.connect_toggled(move |b| {
            if b.is_active() {
                call("themeDo", json!({"op": "appearance", "value": id}));
                changed();
            }
        });
        modes.append(&b);
    }
    out.append(&modes);
    out.append(&gtk::Label::builder().label(text(&themes, "note")).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).build());
    let grid = gtk::Grid::builder().column_spacing(6).row_spacing(6).column_homogeneous(true).build();
    for (i, f) in list(&themes, "families").enumerate() {
        let art = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).homogeneous(true).overflow(gtk::Overflow::Hidden).css_classes(["theme-art"]).build();
        // The light theme and the dark one can be of two families: each half in use has its own outline then.
        for (id, half) in [("light", "lightPicked"), ("dark", "darkPicked")] {
            let p = preview(text(f, id));
            p.add_css_class("theme-half");
            if f[half] == true && f["picked"] != true {
                p.add_css_class("picked");
            }
            art.append(&p);
        }
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 3);
        tile.append(&art);
        tile.append(&gtk::Label::builder().label(text(f, "name")).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["caption"]).build());
        let b = gtk::Button::builder().child(&tile).tooltip_text(text(f, "tile")).css_classes(["flat", "theme-tile"]).build();
        if f["picked"] == true {
            b.add_css_class("picked");
        }
        tile_menu(&b, ui, f);
        let (changed, id) = (changed.clone(), f["id"].clone());
        b.connect_clicked(move |_| {
            call("themeDo", json!({"op": "use", "id": id}));
            changed();
        });
        grid.attach(&b, (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    out.append(&grid);
    let reset = gtk::Button::builder().label(w("themes.resetToTheme")).tooltip_text(w("themes.resetToThemeHelp")).css_classes(["flat"]).halign(gtk::Align::Start).build();
    reset.connect_clicked(clone!(#[weak] ui, move |_| {
        ui.cmd(json!({"cmd": "resetColors"}));
        changed();
    }));
    out.append(&reset);
    out
}
