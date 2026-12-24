//! Volume profiles: volume traded at each price over a stretch of time. Each bar's volume is
//! spread evenly over its high–low range, split up / down by its candle.

use crate::calendar::period_start;
use crate::model::Interval;
use crate::ta::{max2, min2, max_of, min_of};
use crate::Bar;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub up: f64,
    pub down: f64,
}

impl Row {
    pub fn total(&self) -> f64 {
        self.up + self.down
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// [start, end), seconds since 1970.
    pub start: f64,
    pub end: f64,
    /// Row k covers lo + k·step ..< lo + (k+1)·step.
    pub lo: f64,
    pub step: f64,
    pub rows: Vec<Row>,
    pub poc: usize,
    /// Value area row range (inclusive).
    pub va_low: usize,
    pub va_high: usize,
}

impl Profile {
    pub fn price(&self, row: f64) -> f64 {
        self.lo + row * self.step
    }
    pub fn poc_price(&self) -> f64 {
        self.price(self.poc as f64 + 0.5)
    }
    pub fn vah(&self) -> f64 {
        self.price((self.va_high + 1) as f64)
    }
    pub fn val(&self) -> f64 {
        self.price(self.va_low as f64)
    }
    pub fn total(&self) -> f64 {
        self.rows.iter().fold(0.0, |a, r| a + r.total())
    }
    pub fn high(&self) -> f64 {
        self.lo + self.rows.len() as f64 * self.step
    }
}

/// "D", "W", "M", "Q", "H", "Y", or the timeframe ("4h"): pDH is the previous day's high.
pub fn level_name(iv: Interval) -> &'static str {
    match iv {
        Interval::D1 => "D",
        Interval::W1 => "W",
        Interval::Mo1 => "M",
        Interval::Mo3 => "Q",
        Interval::Mo6 => "H",
        Interval::Mo12 => "Y",
        _ => iv.name(),
    }
}

/// One profile from the bars between `from` and `to` (None: every bar).
pub fn build(bars: &[Bar], rows: i64, value_area: f64, from: Option<f64>, to: Option<f64>) -> Option<Profile> {
    let bs: Vec<&Bar> = bars
        .iter()
        .filter(|b| from.map_or(true, |f| b.time >= f) && to.map_or(true, |t| b.time < t) && b.volume > 0.0)
        .collect();
    if bs.is_empty() {
        return None;
    }
    let lo = min_of(&bs.iter().map(|b| b.low).collect::<Vec<_>>());
    let hi = max_of(&bs.iter().map(|b| b.high).collect::<Vec<_>>());
    if !(hi > lo) || rows <= 0 {
        return None;
    }
    let n = rows as usize;
    let step = (hi - lo) / n as f64;
    let mut rs = vec![Row { up: 0.0, down: 0.0 }; n];
    let clamp_row = |x: f64| -> usize { (x as i64).clamp(0, n as i64 - 1) as usize };
    for b in &bs {
        let up = b.close >= b.open;
        let r0 = clamp_row((b.low - lo) / step);
        let r1 = clamp_row((b.high - lo) / step);
        let span = max2(b.high - b.low, step * 1e-9);
        for k in r0..=r1 {
            let a = max2(b.low, lo + k as f64 * step);
            let z = min2(b.high, lo + (k + 1) as f64 * step);
            let part = if r0 == r1 { 1.0 } else { max2(0.0, z - a) / span };
            if up {
                rs[k].up += b.volume * part;
            } else {
                rs[k].down += b.volume * part;
            }
        }
    }
    // Swift's max(by:): the first of equal rows.
    let mut poc = 0;
    for k in 1..n {
        if rs[poc].total() < rs[k].total() {
            poc = k;
        }
    }
    // Value area: grow from the POC towards the heavier neighbour until it holds `value_area` of the volume.
    let total = rs.iter().fold(0.0, |a, r| a + r.total());
    let target = total * min2(max2(value_area, 1.0), 100.0) / 100.0;
    let (mut a, mut z, mut sum) = (poc, poc, rs[poc].total());
    while sum < target && (a > 0 || z < n - 1) {
        let below = if a > 0 { rs[a - 1].total() } else { -1.0 };
        let above = if z < n - 1 { rs[z + 1].total() } else { -1.0 };
        if above >= below {
            z += 1;
            sum += rs[z].total();
        } else {
            a -= 1;
            sum += rs[a].total();
        }
    }
    let start = bs[0].time;
    let end = to.unwrap_or(bs[bs.len() - 1].time + 1.0);
    Some(Profile { start: from.unwrap_or(start), end, lo, step, rows: rs, poc, va_low: a, va_high: z })
}

/// The period a profile covers by default on a chart of `iv`: the next timeframe up.
pub fn default_period(iv: Interval) -> Interval {
    if iv.is_intraday() {
        Interval::D1
    } else if iv.days().is_some() {
        Interval::W1
    } else if iv.weeks().is_some() {
        Interval::Mo1
    } else if iv == Interval::Mo1 {
        Interval::Mo3
    } else {
        Interval::Mo12
    }
}

/// Timeframes a fixed profile can use.
pub const PERIODS: &[Interval] = &[
    Interval::M15, Interval::M30, Interval::H1, Interval::H4, Interval::D1, Interval::W1, Interval::Mo1, Interval::Mo3,
    Interval::Mo6, Interval::Mo12,
];

/// Approximate length of a timeframe, in minutes of trading.
pub fn span(p: Interval) -> f64 {
    if let Some(m) = p.minutes() {
        m as f64
    } else if let Some(d) = p.days() {
        d as f64 * 390.0
    } else if let Some(w) = p.weeks() {
        w as f64 * 5.0 * 390.0
    } else {
        p.months().unwrap_or(1) as f64 * 21.0 * 390.0
    }
}

/// The resolution to load for profiles of `period` on a chart of `chart` (None: the chart's bars are fine enough).
pub fn source(period: Interval, chart: Interval) -> Option<Interval> {
    let want = max2(span(period), span(chart)) / 25.0;
    let ladder = [Interval::M1, Interval::M5, Interval::M15, Interval::H1, Interval::D1];
    let pick = ladder.iter().rev().find(|i| span(**i) <= max2(want, 1.0)).copied().unwrap_or(ladder[0]);
    if span(pick) < span(chart) { Some(pick) } else { None }
}

/// First index with time ≥ t.
fn lower_bound(b: &[Bar], t: f64) -> usize {
    let (mut lo, mut hi) = (0, b.len());
    while lo < hi {
        let m = (lo + hi) / 2;
        if b[m].time < t {
            lo = m + 1;
        } else {
            hi = m;
        }
    }
    lo
}

/// One profile per period across the chart's bars. `fine`: finer bars, used for every period they fully cover. A period
/// shorter than the chart's timeframe gives one profile per chart bar.
pub fn fixed(chart: &[Bar], fine: Option<&[Bar]>, chart_interval: Interval, period: Interval, rows: i64, value_area: f64, tz: chrono_tz::Tz) -> Vec<Profile> {
    if chart.is_empty() {
        return vec![];
    }
    let p = if span(period) < span(chart_interval) { chart_interval } else { period };
    let fine_start = fine.and_then(|f| f.first()).map(|b| b.time).unwrap_or(f64::INFINITY);
    let mut out = vec![];
    let mut i = 0;
    while i < chart.len() {
        let s = period_start(chart[i].time, p, tz);
        let mut j = i;
        while j + 1 < chart.len() && period_start(chart[j + 1].time, p, tz) == s {
            j += 1;
        }
        let end = if j + 1 < chart.len() { chart[j + 1].time } else { chart[j].time + span(chart_interval) * 60.0 };
        let mut prof = None;
        if let Some(f) = fine {
            if chart[i].time >= fine_start {
                let (a, z) = (lower_bound(f, chart[i].time), lower_bound(f, end));
                prof = build(&f[a..z.max(a)], rows, value_area, Some(chart[i].time), Some(end));
            }
        }
        if prof.is_none() && span(chart_interval) < span(p) {
            prof = build(&chart[i..=j], rows, value_area, Some(chart[i].time), Some(end));
        }
        if let Some(pr) = prof {
            out.push(pr);
        }
        i = j + 1;
    }
    out
}
