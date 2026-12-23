//! A chart's draw list for the Mac and iPhone: one buffer of numbers and one of UTF-8 text (DrawList in
//! apps/apple's ChartDrawList reads them), no JSON per frame. And how the platform measures text, for every app.

use chartizer_core::chart::{Face, Op, Rgba, Seg, Weight};
use std::ffi::{c_char, CStr};

/// How the platform measures text: (UTF-8 bytes, length, size, weight 0-3, face 0-2, out width and height).
pub type CzMeasure = extern "C" fn(*const u8, usize, f64, i32, i32, *mut f64);

/// Sets the text measure the core places labels with (null: back to the estimate). Call it once at start.
#[no_mangle]
pub extern "C" fn cz_set_text_measure(cb: Option<CzMeasure>) {
    chartizer_core::chart::set_text_measure(cb.map(|f| {
        Box::new(move |s: &str, size: f64, w: Weight, face: Face| {
            let mut out = [0.0f64; 2];
            f(s.as_ptr(), s.len(), size, w as i32, face as i32, out.as_mut_ptr());
            (out[0], out[1])
        }) as Box<chartizer_core::chart::MeasureFn>
    }));
}

/// A draw list in two buffers:
/// `nums`: per op its code then its numbers. 1 fill: color (4), path. 2 stroke: color, width, dash count, dashes, path.
/// 3 gradient: top color, bottom color, y0, y1, path. 4 text: color, x, y, anchor (x and y as fractions of the text's
/// box: SwiftUI's UnitPoint), size, weight (0 regular, 1 medium, 2 semibold, 3 bold), face (0 plain, 1 even-width
/// digits, 2 monospaced), text start and length in `text` (bytes). 5 clip: x, y, w, h. 6 unclip.
/// A path: its segment count, then per segment 1 move x y, 2 line x y, 3 rect x y w h, 4 ellipse x y w h, 5 close,
/// 6 rounded rect x y w h radius.
pub struct DrawList {
    nums: Vec<f64>,
    text: Vec<u8>,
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

pub fn encode(ops: &[Op]) -> DrawList {
    let mut n: Vec<f64> = Vec::with_capacity(ops.len() * 16);
    let mut t: Vec<u8> = vec![];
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
                n.push(*width);
                n.push(dash.len() as f64);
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
                n.extend_from_slice(&[*x, *y, ax, ay, *size, *weight as u8 as f64, *face as u8 as f64, t.len() as f64, s.len() as f64]);
                t.extend_from_slice(s.as_bytes());
            }
            Op::Clip(r) => n.extend_from_slice(&[5.0, r.x, r.y, r.w, r.h]),
            Op::Unclip => n.push(6.0),
        }
    }
    DrawList { nums: n, text: t }
}

/// A chart's draw list at a size, its newest price from the stream; free it with `cz_drawlist_free`. Null: it is gone.
#[no_mangle]
pub extern "C" fn cz_chart_draw(h: usize, width: f64, height: f64) -> *mut DrawList {
    std::panic::catch_unwind(|| {
        crate::charts::with(h, |c| {
            crate::live_quote(c);
            encode(&c.render(width, height))
        })
    })
    .ok()
    .flatten()
    .map_or(std::ptr::null_mut(), |d| Box::into_raw(Box::new(d)))
}

/// A window's chart, from the "ops" text its core call answered, as a draw list; free it with
/// `cz_drawlist_free`.
#[no_mangle]
pub extern "C" fn cz_drawlist_from_ops(ops: *const c_char) -> *mut DrawList {
    if ops.is_null() {
        return std::ptr::null_mut();
    }
    std::panic::catch_unwind(|| {
        let s = unsafe { CStr::from_ptr(ops) }.to_string_lossy();
        Box::into_raw(Box::new(encode(&chartizer_core::session::ops_from_str(&s))))
    })
    .unwrap_or(std::ptr::null_mut())
}

/// A draw list's numbers (`n` of them).
#[no_mangle]
pub extern "C" fn cz_drawlist_nums(d: *const DrawList, n: *mut usize) -> *const f64 {
    if d.is_null() || n.is_null() {
        return std::ptr::null();
    }
    let d = unsafe { &*d };
    unsafe { *n = d.nums.len() };
    d.nums.as_ptr()
}

/// A draw list's text (`n` bytes of UTF-8).
#[no_mangle]
pub extern "C" fn cz_drawlist_text(d: *const DrawList, n: *mut usize) -> *const u8 {
    if d.is_null() || n.is_null() {
        return std::ptr::null();
    }
    let d = unsafe { &*d };
    unsafe { *n = d.text.len() };
    d.text.as_ptr()
}

#[no_mangle]
pub extern "C" fn cz_drawlist_free(d: *mut DrawList) {
    if !d.is_null() {
        drop(unsafe { Box::from_raw(d) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chartizer_core::chart::{Anchor, Rect};

    #[test]
    fn encodes_ops() {
        let r = Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 };
        let ops = vec![
            Op::Clip(r),
            Op::Stroke { path: vec![Seg::Move(0.0, 0.0), Seg::Line(5.0, 5.0)], color: Rgba::BLACK, width: 1.5, dash: vec![2.0, 3.0] },
            Op::Text { text: "Jul".into(), x: 9.0, y: 8.0, anchor: Anchor::Center, size: 11.0, weight: Weight::Semibold, face: Face::Plain, color: Rgba::WHITE },
            Op::Unclip,
        ];
        let d = encode(&ops);
        assert_eq!(&d.nums[..5], &[5.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(&d.nums[5..19], &[2.0, 0.0, 0.0, 0.0, 1.0, 1.5, 2.0, 2.0, 3.0, 2.0, 1.0, 0.0, 0.0, 2.0]);
        assert_eq!(&d.nums[21..35], &[4.0, 1.0, 1.0, 1.0, 1.0, 9.0, 8.0, 0.5, 0.5, 11.0, 2.0, 0.0, 0.0, 3.0]);
        assert_eq!(d.nums.last(), Some(&6.0));
        assert_eq!(d.text, b"Jul");
    }
}
