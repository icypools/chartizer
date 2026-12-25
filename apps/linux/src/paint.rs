//! Paints the core's draw list with Cairo and Pango.

use crate::widgets::said;
use chartizer_core::chart::{Face, Op, Rgba, Seg, Weight};
use gtk::cairo::{Context, LinearGradient};
use gtk::pango;

fn rgba(cr: &Context, c: Rgba) {
    cr.set_source_rgba(c.r as f64, c.g as f64, c.b as f64, c.a as f64);
}

fn path(cr: &Context, segs: &[Seg]) {
    cr.new_path();
    for s in segs {
        match s {
            Seg::Move(x, y) => cr.move_to(*x, *y),
            Seg::Line(x, y) => cr.line_to(*x, *y),
            Seg::Rect(r) => cr.rectangle(r.x, r.y, r.w, r.h),
            Seg::Ellipse(r) => {
                cr.new_sub_path();
                cr.save().ok();
                cr.translate(r.x + r.w / 2.0, r.y + r.h / 2.0);
                cr.scale((r.w / 2.0).max(0.01), (r.h / 2.0).max(0.01));
                cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
                cr.restore().ok();
            }
            Seg::RoundRect(r, k) => {
                let k = k.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
                let h = std::f64::consts::FRAC_PI_2;
                cr.new_sub_path();
                cr.arc(r.x + r.w - k, r.y + k, k, -h, 0.0);
                cr.arc(r.x + r.w - k, r.y + r.h - k, k, 0.0, h);
                cr.arc(r.x + k, r.y + r.h - k, k, h, 2.0 * h);
                cr.arc(r.x + k, r.y + k, k, 2.0 * h, 3.0 * h);
                cr.close_path();
            }
            Seg::Close => cr.close_path(),
        }
    }
}

fn font(size: f64, weight: Weight, face: Face) -> pango::FontDescription {
    let mut fd = pango::FontDescription::from_string(if face == Face::Mono { "Monospace" } else { "Sans" });
    fd.set_absolute_size(size * pango::SCALE as f64);
    fd.set_weight(match weight {
        Weight::Regular => pango::Weight::Normal,
        Weight::Medium => pango::Weight::Medium,
        Weight::Semibold => pango::Weight::Semibold,
        Weight::Bold => pango::Weight::Bold,
    });
    fd
}

/// The draw list of a core page ("ops").
pub fn text(cr: &Context, ops: &serde_json::Value) {
    paint(cr, &chartizer_core::draw_list::DrawList::read(said(ops)).ops());
}

/// Has the core place labels by Pango's measure of them (call once at start).
pub fn register_measure() {
    chartizer_core::chart::set_text_measure(Some(Box::new(|s: &str, size: f64, weight: Weight, face: Face| {
        use gtk::prelude::FontMapExt;
        let ctx = pangocairo::FontMap::default().create_context();
        let layout = pango::Layout::new(&ctx);
        layout.set_font_description(Some(&font(size, weight, face)));
        layout.set_text(s);
        let (w, h) = layout.pixel_size();
        (w as f64, h as f64)
    })));
}

pub fn paint(cr: &Context, ops: &[Op]) {
    for op in ops {
        match op {
            Op::Fill { path: p, color } => {
                path(cr, p);
                rgba(cr, *color);
                cr.fill().ok();
            }
            Op::Stroke { path: p, color, width, dash } => {
                path(cr, p);
                rgba(cr, *color);
                cr.set_line_width(*width);
                cr.set_dash(dash, 0.0);
                cr.stroke().ok();
                cr.set_dash(&[], 0.0);
            }
            Op::Gradient { path: p, top, bottom, y0, y1 } => {
                path(cr, p);
                let g = LinearGradient::new(0.0, *y0, 0.0, *y1);
                g.add_color_stop_rgba(0.0, top.r as f64, top.g as f64, top.b as f64, top.a as f64);
                g.add_color_stop_rgba(1.0, bottom.r as f64, bottom.g as f64, bottom.b as f64, bottom.a as f64);
                cr.set_source(&g).ok();
                cr.fill().ok();
            }
            Op::Text { text, x, y, anchor, size, weight, face, color } => {
                let layout = pangocairo::functions::create_layout(cr);
                layout.set_font_description(Some(&font(*size, *weight, *face)));
                layout.set_text(text);
                let (w, h) = layout.pixel_size();
                let (ux, uy) = anchor.unit();
                cr.move_to(x - w as f64 * ux, y - h as f64 * uy);
                rgba(cr, *color);
                pangocairo::functions::show_layout(cr, &layout);
            }
            Op::Clip(r) => {
                cr.save().ok();
                cr.rectangle(r.x, r.y, r.w, r.h);
                cr.clip();
            }
            Op::Unclip => {
                cr.restore().ok();
            }
        }
    }
}
