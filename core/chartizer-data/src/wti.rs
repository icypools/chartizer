//! The WTI roll fix. Yahoo's CL=F is the raw front month, so on the expiring
//! contract's last days it shows things like the May 2020 contract's −37 settlement, which a rolled USOIL / CL1!
//! series never shows. On those days, where the front month dislocates from the second month, the second month's
//! settlement is used (EIA's "Cushing, OK Crude Oil Future Contract 2", free, daily since 1985), downloaded at most
//! once a day and kept in the cache folder (eia-rclc2.json).

use crate::{cache, memo::Memo, net, DataError};
use chartizer_core::futures::Now;
use chartizer_core::ta::{max2, min2};
use chartizer_core::{symbols, Bar};
use chrono::{Datelike, NaiveDate, TimeZone, Weekday};
use std::collections::HashMap;
use std::sync::Arc;

const NY: chrono_tz::Tz = chrono_tz::America::New_York;

/// Whether a symbol gets the fix (Yahoo's CL=F).
pub fn applies(symbol: &str) -> bool {
    symbols::yahoo(symbol, Now::new(net::now(), NY)) == "CL=F"
}

fn ny_date(t: f64) -> Option<NaiveDate> {
    NY.timestamp_opt(t.floor() as i64, 0).single().map(|d| d.date_naive())
}

/// "yyyy-MM-dd" of a time in New York.
pub fn day_key(t: f64) -> String {
    ny_date(t).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// Within the last 3 business days before CL's expiry (3 business days before the 25th), and the 4 days before them.
pub fn near_expiry(t: f64) -> bool {
    let Some(d) = ny_date(t) else { return false };
    let Some(mut anchor) = NaiveDate::from_ymd_opt(d.year(), d.month(), 25) else { return false };
    let biz = |x: NaiveDate| !matches!(x.weekday(), Weekday::Sat | Weekday::Sun);
    while !biz(anchor) {
        anchor = anchor.pred_opt().unwrap();
    }
    let (mut exp, mut n) = (anchor, 0);
    while n < 3 {
        exp = exp.pred_opt().unwrap();
        if biz(exp) {
            n += 1;
        }
    }
    let from = exp - chrono::Duration::days(4);
    d >= from && d <= exp
}

/// Daily bars in, daily bars out: dislocated expiry days take the second month's settlement (`c2`: "yyyy-MM-dd" →
/// price), opening at the day before's close.
pub fn fix_with(bars: &[Bar], c2: &HashMap<String, f64>) -> Vec<Bar> {
    let mut out = bars.to_vec();
    if c2.is_empty() || bars.len() <= 1 {
        return out;
    }
    for i in 1..out.len() {
        let b = out[i];
        let Some(&s) = c2.get(&day_key(b.time)) else { continue };
        if !(s > 0.0) || !near_expiry(b.time) {
            continue;
        }
        // A normal front / second spread is a few %; only a dislocated expiry gets replaced.
        if !(b.close <= 0.0 || (b.close - s).abs() / s > 0.06 || b.low <= 0.0) {
            continue;
        }
        let open = out[i - 1].close;
        out[i] = Bar { time: b.time, open, high: max2(open, s), low: min2(open, s), close: s, volume: b.volume };
    }
    out
}

/// EIA's weekly table: rows "2020 Apr-20 to Apr-24" followed by five cells Monday…Friday (blank on holidays).
pub fn parse_page(html: &[u8]) -> HashMap<String, f64> {
    let text = String::from_utf8_lossy(html);
    let s: Vec<char> = text.chars().collect();
    let mut out = HashMap::new();
    let mut i = 0;
    while i < s.len() {
        match row_at(&s, i) {
            Some((label, cells, end)) => {
                if let Some(monday) = monday(&label.replace("- ", "-")) {
                    for (k, c) in cells.iter().enumerate() {
                        let v = c.trim_matches([' ', '\t']);
                        if let Some(x) = net::swift_double(v) {
                            out.insert((monday + chrono::Duration::days(k as i64)).format("%Y-%m-%d").to_string(), x);
                        }
                    }
                }
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn lit(s: &[char], i: usize, l: &str) -> Option<usize> {
    let n = l.chars().count();
    (i + n <= s.len() && s[i..i + n].iter().copied().eq(l.chars())).then_some(i + n)
}

/// The pattern `(\d{4} \w{3}-\s?\d+) to[^<]*</td>((?:\s*<td class='B3'>[^<]*</td>){5})` matched at `i`: the label,
/// the five cells' text and where the match ends.
fn row_at(s: &[char], i: usize) -> Option<(String, Vec<String>, usize)> {
    let mut j = i;
    for _ in 0..4 {
        s.get(j).filter(|c| c.is_ascii_digit())?;
        j += 1;
    }
    j = lit(s, j, " ")?;
    for _ in 0..3 {
        s.get(j).filter(|c| is_word(**c))?;
        j += 1;
    }
    j = lit(s, j, "-")?;
    if s.get(j).is_some_and(|c| c.is_whitespace()) && s.get(j + 1).is_some_and(|c| c.is_ascii_digit()) {
        j += 1;
    }
    let d0 = j;
    while s.get(j).is_some_and(|c| c.is_ascii_digit()) {
        j += 1;
    }
    if j == d0 {
        return None;
    }
    let label: String = s[i..j].iter().collect();
    j = lit(s, j, " to")?;
    while s.get(j).is_some_and(|c| *c != '<') {
        j += 1;
    }
    j = lit(s, j, "</td>")?;
    let mut cells = Vec::new();
    for _ in 0..5 {
        while s.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        j = lit(s, j, "<td class='B3'>")?;
        let c0 = j;
        while s.get(j).is_some_and(|c| *c != '<') {
            j += 1;
        }
        cells.push(s[c0..j].iter().collect());
        j = lit(s, j, "</td>")?;
    }
    Some((label, cells, j))
}

/// "2020 Apr-20" (DateFormatter "yyyy MMM-d").
fn monday(label: &str) -> Option<NaiveDate> {
    let (y, rest) = label.split_once(' ')?;
    let (m, d) = rest.split_once('-')?;
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let month = MONTHS.iter().position(|x| x.eq_ignore_ascii_case(m))? as u32 + 1;
    if d.is_empty() || d.len() > 2 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    NaiveDate::from_ymd_opt(y.parse().ok()?, month, d.parse().ok()?)
}

/// The second month's settlements: memory or the cache file if under a day old, else EIA (falling back on what's kept).
fn contract2() -> Arc<HashMap<String, f64>> {
    static KEPT: Memo<(), Arc<HashMap<String, f64>>> = Memo::new(1);
    let bad = || DataError::BadResponse("No settlements from EIA".into());
    KEPT.get_if((), |_, age| age < 86_400.0, || {
        let (b, at) = cache::fetched(net::cache_dir().map(|d| d.join("eia-rclc2.json")), 86_400.0, || {
            let m = parse_page(&net::get("https://www.eia.gov/dnav/pet/hist/RCLC2D.htm", &[("User-Agent", "Mozilla/5.0 (Macintosh)")], 20)?);
            serde_json::to_vec(&m).ok().filter(|_| m.len() > 1000).ok_or_else(bad)
        })?;
        Ok((Arc::new(serde_json::from_slice(&b).map_err(|_| bad())?), at))
    })
    .unwrap_or_else(|_| KEPT.peek(&()).map(|k| k.0).unwrap_or_default())
}

/// CL=F's daily bars with the dislocated expiry days replaced.
pub fn fix(bars: &[Bar]) -> Vec<Bar> {
    fix_with(bars, &contract2())
}
