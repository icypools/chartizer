//! How late Yahoo's prices are, as its quotes say (`exchangeDataDelayedBy`): one ticker of an exchange answers for all of
//! it, an index for itself (feeds.rs `delay_key`). Asked for when something of the exchange is shown for the first time,
//! kept in a file and asked again after a week.

use crate::{cache, net, stream, yahoo_crumb_json};
use chartizer_core::feeds::{self, YahooDelay};
use chartizer_core::{lock, names};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

const FRESH: f64 = 7.0 * 86_400.0;
const RETRY: f64 = 300.0;

/// By `delay_key`: [minutes, exchange, when it was asked for]; and when each was last tried.
struct Known {
    delays: Map<String, Value>,
    tried: std::collections::BTreeMap<String, f64>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// A quote's delay: none for one it calls real-time (a US stock's), whatever its exchange's delay.
pub fn read(q: &Value) -> Option<YahooDelay> {
    let live = q["quoteSourceName"].as_str().is_some_and(|s| s.contains("Real Time"));
    Some(YahooDelay { minutes: if live { 0 } else { q["exchangeDataDelayedBy"].as_i64()? }, exchange: q["fullExchangeName"].as_str()?.to_string() })
}

/// Runs `f` on what is known, read from the file the first time.
fn with<R>(f: impl FnOnce(&mut Known) -> R) -> R {
    let mut g = lock(&KNOWN);
    f(g.get_or_insert_with(|| {
        let delays = cache::kept(&cache::file("markets", "delays"), |v| v["delays"].as_object().cloned()).map(|k| k.0).unwrap_or_default();
        for (key, d) in &delays {
            if let (Some(minutes), Some(exchange)) = (d[0].as_i64(), d[1].as_str()) {
                feeds::note_delay(key, YahooDelay { minutes, exchange: exchange.into() });
            }
        }
        Known { delays, tried: Default::default() }
    }))
}

/// The delays of what `symbols` show, those not known or a week old asked for behind the caller, who hears of them through
/// `stream::wait`.
pub fn learn(symbols: &[String]) {
    let (now, t) = (names::now(), net::now());
    let ask: Vec<(String, String, String)> = with(|k| {
        let mut ask: Vec<(String, String, String)> = vec![];
        for s in symbols {
            let Some((key, ticker)) = feeds::delay_key(s, now) else { continue };
            let due = k.delays.get(&key).and_then(|d| d[2].as_f64()).is_none_or(|at| t - at >= FRESH) && k.tried.get(&key).is_none_or(|at| t - at >= RETRY);
            if due || ask.iter().any(|a| a.0 == key) {
                k.tried.insert(key.clone(), t);
                ask.push((key, ticker, s.clone()));
            }
        }
        ask
    });
    if ask.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        // (One ticker for each.)
        let first = ask.iter().enumerate().filter(|(i, a)| ask[..*i].iter().all(|b| b.0 != a.0));
        let list = first.map(|(_, a)| crate::encode(&a.1)).collect::<Vec<_>>().join(",");
        let Ok(v) = yahoo_crumb_json(&format!("https://query1.finance.yahoo.com/v7/finance/quote?fields=exchangeDataDelayedBy,quoteSourceName,fullExchangeName&symbols={list}")) else { return };
        let quotes = v["quoteResponse"]["result"].as_array().cloned().unwrap_or_default();
        with(|k| {
            for (key, ticker, _) in &ask {
                if let Some(d) = quotes.iter().find(|q| q["symbol"].as_str().is_some_and(|s| s == ticker || key.starts_with('.') && s.ends_with(key.as_str()))).and_then(read) {
                    k.delays.insert(key.clone(), json!([d.minutes, d.exchange, t]));
                    feeds::note_delay(key, d);
                }
            }
            cache::keep(&cache::file("markets", "delays"), t, json!({"delays": k.delays}));
        });
        stream::told(&ask.into_iter().map(|a| a.2).collect::<Vec<_>>());
    });
}
