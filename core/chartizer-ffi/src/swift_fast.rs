//! Direct C functions for the Swift apps' hot paths (`apps/apple/Sources/ChartizerCore/RustCore.swift`): bars and series cross as
//! pointers and lengths, with no JSON or base64 on the way. The cold, rarely called functions stay on `cz_swift_call`
//! (swift_call.rs).
//!
//! Bars are six doubles each, in the order of Swift's `Bar` (time, open, high, low, close, volume), so the Swift side
//! hands its `[Bar]` storage over as it is. `off` is added to each time: Swift's `Date` keeps seconds
//! since 2001 (`off` = 978307200), or 0 when the caller already passes 1970 times.
//!
//! Every function catches panics. Return codes: 1 an answer, 0 none (where "none" is an answer), -1 failed: the Swift
//! side then keeps its own result.

use crate::swift_call::{self, zone};
use chartizer_core::futures::{self, Now};
use chartizer_core::indicators::{MaKind, PriceSource};
use chartizer_core::symbols::UsSession;
use chartizer_core::{symbols as sm, Bar};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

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

fn string_out(s: &str) -> *mut c_char {
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

// MARK: - Symbols

/// SymbolMap's translations. `op`: 0 yahoo, 1 display, 2 fred, 3 cnbc, 4 dvol, 6 isPerp, 7 unsupported,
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

/// The Swift bridge's JSON functions (`{"fn":"swift.<name>", …}`, swift_call.rs) on their own, so the apps don't link
/// the rest of `cz_call` (charts, data feeds, AI control) and the linker can leave it out.
#[no_mangle]
pub extern "C" fn cz_swift_call(json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<Value>(text(json)).unwrap_or_default();
    string_out(&swift_call::call(&v).to_string())
}

// MARK: - Payoff chart (per frame)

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
    string_out(&text.unwrap_or_default())
}

/// The payoff chart's hover readout at `fraction` of the width (options_view::payoff_readout); the three curves hold
/// n points each. Freed with cz_free.
#[no_mangle]
pub extern "C" fn cz_payoff_readout(prices: *const f64, at_expiry: *const f64, at_date: *const f64, n: usize, fraction: f64) -> *mut c_char {
    let text = catch_unwind(AssertUnwindSafe(|| chartizer_core::options_view::payoff_readout(slice(prices, n), slice(at_expiry, n), slice(at_date, n), fraction)));
    string_out(&text.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols() {
        let (mut s, mut n) = (std::ptr::null_mut(), 0.0);
        let sym = CString::new("NASDAQ:AAPL").unwrap();
        assert_eq!(cz_symbol(1, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), 1);
        assert_eq!(unsafe { CStr::from_ptr(s) }.to_str().unwrap(), "AAPL");
        crate::cz_free(s);
        assert_eq!(cz_symbol(0, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), -1); // no zone
        assert_eq!(cz_symbol(99, sym.as_ptr(), 0.0, std::ptr::null(), &mut s, &mut n), -1);
    }
}
