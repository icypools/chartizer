//! The chart's axes and crosshair: which prices get a label on the price axis, which bars get a
//! label on the time axis (and at what level: year, month, day or hour), where the crosshair falls and whether it
//! shows a price tag, and where another grid chart's crosshair time falls. The platforms format and draw the texts.

use crate::chart::{Frame, Rect};
use crate::format::nice_step;
use crate::ta::{max2, min2};
use chrono::{Datelike, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

/// Minimum distance between two time-axis labels.
pub const MIN_GAP: f64 = 60.0;

/// The price-axis labels: (value, y). The value is a price, or a percent in percent mode. None in the volume strip
/// at the bottom (the lowest 18% of the plot), none closer than 16 points to the one before, no negative prices.
pub fn price_ticks(f: &Frame) -> Vec<(f64, f64)> {
    let plot = f.plot;
    let o = f.opts;
    let (lv, hv) = (f.label_from_v(f.lo), f.label_from_v(f.hi));
    let step = nice_step((hv - lv).abs() / 9.0);
    let mut p = (min2(lv, hv) / step).ceil() * step;
    let mut last_y = f64::INFINITY;
    let mut out = vec![];
    // A range too narrow for its magnitude (the step lost in rounding) would never end: at most 1000 steps.
    let mut steps = 0;
    while p < max2(lv, hv) && steps < 1000 {
        steps += 1;
        let u = if o.percent {
            if o.log { max2(p / 100.0 + 1.0, 1e-9).ln() } else { p }
        } else if o.log {
            max2(p, 1e-9).ln()
        } else {
            p
        };
        let y = f.y_v(u);
        if (y - last_y).abs() > 16.0 && y > plot.y + 6.0 && y < plot.max_y() - plot.h * 0.18 && (o.percent || p >= 0.0) {
            out.push((p, y));
            last_y = y;
        }
        p += step;
    }
    out
}

/// Where a second price tag `h` tall goes so it stays readable beside one already at `fixed` (the last-price tag):
/// at its own `y` when the two are at least `h` apart, else pushed `h` away from `fixed` on its own side (above when it
/// is higher on screen, below otherwise; the other side when that leaves the plot's `top`..`bottom`).
pub fn clear_tag_y(fixed: Option<f64>, y: f64, h: f64, top: f64, bottom: f64) -> f64 {
    let Some(f) = fixed else { return y };
    if (y - f).abs() >= h {
        return y;
    }
    let (above, below) = (f - h, f + h);
    let fits = |c: f64| c - h / 2.0 >= top && c + h / 2.0 <= bottom;
    let first = if y <= f { above } else { below };
    let second = if y <= f { below } else { above };
    if fits(first) || !fits(second) { first } else { second }
}

/// A time-axis label: the bar, its level (4 year, 3 month, 2 day, 1 hour or minute) and its x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeLabel {
    pub index: usize,
    pub level: u8,
    pub x: f64,
}

fn local(t: f64, tz: Tz) -> chrono::DateTime<Tz> {
    Utc.timestamp_opt(t.floor() as i64, 0).single().unwrap_or_default().with_timezone(&tz)
}

/// The time-axis labels of the bars in view (`n` bars, `time(i)` their times, `plot` spans the plot's width). The finest
/// level whose labels all fit 60 points apart; if none fit (a narrow chart), the coarsest with at least two boundaries
/// in view. Too many months for one label each but a few years: every 2nd, 3rd or 6th month. Labels closer than 60
/// points to the one before, or within 16 of the plot's edges, are left out.
pub fn time_labels(n: usize, time: impl Fn(usize) -> f64, tz: Tz, f: &Frame, plot: Rect) -> Vec<TimeLabel> {
    let lo = f.index(plot.x).max(f.start as i64).max(0) as usize;
    let hi = ((f.index(plot.max_x()) + 1).min(f.end as i64).min(n as i64)).max(lo as i64) as usize;
    if lo >= hi {
        return vec![];
    }
    // Local dates of the bars in view and the one before.
    let first = lo.saturating_sub(1);
    let dates: Vec<_> = (first..hi).map(|i| local(time(i), tz)).collect();
    let level = |i: usize| -> u8 {
        if i == 0 {
            return 4;
        }
        let (a, b) = (&dates[i - 1 - first], &dates[i - first]);
        if a.year() != b.year() {
            4
        } else if a.month() != b.month() {
            3
        } else if a.ordinal() != b.ordinal() {
            2
        } else if a.hour() != b.hour() {
            1
        } else {
            0
        }
    };
    let levels: Vec<u8> = (lo..hi).map(level).collect();
    let mut counts = [0usize; 5];
    for l in &levels {
        for c in counts.iter_mut().take(*l as usize + 1) {
            *c += 1;
        }
    }
    let mut chosen: Option<u8> = None;
    for l in 0..=4u8 {
        let n = counts[l as usize];
        if n > 0 && plot.w / n as f64 >= MIN_GAP {
            chosen = Some(l);
            break;
        }
    }
    let mut shown = chosen.unwrap_or_else(|| (2..=4u8).rev().find(|l| counts[*l as usize] >= 2).unwrap_or(2));
    // A narrow intraday chart of a day or two (a phone's 15m chart): fewer than two day boundaries in view (one label
    // at most) and the hours too many for a label each. Every 2nd, 3rd, 4th, 6th or 12th hour too, so the axis keeps
    // its times.
    // Counted where a label can go (not within 16 points of the plot's edges, where it is left out below); the
    // series' first bar counts as a year boundary but is no day change.
    let placeable = |i: usize| f.x(i as f64) > plot.x + 16.0 && f.x(i as f64) < plot.max_x() - 16.0;
    let days = (lo..hi).zip(&levels).filter(|(i, l)| **l >= 2 && *i > 0 && placeable(*i)).count();
    let mut hour_step = 1;
    if shown >= 2 && days < 2 && counts[1] >= 2 {
        shown = 1;
        hour_step = [2u32, 3, 4, 6, 12].into_iter().find(|s| plot.w / (counts[1] as f64 / *s as f64) >= MIN_GAP).unwrap_or(12);
    }
    let mut month_step = 1;
    if shown == 4 {
        let months = counts[3];
        if let Some(step) = [2u32, 3, 6].into_iter().find(|s| plot.w / (months as f64 / *s as f64) >= MIN_GAP) {
            if months >= 2 {
                shown = 3;
                month_step = step;
            }
        }
    }
    let mut out = vec![];
    let mut last_x = -f64::INFINITY;
    for (k, i) in (lo..hi).enumerate() {
        let l = levels[k];
        if l < shown {
            continue;
        }
        if l == 3 && month_step > 1 && (dates[i - first].month() - 1) % month_step != 0 {
            continue;
        }
        if l == 1 && hour_step > 1 && dates[i - first].hour() % hour_step != 0 {
            continue;
        }
        let x = f.x(i as f64);
        if x - last_x < MIN_GAP || x <= plot.x + 16.0 || x >= plot.max_x() - 16.0 {
            continue;
        }
        out.push(TimeLabel { index: i, level: l, x });
        last_x = x;
    }
    out
}

/// The crosshair at (hx, hy): the bar under it (`n` bars), its x, and the price under it when the tag shows (over the
/// price plot, above the bottom zone: the volume bars or the event bubbles). None outside `full` (the plot and the
/// indicator panes). Rects are half-open, as Core Graphics' `contains`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cross {
    pub index: usize,
    pub x: f64,
    /// The horizontal line: the point is over the price plot.
    pub in_plot: bool,
    pub price: Option<f64>,
}

fn inside(r: Rect, x: f64, y: f64) -> bool {
    x >= r.x && x < r.max_x() && y >= r.y && y < r.max_y()
}

pub fn crosshair(f: &Frame, full: Rect, hx: f64, hy: f64, n: usize, bottom_zone: f64) -> Option<Cross> {
    if n == 0 || !inside(full, hx, hy) {
        return None;
    }
    let plot = f.plot;
    let index = f.index(hx).clamp(0, n as i64 - 1) as usize;
    let in_plot = inside(plot, hx, hy);
    let price = (in_plot && hy < plot.max_y() - bottom_zone).then(|| f.price_at(hy));
    Some(Cross { index, x: f.x(index as f64), in_plot, price })
}

/// The last bar at or before `t` (none before the first bar): where another chart's crosshair time falls.
/// `n` bars, `time(i)` their times (ascending).
pub fn sync_index(n: usize, time: impl Fn(usize) -> f64, t: f64) -> Option<usize> {
    if n == 0 || t < time(0) {
        return None;
    }
    // The first bar after t, by bisection.
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if time(mid) <= t {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Some(lo - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::ChartOptions;

    fn frame(start: usize, end: usize) -> Frame {
        let plot = Rect { x: 0.0, y: 0.0, w: 600.0, h: 400.0 };
        Frame {
            start,
            end,
            last_index: end as f64 - 1.0,
            per_bar: 600.0 / (end - start) as f64,
            lo: 90.0,
            hi: 110.0,
            plot,
            opts: ChartOptions::default(),
            base: 100.0,
        }
    }

    #[test]
    fn axes() {
        let f = frame(0, 100);
        let ticks = price_ticks(&f);
        assert!(ticks.iter().all(|(p, y)| *p >= 90.0 && *p < 110.0 && *y > 6.0 && *y < 400.0 - 72.0));
        assert_eq!(ticks.first().map(|t| t.0), Some(94.0));
        // Daily bars across a year boundary (UTC): 2024-12-02 onwards.
        let times: Vec<f64> = (0..100).map(|i| 1_733_097_600.0 + i as f64 * 86_400.0).collect();
        let labels = time_labels(100, |i| times[i], Tz::UTC, &f, f.plot);
        assert!(labels.iter().any(|l| l.level == 4));
        assert!(labels.windows(2).all(|w| w[1].x - w[0].x >= MIN_GAP));
        let c = crosshair(&f, f.plot, 300.0, 100.0, 100, 72.0).unwrap();
        assert_eq!((c.index, c.in_plot), (50, true));
        assert!(c.price.is_some());
        assert_eq!(crosshair(&f, f.plot, 300.0, 390.0, 100, 72.0).unwrap().price, None);
        assert_eq!(crosshair(&f, f.plot, 600.0, 100.0, 100, 72.0), None);
        assert_eq!(sync_index(100, |i| times[i], times[3] + 5.0), Some(3));
        assert_eq!(sync_index(100, |i| times[i], times[0] - 1.0), None);
    }

    #[test]
    fn second_tag_keeps_clear() {
        // Far apart: where it is.
        assert_eq!(clear_tag_y(Some(200.0), 100.0, 20.0, 0.0, 400.0), 100.0);
        assert_eq!(clear_tag_y(None, 100.0, 20.0, 0.0, 400.0), 100.0);
        // Close: a full tag height above or below, on its own side.
        assert_eq!(clear_tag_y(Some(200.0), 195.0, 20.0, 0.0, 400.0), 180.0);
        assert_eq!(clear_tag_y(Some(200.0), 205.0, 20.0, 0.0, 400.0), 220.0);
        assert_eq!(clear_tag_y(Some(200.0), 200.0, 20.0, 0.0, 400.0), 180.0);
        // No room above at the top of the plot: below.
        assert_eq!(clear_tag_y(Some(12.0), 10.0, 20.0, 0.0, 400.0), 32.0);
    }
}
