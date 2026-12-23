//! The futures curve window (FuturesCurveView): summary tiles, the curve with 1W / 1M / 3M / 1Y ago overlays (hover shows a
//! contract's numbers), and the contract table: the core's page (`curveView`).

use crate::widgets::{list, text};
use crate::{app, env, paint, Ui};
use adw::prelude::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// The page at a width, with the pointer at `hover`.
type Ask = Rc<dyn Fn(f64, Option<f64>) -> Value>;

pub fn open(ui: &Rc<Ui>) {
    if let Some(picked) = env("CHARTIZER_CURVE_OVERLAYS") {
        app::set_prefs(json!({"curve.overlays": picked}));
    }
    let symbol = ui.symbol();
    let ask: Ask = {
        let symbol = symbol.clone();
        Rc::new(move |w, hover| {
            let dark = adw::StyleManager::default().is_dark();
            chartizer_ffi::call(&json!({"fn": "curveView", "symbol": symbol, "w": w, "h": 300.0, "dark": dark, "hover": hover}))
        })
    };
    let win = crate::panel_dialog(ui, crate::w("futuresCurve"), 900, 760);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    // Click the title to switch the curve to another symbol.
    let title = adw::WindowTitle::new(&chartizer_core::symbols::display(&symbol), "");
    let switch = {
        let (ui, win) = (ui.clone(), win.clone());
        crate::panel_symbol::switcher(&ui.clone(), &symbol, &title, move |_| {
            win.close();
            open(&ui);
        })
    };
    header.set_title_widget(Some(&switch));
    tb.add_top_bar(&header);
    tb.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
    win.set_child(Some(&tb));
    let read = {
        let tb = tb.downgrade();
        move || {
            let (v, Some(tb)) = (ask(860.0, None), tb.upgrade()) else { return };
            if v["title"].is_string() {
                title.set_title(text(&v, "title"));
                title.set_subtitle(text(&v, "subtitle"));
            }
            // Null contracts are on their way: "curve" tells when they are in.
            if v["loading"] != true {
                match v["empty"].as_str() {
                    // (Switched to a symbol without one: the window says so, and switches back.)
                    Some(none) => tb.set_content(Some(&adw::StatusPage::builder().icon_name("view-continuous-symbolic").title(none).build())),
                    None => tb.set_content(Some(&content(&v, &ask))),
                }
            }
        }
    };
    read();
    app::follow(&tb, "curve", read);
    win.present(Some(&ui.window));
}

fn content(v: &Value, ask: &Ask) -> gtk::ScrolledWindow {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).margin_top(12).margin_bottom(16).margin_start(16).margin_end(16).build();
    root.append(&crate::widgets::figures(&v["summary"], 4, 28));

    let area = gtk::DrawingArea::builder().content_height(300).hexpand(true).build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let mark = |o: &Value| gtk::Label::builder().use_markup(true).label(format!("<span foreground='{}'>●</span> {}", text(o, "color"), text(o, "title"))).build();
    row.append(&mark(&v["today"]));
    for (k, o) in list(v, "overlays").enumerate() {
        let c = gtk::CheckButton::builder().active(o["on"] == true).child(&mark(o)).build();
        let on = { let ask = ask.clone(); move || ask(860.0, None)["overlays"][k]["on"] == true };
        let (id, shown) = (o["id"].clone(), on.clone());
        c.connect_toggled(move |c| if shown() != c.is_active() {
            chartizer_ffi::call(&json!({"fn": "curveToggle", "id": id}));
        });
        let (check, area) = (c.downgrade(), area.clone());
        app::follow(&c, "prefs", move || if let Some(c) = check.upgrade() {
            c.set_active(on());
            area.queue_draw();
        });
        row.append(&c);
    }
    root.append(&row);

    let hover = Rc::new(Cell::new(None::<f64>));
    {
        let (ask, hover) = (ask.clone(), hover.clone());
        area.set_draw_func(move |_, cr, w, _| paint::text(cr, &ask(w as f64, hover.get())["ops"]));
    }
    let motion = gtk::EventControllerMotion::new();
    let point = {
        let (ask, area) = (ask.clone(), area.downgrade());
        move |x: Option<f64>| if let Some(area) = area.upgrade() {
            hover.set(x);
            let v = ask(area.width() as f64, x);
            let tip = v["tip"]["text"].as_str();
            if area.tooltip_text().as_deref() != tip {
                area.set_tooltip_text(tip);
                area.queue_draw();
            }
        }
    };
    let left = point.clone();
    motion.connect_motion(move |_, x, _| point(Some(x)));
    motion.connect_leave(move |_| left(None));
    area.add_controller(motion);
    root.append(&area);

    let table = &v["table"];
    let grid = gtk::Grid::builder().column_spacing(18).row_spacing(3).build();
    let cell = |t: &str, x: f32, css: [&str; 2]| gtk::Label::builder().label(t).xalign(x).css_classes(css).build();
    for (i, c) in list(table, "columns").enumerate() {
        grid.attach(&cell(c.as_str().unwrap_or(""), if i < 2 { 0.0 } else { 1.0 }, ["caption-heading", "dim-label"]), i as i32, 0, 1, 1);
    }
    for (r, row) in (1..).zip(list(table, "rows")) {
        grid.attach(&cell(text(row, "label"), 0.0, ["caption-heading", ""]), 0, r, 1, 1);
        grid.attach(&cell(text(row, "symbol"), 0.0, ["caption", "dim-label"]), 1, r, 1, 1);
        grid.attach(&cell(text(row, "last"), 1.0, ["caption", "numeric"]), 2, r, 1, 1);
        for (k, vs) in (3..).zip(list(row, "vs")) {
            let l = cell(vs[0].as_str().unwrap_or("—"), 1.0, ["caption", "numeric"]);
            match vs[1].as_str() {
                Some(c) => l.set_markup(&format!("<span foreground='{c}'>{}</span>", crate::esc(&l.label()))),
                None => l.add_css_class("dim-label"),
            }
            grid.attach(&l, k, r, 1, 1);
        }
    }
    root.append(&grid);
    root.append(&gtk::Label::builder().label(text(v, "source")).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    let clamp = adw::Clamp::builder().maximum_size(1000).child(&root).build();
    gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build()
}
