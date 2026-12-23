//! Bar series utilities: cleaning, resampling, aggregation.

use crate::model::Interval;
use crate::ta::{max2, min2, max_of, min_of};
use crate::Bar;
use crate::timezones::at;
use chrono::{Datelike, TimeZone};
use chrono_tz::Tz;
use std::collections::{BTreeMap, HashMap, HashSet};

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

fn start_of_day(t: f64, tz: Tz) -> f64 {
    let d = at(t, tz).date_naive();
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
    let offset = |t: f64| at(t, tz).offset().fix().local_minus_utc() as f64;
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
            return week_start(t, tz);
        }
        if interval.days().is_some() {
            return start_of_day(t, tz) as i64;
        }
        let d = at(t, tz);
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

/// Midnight of the Monday of `t`'s week.
pub fn week_start(t: f64, tz: Tz) -> i64 {
    let d = at(t, tz).date_naive();
    crate::model::day_start(d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64), &tz)
}

/// The local clock of `tz` at `t`, in seconds: whole days of it are dates.
fn local(t: f64, tz: Tz) -> f64 {
    use chrono::Offset;
    t + at(t, tz).offset().fix().local_minus_utc() as f64
}

/// The date (days since 1970) a daily bar stands for, whatever hour its source stamps it with; a futures day may be
/// stamped the evening before.
fn day_of(b: &Bar, tz: Tz) -> i64 {
    ((local(b.time, tz) + 6.0 * 3600.0) / 86_400.0).floor() as i64
}

/// 0 is Monday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// Whether a date (days since 1970) is a Saturday or a Sunday.
pub fn is_weekend(day: i64) -> bool {
    weekday(day) > 4
}

/// The weekdays `days` have bars on (Monday to Friday while there are too few to tell).
fn trading_weekdays(days: &[i64]) -> HashSet<i64> {
    days.iter().map(|d| weekday(*d)).chain((0..5).filter(|_| days.len() < 10)).collect()
}

/// `finer` bars grouped into days that start `turn` hours before midnight.
fn into_days(finer: &[(f64, Bar)], turn: i64) -> BTreeMap<i64, Bar> {
    let mut out: BTreeMap<i64, Bar> = Default::default();
    for (local, b) in finer {
        out.entry(((local + turn as f64 * 3600.0) / 86_400.0).floor() as i64)
            .and_modify(|d| *d = Bar { high: max2(d.high, b.high), low: min2(d.low, b.low), close: b.close, volume: d.volume + b.volume, ..*d })
            .or_insert(*b);
    }
    out
}

/// How many hours before midnight a source's day starts (0 for a stock exchange, 6 for US futures): the turn at which
/// its own `finer` bars, grouped by day, give the highs and lows of the `days` it has, and no days it doesn't have.
pub fn day_turn(days: &[Bar], finer: &[Bar], tz: Tz) -> i64 {
    let known: HashMap<i64, &Bar> = days.iter().rev().take(40).map(|b| (day_of(b, tz), b)).collect();
    let finer: Vec<(f64, Bar)> = finer.iter().map(|b| (local(b.time, tz), *b)).collect();
    let same = |a: f64, b: f64| (a - b).abs() <= b.abs() * 1e-4;
    let score = |turn: &i64| -> i64 {
        // (The first group may lack its morning.)
        let by_day = into_days(&finer, *turn);
        by_day.iter().skip(1).map(|(d, b)| known.get(d).map_or(-1, |k| same(b.high, k.high) as i64 + same(b.low, k.low) as i64)).sum()
    };
    // (Of several that fit alike, the first.)
    (0..24).rev().max_by_key(score).unwrap_or(0)
}

/// `days` with every day built in that they lack and their source's `finer` bars have: a day the source sends empty, or
/// the one under way that it only adds once it is over. Only on weekdays the days themselves fall on, never before the
/// second day of `finer` (the first may lack its morning), only beside a day both agree on (a future's finer bars are
/// all of the new contract while its days before the roll are the old one's), and stamped at the days' own hour.
pub fn complete_days(days: &[Bar], finer: &[Bar], tz: Tz) -> Vec<Bar> {
    let Some(last) = days.last() else { return vec![] };
    let have: BTreeMap<i64, &Bar> = days.iter().rev().take(400).map(|b| (day_of(b, tz), b)).collect();
    let open = trading_weekdays(&have.keys().rev().take(40).copied().collect::<Vec<_>>());
    let locals: Vec<(f64, Bar)> = finer.iter().map(|b| (local(b.time, tz), *b)).collect();
    // From a day's start to its bar's time, by the clock.
    let hour = local(last.time, tz) - day_of(last, tz) as f64 * 86_400.0;
    let mut out = days.to_vec();
    let built = into_days(&locals, day_turn(days, finer, tz));
    let near = |a: f64, b: f64| (a - b).abs() <= b.abs() * 2e-3;
    let agrees = |d: Option<(&i64, &Bar)>| d.is_some_and(|(d, b)| have.get(d).is_some_and(|k| near(b.high, k.high) || near(b.low, k.low) || near(b.close, k.close)));
    for (day, b) in built.iter().skip(1).filter(|(d, _)| !have.contains_key(d) && open.contains(&weekday(**d))) {
        let known = |d: &(&i64, &Bar)| have.contains_key(d.0);
        if !agrees(built.range(..day).rev().find(known)) && !agrees(built.range(day + 1..).find(known)) {
            continue;
        }
        let clock = chrono::DateTime::from_timestamp(day * 86_400 + hour as i64, 0).unwrap_or_default().naive_utc();
        if let Some(t) = tz.from_local_datetime(&clock).earliest() {
            out.push(Bar { time: t.timestamp() as f64, ..*b });
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// The weekdays from the first of the last `back` days to `until` (days since 1970, `until` not included) that `days`
/// have no bar for, on the weekdays they otherwise fall on.
pub fn missing_days(days: &[Bar], tz: Tz, back: i64, until: i64) -> Vec<i64> {
    let have: Vec<i64> = days[days.len().saturating_sub(60)..].iter().map(|b| day_of(b, tz)).collect();
    let open = trading_weekdays(&have);
    let Some(first) = have.iter().min() else { return vec![] };
    ((until - back).max(*first)..until).filter(|d| !have.contains(d) && open.contains(&weekday(*d))).collect()
}

/// Bars dated on a weekend put where they were traded: Saturday's are Friday's trades after its source's day ended,
/// Sunday's come before Monday's.
pub fn weekends_folded(days: &[Bar], tz: Tz) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::with_capacity(days.len());
    let mut sunday: Option<Bar> = None;
    let join = |a: &Bar, b: &Bar, time: f64| Bar { time, open: a.open, high: max2(a.high, b.high), low: min2(a.low, b.low), close: b.close, volume: a.volume + b.volume };
    for b in days {
        match (weekday(day_of(b, tz)), out.last_mut()) {
            (5, Some(l)) => *l = join(l, b, l.time),
            (6, _) => sunday = Some(*b),
            _ => out.push(sunday.take().map_or(*b, |s| join(&s, b, b.time))),
        }
    }
    out
}

/// The date (days since 1970) on the clock of `tz` at `t`.
pub fn date_of(t: f64, tz: Tz) -> i64 {
    (local(t, tz) / 86_400.0).floor() as i64
}

/// Every leaf series passes through here: times in order without duplicates (the latest copy kept), candles whose
/// high and low contain open and close, optionally snapshot feeds turned into candles and stray zero-volume prints
/// pulled back into line.
pub fn clean(input: &[Bar], despike: bool, snapshots: bool) -> Vec<Bar> {
    let mut b: Vec<Bar> =
        input.iter().filter(|x| x.open.is_finite() && x.high.is_finite() && x.low.is_finite() && x.close.is_finite()).copied().collect();
    if b.windows(2).any(|w| w[0].time >= w[1].time) {
        b.sort_by(|x, y| x.time.total_cmp(&y.time));
        let mut seen = HashSet::new();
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
        moves.sort_by(f64::total_cmp);
        let s = if moves.is_empty() { 0.0 } else { moves[moves.len() / 2] };
        if s > 0.0 {
            for i in 1..b.len() {
                if b[i].volume != 0.0 {
                    continue;
                }
                let x = b[i];
                let prev = b[i - 1].close;
                // The price is back where it was after a stray print. Far-off ones come in rows of up to three bars.
                let near = |p: f64, jump: f64| (p - prev).abs() < max2(5.0 * s, jump / 4.0);
                let back = |jump: f64| b[i + 1..].iter().take(if jump > 60.0 * s { 3 } else { 1 }).any(|n| near(n.close, jump));
                let (mut c, mut o) = (x.close, x.open);
                let jump_c = (c - prev).abs();
                if jump_c > 20.0 * s {
                    match b.get(i + 1) {
                        Some(n) if near(n.open, jump_c) => c = n.open,
                        _ if back(jump_c) => c = prev,
                        _ => {}
                    }
                }
                let jump_o = (o - prev).abs();
                if jump_o > 20.0 * s && (near(c, jump_o) || back(jump_o)) {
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
