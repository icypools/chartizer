//! Bar series utilities: cleaning, resampling, aggregation.

use crate::model::Interval;
use crate::ta::{max2, min2, max_of, min_of};
use crate::Bar;
use chrono::{Datelike, TimeZone, Utc};
use chrono_tz::Tz;

/// Bars from a series of snapshots (a value at each time, no ranges): each sample becomes a bar that opens at the
/// previous sample and closes at its own.
pub fn candles_from_samples(pts: &[(f64, f64)]) -> Vec<Bar> {
    let mut out = Vec::with_capacity(pts.len());
    let mut prev: Option<f64> = None;
    for &(t, v) in pts {
        if !v.is_finite() {
            continue;
        }
        let o = prev.unwrap_or(v);
        out.push(Bar { time: t, open: o, high: max2(o, v), low: min2(o, v), close: v, volume: 0.0 });
        prev = Some(v);
    }
    out
}

/// Every `size` bars make one.
pub fn aggregate(bars: &[Bar], size: usize) -> Vec<Bar> {
    if size <= 1 {
        return bars.to_vec();
    }
    bars.chunks(size)
        .map(|c| Bar {
            time: c[0].time,
            open: c[0].open,
            high: max_of(&c.iter().map(|b| b.high).collect::<Vec<_>>()),
            low: min_of(&c.iter().map(|b| b.low).collect::<Vec<_>>()),
            close: c[c.len() - 1].close,
            volume: c.iter().fold(0.0, |a, b| a + b.volume),
        })
        .collect()
}

fn local(t: f64, tz: Tz) -> chrono::DateTime<Tz> {
    let secs = t.floor() as i64;
    Utc.timestamp_opt(secs, ((t - t.floor()) * 1e9) as u32).unwrap().with_timezone(&tz)
}

fn start_of_day(t: f64, tz: Tz) -> f64 {
    let d = local(t, tz).date_naive();
    crate::model::day_start(d, &tz) as f64
}

/// The start of the intraday period `t` falls in, on the clock of `tz`: periods of `mins` minutes counted from local
/// midnight (1h: 09:00, 10:00; 4h: 08:00, 12:00; 15m: :00, :15, :30, :45), whatever minute the source's bars or a
/// trade carry. Every built-in sub-day timeframe divides a day, so the same wall-clock times come round each day; one of the
/// person's own that doesn't (7m, 5h) keeps one unbroken grid, whose times shift from day to day. The period the clocks
/// change in starts where it did before the change, or, when an hour comes twice, anew after its full length.
pub fn period_start(t: f64, mins: i64, tz: Tz) -> f64 {
    use chrono::Offset;
    let step = (mins.max(1) * 60) as f64;
    let offset = |t: f64| local(t, tz).offset().fix().local_minus_utc() as f64;
    let off = offset(t);
    let on_clock = ((t + off) / step).floor() * step;
    let before = offset(on_clock - off);
    if before == off {
        return on_clock - off;
    }
    let start = min2(on_clock - before, t);
    start + ((t - start) / step).floor() * step
}

/// Groups bars into this timeframe's buckets. Intraday buckets are clock-aligned (`period_start`) and each bar is
/// stamped at its period's start. Safe to apply to bars already at the target size.
pub fn resample(bars: &[Bar], interval: Interval, tz: Tz) -> Vec<Bar> {
    if bars.len() <= 1 {
        return bars.to_vec();
    }
    if let Some(mins) = interval.minutes() {
        let mut out: Vec<Bar> = Vec::with_capacity(bars.len());
        for b in bars {
            let start = period_start(b.time, mins, tz);
            match out.last_mut() {
                Some(l) if l.time == start => {
                    l.high = max2(l.high, b.high);
                    l.low = min2(l.low, b.low);
                    l.close = b.close;
                    l.volume += b.volume;
                }
                _ => out.push(Bar { time: start, ..*b }),
            }
        }
        return out;
    }
    let key = |t: f64| -> i64 {
        if interval.weeks().is_some() {
            let d = local(t, tz).date_naive();
            let monday = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
            return crate::model::day_start(monday, &tz);
        }
        if interval.days().is_some() {
            return start_of_day(t, tz) as i64;
        }
        let d = local(t, tz);
        d.year() as i64 * 100 + ((d.month() - 1) / interval.months().unwrap_or(1)) as i64
    };
    let mut out = Vec::with_capacity(bars.len());
    let mut chunk: Vec<Bar> = vec![];
    let mut current = i64::MIN;
    let every = interval.days().or(interval.weeks()).unwrap_or(1);
    let (mut last_base, mut ordinal) = (i64::MIN, -1i64);
    for b in bars {
        let mut k = key(b.time);
        if every > 1 {
            if k != last_base {
                last_base = k;
                ordinal += 1;
            }
            k = ordinal / every;
        }
        if k != current && !chunk.is_empty() {
            out.extend(aggregate(&chunk, chunk.len()));
            chunk.clear();
        }
        current = k;
        chunk.push(*b);
    }
    if !chunk.is_empty() {
        out.extend(aggregate(&chunk, chunk.len()));
    }
    out
}

/// Every leaf series passes through here: times in order without duplicates (the latest copy kept), candles whose
/// high and low contain open and close, optionally snapshot feeds turned into candles and stray zero-volume prints
/// pulled back into line.
pub fn clean(input: &[Bar], despike: bool, snapshots: bool) -> Vec<Bar> {
    let mut b: Vec<Bar> =
        input.iter().filter(|x| x.open.is_finite() && x.high.is_finite() && x.low.is_finite() && x.close.is_finite()).copied().collect();
    if b.windows(2).any(|w| w[0].time >= w[1].time) {
        b.sort_by(|x, y| x.time.partial_cmp(&y.time).unwrap());
        let mut seen = std::collections::HashSet::new();
        let mut kept: Vec<Bar> = b.iter().rev().filter(|x| seen.insert(x.time.to_bits())).copied().collect();
        kept.reverse();
        b = kept;
    }
    if snapshots && b.len() > 20 {
        let flat = b.iter().filter(|x| x.open == x.high && x.high == x.low && x.low == x.close).count();
        if flat as f64 / b.len() as f64 > 0.8 {
            b = candles_from_samples(&b.iter().map(|x| (x.time, x.close)).collect::<Vec<_>>());
        }
    }
    if despike && b.len() > 20 {
        let mut moves: Vec<f64> = b.windows(2).map(|w| (w[1].close - w[0].close).abs()).filter(|m| *m > 0.0).collect();
        moves.sort_by(|a, c| a.partial_cmp(c).unwrap());
        let s = if moves.is_empty() { 0.0 } else { moves[moves.len() / 2] };
        if s > 0.0 {
            for i in 1..b.len() - 1 {
                if b[i].volume != 0.0 {
                    continue;
                }
                let x = b[i];
                let (prev, next, next_close) = (b[i - 1].close, b[i + 1].open, b[i + 1].close);
                let (mut c, mut o) = (x.close, x.open);
                let jump_c = (c - prev).abs();
                if jump_c > 20.0 * s {
                    if (next - prev).abs() < max2(5.0 * s, jump_c / 4.0) {
                        c = next;
                    } else if (next_close - prev).abs() < max2(5.0 * s, jump_c / 4.0) {
                        c = prev;
                    }
                }
                let jump_o = (o - prev).abs();
                if jump_o > 20.0 * s
                    && ((c - prev).abs() < max2(5.0 * s, jump_o / 4.0) || (next_close - prev).abs() < max2(5.0 * s, jump_o / 4.0))
                {
                    o = prev;
                }
                let (top, bottom) = (max2(o, c), min2(o, c));
                let h = if x.high - top > 20.0 * s { top } else { x.high };
                let l = if bottom - x.low > 20.0 * s { bottom } else { x.low };
                if o != x.open || c != x.close || h != x.high || l != x.low {
                    b[i] = Bar { time: x.time, open: o, high: h, low: l, close: c, volume: x.volume };
                }
            }
        }
    }
    b.into_iter()
        .map(|x| {
            let h = max2(max2(x.high, x.open), x.close);
            let l = min2(min2(x.low, x.open), x.close);
            if h == x.high && l == x.low { x } else { Bar { high: h, low: l, ..x } }
        })
        .collect()
}
