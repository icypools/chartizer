//! What a click on the price chart hits: front to back in the visual
//! order, a moving average ("ma:<id>"), a compare ("cmp:<symbol>"), an overlay indicator or a volume profile
//! ("st:<id>"), or the volume ("volume"). Lines count within 6 points of a segment near the pointer. A child module
//! of `chart`.

use super::*;

impl Chart {
    /// The series under (x, y) on a chart `width` × `height`, front to back; None for the price, drawings or nothing.
    pub fn series_at(&self, x: f64, y: f64, width: f64, height: f64) -> Option<String> {
        let plot = self.plot_rect(width, height);
        if !(x >= plot.x && x <= plot.max_x() && y >= plot.y && y <= plot.max_y()) {
            return None;
        }
        let f = self.frame(plot)?;
        let i = f.index(x);
        if i < 0 || i as usize >= self.bars.len() {
            return None;
        }
        let i = i as usize;
        const TOL: f64 = 6.0;
        // Within TOL of the line around bar i: a point, or the segment between two bars.
        let near = |v: &[f64], yf: &dyn Fn(f64) -> f64| -> bool {
            if v.is_empty() {
                return false;
            }
            for j in i.saturating_sub(1)..=(i + 1).min(v.len() - 1) {
                if v[j].is_nan() {
                    continue;
                }
                if (yf(v[j]) - y).abs() <= TOL && (f.x(j as f64) - x).abs() <= max2(f.per_bar, TOL) {
                    return true;
                }
                if j + 1 < v.len() && !v[j + 1].is_nan() && x >= f.x(j as f64) && x <= f.x(j as f64 + 1.0) {
                    let t = (x - f.x(j as f64)) / max2(f.x(j as f64 + 1.0) - f.x(j as f64), 0.001);
                    let yy = yf(v[j]) + (yf(v[j + 1]) - yf(v[j])) * t;
                    if (yy - y).abs() <= TOL {
                        return true;
                    }
                }
            }
            false
        };
        let plain = |v: f64| f.y(v, None);
        for l in self.layer_items().into_iter().rev() {
            match l {
                Layer::Volume if self.show_volume => {
                    let max_vol = self.bars[f.start..f.end].iter().fold(0.0, |a, b| max2(a, b.volume));
                    let vh = plot.h * VOLUME_SHARE;
                    if max_vol > 0.0 && y >= plot.max_y() - vh && y >= plot.max_y() - self.bars[i].volume / max_vol * vh - 4.0 {
                        return Some("volume".into());
                    }
                }
                Layer::Averages => {
                    for (k, a) in self.averages.iter().enumerate().rev() {
                        if a.values.len() == self.bars.len() && near(&a.values, &plain) {
                            if let Some(key) = self.average_keys.get(k) {
                                return Some(key.clone());
                            }
                        }
                    }
                }
                Layer::Compare(k) => {
                    let c = &self.compares[k];
                    if c.values.len() == self.bars.len() {
                        let cb = if self.options.percent { compare_base(&c.values, f.start, f.end) } else { None };
                        if near(&c.values, &|v| f.y(v, cb)) {
                            return Some(format!("cmp:{}", c.name));
                        }
                    }
                }
                Layer::Overlay(k) => {
                    let out = &self.overlays[k];
                    let hit = out.lines.iter().any(|l| !l.hidden && l.style != LineStyle::Histogram && l.values.len() == self.bars.len() && near(&l.values, &plain));
                    if let (true, Some(key)) = (hit, self.overlay_keys.get(k)) {
                        return Some(key.clone());
                    }
                }
                Layer::Profile(k) => {
                    let l = &self.profiles[k];
                    if self.on_profile(l, &f, plot, x, y) {
                        return Some(l.key.clone());
                    }
                }
                _ => {}
            }
        }
        None
    }
}
