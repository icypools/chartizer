//! The bar-data check (Validate.swift's DataValidation, `CHARTIZER_VALIDATE=1`): for each feed and timeframe, the bar
//! count and span, the typical spacing against the expected one, flat bars (open = high = low = close), candles whose
//! high / low don't contain open and close, duplicate or out-of-order times, spikes (one bar far off whose neighbours
//! agree), and the largest jump in robust standard deviations of the bar-to-bar change (a seam between sources shows
//! up there). The apps fetch; this checks and prints the table.

use crate::ta::{max2, min2};
use crate::{Bar, Interval};
use chrono::{TimeZone, Utc};

/// The feeds and timeframes the check runs over.
pub const SYMBOLS: [(&str, &str); 20] = [
    ("Yahoo stock", "AAPL"),
    ("Yahoo ETF", "SPY"),
    ("Yahoo index", "^GSPC"),
    ("Yahoo futures", "ES1!"),
    ("Yahoo FX", "EURUSD"),
    ("Yahoo Tokyo", "7203.T"),
    ("Yahoo Taiwan", "2330.TW"),
    ("Rolled crude", "USOIL"),
    ("CNBC bond", "US10Y"),
    ("FRED daily", "FRED:SOFR"),
    ("FRED monthly", "FRED:CPIAUCSL"),
    ("Coinbase", "COINBASE:BTCUSD"),
    ("Kraken", "KRAKEN:ETHUSD"),
    ("Binance", "BINANCE:SOLUSDT"),
    ("OKX", "OKX:OKBUSDT"),
    ("Deribit DVOL", "DERIBIT:DVOL"),
    ("CMC total", "CRYPTOCAP:TOTAL"),
    ("CMC dominance", "CRYPTOCAP:BTC.D"),
    ("DefiLlama", "CRYPTOCAP:USDT"),
    ("Formula", "NVDA/AMD"),
];

pub const INTERVALS: [Interval; 9] =
    [Interval::M1, Interval::M5, Interval::M15, Interval::H1, Interval::H4, Interval::D1, Interval::W1, Interval::Mo1, Interval::Mo3];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub feed: String,
    pub symbol: String,
    pub interval: Option<Interval>,
    pub n: usize,
    pub span: String,
    pub spacing: String,
    pub flat: f64,
    pub bad: usize,
    pub order: usize,
    pub jump: f64,
    pub jump_at: String,
    pub spikes: Vec<String>,
    pub error: Option<String>,
}

impl Row {
    pub fn new(feed: &str, symbol: &str, interval: Interval) -> Row {
        Row { feed: feed.into(), symbol: symbol.into(), interval: Some(interval), ..Default::default() }
    }

    /// Step series published once a day (rates, stablecoin supply): flat bars and one-day jumps are real.
    pub fn close_only_by_design(&self) -> bool {
        self.symbol.starts_with("FRED:") || self.symbol == "CRYPTOCAP:USDT"
    }

    pub fn problems(&self) -> Vec<String> {
        if let Some(e) = &self.error {
            return vec![format!("error: {e}")];
        }
        let mut p = vec![];
        if self.n == 0 {
            p.push("no bars".to_string());
        }
        if self.bad > 0 {
            p.push(format!("{} bad candles", self.bad));
        }
        if self.order > 0 {
            p.push(format!("{} dup/out-of-order", self.order));
        }
        if self.flat > 0.5 && !self.close_only_by_design() {
            p.push(format!("{}% flat", (self.flat * 100.0) as i64));
        }
        if !self.spikes.is_empty() && !self.close_only_by_design() {
            let first: Vec<&str> = self.spikes.iter().take(3).map(String::as_str).collect();
            p.push(format!("{} spike(s): {}", self.spikes.len(), first.join(", ")));
        }
        p
    }
}

/// The bar spacing a timeframe should have, in seconds (a month counts 30.4 days).
pub fn expected(iv: Interval) -> f64 {
    if let Some(m) = iv.minutes() {
        return (m * 60) as f64;
    }
    if let Some(d) = iv.days() {
        return d as f64 * 86_400.0;
    }
    if let Some(w) = iv.weeks() {
        return w as f64 * 7.0 * 86_400.0;
    }
    iv.months().unwrap_or(1) as f64 * 30.4 * 86_400.0
}

/// A time as DateFormatter writes it in UTC: "MM-dd HH:mm" intraday, else "yyyy-MM-dd".
fn stamp(t: f64, intraday: bool) -> String {
    let Some(d) = Utc.timestamp_opt(t.floor() as i64, 0).single() else { return String::new() };
    d.format(if intraday { "%m-%d %H:%M" } else { "%Y-%m-%d" }).to_string()
}

/// A bar's time to the minute, in UTC.
pub fn minute(t: f64) -> String {
    Utc.timestamp_opt(t.floor() as i64, 0).single().map_or(String::new(), |d| d.format("%Y-%m-%d %H:%M").to_string())
}

/// Swift's `max(by:)`: the first of the largest.
fn first_max<T: Copy>(v: &[T], less: impl Fn(&T, &T) -> bool) -> Option<T> {
    let mut it = v.iter();
    let mut best = *it.next()?;
    for e in it {
        if less(&best, e) {
            best = *e;
        }
    }
    Some(best)
}

pub fn check(feed: &str, sym: &str, iv: Interval, b: &[Bar]) -> Row {
    let mut r = Row::new(feed, sym, iv);
    r.n = b.len();
    if b.len() <= 1 {
        return r;
    }
    let intraday = iv.is_intraday();
    r.span = format!("{}…{}", stamp(b[0].time, intraday), stamp(b[b.len() - 1].time, intraday));
    let mut gaps: Vec<f64> = vec![];
    for i in 1..b.len() {
        let g = b[i].time - b[i - 1].time;
        if g <= 0.0 {
            r.order += 1;
        } else {
            gaps.push(g);
        }
    }
    gaps.sort_by(f64::total_cmp);
    // Typical spacing: the lower quartile, so overnight and weekend gaps don't count.
    let med = if gaps.is_empty() { 0.0 } else { gaps[gaps.len() / 4] };
    r.spacing = format!("{:.2}×", med / expected(iv));
    r.flat = b.iter().filter(|x| x.open == x.high && x.high == x.low && x.low == x.close).count() as f64 / b.len() as f64;
    r.bad = b
        .iter()
        .filter(|x| x.high < max2(x.open, x.close) - 1e-9 * x.high.abs() || x.low > min2(x.open, x.close) + 1e-9 * x.low.abs() || x.low > x.high)
        .count();
    // Largest bar-to-bar change of the close, in standard deviations (robust: median absolute deviation).
    let ch: Vec<(f64, usize)> = (1..b.len()).filter(|i| b[i - 1].close != 0.0).map(|i| (b[i].close / b[i - 1].close - 1.0, i)).collect();
    let mut vals: Vec<f64> = ch.iter().map(|c| c.0).collect();
    vals.sort_by(f64::total_cmp);
    if vals.len() > 10 {
        let mid = vals[vals.len() / 2];
        let mut dev: Vec<f64> = vals.iter().map(|v| (v - mid).abs()).collect();
        dev.sort_by(f64::total_cmp);
        let mad = dev[vals.len() / 2] * 1.4826;
        // A spike: one bar far off (25σ) whose neighbours agree with each other - a bad print, not a market move.
        if mad > 0.0 && b.len() > 2 {
            for i in 1..b.len() - 1 {
                if b[i - 1].close == 0.0 {
                    continue;
                }
                let out = (b[i].close / b[i - 1].close - 1.0).abs();
                let back = (b[i + 1].close / b[i - 1].close - 1.0).abs();
                if out > 25.0 * mad + mid.abs() && back < out * 0.2 {
                    r.spikes.push(stamp(b[i].time, intraday));
                }
            }
        }
        if mad > 0.0 {
            if let Some(top) = first_max(&ch, |a, c| (a.0 - mid).abs() < (c.0 - mid).abs()) {
                r.jump = (top.0 - mid).abs() / mad;
                r.jump_at = stamp(b[top.1].time, intraday);
            }
        }
    }
    r
}

fn pad(s: &str, n: usize) -> String {
    let c = s.chars().count();
    if c >= n {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(n - c))
    }
}

/// The printed table, with the closing count.
pub fn table(rows: &[Row]) -> String {
    let mut out = pad("feed", 15) + &pad("symbol", 18) + &pad("tf", 4) + &pad("bars", 7) + &pad("span", 26) + &pad("spacing", 9);
    out += &(pad("flat", 6) + &pad("max jump", 22) + "problems\n");
    for r in rows {
        let iv = r.interval.map(|i| i.name()).unwrap_or_default();
        let jump = if r.jump > 0.0 { format!("{:.0}σ {}", r.jump, r.jump_at) } else { String::new() };
        let flat = format!("{}%", (r.flat * 100.0).round() as i64);
        out += &(pad(&r.feed, 15) + &pad(&r.symbol, 18) + &pad(iv, 4) + &pad(&r.n.to_string(), 7) + &pad(&r.span, 26));
        out += &(pad(&r.spacing, 9) + &pad(&flat, 6) + &pad(&jump, 22) + &r.problems().join("; ") + "\n");
    }
    let bad = rows.iter().filter(|r| !r.problems().is_empty()).count();
    out += &format!("\n{} checks, {} with problems\n", rows.len(), bad);
    out
}
