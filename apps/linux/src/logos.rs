//! Ticker logos (Logos.swift): the core says which logo a symbol gets (`chartizer_core::logo`), fetches, re-checks
//! and keeps the images (`chartizer_data::logos`, a week between checks); this draws them with Cairo on a circle and
//! downsamples a fetched image to 36 px with gdk-pixbuf. A cached logo shows at once; a changed one is redrawn when its
//! background check brings it. Flags, icons on a tinted circle (commodities, volatility), metals ("Au") and letters
//! need no network. Shown in the watchlist rows and the Financials and Options titles.

use chartizer_core::logo::{self, LogoKind};
use chartizer_data::logos;
use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;

/// A loaded image and its ink (core logo_ink: dark, light, mixed or opaque), which picks the disc behind it.
#[derive(Clone)]
struct Image {
    pixbuf: Pixbuf,
    ink: chartizer_core::logo::LogoInk,
}

enum Slot {
    Loading,
    Ready(Image),
    Missing,
}

thread_local! {
    static MEMORY: RefCell<HashMap<String, Slot>> = RefCell::new(HashMap::new());
    /// The widgets showing each remote logo, redrawn when it arrives or changes at its source.
    static AREAS: RefCell<HashMap<String, Vec<glib::WeakRef<gtk::DrawingArea>>>> = RefCell::new(HashMap::new());
}

fn redraw(key: &str) {
    AREAS.with(|a| {
        if let Some(list) = a.borrow_mut().get_mut(key) {
            list.retain(|w| w.upgrade().map(|w| w.queue_draw()).is_some());
        }
    });
}

/// A logo of `size` pixels for `symbol`.
pub fn widget(symbol: &str, size: i32) -> gtk::DrawingArea {
    let kind = logo::kind(symbol, chartizer_core::names::now());
    let area = gtk::DrawingArea::builder().content_width(size).content_height(size).valign(gtk::Align::Center).halign(gtk::Align::Center).build();
    area.set_can_target(false);
    request(&kind, &area);
    area.set_draw_func(move |a, cr, w, h| {
        let s = w.min(h) as f64;
        let dark = adw::StyleManager::default().is_dark();
        paint(cr, &kind, 0.0, 0.0, s, dark, &a.color());
    });
    area
}

/// Starts loading the remote images a kind needs; `area` is redrawn when they arrive.
fn request(kind: &LogoKind, area: &gtk::DrawingArea) {
    match kind {
        LogoKind::Pair(a, b) => {
            request(a, area);
            request(b, area);
        }
        LogoKind::Remote { key, urls } => {
            AREAS.with(|a| {
                // Rows rebuilt since leave dead entries: drop them so the list doesn't grow with every rebuild.
                let mut a = a.borrow_mut();
                let list = a.entry(key.clone()).or_default();
                list.retain(|w| w.upgrade().is_some());
                list.push(area.downgrade());
            });
            let start = MEMORY.with(|m| {
                let mut m = m.borrow_mut();
                if m.contains_key(key) {
                    return false;
                }
                m.insert(key.clone(), Slot::Loading);
                true
            });
            if start && crate::env("CHARTIZER_DEMO").is_none() {
                load(key.clone(), urls.clone());
            } else if start {
                MEMORY.with(|m| m.borrow_mut().insert(key.clone(), Slot::Missing));
            }
        }
        _ => {}
    }
}

fn finish(key: &str, img: Option<Image>) {
    MEMORY.with(|m| m.borrow_mut().insert(key.to_string(), img.map(Slot::Ready).unwrap_or(Slot::Missing)));
    redraw(key);
}

/// The disk copy first (re-checked in the background when due), else a fetch from the sources in order.
fn load(key: String, urls: Vec<String>) {
    glib::spawn_future_local(async move {
        let k = key.clone();
        let found = crate::ci::blocking(move || logos::lookup(&k, chartizer_data::net::now())).await.unwrap_or_default();
        if let Some(img) = found.png.as_ref().and_then(|p| Pixbuf::from_file(p).ok()).map(image) {
            finish(&key, Some(img));
            if found.due {
                // A changed logo replaces the old one wherever it shows.
                if let Some(img) = fetch(&key, &urls, true).await {
                    finish(&key, Some(img));
                }
            }
            return;
        }
        if found.miss {
            finish(&key, None);
            return;
        }
        let img = fetch(&key, &urls, false).await;
        finish(&key, img);
    });
}

/// The core fetches (from `start`: the next source when an image doesn't decode) and decides; this downsamples and
/// hands the image back to keep.
async fn fetch(key: &str, urls: &[String], check: bool) -> Option<Image> {
    let mut start = 0;
    while start < urls.len() {
        let (k, u) = (key.to_string(), urls.to_vec());
        let r = crate::ci::blocking(move || logos::fetch(&k, &u, start, check, chartizer_data::net::now())).await.ok()?;
        let logos::Fetch::New { bytes, hash, index } = r else { return None };
        if let Some((pixbuf, png)) = downsample(&bytes, 36) {
            let (k, url) = (key.to_string(), urls[index].clone());
            let _ = crate::ci::blocking(move || logos::store(&k, &png, &hash, &url, chartizer_data::net::now())).await;
            return Some(image(pixbuf));
        }
        start = index + 1;
    }
    if !check {
        let k = key.to_string();
        let _ = crate::ci::blocking(move || logos::note_miss(&k)).await;
    }
    None
}

/// Decoded and scaled to `px` on the long side, and that as PNG.
fn downsample(bytes: &[u8], px: i32) -> Option<(Pixbuf, Vec<u8>)> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(bytes));
    let pb = Pixbuf::from_stream_at_scale(&stream, px, px, true, None::<&gio::Cancellable>).ok()?;
    let png = pb.save_to_bufferv("png", &[]).ok()?;
    Some((pb, png))
}

fn image(pixbuf: Pixbuf) -> Image {
    let ink = ink(&pixbuf);
    Image { pixbuf, ink }
}

/// The logo's ink, measured on a 24 × 24 copy (an image without alpha is opaque).
fn ink(pb: &Pixbuf) -> chartizer_core::logo::LogoInk {
    use chartizer_core::logo::{logo_ink, LogoInk};
    let n = 24;
    let Some(small) = pb.scale_simple(n, n, gtk::gdk_pixbuf::InterpType::Bilinear) else { return LogoInk::Opaque };
    if !small.has_alpha() || small.n_channels() != 4 {
        return LogoInk::Opaque;
    }
    let stride = small.rowstride() as usize;
    let px = small.read_pixel_bytes();
    let rgba: Vec<u8> = (0..n as usize).flat_map(|y| px[y * stride..y * stride + n as usize * 4].to_vec()).collect();
    logo_ink(&rgba)
}

fn hex(c: &str) -> (f64, f64, f64) {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0x888888);
    (((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0)
}

fn circle(cr: &gtk::cairo::Context, x: f64, y: f64, s: f64) {
    cr.new_path();
    cr.arc(x + s / 2.0, y + s / 2.0, s / 2.0, 0.0, std::f64::consts::TAU);
}

/// Text centered in the circle (white unless `color` is given).
fn text(cr: &gtk::cairo::Context, t: &str, x: f64, y: f64, s: f64, scale: f64, bold: bool, color: Option<&gdk::RGBA>) {
    let layout = pangocairo::functions::create_layout(cr);
    let mut font = gtk::pango::FontDescription::new();
    font.set_absolute_size(s * scale * gtk::pango::SCALE as f64);
    if bold {
        font.set_weight(gtk::pango::Weight::Bold);
    }
    layout.set_font_description(Some(&font));
    layout.set_text(t);
    let (_, ink) = layout.pixel_extents();
    match color {
        Some(c) => cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64),
        None => cr.set_source_rgb(1.0, 1.0, 1.0),
    }
    cr.move_to(x + (s - ink.width() as f64) / 2.0 - ink.x() as f64, y + (s - ink.height() as f64) / 2.0 - ink.y() as f64);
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

fn letter(cr: &gtk::cairo::Context, t: &str, x: f64, y: f64, s: f64, fg: &gdk::RGBA) {
    circle(cr, x, y, s);
    cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.3);
    let _ = cr.fill();
    text(cr, &t.to_uppercase(), x, y, s, 0.5, true, None);
}

/// Draws a logo in the square at (x, y) of side `s`; `fg` is the text color (the letter disc's tint).
pub fn paint(cr: &gtk::cairo::Context, kind: &LogoKind, x: f64, y: f64, s: f64, dark: bool, fg: &gdk::RGBA) {
    match kind {
        LogoKind::Pair(a, b) => {
            // Two smaller logos overlapping diagonally in the space of one, so spreads line up with the other rows.
            let k = s * 0.68;
            paint(cr, a, x, y, k, dark, fg);
            let (bx, by) = (x + s * 0.32, y + s * 0.32);
            circle(cr, bx - 0.5, by - 0.5, k + 1.0);
            let _ = cr.save();
            cr.set_operator(gtk::cairo::Operator::Clear);
            let _ = cr.fill();
            let _ = cr.restore();
            paint(cr, b, bx, by, k, dark, fg);
        }
        LogoKind::Remote { key, .. } => {
            let img = MEMORY.with(|m| match m.borrow().get(key) {
                Some(Slot::Ready(i)) => Some(i.clone()),
                _ => None,
            });
            let Some(img) = img else {
                return letter(cr, &key.trim_start_matches("coin-").chars().next().map(String::from).unwrap_or_default(), x, y, s, fg);
            };
            let _ = cr.save();
            circle(cr, x, y, s);
            cr.clip();
            // The disc follows the logo's ink (core logo_disc): white on light themes, dark grey for light ink (QQQ's
            // white marks); dark themes a faint one, a soft white one for dark ink that would vanish.
            let (r, g, b, a) = chartizer_core::logo::logo_disc(dark, img.ink);
            cr.set_source_rgba(r, g, b, a);
            let _ = cr.paint();
            let (w, h) = (img.pixbuf.width() as f64, img.pixbuf.height() as f64);
            let k = s / w.max(h).max(1.0);
            cr.translate(x + (s - w * k) / 2.0, y + (s - h * k) / 2.0);
            cr.scale(k, k);
            gtk::gdk::prelude::GdkCairoContextExt::set_source_pixbuf(cr, &img.pixbuf, 0.0, 0.0);
            cr.source().set_filter(gtk::cairo::Filter::Best);
            let _ = cr.paint();
            let _ = cr.restore();
        }
        LogoKind::Flag(f) => {
            circle(cr, x, y, s);
            cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.12);
            let _ = cr.fill_preserve();
            let _ = cr.save();
            cr.clip();
            text(cr, f, x, y, s, 1.05, false, None);
            let _ = cr.restore();
        }
        LogoKind::Symbol(icon, _, color) => {
            let (r, g, b) = hex(color);
            circle(cr, x, y, s);
            cr.set_source_rgb(r, g, b);
            let _ = cr.fill();
            text(cr, glyph(icon), x, y, s, 0.55, true, None);
        }
        LogoKind::Metal(t, color) => {
            let (r, g, b) = hex(color);
            let grad = gtk::cairo::LinearGradient::new(x, y, x + s, y + s);
            grad.add_color_stop_rgba(0.0, r, g, b, 0.75);
            grad.add_color_stop_rgb(1.0, r, g, b);
            circle(cr, x, y, s);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
            text(cr, t, x, y, s, 0.42, true, None);
        }
        LogoKind::Letter(t) => letter(cr, t, x, y, s, fg),
    }
}

/// "Clear Cache": the logos no source had are asked again.
pub fn forget() {
    MEMORY.with(|m| m.borrow_mut().retain(|_, v| matches!(v, Slot::Ready(_))));
}
