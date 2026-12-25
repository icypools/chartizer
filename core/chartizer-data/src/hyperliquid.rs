//! Hyperliquid: its markets (spot pairs, perpetuals and the HIP-3 stock-index
//! perpetuals behind the index names), candles, and the market contexts (price, the price 24 hours ago, funding, open interest)
//! behind quotes and perpetual stats. Everything is a POST to https://api.hyperliquid.xyz/info.

use crate::{memo::Memo, net, DataError, Quote};
use chartizer_core::crypto::Pair;
use chartizer_core::symbols::{hip3_bases, HIP3_DEX};
use chartizer_core::{Bar, Interval};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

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

use crate::net::bool_like;

/// Under this much traded in a day (dollars) a market has a trade only every few minutes or hours: it is quoted at its mark
/// price (symbols.rs `hip3_mark_quoted`).
const THIN: f64 = 1_000_000.0;

/// The coin a token stands for: a bridged one's own ("Unit Bitcoin" UBTC is BTC, "Unit Fartcoin" UFART is FARTCOIN: the
/// name without its U, or the full name, when Hyperliquid has a perpetual of it), Tether's USDT0 USDT, any other itself.
fn coin_of(token: &str, full: &str, perps: &HashSet<&str>) -> String {
    if token == "USDT0" {
        return "USDT".into();
    }
    let Some(unit) = full.strip_prefix("Unit ") else { return token.into() };
    let own = [token.strip_prefix('U').unwrap_or(token).to_string(), unit.to_uppercase()];
    own.into_iter().find(|c| perps.contains(c.as_str())).unwrap_or_else(|| token.into())
}

/// The market list: spot pairs from `spotMeta` ("@107" is HYPE/USDC; bridged coins such as UBTC count as BTC; where a
/// bridged and a native token make the same pair the first, oldest, wins), perpetuals from `meta` (USDC-margined,
/// shown as USD: "BTC/USD.P"). "BASE/QUOTE" → the market's id.
pub fn parse_markets(spot_meta: Option<&Value>, meta: Option<&Value>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let perps = meta.map(listed).unwrap_or_default();
    if let Some(o) = spot_meta.and_then(Value::as_object) {
        if let (Some(tokens), Some(uni)) = (o.get("tokens").and_then(net::objects), o.get("universe").and_then(net::objects)) {
            let known: HashSet<&str> = perps.iter().copied().collect();
            let mut names: HashMap<i64, String> = HashMap::new();
            for t in tokens {
                if let (Some(i), Some(n)) = (t.get("index").and_then(swift_int), t.get("name").and_then(Value::as_str)) {
                    names.insert(i, coin_of(n, t.get("fullName").and_then(Value::as_str).unwrap_or(""), &known));
                }
            }
            for u in uni {
                let Some(name) = u.get("name").and_then(Value::as_str) else { continue };
                let Some(tk) = u.get("tokens").and_then(Value::as_array).and_then(|a| a.iter().map(swift_int).collect::<Option<Vec<i64>>>()) else { continue };
                if tk.len() != 2 {
                    continue;
                }
                let (Some(b0), Some(q0)) = (names.get(&tk[0]), names.get(&tk[1])) else { continue };
                m.entry(format!("{b0}/{q0}")).or_insert_with(|| name.to_string());
            }
        }
    }
    m.extend(perps.into_iter().map(|n| (format!("{n}/USD.P"), n.to_string())));
    m
}

/// The perpetuals a `meta` answer lists, the delisted ones left out.
fn listed(meta: &Value) -> Vec<&str> {
    let uni = meta.get("universe").and_then(net::objects).unwrap_or_default();
    uni.into_iter().filter(|u| u.get("isDelisted").and_then(bool_like) != Some(true)).filter_map(|u| u.get("name").and_then(Value::as_str)).collect()
}

/// trade.xyz's perpetuals that the index and commodity names use, from its `metaAndAssetCtxs` answer (all of its markets
/// would put TSLA, NVDA … perps in the crypto search): base → whether it is quoted at its mark price.
pub fn parse_hip3(v: &Value) -> BTreeMap<String, bool> {
    let (listed, ctx) = (listed(&v[0]), parse_contexts(v));
    let thin = |coin: &str| ctx.get(coin).and_then(|c| c.get("dayNtlVlm")).and_then(net::num).is_some_and(|d| d < THIN);
    hip3_bases().map(|b| (b, format!("{HIP3_DEX}:{b}"))).filter(|(_, coin)| listed.contains(&coin.as_str())).map(|(b, coin)| (b.to_string(), thin(&coin))).collect()
}

/// Downloads the market list and the index and commodity names' perpetuals (both empty when a part of them can't be reached).
pub fn markets() -> (HashMap<String, String>, BTreeMap<String, bool>) {
    let [spot, meta, xyz] = [json!({"type": "spotMeta"}), json!({"type": "meta"}), json!({"type": "metaAndAssetCtxs", "dex": HIP3_DEX})].map(post);
    match (spot, meta, xyz) {
        (Ok(spot), Ok(meta), Ok(xyz)) => {
            let hip3 = parse_hip3(&xyz);
            let mut m = parse_markets(Some(&spot), Some(&meta));
            m.extend(hip3.keys().map(|b| (format!("{b}/USD.P"), format!("{HIP3_DEX}:{b}"))));
            (m, hip3)
        }
        _ => Default::default(),
    }
}

/// The candleSnapshot request for a market and timeframe at `now_ms`: the latest 5000 candles (all Hyperliquid
/// keeps) of the largest of 1m, 5m, 15m, 1h, 4h that divides an intraday timeframe, daily candles otherwise.
pub fn candle_request(coin: &str, interval: Interval, now_ms: i64) -> Value {
    let m = interval.base(&[1, 5, 15, 60, 240, 1440]);
    let end = now_ms + 60_000;
    let start = end - m * 60_000 * 5000;
    json!({"type": "candleSnapshot", "req": {"coin": coin, "interval": crate::crypto::candle_name(m), "startTime": start, "endTime": end}})
}

/// A candleSnapshot answer's bars (None when it isn't a list of candles).
pub fn parse_candles(v: &Value) -> Option<Vec<Bar>> {
    let rows = net::objects(v)?;
    let n = |k: &serde_json::Map<String, Value>, f: &str| k.get(f).and_then(net::num);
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

fn load(kind: &str, dex: Option<&str>) -> HashMap<String, Map<String, Value>> {
    let mut body = json!({"type": kind});
    if let Some(d) = dex {
        body["dex"] = json!(d);
    }
    post(body).map(|v| parse_contexts(&v)).unwrap_or_default()
}

/// A market's context, every market's fetched in one request and kept 5 seconds (perpetuals: the main list and
/// trade.xyz's).
pub fn context(p: &Pair) -> Option<Map<String, Value>> {
    static KEPT: Memo<bool, Arc<HashMap<String, Map<String, Value>>>> = Memo::new(2);
    let all = KEPT.get(p.perp, 5.0, || {
        if !p.perp {
            return Ok(Arc::new(load("spotMetaAndAssetCtxs", None)));
        }
        let mut all = load("metaAndAssetCtxs", None);
        for (k, v) in load("metaAndAssetCtxs", Some(HIP3_DEX)) {
            all.entry(k).or_insert(v);
        }
        Ok(Arc::new(all))
    });
    all.ok()?.get(&p.rest).cloned()
}

/// The quote from a context: the mid price (else the mark) and the price 24 hours ago (Hyperliquid's daily change).
pub fn quote_from(c: &Map<String, Value>) -> Option<Quote> {
    let n = |k: &str| c.get(k).and_then(net::num);
    let last = n("midPx").or_else(|| n("markPx"))?;
    Some(Quote { price: last, previous_close: n("prevDayPx").unwrap_or(last), ..Default::default() })
}

/// The quote of a market that trades only a few times an hour (`symbols::hip3_mark_quoted`): the mark price (else
/// the oracle's, else the mid) and the price 24 hours ago.
pub fn mark_quote_from(c: &Map<String, Value>) -> Option<Quote> {
    let n = |k: &str| c.get(k).and_then(net::num);
    let last = n("markPx").or_else(|| n("oraclePx")).or_else(|| n("midPx"))?;
    Some(Quote { price: last, previous_close: n("prevDayPx").unwrap_or(last), ..Default::default() })
}

pub fn quote(p: &Pair) -> Result<Quote, DataError> {
    let read = if p.perp && chartizer_core::symbols::hip3_mark_quoted(&p.rest) { mark_quote_from } else { quote_from };
    context(p).as_ref().and_then(read).ok_or_else(|| DataError::BadResponse(format!("No price for {}", p.label())))
}

/// A perpetual's funding (hourly), open interest in dollars and mark price, from its context.
pub fn stats_from(c: &Map<String, Value>) -> Value {
    let n = |k: &str| c.get(k).and_then(net::num);
    let oi = n("openInterest").unwrap_or(0.0) * n("markPx").unwrap_or(0.0);
    json!({"funding_rate": n("funding").unwrap_or(0.0), "funding_period": "1h", "open_interest_usd": oi, "mark": n("markPx").unwrap_or(0.0)})
}
