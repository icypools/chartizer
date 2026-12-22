//! The Swift apps' bridge (`apps/apple/Sources/ChartizerCore/RustCore.swift`, on by default): the
//! platform-neutral functions the Mac and iOS apps run on the Rust core instead of their own Swift copies, one
//! `cz_swift_call` each (`{"fn":"swift.<name>", …}`; the hot paths have direct calls in swift_fast.rs).
//!
//! Numbers never go through decimal text, so nothing is lost on the way: a scalar is its bit pattern as 16 hex digits
//! (as in the golden files), an array of numbers is base64 of its little-endian bytes, and bars are base64 of six
//! numbers each (time, open, high, low, close, volume). A request that can't be read answers `{"error"}`, and a panic
//! answers `{"error":"panic"}`: the Swift side then keeps its own result.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_core::futures::{self, Now};
use chartizer_core::indicators::MaKind;
use chartizer_core::{symbols as sm, Bar, Interval};
use chrono_tz::Tz;
use serde_json::{json, Value};

pub(crate) type R = Result<Value, String>;

pub fn call(v: &Value) -> Value {
    let f = v["fn"].as_str().unwrap_or("").trim_start_matches("swift.").to_string();
    match std::panic::catch_unwind(|| dispatch(&f, v)) {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => json!({ "error": e }),
        Err(_) => json!({ "error": "panic" }),
    }
}

fn dispatch(f: &str, v: &Value) -> R {
    match f {
        f if f.starts_with("broker") || f == "sourceLabel" => Ok(crate::swift_broker::call(f, v)),
        "fredSetKey" | "fredStatus" => Ok(crate::fred_call::call(f, v)),
        "ma" => {
            let k = MaKind::from_name(st(&v["kind"])).ok_or("kind")?;
            Ok(json!({ "out": enc(&k.compute(&dec(&v["x"])?, usize_of(&v["n"])?, &dec(&v["volume"])?)) }))
        }
        // show_event_card: the bubble meant among the chart's (control::event_card, as Linux and Windows pick it).
        "eventCard" => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            Ok(crate::control::event_card(&v["spots"], &v["args"], now))
        }
        "symbol" => symbol(v),
        "syncExport" | "syncImport" => Ok(crate::sync_call::call(v)),
        other => crate::swift_pure::dispatch(other, v).or_else(|| crate::swift_files::dispatch(other, v)).or_else(|| crate::swift_prefs::dispatch(other, v)).or_else(|| crate::swift_data::dispatch(other, v)).or_else(|| crate::swift_feeds::dispatch(other, v)).unwrap_or_else(|| Err(format!("unknown fn swift.{other}"))),
    }
}

// MARK: - Encoding

pub(crate) fn hex(x: f64) -> Value {
    Value::String(format!("{:016x}", x.to_bits()))
}

pub(crate) fn opt_hex(x: Option<f64>) -> Value {
    x.map(hex).unwrap_or(Value::Null)
}

/// A scalar: 16 hex digits (the bit pattern), or a plain JSON number (exact for integers).
pub(crate) fn num(v: &Value) -> Result<f64, String> {
    match v {
        Value::String(s) if s.len() == 16 => u64::from_str_radix(s, 16).map(f64::from_bits).map_err(|e| e.to_string()),
        Value::Number(n) => n.as_f64().ok_or_else(|| "number".into()),
        _ => Err(format!("number expected, got {v}")),
    }
}

pub(crate) fn int(v: &Value) -> Result<i64, String> {
    v.as_i64().ok_or_else(|| format!("integer expected, got {v}"))
}

pub(crate) fn usize_of(v: &Value) -> Result<usize, String> {
    v.as_u64().map(|n| n as usize).ok_or_else(|| format!("count expected, got {v}"))
}

pub(crate) fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}

pub(crate) fn st(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub(crate) fn interval(v: &Value) -> Result<Interval, String> {
    Interval::from_name(st(v)).ok_or_else(|| format!("interval {v}"))
}

/// An IANA zone the Swift side named (its TimeZone's identifier); unknown ones fail, and Swift keeps its own path.
pub(crate) fn zone(v: &Value) -> Result<Tz, String> {
    st(v).parse::<Tz>().map_err(|_| format!("time zone {v}"))
}

pub(crate) fn enc(x: &[f64]) -> Value {
    let mut b = Vec::with_capacity(x.len() * 8);
    for v in x {
        b.extend_from_slice(&v.to_le_bytes());
    }
    Value::String(B64.encode(b))
}

pub(crate) fn dec(v: &Value) -> Result<Vec<f64>, String> {
    let b = B64.decode(st(v)).map_err(|e| e.to_string())?;
    if b.len() % 8 != 0 {
        return Err("numbers: length".into());
    }
    Ok(b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
}

pub(crate) fn enc_bars(b: &[Bar]) -> Value {
    let mut x = Vec::with_capacity(b.len() * 6);
    for bar in b {
        x.extend_from_slice(&[bar.time, bar.open, bar.high, bar.low, bar.close, bar.volume]);
    }
    enc(&x)
}

pub(crate) fn dec_bars(v: &Value) -> Result<Vec<Bar>, String> {
    let x = dec(v)?;
    if x.len() % 6 != 0 {
        return Err("bars: length".into());
    }
    Ok(x.chunks_exact(6).map(|c| Bar { time: c[0], open: c[1], high: c[2], low: c[3], close: c[4], volume: c[5] }).collect())
}

// MARK: - Symbols

/// `{"op","raw","t","tz"}`: SymbolMap's translations (`t`, `tz`: the clock and the device's zone, for futures years).
fn symbol(v: &Value) -> R {
    let raw = st(&v["raw"]);
    let now = || -> Result<Now, String> { Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?)) };
    let opt = |s: Option<String>| s.map(Value::String).unwrap_or(Value::Null);
    let r = match st(&v["op"]) {
        "yahoo" => json!(sm::yahoo(raw, now()?)),
        "display" => json!(sm::display(raw)),
        "fred" => opt(sm::fred_series(raw)),
        "cnbc" => opt(sm::cnbc_symbol(raw)),
        "dvol" => opt(sm::dvol_currency(raw).map(String::from)),
        "cryptoProduct" => opt(sm::crypto_product(raw)),
        "isPerp" => json!(sm::is_perp(raw)),
        "unsupported" => json!(sm::unsupported(raw)),
        "hasExtended" => json!(sm::has_extended_session(raw, now()?)),
        "multiplier" => hex(futures::multiplier(raw, now()?)),
        "cap" => opt(sm::cap_series(raw).map(String::from)),
        "yahooContract" => opt(futures::yahoo_contract(raw, now()?)),
        other => return Err(format!("symbol op {other}")),
    };
    Ok(json!({ "r": r }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        let x = [0.1, f64::NAN, -0.0, f64::INFINITY, 1e-310, 123.456];
        let back = dec(&enc(&x)).unwrap();
        assert!(x.iter().zip(&back).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert_eq!(num(&hex(0.1)).unwrap(), 0.1);
    }

}
