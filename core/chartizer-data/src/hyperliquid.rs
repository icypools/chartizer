//! Hyperliquid (CryptoVenues.swift's Hyperliquid parts): its markets (spot pairs, perpetuals and the HIP-3 stock-index
//! perpetuals IndexCFD uses), candles, and the market contexts (price, the price 24 hours ago, funding, open interest)
//! behind quotes and perpetual stats. Everything is a POST to https://api.hyperliquid.xyz/info.

use crate::{net, DataError, Quote};
use chartizer_core::crypto::Pair;
use chartizer_core::symbols::HIP3_PERPS;
use chartizer_core::{Bar, Interval};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const INFO: &str = "https://api.hyperliquid.xyz/info";

fn post(body: Value) -> Result<Value, DataError> {
    net::json(&net::post_json(INFO, &body, 30)?).ok_or_else(|| DataError::BadResponse("Unreadable answer from Hyperliquid".into()))
}

/// Swift's `as? Int` on a JSONSerialization number: whole numbers (2.0 too) and booleans (as 1 / 0).
fn swift_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.2e18).map(|f| f as i64)),
        _ => None,
    }
}

use crate::net::swift_bool;

/// The market list: spot pairs from `spotMeta` ("@107" is HYPE/USDC; wrapped coins such as UBTC count as BTC; where a
/// wrapped and a native token make the same pair the first, oldest, wins), perpetuals from `meta` (USDC-margined,
/// shown as USD: "BTC/USD.P"), and only the HIP-3 perpetuals IndexCFD names (every builder market would put TSLA,
/// NVDA … perps in crypto search). "BASE/QUOTE" → the market's id.
pub fn parse_markets(spot_meta: Option<&Value>, meta: Option<&Value>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Some(o) = spot_meta.and_then(Value::as_object) {
        if let (Some(tokens), Some(uni)) = (o.get("tokens").and_then(net::objects), o.get("universe").and_then(net::objects)) {
            let mut names: HashMap<i64, String> = HashMap::new();
            for t in tokens {
                if let (Some(i), Some(n)) = (t.get("index").and_then(swift_int), t.get("name").and_then(Value::as_str)) {
                    names.insert(i, n.to_string());
                }
            }
            let unwrap = |s: &str| -> String {
                match s {
                    "UBTC" => "BTC",
                    "UETH" => "ETH",
                    "USOL" => "SOL",
                    "UFART" => "FARTCOIN",
                    "UPUMP" => "PUMP",
                    "USDT0" => "USDT",
                    s => s,
                }
                .to_string()
            };
            for u in uni {
                let Some(name) = u.get("name").and_then(Value::as_str) else { continue };
                let Some(tk) = u.get("tokens").and_then(Value::as_array).and_then(|a| a.iter().map(swift_int).collect::<Option<Vec<i64>>>()) else { continue };
                if tk.len() != 2 {
                    continue;
                }
                let (Some(b0), Some(q0)) = (names.get(&tk[0]), names.get(&tk[1])) else { continue };
                let key = format!("{}/{}", unwrap(b0), unwrap(q0));
                m.entry(key).or_insert_with(|| name.to_string());
            }
        }
    }
    if let Some(uni) = meta.and_then(|v| v.get("universe")).and_then(net::objects) {
        for u in uni {
            if u.get("isDelisted").and_then(swift_bool) == Some(true) {
                continue;
            }
            if let Some(n) = u.get("name").and_then(Value::as_str) {
                m.insert(format!("{n}/USD.P"), n.to_string());
            }
        }
    }
    for (coin, base) in HIP3_PERPS {
        m.insert(format!("{base}/USD.P"), coin.to_string());
    }
    m
}

/// Downloads the market list (empty when Hyperliquid can't be reached).
pub fn markets() -> HashMap<String, String> {
    let spot = post(json!({"type": "spotMeta"})).ok();
    let meta = post(json!({"type": "meta"})).ok();
    if spot.is_none() && meta.is_none() {
        return HashMap::new();
    }
    parse_markets(spot.as_ref(), meta.as_ref())
}

/// The candleSnapshot request for a market and timeframe at `now_ms`: the latest 5000 candles (all Hyperliquid
/// keeps) of the largest of 1m, 5m, 15m, 1h, 4h that divides an intraday timeframe, daily candles otherwise.
pub fn candle_request(coin: &str, interval: Interval, now_ms: i64) -> Value {
    let m = crate::crypto::base_minutes(interval, &[1, 5, 15, 60, 240]);
    let name = match m {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1h",
        240 => "4h",
        _ => "1d",
    };
    let end = now_ms + 60_000;
    let start = end - m * 60_000 * 5000;
    json!({"type": "candleSnapshot", "req": {"coin": coin, "interval": name, "startTime": start, "endTime": end}})
}

/// A candleSnapshot answer's bars (None when it isn't a list of candles).
pub fn parse_candles(v: &Value) -> Option<Vec<Bar>> {
    let rows = net::objects(v)?;
    let n = |k: &serde_json::Map<String, Value>, f: &str| k.get(f).and_then(net::swift_num);
    Some(
        rows.iter()
            .filter_map(|k| {
                Some(Bar { time: n(k, "t")? / 1000.0, open: n(k, "o")?, high: n(k, "h")?, low: n(k, "l")?, close: n(k, "c")?, volume: n(k, "v").unwrap_or(0.0) })
            })
            .collect(),
    )
}

/// A market's raw candles (resampling and cleaning are crypto.rs's).
pub fn bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let none = || DataError::BadResponse(format!("No data from Hyperliquid for {}", p.label()));
    let v = post(candle_request(&p.rest, interval, (net::now() * 1000.0) as i64)).map_err(|_| none())?;
    parse_candles(&v).ok_or_else(none)
}

// MARK: - Market contexts

/// A `metaAndAssetCtxs` / `spotMetaAndAssetCtxs` answer by market: spot contexts name their market ("coin": "@107")
/// and are a longer list than the universe, in another order, so they're matched on that; perpetual contexts carry
/// no name and follow the universe's order.
pub fn parse_contexts(v: &Value) -> HashMap<String, Map<String, Value>> {
    let mut out = HashMap::new();
    let Some(a) = v.as_array().filter(|a| a.len() == 2) else { return out };
    let (Some(uni), Some(ctx)) = (a[0].get("universe").and_then(net::objects), net::objects(&a[1])) else { return out };
    if ctx.first().map(|c| c.contains_key("coin")).unwrap_or(false) {
        for c in ctx {
            if let Some(n) = c.get("coin").and_then(Value::as_str) {
                out.insert(n.to_string(), c.clone());
            }
        }
    } else {
        for (u, c) in uni.iter().zip(ctx.iter()) {
            if let Some(n) = u.get("name").and_then(Value::as_str) {
                out.insert(n.to_string(), (*c).clone());
            }
        }
    }
    out
}

type Contexts = Mutex<HashMap<bool, (f64, HashMap<String, Map<String, Value>>)>>;

fn contexts() -> &'static Contexts {
    static C: OnceLock<Contexts> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load(kind: &str, dex: Option<&str>) -> HashMap<String, Map<String, Value>> {
    let mut body = json!({"type": kind});
    if let Some(d) = dex {
        body["dex"] = json!(d);
    }
    post(body).map(|v| parse_contexts(&v)).unwrap_or_default()
}

/// A market's context, every market's fetched in one request and kept 5 seconds (perpetuals: the main list and each
/// HIP-3 deployer's).
pub fn context(p: &Pair) -> Option<Map<String, Value>> {
    let held = |now: f64| -> Option<Option<Map<String, Value>>> {
        let g = contexts().lock().ok()?;
        g.get(&p.perp).filter(|(t, _)| now - t <= 5.0).map(|(_, m)| m.get(&p.rest).cloned())
    };
    if let Some(c) = held(net::now()) {
        return c;
    }
    // One download at a time per list: a poll asks for its markets side by side, and each of them found the list
    // stale and downloaded it again. Whoever waited finds the fresh one.
    static FETCH: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];
    let _g = FETCH[p.perp as usize].lock().unwrap_or_else(|e| e.into_inner());
    let now = net::now();
    if let Some(c) = held(now) {
        return c;
    }
    let all = if p.perp {
        let mut all = load("metaAndAssetCtxs", None);
        let mut dexes: Vec<&str> = HIP3_PERPS.iter().map(|(c, _)| c.split(':').next().unwrap_or(c)).collect();
        dexes.sort();
        dexes.dedup();
        for d in dexes {
            for (k, v) in load("metaAndAssetCtxs", Some(d)) {
                all.entry(k).or_insert(v);
            }
        }
        all
    } else {
        load("spotMetaAndAssetCtxs", None)
    };
    let got = all.get(&p.rest).cloned();
    contexts().lock().ok()?.insert(p.perp, (now, all));
    got
}

/// The quote from a context: the mid price (else the mark) and the price 24 hours ago (Hyperliquid's daily change).
pub fn quote_from(c: &Map<String, Value>) -> Option<Quote> {
    let n = |k: &str| c.get(k).and_then(net::swift_num);
    let last = n("midPx").or_else(|| n("markPx"))?;
    Some(Quote { price: last, previous_close: n("prevDayPx").unwrap_or(last), ..Default::default() })
}

/// The quote of a market that trades only a few times an hour (`symbols::hip3_mark_quoted`): the mark price (else
/// the oracle's, else the mid) and the price 24 hours ago.
pub fn mark_quote_from(c: &Map<String, Value>) -> Option<Quote> {
    let n = |k: &str| c.get(k).and_then(net::swift_num);
    let last = n("markPx").or_else(|| n("oraclePx")).or_else(|| n("midPx"))?;
    Some(Quote { price: last, previous_close: n("prevDayPx").unwrap_or(last), ..Default::default() })
}

pub fn quote(p: &Pair) -> Result<Quote, DataError> {
    let read = if p.perp && chartizer_core::symbols::hip3_mark_quoted(&p.rest) { mark_quote_from } else { quote_from };
    context(p).as_ref().and_then(read).ok_or_else(|| DataError::BadResponse(format!("No price for {}", p.label())))
}

/// A perpetual's funding (hourly), open interest in dollars and mark price, from its context.
pub fn stats_from(c: &Map<String, Value>) -> Value {
    let n = |k: &str| c.get(k).and_then(net::swift_num);
    let oi = n("openInterest").unwrap_or(0.0) * n("markPx").unwrap_or(0.0);
    json!({"funding_rate": n("funding").unwrap_or(0.0), "funding_period": "1h", "open_interest_usd": oi, "mark": n("markPx").unwrap_or(0.0)})
}
