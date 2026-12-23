//! The Mac's chart on a core session: Swift mirrors its chart into a `Session` and paints the session's draw
//! list (ChartDrawList.swift). Direct calls: bars cross as their own storage, the draw list comes back as one buffer
//! of numbers and one of UTF-8 text, no JSON per frame.

use chartizer_core::chart::{Face, Op, Rgba, Seg, Weight};
use chartizer_core::session::{MirrorView, Session};
use chartizer_core::Bar;
use std::ffi::{c_char, CStr};

fn session<'a>(h: usize) -> Option<&'a mut Session> {
    crate::charts::at(h).map(|s| unsafe { &mut *s })
}

fn text<'a>(p: *const c_char) -> &'a str {
    if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("") }
}

fn guarded(f: impl FnOnce() -> i32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(-1)
}

/// The chart's bars (`compare` null or empty), or a compare symbol's: Swift's `[Bar]` storage, `n` bars.
#[no_mangle]
pub extern "C" fn cz_mirror_bars(h: usize, bars: *const f64, n: usize, compare: *const c_char) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        // Swift times are seconds since 2001; the core's are unix seconds.
        let b: Vec<Bar> = if bars.is_null() || n == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(bars as *const Bar, n) }.iter().map(|x| Bar { time: x.time + 978_307_200.0, ..*x }).collect() };
        let c = text(compare);
        s.mirror_bars(b, (!c.is_empty()).then_some(c));
        1
    })
}

/// What the chart shows (`Session::mirror`'s JSON), then one recompute.
#[no_mangle]
pub extern "C" fn cz_mirror_state(h: usize, json: *const c_char) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        let v = serde_json::from_str::<serde_json::Value>(text(json)).unwrap_or_default();
        s.mirror(&v);
        1
    })
}

/// The view for the next render (`v`, `n` ≥ 5 numbers): width, height, crosshair x and y, another chart's crosshair time
/// (unix seconds); NaN for none. Then x, y, w, h of each box drawing labels keep clear of (the legend, tools over the
/// chart).
#[no_mangle]
pub extern "C" fn cz_mirror_view(h: usize, v: *const f64, n: usize) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        if v.is_null() || n < 5 {
            return -1;
        }
        let v = unsafe { std::slice::from_raw_parts(v, n) };
        s.mirror_view(&MirrorView {
            width: v[0],
            height: v[1],
            hover: (!v[2].is_nan() && !v[3].is_nan()).then_some((v[2], v[3])),
            sync_time: (!v[4].is_nan()).then_some(v[4]),
            keepouts: v[5..].chunks_exact(4).map(|r| chartizer_core::chart::Rect { x: r[0], y: r[1], w: r[2], h: r[3] }).collect(),
        });
        1
    })
}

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

/// A draw list in two buffers (DrawList in ChartDrawList.swift reads them):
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

/// The session's draw list at its mirrored size; free it with `cz_drawlist_free`.
#[no_mangle]
pub extern "C" fn cz_mirror_render(h: usize) -> *mut DrawList {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(s) = session(h) else { return std::ptr::null_mut() };
        let (w, ht) = s.size;
        Box::into_raw(Box::new(encode(&s.render(w, ht))))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// A window's chart, from the "ops" text its core call answered (fin_view.rs), as a draw list; free it with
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

    #[test]
    fn mirrors_a_chart() {
        let h = crate::cz_chart_new(0);
        let bars: Vec<f64> = (0..50).flat_map(|i| [i as f64 * 86_400.0, 100.0, 101.0, 99.0, 100.5, 1000.0]).collect();
        assert_eq!(cz_mirror_bars(h, bars.as_ptr(), 50, std::ptr::null()), 1);
        let state = std::ffi::CString::new(r#"{"symbol":"AAPL","interval":"D","settings":{"studies":[],"movingAverages":[],"drawings":[],"compareSymbols":[],"logScale":false,"percentScale":false,"inverted":false,"autoScale":true}}"#).unwrap();
        assert_eq!(cz_mirror_state(h, state.as_ptr()), 1);
        let view = [800.0, 500.0, f64::NAN, f64::NAN, f64::NAN];
        assert_eq!(cz_mirror_view(h, view.as_ptr(), view.len()), 1);
        let s = unsafe { &*crate::charts::at(h).unwrap() };
        assert_eq!(s.chart.bars.len(), 50);
        assert_eq!(s.chart.bars[0].time, 978_307_200.0);
        assert!(s.chart.averages.is_empty());
        let d = cz_mirror_render(h);
        let mut n = 0;
        assert!(!cz_drawlist_nums(d, &mut n).is_null() && n > 0);
        cz_drawlist_free(d);
        crate::cz_chart_free(h);
    }

    /// A shell's background load may still hold a handle its window freed (Windows closing a window, or quitting,
    /// while a load runs): calls on it do nothing, and a second free is harmless.
    #[test]
    fn a_freed_chart_is_left_alone() {
        let h = crate::cz_chart_new(0);
        let state = std::ffi::CString::new(r#"{"symbol":"AAPL","interval":"D"}"#).unwrap();
        crate::cz_chart_free(h);
        assert_eq!(cz_mirror_state(h, state.as_ptr()), -1);
        let sym = crate::cz_chart_symbol(h);
        assert!(unsafe { std::ffi::CStr::from_ptr(sym) }.to_bytes().is_empty());
        crate::cz_free(sym);
        crate::cz_chart_free(h);
        assert_ne!(crate::cz_chart_new(0), h, "an id is given once");
    }
}
