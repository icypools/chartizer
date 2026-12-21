//! Direct C functions for the Swift apps' hot paths (`apps/apple/Sources/ChartizerCore/RustCore.swift`): bars and series cross as
//! pointers and lengths, with no JSON or base64 on the way. The cold, rarely called functions stay on `cz_swift_call`
//! (swift_call.rs).
//!
//! Bars are six doubles each, in the order of Swift's `Bar` (time, open, high, low, close, volume), so the Swift side
//! hands its `[Bar]` storage over as it is. `off` is added to each time on the way in and taken off on the way out:
//! Swift's `Date` keeps seconds since 2001 (`off` = 978307200, which makes them seconds since 1970 exactly as
//! `timeIntervalSince1970` computes them), or 0 when the caller already passes 1970 times.
//!
//! Every function catches panics. Return codes: 1 an answer, 0 none (where "none" is an answer), -1 failed: the Swift
//! side then keeps its own result.

use crate::swift_call::{self, data_num, interval, study_from, zone};
use chartizer_core::futures::{self, Now};
use chartizer_core::indicators::{MaKind, PriceSource, StudyKind, StudyOutput};
use chartizer_core::symbols::UsSession;
use chartizer_core::{bars, calendar, drawings, expr, symbols as sm, theme, vwap, Bar};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A Rust-owned buffer of doubles handed to the caller, released with `cz_f64s_free`.
#[repr(C)]
pub struct CzF64s {
    pub ptr: *mut f64,
    pub len: usize,
    pub cap: usize,
}

impl CzF64s {
    fn from(v: Vec<f64>) -> CzF64s {
        let mut v = std::mem::ManuallyDrop::new(v);
        CzF64s { ptr: v.as_mut_ptr(), len: v.len(), cap: v.capacity() }
    }
}

#[no_mangle]
pub extern "C" fn cz_f64s_free(v: CzF64s) {
    if !v.ptr.is_null() {
        drop(unsafe { Vec::from_raw_parts(v.ptr, v.len, v.cap) });
    }
}

fn guarded(f: impl FnOnce() -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(-1)
}

fn slice<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(p, n) } }
}

fn text<'a>(p: *const c_char) -> &'a str {
    if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("") }
}

fn bars_in(p: *const f64, n: usize, off: f64) -> Vec<Bar> {
    slice(p, n * 6)
        .chunks_exact(6)
        .map(|c| Bar { time: c[0] + off, open: c[1], high: c[2], low: c[3], close: c[4], volume: c[5] })
        .collect()
}

fn write_bars(b: &[Bar], off: f64, dst: &mut [f64]) {
    for (d, x) in dst.chunks_exact_mut(6).zip(b) {
        d.copy_from_slice(&[x.time - off, x.open, x.high, x.low, x.close, x.volume]);
    }
}

fn bars_out(b: &[Bar], off: f64, out: *mut CzF64s) -> i32 {
    if out.is_null() {
        return -1;
    }
    let mut v = vec![0.0; b.len() * 6];
    write_bars(b, off, &mut v);
    unsafe { *out = CzF64s::from(v) };
    1
}

fn string_out(s: &str) -> *mut c_char {
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

// MARK: - Bars

/// Heikin-Ashi bars of `n` bars into `out` (room for `n` bars).
#[no_mangle]
pub extern "C" fn cz_heikin_ashi(bars: *const f64, n: usize, off: f64, out: *mut f64) -> i32 {
    guarded(|| {
        if out.is_null() && n > 0 {
            return -1;
        }
        let ha = theme::heikin_ashi(&bars_in(bars, n, off));
        if n > 0 {
            write_bars(&ha, off, unsafe { std::slice::from_raw_parts_mut(out, n * 6) });
        }
        1
    })
}

/// BarCleaner.clean.
#[no_mangle]
pub extern "C" fn cz_clean(bars: *const f64, n: usize, off: f64, despike: i32, snapshots: i32, out: *mut CzF64s) -> i32 {
    guarded(|| bars_out(&bars::clean(&bars_in(bars, n, off), despike != 0, snapshots != 0), off, out))
}

/// resample(bars, to: interval, timeZone: tz): -1 for an unknown interval or zone.
#[no_mangle]
pub extern "C" fn cz_resample(bars: *const f64, n: usize, off: f64, iv: *const c_char, tz: *const c_char, out: *mut CzF64s) -> i32 {
    guarded(|| {
        let (Ok(iv), Ok(tz)) = (interval(&json!(text(iv))), zone(&json!(text(tz)))) else { return -1 };
        bars_out(&bars::resample(&bars_in(bars, n, off), iv, tz), off, out)
    })
}

#[no_mangle]
pub extern "C" fn cz_aggregate(bars: *const f64, n: usize, off: f64, size: usize, out: *mut CzF64s) -> i32 {
    guarded(|| bars_out(&bars::aggregate(&bars_in(bars, n, off), size), off, out))
}

/// candlesFromSamples: `t` (seconds since 1970) and `v`, `n` each.
#[no_mangle]
pub extern "C" fn cz_from_samples(t: *const f64, v: *const f64, n: usize, off: f64, out: *mut CzF64s) -> i32 {
    guarded(|| {
        let pts: Vec<(f64, f64)> = slice(t, n).iter().copied().zip(slice(v, n).iter().copied()).collect();
        bars_out(&bars::candles_from_samples(&pts), off, out)
    })
}

/// A moving average (MovingAverage.Kind's name) of `x` (`n` values) into `out` (`n` values).
#[no_mangle]
pub extern "C" fn cz_ma(kind: *const c_char, x: *const f64, n: usize, len: usize, volume: *const f64, nvol: usize, out: *mut f64) -> i32 {
    guarded(|| {
        let Some(k) = MaKind::from_name(text(kind)) else { return -1 };
        let r = k.compute(slice(x, n), len, slice(volume, nvol));
        if r.len() != n || (out.is_null() && n > 0) {
            return -1;
        }
        if n > 0 {
            unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&r);
        }
        1
    })
}

// MARK: - Studies

/// A chart's studies computed on one bar set (`cz_studies`).
pub struct CzStudies {
    meta: CString,
    /// None: a study the handle has no answer for (meta `null`).
    outs: Vec<Option<StudyOutput>>,
    /// Per study, per line: the index of each bar's color in the line's palette (lines with per-bar colors only).
    colors: Vec<Vec<Vec<u8>>>,
}

/// Every study in `specs` (a JSON array of `{"kind","params","color","source"?,"maType"?,"vw"?}`, swift_call.rs
/// `study_from`) on the same `n` bars. NULL when a spec can't be read. The values stay in the handle:
/// `cz_studies_meta` describes the lines, `cz_studies_values` / `cz_studies_colors` give their data.
#[no_mangle]
pub extern "C" fn cz_studies(specs: *const c_char, bars: *const f64, n: usize, off: f64, intraday: i32, utc: i32) -> *mut CzStudies {
    catch_unwind(AssertUnwindSafe(|| {
        let v: Value = serde_json::from_str(text(specs)).ok()?;
        let specs = v.as_array()?;
        let studies = specs.iter().map(study_from).collect::<Result<Vec<_>, _>>().ok()?;
        let b = bars_in(bars, n, off);
        let outs: Vec<StudyOutput> = studies
            .iter()
            .zip(specs)
            .map(|(s, spec)| match spec["visibleStart"].as_u64() {
                // A visible-range VWAP, from the first bar in view (ChartView recomputes it as the chart scrolls).
                Some(from) if s.kind == StudyKind::Vwap => vwap::output(vwap::compute(&b, vwap::Anchor::Visible, utc != 0, from as usize), s),
                _ => s.compute_sessions(&b, intraday != 0, utc != 0),
            })
            .collect();
        pack(outs.into_iter().map(Some).collect())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

/// The handle for these outputs: the meta text and each line's per-bar colors as palette indices. None when a line has
/// more than 256 colors (a byte can't index them).
fn pack_outputs(outs: Vec<Option<StudyOutput>>) -> Option<CzStudies> {
    let mut colors = Vec::with_capacity(outs.len());
    let mut too_many = false;
    let meta: Vec<Value> = outs
        .iter()
        .map(|o| {
            let Some(o) = o else {
                colors.push(vec![]);
                return Value::Null;
            };
            let mut cs = Vec::with_capacity(o.lines.len());
            let lines: Vec<Value> = o
                .lines
                .iter()
                .map(|l| {
                    let mut m = json!({"name": l.name, "color": l.color, "style": l.style.name(), "width": swift_call::hex(l.width),
                                       "hidden": l.hidden});
                    let mut idx = Vec::new();
                    if let Some(c) = &l.colors {
                        let mut palette: Vec<&str> = Vec::new();
                        idx.reserve(c.len());
                        for s in c {
                            let i = palette.iter().position(|p| p == s).unwrap_or_else(|| {
                                palette.push(s);
                                palette.len() - 1
                            });
                            idx.push(i as u8);
                        }
                        too_many |= palette.len() > 256;
                        m["palette"] = json!(palette);
                    }
                    cs.push(idx);
                    m
                })
                .collect();
            colors.push(cs);
            json!({
                "lines": lines,
                "levels": o.levels.iter().map(|x| swift_call::hex(*x)).collect::<Vec<_>>(),
                "range": o.range.map(|r| json!([swift_call::hex(r.0), swift_call::hex(r.1)])).unwrap_or(Value::Null),
                "fills": o.fills.iter().map(|f| json!([f.0, f.1, f.2])).collect::<Vec<_>>(),
            })
        })
        .collect();
    // More than 256 colors on one line can't be indexed by a byte: let Swift compute it.
    if too_many {
        return None;
    }
    let meta = CString::new(Value::Array(meta).to_string()).ok()?;
    Some(CzStudies { meta, outs, colors })
}

pub(crate) fn pack(outs: Vec<Option<StudyOutput>>) -> Option<*mut CzStudies> {
    pack_outputs(outs).map(|h| Box::into_raw(Box::new(h)))
}

/// `[{"lines":[{"name","color","style","width"(hex),"hidden","palette"?}],"levels":[hex],"range":[hex,hex]|null,
/// "fills":[[i,j,color]]}, …]`, one per study; owned by the handle.
#[no_mangle]
pub extern "C" fn cz_studies_meta(h: *const CzStudies) -> *const c_char {
    if h.is_null() { std::ptr::null() } else { unsafe { &*h }.meta.as_ptr() }
}

/// A line's values (`*len` of them), owned by the handle.
#[no_mangle]
pub extern "C" fn cz_studies_values(h: *const CzStudies, study: usize, line: usize, len: *mut usize) -> *const f64 {
    let Some(l) = (unsafe { h.as_ref() }).and_then(|h| h.outs.get(study)).and_then(|o| o.as_ref()).and_then(|o| o.lines.get(line)) else {
        return std::ptr::null();
    };
    if !len.is_null() {
        unsafe { *len = l.values.len() };
    }
    l.values.as_ptr()
}

/// A line's per-bar colors as indices into its palette (`*len` of them; NULL when it has none), owned by the handle.
#[no_mangle]
pub extern "C" fn cz_studies_colors(h: *const CzStudies, study: usize, line: usize, len: *mut usize) -> *const u8 {
    let Some(c) = (unsafe { h.as_ref() }).and_then(|h| h.colors.get(study)).and_then(|s| s.get(line)) else { return std::ptr::null() };
    if !len.is_null() {
        unsafe { *len = c.len() };
    }
    if c.is_empty() { std::ptr::null() } else { c.as_ptr() }
}

#[no_mangle]
pub extern "C" fn cz_studies_free(h: *mut CzStudies) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

// MARK: - Symbols

/// SymbolMap's translations. `op`: 0 yahoo, 1 display, 2 fred, 3 cnbc, 4 dvol, 5 cryptoProduct, 6 isPerp, 7 unsupported,
/// 8 hasFinancials, 9 hasExtended, 10 multiplier, 11 cap, 12 yahooContract, 13 cryptoParts (exchange, base and quote
/// joined by U+001F), 14 marketLabel (names::market_label: name and market joined by U+001F). `now` (seconds since 1970) and `tz` (an IANA
/// zone) are read by 0, 8, 9, 10 and 12. Returns 0 none, 1 a string in `*str` (free with cz_free), 2 a flag in `*num`
/// (0 / 1), 3 a number in `*num`, -1 failed.
#[no_mangle]
pub extern "C" fn cz_symbol(op: i32, raw: *const c_char, now: f64, tz: *const c_char, str: *mut *mut c_char, num: *mut f64) -> i32 {
    guarded(|| {
        if str.is_null() || num.is_null() {
            return -1;
        }
        let raw = text(raw);
        let t = || zone(&json!(text(tz))).ok().map(|z| Now::new(now, z));
        let s = |x: String| {
            unsafe { *str = string_out(&x) };
            1
        };
        let o = |x: Option<String>| x.map(s).unwrap_or(0);
        let f = |x: bool| {
            unsafe { *num = if x { 1.0 } else { 0.0 } };
            2
        };
        match op {
            0 => t().map(|n| s(sm::yahoo(raw, n))).unwrap_or(-1),
            1 => s(sm::display(raw)),
            2 => o(sm::fred_series(raw)),
            3 => o(sm::cnbc_symbol(raw)),
            4 => o(sm::dvol_currency(raw).map(String::from)),
            5 => o(sm::crypto_product(raw)),
            6 => f(sm::is_perp(raw)),
            7 => f(sm::unsupported(raw)),
            8 => t().map(|n| f(sm::has_financials(raw, n))).unwrap_or(-1),
            9 => t().map(|n| f(sm::has_extended_session(raw, n))).unwrap_or(-1),
            10 => t()
                .map(|n| {
                    unsafe { *num = futures::multiplier(raw, n) };
                    3
                })
                .unwrap_or(-1),
            11 => o(sm::cap_series(raw).map(String::from)),
            12 => t().map(|n| o(futures::yahoo_contract(raw, n))).unwrap_or(-1),
            // Exchange, base and quote joined by U+001F.
            13 => o(sm::crypto_parts(raw).map(|(e, b, q)| format!("{e}\u{1f}{b}\u{1f}{q}"))),
            14 => o(chartizer_core::names::market_label(raw).map(|(n, m)| format!("{n}\u{1f}{m}"))),
            _ => -1,
        }
    })
}

// MARK: - Per bar and per frame

/// The US stock session of a time (seconds since 1970): 0 regular, 1 pre, 2 post, 3 overnight (USSession.of).
#[no_mangle]
pub extern "C" fn cz_us_session(t: f64) -> i32 {
    guarded(|| match UsSession::of(t) {
        UsSession::Regular => 0,
        UsSession::Pre => 1,
        UsSession::Post => 2,
        UsSession::Overnight => 3,
    })
}

/// Start of the calendar period of `iv` holding `t` (VolumeProfile.periodStart), in `*out`. -1 for an unknown interval.
#[no_mangle]
pub extern "C" fn cz_period_start(t: f64, iv: *const c_char, utc: i32, out: *mut f64) -> i32 {
    guarded(|| {
        let Ok(iv) = interval(&json!(text(iv))) else { return -1 };
        if out.is_null() || !t.is_finite() {
            return -1;
        }
        unsafe { *out = calendar::period_start(t, iv, utc != 0) };
        1
    })
}

/// A bar time matched across markets (ExpressionProvider.bucket): itself on intraday timeframes, else the start of its
/// day (6 hours later) in `tz`. -1 for an unknown interval or zone.
#[no_mangle]
pub extern "C" fn cz_bucket(t: f64, iv: *const c_char, tz: *const c_char, out: *mut f64) -> i32 {
    guarded(|| {
        let (Ok(iv), Ok(tz)) = (interval(&json!(text(iv))), zone(&json!(text(tz)))) else { return -1 };
        if out.is_null() || !t.is_finite() {
            return -1;
        }
        unsafe { *out = expr::bucket(t, iv, tz) };
        1
    })
}

/// "92d", "3d 4h", "4h 15m" (Elapsed.format); free with cz_free.
#[no_mangle]
pub extern "C" fn cz_elapsed(seconds: f64, intraday: i32) -> *mut c_char {
    catch_unwind(|| string_out(&drawings::elapsed(seconds, intraday != 0))).unwrap_or(std::ptr::null_mut())
}

/// Magnet.barIndex.
#[no_mangle]
pub extern "C" fn cz_magnet_index(f_index: f64, count: i64) -> i64 {
    catch_unwind(|| drawings::magnet_bar_index(f_index, count)).unwrap_or(0)
}

/// Magnet.snapPrice: of a bar's high, low, open and close (`prices`), the one drawn closest to `pointer_y`, given where
/// each is drawn (`ys`, in the same order).
#[no_mangle]
pub extern "C" fn cz_magnet_snap(prices: *const f64, ys: *const f64, pointer_y: f64, out: *mut f64) -> i32 {
    guarded(|| {
        let (p, y) = (slice(prices, 4), slice(ys, 4));
        if p.len() != 4 || y.len() != 4 || out.is_null() {
            return -1;
        }
        let b = Bar { time: 0.0, open: p[2], high: p[0], low: p[1], close: p[3], volume: 0.0 };
        // Each price's drawn height, by which of the four it is (equal prices are drawn at the same height).
        let at = |x: f64| (0..4).find(|i| p[*i].to_bits() == x.to_bits()).map(|i| y[i]).unwrap_or(f64::NAN);
        unsafe { *out = drawings::snap_price(&b, pointer_y, at) };
        1
    })
}

/// Magnet.clickLocation: `xy` holds the click and, when `has_hover`, the hover point; the answer goes in `out` (2).
#[no_mangle]
pub extern "C" fn cz_click_location(xy: *const f64, has_hover: i32, out: *mut f64) -> i32 {
    guarded(|| {
        let v = slice(xy, if has_hover != 0 { 4 } else { 2 });
        if out.is_null() || v.len() < 2 {
            return -1;
        }
        let hover = if has_hover != 0 && v.len() == 4 { Some((v[2], v[3])) } else { None };
        let (x, y) = drawings::click_location((v[0], v[1]), hover);
        unsafe { std::slice::from_raw_parts_mut(out, 2).copy_from_slice(&[x, y]) };
        1
    })
}

/// PriceSource.values of `n` bars into `out` (`n` values).
#[no_mangle]
pub extern "C" fn cz_source_values(source: *const c_char, bars: *const f64, n: usize, off: f64, out: *mut f64) -> i32 {
    guarded(|| {
        let Some(src) = PriceSource::from_name(text(source)) else { return -1 };
        if out.is_null() && n > 0 {
            return -1;
        }
        let r = src.values(&bars_in(bars, n, off));
        if n > 0 {
            unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&r);
        }
        1
    })
}

/// MovingAverage.values: the average (`kind`, `len`) of `source` over `n` bars, moved `offset` bars, into `out`.
#[no_mangle]
pub extern "C" fn cz_ma_values(kind: *const c_char, source: *const c_char, len: i64, offset: i64, bars: *const f64, n: usize, off: f64, out: *mut f64) -> i32 {
    guarded(|| {
        let (Some(k), Some(src)) = (MaKind::from_name(text(kind)), PriceSource::from_name(text(source))) else { return -1 };
        if out.is_null() && n > 0 {
            return -1;
        }
        let b = bars_in(bars, n, off);
        let vol: Vec<f64> = b.iter().map(|x| x.volume).collect();
        let r = chartizer_core::chart::shifted(&k.compute(&src.values(&b), len.max(1) as usize, &vol), offset);
        if r.len() != n {
            return -1;
        }
        if n > 0 {
            unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&r);
        }
        1
    })
}

// MARK: - Data

/// A Yahoo v8 chart response as it came (`body`, `len` bytes). 1: its bars in `*out` and the currency (or NULL) in
/// `*msg`; 0: Yahoo's error (or "Unexpected response", "No data for SYMBOL") in `*msg`; -1 failed. Free `*msg` with cz_free.
/// `fx_fix`: daily FX bars, which carry the open as their close.
#[no_mangle]
pub extern "C" fn cz_yahoo_bars(body: *const u8, len: usize, symbol: *const c_char, fx_fix: i32, off: f64, out: *mut CzF64s, msg: *mut *mut c_char) -> i32 {
    guarded(|| {
        if out.is_null() || msg.is_null() {
            return -1;
        }
        unsafe { *msg = std::ptr::null_mut() };
        let fail = |m: String| {
            unsafe { *msg = string_out(&m) };
            0
        };
        let Ok(body) = serde_json::from_slice::<Value>(slice(body, len)) else { return fail("Unexpected response".into()) };
        if !body.is_object() {
            return fail("Unexpected response".into());
        }
        let result = &body["chart"]["result"][0];
        if !result.is_object() {
            let m = body["chart"]["error"]["description"].as_str().map(String::from);
            return fail(m.unwrap_or_else(|| format!("No data for {}", text(symbol))));
        }
        let mut b = chartizer_data::parse_yahoo_bars(result);
        if fx_fix != 0 {
            b = chartizer_data::fix_fx_daily_closes(&b, data_num(&result["meta"]["regularMarketPrice"]));
        }
        if let Some(c) = result["meta"]["currency"].as_str() {
            unsafe { *msg = string_out(c) };
        }
        bars_out(&b, off, out)
    })
}

/// The Swift bridge's JSON functions (`{"fn":"swift.<name>", …}`, swift_call.rs) on their own, so the apps don't link
/// the rest of `cz_call` (charts, data feeds, AI control) and the linker can leave it out.
#[no_mangle]
pub extern "C" fn cz_swift_call(json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<Value>(text(json)).unwrap_or_default();
    string_out(&swift_call::call(&v).to_string())
}

// MARK: - Event markers (per frame)

/// The chart's E / D bubbles (events::layout_markers). `items`: n × 7 (x, kind 0 earnings / 1 dividend / 2 next
/// earnings, has value, value, has estimate, estimate, time in 1970 seconds); `quarters`: m × 6 (end, is estimate, has
/// EPS, EPS, has consensus, consensus); `out`: n × 3 (index, y, tone 0 blue / 1 up / 2 down / 3 gray / 4 guide), in
/// drawing order.
#[no_mangle]
pub extern "C" fn cz_marker_layout(items: *const f64, n: usize, quarters: *const f64, m: usize, plot_max_y: f64, r: f64, out: *mut f64) -> i32 {
    use chartizer_core::events::{layout_markers, EventKind, MarkerItem};
    use chartizer_core::financials::{Estimate, FinPeriod};
    guarded(|| {
        if out.is_null() && n > 0 {
            return -1;
        }
        let opt = |has: f64, v: f64| (has != 0.0).then_some(v);
        let its: Vec<MarkerItem> = slice(items, n * 7)
            .chunks_exact(7)
            .map(|c| MarkerItem {
                x: c[0],
                kind: match c[1] as i32 { 1 => EventKind::Dividend, 2 => EventKind::Upcoming, _ => EventKind::Earnings },
                value: opt(c[2], c[3]),
                estimate: opt(c[4], c[5]),
                time: c[6],
            })
            .collect();
        let qs: Vec<FinPeriod> = slice(quarters, m * 6)
            .chunks_exact(6)
            .map(|c| FinPeriod {
                end: c[0],
                is_estimate: c[1] != 0.0,
                eps_actual: opt(c[2], c[3]),
                eps_est: Some(Estimate { avg: opt(c[4], c[5]), ..Default::default() }),
                ..Default::default()
            })
            .collect();
        let spots = layout_markers(&its, &qs, plot_max_y, r);
        if n > 0 {
            let dst = unsafe { std::slice::from_raw_parts_mut(out, n * 3) };
            for (d, (i, y, t)) in dst.chunks_exact_mut(3).zip(spots) {
                d.copy_from_slice(&[i as f64, y, t as i32 as f64]);
            }
        }
        1
    })
}

/// The bubble nearest (x, y) within `reach` (events::marker_hit): its index into `xy` (n × 2), or -1.
#[no_mangle]
pub extern "C" fn cz_marker_hit(xy: *const f64, n: usize, x: f64, y: f64, reach: f64) -> i64 {
    let pts: Vec<(f64, f64)> = slice(xy, n * 2).chunks_exact(2).map(|c| (c[0], c[1])).collect();
    catch_unwind(AssertUnwindSafe(|| chartizer_core::events::marker_hit(&pts, x, y, reach).map_or(-1, |i| i as i64))).unwrap_or(-1)
}

// MARK: - Payoff chart (per frame)

fn c_text(v: String) -> *mut c_char {
    CString::new(v.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

/// The payoff chart's P&L range (options_view::pnl_range) into `out` (2): the view's when `has_view`, else fitted
/// to the curves.
#[no_mangle]
pub extern "C" fn cz_payoff_range(at_expiry: *const f64, n_exp: usize, at_date: *const f64, n_date: usize, has_view: i32, pnl_lo: f64, pnl_hi: f64, out: *mut f64) {
    if out.is_null() {
        return;
    }
    let r = catch_unwind(AssertUnwindSafe(|| {
        let v = chartizer_core::options::PayoffView { lo: 0.0, hi: 1.0, pnl_lo: Some(pnl_lo), pnl_hi: Some(pnl_hi) };
        chartizer_core::options_view::pnl_range_of(slice(at_expiry, n_exp), slice(at_date, n_date), (has_view != 0).then_some(&v))
    }))
    .unwrap_or((-1.0, 1.0));
    unsafe { std::slice::from_raw_parts_mut(out, 2).copy_from_slice(&[r.0, r.1]) };
}

/// The payoff chart's round ticks (options_view::payoff_ticks): one per line, the value's bits in hex, a tab and the
/// label; the P&L ticks, a line "|", then the price ticks. Freed with cz_free.
#[no_mangle]
pub extern "C" fn cz_payoff_ticks(lo: f64, hi: f64, x0: f64, x1: f64) -> *mut c_char {
    let text = catch_unwind(|| {
        let (ys, xs) = chartizer_core::options_view::payoff_ticks(lo, hi, x0, x1);
        let line = |(v, l): &(f64, String)| format!("{:016x}\t{l}\n", v.to_bits());
        let mut s: String = ys.iter().map(line).collect();
        s.push_str("|\n");
        s.extend(xs.iter().map(line));
        s
    });
    c_text(text.unwrap_or_default())
}

/// The payoff chart's hover readout at `fraction` of the width (options_view::payoff_readout); the three curves hold
/// n points each. Freed with cz_free.
#[no_mangle]
pub extern "C" fn cz_payoff_readout(prices: *const f64, at_expiry: *const f64, at_date: *const f64, n: usize, fraction: f64) -> *mut c_char {
    let text = catch_unwind(AssertUnwindSafe(|| chartizer_core::options_view::payoff_readout(slice(prices, n), slice(at_expiry, n), slice(at_date, n), fraction)));
    c_text(text.unwrap_or_default())
}

// MARK: - Net dollar volume

/// One net volume line's values on `n` bars (net_volume::line_values) into `out`, and 1 in `neg` where a value is
/// below zero. `source`: 0 the series (`keys` as times, `vals`, `m` of them, in any order), 1 the chart's own dollar
/// volume, 2 that per bucketed time (the first bar's).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cz_nv_line(bars: *const f64, n: usize, off: f64, iv: *const c_char, tz: *const c_char, source: i32, keys: *const f64, vals: *const f64, m: usize, out: *mut f64, neg: *mut u8) -> i32 {
    use chartizer_core::net_volume::{self as nv, Series, Source};
    guarded(|| {
        let (Ok(iv), Ok(tz)) = (interval(&json!(text(iv))), zone(&json!(text(tz)))) else { return -1 };
        if n > 0 && (out.is_null() || neg.is_null()) {
            return -1;
        }
        let b = bars_in(bars, n, off);
        let series: Series = slice(keys, m).iter().zip(slice(vals, m)).map(|(t, v)| (t.to_bits(), *v)).collect();
        let src = match source {
            1 => Source::Own,
            2 => Source::OwnFirst,
            _ => Source::Net,
        };
        let v = nv::line_values(&b, iv, tz, src, Some(&series));
        if n > 0 {
            unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&v);
            for (d, x) in unsafe { std::slice::from_raw_parts_mut(neg, n) }.iter_mut().zip(&v) {
                *d = u8::from(*x < 0.0);
            }
        }
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_round_trip_with_the_offset() {
        let raw = [100.0, 1.0, 2.0, 0.5, 1.5, 10.0, 200.0, 1.5, 3.0, 1.0, 2.5, 20.0];
        let b = bars_in(raw.as_ptr(), 2, 978307200.0);
        assert_eq!(b[1].time, 200.0 + 978307200.0);
        let mut out = CzF64s { ptr: std::ptr::null_mut(), len: 0, cap: 0 };
        assert_eq!(bars_out(&b, 978307200.0, &mut out), 1);
        assert_eq!(unsafe { std::slice::from_raw_parts(out.ptr, out.len) }, &raw);
        cz_f64s_free(out);
        let mut ha = [0.0; 12];
        assert_eq!(cz_heikin_ashi(raw.as_ptr(), 2, 0.0, ha.as_mut_ptr()), 1);
        assert_eq!(ha[4], (1.0 + 2.0 + 0.5 + 1.5) / 4.0);
        assert_eq!(cz_heikin_ashi(std::ptr::null(), 0, 0.0, std::ptr::null_mut()), 1);
    }

    #[test]
    fn studies_and_symbols() {
        let raw: Vec<f64> = (0..300).flat_map(|i| {
            let c = 100.0 + (i as f64 * 0.3).sin() * 5.0;
            [i as f64 * 86400.0, c - 0.5, c + 1.0, c - 1.0, c, 1000.0]
        }).collect();
        let specs = CString::new(r##"[{"kind":"RSI","params":"","color":"#7E57C2"},{"kind":"MACD","params":"","color":"#2962FF"}]"##).unwrap();
        let h = cz_studies(specs.as_ptr(), raw.as_ptr(), 300, 0.0, 0, 0);
        assert!(!h.is_null());
        let meta: Value = serde_json::from_str(unsafe { CStr::from_ptr(cz_studies_meta(h)) }.to_str().unwrap()).unwrap();
        assert_eq!(meta.as_array().unwrap().len(), 2);
        let mut len = 0;
        assert!(!cz_studies_values(h, 0, 0, &mut len).is_null());
        assert_eq!(len, 300);
        assert!(cz_studies_values(h, 5, 0, &mut len).is_null());
        cz_studies_free(h);
        let bad = CString::new(r#"[{"kind":"nope"}]"#).unwrap();
        assert!(cz_studies(bad.as_ptr(), raw.as_ptr(), 300, 0.0, 0, 0).is_null());

        let (mut s, mut n) = (std::ptr::null_mut(), 0.0);
        let sym = CString::new("NASDAQ:AAPL").unwrap();
        assert_eq!(cz_symbol(1, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), 1);
        assert_eq!(unsafe { CStr::from_ptr(s) }.to_str().unwrap(), "AAPL");
        crate::cz_free(s);
        assert_eq!(cz_symbol(0, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), -1); // no zone
        assert_eq!(cz_symbol(99, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), -1);
    }
}


// MARK: Chart viewport (chartizer_core::viewport; ChartView.swift's ChartViewport)

/// The chart's frame: `bars` (n, Swift's storage; times unused), `cmp` the visible compare lines one after another
/// (`ncmp` lines of n values), `view` = [offset, count, plot x, y, w, h], `flags` bits: 1 log, 2 percent, 4 inverted,
/// 8 auto scale, 16 volume shown, 32 a hand-set range in `range[0..2]`, 64 a saved scale (stretch, shift) in
/// `range[2..4]`. `out` (9): start, end, fractional last index, points a bar, lo, hi, percent base, auto lo, auto hi.
/// 1 an answer, 0 none (no bars, nothing in view).
#[no_mangle]
pub extern "C" fn cz_chart_frame(bars: *const f64, n: usize, cmp: *const f64, ncmp: usize, view: *const f64, flags: i32, range: *const f64, out: *mut f64) -> i32 {
    use chartizer_core::chart::{ChartOptions, Rect};
    use chartizer_core::theme::PriceScale;
    guarded(|| {
        let v = slice(view, 6);
        let r = slice(range, 4);
        if v.len() != 6 || r.len() != 4 || out.is_null() {
            return -1;
        }
        let b: &[Bar] = slice(bars as *const Bar, n);
        let all = slice(cmp, n * ncmp);
        let lines: Vec<&[f64]> = if n == 0 { vec![] } else { all.chunks_exact(n).collect() };
        let opts = ChartOptions { log: flags & 1 != 0, percent: flags & 2 != 0, inverted: flags & 4 != 0, auto_scale: flags & 8 != 0 };
        let plot = Rect { x: v[2], y: v[3], w: v[4], h: v[5] };
        let manual = (flags & 32 != 0).then(|| (r[0], r[1]));
        let scale = (flags & 64 != 0).then(|| PriceScale { stretch: r[2], shift: r[3] });
        let Some(f) = chartizer_core::viewport::fit(b, &lines, v[0], v[1], plot, opts, flags & 16 != 0, manual, scale) else { return 0 };
        let fr = f.frame;
        let o = unsafe { std::slice::from_raw_parts_mut(out, 9) };
        o.copy_from_slice(&[fr.start as f64, fr.end as f64, fr.last_index, fr.per_bar, fr.lo, fr.hi, fr.base, f.auto.0, f.auto.1]);
        1
    })
}

/// The viewport's gestures and clamps (chartizer_core::viewport), by `op`, numbers in `a`, answers in `out`:
/// 1 clamp_count(c, plot w, n) → c; 2 clamp_offset(o, count, n) → o; 3 scroll_pan(offset, dx, plot w, count, n) → o;
/// 4 drag_pan(start, tx, per bar, count, n) → o; 5 scroll_zoom(count, dy, precise, plot w, n) → c;
/// 6 pinch_zoom(start, magnification, plot w, n) → c; 7 apply_zoom(target, count, offset, plot w, n) → c, o (0: no change);
/// 8 axis_stretch(lo, hi, ty) → lo, hi; 9 pinch_price(lo, hi, magnification) → lo, hi;
/// 10 drag_price(lo, hi, ty, plot h, inverted) → lo, hi; 11 price_scale_of(lo, hi, auto lo, auto hi) → stretch, shift
/// (0: none); 12 scale apply(stretch, shift, lo, hi) → lo, hi.
#[no_mangle]
pub extern "C" fn cz_viewport(op: i32, a: *const f64, na: usize, out: *mut f64) -> i32 {
    use chartizer_core::viewport as vp;
    guarded(|| {
        let a = slice(a, na);
        let need = [0usize, 3, 3, 5, 5, 5, 4, 5, 3, 3, 5, 4, 4, 3];
        if op < 1 || op as usize >= need.len() || a.len() != need[op as usize] || out.is_null() {
            return -1;
        }
        let o = unsafe { std::slice::from_raw_parts_mut(out, 2) };
        let n = |x: f64| x.max(0.0) as usize;
        let two = |o: &mut [f64], p: (f64, f64)| {
            o[0] = p.0;
            o[1] = p.1;
        };
        match op {
            1 => o[0] = vp::clamp_count(a[0], a[1], n(a[2])),
            2 => o[0] = vp::clamp_offset(a[0], a[1], n(a[2])),
            3 => o[0] = vp::scroll_pan(a[0], a[1], a[2], a[3], n(a[4])),
            4 => o[0] = vp::drag_pan(a[0], a[1], a[2], a[3], n(a[4])),
            5 => o[0] = vp::scroll_zoom(a[0], a[1], a[2] != 0.0, a[3], n(a[4])),
            6 => o[0] = vp::pinch_zoom(a[0], a[1], a[2], n(a[3])),
            7 => match vp::apply_zoom(a[0], a[1], a[2], a[3], n(a[4])) {
                Some(p) => two(o, p),
                None => return 0,
            },
            8 => two(o, vp::axis_stretch((a[0], a[1]), a[2])),
            9 => two(o, vp::pinch_price((a[0], a[1]), a[2])),
            10 => two(o, vp::drag_price((a[0], a[1]), a[2], a[3], a[4] != 0.0)),
            11 => match vp::price_scale_of((a[0], a[1]), (a[2], a[3])) {
                Some(p) => two(o, (p.stretch, p.shift)),
                None => return 0,
            },
            _ => two(o, chartizer_core::theme::PriceScale { stretch: a[0], shift: a[1] }.apply(a[2], a[3])),
        }
        1
    })
}

// MARK: Chart axes and crosshair (chartizer_core::axis; ChartView.swift's ChartAxes)

/// The chart's axes and crosshair for one frame. `bars` (n, Swift's storage), `view` (11) = start, end, fractional
/// last index, points a bar, lo, hi, plot x, y, w, h, percent base; `flags` bits 1 log, 2 percent, 4 inverted; `extra` (6) = height
/// of the plot with its panes, hover x, hover y (NaN: none), another chart's crosshair time (NaN: none), the price
/// tag's bottom zone, the time offset (Swift's 978307200); `tz` the chart's zone id. Writes up to `tick_cap` price
/// labels (value, y) to `ticks`, up to `label_cap` time labels (bar, level 0-4, x) to `labels`, their counts, and
/// `cross` (5) = crosshair bar (-1: none), its x, over the price plot (0/1), the price for its tag (NaN: none), the
/// synced bar (-1: none, or not in view). 1 an answer, -1 failed (bad arguments, unknown zone).
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cz_chart_axes(
    bars: *const f64, n: usize, view: *const f64, flags: i32, extra: *const f64, tz: *const c_char,
    ticks: *mut f64, tick_cap: usize, nticks: *mut usize, labels: *mut f64, label_cap: usize, nlabels: *mut usize, cross: *mut f64,
) -> i32 {
    use chartizer_core::axis;
    use chartizer_core::chart::{ChartOptions, Frame, Rect};
    guarded(|| {
        let v = slice(view, 11);
        let e = slice(extra, 6);
        if v.len() != 11 || e.len() != 6 || nticks.is_null() || nlabels.is_null() || cross.is_null()
            || (tick_cap > 0 && ticks.is_null()) || (label_cap > 0 && labels.is_null()) {
            return -1;
        }
        let Ok(zone) = text(tz).parse::<chrono_tz::Tz>() else { return -1 };
        let b: &[Bar] = slice(bars as *const Bar, n);
        let off = e[5];
        let time = |i: usize| b[i].time + off;
        let opts = ChartOptions { log: flags & 1 != 0, percent: flags & 2 != 0, inverted: flags & 4 != 0, auto_scale: false };
        let plot = Rect { x: v[6], y: v[7], w: v[8], h: v[9] };
        let f = Frame { start: v[0] as usize, end: (v[1] as usize).min(n), last_index: v[2], per_bar: v[3], lo: v[4], hi: v[5], plot, opts, base: v[10] };
        let full = Rect { x: plot.x, y: 0.0, w: plot.w, h: e[0] };
        let t_out = unsafe { std::slice::from_raw_parts_mut(ticks, tick_cap * 2) };
        let mut k = 0;
        for (p, y) in axis::price_ticks(&f).into_iter().take(tick_cap) {
            t_out[k * 2] = p;
            t_out[k * 2 + 1] = y;
            k += 1;
        }
        unsafe { *nticks = k };
        let l_out = unsafe { std::slice::from_raw_parts_mut(labels, label_cap * 3) };
        let mut k = 0;
        for l in axis::time_labels(n, time, zone, &f, full).into_iter().take(label_cap) {
            l_out[k * 3] = l.index as f64;
            l_out[k * 3 + 1] = l.level as f64;
            l_out[k * 3 + 2] = l.x;
            k += 1;
        }
        unsafe { *nlabels = k };
        let c = unsafe { std::slice::from_raw_parts_mut(cross, 5) };
        let hover = (!e[1].is_nan() && !e[2].is_nan()).then(|| axis::crosshair(&f, full, e[1], e[2], n, e[4])).flatten();
        match hover {
            Some(h) => c[..4].copy_from_slice(&[h.index as f64, h.x, if h.in_plot { 1.0 } else { 0.0 }, h.price.unwrap_or(f64::NAN)]),
            None => c[..4].copy_from_slice(&[-1.0, 0.0, 0.0, f64::NAN]),
        }
        let synced = if e[3].is_nan() { None } else { axis::sync_index(n, |i| b[i].time, e[3]) };
        c[4] = synced.filter(|i| *i >= f.start && *i < f.end).map(|i| i as f64).unwrap_or(-1.0);
        1
    })
}

// MARK: Legend values (chartizer_core::legend; ChartView.swift's ChartLegend)

/// The legend's numbers: `bars` (n, Swift's storage), `view` (11) as cz_chart_axes, `flags` bits 1 log, 2 percent,
/// 4 inverted, 8 the pointer must not be above the chart; `hover` (2) the pointer (NaN: none); `cmp` the compare lines
/// one after another, `lens` (ncmp) their lengths. `out` (3 + ncmp): the bar read, its change, its change in percent,
/// each compare line's value there (NaN: none; a percent in percent mode). 1 an answer, 0 no bars, -1 failed.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cz_legend_values(
    bars: *const f64, n: usize, view: *const f64, flags: i32, hover: *const f64, cmp: *const f64, lens: *const usize, ncmp: usize, out: *mut f64,
) -> i32 {
    use chartizer_core::chart::{ChartOptions, Frame, Rect};
    use chartizer_core::legend;
    guarded(|| {
        let v = slice(view, 11);
        let h = slice(hover, 2);
        let lens = slice(lens, ncmp);
        if v.len() != 11 || h.len() != 2 || lens.len() != ncmp || out.is_null() {
            return -1;
        }
        let total: usize = lens.iter().sum();
        let all = slice(cmp, total);
        if all.len() != total {
            return -1;
        }
        let b: &[Bar] = slice(bars as *const Bar, n);
        let opts = ChartOptions { log: flags & 1 != 0, percent: flags & 2 != 0, inverted: flags & 4 != 0, auto_scale: false };
        let plot = Rect { x: v[6], y: v[7], w: v[8], h: v[9] };
        let f = Frame { start: v[0] as usize, end: v[1] as usize, last_index: v[2], per_bar: v[3], lo: v[4], hi: v[5], plot, opts, base: v[10] };
        let pointer = (!h[0].is_nan() && !h[1].is_nan()).then_some((h[0], h[1]));
        let Some(i) = legend::index(&f, pointer, n, flags & 8 != 0) else { return 0 };
        let o = unsafe { std::slice::from_raw_parts_mut(out, 3 + ncmp) };
        let (c, pc) = legend::change(b, i);
        o[..3].copy_from_slice(&[i as f64, c, pc]);
        let mut at = 0;
        for (k, len) in lens.iter().enumerate() {
            o[3 + k] = legend::compare_value(&f, &all[at..at + len], i);
            at += len;
        }
        1
    })
}

// MARK: Drawings (chartizer_core::drawings; ChartView.swift's ChartDrawings)

/// Drawing geometry and edits, by `op`, numbers in `a`, answers in `out` (10). `bars` (n, Swift's storage) for the
/// time ↔ index ops; times are Swift's (seconds since 2001) throughout. Tools by their index in DrawingTool.ALL.
/// 1 index_of(t) → index; 2 time_at_index(x) → t;
/// 3 outline(tool, ax, ay, bx, by, has c, cx, cy, plot x, y, w, h) → 1, x, y, w, h (a rectangle) or 0, k, then k
///   segments (x0, y0, x1, y1);
/// 4 hit(the 12 of op 3, px, py, stroke width) → 1 or 0;
/// 5 handle_at(px, py, reach, then 2 or 3 handles' x, y) → the handle (0: none);
/// 6 drag_edit(which, at, ap, bt, bp, has c, ct, cp, start t, start p, now t, now p) → at, ap, bt, bp, ct, cp
///   (c NaN: none). 1 an answer, 0 none, -1 failed.
#[no_mangle]
pub extern "C" fn cz_drawing(op: i32, bars: *const f64, n: usize, a: *const f64, na: usize, out: *mut f64) -> i32 {
    use chartizer_core::chart::Rect;
    use chartizer_core::drawings::{self as dw, ChartPoint, DrawingTool};
    guarded(|| {
        let a = slice(a, na);
        if out.is_null() {
            return -1;
        }
        let o = unsafe { std::slice::from_raw_parts_mut(out, 10) };
        let b: &[Bar] = slice(bars as *const Bar, n);
        let outline = |a: &[f64]| -> Option<dw::Outline> {
            let tool = *DrawingTool::ALL.get(a[0] as usize)?;
            let c = (a[5] != 0.0).then_some((a[6], a[7]));
            Some(dw::outline(tool, (a[1], a[2]), (a[3], a[4]), c, Rect { x: a[8], y: a[9], w: a[10], h: a[11] }))
        };
        match (op, a.len()) {
            (1, 1) => o[0] = dw::index_of(b, a[0]),
            (2, 1) => o[0] = dw::time_at_index(b, a[0]),
            (3, 12) => {
                let Some(ol) = outline(a) else { return -1 };
                match ol.area {
                    Some(r) => o[..5].copy_from_slice(&[1.0, r.x, r.y, r.w, r.h]),
                    None => {
                        o[0] = 0.0;
                        o[1] = ol.lines.len().min(2) as f64;
                        for (k, (p, q)) in ol.lines.iter().take(2).enumerate() {
                            o[2 + k * 4..6 + k * 4].copy_from_slice(&[p.0, p.1, q.0, q.1]);
                        }
                    }
                }
            }
            (4, 15) => {
                let Some(ol) = outline(a) else { return -1 };
                o[0] = if dw::hit(&ol, (a[12], a[13]), a[14]) { 1.0 } else { 0.0 };
            }
            (5, 7) | (5, 9) => {
                let hs: Vec<(f64, f64)> = a[3..].chunks_exact(2).map(|c| (c[0], c[1])).collect();
                match dw::handle_at(&hs, (a[0], a[1]), a[2]) {
                    Some(k) => o[0] = k as f64,
                    None => return 0,
                }
            }
            (6, 12) => {
                let p = |t: f64, v: f64| ChartPoint { time: t, price: v };
                let c = (a[5] != 0.0).then(|| p(a[6], a[7]));
                let (pa, pb, pc) = dw::drag_edit(b, (p(a[1], a[2]), p(a[3], a[4]), c), a[0] as i64, p(a[8], a[9]), p(a[10], a[11]));
                let pc = pc.unwrap_or(p(f64::NAN, f64::NAN));
                o[..6].copy_from_slice(&[pa.time, pa.price, pb.time, pb.price, pc.time, pc.price]);
            }
            _ => return -1,
        }
        1
    })
}

// MARK: Compares and events (chartizer_core::chart, events; ChartView.swift's ChartSeries)

/// A compare series lined up with the main bars (chart::align_compare): `bars` (n) and `other` (m), Swift's storage;
/// `out` (n) the last close at or before each bar (NaN: none). 1 an answer, -1 failed.
#[no_mangle]
pub extern "C" fn cz_compare_align(bars: *const f64, n: usize, other: *const f64, m: usize, intraday: i32, out: *mut f64) -> i32 {
    guarded(|| {
        if n > 0 && out.is_null() {
            return -1;
        }
        let b: &[Bar] = slice(bars as *const Bar, n);
        let o: &[Bar] = slice(other as *const Bar, m);
        let v = chartizer_core::chart::align_compare(b, o, intraday != 0);
        if n > 0 {
            unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&v);
        }
        1
    })
}

/// A compare line's scaling in a frame (chart::compare_base, compare_tag): `view` (11) and `flags` as cz_chart_axes,
/// the line (n). `out` (3): its base (its first value in view, NaN: none), its last-value tag's y and value (the value,
/// or the percent from its base in percent mode; NaN: no tag). 1 an answer, -1 failed.
#[no_mangle]
pub extern "C" fn cz_compare_line(view: *const f64, flags: i32, line: *const f64, n: usize, out: *mut f64) -> i32 {
    use chartizer_core::chart::{compare_base, compare_tag, ChartOptions, Frame, Rect};
    guarded(|| {
        let v = slice(view, 11);
        if v.len() != 11 || out.is_null() {
            return -1;
        }
        let line = slice(line, n);
        let opts = ChartOptions { log: flags & 1 != 0, percent: flags & 2 != 0, inverted: flags & 4 != 0, auto_scale: false };
        let plot = Rect { x: v[6], y: v[7], w: v[8], h: v[9] };
        let f = Frame { start: v[0] as usize, end: v[1] as usize, last_index: v[2], per_bar: v[3], lo: v[4], hi: v[5], plot, opts, base: v[10] };
        let (y, val) = compare_tag(&f, line).unwrap_or((f64::NAN, f64::NAN));
        let o = unsafe { std::slice::from_raw_parts_mut(out, 3) };
        o[0] = compare_base(line, f.start, f.end).unwrap_or(f64::NAN);
        o[1] = y;
        o[2] = val;
        1
    })
}

/// Events placed on bars (events::index_events): `bars` (n, Swift's storage), `events` (4 × k: kind 0 dividend /
/// 1 earnings, time, value, estimate, NaN for none; times as the bars'), `now`. Writes up to k pairs (bar, event) to
/// `out` (2 × k), in event order, and their count. 1 an answer, -1 failed.
#[no_mangle]
pub extern "C" fn cz_event_index(bars: *const f64, n: usize, events: *const f64, k: usize, now: f64, out: *mut f64, count: *mut usize) -> i32 {
    use chartizer_core::events::{index_events, ChartEvent, EventKind};
    guarded(|| {
        let e = slice(events, 4 * k);
        if e.len() != 4 * k || count.is_null() || (k > 0 && out.is_null()) {
            return -1;
        }
        let b: &[Bar] = slice(bars as *const Bar, n);
        let opt = |x: f64| (!x.is_nan()).then_some(x);
        // Each event's position rides through index_events in its estimate's place (index_events doesn't read it).
        let evs: Vec<ChartEvent> = e
            .chunks_exact(4)
            .map(|c| ChartEvent { time: c[1], kind: if c[0] == 0.0 { EventKind::Dividend } else { EventKind::Earnings }, value: opt(c[2]), estimate: opt(c[3]) })
            .collect();
        let tagged: Vec<ChartEvent> = evs.iter().enumerate().map(|(i, ev)| ChartEvent { estimate: Some(i as f64), ..ev.clone() }).collect();
        let placed = index_events(b, &tagged, now);
        let o = unsafe { std::slice::from_raw_parts_mut(out, 2 * k) };
        for (p, (bar, ev)) in placed.iter().enumerate().take(k) {
            o[p * 2] = *bar as f64;
            o[p * 2 + 1] = ev.estimate.unwrap_or(0.0);
        }
        unsafe { *count = placed.len().min(k) };
        1
    })
}

// MARK: Indicator panes (chartizer_core::panes; ChartView.swift's ChartPanes)

/// The panes' layout and hit tests: `a` (na) the arguments, `out` (nout) the answer.
/// 1 layout: width, height, time axis, axis width, panes above, then each pane's own height (NaN: the default) →
///   the price chart's x, y, w, h, then the panes' tops, then their heights (4 + 2n).
/// 2 pane at a height: plot x, y, w, h, panes above, y, then the heights → the pane (-1: none).
/// 3 pane at a point: plot x, y, w, h, panes above, x, y, then the heights → the pane (-1: none).
/// 4 a pane's top edge: plot x, y, w, h, panes above, the pane, then the heights → its top.
/// 1 an answer, -1 failed.
#[no_mangle]
pub extern "C" fn cz_panes(op: i32, a: *const f64, na: usize, out: *mut f64, nout: usize) -> i32 {
    use chartizer_core::chart::Rect;
    use chartizer_core::panes;
    guarded(|| {
        let a = slice(a, na);
        if a.len() != na || out.is_null() {
            return -1;
        }
        let o = unsafe { std::slice::from_raw_parts_mut(out, nout) };
        let plot = |a: &[f64]| Rect { x: a[0], y: a[1], w: a[2], h: a[3] };
        match op {
            1 if na >= 5 => {
                let sizes: Vec<Option<f64>> = a[5..].iter().map(|v| (!v.is_nan()).then_some(*v)).collect();
                let n = sizes.len();
                if nout < 4 + 2 * n {
                    return -1;
                }
                let hs = panes::heights(a[1] - a[2], &sizes);
                let above = a[4] as usize;
                let p = panes::plot_rect(a[0], a[1], a[2], a[3], &hs, above);
                o[..4].copy_from_slice(&[p.x, p.y, p.w, p.h]);
                for k in 0..n {
                    o[4 + k] = panes::top(p, &hs, above, k);
                    o[4 + n + k] = hs[k];
                }
                1
            }
            2 if na >= 6 && nout >= 1 => {
                o[0] = panes::at_y(plot(a), &a[6..], a[4] as usize, a[5]).map(|k| k as f64).unwrap_or(-1.0);
                1
            }
            3 if na >= 7 && nout >= 1 => {
                o[0] = panes::at_point(plot(a), &a[7..], a[4] as usize, (a[5], a[6])).map(|k| k as f64).unwrap_or(-1.0);
                1
            }
            4 if na >= 6 && nout >= 1 => {
                o[0] = panes::top(plot(a), &a[6..], a[4] as usize, a[5] as usize);
                1
            }
            _ => -1,
        }
    })
}

/// A pane's scale (panes::scale, y, marks, tag_y): `lines` (nlines) the study's lines' storage, `lens` their lengths,
/// `flags` their kinds (1 hidden, 2 histogram), `start`..`end` the bars in view, `range` (2; NaN: none) its fixed range,
/// `levels` (nlevels) its guide levels, `stretch`, `rect` (4) the pane, `last` (NaN: none) the tagged line's last value.
/// `out` (4 + max(nlevels, 2)): lo, hi, the tag's y (NaN: none), the marks' count, the marks. 1 an answer, 0 nothing in
/// view, -1 failed.
#[no_mangle]
pub extern "C" fn cz_pane_scale(lines: *const *const f64, lens: *const usize, flags: *const i32, nlines: usize, start: usize, end: usize, range: *const f64,
                                levels: *const f64, nlevels: usize, stretch: f64, rect: *const f64, last: f64, out: *mut f64) -> i32 {
    use chartizer_core::chart::Rect;
    use chartizer_core::panes;
    guarded(|| {
        let ptrs = slice(lines, nlines);
        let lens = slice(lens, nlines);
        let flags = slice(flags, nlines);
        let range = slice(range, 2);
        let levels = slice(levels, nlevels);
        let rect = slice(rect, 4);
        if ptrs.len() != nlines || lens.len() != nlines || flags.len() != nlines || range.len() != 2 || levels.len() != nlevels || rect.len() != 4 || out.is_null() {
            return -1;
        }
        let histogram = flags.iter().any(|f| f & 2 != 0);
        let shown = (0..nlines).filter(|k| flags[*k] & 1 == 0).map(|k| {
            let v = slice(ptrs[k], lens[k]);
            let e = end.min(v.len());
            &v[start.min(e)..e]
        });
        let fixed = (!range[0].is_nan() && !range[1].is_nan()).then_some((range[0], range[1]));
        let Some((lo, hi)) = panes::scale(shown, histogram, fixed, levels, stretch) else { return 0 };
        let r = Rect { x: rect[0], y: rect[1], w: rect[2], h: rect[3] };
        let o = unsafe { std::slice::from_raw_parts_mut(out, 4 + nlevels.max(2)) };
        o[0] = lo;
        o[1] = hi;
        o[2] = if last.is_nan() { f64::NAN } else { panes::tag_y(r, lo, hi, last) };
        let mut n = 0;
        for m in panes::marks(r, lo, hi, levels) {
            o[4 + n] = m;
            n += 1;
        }
        o[3] = n as f64;
        1
    })
}
