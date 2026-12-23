//! Ticker logos on a circle, drawn with Cairo. The core says which one a symbol gets and fetches, checks and keeps the
//! images (pages.rs `logo`); an image it fetched is scaled here (`keep`). Flags, icons on a tinted circle (commodities,
//! volatility), metals ("Au") and letters need none.

use crate::settings::rgba;
use crate::widgets::text;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    /// Key → its logo decoded once, shared by everything that shows it.
    static IMAGES: RefCell<HashMap<String, Pixbuf>> = RefCell::default();
}

/// A logo changed: decoded again where it shows next.
pub fn forget(key: &str) {
    IMAGES.with_borrow_mut(|i| i.remove(key));
}

/// A logo of `size` pixels for `symbol`, drawn again when its image comes or changes.
pub fn widget(symbol: &str, size: i32) -> gtk::DrawingArea {
    let req = json!({"fn": "logo", "symbol": symbol});
    let kind = Rc::new(RefCell::new(chartizer_ffi::call(&req)));
    let area = gtk::DrawingArea::builder().content_width(size).content_height(size).valign(gtk::Align::Center).halign(gtk::Align::Center).can_target(false).build();
    {
        let k = kind.borrow();
        for key in [&*k, &k["a"], &k["b"]].into_iter().filter(|k| k["kind"] == "remote").map(|k| text(k, "key")) {
            let (kind, req, on) = (kind.clone(), req.clone(), area.downgrade());
            crate::app::follow(&area, &format!("logo/{key}"), move || {
                kind.replace(chartizer_ffi::call(&req));
                if let Some(a) = on.upgrade() {
                    a.queue_draw();
                }
            });
        }
    }
    area.set_draw_func(move |a, cr, w, h| paint(cr, &kind.borrow(), 0.0, 0.0, w.min(h) as f64, adw::StyleManager::default().is_dark(), &a.color()));
    area
}

/// An image the core fetched ({"key","data","px","dots"}), scaled to "px" on its long side and handed back to keep, with its
/// pixels at "dots" × "dots" for the disc behind it; back without them when it doesn't decode (the core tries the next source).
pub fn keep(image: &Value) {
    let side = |k: &str| image[k].as_i64().unwrap_or_default() as i32;
    let (px, dots) = (side("px"), side("dots"));
    let small = |bytes: &[u8]| -> Option<(String, String)> {
        let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(bytes));
        let logo = Pixbuf::from_stream_at_scale(&stream, px, px, true, gio::Cancellable::NONE).ok()?;
        let ink = logo.add_alpha(false, 0, 0, 0).ok()?.scale_simple(dots, dots, InterpType::Bilinear)?;
        let (from, stride, row) = (ink.read_pixel_bytes(), ink.rowstride() as usize, dots as usize * 4);
        let rgba: Vec<u8> = (0..dots as usize).flat_map(|y| &from[y * stride..y * stride + row]).copied().collect();
        Some((glib::base64_encode(&logo.save_to_bufferv("png", &[]).ok()?).into(), glib::base64_encode(&rgba).into()))
    };
    let (png, px) = small(&glib::base64_decode(text(image, "data"))).unzip();
    chartizer_ffi::call(&json!({"fn": "logoKeep", "key": image["key"], "png": png, "px": px}));
}

fn circle(cr: &cairo::Context, x: f64, y: f64, s: f64) {
    cr.new_path();
    cr.arc(x + s / 2.0, y + s / 2.0, s / 2.0, 0.0, std::f64::consts::TAU);
}

fn ink(cr: &cairo::Context, c: &gdk::RGBA, alpha: f64) {
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, alpha);
}

/// White text centered in the circle.
fn words(cr: &cairo::Context, t: &str, x: f64, y: f64, s: f64, scale: f64) {
    let layout = pangocairo::functions::create_layout(cr);
    let mut font = gtk::pango::FontDescription::new();
    font.set_absolute_size(s * scale * gtk::pango::SCALE as f64);
    font.set_weight(gtk::pango::Weight::Bold);
    layout.set_font_description(Some(&font));
    layout.set_text(t);
    let (_, r) = layout.pixel_extents();
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.move_to(x + (s - r.width() as f64) / 2.0 - r.x() as f64, y + (s - r.height() as f64) / 2.0 - r.y() as f64);
    pangocairo::functions::show_layout(cr, &layout);
}

/// The icon a tinted circle carries (the Apple shells' SF Symbol), as a glyph every Linux desktop's fonts have.
fn glyph(icon: &str) -> &'static str {
    match icon {
        "oil" => "💧",
        "gas" => "🔥",
        "grain" => "🌾",
        "coffee" => "☕",
        "cocoa" => "🍫",
        "sugar" => "🧊",
        "cotton" => "☁",
        "livestock" => "🐾",
        "volatility" => "∿",
        "globe" => "🌐",
        _ => "📦",
    }
}

/// A logo in the square at (x, y) of side `s`; `fg` is the text color (the letter disc's tint).
fn paint(cr: &cairo::Context, k: &Value, x: f64, y: f64, s: f64, dark: bool, fg: &gdk::RGBA) {
    match text(k, "kind") {
        "pair" => {
            // Two smaller logos overlapping diagonally in the space of one, so spreads line up with the other rows.
            let part = s * 0.68;
            paint(cr, &k["a"], x, y, part, dark, fg);
            let (bx, by) = (x + s * 0.32, y + s * 0.32);
            circle(cr, bx - 0.5, by - 0.5, part + 1.0);
            let _ = cr.save();
            cr.set_operator(cairo::Operator::Clear);
            let _ = cr.fill();
            let _ = cr.restore();
            paint(cr, &k["b"], bx, by, part, dark, fg);
            return;
        }
        "remote" => {
            if let Some(img) = image(k) {
                let _ = cr.save();
                circle(cr, x, y, s);
                cr.clip();
                // A disc the logo's ink shows on.
                let c = |i: usize| k[if dark { "dark" } else { "light" }][i].as_f64().unwrap_or_default() / 255.0;
                cr.set_source_rgba(c(0), c(1), c(2), c(3));
                let _ = cr.paint();
                let (w, h) = (img.width() as f64, img.height() as f64);
                let scale = s / w.max(h).max(1.0);
                cr.translate(x + (s - w * scale) / 2.0, y + (s - h * scale) / 2.0);
                cr.scale(scale, scale);
                gdk::prelude::GdkCairoContextExt::set_source_pixbuf(cr, &img, 0.0, 0.0);
                cr.source().set_filter(cairo::Filter::Best);
                let _ = cr.paint();
                let _ = cr.restore();
                return;
            }
        }
        "flag" => {
            circle(cr, x, y, s);
            ink(cr, fg, 0.12);
            let _ = cr.fill_preserve();
            let _ = cr.save();
            cr.clip();
            words(cr, text(k, "text"), x, y, s, 1.05);
            let _ = cr.restore();
            return;
        }
        "symbol" => {
            circle(cr, x, y, s);
            ink(cr, &rgba(text(k, "color")), 1.0);
            let _ = cr.fill();
            words(cr, glyph(text(k, "icon")), x, y, s, 0.55);
            return;
        }
        "metal" => {
            let c = rgba(text(k, "color"));
            let (r, g, b) = (c.red() as f64, c.green() as f64, c.blue() as f64);
            let grad = cairo::LinearGradient::new(x, y, x + s, y + s);
            grad.add_color_stop_rgba(0.0, r, g, b, 0.75);
            grad.add_color_stop_rgb(1.0, r, g, b);
            circle(cr, x, y, s);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
            words(cr, text(k, "text"), x, y, s, 0.42);
            return;
        }
        _ => {}
    }
    // A letter: where there is no logo, or until it has loaded.
    circle(cr, x, y, s);
    ink(cr, fg, 0.3);
    let _ = cr.fill();
    words(cr, &text(k, "text").to_uppercase(), x, y, s, 0.5);
}

fn image(k: &Value) -> Option<Pixbuf> {
    let (key, png) = (text(k, "key"), k["png"].as_str()?);
    if let Some(i) = IMAGES.with_borrow(|i| i.get(key).cloned()) {
        return Some(i);
    }
    let img = Pixbuf::from_file(png).ok()?;
    IMAGES.with_borrow_mut(|i| i.insert(key.into(), img.clone()));
    Some(img)
}
