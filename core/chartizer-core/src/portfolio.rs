//! Portfolios as symbols (Portfolio.swift). A portfolio is a starting composition (holdings with weights, long or short)
//! bought at a start date with a starting value; "PF:NAME" charts what it's worth from then on, "PFGEO:NAME" the
//! weighted geometric-mean index of the same holdings.
//!
//! Value model (true buy-and-hold): on the first bar, at its open, each holding gets weight × value of shares; the
//! weights then drift with prices. A short's proceeds are held as cash. Unallocated weight is cash too (no interest).
//! Rebalancing resets the shares to the target weights at the open of the period's first bar. Dividends, when on, are
//! paid into cash on the ex-date (owed by shorts). Holdings in another currency are converted at each bar's FX rate.
//! Markets with different calendars are forward-filled. High and low are bounds.

use crate::bars::resample;
use crate::expr::{bucket, Expr};
use crate::model::Interval;
use crate::ta::{max2, min2};
use crate::Bar;
use chrono::{Datelike, TimeZone, Utc};
use chrono_tz::Tz;
use std::collections::HashMap;

pub const PREFIX: &str = "PF:";
pub const GEO_PREFIX: &str = "PFGEO:";
pub const DEFAULT_START_VALUE: f64 = 10_000.0;

fn names() -> &'static std::sync::RwLock<std::collections::HashMap<String, String>> {
    static N: std::sync::OnceLock<std::sync::RwLock<std::collections::HashMap<String, String>>> = std::sync::OnceLock::new();
    N.get_or_init(Default::default)
}

/// The names the user gave the portfolios, by their symbol name ("SIXTY_FORTY" -> "Sixty Forty"): rows and the
/// chart show a portfolio by its own name, not its symbol (`symbols::display`). Set with the book
/// (chartizer_data::set_portfolios).
pub fn set_names<'a>(list: impl IntoIterator<Item = &'a str>) {
    let m = list.into_iter().map(|n| (Portfolio::symbol_name(n), n.to_string())).collect();
    if let Ok(mut w) = names().write() {
        *w = m;
    }
}

/// The name of the portfolio "PF:NAME" or "PFGEO:NAME" charts, when one by that name is known.
pub fn name_of(symbol: &str) -> Option<(String, bool)> {
    let u = symbol.trim().to_uppercase();
    let (key, geo) = match u.strip_prefix(GEO_PREFIX) {
        Some(k) => (k, true),
        None => (u.strip_prefix(PREFIX)?, false),
    };
    names().read().ok()?.get(key).map(|n| (n.clone(), geo))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Holding {
    pub symbol: String,
    /// Percent of the starting value (positive; `short` says which side).
    pub weight: f64,
    pub short: bool,
    /// Currency it trades in, when not the portfolio's base currency; None = base.
    pub currency: Option<String>,
}

impl Holding {
    pub fn sign(&self) -> f64 {
        if self.short { -1.0 } else { 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rebalance {
    Never,
    Monthly,
    Quarterly,
    Yearly,
}

impl Rebalance {
    pub const ALL: [Rebalance; 4] = [Rebalance::Never, Rebalance::Monthly, Rebalance::Quarterly, Rebalance::Yearly];
    pub fn name(self) -> &'static str {
        match self {
            Rebalance::Never => "never",
            Rebalance::Monthly => "monthly",
            Rebalance::Quarterly => "quarterly",
            Rebalance::Yearly => "yearly",
        }
    }
    pub fn from_name(s: &str) -> Option<Rebalance> {
        Self::ALL.into_iter().find(|r| r.name() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Portfolio {
    pub name: String,
    pub holdings: Vec<Holding>,
    pub start: f64,
    pub start_value: f64,
    pub rebalance: Rebalance,
    pub dividends: bool,
    pub base: String,
}

impl Portfolio {
    /// The symbol it's charted as: letters, digits and _ only (a "-" would read as a formula), at most 24.
    pub fn symbol_name(name: &str) -> String {
        // Per Swift Character (a letter or digit keeps its combining marks), as Portfolio.symbolName.
        let s: String = crate::swift_json::characters(&name.to_uppercase())
            .into_iter()
            .map(|c| {
                let f = c.chars().next().unwrap_or('_');
                if f.is_alphabetic() || f.is_numeric() { c } else { "_".to_string() }
            })
            .collect();
        crate::swift_json::characters(s.trim_matches('_')).into_iter().take(24).collect()
    }
    pub fn symbol(&self) -> String {
        format!("{PREFIX}{}", Self::symbol_name(&self.name))
    }
    pub fn geo_symbol(&self) -> String {
        format!("{GEO_PREFIX}{}", Self::symbol_name(&self.name))
    }
    pub fn is_portfolio(s: &str) -> bool {
        let u = s.to_uppercase();
        u.starts_with(PREFIX) || u.starts_with(GEO_PREFIX)
    }
    pub fn long_weight(&self) -> f64 {
        self.holdings.iter().filter(|h| !h.short).fold(0.0, |a, h| a + h.weight)
    }
    pub fn short_weight(&self) -> f64 {
        self.holdings.iter().filter(|h| h.short).fold(0.0, |a, h| a + h.weight)
    }
    /// Cash at the start, in percent: what longs don't use plus what shorts bring in.
    pub fn cash_weight(&self) -> f64 {
        100.0 - self.long_weight() + self.short_weight()
    }
    /// The weight a new holding starts with: what longs leave, at least 1 % (Swift's max / min).
    pub fn new_holding_weight(&self) -> f64 {
        max2(1.0, min2(100.0, 100.0 - self.long_weight()))
    }

    /// Problems that keep it from being charted.
    pub fn problems(&self) -> Vec<&'static str> {
        let mut p = vec![];
        if Self::symbol_name(&self.name).is_empty() {
            p.push("Give it a name (letters and digits).");
        }
        if self.holdings.is_empty() {
            p.push("Add at least one holding.");
        }
        // Swift's CharacterSet.whitespaces: tab and the space separators, not newlines.
        if self.holdings.iter().any(|h| crate::watchlist::swift_trim(&h.symbol).is_empty()) {
            p.push("Every holding needs a symbol.");
        }
        if self.holdings.iter().any(|h| Self::is_portfolio(&h.symbol) || Expr::parse(&h.symbol).is_some()) {
            p.push("Holdings are plain symbols (not portfolios or formulas).");
        }
        if self.holdings.iter().any(|h| !(h.weight > 0.0)) {
            p.push("Every weight must be above 0 %.");
        }
        if self.long_weight() > 100.0001 {
            p.push("Longs add up to more than 100 % (no leverage).");
        }
        if !(self.start_value > 0.0) {
            p.push("The starting value must be above 0.");
        }
        p
    }
}

/// Tidied as the editor's Save does: base upper-case (USD when empty), symbols trimmed and upper-cased, an empty
/// currency is none. Trims Swift's CharacterSet.whitespaces (tab and space separators, not newlines).
pub fn normalize(p: &mut Portfolio) {
    let trim = crate::watchlist::swift_trim;
    p.base = trim(&p.base).to_uppercase();
    if p.base.is_empty() {
        p.base = "USD".into();
    }
    for h in &mut p.holdings {
        h.symbol = trim(&h.symbol).to_uppercase();
        h.currency = h.currency.as_deref().map(|c| trim(c).to_string()).filter(|c| !c.is_empty());
    }
}

/// The editor's "Now" figures for one holding: weight at the start ("−40.0 %"), weight now ("38.2 %"), P&L since the
/// start ("+12.34", "–" when unknown) and whether it's up, as C printf formats them.
pub fn editor_row(h: &Holding, weight_now: Option<f64>, pnl: Option<f64>) -> (String, String, String, bool) {
    let start = format!("{}{} %", if h.short { "−" } else { "" }, crate::format::printf_f(h.weight, 1, false));
    let wn = weight_now.unwrap_or(0.0) * 100.0;
    // A short's weight now is negative: the same "−" as its start weight, not a hyphen.
    let now = format!("{}{} %", if wn < 0.0 { "−" } else { "" }, crate::format::printf_f(wn.abs(), 1, false));
    let signed = |v: f64| format!("{}{}", if v >= 0.0 { "+" } else { "−" }, crate::format::printf_f(v.abs(), 2, false));
    (start, now, pnl.map(signed).unwrap_or_else(|| "–".into()), pnl.unwrap_or(0.0) >= 0.0)
}

/// "12345.67 (+23.46 %)": the value now and the return since the start.
pub fn value_line(v: f64, start: f64) -> String {
    let f = crate::format::printf_f;
    format!("{} ({}{} %)", f(v, 2, false), if v >= start { "+" } else { "" }, f((v / start - 1.0) * 100.0, 2, false))
}

/// A dividend: ex-date and amount per share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dividend {
    pub time: f64,
    pub value: Option<f64>,
}

/// What the engine reads, per holding (in holdings order).
pub struct Input {
    pub bars: Vec<Vec<Bar>>,
    /// Per holding, None = base currency.
    pub fx: Vec<Option<Vec<Bar>>>,
    pub dividends: Vec<Vec<Dividend>>,
}

/// Where the holdings stand after a bar: what an intraday series starts from, so it continues the daily one.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub shares: Vec<f64>,
    pub cash: f64,
    pub paid: Vec<f64>,
    pub geo_base: Vec<f64>,
    pub period: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortfolioResult {
    /// Value; volume = gross dollar volume of the holdings.
    pub bars: Vec<Bar>,
    /// The geometric-mean index.
    pub geometric: Vec<Bar>,
    /// Each holding's weight (signed, of the value) at each bar's close.
    pub weights: Vec<Vec<f64>>,
    /// Each holding's profit or loss since the start, in the base currency, at the last bar.
    pub pnl: Vec<f64>,
    pub cash: f64,
    pub started_at: Option<f64>,
    pub rebalances: Vec<f64>,
    pub interval: Interval,
    /// Shares held after the last bar, and each holding's FX rate then (1 in the base currency).
    pub shares: Vec<f64>,
    pub fx_rates: Vec<f64>,
    /// The holdings after each bar.
    pub states: Vec<State>,
}

impl PortfolioResult {
    fn new(interval: Interval) -> Self {
        PortfolioResult {
            bars: vec![],
            geometric: vec![],
            weights: vec![],
            pnl: vec![],
            cash: 0.0,
            started_at: None,
            rebalances: vec![],
            interval,
            shares: vec![],
            fx_rates: vec![],
            states: vec![],
        }
    }
}

/// The rebalancing period a time falls in (calendar months in `tz`).
pub fn period(t: f64, r: Rebalance, tz: Tz) -> i64 {
    let d = Utc.timestamp_opt(t.floor() as i64, 0).unwrap().with_timezone(&tz);
    let (y, m) = (d.year() as i64, d.month() as i64);
    match r {
        Rebalance::Never => 0,
        Rebalance::Monthly => y * 12 + m,
        Rebalance::Quarterly => y * 4 + (m - 1) / 3,
        Rebalance::Yearly => y,
    }
}

fn by_bucket(b: &[Bar], iv: Interval, tz: Tz) -> HashMap<u64, Bar> {
    let mut m = HashMap::with_capacity(b.len());
    for x in b {
        m.insert(bucket(x.time, iv, tz).to_bits(), *x);
    }
    m
}

/// Builds the series. `tz`: the zone daily bars are matched by date in (the device's in the app). `resume`: given the
/// first time every holding has a price, the state to start from (None: buy at the start).
pub fn build(p: &Portfolio, input: &Input, interval: Interval, tz: Tz, resume: Option<&dyn Fn(f64) -> Option<State>>) -> PortfolioResult {
    let n = p.holdings.len();
    let mut out = PortfolioResult::new(interval);
    if n == 0 || input.bars.len() != n {
        return out;
    }
    let series: Vec<HashMap<u64, Bar>> = input.bars.iter().map(|b| by_bucket(b, interval, tz)).collect();
    let fx: Vec<Option<HashMap<u64, Bar>>> = input.fx.iter().map(|f| f.as_ref().map(|b| by_bucket(b, interval, tz))).collect();
    let from = if interval.is_intraday() { p.start } else { bucket(p.start, interval, tz) };
    let mut times: Vec<f64> = series.iter().flat_map(|s| s.keys().map(|k| f64::from_bits(*k))).filter(|t| *t >= from).collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    times.dedup();
    let mut last: Vec<Option<Bar>> = vec![None; n];
    let mut last_fx = vec![1.0; n];
    let first_t = times.first().copied().unwrap_or(f64::INFINITY);
    for k in 0..n {
        let before = |m: &HashMap<u64, Bar>, incl: bool| {
            m.iter()
                .filter(|(t, _)| if incl { f64::from_bits(**t) <= first_t } else { f64::from_bits(**t) < first_t })
                .max_by(|a, b| f64::from_bits(*a.0).partial_cmp(&f64::from_bits(*b.0)).unwrap())
                .map(|(_, b)| *b)
        };
        if let Some(b) = before(&series[k], false) {
            last[k] = Some(b);
        }
        if let Some(f) = &fx[k] {
            if let Some(b) = before(f, true) {
                last_fx[k] = b.close;
            }
        }
    }
    let mut shares = vec![0.0; n];
    let mut paid = vec![0.0; n];
    let mut cash = 0.0;
    let mut started = false;
    let mut cur_period = 0i64;
    let mut geo_base = vec![0.0; n];
    let mut prev_t: Option<f64> = None;
    let w: Vec<f64> = p.holdings.iter().map(|h| h.weight / 100.0).collect();
    let sg: Vec<f64> = p.holdings.iter().map(|h| h.sign()).collect();

    let set_shares = |v: f64, px: &[f64], started: bool, shares: &mut Vec<f64>, paid: &mut Vec<f64>, cash: &mut f64| {
        *cash = v;
        for k in 0..n {
            let s = w[k] * v / px[k];
            let delta = s - if started { shares[k] } else { 0.0 };
            paid[k] += delta * px[k];
            shares[k] = s;
            *cash -= sg[k] * s * px[k];
        }
    };
    let sum = |f: &dyn Fn(usize) -> f64| (0..n).fold(0.0, |a, k| a + f(k));
    let prod = |f: &dyn Fn(usize) -> f64| (0..n).fold(1.0, |a, k| a * f(k));

    for &t in &times {
        let tb = t.to_bits();
        let (mut o, mut h, mut l, mut c) = (vec![f64::NAN; n], vec![f64::NAN; n], vec![f64::NAN; n], vec![f64::NAN; n]);
        let mut dv = vec![0.0; n];
        for k in 0..n {
            if let Some(f) = &fx[k] {
                if let Some(b) = f.get(&tb) {
                    if b.close > 0.0 {
                        last_fx[k] = b.close;
                    }
                }
            }
            let r = if fx[k].is_none() { 1.0 } else { last_fx[k] };
            if let Some(b) = series[k].get(&tb) {
                o[k] = b.open * r;
                h[k] = b.high * r;
                l[k] = b.low * r;
                c[k] = b.close * r;
                dv[k] = b.volume * (b.high + b.low + b.close) / 3.0 * r;
                last[k] = Some(*b);
            } else if let Some(b) = last[k] {
                o[k] = b.close * r;
                h[k] = o[k];
                l[k] = o[k];
                c[k] = o[k];
            }
        }
        if o.iter().any(|x| x.is_nan() || *x <= 0.0) {
            continue; // not every holding has a price yet
        }
        if !started {
            if let Some(st) = resume.and_then(|f| f(t)) {
                shares = st.shares;
                cash = st.cash;
                paid = st.paid;
                geo_base = st.geo_base;
                cur_period = st.period;
                started = true;
                out.started_at = Some(t);
            }
        }
        if !started {
            set_shares(p.start_value, &o, started, &mut shares, &mut paid, &mut cash);
            geo_base = o.clone();
            started = true;
            out.started_at = Some(t);
            cur_period = period(t, p.rebalance, tz);
        } else {
            if p.dividends {
                if let Some(pt) = prev_t {
                    for k in 0..n {
                        let r = if fx[k].is_none() { 1.0 } else { last_fx[k] };
                        for e in &input.dividends[k] {
                            let et = bucket(e.time, interval, tz);
                            if et > pt && et <= t {
                                cash += sg[k] * shares[k] * e.value.unwrap_or(0.0) * r;
                            }
                        }
                    }
                }
            }
            let per = period(t, p.rebalance, tz);
            if p.rebalance != Rebalance::Never && per != cur_period {
                let v = cash + sum(&|k| sg[k] * shares[k] * o[k]);
                set_shares(v, &o, started, &mut shares, &mut paid, &mut cash);
                out.rebalances.push(t);
                cur_period = per;
            }
        }
        let value = |px: &[f64]| cash + sum(&|k| sg[k] * shares[k] * px[k]);
        let hi = cash + sum(&|k| if sg[k] > 0.0 { shares[k] * h[k] } else { -shares[k] * l[k] });
        let lo = cash + sum(&|k| if sg[k] > 0.0 { shares[k] * l[k] } else { -shares[k] * h[k] });
        let (vo, vc) = (value(&o), value(&c));
        out.bars.push(Bar {
            time: t,
            open: vo,
            high: max2(max2(hi, vo), vc),
            low: min2(min2(lo, vo), vc),
            close: vc,
            volume: dv.iter().fold(0.0, |a, b| a + b),
        });
        out.weights.push((0..n).map(|k| if vc == 0.0 { 0.0 } else { sg[k] * shares[k] * c[k] / vc }).collect());
        let geo = |px: &[f64]| p.start_value * prod(&|k| (px[k] / geo_base[k]).powf(sg[k] * w[k]));
        let gh = p.start_value * prod(&|k| (if sg[k] > 0.0 { h[k] } else { l[k] } / geo_base[k]).powf(sg[k] * w[k]));
        let gl = p.start_value * prod(&|k| (if sg[k] > 0.0 { l[k] } else { h[k] } / geo_base[k]).powf(sg[k] * w[k]));
        let (go, gc) = (geo(&o), geo(&c));
        out.geometric.push(Bar { time: t, open: go, high: max2(max2(gh, go), gc), low: min2(min2(gl, go), gc), close: gc, volume: 0.0 });
        out.pnl = (0..n).map(|k| sg[k] * (shares[k] * c[k] - paid[k])).collect();
        out.states.push(State { shares: shares.clone(), cash, paid: paid.clone(), geo_base: geo_base.clone(), period: cur_period });
        prev_t = Some(t);
    }
    out.cash = cash;
    out.shares = shares;
    out.fx_rates = (0..n).map(|k| if fx[k].is_none() { 1.0 } else { last_fx[k] }).collect();
    out
}

/// Weekly and longer series from the daily one (New York periods, as the app's resample), each period's weights those
/// after its last day.
pub fn longer(daily: &PortfolioResult, interval: Interval) -> PortfolioResult {
    let ny: Tz = chrono_tz::America::New_York;
    let mut r = daily.clone();
    r.interval = interval;
    r.bars = resample(&daily.bars, interval, ny);
    r.geometric = resample(&daily.geometric, interval, ny);
    r.weights = (0..r.bars.len())
        .map(|i| {
            let end = if i + 1 < r.bars.len() { r.bars[i + 1].time } else { f64::INFINITY };
            daily.bars.iter().rposition(|b| b.time < end).map(|j| daily.weights[j].clone()).unwrap_or_default()
        })
        .collect();
    r.states = vec![];
    r
}

/// For an intraday series: where the daily one stood the day before `t`.
pub fn intraday_resume(daily: &PortfolioResult, t: f64, tz: Tz) -> Option<State> {
    let day = bucket(t, Interval::D1, tz);
    daily.bars.iter().rposition(|b| bucket(b.time, Interval::D1, tz) < day).map(|j| daily.states[j].clone())
}

/// Value now and at the previous close, from live (price, previous close) per holding and the shares the series ended with.
pub fn quote(p: &Portfolio, r: &PortfolioResult, quotes: &HashMap<String, (f64, f64)>) -> Option<(f64, f64)> {
    if r.shares.len() != p.holdings.len() {
        return None;
    }
    let (mut now, mut prev) = (r.cash, r.cash);
    for (k, h) in p.holdings.iter().enumerate() {
        let q = quotes.get(&h.symbol)?;
        now += h.sign() * r.shares[k] * q.0 * r.fx_rates[k];
        prev += h.sign() * r.shares[k] * q.1 * r.fx_rates[k];
    }
    Some((now, prev))
}

/// Currencies a portfolio can be based in, with their names.
pub const CURRENCIES: &[(&str, &str)] = &[
    ("USD", "US Dollar"),
    ("EUR", "Euro"),
    ("GBP", "British Pound"),
    ("JPY", "Japanese Yen"),
    ("CHF", "Swiss Franc"),
    ("CAD", "Canadian Dollar"),
    ("AUD", "Australian Dollar"),
    ("NZD", "New Zealand Dollar"),
    ("HKD", "Hong Kong Dollar"),
    ("SGD", "Singapore Dollar"),
    ("CNY", "Chinese Yuan"),
    ("SEK", "Swedish Krona"),
    ("NOK", "Norwegian Krone"),
    ("DKK", "Danish Krone"),
    ("KRW", "South Korean Won"),
    ("INR", "Indian Rupee"),
    ("TWD", "New Taiwan Dollar"),
    ("BRL", "Brazilian Real"),
    ("MXN", "Mexican Peso"),
    ("ZAR", "South African Rand"),
    ("ILS", "Israeli New Shekel"),
    ("PLN", "Polish Zloty"),
    ("TRY", "Turkish Lira"),
];

/// A quote currency as a major currency and the factor from the quoted unit: GBp (pence) → GBP × 0.01.
pub fn major_currency(raw: &str) -> (String, f64) {
    match raw {
        "GBp" | "GBX" => ("GBP".into(), 0.01),
        "ZAc" | "ZAX" => ("ZAR".into(), 0.01),
        "ILA" => ("ILS".into(), 0.01),
        _ => (raw.to_uppercase(), 1.0),
    }
}
