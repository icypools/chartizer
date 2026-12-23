//! Crypto market-cap series: TOTAL, TOTAL2, TOTAL3, OTHERS, dominance (BTC.D,
//! ETH.D, USDT.D, USDC.D, OTHERS.D) and single-coin market caps (CRYPTOCAP:BTC, ETH, USDT, USDC). All free and keyless:
//! - CoinMarketCap's web data: total market cap with BTC / ETH dominance, daily since April 2013, 5-minute, 15-minute
//!   and hourly samples, and the latest value;
//! - DefiLlama's stablecoins: USDT and USDC circulating supply (= market cap), daily since 2017;
//! - CoinGecko: the top coins by market cap (for OTHERS and live USDT / USDC).
//!
//! Answers are kept in the cache folder (cryptocap/<key>.json) and each endpoint is asked at most about once a minute.
//! OTHERS has no free history: every value seen is recorded (cryptocap/others-recorded.json), so its chart grows from
//! first use.

use crate::{net, DataError, Quote};
use chartizer_core::bars::{candles_from_samples, resample};
use chartizer_core::{symbols, Bar, Interval};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

/// One sample of the global data: total market cap and BTC / ETH dominance (percent).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct G {
    pub t: f64,
    pub total: f64,
    pub btc_d: f64,
    pub eth_d: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub t: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Latest {
    pub g: G,
    pub prev_total: Option<f64>,
    pub prev_btc_d: Option<f64>,
    pub prev_eth_d: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gecko {
    pub top: Vec<(String, f64)>,
    pub total: f64,
}

// MARK: - Reading the answers

/// A CoinMarketCap history answer's samples (a sample without its dominance or with no market cap is left out).
pub fn parse_cmc(body: &[u8]) -> Vec<G> {
    let Some(v) = net::json(body) else { return vec![] };
    let quotes = net::objects(&v["data"]["quotes"]).unwrap_or_default();
    quotes
        .iter()
        .filter_map(|q| {
            let t = net::iso8601_ms(q.get("timestamp")?.as_str()?)?;
            let usd = *net::objects(q.get("quote")?)?.first()?;
            let total = net::swift_num(usd.get("totalMarketCap")?).filter(|x| *x > 0.0)?;
            let btc_d = net::swift_num(q.get("btcDominance")?).filter(|x| *x > 0.0)?;
            let eth_d = q.get("ethDominance").and_then(net::swift_num).unwrap_or(0.0);
            Some(G { t, total, btc_d, eth_d })
        })
        .collect()
}

/// Samples by time, the first of each time kept.
pub fn dedupe(g: Vec<G>) -> Vec<G> {
    let mut seen = HashSet::new();
    let mut out: Vec<G> = g.into_iter().filter(|x| seen.insert(x.t.to_bits())).collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// CoinMarketCap's latest global data with yesterday's values (`now` when it names no time).
pub fn parse_latest(body: &[u8], now: f64) -> Option<Latest> {
    let v = net::json(body)?;
    let o = v["data"].as_object()?;
    let q = *net::objects(o.get("quotes")?)?.first()?;
    let total = net::swift_num(q.get("totalMarketCap")?)?;
    let t = q.get("last_updated").and_then(|x| x.as_str()).and_then(net::iso8601_ms).unwrap_or(now);
    let n = |m: &serde_json::Map<String, Value>, k: &str| m.get(k).and_then(net::swift_num);
    Some(Latest {
        g: G { t, total, btc_d: n(o, "btcDominance").unwrap_or(0.0), eth_d: n(o, "ethDominance").unwrap_or(0.0) },
        prev_total: n(q, "totalMarketCapYesterday"),
        prev_btc_d: n(o, "btcDominanceYesterday"),
        prev_eth_d: n(o, "ethDominanceYesterday"),
    })
}

/// DefiLlama's circulating supply; its first weeks are placeholders (USDT shows ~$110K in early 2018), so it starts
/// where the supply passes a thousandth of its peak.
pub fn parse_stable(body: &[u8]) -> Vec<P> {
    let Some(v) = net::json(body) else { return vec![] };
    let toks = net::objects(&v["tokens"]).unwrap_or_default();
    let pts: Vec<P> = toks
        .iter()
        .filter_map(|t| {
            let ts = net::swift_num(t.get("date")?)?;
            let v = net::swift_num(t.get("circulating")?.as_object()?.get("peggedUSD")?).filter(|x| *x > 0.0)?;
            Some(P { t: ts, v })
        })
        .collect();
    let peak = pts.iter().map(|p| p.v).fold(None, |m: Option<f64>, x| Some(match m { Some(m) if m >= x => m, _ => x })).unwrap_or(0.0);
    let skip = pts.iter().take_while(|p| p.v < peak * 0.001).count();
    pts[skip..].to_vec()
}

/// CoinGecko's top coins by market cap (symbol upper-cased) and its total; None without either.
pub fn parse_gecko(markets: &[u8], global: &[u8]) -> Option<Gecko> {
    let m = net::json(markets);
    let rows = m.as_ref().and_then(net::objects).unwrap_or_default();
    let top: Vec<(String, f64)> =
        rows.iter().filter_map(|r| Some((r.get("symbol")?.as_str()?.to_uppercase(), net::swift_num(r.get("market_cap")?)?))).collect();
    let total = net::json(global).and_then(|g| net::swift_num(&g["data"]["total_market_cap"]["usd"])).unwrap_or(0.0);
    (!top.is_empty() && total > 0.0).then_some(Gecko { top, total })
}

// MARK: - Series

/// A market series' value from a global sample (None for the stablecoin and OTHERS series).
pub fn value(s: &str, g: &G) -> Option<f64> {
    Some(match s {
        "TOTAL" => g.total,
        "TOTAL2" => g.total * (1.0 - g.btc_d / 100.0),
        "TOTAL3" => g.total * (1.0 - (g.btc_d + g.eth_d) / 100.0),
        "BTC.D" => g.btc_d,
        "ETH.D" => g.eth_d,
        "BTC" => g.total * g.btc_d / 100.0,
        "ETH" => g.total * g.eth_d / 100.0,
        _ => return None,
    })
}

fn is_market(s: &str) -> bool {
    matches!(s, "TOTAL" | "TOTAL2" | "TOTAL3" | "BTC.D" | "ETH.D" | "BTC" | "ETH")
}

/// What a series is built from, fetched (or not) by the caller.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// CoinMarketCap samples at the chart's resolution (daily for daily and longer charts).
    pub global: Vec<G>,
    /// CoinMarketCap's daily samples (the stablecoin dominance divides by the same day's total).
    pub daily: Vec<G>,
    pub latest: Option<Latest>,
    pub stable: Vec<P>,
    pub gecko: Option<Gecko>,
    /// OTHERS' recorded values, the latest one included.
    pub others: Vec<P>,
}

/// OTHERS now: CoinGecko's total less its top 10.
pub fn others_now(g: &Gecko) -> (f64, f64) {
    let top10 = g.top.iter().take(10).fold(0.0, |a, x| a + x.1);
    (g.total - top10, g.total)
}

/// The recorded OTHERS values with `v` added at `now` when the last one is over 4 minutes old.
pub fn others_with(mut pts: Vec<P>, v: Option<f64>, now: f64) -> Vec<P> {
    if let Some(v) = v {
        if pts.last().map(|p| now - p.t > 240.0).unwrap_or(true) {
            pts.push(P { t: now, v });
        }
    }
    pts
}

/// The points of a series (`s`: TOTAL, BTC.D, USDT …) from its inputs; `now` stamps the live values.
pub fn points_from(s: &str, inp: &Inputs, now: f64) -> Vec<P> {
    if is_market(s) {
        let mut pts: Vec<P> = inp.global.iter().filter_map(|x| value(s, x).map(|v| P { t: x.t, v })).collect();
        if let Some(l) = &inp.latest {
            if let Some(v) = value(s, &l.g) {
                if l.g.t > pts.last().map(|p| p.t).unwrap_or(0.0) {
                    pts.push(P { t: l.g.t, v });
                }
            }
        }
        return pts;
    }
    match s {
        "USDT" | "USDC" => {
            let mut pts = inp.stable.clone();
            if let Some(live) = inp.gecko.as_ref().and_then(|g| g.top.iter().find(|x| x.0 == s).map(|x| x.1)) {
                pts.push(P { t: now, v: live });
            }
            pts
        }
        "USDT.D" | "USDC.D" => {
            let mut by_day: HashMap<i64, f64> = HashMap::new();
            for x in &inp.stable {
                by_day.insert(swift_int(x.t / 86_400.0), x.v);
            }
            let mut pts: Vec<P> =
                inp.daily.iter().filter_map(|x| by_day.get(&swift_int(x.t / 86_400.0)).map(|v| P { t: x.t, v: v / x.total * 100.0 })).collect();
            let coin = if s == "USDT.D" { "USDT" } else { "USDC" };
            if let Some(g) = &inp.gecko {
                if let Some(live) = g.top.iter().find(|x| x.0 == coin).map(|x| x.1) {
                    pts.push(P { t: now, v: live / g.total * 100.0 });
                }
            }
            pts
        }
        "OTHERS" => inp.others.clone(),
        "OTHERS.D" => match &inp.gecko {
            Some(g) => {
                let (o, t) = others_now(g);
                vec![P { t: now, v: o / t * 100.0 }]
            }
            None => vec![],
        },
        _ => vec![],
    }
}

/// Swift's `Int(x)` (toward zero) for the day numbers.
fn swift_int(x: f64) -> i64 {
    x.trunc() as i64
}

/// A series' latest value and the one about a day before (the market series: CoinMarketCap's yesterday values).
pub fn quote_from(s: &str, inp: &Inputs, now: f64) -> Option<Quote> {
    if is_market(s) {
        let l = inp.latest.as_ref()?;
        let v = value(s, &l.g)?;
        let y = G { t: 0.0, total: l.prev_total.unwrap_or(l.g.total), btc_d: l.prev_btc_d.unwrap_or(l.g.btc_d), eth_d: l.prev_eth_d.unwrap_or(l.g.eth_d) };
        return Some(Quote { price: v, previous_close: value(s, &y).unwrap_or(v), ..Default::default() });
    }
    let pts = points_from(s, inp, now);
    let last = *pts.last()?;
    let prev = pts
        .iter()
        .rev()
        .find(|p| last.t - p.t >= 86_400.0 * 0.9)
        .map(|p| p.v)
        .or_else(|| (pts.len() > 1).then(|| pts[pts.len() - 2].v))
        .unwrap_or(last.v);
    Some(Quote { price: last.v, previous_close: prev, ..Default::default() })
}

// MARK: - Fetching with the disk cache


fn dir() -> Option<PathBuf> {
    net::cache_dir().map(|d| d.join("cryptocap"))
}

type Mem = Mutex<HashMap<String, (f64, Arc<Vec<u8>>)>>;

fn mem() -> &'static Mem {
    static M: OnceLock<Mem> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key_lock(key: &str) -> Arc<Mutex<()>> {
    static L: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let mut m = L.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    m.entry(key.to_string()).or_default().clone()
}

fn modified(p: &PathBuf) -> Option<f64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

/// Cached GET: memory, then the cache file if younger than `ttl`, else the network (one request per key at a time),
/// falling back on a stale file when it fails.
fn get(key: &str, url: &str, ttl: f64) -> Result<Arc<Vec<u8>>, DataError> {
    let lock = key_lock(key);
    let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
    let now = net::now();
    if let Some((t, d)) = mem().lock().ok().and_then(|m| m.get(key).cloned()) {
        if now - t < ttl {
            return Ok(d);
        }
    }
    let file = dir().map(|d| d.join(format!("{key}.json")));
    if let Some(f) = &file {
        if let Some(m) = modified(f).filter(|m| now - m < ttl) {
            if let Ok(d) = std::fs::read(f) {
                let d = Arc::new(d);
                if let Ok(mut mm) = mem().lock() {
                    mm.insert(key.to_string(), (m, d.clone()));
                }
                return Ok(d);
            }
        }
    }
    match net::get(url, &[("User-Agent", net::UA), ("Accept", "application/json")], 20) {
        Ok(d) => {
            if let Some(f) = &file {
                let _ = std::fs::create_dir_all(f.parent().unwrap());
                let tmp = f.with_extension("tmp");
                if std::fs::write(&tmp, &d).is_ok() {
                    let _ = std::fs::rename(&tmp, f);
                }
            }
            let d = Arc::new(d);
            if let Ok(mut mm) = mem().lock() {
                mm.insert(key.to_string(), (net::now(), d.clone()));
            }
            Ok(d)
        }
        Err(e) => match file.and_then(|f| std::fs::read(f).ok()) {
            Some(d) => Ok(Arc::new(d)),
            None => Err(match e {
                DataError::BadResponse(_) => DataError::BadResponse(format!("HTTP error from {}", url.split('/').nth(2).unwrap_or(""))),
                e => e,
            }),
        },
    }
}

fn cmc(interval: &str, from: f64, to: f64, key: &str, ttl: f64) -> Result<Vec<G>, DataError> {
    let url = format!(
        "https://api.coinmarketcap.com/data-api/v3/global-metrics/quotes/historical?format=chart&interval={interval}&timeStart={}&timeEnd={}",
        from as i64, to as i64
    );
    Ok(parse_cmc(&get(key, &url, ttl)?))
}

/// Daily samples since 2013, in chunks of 2,000 days (finished chunks kept a week, the current one 10 minutes).
fn daily() -> Result<Vec<G>, DataError> {
    let (start, chunk, now) = (1_367_107_200.0, 2000.0 * 86_400.0, net::now());
    let (mut out, mut a, mut k) = (Vec::new(), start, 0);
    while a < now {
        let b = f64::min(a + chunk, now);
        let last = b >= now;
        let key = format!("cmc-1d-{k}{}", if last { "-live" } else { "" });
        out.extend(cmc("1d", a, if last { now } else { b }, &key, if last { 600.0 } else { 7.0 * 86_400.0 })?);
        a = b;
        k += 1;
    }
    Ok(dedupe(out))
}

/// Intraday samples at one resolution over `days` back, in fixed chunks of 2,000 points (finished chunks kept a day,
/// the current one a minute).
fn intraday(res: &str, minutes: f64, days: f64) -> Result<Vec<G>, DataError> {
    let now = net::now();
    let chunk = 2000.0 * minutes * 60.0;
    let mut out = Vec::new();
    let mut k = ((now - days * 86_400.0) / chunk).floor() as i64;
    while (k as f64) * chunk < now {
        let a = k as f64 * chunk;
        let b = a + chunk;
        let live = b >= now;
        let key = format!("cmc-{res}-{k}{}", if live { "-live" } else { "" });
        out.extend(cmc(res, a, if live { now } else { b }, &key, if live { 60.0 } else { 86_400.0 })?);
        k += 1;
    }
    Ok(dedupe(out))
}

fn latest() -> Result<Latest, DataError> {
    let d = get("cmc-latest", "https://api.coinmarketcap.com/data-api/v3/global-metrics/quotes/latest", 60.0)?;
    parse_latest(&d, net::now()).ok_or_else(|| DataError::BadResponse("No CoinMarketCap global data".into()))
}

fn stable(coin: &str) -> Result<Vec<P>, DataError> {
    let id = if coin == "USDT" { 1 } else { 2 };
    Ok(parse_stable(&get(&format!("llama-{id}"), &format!("https://stablecoins.llama.fi/stablecoin/{id}"), 3600.0)?))
}

fn gecko() -> Result<Gecko, DataError> {
    let m = get("cg-markets", "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&order=market_cap_desc&per_page=20&page=1", 60.0)?;
    let g = get("cg-global", "https://api.coingecko.com/api/v3/global", 60.0)?;
    parse_gecko(&m, &g).ok_or_else(|| DataError::BadResponse("No CoinGecko market data".into()))
}

fn others_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

/// The recorded OTHERS file ([{"t":…,"v":…}], as JSONEncoder wrote it); unreadable as a whole when one entry is.
pub fn parse_recorded(v: &Value) -> Vec<P> {
    let Some(a) = v.as_array() else { return vec![] };
    let pts: Option<Vec<P>> = a.iter().map(|x| Some(P { t: x.get("t")?.as_f64()?, v: x.get("v")?.as_f64()? })).collect();
    pts.unwrap_or_default()
}

/// The recorded OTHERS values, with `v` added (and saved) when given and the last is over 4 minutes old.
fn others_history(v: Option<f64>) -> Vec<P> {
    let _g = others_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Some(file) = dir().map(|d| d.join("others-recorded.json")) else { return vec![] };
    let pts: Vec<P> = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|v| parse_recorded(&v))
        .unwrap_or_default();
    let n = pts.len();
    let out = others_with(pts, v, net::now());
    if out.len() > n {
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        let r: Vec<Value> = out.iter().map(|p| serde_json::json!({"t": p.t, "v": p.v})).collect();
        if let Ok(text) = serde_json::to_vec(&r) {
            let tmp = file.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &file);
            }
        }
    }
    out
}

/// What a series needs, fetched, for a timeframe (one resolution per timeframe, so there is no seam between sources:
/// 5-minute samples (30 days) under 15 minutes, 15-minute (60 days) up to 45 minutes, hourly (a year) for hours,
/// daily since 2013).
fn inputs(s: &str, interval: Interval) -> Result<Inputs, DataError> {
    let mut inp = Inputs::default();
    if is_market(s) {
        inp.global = match interval.minutes() {
            None => daily()?,
            Some(m) if m < 15 => intraday("5m", 5.0, 30.0)?,
            Some(m) if m < 60 => intraday("15m", 15.0, 60.0)?,
            Some(_) => intraday("1h", 60.0, 365.0)?,
        };
        inp.latest = latest().ok();
        return Ok(inp);
    }
    match s {
        "USDT" | "USDC" => {
            inp.stable = stable(s)?;
            inp.gecko = gecko().ok();
        }
        "USDT.D" | "USDC.D" => {
            inp.stable = stable(&s[..4])?;
            inp.daily = daily()?;
            inp.gecko = gecko().ok();
        }
        "OTHERS" | "OTHERS.D" => {
            inp.gecko = gecko().ok();
            inp.others = others_history(inp.gecko.as_ref().map(|g| others_now(g).0));
        }
        _ => {}
    }
    Ok(inp)
}

/// A market-cap symbol's bars: its samples as candles, resampled in UTC days.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let s = symbols::cap_series(symbol).ok_or_else(|| DataError::BadResponse(format!("No data yet for {symbol}")))?;
    let pts = points_from(s, &inputs(s, interval)?, net::now());
    if pts.is_empty() {
        return Err(DataError::BadResponse(format!("No data yet for {s}")));
    }
    let samples: Vec<(f64, f64)> = pts.iter().map(|p| (p.t, p.v)).collect();
    Ok(resample(&candles_from_samples(&samples), interval, chrono_tz::UTC))
}

/// The latest value with the change over 24 hours.
pub fn quote(symbol: &str) -> Result<Quote, DataError> {
    let s = symbols::cap_series(symbol).ok_or_else(|| DataError::BadResponse(String::new()))?;
    let inp = if is_market(s) {
        Inputs { latest: Some(latest()?), ..Default::default() }
    } else {
        inputs(s, Interval::D1)?
    };
    quote_from(s, &inp, net::now()).ok_or_else(|| DataError::BadResponse(String::new()))
}
