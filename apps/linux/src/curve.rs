//! The futures curve window (FuturesCurveView): summary tiles, the curve with 1W / 1M / 3M / 1Y ago overlays (drawn
//! by the core, hover shows a contract's numbers), and the contract table.

use crate::{env, paint, Shared, Ui};
use adw::prelude::*;
use chartizer_core::curve_view::{self, CurveContract, Overlay};
use chartizer_core::futures::{CurveSpec, Now};
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn spec_of(symbol: &str) -> Option<CurveSpec> {
    CurveSpec::of(symbol, Now::new(now(), chartizer_core::timezones::exchange_zone(symbol)))
}

fn overlays_path() -> std::path::PathBuf {
    crate::config_dir().join("curve-overlays.txt")
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    let symbol = state.borrow().s.symbol.clone();
    let Some(spec) = spec_of(&symbol) else {
        ui.toast.add_toast(crate::toast("No futures curve for this symbol"));
        return;
    };
    let win = crate::panel_dialog(ui, &format!("{} Futures Curve", spec.name), 900, 760);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    // Click the title to switch the curve to another symbol.
    let title = adw::WindowTitle::new(&format!("{} Futures Curve", spec.name), &format!("{} · {}", spec.root, spec.exchange));
    let switch = {
        let (state2, ui2, win2) = (state.clone(), ui.clone(), win.clone());
        crate::panel_symbol::switcher(state, ui, &symbol, &title, move |_| {
            win2.close();
            open(&state2, &ui2);
        })
    };
    header.set_title_widget(Some(&switch));
    tb.add_top_bar(&header);
    tb.set_content(Some(&gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build()));
    win.set_child(Some(&tb));
    win.present(Some(&ui.window));
    let demo = env("CHARTIZER_DEMO").is_some();
    let dark = adw::StyleManager::default().is_dark();
    glib::spawn_future_local(async move {
        let cs = crate::ci::blocking(move || if demo { curve_view::demo(&spec, now()) } else { chartizer_data::curve(&spec) }).await.unwrap_or_default();
        if cs.len() < 2 {
            tb.set_content(Some(&adw::StatusPage::builder().icon_name("view-continuous-symbolic").title("No contract prices available for this curve right now.").build()));
            return;
        }
        tb.set_content(Some(&content(Rc::new(cs), dark)));
    });
}

fn content(cs: Rc<Vec<CurveContract>>, dark: bool) -> gtk::ScrolledWindow {
    let t = now();
    let saved = env("CHARTIZER_CURVE_OVERLAYS").or_else(|| crate::user_read(overlays_path())).unwrap_or_else(|| "1M".into());
    let overlays = Rc::new(RefCell::new(curve_view::parse_overlays(&saved)));
    let hover = Rc::new(Cell::new(None::<usize>));
    let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
    root.set_margin_top(12);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);

    // Summary tiles.
    let tiles = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).min_children_per_line(2).max_children_per_line(4).column_spacing(28).row_spacing(10).homogeneous(true).build();
    for item in curve_view::summary(&cs).as_array().into_iter().flatten() {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        b.append(&gtk::Label::builder().label(item[0].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption", "dim-label"]).build());
        let v = gtk::Label::builder().xalign(0.0).css_classes(["title-4", "numeric"]).build();
        let text = glib::markup_escape_text(item[1].as_str().unwrap_or(""));
        match item[2].as_str() {
            Some(c) => v.set_markup(&format!("<span foreground='{c}'>{text}</span>")),
            None => v.set_text(&text),
        }
        if let Some(h) = item[3].as_str().filter(|h| !h.is_empty()) {
            b.set_tooltip_text(Some(h));
        }
        b.append(&v);
        tiles.insert(&b, -1);
    }
    root.append(&tiles);

    // Overlay toggles.
    let area = gtk::DrawingArea::builder().content_height(300).hexpand(true).build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.append(&gtk::Label::builder().use_markup(true).label("<span foreground='#2962FF'>●</span> Today").build());
    for o in Overlay::ALL {
        let c = gtk::CheckButton::builder().active(overlays.borrow().contains(&o)).build();
        c.set_child(Some(&gtk::Label::builder().use_markup(true).label(format!("<span foreground='{}'>●</span> {}", o.color(), o.title())).build()));
        let (overlays, area) = (overlays.clone(), area.clone());
        c.connect_toggled(move |c| {
            let mut v = overlays.borrow_mut();
            v.retain(|x| *x != o);
            if c.is_active() {
                v.push(o);
            }
            let ordered: Vec<Overlay> = Overlay::ALL.into_iter().filter(|x| v.contains(x)).collect();
            *v = ordered;
            let _ = std::fs::create_dir_all(crate::config_dir());
            crate::user_write(overlays_path(), v.iter().map(|x| x.id()).collect::<Vec<_>>().join(","));
            area.queue_draw();
        });
        row.append(&c);
    }
    root.append(&row);

    // The chart.
    {
        let (cs, overlays, hover) = (cs.clone(), overlays.clone(), hover.clone());
        area.set_draw_func(move |_, cr, w, h| paint::paint(cr, &curve_view::chart(&cs, &overlays.borrow(), t, w as f64, h as f64, dark, hover.get())));
    }
    let motion = gtk::EventControllerMotion::new();
    {
        let (cs, overlays, hover, area2) = (cs.clone(), overlays.clone(), hover.clone(), area.clone());
        motion.connect_motion(move |_, x, _| {
            let i = curve_view::index_at(cs.len(), area2.width() as f64, x);
            if i != hover.get() {
                hover.set(i);
                let tip = i.map(|i| {
                    let v = curve_view::tip(&cs[i], &overlays.borrow(), t);
                    let mut s = v["title"].as_str().unwrap_or("").to_string();
                    for l in v["lines"].as_array().into_iter().flatten() {
                        s += "\n";
                        s += l[0].as_str().unwrap_or("");
                    }
                    s
                });
                area2.set_tooltip_text(tip.as_deref());
                area2.queue_draw();
            }
        });
    }
    {
        let (hover, area2) = (hover.clone(), area.clone());
        motion.connect_leave(move |_| {
            hover.set(None);
            area2.queue_draw();
        });
    }
    area.add_controller(motion);
    root.append(&area);

    // The table.
    let table = curve_view::table(&cs, t);
    let grid = gtk::Grid::builder().column_spacing(18).row_spacing(3).build();
    for (i, c) in table["columns"].as_array().into_iter().flatten().enumerate() {
        grid.attach(&gtk::Label::builder().label(c.as_str().unwrap_or("")).xalign(if i < 2 { 0.0 } else { 1.0 }).css_classes(["caption-heading", "dim-label"]).build(), i as i32, 0, 1, 1);
    }
    for (r, row) in table["rows"].as_array().into_iter().flatten().enumerate() {
        let r = r as i32 + 1;
        grid.attach(&gtk::Label::builder().label(row["label"].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption-heading"]).build(), 0, r, 1, 1);
        grid.attach(&gtk::Label::builder().label(row["symbol"].as_str().unwrap_or("")).xalign(0.0).css_classes(["caption", "dim-label"]).build(), 1, r, 1, 1);
        grid.attach(&gtk::Label::builder().label(row["last"].as_str().unwrap_or("")).xalign(1.0).css_classes(["caption", "numeric"]).build(), 2, r, 1, 1);
        for (k, vs) in row["vs"].as_array().into_iter().flatten().enumerate() {
            let l = gtk::Label::builder().xalign(1.0).css_classes(["caption", "numeric"]).build();
            let text = vs[0].as_str().unwrap_or("—");
            match vs[1].as_str() {
                Some(c) => l.set_markup(&format!("<span foreground='{c}'>{}</span>", crate::esc(text))),
                None => {
                    l.set_text(text);
                    l.add_css_class("dim-label");
                }
            }
            grid.attach(&l, 3 + k as i32, r, 1, 1);
        }
    }
    root.append(&grid);
    root.append(&gtk::Label::builder().label(curve_view::SOURCE).wrap(true).xalign(0.0).css_classes(["caption", "dim-label"]).build());
    let clamp = adw::Clamp::builder().maximum_size(1000).child(&root).build();
    gtk::ScrolledWindow::builder().child(&clamp).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build()
}
