//! The indicator library: overlays drawn on the price chart and oscillators
//! drawn in panes below it. `Study::compute` returns an indicator's lines, levels, ranges and fills.
//! VWAP is computed by `vwap.rs`; the volume profiles (`volume_profile.rs`) are built and drawn by the chart, so here
//! they return an empty output.

use crate::ta::{self, max2, min2};
use crate::Bar;

const NAN: f64 = f64::NAN;

pub use crate::theme::palette;
use palette as P;

macro_rules! kinds {
    ($($v:ident = $name:literal, $short:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum StudyKind { $($v),* }
        impl StudyKind {
            pub const ALL: &'static [StudyKind] = &[$(StudyKind::$v),*];
            /// The saved name.
            pub fn name(self) -> &'static str { match self { $(StudyKind::$v => $name),* } }
            /// Short name for the legend.
            pub fn short(self) -> &'static str { match self { $(StudyKind::$v => $short),* } }
            pub fn from_name(s: &str) -> Option<StudyKind> { Self::ALL.iter().copied().find(|k| k.name() == s) }
        }
    };
}

kinds! {
    Bb = "Bollinger Bands", "BB"; Keltner = "Keltner Channels", "KC"; Donchian = "Donchian Channels", "DC";
    Envelope = "Envelope", "Env"; Vwap = "VWAP", "VWAP"; Supertrend = "SuperTrend", "SuperTrend";
    Psar = "Parabolic SAR", "SAR"; Ichimoku = "Ichimoku Cloud", "Ichimoku"; Wma = "Weighted MA", "WMA";
    Hma = "Hull MA", "HMA"; Vwma = "Volume-weighted MA", "VWMA"; Dema = "Double EMA", "DEMA"; Tema = "Triple EMA", "TEMA";
    Linreg = "Linear Regression", "LinReg"; VpVisible = "Volume Profile (Visible Range)", "VPVR";
    VpFixed = "Volume Profile (Fixed Period)", "VP";
    Rsi = "RSI", "RSI"; Macd = "MACD", "MACD"; Stoch = "Stochastic", "Stoch"; StochRsi = "Stochastic RSI", "Stoch RSI";
    Atr = "ATR", "ATR"; Adx = "ADX / DMI", "ADX"; Cci = "CCI", "CCI"; Willr = "Williams %R", "%R";
    Mfi = "Money Flow Index", "MFI"; Obv = "On-Balance Volume", "OBV"; Cmf = "Chaikin Money Flow", "CMF";
    Roc = "Rate of Change", "ROC"; Mom = "Momentum", "Mom"; Ao = "Awesome Oscillator", "AO"; Trix = "TRIX", "TRIX";
    Aroon = "Aroon", "Aroon"; Hv = "Historical Volatility", "HV"; BbPct = "Bollinger %B", "%B";
    BbWidth = "Bollinger BandWidth", "BBW"; RelVol = "Relative Volume", "RVol"; Ultimate = "Ultimate Oscillator", "UO";
    ChaikinOsc = "Chaikin Oscillator", "Chaikin Osc"; NetVolume = "Net Dollar Volume", "Net $ Vol";
}

use StudyKind::*;

impl StudyKind {
    /// Drawn on the price chart (else in a pane of its own).
    pub fn overlay(self) -> bool {
        matches!(self, Bb | Keltner | Donchian | Envelope | Vwap | Supertrend | Psar | Ichimoku | Wma | Hma | Vwma | Dema
            | Tema | Linreg | VpVisible | VpFixed)
    }

    /// Parameter names and defaults.
    pub fn params(self) -> &'static [(&'static str, f64)] {
        match self {
            Bb | BbPct | BbWidth => &[("Length", 20.0), ("StdDev", 2.0)],
            Keltner => &[("Length", 20.0), ("ATR Mult", 2.0), ("ATR Length", 10.0)],
            Donchian => &[("Length", 20.0)],
            Envelope => &[("Length", 20.0), ("Percent", 2.5)],
            Vwap => &[("Band 1 ×", 1.0), ("Band 2 ×", 2.0), ("Band 3 ×", 3.0), ("Line Width", 1.5)],
            Supertrend => &[("ATR Length", 10.0), ("Factor", 3.0)],
            Psar => &[("Start", 0.02), ("Increment", 0.02), ("Max", 0.2)],
            Ichimoku => &[("Conversion", 9.0), ("Base", 26.0), ("Span B", 52.0)],
            Wma | Hma | Vwma | Dema | Tema => &[("Length", 20.0)],
            Linreg => &[("Length", 100.0), ("Deviations", 2.0)],
            VpVisible => &[("Rows", 24.0), ("Value Area %", 70.0), ("Width %", 30.0), ("Opacity %", 80.0)],
            VpFixed => &[("Rows", 24.0), ("Value Area %", 70.0), ("Width %", 80.0), ("Opacity %", 80.0)],
            Rsi => &[("Length", 14.0)],
            Macd => &[("Fast", 12.0), ("Slow", 26.0), ("Signal", 9.0)],
            Stoch => &[("%K Length", 14.0), ("%K Smoothing", 3.0), ("%D Smoothing", 3.0)],
            StochRsi => &[("RSI Length", 14.0), ("Stoch Length", 14.0), ("%K", 3.0), ("%D", 3.0)],
            Atr | Adx | Willr | Mfi => &[("Length", 14.0)],
            Cci | Cmf | Hv | RelVol => &[("Length", 20.0)],
            Obv | Ao | NetVolume => &[],
            Roc => &[("Length", 12.0)],
            Mom => &[("Length", 10.0)],
            Trix => &[("Length", 15.0)],
            Aroon => &[("Length", 25.0)],
            Ultimate => &[("Fast", 7.0), ("Middle", 14.0), ("Slow", 28.0)],
            ChaikinOsc => &[("Fast", 3.0), ("Slow", 10.0)],
        }
    }

    pub fn default_color(self) -> &'static str {
        match self {
            Bb | BbPct | BbWidth => P::BLUE,
            Keltner => P::TEAL,
            Donchian => P::SKY,
            Envelope => P::ORANGE,
            Vwap => P::MAGENTA,
            Supertrend => P::UP,
            Psar | Ichimoku | Macd | Stoch | StochRsi | Obv | Roc | Mom | Hv | RelVol | NetVolume => P::BLUE,
            Rsi | Willr | Mfi => P::PURPLE,
            Atr => P::DARK_RED,
            Adx => P::CORAL,
            Cci => P::SKY,
            Cmf => P::GREEN,
            Ao => P::UP,
            Trix | Ultimate => P::DOWN,
            Aroon => P::ORANGE,
            ChaikinOsc => P::PINK,
            VpVisible | VpFixed => P::GRAY,
            _ => P::ORANGE,
        }
    }

    /// The price it reads, for the indicators that take a source.
    pub fn default_source(self) -> Option<PriceSource> {
        match self {
            Bb | BbPct | BbWidth | Envelope | Keltner | Wma | Hma | Vwma | Dema | Tema | Linreg | Rsi | Macd | StochRsi | Roc
            | Mom | Trix | Hv => Some(PriceSource::Close),
            Cci => Some(PriceSource::Hlc3),
            _ => None,
        }
    }

    /// The moving average it is built on, where that can be changed.
    pub fn default_ma(self) -> Option<MaKind> {
        match self {
            Bb | BbPct | BbWidth | Envelope => Some(MaKind::Sma),
            Keltner | Macd => Some(MaKind::Ema),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSource {
    Close,
    Open,
    High,
    Low,
    Hl2,
    Hlc3,
    Ohlc4,
}

impl PriceSource {
    pub const ALL: [PriceSource; 7] = [Self::Close, Self::Open, Self::High, Self::Low, Self::Hl2, Self::Hlc3, Self::Ohlc4];

    /// The saved name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::Open => "open",
            Self::High => "high",
            Self::Low => "low",
            Self::Hl2 => "hl2",
            Self::Hlc3 => "hlc3",
            Self::Ohlc4 => "ohlc4",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "close" => Self::Close,
            "open" => Self::Open,
            "high" => Self::High,
            "low" => Self::Low,
            "hl2" => Self::Hl2,
            "hlc3" => Self::Hlc3,
            "ohlc4" => Self::Ohlc4,
            _ => return None,
        })
    }

    /// The name in the source picker ("(H+L)/2").
    pub fn title(self) -> &'static str {
        match self {
            Self::Close => "Close",
            Self::Open => "Open",
            Self::High => "High",
            Self::Low => "Low",
            Self::Hl2 => "(H+L)/2",
            Self::Hlc3 => "(H+L+C)/3",
            Self::Ohlc4 => "(O+H+L+C)/4",
        }
    }

    pub fn values(self, bars: &[Bar]) -> Vec<f64> {
        bars.iter()
            .map(|b| match self {
                Self::Close => b.close,
                Self::Open => b.open,
                Self::High => b.high,
                Self::Low => b.low,
                Self::Hl2 => (b.high + b.low) / 2.0,
                Self::Hlc3 => (b.high + b.low + b.close) / 3.0,
                Self::Ohlc4 => (b.open + b.high + b.low + b.close) / 4.0,
            })
            .collect()
    }
}

/// Moving-average kinds (MovingAverage.Kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaKind {
    Sma,
    Ema,
    Wma,
    Hma,
    Vwma,
    Smma,
    Dema,
    Tema,
}

impl MaKind {
    pub const ALL: &'static [MaKind] =
        &[MaKind::Sma, MaKind::Ema, MaKind::Wma, MaKind::Hma, MaKind::Vwma, MaKind::Smma, MaKind::Dema, MaKind::Tema];

    pub fn name(self) -> &'static str {
        match self {
            MaKind::Sma => "SMA",
            MaKind::Ema => "EMA",
            MaKind::Wma => "WMA",
            MaKind::Hma => "HMA",
            MaKind::Vwma => "VWMA",
            MaKind::Smma => "SMMA",
            MaKind::Dema => "DEMA",
            MaKind::Tema => "TEMA",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.name() == s)
    }

    /// The name in the type picker ("Simple (SMA)").
    pub fn title(self) -> &'static str {
        match self {
            MaKind::Sma => "Simple (SMA)",
            MaKind::Ema => "Exponential (EMA)",
            MaKind::Wma => "Weighted (WMA)",
            MaKind::Hma => "Hull (HMA)",
            MaKind::Vwma => "Volume-Weighted (VWMA)",
            MaKind::Smma => "Smoothed / RMA (SMMA)",
            MaKind::Dema => "Double EMA (DEMA)",
            MaKind::Tema => "Triple EMA (TEMA)",
        }
    }

    /// The average of `x` over `n` bars (`volume` only for VWMA).
    pub fn compute(self, x: &[f64], n: usize, volume: &[f64]) -> Vec<f64> {
        let n = n.max(1);
        match self {
            MaKind::Sma => ta::sma(x, n),
            MaKind::Ema => ta::ema(x, n),
            MaKind::Wma => ta::wma(x, n),
            MaKind::Hma => hull(x, n),
            MaKind::Vwma => {
                if volume.len() != x.len() {
                    return ta::sma(x, n);
                }
                let pv: Vec<f64> = (0..x.len()).map(|i| x[i] * volume[i]).collect();
                ta::zip2(&ta::sma(&pv, n), &ta::sma(volume, n), |a, b| if b == 0.0 { NAN } else { a / b })
            }
            MaKind::Smma => ta::rma(x, n),
            MaKind::Dema => dema(x, n),
            MaKind::Tema => tema(x, n),
        }
    }
}

fn hull(x: &[f64], k: usize) -> Vec<f64> {
    let raw = ta::zip2(&ta::wma(x, (k / 2).max(1)), &ta::wma(x, k), |a, b| 2.0 * a - b);
    ta::wma(&raw, ((k as f64).sqrt().round() as usize).max(1))
}

fn dema(x: &[f64], n: usize) -> Vec<f64> {
    let e1 = ta::ema(x, n);
    let e2 = ta::ema(&e1, n);
    ta::zip2(&e1, &e2, |a, b| 2.0 * a - b)
}

fn tema(x: &[f64], n: usize) -> Vec<f64> {
    let e1 = ta::ema(x, n);
    let e2 = ta::ema(&e1, n);
    let e3 = ta::ema(&e2, n);
    (0..e1.len()).map(|i| if e3[i].is_nan() { NAN } else { 3.0 * e1[i] - 3.0 * e2[i] + e3[i] }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    Line,
    Histogram,
    Dots,
    Dashed,
    Stepped,
}

impl LineStyle {
    pub fn name(self) -> &'static str {
        match self {
            LineStyle::Line => "line",
            LineStyle::Histogram => "histogram",
            LineStyle::Dots => "dots",
            LineStyle::Dashed => "dashed",
            LineStyle::Stepped => "stepped",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudyLine {
    pub name: String,
    pub values: Vec<f64>,
    pub color: String,
    pub style: LineStyle,
    pub width: f64,
    /// Per-bar colors for histograms (MACD rising / falling); None = `color`.
    pub colors: Option<Vec<&'static str>>,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudyOutput {
    pub lines: Vec<StudyLine>,
    /// Dashed horizontal guides (30 / 70…).
    pub levels: Vec<f64>,
    /// Fixed pane scale (0…100).
    pub range: Option<(f64, f64)>,
    /// Shade between two lines (indices) with a color.
    pub fills: Vec<(usize, usize, String)>,
}

/// The parts of an indicator's style that change what it computes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudyStyle {
    pub source: Option<PriceSource>,
    pub ma_type: Option<MaKind>,
    pub offset: Option<i64>,
    pub precision: Option<usize>,
    /// One output line's look, by line name ("Upper", "Signal"…).
    pub lines: std::collections::BTreeMap<String, LineOverride>,
    pub levels: Option<Vec<f64>>,
    pub show_levels: Option<bool>,
    pub level_fill: Option<bool>,
}

/// What a person changed on one output line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineOverride {
    pub color: Option<String>,
    pub width: Option<f64>,
    pub dashed: Option<bool>,
    pub hidden: Option<bool>,
}

impl StudyStyle {
    pub fn is_empty(&self) -> bool {
        *self == StudyStyle::default()
    }
}

/// The moving-average set's name on the chart ("8 EMAs & MAs", "4 EMAs", "3 MAs"; `narrow`: "3 MAs"), from the kinds of
/// its averages (MovingAverage.title).
pub fn ma_set_title(kinds: &[MaKind], narrow: bool) -> String {
    let n = kinds.len();
    let s = if n == 1 { "" } else { "s" };
    if narrow {
        return format!("{n} MA{s}");
    }
    let has = |k: MaKind| kinds.contains(&k);
    let only = |ks: &[MaKind]| !kinds.is_empty() && kinds.iter().all(|k| ks.contains(k)) && ks.iter().all(|k| has(*k));
    if only(&[MaKind::Ema]) {
        return format!("{n} EMA{s}");
    }
    if only(&[MaKind::Sma]) {
        return format!("{n} SMA{s}");
    }
    if only(&[MaKind::Ema, MaKind::Sma]) {
        return format!("{n} EMAs & MAs");
    }
    format!("{n} MA{s}")
}

impl StudyKind {
    /// Extra words the indicator search matches.
    pub fn keywords(self) -> &'static str {
        match self {
            Bb => "bollinger bands volatility",
            Vwap => "volume weighted average price",
            Psar => "parabolic stop and reverse",
            Rsi => "relative strength index",
            Macd => "moving average convergence divergence",
            Atr => "average true range",
            Adx => "average directional index dmi di",
            Cci => "commodity channel index",
            Willr => "williams percent r",
            Obv => "on balance volume",
            Ao => "awesome oscillator bill williams",
            Hv => "historical volatility",
            RelVol => "relative volume rvol",
            NetVolume => "net dollar volume portfolio long short gross crypto venues exchanges aggregate wash trading",
            Ichimoku => "ichimoku kinko hyo cloud",
            Hma => "hull",
            VpVisible => "volume profile vpvr visible range poc value area",
            VpFixed => "volume profile session daily weekly fixed period anchored poc value area market profile",
            _ => "",
        }
    }

    /// Takes an offset (overlays drawn on price, and the plain averages).
    pub fn takes_offset(self) -> bool {
        matches!(self, Bb | Keltner | Donchian | Envelope | Wma | Hma | Vwma | Dema | Tema)
    }

    /// Whole-number inputs (lengths); the rest are multipliers or percentages.
    pub fn is_integer(self, param: usize) -> bool {
        let Some(p) = self.params().get(param) else { return true };
        let n = p.0.to_lowercase();
        !(n.contains("mult") || n.contains("stddev") || n.contains("percent") || n.contains("factor") || n.contains("start")
            || n.contains("increment") || n == "max" || n.contains("deviations") || n.contains('×') || n.contains("width"))
    }
}

/// How many of these bars a trading year has: 252 sessions of 6.5 hours, or every hour of the year on a 24-hour market
/// (`always`). From the bars' own spacing, so any timeframe counts right.
fn bars_a_year(bars: &[Bar], intraday: bool, always: bool) -> f64 {
    const DAY: f64 = 86400.0;
    let mut gaps: Vec<f64> = bars.windows(2).map(|w| w[1].time - w[0].time).filter(|d| *d > 0.0).collect();
    if gaps.is_empty() {
        return 252.0;
    }
    gaps.sort_by(f64::total_cmp);
    let gap = gaps[gaps.len() / 2];
    if intraday {
        return if always { 365.0 * DAY / gap } else { 252.0 * 6.5 * 3600.0 / gap };
    }
    match (gap / DAY).round() {
        d if d <= 1.0 => if always { 365.0 } else { 252.0 },
        d if d < 7.0 => if always { 365.0 / d } else { 252.0 / d },
        d => (365.25 / d).round(),
    }
}

impl Study {
    /// The settings a person can change, applied to the computed lines (Study.styled). Returns the output, the
    /// precision for its pane labels and whether to shade between the guide levels.
    pub fn styled(&self, out: StudyOutput) -> (StudyOutput, Option<usize>, Option<bool>) {
        let Some(st) = self.style.as_ref().filter(|s| !s.is_empty()) else { return (out, None, None) };
        let mut o = out;
        if let Some(k) = st.offset.filter(|k| *k != 0) {
            for l in &mut o.lines {
                l.values = crate::chart::shifted(&l.values, k);
            }
        }
        for l in &mut o.lines {
            let Some(ls) = st.lines.get(&l.name) else { continue };
            if let Some(c) = &ls.color {
                l.color = c.clone();
                l.colors = None;
            }
            if let Some(w) = ls.width {
                l.width = w;
            }
            if let Some(d) = ls.dashed {
                if matches!(l.style, LineStyle::Line | LineStyle::Dashed) {
                    l.style = if d { LineStyle::Dashed } else { LineStyle::Line };
                }
            }
            if ls.hidden == Some(true) {
                l.hidden = true;
            }
        }
        if let Some(lv) = &st.levels {
            let mut v = lv.clone();
            v.sort_by(f64::total_cmp);
            o.levels = v;
        }
        if st.show_levels == Some(false) {
            o.levels.clear();
        }
        (o, st.precision, st.level_fill)
    }

    /// Inputs within sense: lengths at least 1 (and whole), other inputs positive; style values clamped.
    pub fn validate(&mut self) {
        let kind = self.kind;
        for (k, v) in self.params.iter_mut().enumerate() {
            if !v.is_finite() {
                *v = kind.params().get(k).map(|p| p.1).unwrap_or(1.0);
            }
            *v = if kind.is_integer(k) { v.round().clamp(1.0, 5000.0) } else { v.max(0.0001) };
            // A percentage ("Value Area %", "Width %"): 1 to 100.
            if kind.params().get(k).is_some_and(|p| p.0.ends_with('%')) {
                *v = v.clamp(1.0, 100.0);
            }
        }
        if let Some(st) = &mut self.style {
            if let Some(o) = st.offset {
                st.offset = if o == 0 { None } else { Some(o.clamp(-500, 500)) };
            }
            if let Some(p) = st.precision {
                st.precision = Some(p.min(8));
            }
            if let Some(lv) = &mut st.levels {
                lv.retain(|x| x.is_finite());
                lv.sort_by(f64::total_cmp);
            }
            if st.is_empty() {
                self.style = None;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub kind: StudyKind,
    pub params: Vec<f64>,
    pub color: String,
    pub style: Option<StudyStyle>,
    /// VWAP: anchor, bands (None on VWAPs saved before anchors: no bands, session / year anchor).
    pub vwap: Option<crate::vwap::VwapOptions>,
}

impl Study {
    pub fn new(kind: StudyKind) -> Self {
        Study {
            kind,
            params: kind.params().iter().map(|p| p.1).collect(),
            color: kind.default_color().into(),
            style: None,
            vwap: if kind == Vwap { Some(Default::default()) } else { None },
        }
    }

    pub fn vwap_options(&self) -> crate::vwap::VwapOptions {
        self.vwap.clone().unwrap_or(crate::vwap::VwapOptions { anchor: None, bands: vec![false, false, false], fill: true })
    }

    /// Parameter `i`, falling back to the kind's default.
    pub fn p(&self, i: usize) -> f64 {
        if i < self.params.len() {
            self.params[i]
        } else {
            self.kind.params().get(i).map(|p| p.1).unwrap_or(0.0)
        }
    }

    /// Parameter `i` as a length: rounded, at least 1.
    pub fn n(&self, i: usize) -> usize {
        let r = self.p(i).round();
        if r < 1.0 { 1 } else { r as usize }
    }

    pub fn source(&self) -> Option<PriceSource> {
        self.style.as_ref().and_then(|s| s.source).or(self.kind.default_source())
    }

    pub fn ma_type(&self) -> Option<MaKind> {
        self.style.as_ref().and_then(|s| s.ma_type).or(self.kind.default_ma())
    }

    pub fn compute(&self, bars: &[Bar], intraday: bool) -> StudyOutput {
        self.compute_sessions(bars, intraday, false)
    }

    /// `utc_sessions`: 24-hour markets (crypto) start a new VWAP session at 00:00 UTC instead of New York midnight.
    pub fn compute_sessions(&self, bars: &[Bar], intraday: bool, utc_sessions: bool) -> StudyOutput {
        let kind = self.kind;
        let src = if kind.default_source().is_none() { PriceSource::Close } else { self.source().unwrap_or(PriceSource::Close) };
        let c = src.values(bars);
        let h: Vec<f64> = bars.iter().map(|b| b.high).collect();
        let l: Vec<f64> = bars.iter().map(|b| b.low).collect();
        let v: Vec<f64> = bars.iter().map(|b| b.volume).collect();
        let hl2: Vec<f64> = bars.iter().map(|b| (b.high + b.low) / 2.0).collect();
        let styled_source = self.style.as_ref().and_then(|s| s.source).is_some();
        let hlc3: Vec<f64> = if kind == Cci && styled_source {
            c.clone()
        } else {
            bars.iter().map(|b| (b.high + b.low + b.close) / 3.0).collect()
        };
        let ma = |x: &[f64], n: usize, fallback: MaKind| self.ma_type().unwrap_or(fallback).compute(x, n, &v);
        let col = self.color.as_str();
        let nb = bars.len();
        let line = |name: &str, x: Vec<f64>, hex: Option<&str>, style: LineStyle| StudyLine {
            name: name.into(),
            values: x,
            color: hex.unwrap_or(col).into(),
            style,
            width: 1.3,
            colors: None,
            hidden: false,
        };
        let ln = |name: &str, x: Vec<f64>| line(name, x, None, LineStyle::Line);
        let lc = |name: &str, x: Vec<f64>, hex: &str| line(name, x, Some(hex), LineStyle::Line);
        let out = |lines: Vec<StudyLine>, levels: &[f64]| StudyOutput { lines, levels: levels.to_vec(), ..Default::default() };
        let (n, p) = (|i| self.n(i), |i| self.p(i));

        match kind {
            VpVisible | VpFixed => StudyOutput::default(),
            Vwap => {
                let opts = self.vwap_options();
                let anchor = crate::vwap::Anchor::parse(opts.anchor.as_deref(), intraday);
                crate::vwap::output(crate::vwap::compute(bars, anchor, utc_sessions, 0), self)
            }
            NetVolume => {
                let d: Vec<f64> = bars.iter().map(|b| b.volume * (b.high + b.low + b.close) / 3.0).collect();
                out(vec![line("Net $", d, None, LineStyle::Histogram)], &[0.0])
            }
            Bb | BbPct | BbWidth => {
                let m = ma(&c, n(0), MaKind::Sma);
                let sd = ta::stdev(&c, n(0));
                let k = p(1);
                let up = ta::zip2(&m, &sd, |a, b| a + k * b);
                let lo = ta::zip2(&m, &sd, |a, b| a - k * b);
                if kind == BbPct {
                    let pb = (0..c.len())
                        .map(|i| if up[i].is_nan() || up[i] == lo[i] { NAN } else { (c[i] - lo[i]) / (up[i] - lo[i]) })
                        .collect();
                    return out(vec![ln("%B", pb)], &[0.0, 1.0]);
                }
                if kind == BbWidth {
                    let w = (0..c.len()).map(|i| if m[i].is_nan() || m[i] == 0.0 { NAN } else { (up[i] - lo[i]) / m[i] }).collect();
                    return out(vec![ln("BBW", w)], &[]);
                }
                StudyOutput {
                    lines: vec![lc("Basis", m, P::ORANGE), ln("Upper", up), ln("Lower", lo)],
                    fills: vec![(1, 2, col.into())],
                    ..Default::default()
                }
            }
            Keltner => {
                let m = ma(&c, n(0), MaKind::Ema);
                let a = ta::atr(bars, n(2));
                let k = p(1);
                let up = ta::zip2(&m, &a, |x, y| x + k * y);
                let lo = ta::zip2(&m, &a, |x, y| x - k * y);
                StudyOutput { lines: vec![ln("Basis", m), ln("Upper", up), ln("Lower", lo)], fills: vec![(1, 2, col.into())], ..Default::default() }
            }
            Donchian => {
                let up = ta::highest(&h, n(0));
                let lo = ta::lowest(&l, n(0));
                let mid = ta::zip2(&up, &lo, |a, b| (a + b) / 2.0);
                StudyOutput {
                    lines: vec![ln("Upper", up), ln("Lower", lo), lc("Basis", mid, P::ORANGE)],
                    fills: vec![(0, 1, col.into())],
                    ..Default::default()
                }
            }
            Envelope => {
                let m = ma(&c, n(0), MaKind::Sma);
                let k = p(1) / 100.0;
                let up = m.iter().map(|x| x * (1.0 + k)).collect();
                let lo = m.iter().map(|x| x * (1.0 - k)).collect();
                StudyOutput {
                    lines: vec![lc("Basis", m, P::ORANGE), ln("Upper", up), ln("Lower", lo)],
                    fills: vec![(1, 2, col.into())],
                    ..Default::default()
                }
            }
            Supertrend => {
                let a = ta::atr(bars, n(0));
                let f = p(1);
                let mut up_l = vec![NAN; nb];
                let mut dn_l = vec![NAN; nb];
                let (mut final_up, mut final_dn, mut trend_up) = (NAN, NAN, true);
                for i in 0..nb {
                    if a[i].is_nan() {
                        continue;
                    }
                    let bu = hl2[i] + f * a[i];
                    let bl = hl2[i] - f * a[i];
                    let pc = if i > 0 { c[i - 1] } else { c[i] };
                    final_up = if final_up.is_nan() || bu < final_up || pc > final_up { bu } else { final_up };
                    final_dn = if final_dn.is_nan() || bl > final_dn || pc < final_dn { bl } else { final_dn };
                    if trend_up && c[i] < final_dn {
                        trend_up = false;
                    } else if !trend_up && c[i] > final_up {
                        trend_up = true;
                    }
                    if trend_up {
                        dn_l[i] = final_dn;
                    } else {
                        up_l[i] = final_up;
                    }
                }
                let mut a = line("Up trend", dn_l, Some(P::UP), LineStyle::Stepped);
                a.width = 1.6;
                let mut b = line("Down trend", up_l, Some(P::DOWN), LineStyle::Stepped);
                b.width = 1.6;
                out(vec![a, b], &[])
            }
            Psar => {
                let mut o = vec![NAN; nb];
                if nb <= 2 {
                    return out(vec![line("SAR", o, None, LineStyle::Dots)], &[]);
                }
                let mut up = c[1] >= c[0];
                let mut sar = if up { l[0] } else { h[0] };
                let mut ep = if up { h[1] } else { l[1] };
                let mut af = p(0);
                for i in 1..nb {
                    sar += af * (ep - sar);
                    if up {
                        sar = min2(min2(sar, l[i - 1]), if i > 1 { l[i - 2] } else { l[i - 1] });
                        if l[i] < sar {
                            up = false;
                            sar = ep;
                            ep = l[i];
                            af = p(0);
                        } else if h[i] > ep {
                            ep = h[i];
                            af = min2(af + p(1), p(2));
                        }
                    } else {
                        sar = max2(max2(sar, h[i - 1]), if i > 1 { h[i - 2] } else { h[i - 1] });
                        if h[i] > sar {
                            up = true;
                            sar = ep;
                            ep = h[i];
                            af = p(0);
                        } else if l[i] < ep {
                            ep = l[i];
                            af = min2(af + p(1), p(2));
                        }
                    }
                    o[i] = sar;
                }
                out(vec![line("SAR", o, None, LineStyle::Dots)], &[])
            }
            Ichimoku => {
                let mid = |k: usize| ta::zip2(&ta::highest(&h, k), &ta::lowest(&l, k), |a, b| (a + b) / 2.0);
                let (conv, base, span_b0) = (mid(n(0)), mid(n(1)), mid(n(2)));
                let shift = n(1) as isize - 1;
                let span_a0 = ta::zip2(&conv, &base, |a, b| (a + b) / 2.0);
                let fwd = |x: &[f64]| -> Vec<f64> {
                    (0..nb as isize).map(|i| if i - shift >= 0 { x[(i - shift) as usize] } else { NAN }).collect()
                };
                StudyOutput {
                    lines: vec![
                        lc("Conversion", conv, P::BLUE),
                        lc("Base", base, P::DARK_RED),
                        lc("Span A", fwd(&span_a0), P::GREEN),
                        lc("Span B", fwd(&span_b0), P::DOWN),
                    ],
                    fills: vec![(2, 3, P::GREEN.into())],
                    ..Default::default()
                }
            }
            Wma => out(vec![ln("WMA", ta::wma(&c, n(0)))], &[]),
            Hma => out(vec![ln("HMA", hull(&c, n(0)))], &[]),
            Vwma => {
                let pv: Vec<f64> = (0..c.len()).map(|i| c[i] * v[i]).collect();
                let r = ta::zip2(&ta::sma(&pv, n(0)), &ta::sma(&v, n(0)), |a, b| if b == 0.0 { NAN } else { a / b });
                out(vec![ln("VWMA", r)], &[])
            }
            Dema => out(vec![ln("DEMA", dema(&c, n(0)))], &[]),
            Tema => out(vec![ln("TEMA", tema(&c, n(0)))], &[]),
            Linreg => {
                let mut mid = vec![NAN; nb];
                let mut up = mid.clone();
                let mut lo = mid.clone();
                let k = n(0).min(nb);
                if k >= 2 {
                    let xs: Vec<f64> = (0..k).map(|i| i as f64).collect();
                    let ys = &c[nb - k..];
                    let mx = xs.iter().fold(0.0, |a, x| a + x) / k as f64;
                    let my = ys.iter().fold(0.0, |a, y| a + y) / k as f64;
                    let sxy = xs.iter().zip(ys).fold(0.0, |a, (x, y)| a + (x - mx) * (y - my));
                    let sxx = xs.iter().fold(0.0, |a, x| a + (x - mx) * (x - mx));
                    let slope = if sxx == 0.0 { 0.0 } else { sxy / sxx };
                    let icpt = my - slope * mx;
                    let dev = (xs.iter().zip(ys).fold(0.0, |a, (x, y)| a + (y - (icpt + slope * x)).powf(2.0)) / k as f64).sqrt();
                    for j in 0..k {
                        let y = icpt + slope * j as f64;
                        let i = nb - k + j;
                        mid[i] = y;
                        up[i] = y + p(1) * dev;
                        lo[i] = y - p(1) * dev;
                    }
                }
                out(vec![ln("LinReg", mid), line("Upper", up, None, LineStyle::Dashed), line("Lower", lo, None, LineStyle::Dashed)], &[])
            }
            Rsi => StudyOutput { lines: vec![ln("RSI", ta::rsi(&c, n(0)))], levels: vec![30.0, 50.0, 70.0], range: Some((0.0, 100.0)), ..Default::default() },
            Macd => {
                let m = ta::zip2(&ma(&c, n(0), MaKind::Ema), &ma(&c, n(1), MaKind::Ema), |a, b| a - b);
                let sig = ma(&m, n(2), MaKind::Ema);
                let hist = ta::zip2(&m, &sig, |a, b| a - b);
                let colors = (0..hist.len())
                    .map(|i| {
                        let (x, prev) = (hist[i], if i > 0 { hist[i - 1] } else { NAN });
                        if x >= 0.0 {
                            if prev.is_nan() || x >= prev { P::HIST_UP } else { P::HIST_UP_SOFT }
                        } else if prev.is_nan() || x <= prev {
                            P::CORAL
                        } else {
                            P::HIST_DOWN_SOFT
                        }
                    })
                    .collect();
                let mut hl = line("Histogram", hist, Some(P::HIST_UP), LineStyle::Histogram);
                hl.colors = Some(colors);
                out(vec![hl, lc("MACD", m, col), lc("Signal", sig, P::ORANGE)], &[0.0])
            }
            Stoch => {
                let (hh, ll) = (ta::highest(&h, n(0)), ta::lowest(&l, n(0)));
                let raw: Vec<f64> = (0..c.len())
                    .map(|i| if hh[i].is_nan() || hh[i] == ll[i] { NAN } else { 100.0 * (c[i] - ll[i]) / (hh[i] - ll[i]) })
                    .collect();
                let k = ta::sma(&raw, n(1));
                let d = ta::sma(&k, n(2));
                StudyOutput { lines: vec![ln("%K", k), lc("%D", d, P::ORANGE)], levels: vec![20.0, 50.0, 80.0], range: Some((0.0, 100.0)), ..Default::default() }
            }
            StochRsi => {
                let r = ta::rsi(&c, n(0));
                let (hh, ll) = (ta::highest(&r, n(1)), ta::lowest(&r, n(1)));
                let raw: Vec<f64> = (0..r.len())
                    .map(|i| if hh[i].is_nan() || hh[i] == ll[i] { NAN } else { 100.0 * (r[i] - ll[i]) / (hh[i] - ll[i]) })
                    .collect();
                let k = ta::sma(&raw, n(2));
                let d = ta::sma(&k, n(3));
                StudyOutput { lines: vec![ln("%K", k), lc("%D", d, P::ORANGE)], levels: vec![20.0, 50.0, 80.0], range: Some((0.0, 100.0)), ..Default::default() }
            }
            Atr => out(vec![ln("ATR", ta::atr(bars, n(0)))], &[]),
            Adx => {
                let mut pdm = vec![0.0; nb];
                let mut mdm = vec![0.0; nb];
                for i in 1..nb.max(1) {
                    let up_move = h[i] - h[i - 1];
                    let dn_move = l[i - 1] - l[i];
                    pdm[i] = if up_move > dn_move && up_move > 0.0 { up_move } else { 0.0 };
                    mdm[i] = if dn_move > up_move && dn_move > 0.0 { dn_move } else { 0.0 };
                }
                let tr = ta::rma(&ta::true_range(bars), n(0));
                let pdi = ta::zip2(&ta::rma(&pdm, n(0)), &tr, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b });
                let mdi = ta::zip2(&ta::rma(&mdm, n(0)), &tr, |a, b| if b == 0.0 { 0.0 } else { 100.0 * a / b });
                let dx = ta::zip2(&pdi, &mdi, |a, b| if a + b == 0.0 { 0.0 } else { 100.0 * (a - b).abs() / (a + b) });
                StudyOutput {
                    lines: vec![lc("ADX", ta::rma(&dx, n(0)), P::CORAL), lc("+DI", pdi, P::BLUE), lc("−DI", mdi, P::ORANGE)],
                    levels: vec![20.0],
                    range: Some((0.0, 100.0)),
                    ..Default::default()
                }
            }
            Cci => {
                let k = n(0);
                let m = ta::sma(&hlc3, k);
                let mut o = vec![NAN; nb];
                for i in 0..nb {
                    if m[i].is_nan() || i + 1 < k {
                        continue;
                    }
                    let md = hlc3[i + 1 - k..=i].iter().fold(0.0, |a, x| a + (x - m[i]).abs()) / k as f64;
                    o[i] = if md == 0.0 { 0.0 } else { (hlc3[i] - m[i]) / (0.015 * md) };
                }
                out(vec![ln("CCI", o)], &[-100.0, 0.0, 100.0])
            }
            Willr => {
                let (hh, ll) = (ta::highest(&h, n(0)), ta::lowest(&l, n(0)));
                let r = (0..c.len())
                    .map(|i| if hh[i].is_nan() || hh[i] == ll[i] { NAN } else { -100.0 * (hh[i] - c[i]) / (hh[i] - ll[i]) })
                    .collect();
                StudyOutput { lines: vec![ln("%R", r)], levels: vec![-80.0, -50.0, -20.0], range: Some((-100.0, 0.0)), ..Default::default() }
            }
            Mfi => {
                let mut pos = vec![NAN; nb];
                let mut neg = vec![NAN; nb];
                for i in 1..nb.max(1) {
                    let flow = hlc3[i] * v[i];
                    pos[i] = if hlc3[i] > hlc3[i - 1] { flow } else { 0.0 };
                    neg[i] = if hlc3[i] < hlc3[i - 1] { flow } else { 0.0 };
                }
                let r = ta::zip2(&ta::sma(&pos, n(0)), &ta::sma(&neg, n(0)), |a, b| if b == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + a / b) });
                StudyOutput { lines: vec![ln("MFI", r)], levels: vec![20.0, 50.0, 80.0], range: Some((0.0, 100.0)), ..Default::default() }
            }
            Obv => {
                let mut o = vec![0.0; nb];
                for i in 1..nb.max(1) {
                    o[i] = o[i - 1] + if c[i] > c[i - 1] { v[i] } else if c[i] < c[i - 1] { -v[i] } else { 0.0 };
                }
                out(vec![ln("OBV", o)], &[])
            }
            Cmf | ChaikinOsc => {
                let mfv: Vec<f64> = (0..nb)
                    .map(|i| if h[i] == l[i] { 0.0 } else { ((c[i] - l[i]) - (h[i] - c[i])) / (h[i] - l[i]) * v[i] })
                    .collect();
                if kind == ChaikinOsc {
                    let mut adl = vec![0.0; nb];
                    for i in 0..nb {
                        adl[i] = (if i > 0 { adl[i - 1] } else { 0.0 }) + mfv[i];
                    }
                    let r = ta::zip2(&ta::ema(&adl, n(0)), &ta::ema(&adl, n(1)), |a, b| a - b);
                    return out(vec![ln("Chaikin Osc", r)], &[0.0]);
                }
                let r = ta::zip2(&ta::sma(&mfv, n(0)), &ta::sma(&v, n(0)), |a, b| if b == 0.0 { 0.0 } else { a / b });
                out(vec![ln("CMF", r)], &[0.0])
            }
            Roc => {
                let k = n(0);
                let r = (0..c.len()).map(|i| if i >= k && c[i - k] != 0.0 { 100.0 * (c[i] / c[i - k] - 1.0) } else { NAN }).collect();
                out(vec![ln("ROC", r)], &[0.0])
            }
            Mom => out(vec![ln("Mom", ta::change(&c, n(0)))], &[0.0]),
            Ao => {
                let ao = ta::zip2(&ta::sma(&hl2, 5), &ta::sma(&hl2, 34), |a, b| a - b);
                let colors = (0..ao.len()).map(|i| if i > 0 && !ao[i - 1].is_nan() && ao[i] < ao[i - 1] { P::DOWN } else { P::UP }).collect();
                let mut a = line("AO", ao, Some(P::UP), LineStyle::Histogram);
                a.colors = Some(colors);
                out(vec![a], &[0.0])
            }
            Trix => {
                let lg: Vec<f64> = c.iter().map(|x| max2(*x, 1e-12).ln()).collect();
                let e3 = ta::ema(&ta::ema(&ta::ema(&lg, n(0)), n(0)), n(0));
                let r = (0..e3.len())
                    .map(|i| if i > 0 && !e3[i].is_nan() && !e3[i - 1].is_nan() { 10000.0 * (e3[i] - e3[i - 1]) } else { NAN })
                    .collect();
                out(vec![ln("TRIX", r)], &[0.0])
            }
            Aroon => {
                let k = n(0);
                let mut up = vec![NAN; nb];
                let mut dn = vec![NAN; nb];
                if nb > k {
                    for i in k..nb {
                        // Swift's max(by:) / min(by:) over the window's indices.
                        let (mut hi, mut lo) = (i - k, i - k);
                        for j in (i - k + 1)..=i {
                            if h[hi] < h[j] {
                                hi = j;
                            }
                            if l[j] < l[lo] {
                                lo = j;
                            }
                        }
                        up[i] = 100.0 * (k as f64 - (i - hi) as f64) / k as f64;
                        dn[i] = 100.0 * (k as f64 - (i - lo) as f64) / k as f64;
                    }
                }
                StudyOutput { lines: vec![lc("Up", up, P::ORANGE), lc("Down", dn, P::BLUE)], range: Some((0.0, 100.0)), ..Default::default() }
            }
            Hv => {
                let r: Vec<f64> = (0..c.len())
                    .map(|i| if i > 0 && c[i - 1] > 0.0 && c[i] > 0.0 { (c[i] / c[i - 1]).ln() } else { NAN })
                    .collect();
                let s = bars_a_year(bars, intraday, utc_sessions).sqrt();
                out(vec![ln("HV %", ta::stdev(&r, n(0)).iter().map(|x| x * s * 100.0).collect())], &[])
            }
            RelVol => {
                let avg = ta::sma(&v, n(0));
                let rv = (0..v.len())
                    .map(|i| if i > 0 && !avg[i - 1].is_nan() && avg[i - 1] > 0.0 { v[i] / avg[i - 1] } else { NAN })
                    .collect();
                let colors = bars.iter().map(|b| if b.close >= b.open { P::HIST_UP } else { P::HIST_DOWN }).collect();
                let mut a = line("RVol", rv, None, LineStyle::Histogram);
                a.colors = Some(colors);
                out(vec![a], &[1.0])
            }
            Ultimate => {
                let mut bp = vec![NAN; nb];
                let mut tr = vec![NAN; nb];
                for i in 1..nb.max(1) {
                    let lowv = min2(l[i], c[i - 1]);
                    let highv = max2(h[i], c[i - 1]);
                    bp[i] = c[i] - lowv;
                    tr[i] = highv - lowv;
                }
                let avg = |k: usize| ta::zip2(&ta::sma(&bp, k), &ta::sma(&tr, k), |a, b| if b == 0.0 { NAN } else { a / b });
                let (a1, a2, a3) = (avg(n(0)), avg(n(1)), avg(n(2)));
                let uo = (0..a1.len())
                    .map(|i| {
                        if a3[i].is_nan() || a2[i].is_nan() || a1[i].is_nan() {
                            NAN
                        } else {
                            100.0 * (4.0 * a1[i] + 2.0 * a2[i] + a3[i]) / 7.0
                        }
                    })
                    .collect();
                StudyOutput { lines: vec![ln("UO", uo)], levels: vec![30.0, 50.0, 70.0], range: Some((0.0, 100.0)), ..Default::default() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volatility_is_a_years_whatever_the_bars() {
        let bars = |gap: f64| (0..60).map(|i| i as f64 * gap).map(|t| Bar { time: t, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 0.0 }).collect::<Vec<_>>();
        const H: f64 = 3600.0;
        let year = |gap: f64, intraday: bool, always: bool| bars_a_year(&bars(gap), intraday, always);
        assert_eq!((year(H, true, false), year(H / 12.0, true, false), year(H, true, true)), (1638.0, 19656.0, 8760.0));
        assert_eq!((year(24.0 * H, false, false), year(24.0 * H, false, true), year(168.0 * H, false, false), year(730.5 * H, false, true)), (252.0, 365.0, 52.0, 12.0));
    }
}
