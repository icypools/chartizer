//! What Yahoo's quotes say of an exchange: how late its prices are, its time zone, its country and its name. One ticker
//! answers for all of an exchange, an index for itself (chartizer_core::exchanges `key`). Asked for when something of it
//! is shown for the first time, kept in a file and asked again after a week.

use crate::{cache, net, stream, yahoo_crumb_json};
use chartizer_core::exchanges::{self, Market};
use chartizer_core::{lock, names};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;

const FRESH: f64 = 7.0 * 86_400.0;
const RETRY: f64 = 300.0;

/// By `key`: the quote's own fields and when they were asked for; and when each was last tried.
struct Known {
    quotes: Map<String, Value>,
    tried: BTreeMap<String, f64>,
    /// The indices known since `news` last said so.
    new: Vec<String>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

const FIELDS: [&str; 6] = ["exchangeDataDelayedBy", "quoteSourceName", "fullExchangeName", "exchange", "market", "exchangeTimezoneName"];

/// A quote's market. No delay for one it calls real-time (a US stock's), whatever its exchange's.
pub fn read(q: &Value) -> Option<Market> {
    let s = |k: &str| q[k].as_str().unwrap_or("");
    let minutes = if s("quoteSourceName").contains("Real Time") { 0 } else { q["exchangeDataDelayedBy"].as_i64()? };
    let zone = s("exchangeTimezoneName").parse().ok()?;
    Some(Market { minutes: Some(minutes), name: q["fullExchangeName"].as_str()?.into(), code: s("exchange").into(), country: exchanges::country(s("market")), zone: Some(zone) })
}

/// Runs `f` on what is known, read from the file the first time.
fn with<R>(f: impl FnOnce(&mut Known) -> R) -> R {
    let mut g = lock(&KNOWN);
    f(g.get_or_insert_with(|| {
        let quotes = cache::kept(&cache::file("markets", "exchanges"), |v| v["quotes"].as_object().cloned()).map(|k| k.0).unwrap_or_default();
        for (key, m) in quotes.iter().filter_map(|(k, q)| Some((k, read(q)?))) {
            exchanges::note(key, m);
        }
        Known { quotes, tried: Default::default(), new: vec![] }
    }))
}

/// The (key, ticker, symbol) of those of `symbols` whose market is `due`, by when it was last asked for.
fn due(symbols: &[String], due: impl Fn(Option<f64>) -> bool) -> Vec<(String, String, String)> {
    let (now, t) = (names::now(), net::now());
    with(|k| {
        let mut ask: Vec<(String, String, String)> = vec![];
        for s in symbols {
            let Some((key, ticker)) = exchanges::key(s, now) else { continue };
            let wanted = due(k.quotes.get(&key).and_then(|q| q["at"].as_f64())) && k.tried.get(&key).is_none_or(|at| t - at >= RETRY);
            if wanted || ask.iter().any(|a| a.0 == key) {
                k.tried.insert(key.clone(), t);
                ask.push((key, ticker, s.clone()));
            }
        }
        ask
    })
}

fn ask(ask: &[(String, String, String)]) {
    // (One ticker for each.)
    let first = ask.iter().enumerate().filter(|(i, a)| ask[..*i].iter().all(|b| b.0 != a.0));
    let list = first.map(|(_, a)| crate::encode(&a.1)).collect::<Vec<_>>().join(",");
    let Ok(v) = yahoo_crumb_json(&format!("https://query1.finance.yahoo.com/v7/finance/quote?fields={}&symbols={list}", FIELDS.join(","))) else { return };
    let quotes = v["quoteResponse"]["result"].as_array().cloned().unwrap_or_default();
    let t = net::now();
    with(|k| {
        for (key, ticker, _) in ask {
            let its = |q: &&Value| q["symbol"].as_str().is_some_and(|s| s == ticker || key.starts_with('.') && s.ends_with(key.as_str()));
            let Some((q, m)) = quotes.iter().find(its).and_then(|q| Some((q, read(q)?))) else { continue };
            let mut kept: Map<String, Value> = FIELDS.iter().map(|f| (f.to_string(), q[*f].clone())).collect();
            kept.insert("at".into(), json!(t));
            if k.quotes.insert(key.clone(), kept.into()).is_none() && key.starts_with('^') {
                k.new.push(key.clone());
            }
            exchanges::note(key, m);
        }
        cache::keep(&cache::file("markets", "exchanges"), t, json!({"quotes": k.quotes}));
    });
}

/// The indices whose country is known since the last call: they have a flag for a logo now.
pub fn news() -> Vec<String> {
    with(|k| std::mem::take(&mut k.new))
}

/// The markets of what `symbols` show, those not known or a week old asked for behind the caller, who hears of them
/// through `stream::wait`.
pub fn learn(symbols: &[String]) {
    let t = net::now();
    let wanted = due(symbols, |at| at.is_none_or(|at| t - at >= FRESH));
    if !wanted.is_empty() {
        std::thread::spawn(move || {
            ask(&wanted);
            stream::told(&wanted.into_iter().map(|a| a.2).collect::<Vec<_>>());
        });
    }
}

/// The markets of `symbols`, asked for where nothing is known of them (blocks then).
pub fn know(symbols: &[String]) {
    let wanted = due(symbols, |at| at.is_none());
    if !wanted.is_empty() {
        ask(&wanted);
    }
}
