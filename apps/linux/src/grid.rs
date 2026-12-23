//! Several charts in the window and saved layouts: the core's window (window.rs) drawn here. The active chart is the one the
//! header, the watchlist and the drawing tools act on; all of them draw into the one area at their frames.

use crate::widgets::text;
use crate::{paint, Ui};
use adw::prelude::*;
use chartizer_core::chart::Rect;
use chartizer_core::layouts::GridPreset;
use chartizer_core::session::Session;
use chartizer_ffi::charts;
use gtk::{cairo, gio, glib};
use serde_json::{json, Value};
use std::rc::Rc;

/// The charts as they were painted last.
#[derive(Default)]
pub struct Grid {
    pub frames: Vec<(f64, f64, f64, f64)>,
    pub size: (f64, f64),
    /// Where the pointer is over the area, for the scroll wheel.
    pub pointer: Option<(f64, f64)>,
    /// The drawing tools' box over the area, and the legend's size: legends start clear of the tools.
    pub tools: Option<Rect>,
    pub legend_h: f64,
    pub legend_w: f64,
}

impl Grid {
    /// The frame of chart `i` (one chart has the area to itself).
    pub fn frame(&self, i: usize) -> (f64, f64, f64, f64) {
        self.frames.get(i).copied().unwrap_or((0.0, 0.0, self.size.0, self.size.1))
    }

    /// A point of the area in chart `i`'s own coordinates.
    pub fn local(&self, i: usize, (x, y): (f64, f64)) -> (f64, f64) {
        let f = self.frame(i);
        (x - f.0, y - f.1)
    }
}

/// The marks on the charts with a timeframe of their own: the core's, as shown, and a button for each on its chart.
pub type Pins = std::cell::RefCell<(Value, Vec<(usize, gtk::Button)>)>;

/// "win.shared-timeframe" with a chart's place: back to the timeframe the window's charts share.
pub fn install_pins(ui: &Rc<Ui>) {
    let a = gio::SimpleAction::new("shared-timeframe", Some(glib::VariantTy::STRING));
    let u = ui.clone();
    a.connect_activate(move |_, v| {
        let Some(k) = v.and_then(|v| v.get::<String>()).and_then(|k| k.parse::<usize>().ok()) else { return };
        // After the click: the button goes with it.
        let u = u.clone();
        glib::idle_add_local_once(move || _ = u.does(json!({"op": "interval", "cell": k})));
    });
    ui.actions.add_action(&a);
}

/// The marks as the core has them now.
fn fill_pins(ui: &Rc<Ui>) {
    let marks = if ui.charts().len() > 1 { ui.reads(json!({"op": "marks"})) } else { json!([]) };
    let mut pins = ui.pins.borrow_mut();
    let Some(over) = ui.area.parent().and_downcast::<gtk::Overlay>().filter(|_| pins.0 != marks) else { return };
    for (_, b) in pins.1.drain(..) {
        over.remove_overlay(&b);
    }
    for (k, m) in marks.as_array().into_iter().flatten().enumerate().filter(|(_, m)| m.is_object()) {
        let face = gtk::Box::builder().spacing(2).build();
        face.append(&gtk::Image::builder().icon_name("view-pin-symbolic").pixel_size(10).build());
        face.append(&gtk::Label::new(m["label"].as_str()));
        let b = gtk::Button::builder().child(&face).tooltip_text(m["tooltip"].as_str().unwrap_or("")).css_classes(["grid-pin", "accent"]).halign(gtk::Align::Start).valign(gtk::Align::End).build();
        b.set_action_name(Some("win.shared-timeframe"));
        b.set_action_target_value(Some(&k.to_string().to_variant()));
        let menu = crate::lists::core_menu(&json!([{"label": m["item"]}]), &|_| Some(("win.shared-timeframe".into(), k.to_string())));
        crate::lists::menu_on(&b, move |b, x, y| crate::lists::popup_menu(b, &menu, x, y));
        over.add_overlay(&b);
        pins.1.push((k, b));
    }
    pins.0 = marks;
    ui.area.queue_draw();
}

/// Keeps each mark at its chart's bottom left; from the draw, on the next idle and only when it moved.
fn place_pins(ui: &Ui) {
    let g = ui.grid.borrow();
    for (k, b) in &ui.pins.borrow().1 {
        let f = g.frame(*k);
        let m = (f.0 as i32 + 6, (g.size.1 - f.1 - f.3) as i32 + 4);
        if (b.margin_start(), b.margin_bottom()) == m {
            continue;
        }
        let b = b.clone();
        glib::idle_add_local_once(move || {
            b.set_margin_start(m.0);
            b.set_margin_bottom(m.1);
        });
    }
}

/// Draws every chart at its frame; the active one is outlined when there are several. What lies over the active chart (the
/// legend, the scale capsule, the zone corner) follows its frame as laid out here.
pub fn paint(ui: &Ui, cr: &cairo::Context, w: f64, h: f64) {
    crate::legend::measure(ui);
    let v = ui.here(json!({"fn": "windowFrames", "w": w, "h": h}));
    let n = |f: &Value, k: usize| f[k].as_f64().unwrap_or(0.0);
    let frames: Vec<_> = crate::widgets::list(&v, "frames").map(|f| (n(f, 0), n(f, 1), n(f, 2), n(f, 3))).collect();
    // The charts that follow each other's pointer or dates do.
    if ui.here(json!({"fn": "windowSync"}))["again"] == true {
        let area = ui.area.clone();
        glib::idle_add_local_once(move || area.queue_draw());
    }
    let tools = {
        let mut g = ui.grid.borrow_mut();
        (g.size, g.frames) = ((w, h), frames.clone());
        g.tools
    };
    let active = ui.active();
    let dark = adw::StyleManager::default().is_dark();
    let (left, _, top) = legend_margins(ui);
    let legend = {
        let g = ui.grid.borrow();
        Rect { x: left as f64, y: top as f64, w: g.legend_w, h: g.legend_h }
    };
    for (i, (chart, f)) in ui.charts().into_iter().zip(frames.iter().copied()).enumerate() {
        let _ = cr.save();
        cr.translate(f.0, f.1);
        cr.rectangle(0.0, 0.0, f.2, f.3);
        cr.clip();
        charts::with(chart, |s| {
            chartizer_ffi::live_quote(s);
            if i == active {
                s.chart.label_keepouts = Some(std::iter::once(legend).chain(tools).map(|r| crate::legend::in_chart(r, f)).collect());
            }
            paint::paint(cr, &s.render(f.2, f.3));
            // The other charts' legends (the active one's is the label over the area).
            if i != active {
                crate::legend::paint_lines(cr, s, f, tools, dark);
                source_tag(cr, s, f, dark);
            }
        });
        let _ = cr.restore();
    }
    if frames.len() > 1 {
        // The dividers: a hairline through each gap.
        let c = if dark { 1.0 } else { 0.0 };
        cr.set_source_rgba(c, c, c, 0.18);
        cr.set_line_width(1.0);
        for d in crate::widgets::list(&v, "dividers") {
            let f = &d["frame"];
            let (x, y, w, h) = (n(f, 0), n(f, 1), n(f, 2), n(f, 3));
            if d["vertical"] == true {
                let x = (x + w / 2.0).round() + 0.5;
                cr.move_to(x, y);
                cr.line_to(x, y + h);
            } else {
                let y = (y + h / 2.0).round() + 0.5;
                cr.move_to(x, y);
                cr.line_to(x + w, y);
            }
        }
        let _ = cr.stroke();
        let f = ui.grid.borrow().frame(active);
        // The desktop's accent color.
        #[allow(deprecated)]
        let c = ui.area.style_context().lookup_color("accent_color").unwrap_or(ui.area.color());
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.9);
        cr.set_line_width(2.0);
        cr.rectangle(f.0 + 1.0, f.1 + 1.0, f.2 - 2.0, f.3 - 2.0);
        let _ = cr.stroke();
    }
    place_legend(ui);
    crate::legend::place_panes(ui);
    crate::feeds::place(ui);
    crate::scale::place(ui);
    place_pins(ui);
}

/// A grid's other charts' source labels, where the active one's sits (feeds::chart_source_label): bottom left of the
/// price chart, above any indicator pane, the time axis and the lowest row of event bubbles, clear of the drawing strip at the area's left edge;
/// a capsule like the active one's. The text is the core's rule for the chart's own symbol (`source::label_recent`:
/// what the core already knows, no request).
fn source_tag(cr: &cairo::Context, s: &Session, f: (f64, f64, f64, f64), dark: bool) {
    let Some(text) = chartizer_data::source::label_recent(&s.symbol) else { return };
    cr.set_font_size(11.0);
    let Ok(ext) = cr.text_extents(&text) else { return };
    let (h, left) = (20.0, if f.0 < 1.0 { 60.0 } else { 10.0 });
    let w = (ext.x_advance() + 20.0).min((f.2 - left - 10.0).max(0.0));
    let y = f.3 - s.chart.source_label_bottom(f.2, f.3) - h;
    if w < 30.0 || y < 0.0 {
        return;
    }
    let bg = if dark { 0.16 } else { 0.98 };
    cr.new_sub_path();
    cr.arc(left + w - h / 2.0, y + h / 2.0, h / 2.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    cr.arc(left + h / 2.0, y + h / 2.0, h / 2.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
    cr.set_source_rgba(bg, bg, bg, 0.85);
    let _ = cr.fill();
    let c = if dark { 0.85 } else { 0.15 };
    cr.set_source_rgba(c, c, c, 0.7);
    let _ = cr.save();
    cr.rectangle(left + 10.0, y, w - 20.0, h);
    cr.clip();
    cr.move_to(left + 10.0, y + 14.0);
    let _ = cr.show_text(&text);
    let _ = cr.restore();
}

/// `text` cut to `max` points wide with an ellipsis (a grid cell's legend stays within its chart).
pub fn fit_text(cr: &cairo::Context, text: &str, max: f64) -> String {
    let width = |t: &str| cr.text_extents(t).map(|e| e.x_advance()).unwrap_or(0.0);
    if max <= 0.0 {
        return String::new();
    }
    if width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if width(&t) <= max { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 { String::new() } else { chars[..lo].iter().collect::<String>().trim_end().to_string() + "…" }
}

/// The active chart's legend margins (start, end, top): within its cell, left of the price axis (its label
/// ellipsizes), clear of the drawing strip.
pub fn legend_margins(ui: &Ui) -> (i32, i32, i32) {
    let g = ui.grid.borrow();
    let f = g.frame(ui.active());
    // At the price chart's top, below any indicator pane moved above it (as on the Mac), clear of the drawing tools.
    let top = f.1 + ui.with(|s| s.chart.plot_rect(f.2, f.3).y.max(0.0)).unwrap_or(0.0);
    let start = (f.0 + chartizer_core::legend::inset(g.tools, f.0, 10.0, top, g.legend_h) - 10.0).max(0.0) as i32;
    let end = ((g.size.0 - (f.0 + f.2)).max(0.0) + chartizer_core::chart::AXIS_WIDTH) as i32;
    (start, end, top as i32)
}

/// Puts the active chart's legend where `legend_margins` says; on the next idle and only when they changed (a resize, a
/// divider drag, another active chart).
fn place_legend(ui: &Ui) {
    let (m, b) = (legend_margins(ui), ui.legend_box.clone());
    if (b.margin_start(), b.margin_end(), b.margin_top()) == m {
        return;
    }
    glib::idle_add_local_once(move || {
        b.set_margin_start(m.0);
        b.set_margin_end(m.1);
        b.set_margin_top(m.2);
    });
}

/// Everything around the charts in step with the core's view of them.
pub fn sync_ui(ui: &Rc<Ui>) {
    fill_pins(ui);
    crate::toolbar::refresh(ui);
    crate::timeframes::refresh(ui);
    crate::scale::refresh(ui);
    crate::style::sync_type(ui);
    crate::compare::refresh(ui);
    crate::lists::select_current(ui);
    if let Some(f) = ui.refresh_tools.borrow().as_ref() {
        f();
    }
    if let Some(f) = ui.refresh_studies.borrow().as_ref() {
        f();
    }
    ui.redraw();
}

/// The grid button's popover, the core's panel (`Window::panel`), refilled whenever it opens and after each edit.
pub fn grid_button(ui: &Rc<Ui>) -> gtk::MenuButton {
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let pop = gtk::Popover::builder().child(&body).build();
    let face = gtk::Box::builder().spacing(4).build();
    face.append(&gtk::Image::from_icon_name("view-grid-symbolic"));
    face.append(&ui.bar.charts);
    let u = ui.clone();
    pop.connect_show(move |pop| fill_panel(&u, &body, pop));
    gtk::MenuButton::builder().child(&face).popover(&pop).tooltip_text(crate::w("chartsInWindow")).build()
}

fn fill_panel(ui: &Rc<Ui>, body: &gtk::Box, pop: &gtk::Popover) {
    crate::widgets::clear(body);
    let m = ui.reads(json!({"op": "panel"}));
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let edit: Rc<dyn Fn(Value)> = {
        let (ui, body, pop) = (ui.clone(), body.clone(), pop.clone());
        Rc::new(move |op| {
            ui.does(op);
            // After the control that asked is done with its own signal.
            let (ui, body, pop) = (ui.clone(), body.clone(), pop.clone());
            glib::idle_add_local_once(move || {
                if pop.is_visible() {
                    fill_panel(&ui, &body, &pop);
                }
            });
        })
    };
    let flow = gtk::Grid::builder().row_spacing(4).column_spacing(4).build();
    for (row, r) in m["presets"].as_array().into_iter().flatten().enumerate() {
        flow.attach(&gtk::Label::builder().label(r["count"].to_string()).css_classes(["dim-label"]).width_chars(3).build(), 0, row as i32, 1, 1);
        for (col, p) in r["presets"].as_array().into_iter().flatten().enumerate() {
            let Some(preset) = GridPreset::from_json(&p["preset"]) else { continue };
            let b = gtk::ToggleButton::builder().child(&preset_icon(&preset)).tooltip_text(text(&p["name"])).css_classes(["flat"]).active(p["selected"] == true).build();
            let (edit, to) = (edit.clone(), p["preset"].clone());
            b.connect_clicked(move |_| edit(json!({"op": "preset", "preset": to})));
            flow.attach(&b, col as i32 + 1, row as i32, 1, 1);
        }
    }
    body.append(&flow);
    // Rows and columns of one's own.
    let cu = &m["custom"];
    let line = gtk::Box::builder().spacing(6).build();
    line.append(&gtk::Label::builder().label(text(&cu["label"])).css_classes(["dim-label"]).build());
    let side = |v: &Value, label: &Value| {
        let sp = gtk::SpinButton::with_range(1.0, cu["side"].as_f64().unwrap_or(1.0), 1.0);
        sp.set_value(v.as_f64().unwrap_or(1.0));
        sp.set_tooltip_text(label.as_str());
        line.append(&sp);
        line.append(&gtk::Label::new(label.as_str()));
        sp
    };
    let (rows, cols) = (side(&cu["rows"], &cu["rowsLabel"]), side(&cu["cols"], &cu["colsLabel"]));
    let go = gtk::Button::with_label(&text(&cu["apply"]));
    line.append(&go);
    body.append(&line);
    let many = gtk::Label::builder().label(text(&cu["tooMany"])).xalign(0.0).css_classes(["caption", "error"]).visible(false).build();
    body.append(&many);
    for sp in [&rows, &cols] {
        let (rows, cols, go, many) = (rows.clone(), cols.clone(), go.clone(), many.clone());
        sp.connect_value_changed(move |_| {
            let fits = GridPreset::custom_fitting(rows.value_as_int() as usize, cols.value_as_int() as usize).is_some();
            go.set_sensitive(fits);
            many.set_visible(!fits);
        });
    }
    {
        let edit = edit.clone();
        go.connect_clicked(move |_| edit(json!({"op": "preset", "preset": GridPreset::custom(rows.value_as_int() as usize, cols.value_as_int() as usize).to_json()})));
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    // What the charts follow.
    body.append(&gtk::Label::builder().label(text(&m["sync"]["title"])).xalign(0.0).css_classes(["heading"]).build());
    for it in m["sync"]["items"].as_array().into_iter().flatten() {
        let id = it["id"].clone();
        let c = gtk::CheckButton::builder().label(text(&it["label"])).active(it["checked"] == true).tooltip_text(text(&it["help"])).build();
        let edit = edit.clone();
        c.connect_toggled(move |_| edit(json!({"op": "menu", "id": id})));
        body.append(&c);
    }
    let sh = &m["shared"];
    if sh.is_object() {
        let line = gtk::Box::builder().spacing(8).build();
        line.append(&gtk::Label::builder().label(text(&sh["label"])).css_classes(["dim-label"]).build());
        let options = sh["options"].as_array().cloned().unwrap_or_default();
        let labels: Vec<String> = options.iter().map(|o| text(&o["label"])).collect();
        let d = gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        d.set_selected(options.iter().position(|o| o["id"] == sh["value"]).unwrap_or(0) as u32);
        let e = edit.clone();
        d.connect_selected_notify(move |d| {
            if let Some(o) = options.get(d.selected() as usize) {
                e(json!({"op": "shared", "interval": o["id"]}));
            }
        });
        line.append(&d);
        body.append(&line);
        if let Some(t) = sh["clear"].as_str() {
            let b = gtk::Button::with_label(t);
            let e = edit.clone();
            b.connect_clicked(move |_| e(json!({"op": "clear"})));
            body.append(&b);
        }
    }
    body.append(&gtk::Label::builder().label(text(&m["help"])).wrap(true).xalign(0.0).max_width_chars(44).css_classes(["caption", "dim-label"]).build());
    let b = gtk::Button::builder().label(text(&m["reset"])).halign(gtk::Align::End).build();
    b.connect_clicked(move |_| edit(json!({"op": "reset"})));
    body.append(&b);
}

/// A small drawing of a preset's cells.
fn preset_icon(p: &GridPreset) -> gtk::DrawingArea {
    let p = p.clone();
    let a = gtk::DrawingArea::builder().content_width(28).content_height(20).build();
    a.set_draw_func(move |a, cr, w, h| {
        let c = a.color();
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.85);
        cr.set_line_width(1.2);
        for f in p.frames(w as f64 - 2.0, h as f64 - 2.0, 2.0, &[], &[]) {
            cr.rectangle(f.0 + 1.5, f.1 + 1.5, f.2 - 1.0, f.3 - 1.0);
        }
        let _ = cr.stroke();
    });
    a
}

/// The Layouts menu's items other than the layouts: the window's action and the core's item.
const LAYOUT_ITEMS: [(&str, &str); 5] = [("win.layout-save", "save"), ("win.layout-save-as", "saveAs"), ("win.layout-rename", "rename"), ("win.layout-revert", "revert"), ("win.layout-delete", "delete")];

/// The Layouts menu (the core's, menus.rs `layouts`): switch, save, save as, rename, revert, delete, include the symbol and compares.
pub fn layout_button(ui: &Rc<Ui>) -> gtk::MenuButton {
    // One menu, refilled in place when it opens (a new model would replace the popover as it opens).
    let menu = gio::Menu::new();
    let b = gtk::MenuButton::builder().child(&ui.bar.labelled(&crate::toolbar::icon("layout"), crate::w("layout"), 2)).always_show_arrow(true).tooltip_text(crate::w("savedLayouts")).menu_model(&menu).build();
    for (action, id) in LAYOUT_ITEMS {
        let a = gio::SimpleAction::new(&action[4..], None);
        let u = ui.clone();
        a.connect_activate(move |_, _| layout_item(&u, id));
        ui.actions.add_action(&a);
    }
    // Stateful: the menu marks the current layout, and whether the symbol is kept.
    let select = gio::SimpleAction::new_stateful("layout-select", Some(glib::VariantTy::STRING), &"".to_variant());
    let symbol = gio::SimpleAction::new_stateful("layout-include-symbol", None, &false.to_variant());
    let u = ui.clone();
    select.connect_activate(move |_, v| {
        if let Some(id) = v.and_then(|v| v.get::<String>()) {
            layout_item(&u, &format!("layout:{id}"));
        }
    });
    let u = ui.clone();
    symbol.connect_activate(move |_, _| layout_item(&u, "includeSymbol"));
    ui.actions.add_action(&select);
    ui.actions.add_action(&symbol);
    let rebuild = {
        let u = ui.clone();
        move || {
            let m = ui_layouts(&u);
            menu.remove_all();
            select.set_state(&text(&m, "current").to_variant());
            symbol.set_state(&layout_named(&m, "includeSymbol").is_some_and(|i| i["checked"] == true).to_variant());
            let built = crate::lists::core_menu(&m["items"], &layout_target);
            for i in 0..built.n_items() {
                if let Some(sec) = built.item_link(i, gio::MENU_LINK_SECTION) {
                    menu.append_section(None, &sec);
                }
            }
        }
    };
    rebuild();
    b.connect_notify_local(Some("active"), move |b, _| {
        if b.is_active() {
            rebuild();
        }
    });
    b
}

fn ui_layouts(ui: &Ui) -> Value {
    ui.reads(json!({"op": "layoutMenu"}))
}

fn layout_named<'a>(menu: &'a Value, id: &str) -> Option<&'a Value> {
    crate::widgets::list(menu, "items").find(|i| i["id"] == id)
}

/// The Layouts menu's items as the window's actions.
fn layout_target(it: &Value) -> Option<(String, String)> {
    let id = it["id"].as_str()?;
    if let Some(l) = id.strip_prefix("layout:") {
        return Some(("win.layout-select".into(), l.to_string()));
    }
    if id == "includeSymbol" {
        return Some(("win.layout-include-symbol".into(), String::new()));
    }
    LAYOUT_ITEMS.iter().find(|(_, i)| *i == id).map(|(a, _)| (a.to_string(), String::new()))
}

/// One item of the Layouts menu, after the question it comes with.
fn layout_item(ui: &Rc<Ui>, id: &str) {
    let confirm = layout_named(&ui_layouts(ui), id).map(|i| i["confirm"].clone()).unwrap_or_default();
    if !confirm.is_object() {
        return layout_action(ui, id, None);
    }
    let (u, id) = (ui.clone(), id.to_string());
    crate::lists::ask_confirm(&ui.window, &confirm, move || layout_action(&u, &id, None));
}

fn layout_action(ui: &Rc<Ui>, id: &str, name: Option<&str>) {
    let ask = ui.does(json!({"op": "layoutAction", "id": id, "name": name}))["ask"].take();
    if ask.is_object() {
        let (u, id) = (ui.clone(), text(&ask, "id").to_string());
        crate::lists::ask_name(ui, text(&ask, "title"), text(&ask, "name"), move |n| layout_action(&u, &id, Some(&n)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validation 2026-12-16: a grid cell's legend ran into the next cell (grid-2x2.png) and the lower left cell's sat
    /// under the drawing strip. Each legend fits its own chart, left of the
    /// price axis (clearing the strip is the core's legend::inset).
    #[test]
    fn cell_legend_fits_its_chart() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 10, 10).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        cr.set_font_size(12.0);
        let long = "SPY  ·  State Street SPDR S&P 500 ETF Trust · NYSEArca  ·  D    O 736.05  H 742.45  L 734.59  C 741.69  +12.23 (+1.68%)";
        let f = (0.0, 405.0, 500.0, 400.0);
        let x = 60.0;
        let max = f.2 - x - chartizer_core::chart::AXIS_WIDTH;
        let t = fit_text(&cr, long, max);
        assert!(t.ends_with('…') && t.starts_with("SPY"), "{t}");
        assert!(cr.text_extents(&t).unwrap().x_advance() <= max);
        assert_eq!(fit_text(&cr, "SPY · D", max), "SPY · D", "a short legend is kept whole");
        assert_eq!(fit_text(&cr, long, 0.0), "");
    }
}
