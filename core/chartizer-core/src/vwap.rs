//! VWAP with an anchor (VWAP.swift): each session / week / month / quarter / year, the bars in view, or a date. Bands at
//! ±k volume-weighted standard deviations.

use crate::calendar::period_start;
use crate::indicators::{LineStyle, Study, StudyLine, StudyOutput};
use crate::model::Interval;
use crate::ta::max2;
use crate::Bar;

#[derive(Clone, Debug, PartialEq)]
pub struct VwapOptions {
    /// "D", "W", "M", "3M", "12M" (an interval), "visible", or "t:<seconds since 1970>"; None = session on intraday
    /// charts, year on daily and longer.
    pub anchor: Option<String>,
    /// ±1σ, ±2σ, ±3σ bands shown.
    pub bands: Vec<bool>,
    /// Shade inside the innermost band shown.
    pub fill: bool,
}

impl VwapOptions {
    /// Swift's VWAPOptions Codable shape: `{"anchor": …?, "bands": [Bool], "fill": Bool}`.
    pub fn from_json(v: &serde_json::Value) -> Result<VwapOptions, ()> {
        let o = v.as_object().ok_or(())?;
        Ok(VwapOptions {
            anchor: o.get("anchor").and_then(|a| a.as_str()).map(String::from),
            bands: o.get("bands").and_then(|b| b.as_array()).map(|a| a.iter().map(|x| x.as_bool().unwrap_or(false)).collect()).unwrap_or(vec![true, true, false]),
            fill: o.get("fill").and_then(|f| f.as_bool()).unwrap_or(true),
        })
    }
}

impl Default for VwapOptions {
    fn default() -> Self {
        VwapOptions { anchor: None, bands: vec![true, true, false], fill: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Period(Interval),
    Visible,
    Date(f64),
}

impl Anchor {
    pub fn parse(raw: Option<&str>, intraday: bool) -> Anchor {
        match raw {
            Some("visible") => Anchor::Visible,
            Some(r) if r.starts_with("t:") && r[2..].parse::<f64>().is_ok() => Anchor::Date(r[2..].parse().unwrap()),
            Some(r) if Interval::from_name(r).is_some() => Anchor::Period(Interval::from_name(r).unwrap()),
            _ => Anchor::Period(if intraday { Interval::D1 } else { Interval::Mo12 }),
        }
    }
}

/// VWAP and its volume-weighted standard deviation over the typical price (H+L+C)/3, from bar `start`, starting again
/// wherever `reset(i)` is true (that bar is left empty so the line doesn't jump across).
pub fn run(bars: &[Bar], start: usize, reset: impl Fn(usize) -> bool) -> (Vec<f64>, Vec<f64>) {
    let mut vw = vec![f64::NAN; bars.len()];
    let mut sd = vw.clone();
    let (mut pv, mut pv2, mut vol) = (0.0, 0.0, 0.0);
    if start >= bars.len() {
        return (vw, sd);
    }
    for i in start..bars.len() {
        let b = &bars[i];
        let new_period = i > start && reset(i);
        if new_period {
            pv = 0.0;
            pv2 = 0.0;
            vol = 0.0;
        }
        let w = if b.volume > 0.0 { b.volume } else { 1.0 };
        let tp = (b.high + b.low + b.close) / 3.0;
        pv += tp * w;
        pv2 += tp * tp * w;
        vol += w;
        let m = pv / vol;
        if !new_period {
            vw[i] = m;
            sd[i] = max2(0.0, pv2 / vol - m * m).sqrt();
        }
    }
    (vw, sd)
}

pub fn compute(bars: &[Bar], anchor: Anchor, utc: bool, visible_start: usize) -> (Vec<f64>, Vec<f64>) {
    match anchor {
        Anchor::Visible => run(bars, visible_start, |_| false),
        Anchor::Date(d) => {
            let i = bars.iter().position(|b| b.time >= d).unwrap_or(bars.len());
            run(bars, i, |_| false)
        }
        Anchor::Period(iv) => {
            let starts: Vec<f64> = bars.iter().map(|b| period_start(b.time, iv, utc)).collect();
            run(bars, 0, |i| starts[i] != starts[i - 1])
        }
    }
}

/// Lines (VWAP, then +1σ / −1σ, +2σ / −2σ, +3σ / −3σ for the bands shown) and the band fill.
pub fn output(r: (Vec<f64>, Vec<f64>), s: &Study) -> StudyOutput {
    let o = s.vwap_options();
    let (vw, sd) = r;
    let mut out = StudyOutput {
        lines: vec![StudyLine {
            name: "VWAP".into(),
            values: vw.clone(),
            color: s.color.clone(),
            style: LineStyle::Line,
            width: max2(0.5, s.p(3)),
            colors: None,
            hidden: false,
        }],
        ..Default::default()
    };
    for k in 0..3 {
        if k >= o.bands.len() || !o.bands[k] {
            continue;
        }
        let m = s.p(k);
        let up = vw.iter().zip(&sd).map(|(a, b)| a + m * b).collect();
        let dn = vw.iter().zip(&sd).map(|(a, b)| a - m * b).collect();
        let lbl = crate::format::printf_g(m, 6);
        let band = |name: String, values| StudyLine {
            name,
            values,
            color: s.color.clone(),
            style: LineStyle::Dashed,
            width: 0.8,
            colors: None,
            hidden: false,
        };
        out.lines.push(band(format!("+{lbl}σ"), up));
        out.lines.push(band(format!("−{lbl}σ"), dn));
        if o.fill && out.fills.is_empty() {
            let n = out.lines.len();
            out.fills.push((n - 2, n - 1, s.color.clone()));
        }
    }
    out
}
