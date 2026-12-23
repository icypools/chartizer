//! The chart's viewport: which bars are in view and the price range (auto-fitted, fixed by hand, or a saved stretch
//! and shift of the auto range), and how zoom, pan and price-axis
//! gestures change them.

use crate::chart::{ChartOptions, Frame, Rect};
use crate::ta::{max2, min2};
use crate::theme::PriceScale;
use crate::Bar;

/// Bars across the plot: candles between about 60 pt wide (zoomed in) and 1 pt (zoomed out), whatever the length of
/// the history (`n` bars).
pub fn clamp_count(c: f64, plot_width: f64, n: usize) -> f64 {
    let w = max2(plot_width, 300.0);
    min2(max2(c, max2(w / 60.0, 5.0)), max2(w, n as f64 + 20.0))
}

/// Bars scrolled off the right (positive) or empty bars past the last one (negative, up to 80 % of the view).
pub fn clamp_offset(o: f64, count: f64, n: usize) -> f64 {
    min2(max2(o, -count * 0.8), max2(n as f64 - 5.0, 0.0))
}

/// The times of the first and last bars in view (`times`: the bars' times, oldest first), what a grid chart that
/// follows the time range reports to the others.
pub fn view_times(times: &[f64], count: f64, offset: f64) -> Option<(f64, f64)> {
    let n = times.len();
    if n == 0 {
        return None;
    }
    let last = (n - 1) as f64 - offset;
    let at = |x: f64| times[(x.round().max(0.0) as usize).min(n - 1)];
    Some((at(last - count), at(last)))
}

/// The bars across and the offset that show `start`…`end` (another chart's range) on bars `times`; a change under
/// half a bar keeps the current value, so two charts following each other settle.
pub fn view_for_times(times: &[f64], start: f64, end: f64, count: f64, offset: f64, plot_width: f64) -> Option<(f64, f64)> {
    let n = times.len();
    // Nothing to show either when the range ends before these bars begin.
    if n < 2 || end < times[0] {
        return None;
    }
    let idx = |t: f64| times.iter().rposition(|x| *x <= t).unwrap_or(0);
    let (a, b) = (idx(start), idx(end));
    let want = clamp_count(((b as f64) - (a as f64)).max(10.0), plot_width, n);
    let c = if (want - count).abs() > 0.5 { want } else { count };
    let off = ((n - 1 - b) as f64).max(0.0);
    let o = if (off - offset).abs() > 0.5 { clamp_offset(off, c, n) } else { offset };
    Some((c, o))
}

/// A sideways scroll of `dx` points (positive: back in time).
pub fn scroll_pan(offset: f64, dx: f64, plot_width: f64, count: f64, n: usize) -> f64 {
    let per_bar = max2(plot_width / count, 0.5);
    clamp_offset(offset + dx / per_bar, count, n)
}

/// A drag of `tx` points from where it started (`start` offset), at `per_bar` points a bar.
pub fn drag_pan(start: f64, tx: f64, per_bar: f64, count: f64, n: usize) -> f64 {
    clamp_offset(start + tx / per_bar, count, n)
}

/// A wheel / trackpad zoom: `dy` > 0 zooms in; `precise` deltas (trackpads) move 1 % a point, a wheel 10 % a notch.
pub fn scroll_zoom(count: f64, dy: f64, precise: bool, plot_width: f64, n: usize) -> f64 {
    let step = if precise { 0.01 } else { 0.1 };
    clamp_count(count * (1.0 - dy * step), plot_width, n)
}

/// A pinch over the plot: the count it started with over the magnification.
pub fn pinch_zoom(start: f64, magnification: f64, plot_width: f64, n: usize) -> f64 {
    clamp_count(start / magnification, plot_width, n)
}

/// A zoom set from outside (the saved candle width, an agent): the count, and the offset with the room past the last
/// bar shrunk with it so the candles stay in view. None when the count hardly changes.
pub fn apply_zoom(target: f64, count: f64, offset: f64, plot_width: f64, n: usize) -> Option<(f64, f64)> {
    let c = clamp_count(target, plot_width, n);
    if (c - count).abs() <= 0.01 {
        return None;
    }
    Some((c, if offset < 0.0 { max2(offset, -c * 0.3) } else { offset }))
}

/// The right margin (whole empty bars, 0 to 50) a scroll that ended at `offset` leaves; None when it ended back in the
/// history, which says nothing about the margin.
pub fn margin_left(offset: f64) -> Option<i64> {
    (offset <= 0.0).then(|| (-offset).round().min(50.0) as i64)
}

/// Dragging the price axis: stretches (down, `ty` > 0) or squeezes the range around its middle.
pub fn axis_stretch(range: (f64, f64), ty: f64) -> (f64, f64) {
    let mid = (range.0 + range.1) / 2.0;
    let half = (range.1 - range.0) / 2.0;
    let k = (ty / 150.0).exp();
    (mid - half * k, mid + half * k)
}

/// A pinch over the price axis: the range it started with, around its middle, over the magnification.
pub fn pinch_price(range: (f64, f64), magnification: f64) -> (f64, f64) {
    let mid = (range.0 + range.1) / 2.0;
    let half = (range.1 - range.0) / 2.0 / max2(magnification, 0.05);
    (mid - half, mid + half)
}

/// A vertical drag of `ty` points over a plot `plot_h` tall moves the range with the pointer.
pub fn drag_price(range: (f64, f64), ty: f64, plot_h: f64, inverted: bool) -> (f64, f64) {
    let per_px = (range.1 - range.0) / plot_h;
    let dy = ty * per_px * if inverted { -1.0 } else { 1.0 };
    (range.0 + dy, range.1 + dy)
}

/// A fixed range saved as a stretch and shift of the auto-fitted one (so it holds when the data moves). None for an
/// empty or NaN auto range.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn price_scale_of(manual: (f64, f64), auto: (f64, f64)) -> Option<PriceScale> {
    if !(auto.1 > auto.0) {
        return None;
    }
    let h = auto.1 - auto.0;
    Some(PriceScale { stretch: (manual.1 - manual.0) / h, shift: ((manual.1 + manual.0) / 2.0 - (auto.1 + auto.0) / 2.0) / h })
}

/// A frame and the auto-fitted range it would have (whether or not auto is on).
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub frame: Frame,
    pub auto: (f64, f64),
}

/// The bars in view and their price range: `count` bars across `plot`, `offset` bars off the right edge; the range fits
/// the visible lows and highs (and the visible compare lines, in percent mode each from its own first value), padded
/// 8 %, with a fifth below for the volume when there is any. With auto off: the hand-set range, else the saved scale.
#[allow(clippy::too_many_arguments)]
pub fn fit(
    bars: &[Bar],
    compares: &[&[f64]],
    offset: f64,
    count: f64,
    plot: Rect,
    opts: ChartOptions,
    show_volume: bool,
    manual: Option<(f64, f64)>,
    scale: Option<PriceScale>,
) -> Option<Fit> {
    if bars.is_empty() {
        return None;
    }
    let n = bars.len();
    let last_f = (n - 1) as f64 - offset;
    let per_bar = plot.w / count;
    let end = (crate::chart::safe_int(last_f.ceil()) + 1).clamp(0, n as i64) as usize;
    let start = crate::chart::safe_int((last_f - count).floor()).min(n as i64 - 1).max(0) as usize;
    if start >= end {
        return None;
    }
    let base = bars[start].close;
    let proto = Frame { start, end, last_index: last_f, per_bar, lo: 0.0, hi: 1.0, plot, opts, base };
    let (mut lo, mut hi) = (f64::INFINITY, -f64::INFINITY);
    for b in &bars[start..end] {
        lo = min2(lo, proto.v(b.low, None));
        hi = max2(hi, proto.v(b.high, None));
    }
    for line in compares {
        if line.len() != n {
            continue;
        }
        let cb = (start..end).find(|i| !line[*i].is_nan()).map(|i| line[i]);
        for &x in &line[start..end] {
            if x.is_nan() {
                continue;
            }
            // In $ mode compares share the price axis; in % mode each is measured from its own start.
            let u = if opts.percent { proto.v(x, cb) } else { proto.v(x, None) };
            lo = min2(lo, u);
            hi = max2(hi, u);
        }
    }
    // Log scale of a negative price (WTI in April 2020) gives NaN.
    if !lo.is_finite() || !hi.is_finite() {
        lo = 0.0;
        hi = 1.0;
    }
    if hi <= lo {
        hi = lo + 1.0;
    }
    let pad = (hi - lo) * 0.08;
    let range = (hi - lo) + 2.0 * pad;
    // The bottom fifth for volume, so candles don't sit on the bars.
    let has_volume = show_volume && bars[start..end].iter().any(|b| b.volume > 0.0);
    let auto = (lo - pad - range * if has_volume { 0.2 } else { 0.0 }, hi + pad);
    let mut r = auto;
    if !opts.auto_scale {
        if let Some(m) = manual {
            r = m;
        } else if let Some(ps) = scale {
            r = ps.apply(r.0, r.1);
        }
    }
    Some(Fit { frame: Frame { lo: r.0, hi: r.1, ..proto }, auto })
}

/// How far a press moves before it is a drag.
pub const SLOP: f64 = 3.0;

/// Between the two "fingers" [[x, y], [x, y]] of a pinch, and how far apart they are.
pub fn fingers(v: &serde_json::Value) -> Option<((f64, f64), f64)> {
    let f = |k: usize, i: usize| v["fingers"][k][i].as_f64();
    let (a, b) = ((f(0, 0)?, f(0, 1)?), (f(1, 0)?, f(1, 1)?));
    Some((((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), (a.0 - b.0).hypot(a.1 - b.1).max(1.0)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_range_follow() {
        let t: Vec<f64> = (0..200).map(|i| i as f64 * 60.0).collect();
        let (s, e) = super::view_times(&t, 50.0, 10.0).unwrap();
        assert_eq!((s, e), (139.0 * 60.0, 189.0 * 60.0));
        let (c, o) = super::view_for_times(&t, s, e, 80.0, 0.0, 600.0).unwrap();
        assert_eq!((c, o), (50.0, 10.0));
        // Already there: unchanged.
        assert_eq!(super::view_for_times(&t, s, e, 50.2, 10.3, 600.0).unwrap(), (50.2, 10.3));
    }

    use super::*;

    #[test]
    fn clamps_and_gestures() {
        assert_eq!(clamp_count(1.0, 600.0, 100), 10.0);
        assert_eq!(clamp_count(1e6, 600.0, 100), 600.0);
        assert_eq!(clamp_count(1e6, 600.0, 1000), 1020.0);
        assert_eq!(clamp_offset(-500.0, 100.0, 1000), -80.0);
        assert_eq!(clamp_offset(5000.0, 100.0, 1000), 995.0);
        assert_eq!(apply_zoom(150.0, 150.0, -10.0, 900.0, 500), None);
        assert_eq!(apply_zoom(20.0, 150.0, -10.0, 900.0, 500), Some((20.0, -6.0)));
        assert_eq!(axis_stretch((0.0, 10.0), 0.0), (0.0, 10.0));
        assert_eq!(drag_price((0.0, 10.0), 10.0, 100.0, true), (-1.0, 9.0));
        let ps = price_scale_of((2.0, 12.0), (0.0, 10.0)).unwrap();
        assert_eq!((ps.stretch, ps.shift), (1.0, 0.2));
        assert_eq!(ps.apply(0.0, 10.0), (2.0, 12.0));
    }
}

#[cfg(test)]
mod margin_tests {
    use super::margin_left;

    #[test]
    fn a_scroll_past_the_newest_candle_sets_the_margin() {
        assert_eq!((margin_left(-12.4), margin_left(0.0), margin_left(-80.0), margin_left(3.0)), (Some(12), Some(0), Some(50), None));
    }
}
