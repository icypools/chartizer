//! The Mac's chart on a core session: Swift mirrors its chart into a `Session` and paints the session's draw
//! list (ChartDrawList.swift). Direct calls: bars cross as their own storage, the draw list comes back as one buffer
//! of numbers and one of UTF-8 text, no JSON per frame.

use chartizer_core::chart::{Face, Op, Rgba, Seg, Weight};
use chartizer_core::session::{MirrorView, Session};
use chartizer_core::Bar;
use std::ffi::{c_char, CStr};

fn session<'a>(h: *mut Session) -> Option<&'a mut Session> {
    if crate::live(h) { Some(unsafe { &mut *h }) } else { None }
}

fn text<'a>(p: *const c_char) -> &'a str {
    if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("") }
}

fn guarded(f: impl FnOnce() -> i32) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(-1)
}

/// The chart's bars (`compare` null or empty), or a compare symbol's: Swift's `[Bar]` storage, `n` bars.
#[no_mangle]
pub extern "C" fn cz_mirror_bars(h: *mut Session, bars: *const f64, n: usize, compare: *const c_char) -> i32 {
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
pub extern "C" fn cz_mirror_state(h: *mut Session, json: *const c_char) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        let v = serde_json::from_str::<serde_json::Value>(text(json)).unwrap_or_default();
        s.mirror(&v);
        1
    })
}

/// The studies the session computed in its last recompute, for these ids (a JSON array of study ids), in the
/// `cz_studies` handle's shape (read with `cz_studies_meta` / `_values` / `_colors`, freed with `cz_studies_free`); an
/// id it has no output for (a hidden study, net volume) is `null` in the meta. NULL when the ids can't be read.
#[no_mangle]
pub extern "C" fn cz_mirror_studies(h: *mut Session, ids: *const c_char) -> *mut crate::swift_fast::CzStudies {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let s = session(h)?;
        let ids: Vec<String> = serde_json::from_str(text(ids)).ok()?;
        let outs = ids.iter().map(|id| s.study_outputs.iter().find(|e| e.0 == *id).map(|e| e.1.clone())).collect();
        crate::swift_fast::pack(outs)
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

/// Moves the session's view and gives it back (`out`: bars across, bars scrolled off the right). `op` 0 sets them
/// (`a`, `b`; NaN keeps one), 1 a scroll (`a` dx, `b` dy, `c` precise, `d` plot width), 2 a pinch (`a`
/// magnification, `d` plot width), 3 a drag (`a` points sideways, `b` points a bar), 4 ends the pinch (`a` 0) or the drag (1), 5 a zoom
/// from outside (`a` bars, `d` plot width; returns 0 when nothing moves). -1 on a bad call.
#[no_mangle]
pub extern "C" fn cz_view(h: *mut Session, op: i32, a: f64, b: f64, c: f64, d: f64, out: *mut f64) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        let moved = match op {
            0 => {
                s.view_set(a, b);
                true
            }
            1 => {
                s.view_scroll(a, b, c != 0.0, d);
                true
            }
            2 => {
                s.view_pinch(a, d);
                true
            }
            3 => {
                s.view_drag(a, b);
                true
            }
            4 => {
                s.view_end(a != 0.0);
                true
            }
            5 => s.view_zoom(a, d),
            _ => return -1,
        };
        if !out.is_null() {
            let o = unsafe { std::slice::from_raw_parts_mut(out, 2) };
            o[0] = s.chart.visible_count;
            o[1] = s.chart.right_offset;
        }
        moved as i32
    })
}

/// Moves the session's hand-set price range and gives it back (`out`: low, high; NaN when the range is auto-fitted).
/// `op` 0 sets it (`a`, `b`; NaN: auto), 1 a pinch over the price axis (`a` magnification; `b`, `c` the range in view
/// when it began), 2 a drag (`a` points down; `b`, `c` the range in view when it began; `d` the plot's height; `e` 0
/// over the plot, 1 over an inverted plot, 2 on the price axis), 3 ends the pinch (`a` 0) or the drag (1). -1 on a
/// bad call.
#[no_mangle]
pub extern "C" fn cz_price(h: *mut Session, op: i32, a: f64, b: f64, c: f64, d: f64, e: f64, out: *mut f64) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        match op {
            0 => s.price_set((!a.is_nan() && !b.is_nan()).then_some((a, b))),
            1 => s.price_pinch(a, (b, c)),
            2 => s.price_drag(a, (b, c), e == 2.0, d, e == 1.0),
            3 => s.price_end(a != 0.0),
            _ => return -1,
        }
        if !out.is_null() {
            let o = unsafe { std::slice::from_raw_parts_mut(out, 2) };
            let r = s.chart.manual_range.unwrap_or((f64::NAN, f64::NAN));
            (o[0], o[1]) = r;
        }
        1
    })
}

/// An indicator pane gesture on pane `k` (its place top to bottom); returns the pane's stretch or height (NaN for an
/// end, -1 on a bad call). `op` 0 a pinch on its axis (`a` magnification, `b` its stretch when it began), 1 a drag on
/// its axis (`a` points down, `b` the same), 2 ends the stretch, 3 a resize (`a` points taller, `b` its height when it
/// began), 4 ends the resize.
#[no_mangle]
pub extern "C" fn cz_pane(h: *mut Session, op: i32, k: usize, a: f64, b: f64) -> f64 {
    let Some(s) = session(h) else { return -1.0 };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match op {
        0 | 1 => s.pane_stretch(k, op == 0, a, b),
        2 | 4 => {
            s.pane_end(op == 4);
            f64::NAN
        }
        3 => s.pane_resize(k, a, b),
        _ => -1.0,
    }))
    .unwrap_or(-1.0)
}

/// What the session computed in its last recompute for a shell's legend and hit tests (`*len` numbers, owned by the
/// session until its next recompute): `kind` 0 an average's values (`key`: its id), 1 a compare line lined up with the
/// bars (`key`: its symbol), 2 the event markers as (bar, place in the mirrored events) pairs. NULL when there is none.
#[no_mangle]
pub extern "C" fn cz_mirror_series(h: *mut Session, kind: i32, key: *const c_char, len: *mut usize) -> *const f64 {
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let s = session(h)?;
        let k = text(key);
        let v: &[f64] = match kind {
            0 => match s.chart.average_keys.iter().position(|a| *a == format!("ma:{k}")) {
                Some(i) => &s.chart.averages.get(i)?.values,
                None => &s.ma_values.iter().find(|e| e.0 == k)?.1,
            },
            1 => match s.chart.compares.iter().position(|c| c.name == k) {
                Some(i) => &s.chart.compares[i].values,
                None => &s.compare_values.iter().find(|e| e.0 == k)?.1,
            },
            2 => {
                s.event_flat = s.event_slots.iter().flat_map(|&(b, j)| [b as f64, j as f64]).collect();
                &s.event_flat
            }
            _ => return None,
        };
        Some((v.as_ptr(), v.len()))
    }))
    .ok()
    .flatten();
    let Some((p, n)) = out else { return std::ptr::null() };
    if !len.is_null() {
        unsafe { *len = n };
    }
    p
}

/// The view (`v`, `n` ≥ 9 numbers): width, height, right offset, bars across, manual range low and high, crosshair x
/// and y, another chart's crosshair time (unix seconds); NaN for none. Then (n ≥ 13) the pane being resized and its
/// height, the pane being stretched and its stretch (NaN for none), then x, y, w, h of each box drawing labels keep
/// clear of (the legend, tools over the chart).
#[no_mangle]
pub extern "C" fn cz_mirror_view(h: *mut Session, v: *const f64, n: usize) -> i32 {
    guarded(|| {
        let Some(s) = session(h) else { return -1 };
        if v.is_null() || n < 9 {
            return -1;
        }
        let v = unsafe { std::slice::from_raw_parts(v, n) };
        let pane = |k: f64, x: f64| (!k.is_nan() && k >= 0.0 && !x.is_nan()).then_some((k as usize, x));
        let (pane_drag, pane_stretch) = if n >= 13 { (pane(v[9], v[10]), pane(v[11], v[12])) } else { (None, None) };
        let keepouts = v[13.min(n)..].chunks_exact(4).map(|r| chartizer_core::chart::Rect { x: r[0], y: r[1], w: r[2], h: r[3] }).collect();
        let opt2 = |a: f64, b: f64| (!a.is_nan() && !b.is_nan()).then_some((a, b));
        s.mirror_view(&MirrorView {
            width: v[0],
            height: v[1],
            right_offset: v[2],
            visible_count: v[3],
            manual_range: opt2(v[4], v[5]),
            hover: opt2(v[6], v[7]),
            sync_time: (!v[8].is_nan()).then_some(v[8]),
            keepouts,
            pane_drag,
            pane_stretch,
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

/// The session's draw list at its mirrored size; free it with `cz_drawlist_free`.
#[no_mangle]
pub extern "C" fn cz_mirror_render(h: *mut Session) -> *mut DrawList {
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
        let view = [800.0, 500.0, 0.0, 40.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN];
        assert_eq!(cz_mirror_view(h, view.as_ptr(), view.len()), 1);
        let s = unsafe { &*h };
        assert_eq!(s.chart.bars.len(), 50);
        assert_eq!(s.chart.bars[0].time, 978_307_200.0);
        assert!(s.chart.averages.is_empty());
        let d = cz_mirror_render(h);
        let mut n = 0;
        assert!(!cz_drawlist_nums(d, &mut n).is_null() && n > 0);
        cz_drawlist_free(d);
        cz_chart_free_for_test(h);
    }

    #[test]
    fn moves_the_view() {
        use chartizer_core::viewport::{drag_pan, pinch_zoom, scroll_pan};
        let h = crate::cz_chart_new(0);
        let bars: Vec<f64> = (0..500).flat_map(|i| [i as f64 * 86_400.0, 100.0, 101.0, 99.0, 100.5, 1000.0]).collect();
        assert_eq!(cz_mirror_bars(h, bars.as_ptr(), 500, std::ptr::null()), 1);
        let mut o = [0.0; 2];
        assert_eq!(cz_view(h, 0, 100.0, -5.0, 0.0, 0.0, o.as_mut_ptr()), 1);
        assert_eq!(o, [100.0, -5.0]);
        // NaN in the mirrored view keeps the session's own.
        let view = [800.0, 500.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN];
        assert_eq!(cz_mirror_view(h, view.as_ptr(), view.len()), 1);
        assert_eq!(cz_view(h, 0, f64::NAN, f64::NAN, 0.0, 0.0, o.as_mut_ptr()), 1);
        assert_eq!(o, [100.0, -5.0]);
        cz_view(h, 1, 30.0, 2.0, 1.0, 700.0, o.as_mut_ptr());
        assert_eq!(o, [100.0, scroll_pan(-5.0, 30.0, 700.0, 100.0, 500)]);
        let off = o[1];
        // A pinch measures from the count it began with, until it ends; a drag from its own start meanwhile.
        cz_view(h, 2, 2.0, f64::NAN, 0.0, 700.0, o.as_mut_ptr());
        cz_view(h, 3, 40.0, 7.0, 0.0, 0.0, o.as_mut_ptr());
        cz_view(h, 4, 1.0, f64::NAN, 0.0, 0.0, o.as_mut_ptr());
        cz_view(h, 2, 4.0, f64::NAN, 0.0, 700.0, o.as_mut_ptr());
        assert_eq!(o[0], pinch_zoom(100.0, 4.0, 700.0, 500));
        assert_eq!(o[1], drag_pan(off, 40.0, 7.0, pinch_zoom(100.0, 2.0, 700.0, 500), 500));
        cz_view(h, 4, 0.0, f64::NAN, 0.0, 0.0, o.as_mut_ptr());
        cz_view(h, 2, 0.5, f64::NAN, 0.0, 700.0, o.as_mut_ptr());
        assert_eq!(o[0], pinch_zoom(pinch_zoom(100.0, 4.0, 700.0, 500), 0.5, 700.0, 500));
        // A zoom from outside that hardly changes the count moves nothing.
        assert_eq!(cz_view(h, 5, o[0], f64::NAN, 0.0, 700.0, o.as_mut_ptr()), 0);
        assert_eq!(cz_view(h, 9, 0.0, 0.0, 0.0, 0.0, o.as_mut_ptr()), -1);
        cz_chart_free_for_test(h);
    }

    #[test]
    fn moves_the_price_range() {
        use chartizer_core::viewport::{axis_stretch, drag_price, pinch_price};
        let h = crate::cz_chart_new(0);
        let mut o = [0.0; 2];
        assert_eq!(cz_price(h, 0, 10.0, 20.0, f64::NAN, 0.0, 0.0, o.as_mut_ptr()), 1);
        assert_eq!(o, [10.0, 20.0]);
        // NaN in the mirrored view keeps the session's range.
        let view = [800.0, 500.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN];
        assert_eq!(cz_mirror_view(h, view.as_ptr(), view.len()), 1);
        assert_eq!(unsafe { &*h }.chart.manual_range, Some((10.0, 20.0)));
        // A pinch and a drag each measure from the range they began with, until each ends.
        cz_price(h, 1, 2.0, 10.0, 20.0, 0.0, 0.0, o.as_mut_ptr());
        cz_price(h, 1, 4.0, 0.0, 0.0, 0.0, 0.0, o.as_mut_ptr());
        assert_eq!(o, <[f64; 2]>::from(pinch_price((10.0, 20.0), 4.0)));
        cz_price(h, 3, 0.0, 0.0, 0.0, 0.0, 0.0, o.as_mut_ptr());
        cz_price(h, 2, 30.0, 12.0, 18.0, 400.0, 2.0, o.as_mut_ptr());
        assert_eq!(o, <[f64; 2]>::from(axis_stretch((12.0, 18.0), 30.0)));
        cz_price(h, 2, 60.0, 0.0, 0.0, 400.0, 1.0, o.as_mut_ptr());
        assert_eq!(o, <[f64; 2]>::from(drag_price((12.0, 18.0), 60.0, 400.0, true)));
        cz_price(h, 3, 1.0, 0.0, 0.0, 0.0, 0.0, o.as_mut_ptr());
        cz_price(h, 0, f64::NAN, f64::NAN, 0.0, 0.0, 0.0, o.as_mut_ptr());
        assert!(o[0].is_nan() && o[1].is_nan());
        assert_eq!(cz_price(h, 7, 0.0, 0.0, 0.0, 0.0, 0.0, o.as_mut_ptr()), -1);
        cz_chart_free_for_test(h);
    }

    #[test]
    fn moves_panes() {
        let h = crate::cz_chart_new(0);
        // A stretch measures from the stretch it began with until it ends, within 0.05 and 20.
        assert_eq!(cz_pane(h, 0, 1, 2.0, 1.5), 0.75);
        assert_eq!(cz_pane(h, 0, 1, 4.0, 9.0), 0.375);
        assert_eq!(cz_pane(h, 0, 1, 1000.0, 9.0), 0.05);
        assert_eq!(unsafe { &*h }.chart.pane_stretch, Some((1, 0.05)));
        // NaN in the mirrored view keeps the session's own.
        let view = [800.0, 500.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN];
        assert_eq!(cz_mirror_view(h, view.as_ptr(), view.len()), 1);
        assert_eq!(unsafe { &*h }.chart.pane_stretch, Some((1, 0.05)));
        assert!(cz_pane(h, 2, 0, 0.0, 0.0).is_nan());
        assert_eq!(unsafe { &*h }.chart.pane_stretch, None);
        assert_eq!(cz_pane(h, 1, 0, 150.0, 2.0), 2.0 * 1f64.exp());
        cz_pane(h, 2, 0, 0.0, 0.0);
        // A resize from the height it began with, within 40 and 600.
        assert_eq!(cz_pane(h, 3, 2, 30.0, 100.0), 130.0);
        assert_eq!(cz_pane(h, 3, 2, -90.0, 500.0), 40.0);
        assert_eq!(unsafe { &*h }.chart.pane_drag, Some((2, 40.0)));
        cz_pane(h, 4, 0, 0.0, 0.0);
        assert_eq!(unsafe { &*h }.chart.pane_drag, None);
        assert_eq!(cz_pane(h, 9, 0, 0.0, 0.0), -1.0);
        cz_chart_free_for_test(h);
    }

    fn cz_chart_free_for_test(h: *mut Session) {
        crate::cz_chart_free(h);
    }

    /// A shell's background load may still hold a handle its window freed (Windows closing a window, or quitting,
    /// while a load runs): calls on it do nothing, and a second free is harmless.
    #[test]
    fn a_freed_chart_is_left_alone() {
        let h = crate::cz_chart_new(0);
        let _alone = crate::NEW_CHARTS.write();
        assert!(crate::live(h));
        let state = std::ffi::CString::new(r#"{"symbol":"AAPL","interval":"D"}"#).unwrap();
        crate::cz_chart_free(h);
        assert!(!crate::live(h));
        assert_eq!(cz_mirror_state(h, state.as_ptr()), -1);
        let sym = crate::cz_chart_symbol(h);
        assert!(unsafe { std::ffi::CStr::from_ptr(sym) }.to_bytes().is_empty());
        crate::cz_free(sym);
        crate::cz_chart_free(h);
        assert!(!crate::live(std::ptr::null_mut()));
    }
}
