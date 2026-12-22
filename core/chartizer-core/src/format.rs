//! Number formatting as the app shows it (ChartView.swift: `fmt`, `compact`, `pct`, `fmtChange`, `niceStep`, pane
//! labels). Prices use the US English convention (1,234.56).

/// C `printf("%.<d>f")`: exact binary value, ties to even; "nan" / "inf".
pub fn printf_f(v: f64, d: usize, plus: bool) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else if plus { "+inf".into() } else { "inf".into() };
    }
    let s = format!("{:.*}", d, v);
    if plus && !s.starts_with('-') { format!("+{s}") } else { s }
}

/// A round step near `raw` (1, 2 or 5 × a power of ten), for axis labels.
pub fn nice_step(raw: f64) -> f64 {
    if !(raw > 0.0 && raw.is_finite()) {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    (if n < 1.5 {
        1.0
    } else if n < 3.0 {
        2.0
    } else if n < 7.0 {
        5.0
    } else {
        10.0
    }) * mag
}

/// Rounds the shortest decimal form of `v` to `d` places, ties to even (what the system number formatter does), with
/// thousands separators.
fn decimal(v: f64, d: usize) -> String {
    let neg = v.is_sign_negative();
    let a = v.abs();
    // Shortest round-trip digits and exponent.
    let sci = format!("{:e}", a);
    let (mant, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: Vec<u8> = mant.bytes().filter(|c| c.is_ascii_digit()).map(|c| c - b'0').collect();
    // Integer and fraction digits: value = 0.d1d2… × 10^(exp+1).
    let point = exp + 1; // digits before the decimal point
    let mut int_part: Vec<u8> = vec![];
    let mut frac: Vec<u8> = vec![];
    for (i, dg) in digits.iter().enumerate() {
        if (i as i32) < point { int_part.push(*dg) } else { frac.push(*dg) }
    }
    if point > digits.len() as i32 {
        int_part.extend(std::iter::repeat_n(0, (point - digits.len() as i32) as usize));
    }
    if point < 0 {
        let mut z = vec![0u8; (-point) as usize];
        z.extend(frac);
        frac = z;
    }
    if int_part.is_empty() {
        int_part.push(0);
    }
    // Round to d places, half to even.
    if frac.len() > d {
        let rest = &frac[d..];
        let first = rest[0];
        let beyond = rest[1..].iter().any(|x| *x != 0);
        let last_kept = if d > 0 { frac[d - 1] } else { *int_part.last().unwrap() };
        let up = first > 5 || (first == 5 && (beyond || last_kept % 2 == 1));
        frac.truncate(d);
        if up {
            let mut all: Vec<u8> = int_part.iter().chain(frac.iter()).copied().collect();
            let mut i = all.len();
            loop {
                if i == 0 {
                    all.insert(0, 1);
                    break;
                }
                i -= 1;
                if all[i] == 9 {
                    all[i] = 0;
                } else {
                    all[i] += 1;
                    break;
                }
            }
            let n_int = all.len() - d;
            int_part = all[..n_int].to_vec();
            frac = all[n_int..].to_vec();
        }
    }
    while frac.len() < d {
        frac.push(0);
    }
    let int_s: String = int_part.iter().map(|x| (b'0' + x) as char).collect();
    let mut grouped = String::new();
    for (i, c) in int_s.chars().enumerate() {
        if i > 0 && (int_s.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let mut s = if neg { format!("-{grouped}") } else { grouped };
    if d > 0 {
        s.push('.');
        s.extend(frac.iter().map(|x| (b'0' + x) as char));
    }
    s
}

/// A price: two decimals from 1 up, about four significant digits below 1, 1.726T / 312.4B for huge values.
pub fn fmt(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 && a.is_finite() {
        let (div, unit) = if a >= 1e12 { (1e12, "T") } else { (1e9, "B") };
        let x = a / div;
        return format!("{}{}{unit}", if v < 0.0 { "-" } else { "" }, printf_f(x, if x >= 100.0 { 1 } else { 3 }, false));
    }
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-∞".into() } else { "∞".into() };
    }
    decimal(v, decimals(a))
}

/// The decimals a price of this size is shown with.
fn decimals(a: f64) -> usize {
    if a >= 1.0 || a == 0.0 { 2 } else { (3 - a.log10().floor() as i64).clamp(4, 10) as usize }
}

/// 1.23T, 4.56B, 7.89M, 1.2K, or a whole number.
pub fn compact(v: f64) -> String {
    let a = v.abs();
    let sign = if v < 0.0 { "-" } else { "" };
    if a >= 1e12 {
        format!("{sign}{}T", printf_f(a / 1e12, 2, false))
    } else if a >= 1e9 {
        format!("{sign}{}B", printf_f(a / 1e9, 2, false))
    } else if a >= 1e6 {
        format!("{sign}{}M", printf_f(a / 1e6, 2, false))
    } else if a >= 1e3 {
        format!("{sign}{}K", printf_f(a / 1e3, 1, false))
    } else {
        printf_f(v, 0, false)
    }
}

/// +1.23%
pub fn pct(v: f64) -> String {
    format!("{}%", printf_f(v, 2, true))
}

/// A move's direction as shown: by the rounded text, so "0.00%" is flat (no "-0.00%" in red). 1 up, -1 down, 0 flat.
pub fn direction(shown: &str) -> i8 {
    if !shown.chars().any(|c| c.is_ascii_digit() && c != '0') {
        0
    } else if shown.starts_with('-') {
        -1
    } else {
        1
    }
}

/// A percent change as every list and quote shows it: "+1.23%", "-0.45%", "0.00%" (a move that rounds to nothing has
/// no sign), and its direction for the color.
pub fn change_pct(v: f64) -> (String, i8) {
    let t = if v.is_finite() { pct(v) } else { "0.00%".into() };
    let d = direction(&t);
    (if d == 0 { "0.00%".into() } else { t }, d)
}

/// What a quote shows, the same on every platform (watchlist rows, the quote at the top, the phone's lists): the
/// price, the day's percent change and its direction, and with a pre-market, after-hours or overnight price, that
/// price with its session ("post 728.41") and its own move from the last price. `move` is the top quote's
/// "+9.03 (+2.75%)". Directions: 1 up, -1 down, 0 flat (the shells pick the theme's colors).
pub fn quote_text(price: f64, prev: f64, ext: Option<f64>, ext_label: Option<&str>) -> serde_json::Value {
    let pc = if prev != 0.0 { (price - prev) / prev * 100.0 } else { 0.0 };
    let (change, dir) = change_pct(pc);
    let mv = move_text(price - prev, pc, price).0;
    let mut v = serde_json::json!({"price": fmt(price), "change": change, "dir": dir, "move": mv});
    if let (Some(e), Some(l)) = (ext, ext_label.filter(|l| !l.is_empty())) {
        let (xc, xd) = change_pct(if price != 0.0 { (e - price) / price * 100.0 } else { 0.0 });
        v["ext"] = serde_json::json!(format!("{l} {}", fmt(e)));
        v["extLabel"] = serde_json::json!(l);
        v["extPrice"] = serde_json::json!(fmt(e));
        v["extChange"] = serde_json::json!(xc);
        v["extDir"] = serde_json::json!(xd);
    }
    v
}

/// A move as the top quote and the chart's legend show it, "+9.03 (+2.75%)" ("0.00 (0.00%)" when it rounds to nothing),
/// and its direction.
pub fn move_text(change: f64, percent: f64, price: f64) -> (String, i8) {
    let (p, dir) = change_pct(percent);
    let ch = fmt_change(change, price);
    (format!("{} ({p})", if dir == 0 { ch.trim_start_matches(['+', '-']) } else { &ch }), dir)
}

/// Signed change in the price's own decimals, compact (−423.1M) when the price itself is in the billions.
pub fn fmt_change(c: f64, price: f64) -> String {
    let s = if c >= 0.0 { "+" } else { "-" };
    if price.abs() >= 1e9 { format!("{s}{}", compact(c.abs())) } else { printf_f(c, decimals(price.abs()), true) }
}

/// An indicator pane's axis label: fixed precision when the indicator has one, else by size.
pub fn pane_label(v: f64, precision: Option<usize>) -> String {
    if let Some(p) = precision {
        return printf_f(v, p, false);
    }
    let a = v.abs();
    if a == 0.0 {
        "0".into()
    } else if a >= 1e5 {
        format!("{}{}", if v < 0.0 { "-" } else { "" }, compact(a))
    } else if a >= 100.0 {
        printf_f(v, 0, false)
    } else if a >= 1.0 {
        printf_f(v, 2, false)
    } else {
        printf_f(v, 4, false)
    }
}

/// A move's colors outside the chart: up, down, as hex. A flat one takes the platform's secondary text color.
pub fn move_colors() -> serde_json::Value {
    serde_json::json!({"up": crate::fin_view::GREEN, "down": crate::fin_view::RED})
}

#[cfg(test)]
mod quote_tests {
    use super::*;

    #[test]
    fn a_move_that_rounds_to_nothing_is_flat() {
        assert_eq!(change_pct(-0.001), ("0.00%".into(), 0));
        assert_eq!(change_pct(0.004), ("0.00%".into(), 0));
        assert_eq!(change_pct(-0.005_1), ("-0.01%".into(), -1));
        assert_eq!(change_pct(2.75), ("+2.75%".into(), 1));
        assert_eq!(change_pct(f64::NAN), ("0.00%".into(), 0));
    }

    #[test]
    fn quote_rows() {
        let q = quote_text(337.76, 328.73, Some(336.77), Some("night"));
        assert_eq!(q["price"], "337.76");
        assert_eq!(q["change"], "+2.75%");
        assert_eq!(q["dir"], 1);
        assert_eq!(q["move"], "+9.03 (+2.75%)");
        assert_eq!(q["ext"], "night 336.77");
        assert_eq!(q["extChange"], "-0.29%");
        assert_eq!(q["extDir"], -1);
        let flat = quote_text(266.81, 266.81, Some(266.80), Some("night"));
        assert_eq!(flat["change"], "0.00%");
        assert_eq!(flat["dir"], 0);
        assert_eq!(flat["move"], "0.00 (0.00%)");
        assert_eq!(flat["extChange"], "0.00%");
        assert!(quote_text(10.0, 9.0, None, None).get("ext").is_none());
    }
}
