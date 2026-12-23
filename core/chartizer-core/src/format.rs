//! Numbers as the apps show them. Prices use the US English convention (1,234.56).

/// What stands where there is no value.
pub const NONE: &str = "–";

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

/// C `printf("%.<digits>g")`: that many significant digits, no zeros at the end.
pub fn printf_g(v: f64, digits: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0".into() } else { printf_f(v, 0, false) };
    }
    let e = format!("{:.*e}", digits as usize - 1, v);
    let (m, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |s: &str| without_zeros(s).to_string();
    if !(-4..digits).contains(&exp) {
        return format!("{}e{}{:02}", trim(m), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    trim(&printf_f(v, (digits - 1 - exp) as usize, false))
}

/// "3487.71" → "3,487.71": thousands separators in digits without a sign.
pub fn thousands(digits: &str) -> String {
    let (whole, frac) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + frac
}

/// The first 1 / 2 / 2.5 / 5 × 10ⁿ that is at least `x`.
pub fn step_over(x: f64) -> f64 {
    // (Infinity gives infinity.)
    if x.is_nan() || x <= 0.0 {
        return 1.0;
    }
    let p = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|v| *v >= x).unwrap_or(10.0 * p)
}

/// At most `digits` decimals, no zeros at the end: "0.236", "1".
pub fn trimmed(v: f64, digits: usize) -> String {
    without_zeros(&printf_f(v, digits, false)).into()
}

fn without_zeros(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// `base`, or "base 2", "base 3"…: the first name nothing has yet.
pub fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(base.to_string()).chain((2..).map(|k| format!("{base} {k}"))).find(|n| !taken(n)).unwrap_or_default()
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
    let grouped = thousands(&int_s);
    let mut s = if neg { format!("-{grouped}") } else { grouped };
    if d > 0 {
        s.push('.');
        s.extend(frac.iter().map(|x| (b'0' + x) as char));
    }
    s
}

/// A price, by its size alone: two decimals from 1 up (none from 100,000: 1,201,000), about four significant digits
/// below 1, 1.726T / 312.4B for huge values.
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

/// The price axis' labels: each price in full, or when one of them is wider than `fits` allows, all shortened with the
/// digits that tell neighbors apart (1.188M beside 1.190M, never 1.2M).
pub fn axis_prices(ticks: &[f64], fits: impl Fn(&str) -> bool) -> Vec<String> {
    let full: Vec<String> = ticks.iter().map(|v| fmt(*v)).collect();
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

/// A price in a tag on the axis: in full, or when that is wider than `fits` allows without its decimals, or else
/// shortened with as many digits as fit (12.0105M).
pub fn tag_price(v: f64, fits: impl Fn(&str) -> bool) -> String {
    let full = fmt(v);
    let a = v.abs();
    if a < 1e3 || fits(&full) {
        return full;
    }
    let (div, unit) = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")].into_iter().find(|(d, _)| a >= *d).unwrap_or((1.0, ""));
    let short = (0..=4).rev().map(|d| format!("{}{unit}", decimal(v / div, d)));
    std::iter::once(decimal(v, 0)).filter(|_| a < 1e9).chain(short).find(|t| fits(t)).unwrap_or(full)
}

/// The decimals a price of this size is shown with.
fn decimals(a: f64) -> usize {
    if a >= 1e5 { 0 } else if a >= 1.0 || a == 0.0 { 2 } else { (3 - a.log10().floor() as i64).clamp(4, 10) as usize }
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
    if price.abs() >= 1e9 {
        return format!("{s}{}", compact(c.abs()));
    }
    if !c.is_finite() {
        return printf_f(c, decimals(price.abs()), true);
    }
    let t = printf_f(c, decimals(price.abs()), true);
    format!("{}{}", &t[..1], thousands(&t[1..]))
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
    serde_json::json!({"up": crate::theme::palette::UP, "down": crate::theme::palette::DOWN, "mark": MARK, "star": STAR, "warn": WARN, "flat": {"light": secondary(false), "dark": secondary(true)}, "swatches": SWATCHES})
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

/// A number a person typed: 10, 12,5, 10,000, $1,234.5, 5 %, 1.5B, 500M, 20K, 2T. One comma that doesn't set off
/// thousands is a decimal comma. None when it can't be read.
pub fn typed_number(s: &str) -> Option<f64> {
    let mut t: String = s.chars().filter(|c| !c.is_whitespace() && !"$%'_".contains(*c)).map(|c| if c == '−' { '-' } else { c }).collect();
    let times = match t.chars().last()?.to_ascii_uppercase() {
        'K' => 1e3,
        'M' => 1e6,
        'B' => 1e9,
        'T' => 1e12,
        _ => 1.0,
    };
    if times != 1.0 {
        t.pop();
    }
    if let Some((a, b)) = t.split_once(',') {
        if !t.contains('.') && !b.contains(',') && (b.len() != 3 || a.trim_start_matches('-') == "0") {
            t = format!("{a}.{b}");
        }
    }
    t.replace(',', "").parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| x * times)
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
    fn prices_by_size() {
        assert_eq!((fmt(1_201_000.0), fmt(728_123.45), fmt(99_999.5)), ("1,201,000".into(), "728,123".into(), "99,999.50".into()));
        assert_eq!((fmt(62_000.0), fmt(728.7), fmt(1.2345)), ("62,000.00".into(), "728.70".into(), "1.23".into()));
        assert_eq!(fmt_change(-59_000.0, 1_188_000.0), "-59,000");
        assert_eq!(fmt_change(1234.5, 98_000.0), "+1,234.50");
    }

    #[test]
    fn axis_labels_shorten_together() {
        let narrow = |t: &str| t.chars().count() <= 8;
        assert_eq!(axis_prices(&[1_188_000.0, 1_190_000.0, 1_200_000.0], narrow), ["1.188M", "1.190M", "1.200M"]);
        assert_eq!(axis_prices(&[1_100_000.0, 1_200_000.0], narrow), ["1.1M", "1.2M"]);
        assert_eq!(axis_prices(&[900_000.0, 1_000_000.0], |_| true), ["900,000", "1,000,000"]);
        assert_eq!(axis_prices(&[700.0, 720.0], narrow), ["700.00", "720.00"]);
    }

    #[test]
    fn tags_stay_inside_the_axis() {
        let narrow = |t: &str| t.chars().count() <= 9;
        assert_eq!(tag_price(1_201_000.0, narrow), "1,201,000");
        assert_eq!(tag_price(3_165_880.58, narrow), "3,165,881");
        assert_eq!(tag_price(12_010_500.0, narrow), "12.0105M");
        assert_eq!(tag_price(728_123.45, |t| t.len() <= 6), "728.1K");
        assert_eq!(tag_price(728.7, |_| false), "728.70");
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

#[cfg(test)]
mod typed {
    use super::typed_number;

    #[test]
    fn numbers_as_people_type_them() {
        for (t, v) in [("10", 10.0), ("12,5", 12.5), ("0,125", 0.125), ("10,000", 1e4), ("$1,234.5", 1234.5), ("5 %", 5.0), ("1.5b", 1.5e9), ("1,000,000", 1e6), ("−4%", -4.0), ("2T", 2e12)] {
            assert_eq!(typed_number(t), Some(v), "{t}");
        }
        for t in ["", " ", "x", "K", "inf", "1.2.3"] {
            assert_eq!(typed_number(t), None, "{t}");
        }
    }
}
