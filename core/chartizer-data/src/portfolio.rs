//! Portfolios as symbols (DataProvider.swift `RoutedProvider.bars` / `quotes` for "PF:" and "PFGEO:", and
//! `PortfolioEngine.run` / `load` in Portfolio.swift): the shells set the book (the parsed portfolios.json), and
//! `bars` / `quotes` chart "PF:NAME" like any other symbol.
//!
//! The daily series is the reference: weekly and longer are built from it, and an intraday one starts from where the
//! daily one stood the day before its first bar, so every timeframe shows the same value. Each holding's daily bars
//! are fetched from the start, with the FX series to the base currency for a holding priced in another currency and
//! its dividends when they're on. Series are cached for a minute per portfolio and timeframe; the latest daily series
//! is kept for quotes and the editor (its share counts).

use super::DataError;
use chartizer_core::portfolio::{self as pf, Dividend, Input, Portfolio, PortfolioResult};
use chartizer_core::portfolios::{PortfoliosFile, SavedPortfolio};
use chartizer_core::{Bar, Interval};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What building a portfolio reads per holding; the network in the apps, generated bars in tests.
pub trait Leaf: Sync {
    fn bars(&self, symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError>;
    /// The currency the symbol trades in, as its quotes say ("USD", "GBp"), when it can be found out.
    fn currency(&self, symbol: &str) -> Option<String>;
    fn dividends(&self, symbol: &str) -> Vec<Dividend>;
    /// Pre- and post-market bars on intraday charts.
    fn extended(&self) -> bool {
        false
    }
    /// The zone daily bars are matched by date in: the device's.
    fn zone(&self) -> chrono_tz::Tz {
        chartizer_core::timezones::local_zone()
    }
}

/// The live feeds.
pub struct Net {
    pub extended: bool,
}

impl Leaf for Net {
    fn extended(&self) -> bool {
        self.extended
    }
    fn bars(&self, symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
        super::leaf_bars(symbol, interval, self.extended)
    }
    fn currency(&self, symbol: &str) -> Option<String> {
        super::currency(symbol).or_else(|| {
            let _ = super::quote(symbol);
            super::currency(symbol)
        })
    }
    fn dividends(&self, symbol: &str) -> Vec<Dividend> {
        use chartizer_core::events::EventKind;
        super::yahoo_events(symbol)
            .into_iter()
            .filter(|e| e.kind == EventKind::Dividend)
            .map(|e| Dividend { time: e.time, value: e.value })
            .collect()
    }
}

// MARK: - The book

fn book() -> &'static Mutex<HashMap<String, SavedPortfolio>> {
    static B: OnceLock<Mutex<HashMap<String, SavedPortfolio>>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Replaces the portfolios that "PF:" symbols chart (the shells call it at launch and after every edit). Series cached
/// for portfolios that changed are dropped (a series is only ever used for the exact portfolio it was built for).
pub fn set_portfolios(f: &PortfoliosFile) {
    let mut m = HashMap::new();
    for p in &f.portfolios {
        m.entry(Portfolio::symbol_name(&p.name)).or_insert_with(|| p.clone());
    }
    if let Ok(mut b) = book().lock() {
        *b = m;
    }
    crate::shelf::sources_changed();
    chartizer_core::portfolio::set_names(f.portfolios.iter().map(|p| p.name.as_str()));
    let live: HashMap<String, String> = f.portfolios.iter().map(|p| (p.id.clone(), p.fingerprint())).collect();
    if let Ok(mut c) = cache().lock() {
        c.retain(|k, v| live.get(&k.0).map_or(true, |fp| *fp == v.fp));
    }
    if let Ok(mut d) = latest().lock() {
        d.retain(|id, v| live.get(id).map_or(true, |fp| *fp == v.0));
    }
}

/// The portfolio behind "PF:NAME" or "PFGEO:NAME".
pub fn portfolio(symbol: &str) -> Option<SavedPortfolio> {
    let u = symbol.trim().to_uppercase();
    let name = u.strip_prefix(pf::GEO_PREFIX).or_else(|| u.strip_prefix(pf::PREFIX))?;
    book().lock().ok()?.get(name).cloned()
}

pub fn is_geo(symbol: &str) -> bool {
    symbol.trim().to_uppercase().starts_with(pf::GEO_PREFIX)
}

// MARK: - Series

struct Cached {
    fp: String,
    at: Instant,
    r: PortfolioResult,
}

type Key = (String, &'static str, bool);

fn cache() -> &'static Mutex<HashMap<Key, Cached>> {
    static C: OnceLock<Mutex<HashMap<Key, Cached>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The latest daily series per portfolio id, with the fingerprint of the portfolio it was built for.
fn latest() -> &'static Mutex<HashMap<String, (String, PortfolioResult)>> {
    static D: OnceLock<Mutex<HashMap<String, (String, PortfolioResult)>>> = OnceLock::new();
    D.get_or_init(|| Mutex::new(HashMap::new()))
}

const FRESH: Duration = Duration::from_secs(60);

/// The latest daily series computed for `p` as it is now (no network): the editor's "now" and quotes.
pub fn result(p: &SavedPortfolio) -> Option<PortfolioResult> {
    let g = latest().lock().ok()?;
    let (fp, r) = g.get(&p.id)?;
    (*fp == p.fingerprint()).then(|| r.clone())
}

/// The latest daily series for the portfolio with this id in the book (the shells' panels and MCP; ids compared
/// ignoring case, as Swift writes UUIDs in capitals).
pub fn result_by_id(id: &str) -> Option<PortfolioResult> {
    let p = book().lock().ok()?.values().find(|p| p.id.eq_ignore_ascii_case(id))?.clone();
    result(&p)
}

/// The bars of "PF:NAME" (value) or "PFGEO:NAME" (geometric-mean index) at `interval`.
pub fn bars(symbol: &str, interval: Interval, extended: bool) -> Result<Vec<Bar>, DataError> {
    let p = portfolio(symbol).ok_or_else(|| DataError::BadResponse(format!("No portfolio called {}", chartizer_core::symbols::display(symbol))))?;
    let r = series(&p, interval, &Net { extended })?;
    Ok(if is_geo(symbol) { r.geometric } else { r.bars })
}

/// `p`'s series at `interval`, from `leaf`, cached for a minute.
pub fn series(p: &SavedPortfolio, interval: Interval, leaf: &dyn Leaf) -> Result<PortfolioResult, DataError> {
    if let Some(why) = p.engine().problems().first() {
        return Err(DataError::BadResponse(why.to_string()));
    }
    let fp = p.fingerprint();
    let extended = interval.is_intraday() && leaf.extended();
    let key: Key = (p.id.clone(), interval.name(), extended);
    if let Some(c) = cache().lock().ok().and_then(|c| c.get(&key).filter(|c| c.fp == fp && c.at.elapsed() < FRESH).map(|c| c.r.clone())) {
        return Ok(c);
    }
    let r = run(p, interval, leaf)?;
    if let Ok(mut c) = cache().lock() {
        c.insert(key, Cached { fp: fp.clone(), at: Instant::now(), r: r.clone() });
    }
    if interval == Interval::D1 {
        if let Ok(mut d) = latest().lock() {
            d.insert(p.id.clone(), (fp, r.clone()));
        }
    }
    Ok(r)
}

fn run(p: &SavedPortfolio, interval: Interval, leaf: &dyn Leaf) -> Result<PortfolioResult, DataError> {
    let e = p.engine();
    let tz = leaf.zone();
    if interval == Interval::D1 {
        return load(&e, Interval::D1, leaf, None);
    }
    let daily = series(p, Interval::D1, leaf)?;
    if !interval.is_intraday() {
        return Ok(pf::longer(&daily, interval));
    }
    let resume = move |t: f64| pf::intraday_resume(&daily, t, tz);
    load(&e, interval, leaf, Some(&resume))
}

/// Fetches the holdings' bars (with FX and dividends) in parallel and builds the series.
fn load(p: &Portfolio, interval: Interval, leaf: &dyn Leaf, resume: Option<&dyn Fn(f64) -> Option<pf::State>>) -> Result<PortfolioResult, DataError> {
    let base = p.base.to_uppercase();
    let got: Vec<Result<(Vec<Bar>, Option<Vec<Bar>>, Vec<Dividend>), DataError>> = std::thread::scope(|s| {
        let hs: Vec<_> = p
            .holdings
            .iter()
            .map(|h| {
                let base = base.clone();
                s.spawn(move || {
                    let b = leaf.bars(&h.symbol, interval).map_err(|e| DataError::BadResponse(format!("No data for {} in {}: {e}", h.symbol, p.name)))?;
                    if b.is_empty() {
                        return Err(DataError::BadResponse(format!("No data for {} in {}", h.symbol, p.name)));
                    }
                    // The holding's currency: as set, else what its quotes say it trades in.
                    let raw = h.currency.clone().filter(|c| !c.is_empty()).or_else(|| leaf.currency(&h.symbol));
                    let mut fx = None;
                    if let Some(raw) = raw {
                        let (cur, scale) = pf::major_currency(&raw);
                        if cur != base {
                            let fiv = if interval.is_intraday() { interval } else { Interval::D1 };
                            fx = leaf.bars(&format!("FX:{cur}{base}"), fiv).ok();
                            if scale != 1.0 {
                                fx = fx.map(|f| f.into_iter().map(|x| Bar { open: x.open * scale, high: x.high * scale, low: x.low * scale, close: x.close * scale, ..x }).collect());
                            }
                        } else if scale != 1.0 {
                            // Pence (GBp) in a GBP portfolio: a constant rate of 0.01.
                            fx = Some(b.iter().map(|x| Bar { time: x.time, open: scale, high: scale, low: scale, close: scale, volume: 0.0 }).collect());
                        }
                    }
                    let d = if p.dividends { leaf.dividends(&h.symbol) } else { vec![] };
                    Ok((b, fx, d))
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(DataError::BadResponse("fetch failed".into())))).collect()
    });
    let mut input = Input { bars: vec![], fx: vec![], dividends: vec![] };
    for g in got {
        let (b, f, d) = g?;
        input.bars.push(b);
        input.fx.push(f);
        input.dividends.push(d);
    }
    let r = pf::build(p, &input, interval, leaf.zone(), resume);
    if r.bars.is_empty() {
        return Err(DataError::BadResponse(format!("No prices for every holding of {} since its start", p.name)));
    }
    Ok(r)
}

/// "PF:NAME"'s value now and at the previous close, from the holdings' quotes and the shares its daily series ended with
/// (built first if nothing has charted it yet). None for "PFGEO:" (as in the Mac app) and portfolios with problems.
pub fn quote(symbol: &str, quotes: &HashMap<String, super::Quote>, leaf: &dyn Leaf) -> Option<super::Quote> {
    if is_geo(symbol) {
        return None;
    }
    let p = portfolio(symbol)?;
    let r = match result(&p) {
        Some(r) => r,
        None => series(&p, Interval::D1, leaf).ok()?,
    };
    let qs: HashMap<String, (f64, f64)> = quotes.iter().map(|(k, q)| (k.clone(), (q.price, q.previous_close))).collect();
    pf::quote(&p.engine(), &r, &qs).map(|(price, previous_close)| super::Quote { price, previous_close, ..Default::default() })
}
