//! A chart's drawing for the apps outside Rust (chartizer-core's draw_list.rs has the layout), no JSON per frame. And how the
//! platform measures text, for every app.

use chartizer_core::chart::{Face, Weight};
use chartizer_core::draw_list::DrawList;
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

/// A chart's draw list at a size, its newest price from the stream; free it with `cz_drawlist_free`. Null: it is gone.
#[no_mangle]
pub extern "C" fn cz_chart_draw(h: usize, width: f64, height: f64) -> *mut DrawList {
    crate::caught(|| {
        crate::charts::with(h, |c| {
            crate::live_quote(c);
            DrawList::new(&c.render(width, height))
        })
    })
    .flatten()
    .map_or(std::ptr::null_mut(), |d| Box::into_raw(Box::new(d)))
}

/// A page's chart, from the text "ops" of its answer; free it with `cz_drawlist_free`.
#[no_mangle]
pub extern "C" fn cz_drawlist_from_ops(ops: *const c_char) -> *mut DrawList {
    if ops.is_null() {
        return std::ptr::null_mut();
    }
    crate::caught(|| {
        let s = unsafe { CStr::from_ptr(ops) }.to_string_lossy();
        Box::into_raw(Box::new(DrawList::read(&s)))
    })
    .unwrap_or(std::ptr::null_mut())
}

fn part<T>(d: *const DrawList, n: *mut usize, of: impl Fn(&DrawList) -> &[T]) -> *const T {
    let all = unsafe { d.as_ref() }.map(of);
    if let Some(n) = unsafe { n.as_mut() } {
        *n = all.map_or(0, <[T]>::len);
    }
    all.map_or(std::ptr::null(), <[T]>::as_ptr)
}

/// A draw list's numbers (`n` of them; null: no list).
#[no_mangle]
pub extern "C" fn cz_drawlist_nums(d: *const DrawList, n: *mut usize) -> *const f64 {
    part(d, n, |d| &d.nums)
}

/// A draw list's text (`n` bytes of UTF-8).
#[no_mangle]
pub extern "C" fn cz_drawlist_text(d: *const DrawList, n: *mut usize) -> *const u8 {
    part(d, n, |d| d.text.as_bytes())
}

#[no_mangle]
pub unsafe extern "C" fn cz_drawlist_free(d: *mut DrawList) {
    if !d.is_null() {
        drop(unsafe { Box::from_raw(d) });
    }
}
