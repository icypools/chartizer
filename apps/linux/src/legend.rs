//! The chart's legend (ChartView's `legend`): the symbol and OHLC line, then a row for the moving-average set with
//! each average's value in its color, one for each overlay indicator and one for the volume (the core's
//! `legend_rows`, read at the bar under the crosshair), then the earnings and dividends of that bar; an indicator in a
//! pane of its own has its line at the top of that pane. Under the pointer a line shows its buttons (hide, move,
//! settings, remove). A chevron under
//! the rows folds them to a count ("3 indicators"), one setting for every chart (prefs.json "chart.legendFolded",
//! the Mac's; AI control's set_preferences legend_folded).

use crate::{esc, Ui};
use adw::prelude::*;
use chartizer_core::chart::Rect;
use chartizer_core::session::Session;
use serde_json::{json, Value};
use std::rc::Rc;

/// prefs.json's key for the folded rows (the Mac's).
const FOLDED_KEY: &str = "chart.legendFolded";

thread_local! {
    /// The setting as last read, with prefs.json's modification time then (undo, sync and Reset rewrite the file).
    static FOLDED: std::cell::Cell<Option<(Option<std::time::SystemTime>, bool)>> = const { std::cell::Cell::new(None) };
}

pub fn folded() -> bool {
    let stamp = std::fs::metadata(crate::config_dir().join("prefs.json")).and_then(|m| m.modified()).ok();
    FOLDED.with(|f| match f.get() {
        Some((at, on)) if at == stamp => on,
        _ => {
            let on = crate::prefs::value(FOLDED_KEY) == true;
            f.set(Some((stamp, on)));
            on
        }
    })
}

/// Folds or unfolds the rows and remembers it; every window's legend follows.
pub fn set_folded(on: bool) {
    if folded() == on {
        return;
    }
    crate::prefs::write_keys(&json!({FOLDED_KEY: on}));
    FOLDED.with(|f| f.set(None));
    for (state, ui) in crate::windows::all() {
        show(&ui, &state.borrow().s);
    }
}

/// The core's texts beside each other: (text, color, dimmed).
fn runs(v: &Value) -> Vec<(String, Option<String>, bool)> {
    v.as_array().into_iter().flatten().map(|r| (r[0].as_str().unwrap_or("").to_string(), r[1].as_str().map(str::to_string), r[2] == true)).collect()
}

/// Another chart's legend in a grid (the core's "legendLines"), painted in the chart at `f`: each line cut with an
/// ellipsis at the price axis. The next paint keeps drawing labels clear of them and of the tools.
pub fn paint_lines(cr: &gtk::cairo::Context, s: &mut Session, f: (f64, f64, f64, f64), tools: Option<Rect>, dark: bool) {
    let mut covered: Vec<Rect> = tools.map(|t| in_chart(t, f)).into_iter().collect();
    let tools = tools.map(|t| json!({"x": t.x, "y": t.y, "w": t.w, "h": t.h}));
    let v = s.command(&json!({"cmd": "legendLines", "x": f.0, "y": f.1, "tools": tools, "folded": folded()}));
    cr.select_font_face("Inter", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
    cr.set_font_size(12.0);
    let c = if dark { 0.85 } else { 0.15 };
    for l in v["lines"].as_array().into_iter().flatten() {
        let n = |k: &str| l[k].as_f64().unwrap_or(0.0);
        let (mut x, end) = (n("x"), n("x") + n("width"));
        for (text, color, dim) in runs(&l["runs"]) {
            let cut = crate::grid::fit_text(cr, &text, end - x);
            match color.as_deref().and_then(|c| gtk::gdk::RGBA::parse(c).ok()) {
                Some(c) => cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, if dim { 0.35 } else { 1.0 }),
                None => cr.set_source_rgba(c, c, c, if dim { 0.6 } else { 1.0 }),
            }
            cr.move_to(x, n("y") + 4.0);
            let _ = cr.show_text(&cut);
            if cut != text {
                x = end;
                break;
            }
            x += cr.text_extents(&text).map(|e| e.x_advance()).unwrap_or(0.0) + 7.0;
        }
        covered.push(Rect { x: n("x"), y: n("y") - 9.0, w: x - n("x"), h: 18.0 });
    }
    s.chart.label_keepouts = Some(covered);
}

/// A box of the area in the coordinates of the chart at `f`.
pub fn in_chart(r: Rect, f: (f64, f64, f64, f64)) -> Rect {
    Rect { x: r.x - f.0, y: r.y - f.1, w: r.w, h: r.h }
}

/// The rows' box and the fold button under it, for the legend box.
pub fn widgets() -> (gtk::Box, gtk::Button) {
    let rows = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_start(6).halign(gtk::Align::Start).build();
    let fold = gtk::Button::builder().css_classes(["flat", "caption", "dim-label", "legend-fold"]).halign(gtk::Align::Start).margin_start(6).visible(false).build();
    fold.connect_clicked(|_| set_folded(!folded()));
    (rows, fold)
}

/// The indicator panes' own lines, one at the top of each pane (over the chart, as the legend is).
pub type PaneRows = Rc<std::cell::RefCell<Vec<gtk::Box>>>;

const CSS: &str = "
.legend-row { border-radius: 5px; padding: 0 4px; min-height: 18px; border: 1px solid transparent; }
.legend-row.live:hover { background: alpha(currentColor, 0.1); }
.legend-row.picked { border-color: @accent_color; }
.legend-buttons { background: @popover_bg_color; border-radius: 10px; padding: 0 3px; box-shadow: 0 0 0 1px alpha(currentColor, 0.12); }
.legend-fold { min-height: 14px; padding: 1px 6px; }
.legend-buttons button { min-width: 20px; min-height: 16px; padding: 0 2px; border-radius: 8px; }
";

/// One line as Pango markup: the title dimmed, then each value in its color, then a net volume's note.
fn markup(row: &Value) -> String {
    let hidden = row["hidden"] == true;
    let title = esc(row["title"].as_str().unwrap_or(""));
    // A compared symbol's line starts with its color.
    let mut out = match row["dot"].as_str() {
        Some(c) => format!("<span foreground='{c}'>●</span> <b>{title}</b>"),
        None => format!("<span alpha='60%'>{title}</span>"),
    };
    for v in row["values"].as_array().into_iter().flatten() {
        let text = esc(v["text"].as_str().unwrap_or(""));
        let alpha = if v["dim"] == true { " alpha='35%'" } else { "" };
        match v["color"].as_str() {
            Some(c) => out.push_str(&format!("  <span foreground='{c}'{alpha}>{text}</span>")),
            None => out.push_str(&format!("  <span{alpha}>{text}</span>")),
        }
    }
    if let Some(note) = row["note"].as_str() {
        out.push_str(&format!("  <span alpha='60%'>{}</span>", esc(note)));
    }
    // An event's line has no title.
    let out = if title.is_empty() { out.replacen("  <span", "<span", 1) } else { out };
    if hidden {
        format!("<span alpha='40%'>{out}</span>")
    } else {
        out
    }
}

/// A line's icon for one of the core's buttons (menus.rs `legend_buttons`).
fn icon(name: &str) -> &'static str {
    match name {
        "eye" => "view-reveal-symbolic",
        "eye.slash" => "view-conceal-symbolic",
        "up" => "go-up-symbolic",
        "down" => "go-down-symbolic",
        "gear" => "emblem-system-symbolic",
        _ => "window-close-symbolic",
    }
}

/// An empty line: its text, then its buttons, shown under the pointer (and while what it shows is hidden). The line's
/// widget name is its key; the buttons run the legend menu's items ("win.legend-menu", series.rs).
fn line(area: &gtk::DrawingArea) -> gtk::Box {
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).halign(gtk::Align::Start).css_classes(["legend-row"]).build();
    let label = gtk::Label::builder().xalign(0.0).use_markup(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["numeric", "caption"]).build();
    let buttons = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).valign(gtk::Align::Center).css_classes(["legend-buttons"]).visible(false).build();
    row.append(&label);
    row.append(&buttons);
    let motion = gtk::EventControllerMotion::new();
    let b = buttons.clone();
    motion.connect_enter(move |_, _, _| b.set_visible(b.first_child().is_some()));
    let b = buttons.downgrade();
    motion.connect_leave(move |_| {
        if let Some(b) = b.upgrade() {
            b.set_visible(b.has_css_class("stay"));
        }
    });
    row.add_controller(motion);
    // A click selects what the line shows (drawn stronger), as on the Mac; a right-click opens its menu.
    let click = gtk::GestureClick::builder().button(0).build();
    let (r, area) = (row.downgrade(), area.downgrade());
    click.connect_pressed(move |g, _, x, y| {
        let (Some(row), Some(area), Some(label)) = (r.upgrade(), area.upgrade(), g.widget()) else { return };
        g.set_state(gtk::EventSequenceState::Claimed);
        let at = label.compute_point(&area, &gtk::graphene::Point::new(x as f32, y as f32)).map(|p| (p.x() as f64, p.y() as f64)).unwrap_or((x, y));
        let _ = row.activate_action("win.legend-pick", Some(&(row.widget_name().to_string(), g.current_button() == 3, at.0, at.1).to_variant()));
    });
    label.add_controller(click);
    row
}

/// Puts one of the core's rows on a line, touching only what changed (the crosshair moves them many times a second).
fn fill(row: &gtk::Box, v: &Value) {
    let (Some(label), Some(buttons)) = (row.first_child().and_downcast::<gtk::Label>(), row.last_child().and_downcast::<gtk::Box>()) else { return };
    let key = v["key"].as_str().unwrap_or("");
    let text = markup(v);
    if label.label() != text.as_str() {
        label.set_markup(&text);
    }
    if row.widget_name() != key {
        row.set_widget_name(key);
        // A line of something on the chart takes the pointer; an event's lets it through to the chart.
        row.set_can_target(!key.is_empty());
        if key.is_empty() { row.remove_css_class("live") } else { row.add_css_class("live") }
    }
    if v["selected"] == true { row.add_css_class("picked") } else { row.remove_css_class("picked") }
    // What each number is, in their order (a period's high and low), and why there are none.
    let names: Vec<&str> = v["values"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).collect();
    let tip: Vec<String> = [names.join(" · "), v["noteDetail"].as_str().unwrap_or("").into()].into_iter().filter(|t| !t.is_empty()).collect();
    let tip = (!tip.is_empty()).then(|| tip.join("\n"));
    if label.tooltip_text().as_deref() != tip.as_deref() {
        label.set_tooltip_text(tip.as_deref());
    }
    let list = v["buttons"].as_array().cloned().unwrap_or_default();
    let mark = list.iter().map(|b| format!("{}/{}", b["id"].as_str().unwrap_or(""), b["icon"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(" ");
    if buttons.widget_name() != mark {
        buttons.set_widget_name(&mark);
        while let Some(b) = buttons.first_child() {
            buttons.remove(&b);
        }
        for b in &list {
            let tip = b["tip"].as_str().unwrap_or("");
            let button = gtk::Button::builder().css_classes(["flat"]).tooltip_text(tip).focus_on_click(false).action_name("win.legend-menu")
                .action_target(&format!("{key}|{}", b["id"].as_str().unwrap_or("")).to_variant())
                .child(&gtk::Image::builder().icon_name(icon(b["icon"].as_str().unwrap_or(""))).pixel_size(12).build()).build();
            button.update_property(&[gtk::accessible::Property::Label(tip)]);
            buttons.append(&button);
        }
    }
    // Hidden, a line keeps its buttons: the eye brings it back.
    let stay = v["hidden"] == true && !list.is_empty();
    if stay { buttons.add_css_class("stay") } else { buttons.remove_css_class("stay") }
    let show = stay || (!list.is_empty() && row.state_flags().contains(gtk::StateFlags::PRELIGHT));
    if buttons.is_visible() != show {
        buttons.set_visible(show);
    }
}

/// The rows on the lines of `target`: one each, kept between updates, the extra ones removed.
fn fill_all(ui: &Ui, target: &gtk::Box, rows: &[Value]) {
    let mut child = target.first_child();
    for v in rows {
        let row = child.clone().and_downcast::<gtk::Box>().unwrap_or_else(|| {
            let row = line(&ui.area);
            target.append(&row);
            row
        });
        fill(&row, v);
        child = row.next_sibling();
    }
    while let Some(extra) = child {
        child = extra.next_sibling();
        target.remove(&extra);
    }
}

/// Puts the chart's legend on screen: the first line, the rows (or their count when folded), the bar's events, and
/// each indicator pane's line.
pub fn show(ui: &Ui, s: &Session) {
    let v = s.legend_rows();
    let head = runs(&v["head"]["runs"]).into_iter().map(|(t, c, dim)| match c {
        Some(c) => format!("<span foreground='{c}'>{}</span>", esc(&t)),
        None => format!("<span alpha='{}%'>{}</span>", if dim { 60 } else { 100 }, esc(&t)),
    }).collect::<Vec<_>>().join("  ");
    if ui.legend.label() != head.as_str() {
        ui.legend.set_markup(&head);
    }
    let rows = v["rows"].as_array().cloned().unwrap_or_default();
    let fold = folded() && !rows.is_empty();
    fill_all(ui, &ui.legend_rows, if fold { &[] } else { &rows });
    // The compared symbols are never folded away (they aren't indicators).
    fill_all(ui, &ui.compare_chips, v["compares"].as_array().map(Vec::as_slice).unwrap_or_default());
    // Last, so that they come and go with the crosshair without moving the rows; no key, so no buttons.
    let events: Vec<Value> = v["events"].as_array().into_iter().flatten().map(|e| json!({"title": "", "values": [{"text": e}]})).collect();
    fill_all(ui, &ui.legend_events, &events);
    if let Some(over) = ui.legend_box.parent().and_downcast::<gtk::Overlay>() {
        let panes = v["panes"].as_array().cloned().unwrap_or_default();
        let mut shown = ui.pane_rows.borrow_mut();
        while shown.len() > panes.len() {
            if let Some(row) = shown.pop() {
                over.remove_overlay(&row);
            }
        }
        while shown.len() < panes.len() {
            let row = line(&ui.area);
            row.set_valign(gtk::Align::Start);
            over.add_overlay(&row);
            shown.push(row);
        }
        for (row, v) in shown.iter().zip(&panes) {
            fill(row, v);
        }
    }
    ui.legend_fold.set_visible(!rows.is_empty());
    let word = |k: &str| v["fold"][k].as_str().unwrap_or("").to_string();
    let (icon, text, tip) = if fold { ("pan-down-symbolic", word("count"), word("show")) } else { ("pan-up-symbolic", String::new(), word("hide")) };
    if ui.legend_fold.tooltip_text().as_deref() != Some(tip.as_str()) || fold {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        b.append(&gtk::Image::builder().icon_name(icon).pixel_size(10).build());
        if !text.is_empty() {
            b.append(&gtk::Label::new(Some(&text)));
        }
        ui.legend_fold.set_child(Some(&b));
        ui.legend_fold.set_tooltip_text(Some(&tip));
    }
}

/// Notes the drawing tools' box and the legend's height for the paint that follows: the legends start clear of the tools.
pub fn measure(st: &mut crate::State, legend_box: &gtk::Box) {
    let Some(over) = legend_box.parent() else { return };
    let tools = std::iter::successors(over.first_child(), |w| w.next_sibling()).find(|w| w.widget_name() == "drawing-tools" && w.is_visible());
    st.grid.tools = tools.and_then(|t| t.compute_bounds(&over)).filter(|b| b.width() > 0.0)
        .map(|b| Rect { x: b.x() as f64, y: b.y() as f64, w: b.width() as f64, h: b.height() as f64 });
    (st.grid.legend_w, st.grid.legend_h) = (legend_box.width() as f64, legend_box.height() as f64);
}

/// Puts each pane's line at the top of its pane in the active chart; from the draw, on the next idle and only when
/// one moved (a divider drag, a resize, another active chart).
pub fn place_panes(st: &crate::State, rows: &PaneRows) {
    let (_, end, _) = crate::grid::legend_margins(st);
    let (x, top) = if st.grid.frames.len() > 1 { st.grid.frames.get(st.grid.active).map_or((0.0, 0.0), |f| (f.0, f.1)) } else { (0.0, 0.0) };
    for (row, (_, y)) in rows.borrow().iter().zip(st.s.pane_tops()) {
        let left = x + chartizer_core::legend::inset(st.grid.tools, x, 6.0, top + y + 3.0, 20.0);
        let m = (left as i32, end, (top + y + 3.0) as i32);
        if (row.margin_start(), row.margin_end(), row.margin_top()) == m {
            continue;
        }
        let row = row.clone();
        gtk::glib::idle_add_local_once(move || {
            row.set_margin_start(m.0);
            row.set_margin_end(m.1);
            row.set_margin_top(m.2);
        });
    }
}

/// The lines' look and "win.legend-pick" (key, right button, x, y in the chart's area): a click on a line.
pub fn install(state: &crate::Shared, ui: &Rc<Ui>) {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(d) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let pick = gtk::gio::SimpleAction::new("legend-pick", Some(gtk::glib::VariantTy::new("(sbdd)").expect("a valid type")));
    let (st, u) = (state.clone(), ui.clone());
    pick.connect_activate(move |_, v| {
        let Some((key, menu, x, y)) = v.and_then(|v| v.get::<(String, bool, f64, f64)>()) else { return };
        st.borrow_mut().s.command(&json!({"cmd": "selectSeries", "key": key}));
        refresh(&st, &u);
        u.area.queue_draw();
        if menu {
            crate::series::legend_menu(&st, &u, &key, x, y);
        }
    });
    ui.actions.add_action(&pick);
    // Debug hooks, once the chart shows: CHARTIZER_LEGEND_MENU=<n> opens the n-th line's menu (from 1: the rows,
    // the compares, the panes), CHARTIZER_LEGEND_HOVER=<n> shows it as under the pointer.
    for (var, menu) in [("CHARTIZER_LEGEND_MENU", true), ("CHARTIZER_LEGEND_HOVER", false)] {
        let Some(n) = crate::env(var).and_then(|n| n.parse::<usize>().ok()) else { continue };
        let u = ui.clone();
        crate::ci::after(std::time::Duration::from_millis(2500), move || {
            let mut rows: Vec<gtk::Widget> = std::iter::successors(u.legend_rows.first_child(), |w| w.next_sibling()).filter(|w| w.can_target()).collect();
            rows.extend(std::iter::successors(u.compare_chips.first_child(), |w| w.next_sibling()));
            rows.extend(u.pane_rows.borrow().iter().map(|r| r.clone().upcast()));
            let Some(row) = rows.into_iter().nth(n.saturating_sub(1)) else { return };
            if menu {
                let at = row.compute_point(&u.area, &gtk::graphene::Point::new(40.0, 8.0)).map(|p| (p.x() as f64, p.y() as f64)).unwrap_or((40.0, 8.0));
                let _ = row.activate_action("win.legend-pick", Some(&(row.widget_name().to_string(), true, at.0, at.1).to_variant()));
            } else {
                row.set_state_flags(gtk::StateFlags::PRELIGHT, false);
                if let Some(b) = row.last_child() {
                    b.set_visible(true);
                }
            }
        });
    }
}

/// The chart in words as its accessible label, a second after the first of the changes (new bars, the crosshair).
pub fn speak(state: &crate::Shared, ui: &Rc<Ui>) {
    if ui.speaking.replace(true) {
        return;
    }
    let (state, ui) = (state.clone(), ui.clone());
    gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
        ui.speaking.set(false);
        ui.area.update_property(&[gtk::accessible::Property::Label(&state.borrow().s.spoken())]);
    });
}

/// For a handler that holds the window's state: the legend after a change.
pub fn refresh(state: &crate::Shared, ui: &Rc<Ui>) {
    show(ui, &state.borrow().s);
}
