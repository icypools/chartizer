//! The JSON text Apple's Foundation writes, byte for byte, so files saved by the core are the files the Mac and iOS
//! apps always wrote (other platforms, older builds and the sync folder read them):
//!
//! - `encoder`: `JSONEncoder` with `.prettyPrinted` (and `.sortedKeys` when `sorted`): two-space indents,
//!   `"key" : value`, `/` escaped, empty arrays and objects with a blank line inside, numbers as Swift's `description`
//!   (shortest digits; exponent form below 1e-4 or above 2^53), keys sorted as Swift's `String <` (by scalar).
//! - `serialization`: `JSONSerialization` with `.prettyPrinted, .sortedKeys` (CloudSync's merges and exports): the
//!   same layout, but doubles as `%.17g` and keys sorted the way Foundation sorts them there (`localizedStandardCompare`
//!   style: punctuation, then digit runs by value, then letters without case, lower case first on a tie).
//!
//! `JSONEncoder` without `.sortedKeys` writes keys in Swift's per-process hash order (a different order each launch),
//! so for those files (watchlists.json) any order is the Swift app's: they are written sorted.

use serde_json::{Number, Value};
use std::cmp::Ordering;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// JSONEncoder (keys sorted by scalar too).
    Encoder,
    /// JSONEncoder with `.sortedKeys`.
    EncoderSorted,
    /// JSONSerialization with `.sortedKeys`.
    Serialization,
}

pub fn encoder(v: &Value, sorted: bool) -> String {
    let mut s = String::new();
    write_value(&mut s, v, 0, if sorted { Style::EncoderSorted } else { Style::Encoder });
    s
}

/// `JSONEncoder` without `.prettyPrinted`, keys sorted (`.sortedKeys`; without it Swift's order is per-process hash order,
/// so any order is the Swift app's).
pub fn encoder_compact(v: &Value) -> String {
    let mut s = String::new();
    write_compact(&mut s, v);
    s
}

fn write_compact(out: &mut String, v: &Value) {
    match v {
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_compact(out, x);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, k);
                out.push(':');
                write_compact(out, &m[*k]);
            }
            out.push('}');
        }
        other => write_value(out, other, 0, Style::EncoderSorted),
    }
}

pub fn serialization(v: &Value) -> String {
    let mut s = String::new();
    write_value(&mut s, v, 0, Style::Serialization);
    s
}

/// A double as `JSONEncoder` writes it; None for NaN and infinities (the encoder throws, and nothing is saved).
pub fn encoder_number(f: f64) -> Option<String> {
    if !f.is_finite() {
        return None;
    }
    if f == 0.0 {
        return Some(if f.is_sign_negative() { "-0".into() } else { "0".into() });
    }
    let a = f.abs();
    let sci = format!("{:e}", f); // shortest digits: "-1.2345e-5"
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (1e-4..=9007199254740992.0).contains(&a) {
        // Fixed: Rust's Display gives the same shortest digits without an exponent ("0.0001", "123.5", "100").
        return Some(format!("{f}"));
    }
    Some(format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs()))
}

/// A double as `JSONSerialization` writes it: `%.17g`.
pub fn serialization_number(f: f64) -> Option<String> {
    if !f.is_finite() {
        return None;
    }
    if f == 0.0 {
        return Some(if f.is_sign_negative() { "-0".into() } else { "0".into() });
    }
    let sci = format!("{:.16e}", f); // "-1.0000000000000001e-5": 17 significant digits
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let sign = if neg { "-" } else { "" };
    if !(-4..17).contains(&exp) {
        let d = digits.trim_end_matches('0');
        let d = if d.is_empty() { "0" } else { d };
        let m = if d.len() > 1 { format!("{}.{}", &d[..1], &d[1..]) } else { d.to_string() };
        return Some(format!("{sign}{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs()));
    }
    let s = if exp >= 0 {
        let k = exp as usize + 1;
        let (int, frac) = digits.split_at(k.min(digits.len()));
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") }
    } else {
        let z = "0".repeat((-exp - 1) as usize);
        format!("0.{z}{}", digits.trim_end_matches('0'))
    };
    Some(format!("{sign}{s}"))
}

fn write_number(out: &mut String, n: &Number, style: Style) {
    if let Some(i) = n.as_i64() {
        out.push_str(&i.to_string());
    } else if let Some(u) = n.as_u64() {
        out.push_str(&u.to_string());
    } else if let Some(f) = n.as_f64() {
        let s = if style == Style::Serialization { serialization_number(f) } else { encoder_number(f) };
        out.push_str(&s.unwrap_or_else(|| "0".into()));
    }
}

pub fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn pad(out: &mut String, d: usize) {
    for _ in 0..d {
        out.push_str("  ");
    }
}

fn write_value(out: &mut String, v: &Value, depth: usize, style: Style) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(out, n, style),
        Value::String(s) => write_string(out, s),
        Value::Array(a) => {
            out.push_str("[\n");
            if a.is_empty() {
                out.push('\n');
            }
            for (i, x) in a.iter().enumerate() {
                pad(out, depth + 1);
                write_value(out, x, depth + 1, style);
                out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
            }
            pad(out, depth);
            out.push(']');
        }
        Value::Object(m) => {
            out.push_str("{\n");
            if m.is_empty() {
                out.push('\n');
            }
            let mut keys: Vec<&String> = m.keys().collect();
            if style == Style::Serialization {
                keys.sort_by(|a, b| foundation_compare(a, b));
            } else {
                keys.sort();
            }
            for (i, k) in keys.iter().enumerate() {
                pad(out, depth + 1);
                write_string(out, k);
                out.push_str(" : ");
                write_value(out, &m[*k], depth + 1, style);
                out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
            }
            pad(out, depth);
            out.push('}');
        }
    }
}

// MARK: - JSONSerialization's key order

/// Primary weights of the ASCII punctuation and symbols, in the order Foundation sorts them (before digits and letters).
const PUNCT: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Debug)]
enum Elem {
    Punct(usize),
    /// A run of digits, by value: (significant digits' count, the digits).
    Number(usize, String),
    Letter(char),
    Other(char),
}

fn elements(s: &str) -> (Vec<Elem>, Vec<u8>, Vec<usize>) {
    // Elements for the primary comparison, then the case of each letter (0 lower, 1 upper) and each number's leading
    // zeros, for the tie-breaks.
    let cs: Vec<char> = s.chars().collect();
    let (mut e, mut case, mut zeros) = (vec![], vec![], vec![]);
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            let run: String = cs[start..i].iter().collect();
            let sig = run.trim_start_matches('0');
            let sig = if sig.is_empty() { "0" } else { sig };
            zeros.push(run.len() - sig.len());
            e.push(Elem::Number(sig.len(), sig.to_string()));
            continue;
        }
        if c.is_ascii_alphabetic() {
            e.push(Elem::Letter(c.to_ascii_lowercase()));
            case.push(u8::from(c.is_ascii_uppercase()));
        } else if let Some(p) = PUNCT.find(c) {
            e.push(Elem::Punct(p));
        } else {
            e.push(Elem::Other(c));
        }
        i += 1;
    }
    (e, case, zeros)
}

/// The order `JSONSerialization` with `.sortedKeys` writes keys in.
pub fn foundation_compare(a: &str, b: &str) -> Ordering {
    let (ea, ca, za) = elements(a);
    let (eb, cb, zb) = elements(b);
    ea.cmp(&eb).then_with(|| ca.cmp(&cb)).then_with(|| za.cmp(&zb)).then_with(|| a.cmp(b))
}

/// JSON text or bytes read, a byte order mark allowed. None where it isn't JSON.
pub fn parse(text: impl AsRef<[u8]>) -> Option<Value> {
    let b = text.as_ref();
    serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (v, e, s) in [
            (0.1, "0.1", "0.10000000000000001"),
            (1.0, "1", "1"),
            (1e-7, "1e-07", "9.9999999999999995e-08"),
            (1e20, "1e+20", "1e+20"),
            (1e16, "1e+16", "10000000000000000"),
            (0.30000000000000004, "0.30000000000000004", "0.30000000000000004"),
            (5e-324, "5e-324", "4.9406564584124654e-324"),
            (1.5e300, "1.5e+300", "1.5000000000000001e+300"),
            (1e15, "1000000000000000", "1000000000000000"),
            (1e-5, "1e-05", "1.0000000000000001e-05"),
            (0.0001, "0.0001", "0.0001"),
            (12345.678, "12345.678", "12345.678"),
            (9.5e15, "9.5e+15", "9500000000000000"),
            (9007199254740992.0, "9007199254740992", "9007199254740992"),
            (-0.0, "-0", "-0"),
        ] {
            assert_eq!(encoder_number(v).unwrap(), e, "{v}");
            assert_eq!(serialization_number(v).unwrap(), s, "{v}");
        }
    }

    #[test]
    fn key_order() {
        let mut k = vec!["b10", "b2", "B", "a_", "a.", "Z", "aa", "a", "x1"];
        k.sort_by(|a, b| foundation_compare(a, b));
        assert_eq!(k, ["a", "a_", "a.", "aa", "B", "b2", "b10", "x1", "Z"]);
        let mut k = vec!["watchlist.colWidths", "watchlist.collapsed", "chart.hidden", "chartX", "chart_x"];
        k.sort_by(|a, b| foundation_compare(a, b));
        assert_eq!(k, ["chart_x", "chart.hidden", "chartX", "watchlist.collapsed", "watchlist.colWidths"]);
    }
}

// MARK: - Swift's Characters (grapheme clusters), as far as the files' names need them

/// Scalars that join the one before them into one Swift `Character`: combining marks, joiners, variation selectors,
/// emoji modifiers.
pub fn extends(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5BD}' | '\u{610}'..='\u{61A}' | '\u{64B}'..='\u{65F}'
        | '\u{900}'..='\u{903}' | '\u{93A}'..='\u{94F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{200C}' | '\u{200D}'
        | '\u{20D0}'..='\u{20FF}' | '\u{3099}' | '\u{309A}' | '\u{FE00}'..='\u{FE0F}' | '\u{FE20}'..='\u{FE2F}' | '\u{1F3FB}'..='\u{1F3FF}'
        | '\u{E0020}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
}

fn regional(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// `s` split into Swift `Character`s (extended grapheme clusters, for the scalars names use: combining marks, emoji
/// sequences, flags, CR LF).
pub fn characters(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut prev: Option<char> = None;
    let mut ri_run = 0;
    for c in s.chars() {
        let join = match prev {
            None => false,
            Some(p) => extends(c) || p == '\u{200D}' || (p == '\r' && c == '\n') || (regional(c) && regional(p) && ri_run % 2 == 1),
        };
        ri_run = if regional(c) { if join { ri_run + 1 } else { 1 } } else { 0 };
        match (join, out.last_mut()) {
            (true, Some(last)) => last.push(c),
            _ => out.push(c.to_string()),
        }
        prev = Some(c);
    }
    out
}
