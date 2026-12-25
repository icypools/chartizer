//! Paints a chart draw list (`chartizer_core::chart::Op`) into an RGBA pixel buffer with tiny-skia, text with
//! ab_glyph, for a look at a drawing without an app (examples/); the apps paint with their platform's own 2D API.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use chartizer_core::chart::{Anchor, Face, Op, Rgba, Seg, Weight};
use tiny_skia::{FillRule, LineCap, Mask, Paint, PathBuilder, Pixmap, Rect, Shader, Stroke, StrokeDash, Transform};

pub struct Painter<'f> {
    pub pixmap: Pixmap,
    scale: f32,
    font: FontRef<'f>,
    mono: Option<FontRef<'f>>,
}

fn color(c: Rgba) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0), c.a.clamp(0.0, 1.0)).unwrap()
}

fn path(segs: &[Seg]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for s in segs {
        match s {
            Seg::Move(x, y) => pb.move_to(*x as f32, *y as f32),
            Seg::Line(x, y) => pb.line_to(*x as f32, *y as f32),
            Seg::Rect(r) => {
                if let Some(rc) = Rect::from_xywh(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                    pb.push_rect(rc);
                }
            }
            Seg::Ellipse(r) => {
                if let Some(rc) = Rect::from_xywh(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                    pb.push_oval(rc);
                }
            }
            Seg::RoundRect(r, k) => {
                for q in chartizer_core::chart::round_rect_lines(*r, *k) {
                    match q {
                        Seg::Move(x, y) => pb.move_to(x as f32, y as f32),
                        Seg::Line(x, y) => pb.line_to(x as f32, y as f32),
                        _ => pb.close(),
                    }
                }
            }
            Seg::Close => pb.close(),
        }
    }
    pb.finish()
}

impl<'f> Painter<'f> {
    /// `width` × `height` points at `scale` pixels per point. `font`: a TrueType / OpenType font file (index 0 of a
    /// collection); `mono`: an optional monospaced one for themes that ask for it.
    pub fn new(width: f64, height: f64, scale: f32, font: &'f [u8], mono: Option<&'f [u8]>) -> Painter<'f> {
        let pw = (width as f32 * scale).ceil() as u32;
        let ph = (height as f32 * scale).ceil() as u32;
        Painter {
            pixmap: Pixmap::new(pw.max(1), ph.max(1)).unwrap(),
            scale,
            font: FontRef::try_from_slice_and_index(font, 0).expect("font"),
            mono: mono.and_then(|m| FontRef::try_from_slice_and_index(m, 0).ok()),
        }
    }

    pub fn paint(&mut self, ops: &[Op]) {
        let ts = Transform::from_scale(self.scale, self.scale);
        let mut clips: Vec<Mask> = vec![];
        for op in ops {
            let mask = clips.last();
            match op {
                Op::Fill { path: segs, color: c } => {
                    if let Some(p) = path(segs) {
                        let mut paint = Paint::default();
                        paint.set_color(color(*c));
                        paint.anti_alias = true;
                        self.pixmap.fill_path(&p, &paint, FillRule::Winding, ts, mask);
                    }
                }
                Op::Stroke { path: segs, color: c, width, dash } => {
                    if let Some(p) = path(segs) {
                        let mut paint = Paint::default();
                        paint.set_color(color(*c));
                        paint.anti_alias = true;
                        let mut st = Stroke { width: *width as f32, line_cap: LineCap::Butt, ..Default::default() };
                        if !dash.is_empty() {
                            st.dash = StrokeDash::new(dash.iter().map(|d| *d as f32).collect(), 0.0);
                        }
                        self.pixmap.stroke_path(&p, &paint, &st, ts, mask);
                    }
                }
                Op::Gradient { path: segs, top, bottom, y0, y1 } => {
                    if let Some(p) = path(segs) {
                        let shader = tiny_skia::LinearGradient::new(
                            tiny_skia::Point::from_xy(0.0, *y0 as f32),
                            tiny_skia::Point::from_xy(0.0, *y1 as f32),
                            vec![tiny_skia::GradientStop::new(0.0, color(*top)), tiny_skia::GradientStop::new(1.0, color(*bottom))],
                            tiny_skia::SpreadMode::Pad,
                            Transform::identity(),
                        );
                        let mut paint = Paint::default();
                        if let Some(s) = shader {
                            paint.shader = s;
                        } else {
                            paint.shader = Shader::SolidColor(color(*top));
                        }
                        paint.anti_alias = true;
                        self.pixmap.fill_path(&p, &paint, FillRule::Winding, ts, mask);
                    }
                }
                Op::Text { text, x, y, anchor, size, weight, face, color: c } => {
                    self.text(text, *x, *y, *anchor, *size, *weight >= Weight::Semibold, *face == Face::Mono, *c, mask.cloned())
                }
                Op::Clip(r) => {
                    let mut m = Mask::new(self.pixmap.width(), self.pixmap.height()).unwrap();
                    if let Some(rc) = Rect::from_xywh(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                        let p = PathBuilder::from_rect(rc);
                        m.fill_path(&p, FillRule::Winding, false, ts);
                    }
                    clips.push(m);
                }
                Op::Unclip => {
                    clips.pop();
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, x: f64, y: f64, anchor: Anchor, size: f64, bold: bool, mono: bool, c: Rgba, mask: Option<Mask>) {
        let font = if mono { self.mono.as_ref().unwrap_or(&self.font) } else { &self.font };
        let px = PxScale::from(size as f32 * self.scale);
        let sf = font.as_scaled(px);
        let width: f32 = s.chars().map(|ch| sf.h_advance(font.glyph_id(ch))).sum();
        let (mut pen_x, base) = {
            let x0 = x as f32 * self.scale;
            let yc = y as f32 * self.scale;
            let (ux, uy) = anchor.unit();
            // The anchor's y as the box's middle (the box: ascent to descent).
            let yc = yc + (sf.ascent() - sf.descent()) * (0.5 - uy as f32);
            let base = yc + (sf.ascent() + sf.descent()) / 2.0;
            (x0 - width * ux as f32, base)
        };
        let (w, h) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let data = self.pixmap.data_mut();
        let strokes = if bold { 2 } else { 1 };
        for ch in s.chars() {
            let gid = font.glyph_id(ch);
            for k in 0..strokes {
                let g = gid.with_scale_and_position(px, ab_glyph::point(pen_x + k as f32 * 0.6 * self.scale, base));
                if let Some(og) = font.outline_glyph(g) {
                    let bb = og.px_bounds();
                    og.draw(|gx, gy, cov| {
                        let (px_, py_) = (bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32);
                        if px_ < 0 || py_ < 0 || px_ >= w || py_ >= h {
                            return;
                        }
                        let mut a = cov * c.a;
                        if let Some(m) = &mask {
                            a *= m.data()[(py_ * w + px_) as usize] as f32 / 255.0;
                        }
                        if a <= 0.0 {
                            return;
                        }
                        let i = ((py_ * w + px_) * 4) as usize;
                        // Premultiplied source-over.
                        let (sr, sg, sb) = (c.r * a, c.g * a, c.b * a);
                        let inv = 1.0 - a;
                        data[i] = ((sr * 255.0) + data[i] as f32 * inv).min(255.0) as u8;
                        data[i + 1] = ((sg * 255.0) + data[i + 1] as f32 * inv).min(255.0) as u8;
                        data[i + 2] = ((sb * 255.0) + data[i + 2] as f32 * inv).min(255.0) as u8;
                        data[i + 3] = ((a * 255.0) + data[i + 3] as f32 * inv).min(255.0) as u8;
                    });
                }
            }
            pen_x += sf.h_advance(gid);
        }
    }

    pub fn save_png(&self, path: &str) -> Result<(), String> {
        self.pixmap.save_png(path).map_err(|e| e.to_string())
    }
}
