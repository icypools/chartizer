//! Leaf routing (the Mac's RoutedProvider calls here): which source serves a plain symbol, the fallbacks between them, the connected brokers in front of
//! Yahoo, the WTI roll fix, and each series' cleaning. Every platform routes through here.
//!
//! What the Mac and iPhone keep for themselves comes back in `Notes`: the names and currencies Yahoo answered (their
//! SymbolNames) and where each crypto chart's bars came from (describe_symbol's bar_sources).

use crate::{broker, cap, cnbc, crypto, dvol, fred, fresh, index, wti, yahoo_quote_meta, yahoo_raw, DataError, Quote};
use chartizer_core::bars::{clean, resample};
use chartizer_core::{symbols, Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;

/// How a call routes: `extended` pre- and post-market bars on intraday charts (the chart's ETH setting), `brokers`
/// the connected brokers first (the Mac's data check asks Yahoo alone).
#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub extended: bool,
    pub brokers: bool,
}

/// What a call learnt besides the data.
#[derive(Clone, Debug, Default)]
pub struct Notes {
    /// symbol → currency, from Yahoo's chart answers.
    pub currencies: Vec<(String, String)>,
    /// symbol → (name, exchange, currency), from Yahoo's quote answers.
    pub names: Vec<(String, Option<String>, Option<String>, Option<String>)>,
    /// symbol → `{"sources", "seams", "note"?}` for a crypto chart.
    pub crypto: Vec<(String, Value)>,
}

impl Notes {
    pub fn extend(&mut self, o: Notes) {
        self.currencies.extend(o.currencies);
        self.names.extend(o.names);
        self.crypto.extend(o.crypto);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    Crypto,
    Cnbc,
    Fred,
    Dvol,
    Cap,
    None,
    Yahoo,
}

fn source(s: &str) -> Source {
    if symbols::cap_series(s).is_some() {
        Source::Cap
    } else if symbols::crypto_product(s).is_some() {
        Source::Crypto
    } else if symbols::cnbc_symbol(s).is_some() || symbols::cnbc_index(s).is_some() {
        Source::Cnbc
    } else if symbols::fred_series(s).is_some() {
        Source::Fred
    } else if symbols::dvol_currency(s).is_some() {
        Source::Dvol
    } else if symbols::unsupported(s) {
        Source::None
    } else {
        Source::Yahoo
    }
}

/// Why `symbol` can have no quote here, known before asking (a watchlist row shows it in place of the price): a FRED
/// series (FRED:UNRATE, UNRATE …) where FRED needs a key and none is set.
pub fn missing_reason(symbol: &str) -> Option<&'static str> {
    (source(symbol) == Source::Fred && fred::needs_key()).then_some(fred::NEED_KEY_SHORT)
}

fn cap_symbol(s: &str) -> String {
    format!("CRYPTOCAP:{}", symbols::cap_series(s).unwrap_or_default())
}

/// A plain symbol's bars: times in order without duplicates, candles that contain their open and close, spikes
/// repaired for market feeds (not FRED's rates, the stablecoins' supply or DVOL, whose one-day jumps are real), and
/// Yahoo's intraday stray zero-volume prints pulled back into line.
pub fn leaf_bars(symbol: &str, interval: Interval, r: Route, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    // An index name (NAS100, US500) shows the market picked for it: a perpetual, the future or the cash index.
    if let Some(e) = index::redirect(symbol) {
        return match leaf_bars(e, interval, r, notes) {
            // A commodity whose future doesn't answer: its perpetual.
            // (Not when `e` falls back on that perpetual itself: the call above has just asked it.)
            Err(err) => match index::fallback(symbol).filter(|p| *p != e && index::fallback(e) != Some(*p)) {
                Some(p) => leaf_bars(p, interval, r, notes).map_err(|_| err),
                None => Err(err),
            },
            ok => ok,
        };
    }
    let raw = match raw_leaf_bars(symbol, interval, r, notes) {
        Ok(b) if !b.is_empty() => b,
        other => match index::fallback(symbol) {
            Some(p) => return leaf_bars(p, interval, r, notes).or(other),
            None => other?,
        },
    };
    let src = source(symbol);
    let stable = matches!(symbols::cap_series(symbol), Some("USDT" | "USDC"));
    Ok(clean(&raw, src == Source::Yahoo || src == Source::Cnbc || (src == Source::Cap && !stable), src == Source::Yahoo && interval.is_intraday()))
}

fn raw_leaf_bars(symbol: &str, interval: Interval, r: Route, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    match source(symbol) {
        Source::Crypto => {
            let _ = crypto::directory();
            let picked = crypto::feed(symbol);
            let (b, info) = crypto::bars_with_sources(picked.as_deref().unwrap_or(symbol), interval, picked.is_some())?;
            if info.is_object() {
                notes.crypto.push((symbol.to_string(), info));
            }
            Ok(b)
        }
        // CNBC, else FRED or Yahoo (^TNX …) when CNBC is down.
        Source::Cnbc => match cnbc::bars(symbol, interval) {
            Ok(b) if !b.is_empty() => Ok(b),
            _ if symbols::fred_series(symbol).is_some() => fred::bars(symbol, interval),
            _ => stocks_bars(symbol, interval, r, notes),
        },
        Source::Fred => fred::bars(symbol, interval),
        Source::Dvol => dvol::bars(symbol, interval),
        Source::Cap => cap::bars(&cap_symbol(symbol), interval),
        Source::None => Err(DataError::BadResponse(format!("No free data source for {} yet", symbols::display(symbol)))),
        Source::Yahoo => {
            // CL=F's daily and longer charts with the dislocated expiry days taken from the second month.
            if wti::applies(symbol) && !interval.is_intraday() {
                let daily = stocks_bars(symbol, Interval::D1, r, notes)?;
                let fixed = if daily.len() > 1 { wti::fix(&daily) } else { daily };
                return Ok(if interval == Interval::D1 { fixed } else { resample(&fixed, interval, chrono_tz::America::New_York) });
            }
            stocks_bars(symbol, interval, r, notes)
        }
    }
}

/// Stocks, ETFs, indices, futures, FX: the first connected broker that has the symbol, else Yahoo (resampled, not
/// yet cleaned).
fn stocks_bars(symbol: &str, interval: Interval, r: Route, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    let mut b = source_bars(symbol, interval, r, notes)?;
    // The overnight candles the app built from the overnight prices it saw, after the source's newest bar: Yahoo
    // has no overnight bars, and a broker's history may stop at 8 PM too (overnight.rs).
    if let (Some(mins), true) = (interval.minutes(), r.extended && chartizer_core::symbols::has_extended_session(symbol, crate::now())) {
        let after = b.last().map_or(f64::NEG_INFINITY, |l| l.time + (mins * 60) as f64);
        b.extend(crate::overnight::bars(symbol, mins, after));
    }
    Ok(b)
}

fn source_bars(symbol: &str, interval: Interval, r: Route, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    if r.brokers {
        if let Some(b) = broker::route_bars(symbol, interval) {
            return Ok(b);
        }
    }
    let (out, currency) = yahoo_raw(symbol, interval, r.extended)?;
    if let Some(c) = currency {
        notes.currencies.push((symbol.to_string(), c));
    }
    if r.brokers {
        broker::note_fallback(symbol, broker::Capability::Bars);
    }
    Ok(if out.len() > 1 { resample(&out, interval, chrono_tz::America::New_York) } else { out })
}

fn spawn_map<T: Send + 'static>(syms: Vec<String>, f: fn(&str) -> Option<T>) -> Vec<(String, T)> {
    let handles: Vec<_> = syms.into_iter().map(|s| std::thread::spawn(move || f(&s).map(|q| (s, q)))).collect();
    handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
}

/// Plain symbols' quotes, grouped by source and fetched side by side; a symbol nothing answers is left out.
pub fn leaf_quotes(symbols0: &[String], r: Route, notes: &mut Notes) -> HashMap<String, Quote> {
    let index: Vec<(String, &'static str)> = symbols0.iter().filter_map(|s| index::redirect(s).map(|e| (s.clone(), e))).collect();
    if !index.is_empty() {
        let mut ask: Vec<String> = symbols0.iter().filter(|s| !index.iter().any(|(k, _)| k == *s)).cloned().collect();
        for (_, e) in &index {
            if !ask.iter().any(|a| a == e) {
                ask.push(e.to_string());
            }
        }
        let mut out = leaf_quotes(&ask, r, notes);
        // The perpetuals that call has just asked as fallbacks without an answer: not asked a second time below.
        let tried: Vec<&'static str> = ask.iter().filter(|a| !out.contains_key(*a)).filter_map(|a| index::fallback(a)).collect();
        for (s, e) in index {
            if let Some(mut q) = out.get(e).cloned() {
                // An index name on a perpetual: the day's change from the futures session's open (index.rs).
                if symbols::is_perp(e) {
                    if let Some(p) = index::session_reference(e).filter(|p| *p > 0.0) {
                        q.previous_close = p;
                    }
                }
                out.insert(s, q);
            }
        }
        fill_fallbacks(symbols0, &mut out, &tried, r, notes);
        return out;
    }
    let mut by: HashMap<Source, Vec<String>> = HashMap::new();
    for s in symbols0 {
        by.entry(source(s)).or_default().push(s.clone());
    }
    let take = |by: &mut HashMap<Source, Vec<String>>, k| by.remove(&k).unwrap_or_default();
    let (cr, fr, cn, dv, ca, ya) =
        (take(&mut by, Source::Crypto), take(&mut by, Source::Fred), take(&mut by, Source::Cnbc), take(&mut by, Source::Dvol), take(&mut by, Source::Cap), take(&mut by, Source::Yahoo));
    let (yahoo, parts) = std::thread::scope(|sc| {
        let cq = sc.spawn(move || {
            if cr.is_empty() {
                return vec![];
            }
            let _ = crypto::directory();
            let jobs: Vec<String> = cr;
            spawn_map(jobs, |s| {
                let raw = crypto::feed(s).unwrap_or_else(|| s.to_string());
                crypto::pair_now(&raw).and_then(|p| crypto::market_quote(&p).ok())
            })
        });
        let fq = sc.spawn(move || spawn_map(fr, fred::quote));
        let bq = sc.spawn(move || if cn.is_empty() { vec![] } else { cnbc::quotes(&cn).into_iter().collect::<Vec<_>>() });
        let dq = sc.spawn(move || spawn_map(dv, dvol::quote));
        let kq = sc.spawn(move || spawn_map(ca, |s| cap::quote(&cap_symbol(s)).ok()));
        let sq = sc.spawn(move || stocks_quotes(&ya, r));
        let j = |h: std::thread::ScopedJoinHandle<'_, Vec<(String, Quote)>>| h.join().unwrap_or_default();
        let yahoo = sq.join().unwrap_or_default();
        (yahoo, [j(cq), j(fq), j(dq), j(bq), j(kq)])
    });
    let (mut out, n) = yahoo;
    notes.extend(n);
    // The cash indices CNBC serves: their names, as Yahoo's quotes would note them.
    for i in symbols::CNBC_INDICES {
        for s in symbols0.iter().filter(|s| symbols::cnbc_index(s) == Some(i.1)) {
            notes.names.push((s.clone(), Some(i.4.into()), Some(i.3.into()), Some(i.5.into())));
        }
    }
    for part in parts {
        for (k, q) in part {
            out.entry(k).or_insert(q);
        }
    }
    fill_fallbacks(symbols0, &mut out, &[], r, notes);
    // Whether each price moved since the last answer (pace.rs: a moving price keeps the open cadence).
    for (k, q) in &out {
        let newest = match (q.ext, q.ext_time, q.time) {
            (Some(e), Some(et), Some(t)) if et > t => e,
            (Some(e), Some(_), None) => e,
            _ => q.price,
        };
        crate::pace::note_price(k, newest);
    }
    out
}

/// A commodity whose future gave no quote (USOIL, CL1! …; nothing picked): its perpetual's, the day's change from
/// the futures session's open like an index name on a perpetual. `tried`: perpetuals this poll has already asked
/// without an answer.
fn fill_fallbacks(symbols0: &[String], out: &mut HashMap<String, Quote>, tried: &[&str], r: Route, notes: &mut Notes) {
    let missing: Vec<(String, &'static str)> = symbols0
        .iter()
        .filter(|s| !out.contains_key(*s))
        .filter_map(|s| index::fallback(s).filter(|p| !tried.contains(p)).map(|p| (s.clone(), p)))
        .collect();
    if missing.is_empty() {
        return;
    }
    let mut perps: Vec<String> = missing.iter().map(|(_, p)| p.to_string()).collect();
    perps.sort();
    perps.dedup();
    let got = leaf_quotes(&perps, r, notes);
    for (s, p) in missing {
        if let Some(mut q) = got.get(p).cloned() {
            if let Some(open) = index::session_reference(p).filter(|x| *x > 0.0) {
                q.previous_close = open;
            }
            out.insert(s, q);
        }
    }
}

/// Brokers first, in order, for what they carry; Yahoo for the rest (its names and currencies noted).
fn stocks_quotes(syms: &[String], r: Route) -> (HashMap<String, Quote>, Notes) {
    let mut notes = Notes::default();
    if syms.is_empty() {
        return (HashMap::new(), notes);
    }
    // The brokers' quotes, then Yahoo's for the rest and, where a broker answered, Yahoo's too (unless Yahoo is
    // backing off for that symbol): the freshest wins (fresh.rs).
    let brokered = if r.brokers { broker::route_quotes_by(syms) } else { HashMap::new() };
    // Yahoo's second opinion on a symbol a broker is quoting live comes at most every `YAHOO_CHECK_SECS` (the broker
    // is asked every second for the chart in front; Yahoo isn't): its last quote stands in between. A broker that
    // says closed, or whose price is older than the tolerance, is checked against Yahoo on every poll.
    let now = crate::net::now();
    let ask: Vec<String> = syms
        .iter()
        .filter(|s| match brokered.get(*s) {
            None => true,
            Some((_, bq)) => {
                let live = bq.session != Some("closed") && bq.newest().is_some_and(|t| now - t < fresh::TOLERANCE_SECS);
                let waited = yahoo_checked().lock().ok().is_none_or(|m| m.get(*s).is_none_or(|t| now - t >= YAHOO_CHECK_SECS));
                (!live || waited) && fresh::with(|t| t.due(s, YAHOO))
            }
        })
        .cloned()
        .collect();
    if let Ok(mut m) = yahoo_checked().lock() {
        if m.len() > 2000 {
            m.clear();
        }
        for s in ask.iter().filter(|s| brokered.contains_key(*s)) {
            m.insert(s.clone(), now);
        }
    }
    let asked: std::collections::HashSet<String> = ask.iter().cloned().collect();
    let mut yahoo: HashMap<String, Quote> = HashMap::new();
    for (s, (q, m)) in spawn_map(ask, |s| yahoo_quote_meta(s).ok()) {
        notes.names.push((s.clone(), m.name, m.exchange, m.currency));
        yahoo.insert(s, q);
    }
    let mut out = HashMap::new();
    let fake = fake_fresh();
    for s in syms {
        // Debug hook CHARTIZER_FAKE_FRESH: a made-up broker answer this poll, judged like a real one.
        let faked = fake.and_then(|(fb, stale)| yahoo.get(s).map(|y| (fb, fake_quote(y, stale))));
        let (b, bq, answer) = match (brokered.get(s), faked) {
            (Some((b, bq)), _) => (*b, *bq, None),
            (None, Some((b, q))) => (b, q, Some(Some(q))),
            (None, None) => {
                if let Some(q) = yahoo.remove(s) {
                    if r.brokers {
                        broker::note_quote(s, YAHOO, q.session);
                    }
                    out.insert(s.clone(), q);
                }
                continue;
            }
        };
        // The broker's answer was noted when it was asked (broker::route_quotes_by); Yahoo's is noted here.
        let y = asked.contains(s).then(|| yahoo.get(s).copied());
        let (source, mut q) = match fresh::with(|t| fresh::decide(t, s, &[(b.title(), answer), (YAHOO, y)])) {
            Some((1, q)) => (YAHOO, q),
            // A broker with nothing from the overnight session loses to Yahoo's overnight price (fresh::overnight_wins).
            Some((_, q)) if fresh::with(|t| t.cached(s, YAHOO)).is_some_and(|y| fresh::overnight_wins(&q, &y)) => (YAHOO, fresh::with(|t| t.cached(s, YAHOO)).unwrap()),
            _ => (b.title(), bq),
        };
        if source != YAHOO && symbols::has_extended_session(s, crate::now()) {
            if let Some(y) = yahoo.get(s).copied().or_else(|| fresh::with(|t| t.cached(s, YAHOO))) {
                fresh::settle(&mut q, &y, |t| crate::pace::in_regular(s, t));
            }
        }
        // The day's change: a broker whose "previous close" is already today's close (price == previous close, the
        // row read +0.00% after hours) takes Yahoo's previous close when Yahoo has a real one.
        if q.previous_close == q.price {
            // (Yahoo's last answer on the polls between its checks, so the change doesn't flip back and forth.)
            let known = yahoo.get(s).copied().or_else(|| fresh::with(|t| t.cached(s, YAHOO)));
            if let Some(y) = known.filter(|y| y.previous_close != y.price && y.previous_close > 0.0) {
                q.previous_close = y.previous_close;
            }
        }
        broker::note_quote(s, source, q.session);
        out.insert(s.clone(), q);
    }
    (out, notes)
}

const YAHOO: &str = "Yahoo";
/// Seconds between Yahoo checks of a symbol a broker is quoting live.
const YAHOO_CHECK_SECS: f64 = 15.0;

fn yahoo_checked() -> &'static std::sync::Mutex<HashMap<String, f64>> {
    static M: std::sync::OnceLock<std::sync::Mutex<HashMap<String, f64>>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

/// Debug hook `CHARTIZER_FAKE_FRESH=<broker id>[:stale]` (CI captures of the freshest-quote rule; no account, no
/// credential, nothing saved): every stock, ETF or index quote also gets a made-up answer from that broker, built from
/// Yahoo's: its newest trade after hours, 0.5 % above Yahoo's price, minutes newer than Yahoo's newest (so
/// `fresh::decide` picks the broker and the source label reads "<Broker> · after hours · Yahoo history"); with `:stale`
/// an hour older than Yahoo's (Yahoo wins). Read once.
fn fake_fresh() -> Option<(broker::BrokerId, bool)> {
    static F: std::sync::OnceLock<Option<(broker::BrokerId, bool)>> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        let v = std::env::var("CHARTIZER_FAKE_FRESH").ok()?;
        let (id, rest) = v.split_once(':').unwrap_or((v.as_str(), ""));
        Some((broker::BrokerId::from_id(id.trim())?, rest.trim() == "stale"))
    })
}

/// The made-up broker quote of `fake_fresh` for Yahoo's quote `y`.
fn fake_quote(y: &Quote, stale: bool) -> Quote {
    let base = y.newest().unwrap_or_else(crate::net::now);
    if stale {
        return Quote { time: Some(base - 3600.0), ext: None, ext_label: None, ext_time: None, ..*y };
    }
    let t = crate::net::now().max(base + 3.0 * fresh::TOLERANCE_SECS);
    Quote { ext: Some(y.price * 1.005), ext_label: Some("post"), ext_time: Some(t), session: Some("post"), ..*y }
}

/// A plain symbol's, a formula's ("AAPL/COST", "(NVDA+AMD)/2") or a portfolio's ("PF:NAME", "PFGEO:NAME") bars.
/// `tz`: the device's zone, which daily and longer bars from different markets are matched by date in.
pub fn bars(symbol: &str, interval: Interval, r: Route, tz: chrono_tz::Tz, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    if chartizer_core::portfolio::Portfolio::is_portfolio(symbol) {
        return portfolio_bars(symbol, interval, r, tz, notes);
    }
    match chartizer_core::expr::Expr::parse(symbol) {
        Some(e) => formula_bars(&e, interval, r, tz, notes),
        None => leaf_bars(symbol, interval, r, notes),
    }
}

/// A formula's bars: each ticker's routed bars fetched side by side, matched by time (by date in `tz` on daily and
/// longer charts), combined where every ticker has a bar (ExpressionProvider in the Mac app). The first ticker
/// (in the formula's order) that fails fails the formula.
pub fn formula_bars(e: &chartizer_core::expr::Expr, interval: Interval, r: Route, tz: chrono_tz::Tz, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    use std::collections::HashSet;
    let syms = e.symbols();
    let got: Vec<(String, Result<Vec<Bar>, DataError>, Notes)> = std::thread::scope(|sc| {
        let handles: Vec<_> = syms
            .iter()
            .map(|s| {
                sc.spawn(move || {
                    let mut n = Notes::default();
                    let b = leaf_bars(s, interval, r, &mut n);
                    (s.clone(), b, n)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    if got.len() != syms.len() {
        return Err(DataError::BadResponse("fetch failed".into()));
    }
    let mut series: HashMap<String, HashMap<u64, Bar>> = HashMap::new();
    let mut times: Option<HashSet<u64>> = None;
    let mut failed = None;
    for (s, b, n) in got {
        notes.extend(n);
        match b {
            Ok(b) => {
                let m: HashMap<u64, Bar> = b.into_iter().map(|x| (chartizer_core::expr::bucket(x.time, interval, tz).to_bits(), x)).collect();
                let keys: HashSet<u64> = m.keys().copied().collect();
                times = Some(match times { Some(t) => t.intersection(&keys).copied().collect(), None => keys });
                series.insert(s, m);
            }
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    if let Some(e) = failed {
        return Err(e);
    }
    let ts: Vec<f64> = times.unwrap_or_default().into_iter().map(f64::from_bits).collect();
    Ok(chartizer_core::expr::combine(e, &series, &ts))
}

/// Plain symbols', formulas' and portfolios' quotes: the formulas' tickers and the portfolios' holdings fetched with
/// the rest; a formula's price and previous close worked out from its tickers', a portfolio's ("PF:", not "PFGEO:")
/// from its holdings' and the shares its daily series ended with (built first if nothing has charted it yet). The
/// answer also holds the tickers and holdings (as the Mac's RoutedProvider did).
pub fn quotes(symbols0: &[String], r: Route, tz: chrono_tz::Tz, notes: &mut Notes) -> HashMap<String, Quote> {
    use crate::portfolio;
    use chartizer_core::portfolio::Portfolio;
    let pfs: Vec<(String, chartizer_core::portfolios::SavedPortfolio)> =
        symbols0.iter().filter(|s| Portfolio::is_portfolio(s)).filter_map(|s| portfolio::portfolio(s).map(|p| (s.clone(), p))).collect();
    let rest: Vec<&String> = symbols0.iter().filter(|s| !Portfolio::is_portfolio(s)).collect();
    let exprs: Vec<(String, chartizer_core::expr::Expr)> =
        rest.iter().filter_map(|s| chartizer_core::expr::Expr::parse(s).map(|e| ((*s).clone(), e))).collect();
    let mut leaves: Vec<String> = Vec::new();
    let mut add = |s: String| {
        if !leaves.contains(&s) {
            leaves.push(s);
        }
    };
    for s in rest.iter().filter(|s| !exprs.iter().any(|(k, _)| k == **s)) {
        add((*s).clone());
    }
    for (_, e) in &exprs {
        for s in e.symbols() {
            add(s);
        }
    }
    for (_, p) in &pfs {
        for h in &p.holdings {
            add(h.holding.symbol.clone());
        }
    }
    let mut out = leaf_quotes(&leaves, r, notes);
    for (s, e) in exprs {
        let price = e.eval(&|k| out.get(k).map(|q| q.price));
        let prev = e.eval(&|k| out.get(k).map(|q| q.previous_close));
        match (price, prev) {
            (Some(price), Some(previous_close)) => {
                out.insert(s, Quote { price, previous_close, ..Default::default() });
            }
            _ => {
                out.remove(&s);
            }
        }
    }
    let leaf = RouteLeaf::new(r, tz);
    for (s, _) in &pfs {
        if let Some(q) = portfolio::quote(s, &out, &leaf) {
            out.insert(s.clone(), q);
        }
    }
    notes.extend(leaf.take_notes());
    out
}

/// What the portfolio engine reads, through the router (as the Mac's PortfolioEngine read it through RoutedProvider's
/// leaves): each holding's routed bars, its currency (as set by the shell or noted from Yahoo's answers, else from a
/// quote; crypto: the pair's quote currency, the dollar stablecoins as USD) and its Yahoo dividends.
pub struct RouteLeaf {
    pub route: Route,
    pub tz: chrono_tz::Tz,
    pub notes: std::sync::Mutex<Notes>,
}

impl RouteLeaf {
    pub fn new(route: Route, tz: chrono_tz::Tz) -> Self {
        RouteLeaf { route, tz, notes: std::sync::Mutex::new(Notes::default()) }
    }
    fn note(&self, n: Notes) {
        if let Ok(mut m) = self.notes.lock() {
            m.extend(n);
        }
    }
    pub fn take_notes(self) -> Notes {
        self.notes.into_inner().unwrap_or_default()
    }
}

impl crate::portfolio::Leaf for RouteLeaf {
    fn bars(&self, symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
        let mut n = Notes::default();
        let r = leaf_bars(symbol, interval, self.route, &mut n);
        self.note(n);
        r
    }
    fn currency(&self, symbol: &str) -> Option<String> {
        if let Some(p) = symbols::crypto_product(&symbol.trim().to_uppercase()) {
            let q = p.split_once('-').map(|(_, q)| q.to_string());
            return match q.as_deref() {
                None | Some("USDT" | "USDC" | "USD") => Some("USD".into()),
                _ => q,
            };
        }
        crate::currency(symbol).or_else(|| {
            let mut n = Notes::default();
            let _ = leaf_quotes(&[symbol.to_string()], self.route, &mut n);
            self.note(n);
            crate::currency(symbol)
        })
    }
    fn dividends(&self, symbol: &str) -> Vec<chartizer_core::portfolio::Dividend> {
        use chartizer_core::events::EventKind;
        if source(symbol) != Source::Yahoo {
            return vec![];
        }
        crate::yahoo_events(symbol)
            .into_iter()
            .filter(|e| e.kind == EventKind::Dividend)
            .map(|e| chartizer_core::portfolio::Dividend { time: e.time, value: e.value })
            .collect()
    }
    fn extended(&self) -> bool {
        self.route.extended
    }
    fn zone(&self) -> chrono_tz::Tz {
        self.tz
    }
}

/// "PF:NAME" (value) or "PFGEO:NAME" (geometric-mean index): the portfolio's series from its holdings' routed bars.
pub fn portfolio_bars(symbol: &str, interval: Interval, r: Route, tz: chrono_tz::Tz, notes: &mut Notes) -> Result<Vec<Bar>, DataError> {
    use crate::portfolio;
    let p = portfolio::portfolio(symbol).ok_or_else(|| DataError::BadResponse(format!("No portfolio called {}", symbols::display(symbol))))?;
    let leaf = RouteLeaf::new(r, tz);
    let got = portfolio::series(&p, interval, &leaf);
    notes.extend(leaf.take_notes());
    let s = got?;
    Ok(if portfolio::is_geo(symbol) { s.geometric } else { s.bars })
}
