//! Indicator panes around the price chart: their heights in a chart, where each
//! one sits, the price chart's rectangle between them, which pane a point is in, and a pane's value scale.

use crate::chart::Rect;
use crate::ta::{max2, min2};

/// The heights of the panes (top to bottom) in a chart area `h` tall (without the time axis). `sizes`: each pane's
/// own height (resized by the user, or `None` for the default: a fifth of `h` between 70 and 140, at most 60 % of `h`
/// over all panes), kept between 40 and 600; all shrink together if they'd leave the price chart under 120.
pub fn heights(h: f64, sizes: &[Option<f64>]) -> Vec<f64> {
    if sizes.is_empty() {
        return vec![];
    }
    let n = sizes.len() as f64;
    let d = min2(min2(140.0, max2(70.0, h * 0.2)), h * 0.6 / n);
    let mut hs: Vec<f64> = sizes.iter().map(|s| min2(max2(s.unwrap_or(d), 40.0), 600.0)).collect();
    let room = max2(h - 120.0, 40.0 * n);
    let total = sum(&hs);
    if total > room {
        hs = hs.iter().map(|x| x * room / total).collect();
    }
    hs
}

/// From +0, in order (`Iterator::sum` starts at -0).
fn sum(v: &[f64]) -> f64 {
    v.iter().fold(0.0, |a, b| a + b)
}

/// The price chart's rectangle in a chart `width` × `height` (time axis included), with panes `hs` of which the first
/// `above` sit above it.
pub fn plot_rect(width: f64, height: f64, time_axis: f64, axis_width: f64, hs: &[f64], above: usize) -> Rect {
    let top = sum(&hs[..above.min(hs.len())]);
    Rect { x: 0.0, y: top, w: max2(width - axis_width, 10.0), h: max2(height - time_axis - sum(hs), 10.0) }
}

/// Pane `k`'s top edge: those above the price chart stack from the top, the others from the price chart's bottom.
pub fn top(plot: Rect, hs: &[f64], above: usize, k: usize) -> f64 {
    let above = above.min(hs.len());
    if k < above { sum(&hs[..k]) } else { plot.max_y() + sum(&hs[above..k.min(hs.len()).max(above)]) }
}

/// Pane `k`'s rectangle (the price chart's width).
pub fn rect(plot: Rect, hs: &[f64], above: usize, k: usize) -> Rect {
    Rect { x: plot.x, y: top(plot, hs, above, k), w: plot.w, h: hs[k] }
}

/// The pane at a height `y` (outside the price chart; its top edge in, its bottom edge out).
pub fn at_y(plot: Rect, hs: &[f64], above: usize, y: f64) -> Option<usize> {
    if !(y < plot.y || y > plot.max_y()) {
        return None;
    }
    (0..hs.len()).find(|k| {
        let t = top(plot, hs, above, *k);
        y >= t && y < t + hs[*k]
    })
}

/// The pane at a point (inside its rectangle: left and top edges in, right and bottom out).
pub fn at_point(plot: Rect, hs: &[f64], above: usize, p: (f64, f64)) -> Option<usize> {
    if p.0 >= plot.x && p.0 < plot.max_x() && p.1 >= plot.y && p.1 < plot.max_y() && plot.w > 0.0 && plot.h > 0.0 {
        return None;
    }
    (0..hs.len()).find(|k| {
        let r = rect(plot, hs, above, *k);
        r.w > 0.0 && r.h > 0.0 && p.0 >= r.x && p.0 < r.max_x() && p.1 >= r.y && p.1 < r.max_y()
    })
}

/// A pane's value scale (lo, hi): the study's fixed range, or fitted to `lines` (the shown lines' values in view) with
/// zero when it has a histogram and the guide `levels` near the values, padded 8 %; then stretched by `stretch` about
/// its middle. `None` when nothing is in view.
pub fn scale<'a>(lines: impl Iterator<Item = &'a [f64]>, histogram: bool, range: Option<(f64, f64)>, levels: &[f64], stretch: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, -f64::INFINITY);
    if let Some(r) = range {
        lo = r.0;
        hi = r.1;
    } else {
        // min2 / max2 never pick a NaN (its comparisons are false), so no test for one.
        for l in lines {
            for &v in l {
                lo = min2(lo, v);
                hi = max2(hi, v);
            }
        }
        if histogram {
            lo = min2(lo, 0.0);
            hi = max2(hi, 0.0);
        }
        for &lv in levels {
            if lv > lo - (hi - lo) && lv < hi + (hi - lo) {
                lo = min2(lo, lv);
                hi = max2(hi, lv);
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        if hi <= lo {
            hi = lo + 1.0;
        }
        let pad = (hi - lo) * 0.08;
        lo -= pad;
        hi += pad;
    }
    if stretch != 1.0 {
        let (mid, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0 * stretch);
        lo = mid - half;
        hi = mid + half;
    }
    Some((lo, hi))
}

/// A value's y in pane rectangle `r` with scale (lo, hi): 6 pt in from the top, 4 from the bottom.
pub fn y(r: Rect, lo: f64, hi: f64, v: f64) -> f64 {
    let (top, bot) = (r.y + 6.0, r.max_y() - 4.0);
    bot - (v - lo) / (hi - lo) * (bot - top)
}

/// The values a pane's axis labels: its guide levels, or 15 % in from its scale's ends; only those clear of the edges.
pub fn marks(r: Rect, lo: f64, hi: f64, levels: &[f64]) -> impl Iterator<Item = f64> + '_ {
    let ends = [lo + (hi - lo) * 0.15, hi - (hi - lo) * 0.15];
    let (a, b): (&[f64], usize) = if levels.is_empty() { (&[], 2) } else { (levels, 0) };
    a.iter().copied().chain(ends.into_iter().take(b)).filter(move |m| y(r, lo, hi, *m) > r.y + 8.0 && y(r, lo, hi, *m) < r.max_y() - 6.0)
}

/// The last-value tag's y: the value's, kept 8 pt inside the pane.
pub fn tag_y(r: Rect, lo: f64, hi: f64, v: f64) -> f64 {
    min2(max2(y(r, lo, hi, v), r.y + 8.0), r.max_y() - 8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        let hs = heights(800.0, &[None, Some(100.0), Some(10.0)]);
        assert_eq!(hs, vec![140.0, 100.0, 40.0]);
        let plot = plot_rect(1000.0, 824.0, 24.0, 76.0, &hs, 1);
        assert_eq!((plot.y, plot.h, plot.w), (140.0, 520.0, 924.0));
        assert_eq!(top(plot, &hs, 1, 0), 0.0);
        assert_eq!(top(plot, &hs, 1, 1), 660.0);
        assert_eq!(top(plot, &hs, 1, 2), 760.0);
        assert_eq!(at_y(plot, &hs, 1, 700.0), Some(1));
        assert_eq!(at_y(plot, &hs, 1, 300.0), None);
        // Too tall: all shrink to leave the price chart 120.
        let hs = heights(300.0, &[Some(600.0), Some(600.0)]);
        assert_eq!(hs, vec![90.0, 90.0]);
    }

    #[test]
    fn scales() {
        let v = [1.0, f64::NAN, 3.0];
        let (lo, hi) = scale([&v[..]].into_iter(), false, None, &[], 1.0).unwrap();
        assert!((lo - 0.84).abs() < 1e-12 && (hi - 3.16).abs() < 1e-12);
        assert_eq!(scale([&v[..]].into_iter(), false, Some((0.0, 100.0)), &[30.0, 70.0], 2.0), Some((-50.0, 150.0)));
        assert_eq!(scale([&[f64::NAN][..]].into_iter(), false, None, &[], 1.0), None);
    }
}
