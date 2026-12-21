//! Net dollar volume (NetVolume.swift): volume turned into dollars (volume × typical price) so different assets add
//! up; signed by side for portfolios; a coin's volume summed across venues with a wash-trade filter.

use crate::expr::bucket;
use crate::model::Interval;
use crate::ta::max2;
use crate::Bar;
use chrono_tz::Tz;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Net,
    Gross,
    Holdings,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetVolumeOptions {
    pub mode: Mode,
    /// Crypto: sum every venue's volume (off: the chart's own feed only).
    pub all_venues: bool,
    pub perps: bool,
    pub drop_outliers: bool,
    pub excluded: Vec<String>,
}

impl Default for NetVolumeOptions {
    fn default() -> Self {
        NetVolumeOptions { mode: Mode::Net, all_venues: true, perps: false, drop_outliers: true, excluded: vec![] }
    }
}

/// Times are keyed by their f64 bits.
pub type Series = HashMap<u64, f64>;

pub fn dollars(b: &Bar) -> f64 {
    b.volume * (b.high + b.low + b.close) / 3.0
}

/// Net (signed by side) and gross sums over the legs.
pub fn combine(legs: &[Series], signs: &[f64]) -> (Series, Series) {
    let (mut net, mut gross) = (Series::new(), Series::new());
    for (i, l) in legs.iter().enumerate() {
        for (t, v) in l {
            *net.entry(*t).or_insert(0.0) += signs[i] * v;
            *gross.entry(*t).or_insert(0.0) += v;
        }
    }
    (net, gross)
}

/// Multiplies by the FX rate of each time (the last one at or before it).
pub fn convert(dv: &Series, fx: &[Bar], interval: Interval, tz: Tz) -> Series {
    let mut rates: Vec<(f64, f64)> = fx.iter().map(|b| (bucket(b.time, interval, tz), b.close)).collect();
    // Swift's sort isn't stable for equal times; feeds have no duplicate times after cleaning.
    rates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if rates.is_empty() {
        return dv.clone();
    }
    dv.iter()
        .map(|(t, v)| {
            let tt = f64::from_bits(*t);
            let r = rates.iter().rev().find(|x| x.0 <= tt).map(|x| x.1).unwrap_or(rates[0].1);
            (*t, v * r)
        })
        .collect()
}

/// Swift's `sorted()` of doubles: below 64 elements an insertion sort with `<` (so a NaN stays where it was, as in
/// Swift), otherwise a stable sort (the same order without NaNs).
pub fn swift_sorted(a: &[f64]) -> Vec<f64> {
    let mut s = a.to_vec();
    if s.len() < 64 {
        for i in 1..s.len() {
            let x = s[i];
            let mut j = i;
            while j > 0 && x < s[j - 1] {
                s[j] = s[j - 1];
                j -= 1;
            }
            s[j] = x;
        }
    } else {
        s.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    }
    s
}

pub fn median(a: &[f64]) -> f64 {
    let s = swift_sorted(a);
    if s.is_empty() {
        return 0.0;
    }
    if s.len() % 2 == 1 { s[s.len() / 2] } else { (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0 }
}

/// Sums the venues per time (in venue order), leaving out a venue's bar whose log(dollar volume ÷ range) is more than
/// 3 robust standard deviations (1.4826 × MAD, at least 0.25) above the venues' median then. Returns the sum and the
/// bars dropped per venue.
pub fn filtered(data: &BTreeMap<String, HashMap<u64, (f64, f64)>>, drop_outliers: bool) -> (Series, BTreeMap<String, usize>) {
    let mut times: Vec<u64> = data.values().flat_map(|m| m.keys().copied()).collect();
    times.sort();
    times.dedup();
    let (mut sum, mut dropped) = (Series::new(), BTreeMap::new());
    for t in times {
        let here: Vec<(&String, (f64, f64))> = data.iter().filter_map(|(v, m)| m.get(&t).map(|e| (v, *e))).collect();
        let mut drop: Vec<&String> = vec![];
        if drop_outliers && here.len() >= 3 {
            let x: Vec<(&String, f64)> =
                here.iter().filter(|e| e.1 .0 > 0.0).map(|e| (e.0, e.1 .0.ln() - max2(e.1 .1, 1e-4).ln())).collect();
            if x.len() >= 3 {
                let med = median(&x.iter().map(|e| e.1).collect::<Vec<_>>());
                let mad = median(&x.iter().map(|e| (e.1 - med).abs()).collect::<Vec<_>>());
                let sigma = max2(1.4826 * mad, 0.25);
                drop = x.iter().filter(|e| e.1 > med + 3.0 * sigma).map(|e| e.0).collect();
            }
        }
        for (v, e) in here {
            if drop.contains(&v) {
                *dropped.entry(v.clone()).or_insert(0) += 1;
            } else {
                *sum.entry(t).or_insert(0.0) += e.0;
            }
        }
    }
    (sum, dropped)
}

// MARK: - Options as saved, venue reports, and the indicator's lines

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Net => "net",
            Mode::Gross => "gross",
            Mode::Holdings => "holdings",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Mode::Net => "Net (long − short)",
            Mode::Gross => "Gross",
            Mode::Holdings => "By Holding",
        }
    }
    pub fn from_name(s: &str) -> Option<Mode> {
        [Mode::Net, Mode::Gross, Mode::Holdings].into_iter().find(|m| m.name() == s)
    }
}

impl NetVolumeOptions {
    /// The Swift shape (Study.nv): `{"mode","allVenues","perps","dropOutliers","excluded"}`; missing keys keep defaults.
    pub fn from_json(v: &serde_json::Value) -> NetVolumeOptions {
        let d = NetVolumeOptions::default();
        let b = |k: &str, x: bool| v.get(k).and_then(serde_json::Value::as_bool).unwrap_or(x);
        NetVolumeOptions {
            mode: v.get("mode").and_then(serde_json::Value::as_str).and_then(Mode::from_name).unwrap_or(d.mode),
            all_venues: b("allVenues", d.all_venues),
            perps: b("perps", d.perps),
            drop_outliers: b("dropOutliers", d.drop_outliers),
            excluded: v.get("excluded").and_then(serde_json::Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or(d.excluded),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"mode": self.mode.name(), "allVenues": self.all_venues, "perps": self.perps, "dropOutliers": self.drop_outliers, "excluded": self.excluded})
    }

    /// What the venue sums depend on (the mode only picks among them).
    pub fn data_key(&self, symbol: &str, interval: Interval) -> String {
        format!("{}|{}|{}|{}|{}|{}", symbol, interval.name(), self.all_venues, self.perps, self.drop_outliers, self.excluded.join(","))
    }
}

/// Which venues were counted for a coin, left out by hand, and how many bars the filter dropped per venue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VenueReport {
    pub coin: String,
    pub counted: Vec<String>,
    pub left_out: Vec<String>,
    pub filtered: BTreeMap<String, usize>,
}

/// The legs added up (NetVolumeService.Series): net, gross, each holding signed by side, and the venue reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetVolumeData {
    pub net: Series,
    pub gross: Series,
    pub holdings: Vec<(String, Series)>,
    pub venues: Vec<VenueReport>,
}

impl NetVolumeData {
    /// "5 venues · 3 filtered" (None without venue reports), and the per-coin detail lines.
    pub fn note(&self) -> Option<(String, String)> {
        if self.venues.is_empty() {
            return None;
        }
        let filtered: usize = self.venues.iter().map(|r| r.filtered.values().sum::<usize>()).sum();
        let mut names: Vec<&String> = self.venues.iter().flat_map(|r| r.counted.iter()).collect();
        names.sort();
        names.dedup();
        let n = names.len();
        let note = format!("{n} venue{}", if n == 1 { "" } else { "s" }) + &if filtered > 0 { format!(" · {filtered} filtered") } else { String::new() };
        let detail = self
            .venues
            .iter()
            .map(|r| {
                let mut line = format!("{}: {}", r.coin, if r.counted.is_empty() { "no venue".to_string() } else { r.counted.join(", ") });
                if !r.left_out.is_empty() {
                    line += &format!("; left out: {}", r.left_out.join(", "));
                }
                if !r.filtered.is_empty() {
                    line += &format!("; filtered: {}", r.filtered.iter().map(|(k, v)| format!("{k} ({v} bars)")).collect::<Vec<_>>().join(", "));
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n");
        Some((note, detail))
    }

    pub fn to_json(&self) -> serde_json::Value {
        let ser = |s: &Series| {
            let mut v: Vec<(f64, f64)> = s.iter().map(|(t, x)| (f64::from_bits(*t), *x)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            serde_json::json!({"t": v.iter().map(|x| x.0).collect::<Vec<_>>(), "v": v.iter().map(|x| x.1).collect::<Vec<_>>()})
        };
        serde_json::json!({
            "net": ser(&self.net),
            "gross": ser(&self.gross),
            "holdings": self.holdings.iter().map(|(n, s)| serde_json::json!({"name": n, "series": ser(s)})).collect::<Vec<_>>(),
            "venues": self.venues.iter().map(|r| serde_json::json!({"coin": r.coin, "counted": r.counted, "leftOut": r.left_out, "filtered": r.filtered})).collect::<Vec<_>>(),
            "note": self.note().map(|n| n.0),
            "detail": self.note().map(|n| n.1),
        })
    }
}

/// The indicator's lines on the chart's bars (NetVolumeService.output): until the venues are in (`data` None), the
/// chart's own dollar volume. Net / gross as a histogram (red below zero); by holding, a line per holding.
pub fn output(opts: &NetVolumeOptions, color: &str, data: Option<&NetVolumeData>, bars: &[Bar], interval: Interval, tz: Tz, own_name: &str) -> crate::indicators::StudyOutput {
    use crate::indicators::{LineStyle, StudyLine, StudyOutput};
    use crate::theme::palette;
    let times: Vec<u64> = bars.iter().map(|b| bucket(b.time, interval, tz).to_bits()).collect();
    let aligned = |m: &Series| -> Vec<f64> { times.iter().map(|t| m.get(t).copied().unwrap_or(f64::NAN)).collect() };
    let own: Vec<f64> = bars.iter().map(dollars).collect();
    let line = |name: &str, values: Vec<f64>, color: &str, style: LineStyle, colors: Option<Vec<&'static str>>| StudyLine {
        name: name.into(),
        values,
        color: color.into(),
        style,
        width: 1.3,
        colors,
        hidden: false,
    };
    let lines = match opts.mode {
        Mode::Net | Mode::Gross => {
            let v = data.map(|d| aligned(if opts.mode == Mode::Net { &d.net } else { &d.gross })).unwrap_or(own);
            // Per-bar colors only where a bar is negative (the line's color otherwise, so a color change applies).
            let colors = v.iter().any(|x| *x < 0.0).then(|| v.iter().map(|x| if *x < 0.0 { palette::DOWN } else { palette::BLUE }).collect());
            let colors = if color.eq_ignore_ascii_case(palette::BLUE) { colors } else { None };
            vec![line(if opts.mode == Mode::Net { "Net $" } else { "Gross $" }, v, color, LineStyle::Histogram, colors)]
        }
        Mode::Holdings => match data.filter(|d| !d.holdings.is_empty()) {
            Some(d) => d
                .holdings
                .iter()
                .enumerate()
                .map(|(i, (n, s))| line(n, aligned(s), if i == 0 { color } else { palette::SERIES[i % palette::SERIES.len()] }, LineStyle::Line, None))
                .collect(),
            None => vec![line(own_name, own, color, LineStyle::Line, None)],
        },
    };
    StudyOutput { lines, levels: vec![0.0], ..Default::default() }
}

// MARK: - The Mac and iPhone's steps (NetVolumeService: Swift fetches, these do the rest)

/// A leg: a portfolio holding with its side and the FX pair into the base currency, or the symbol itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    pub name: String,
    pub symbol: String,
    pub sign: f64,
    pub fx: Option<String>,
}

/// A portfolio holding as the legs need it: symbol, short, currency.
pub type HoldingRef<'a> = (&'a str, bool, Option<&'a str>);

/// The legs of a portfolio (`Some((holdings, base))`) or of the symbol itself.
pub fn legs(symbol: &str, portfolio: Option<(&[HoldingRef], &str)>) -> Vec<Leg> {
    let Some((holdings, base)) = portfolio else {
        return vec![Leg { name: crate::symbols::display(symbol), symbol: symbol.to_string(), sign: 1.0, fx: None }];
    };
    let base = base.to_uppercase();
    holdings
        .iter()
        .map(|(sym, short, cur)| {
            let fx = cur.map(str::to_uppercase).filter(|c| !c.is_empty() && *c != base).map(|c| format!("FX:{c}{base}"));
            Leg { name: crate::symbols::display(sym), symbol: sym.to_string(), sign: if *short { -1.0 } else { 1.0 }, fx }
        })
        .collect()
}

/// A crypto market as the venue plan needs it.
pub struct PairRef<'a> {
    pub venue: &'a str,
    pub title: &'a str,
    pub base: &'a str,
    pub quote: &'a str,
    pub perp: bool,
    pub symbol: &'a str,
}

/// Whether a venue is left out by hand: an excluded entry matches its code or its title, in any case ("okx", "OKX",
/// "Coinbase", "coinbase"). The one rule on every platform.
pub fn is_excluded(excluded: &[String], code: &str, title: &str) -> bool {
    excluded.iter().any(|x| x.eq_ignore_ascii_case(code) || x.eq_ignore_ascii_case(title))
}

/// Which markets to read for a coin (USD and dollar-stablecoin markets, perpetuals if asked), named "Kraken" /
/// "OKX perp", and the venues left out by hand (`is_excluded`: code or title, any case).
pub fn venue_plan(pairs: &[PairRef], base: &str, o: &NetVolumeOptions) -> (Vec<(String, String)>, Vec<String>) {
    let (mut fetch, mut left_out) = (vec![], vec![]);
    for p in pairs.iter().filter(|p| p.base == base && ["USD", "USDT", "USDC"].contains(&p.quote) && (o.perps || !p.perp)) {
        let name = format!("{}{}", p.title, if p.perp { " perp" } else { "" });
        if is_excluded(&o.excluded, p.venue, p.title) {
            left_out.push(name);
        } else {
            fetch.push((name, p.symbol.to_string()));
        }
    }
    (fetch, left_out)
}

/// A leg's own dollar volume per bucketed time.
pub fn own_dollars(bars: &[Bar], interval: Interval, tz: Tz) -> Series {
    let mut dv = Series::new();
    for b in bars {
        *dv.entry(bucket(b.time, interval, tz).to_bits()).or_insert(0.0) += dollars(b);
    }
    dv
}

/// The venues' bars (None: the fetch failed) summed per time with the wash-trade filter: the sum, the venues
/// counted (any bars at all), and the bars dropped per venue. Two markets of one venue (USD and USDT, both named
/// "Kraken") add up under that name; the venue's range at a time is its first market's (the filter's input).
pub fn venue_sum(fetched: &[(String, Option<Vec<Bar>>)], interval: Interval, tz: Tz, drop_outliers: bool) -> (Series, Vec<String>, BTreeMap<String, usize>) {
    let mut data: BTreeMap<String, HashMap<u64, (f64, f64)>> = BTreeMap::new();
    for (name, bars) in fetched {
        let Some(bars) = bars.as_ref().filter(|b| !b.is_empty()) else { continue };
        let mut m = HashMap::new();
        for b in bars.iter().filter(|b| b.close > 0.0) {
            m.insert(bucket(b.time, interval, tz).to_bits(), (dollars(b), (b.high - b.low) / b.close));
        }
        let e = data.entry(name.clone()).or_default();
        for (t, (d, r)) in m {
            e.entry(t).or_insert((0.0, r)).0 += d;
        }
    }
    let (sum, dropped) = filtered(&data, drop_outliers);
    (sum, data.keys().cloned().collect(), dropped)
}

/// Net, gross, and each leg signed by side.
pub fn assemble(per_leg: &[Series], legs: &[Leg]) -> (Series, Series, Vec<(String, Series)>) {
    let signs: Vec<f64> = legs.iter().map(|l| l.sign).collect();
    let (net, gross) = combine(per_leg, &signs);
    let holdings = legs.iter().zip(per_leg).map(|(l, s)| (l.name.clone(), s.iter().map(|(t, v)| (*t, v * l.sign)).collect())).collect();
    (net, gross, holdings)
}

/// Where a line's values come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Net,
    Gross,
    Holding(usize),
    /// The chart's own dollar volume, bar by bar.
    Own,
    /// The chart's own dollar volume per bucketed time (the first bar's), lined up on the bars.
    OwnFirst,
}

/// A line of the indicator as the Mac and iPhone draw it: name, color, histogram (then every bar is colored:
/// `palette::DOWN` below zero, the line's color otherwise), and where its values come from.
#[derive(Clone, Debug, PartialEq)]
pub struct LineSpec {
    pub name: String,
    pub color: String,
    pub histogram: bool,
    pub source: Source,
}

/// NetVolumeService.output's lines: net / gross as a histogram; by holding, a line per holding (none when the loaded
/// data has none). Until the data is in (`holdings` None), the chart's own dollar volume.
pub fn line_specs(opts: &NetVolumeOptions, color: &str, holdings: Option<&[String]>, loaded: bool, symbol: &str) -> Vec<LineSpec> {
    use crate::theme::palette;
    let spec = |name: String, color: &str, histogram: bool, source: Source| LineSpec { name, color: color.to_string(), histogram, source };
    match opts.mode {
        Mode::Net | Mode::Gross => {
            let net = opts.mode == Mode::Net;
            let source = if !loaded { Source::Own } else if net { Source::Net } else { Source::Gross };
            vec![spec(if net { "Net $" } else { "Gross $" }.into(), color, true, source)]
        }
        Mode::Holdings => match holdings.filter(|_| loaded) {
            Some(hs) => hs
                .iter()
                .enumerate()
                .map(|(i, n)| spec(n.clone(), if i == 0 { color } else { palette::SERIES[i % palette::SERIES.len()] }, false, Source::Holding(i)))
                .collect(),
            None => vec![spec(crate::symbols::display(symbol), color, false, Source::OwnFirst)],
        },
    }
}

/// A line's values on the chart's bars: the series' value at each bar's bucketed time (NaN where it has none), or
/// the chart's own dollar volume.
pub fn line_values(bars: &[Bar], interval: Interval, tz: Tz, source: Source, series: Option<&Series>) -> Vec<f64> {
    let own = || bars.iter().map(dollars);
    let times = || bars.iter().map(|b| bucket(b.time, interval, tz).to_bits());
    match (source, series) {
        (Source::Own, _) => own().collect(),
        (Source::OwnFirst, _) => {
            let mut m = Series::new();
            for (t, v) in times().zip(own()) {
                m.entry(t).or_insert(v);
            }
            times().map(|t| m[&t]).collect()
        }
        (_, Some(s)) => times().map(|t| s.get(&t).copied().unwrap_or(f64::NAN)).collect(),
        (_, None) => vec![f64::NAN; bars.len()],
    }
}
