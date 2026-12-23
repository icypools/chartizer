//! A drawing as the apps take it: one list of numbers and one text, for a chart's frame as it is and for a page's chart
//! as the text "ops" in its answer.
//!
//! Per op its code, then its numbers. 1 fill: color (4), path. 2 stroke: color, width, dash count, dashes, path.
//! 3 gradient: top color, bottom color, y0, y1, path. 4 text: color, x, y, anchor (the point as fractions of the text's
//! box: 0, 0.5 or 1), size, weight (0 regular, 1 medium, 2 semibold, 3 bold), face (0 plain, 1 even-width digits,
//! 2 monospaced), its start and length in the text (bytes). 5 clip: x, y, w, h. 6 unclip.
//! A path: its segment count, then per segment 1 move x y, 2 line x y, 3 rect x y w h, 4 ellipse x y w h, 5 close,
//! 6 rounded rect x y w h radius.

use crate::chart::{Anchor, Face, Op, Rect, Rgba, Seg, Weight};

#[derive(Default)]
pub struct DrawList {
    pub nums: Vec<f64>,
    pub text: String,
}

fn color(n: &mut Vec<f64>, c: Rgba) {
    n.extend_from_slice(&[c.r as f64, c.g as f64, c.b as f64, c.a as f64]);
}

fn path(n: &mut Vec<f64>, p: &[Seg]) {
    n.push(p.len() as f64);
    for s in p {
        match s {
            Seg::Move(x, y) => n.extend_from_slice(&[1.0, *x, *y]),
            Seg::Line(x, y) => n.extend_from_slice(&[2.0, *x, *y]),
            Seg::Rect(r) => n.extend_from_slice(&[3.0, r.x, r.y, r.w, r.h]),
            Seg::Ellipse(r) => n.extend_from_slice(&[4.0, r.x, r.y, r.w, r.h]),
            Seg::Close => n.push(5.0),
            Seg::RoundRect(r, k) => n.extend_from_slice(&[6.0, r.x, r.y, r.w, r.h, *k]),
        }
    }
}

/// The numbers of a list, read one after the other; past the end there are only zeros.
struct Reader<'a>(std::slice::Iter<'a, f64>);

impl Reader<'_> {
    fn next(&mut self) -> f64 {
        self.0.next().copied().unwrap_or(0.0)
    }

    fn color(&mut self) -> Rgba {
        let [r, g, b, a] = [(); 4].map(|()| self.next() as f32);
        Rgba { r, g, b, a }
    }

    fn rect(&mut self) -> Rect {
        let [x, y, w, h] = [(); 4].map(|()| self.next());
        Rect { x, y, w, h }
    }

    fn path(&mut self) -> Vec<Seg> {
        let n = (self.next() as usize).min(self.0.len());
        (0..n)
            .map(|_| match self.next() as u8 {
                1 => Seg::Move(self.next(), self.next()),
                2 => Seg::Line(self.next(), self.next()),
                3 => Seg::Rect(self.rect()),
                4 => Seg::Ellipse(self.rect()),
                6 => Seg::RoundRect(self.rect(), self.next()),
                _ => Seg::Close,
            })
            .collect()
    }
}

impl DrawList {
    pub fn new(ops: &[Op]) -> DrawList {
        let mut n: Vec<f64> = Vec::with_capacity(ops.len() * 16);
        let mut text = String::new();
        for op in ops {
            match op {
                Op::Fill { path: p, color: c } => {
                    n.push(1.0);
                    color(&mut n, *c);
                    path(&mut n, p);
                }
                Op::Stroke { path: p, color: c, width, dash } => {
                    n.push(2.0);
                    color(&mut n, *c);
                    n.extend_from_slice(&[*width, dash.len() as f64]);
                    n.extend_from_slice(dash);
                    path(&mut n, p);
                }
                Op::Gradient { path: p, top, bottom, y0, y1 } => {
                    n.push(3.0);
                    color(&mut n, *top);
                    color(&mut n, *bottom);
                    n.extend_from_slice(&[*y0, *y1]);
                    path(&mut n, p);
                }
                Op::Text { text: s, x, y, anchor, size, weight, face, color: c } => {
                    n.push(4.0);
                    color(&mut n, *c);
                    let (ax, ay) = anchor.unit();
                    n.extend_from_slice(&[*x, *y, ax, ay, *size, *weight as u8 as f64, *face as u8 as f64, text.len() as f64, s.len() as f64]);
                    text.push_str(s);
                }
                Op::Clip(r) => n.extend_from_slice(&[5.0, r.x, r.y, r.w, r.h]),
                Op::Unclip => n.push(6.0),
            }
        }
        // (A painter can fail on what isn't a number.)
        n.iter_mut().filter(|v| !v.is_finite()).for_each(|v| *v = 0.0);
        DrawList { nums: n, text }
    }

    /// The drawing again, for the app that paints from the ops (Linux).
    pub fn ops(&self) -> Vec<Op> {
        let mut n = Reader(self.nums.iter());
        let mut ops = vec![];
        while n.0.len() > 0 {
            ops.push(match n.next() as u8 {
                1 => Op::Fill { color: n.color(), path: n.path() },
                2 => {
                    let (color, width, dashes) = (n.color(), n.next(), n.next() as usize);
                    Op::Stroke { color, width, dash: (0..dashes.min(n.0.len())).map(|_| n.next()).collect(), path: n.path() }
                }
                3 => Op::Gradient { top: n.color(), bottom: n.color(), y0: n.next(), y1: n.next(), path: n.path() },
                4 => {
                    let (color, x, y, at, size) = (n.color(), n.next(), n.next(), (n.next(), n.next()), n.next());
                    let weight = [Weight::Regular, Weight::Medium, Weight::Semibold, Weight::Bold][n.next() as usize & 3];
                    let face = [Face::Plain, Face::Digits, Face::Mono][(n.next() as usize).min(2)];
                    let (start, len) = (n.next() as usize, n.next() as usize);
                    let text = self.text.get(start..start + len).unwrap_or_default().to_string();
                    let anchor = Anchor::ALL.into_iter().find(|a| a.unit() == at).unwrap_or(Anchor::Leading);
                    Op::Text { text, x, y, anchor, size, weight, face, color }
                }
                5 => Op::Clip(n.rect()),
                _ => Op::Unclip,
            });
        }
        ops
    }

    /// The text "ops" of a page's chart, to four decimals.
    pub fn json(&self) -> String {
        serde_json::to_string(&(self.nums.iter().map(|v| (v * 1e4).round() / 1e4).collect::<Vec<_>>(), &self.text)).unwrap_or_default()
    }

    /// `json` read back; "": an empty drawing.
    pub fn read(json: &str) -> DrawList {
        let (nums, text) = serde_json::from_str(json).unwrap_or_default();
        DrawList { nums, text }
    }
}

/// `ops` as the "ops" of a page's answer.
pub fn json(ops: &[Op]) -> String {
    DrawList::new(ops).json()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_back() {
        let r = Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 };
        let text = |text: &str, anchor, weight, face| Op::Text { text: text.into(), x: 9.0, y: 8.0, anchor, size: 11.0, weight, face, color: Rgba::WHITE };
        let mut ops = vec![
            Op::Clip(r),
            Op::Stroke { path: vec![Seg::Move(0.0, 0.0), Seg::Line(5.0, 5.0)], color: Rgba::BLACK, width: 1.5, dash: vec![2.0, 3.0] },
            text("Jul", Anchor::Center, Weight::Semibold, Face::Plain),
            Op::Unclip,
        ];
        let d = DrawList::new(&ops);
        assert_eq!(&d.nums[..5], &[5.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(&d.nums[5..19], &[2.0, 0.0, 0.0, 0.0, 1.0, 1.5, 2.0, 2.0, 3.0, 2.0, 1.0, 0.0, 0.0, 2.0]);
        assert_eq!(&d.nums[21..35], &[4.0, 1.0, 1.0, 1.0, 1.0, 9.0, 8.0, 0.5, 0.5, 11.0, 2.0, 0.0, 0.0, 3.0]);
        assert_eq!((d.nums.last(), d.text.as_str()), (Some(&6.0), "Jul"));

        ops.push(Op::Fill { path: vec![Seg::Rect(r), Seg::Ellipse(r), Seg::RoundRect(r, 0.5), Seg::Close], color: Rgba::BLACK });
        ops.push(Op::Gradient { path: vec![Seg::Rect(r)], top: Rgba::WHITE, bottom: Rgba::BLACK, y0: 0.25, y1: 7.0 });
        ops.extend(Anchor::ALL.map(|a| text("−1 €", a, Weight::Bold, Face::Mono)));
        assert_eq!(DrawList::read(&json(&ops)).ops(), ops);
        // Nothing, or not one: an empty drawing.
        assert!(DrawList::read("").ops().is_empty() && DrawList::read("[[4,1],\"\"]").ops().len() == 1);
        assert_eq!(json(&[Op::Clip(Rect { x: f64::NAN, y: 1.23456, w: f64::INFINITY, h: 4.0 })]), "[[5.0,0.0,1.2346,0.0,4.0],\"\"]");
    }
}
