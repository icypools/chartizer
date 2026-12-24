//! A future's listed contracts, from Yahoo's quotes: the front month (`CL=F`) names the contract behind it, and each
//! month of the next three years is asked for by its own ticker (those that aren't listed are missing from the answer). One
//! request for a root, when a chart, a quote or a menu needs it; futures.rs holds the answer, a file keeps it for the next
//! start. Without an answer the last known contracts stay.

use crate::{cache, memo::Memo, net, stream, yahoo_crumb_json, DataError};
use chartizer_core::futures::{self, code, month_year, Contracts, Listed};
use chartizer_core::{names, timezones::utc};
use chrono::Datelike;
use serde_json::{json, Value};

/// A front month rolls within a day: asked again after six hours; when there was no answer after five minutes, or half
/// a minute while nothing is known.
const FRESH: f64 = 6.0 * 3600.0;
const RETRY: f64 = 300.0;
const RETRY_UNKNOWN: f64 = 30.0;
const MONTHS_AHEAD: i64 = 36;

static KEPT: Memo<&'static str, ()> = Memo::new(128);

/// Yahoo's quotes of a root's tickers as its contracts, from the front month's on. A front month that names no contract
/// (the dollar index's) is the nearest one that trades. None for an answer that isn't one.
pub fn read(root: &str, v: &Value) -> Option<Contracts> {
    let quotes = v["quoteResponse"]["result"].as_array()?;
    let month = |ticker: &str| month_year(ticker.strip_prefix(root)?.split('.').next()?);
    let front = quotes.iter().filter_map(|q| month(q["underlyingSymbol"].as_str()?)).next();
    let num = |q: &Value, k: &str| q[k].as_f64().unwrap_or(0.0);
    let listed = |q: &Value| Some(Listed { month: month(q["symbol"].as_str()?)?, open_interest: num(q, "openInterest"), traded: num(q, "regularMarketTime") });
    let mut c: Vec<Listed> = quotes.iter().filter_map(listed).collect();
    c.sort_by_key(|c| (c.month.1, c.month.0));
    c.dedup_by_key(|c| c.month);
    let newest = c.iter().map(|c| c.traded).fold(0.0, f64::max);
    let from = match front {
        Some(f) => c.iter().position(|c| c.month == f),
        None => c.iter().position(|c| newest - c.traded < 86_400.0),
    };
    Some(Contracts(c.split_off(from.unwrap_or(0))))
}

fn fetch(root: &'static str) -> Result<Contracts, DataError> {
    let suffix = futures::root(root).and_then(|r| futures::yahoo_suffix(r.1)).unwrap_or_default();
    let now = utc(net::now());
    let (y, m) = (now.year() as i64, now.month0() as i64);
    let months = (m..=m + MONTHS_AHEAD).map(|k| format!(",{}.{suffix}", code(root, (k % 12 + 1, y + k / 12), 2)));
    let url = format!("https://query1.finance.yahoo.com/v7/finance/quote?fields=underlyingSymbol,openInterest,regularMarketTime&symbols={root}=F{}", months.collect::<String>());
    read(root, &yahoo_crumb_json(&url)?).ok_or_else(|| DataError::BadResponse(format!("No contracts for {root}")))
}

/// The core knows a root's contracts from here on (blocks when they must be asked for).
pub fn load(root: &'static str) {
    let _ = KEPT.get_if(root, |_, age| age < FRESH, || {
        let file = cache::file("markets", root);
        let old = cache::kept(&file, |v| Contracts::from_json(&v["contracts"]));
        let now = net::now();
        if let Some((c, at)) = &old {
            futures::note_contracts(root, c.clone());
            if now - at < FRESH {
                return Ok(((), Some(*at)));
            }
        }
        let Ok(c) = fetch(root) else { return Ok(((), Some(now - FRESH + if old.is_some() { RETRY } else { RETRY_UNKNOWN }))) };
        cache::keep(&file, now, json!({"contracts": c.to_json()}));
        futures::note_contracts(root, c);
        Ok(((), Some(now)))
    });
}

/// The contracts of the future `symbol` is, asked for when they aren't known (blocks).
pub fn know(symbol: &str) {
    if let Some(root) = futures::root_of(symbol, names::now()) {
        load(root);
    }
}

/// Before `symbol` is asked for: a contract counted from the front (CL2!) is one by its root's list.
pub fn ready(symbol: &str) {
    if let Some(root) = futures::counted_root(symbol, names::now()) {
        load(root);
    }
}

/// The contracts of the futures among `symbols`, for their menus and curves: asked for behind the caller, who hears of
/// them through `stream::wait`.
pub fn learn(symbols: &[String]) {
    let now = names::now();
    let old = |r: &&'static str| KEPT.peek(r).is_none_or(|k| k.1 >= FRESH);
    let of: Vec<(&'static str, String)> = symbols.iter().filter_map(|s| Some((futures::root_of(s, now).filter(old)?, s.clone()))).collect();
    if of.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for (root, symbol) in of {
            let before = futures::contracts(root);
            load(root);
            if futures::contracts(root) != before {
                stream::told(&[symbol]);
            }
        }
    });
}
