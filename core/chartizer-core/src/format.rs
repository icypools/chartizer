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

/// A symbol's price: `fmt`, but a listing in a currency without cents (won, yen) has none it doesn't need: 1,188,000,
/// and 155.3 for a yen stock under 1,000, which trades in tenths.
pub fn price_in(v: f64, symbol: &str) -> String {
    let a = v.abs();
    if a >= 1e9 || !v.is_finite() {
        return fmt(v);
    }
    match crate::symbols::centless(symbol) {
        None => fmt(v),
        Some(tenths) => {
            let t = decimal(v, usize::from(tenths && a < 1000.0));
            t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
        }
    }
}

/// The price axis' labels: each price in full, or when one of them is wider than `fits` allows, all shortened with the
/// digits that tell neighbors apart (1.188M beside 1.190M, never 1.2M).
pub fn axis_prices(ticks: &[f64], symbol: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let full: Vec<String> = ticks.iter().map(|v| price_in(*v, symbol)).collect();
    if full.iter().all(|t| fits(t)) {
        return full;
    }
    let top = ticks.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let (div, unit) = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")].into_iter().find(|(d, _)| top >= *d).unwrap_or((1.0, ""));
    let label = |d: usize| ticks.iter().map(|v| format!("{}{unit}", decimal(v / div, d))).collect::<Vec<_>>();
    // Exact when a few decimals can be, else the fewest that keep every label different.
    let exact = |d: usize| ticks.iter().all(|v| { let x = v / div * 10f64.powi(d as i32); (x - x.round()).abs() < 1e-6 });
    let apart = |l: &[String]| l.windows(2).all(|w| w[0] != w[1]);
    (0..=4).find(|d| exact(*d)).or_else(|| (0..=6).find(|d| apart(&label(*d)))).map(label).unwrap_or(full)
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
pub fn quote_text(symbol: &str, price: f64, prev: f64, ext: Option<f64>, ext_label: Option<&str>) -> serde_json::Value {
    let pc = if prev != 0.0 { (price - prev) / prev * 100.0 } else { 0.0 };
    let (change, dir) = change_pct(pc);
    let mv = move_text(symbol, price - prev, pc, price).0;
    let mut v = serde_json::json!({"price": self::price_in(price, symbol), "change": change, "dir": dir, "move": mv});
    if let (Some(e), Some(l)) = (ext, ext_label.filter(|l| !l.is_empty())) {
        let (xc, xd) = change_pct(if price != 0.0 { (e - price) / price * 100.0 } else { 0.0 });
        v["ext"] = serde_json::json!(format!("{l} {}", self::price_in(e, symbol)));
        v["extLabel"] = serde_json::json!(l);
        v["extPrice"] = serde_json::json!(self::price_in(e, symbol));
        v["extChange"] = serde_json::json!(xc);
        v["extDir"] = serde_json::json!(xd);
    }
    v
}

/// A move as the top quote and the chart's legend show it, "+9.03 (+2.75%)" ("0.00 (0.00%)" when it rounds to nothing),
/// and its direction.
pub fn move_text(symbol: &str, change: f64, percent: f64, price: f64) -> (String, i8) {
    let (p, dir) = change_pct(percent);
    let ch = fmt_change(symbol, change, price);
    (format!("{} ({p})", if dir == 0 { ch.trim_start_matches(['+', '-']) } else { &ch }), dir)
}

/// Signed change in the price's own decimals, compact (−423.1M) when the price itself is in the billions.
pub fn fmt_change(symbol: &str, c: f64, price: f64) -> String {
    let s = if c >= 0.0 { "+" } else { "-" };
    if price.abs() >= 1e9 {
        return format!("{s}{}", compact(c.abs()));
    }
    if !c.is_finite() {
        return printf_f(c, decimals(price.abs()), true);
    }
    let grouped = |t: String| {
        let (int, frac) = t.split_once('.').map_or((t.as_str(), None), |(i, f)| (i, Some(f)));
        let int: Vec<&str> = int.as_bytes().rchunks(3).rev().filter_map(|c| std::str::from_utf8(c).ok()).collect();
        frac.map_or(int.join(","), |f| format!("{}.{f}", int.join(",")))
    };
    match crate::symbols::centless(symbol) {
        // A yen stock under 1,000 moves in tenths; its change has one decimal only when it needs it.
        Some(tenths) => {
            let t = grouped(printf_f(c.abs(), usize::from(tenths && price.abs() < 1000.0), false));
            format!("{s}{}", t.strip_suffix(".0").unwrap_or(&t))
        }
        None => {
            let t = printf_f(c, decimals(price.abs()), true);
            format!("{}{}", &t[..1], grouped(t[1..].to_string()))
        }
    }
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

/// A move's colors outside the chart: up, down, as hex. A flat one takes the platform's secondary text color, or `flat`.
/// `mark`: a delayed feed's "D" and a special dividend; `star`: a starred timeframe; `swatches`: the colors a color picker of an app's own offers.
pub fn move_colors() -> serde_json::Value {
    serde_json::json!({"up": crate::fin_view::GREEN, "down": crate::fin_view::RED, "mark": MARK, "star": STAR, "warn": WARN, "flat": {"light": secondary(false), "dark": secondary(true)}, "swatches": SWATCHES})
}

const SWATCHES: [&str; 16] = [
    "#2962FF", "#00BCD4", "#089981", "#4CAF50", "#8BC34A", "#FFEB3B", "#FF9800", "#F23645",
    "#E91E63", "#9C27B0", "#673AB7", "#795548", "#9E9E9E", "#607D8B", "#212121", "#FFFFFF",
];

/// Something that needs a look, such as a broker to sign in to again.
const WARN: &str = "#E08A00";

/// A starred timeframe.
const STAR: &str = "#F7C600";

/// Text that steps back: labels, axis numbers, a move that rounds to nothing.
pub fn secondary(dark: bool) -> &'static str {
    if dark { "#9598A1" } else { "#787B86" }
}

/// The orange of small marks.
pub const MARK: &str = "#FF9800";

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
    fn prices_without_cents() {
        assert_eq!(price_in(1_188_000.0, "000660.KS"), "1,188,000");
        assert_eq!(price_in(1_188_000.0, "SPY"), "1,188,000.00");
        assert_eq!((price_in(155.3, "9432.T"), price_in(155.0, "9432.T"), price_in(3021.0, "7203.T")), ("155.3".into(), "155".into(), "3,021".into()));
        assert_eq!(fmt_change("000660.KS", -59000.0, 1_188_000.0), "-59,000");
        assert_eq!(fmt_change("BTC-USD", 1234.5, 98000.0), "+1,234.50");
        // An exchange rate and a formula keep their decimals.
        assert_eq!(price_in(1388.25, "USDKRW=X"), "1,388.25");
        assert_eq!(price_in(1.2345, "000660.KS/005930.KS"), "1.23");
    }

    #[test]
    fn axis_labels_shorten_together() {
        let narrow = |t: &str| t.chars().count() <= 8;
        assert_eq!(axis_prices(&[1_188_000.0, 1_190_000.0, 1_200_000.0], "000660.KS", narrow), ["1.188M", "1.190M", "1.200M"]);
        assert_eq!(axis_prices(&[1_100_000.0, 1_200_000.0], "000660.KS", narrow), ["1.1M", "1.2M"]);
        assert_eq!(axis_prices(&[900_000.0, 1_000_000.0], "000660.KS", |_| true), ["900,000", "1,000,000"]);
        assert_eq!(axis_prices(&[700.0, 720.0], "SPY", narrow), ["700.00", "720.00"]);
    }

    #[test]
    fn quote_rows() {
        let q = quote_text("SPY", 337.76, 328.73, Some(336.77), Some("night"));
        assert_eq!(q["price"], "337.76");
        assert_eq!(q["change"], "+2.75%");
        assert_eq!(q["dir"], 1);
        assert_eq!(q["move"], "+9.03 (+2.75%)");
        assert_eq!(q["ext"], "night 336.77");
        assert_eq!(q["extChange"], "-0.29%");
        assert_eq!(q["extDir"], -1);
        let flat = quote_text("SPY", 266.81, 266.81, Some(266.80), Some("night"));
        assert_eq!(flat["change"], "0.00%");
        assert_eq!(flat["dir"], 0);
        assert_eq!(flat["move"], "0.00 (0.00%)");
        assert_eq!(flat["extChange"], "0.00%");
        assert!(quote_text("SPY", 10.0, 9.0, None, None).get("ext").is_none());
    }
}
