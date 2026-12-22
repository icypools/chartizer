//! Crypto from several exchanges' free public market data, no keys (CryptoVenues.swift, MultiCryptoProvider):
//! Coinbase, Kraken, Binance (its public data mirror), OKX and Hyperliquid (hyperliquid.rs). Each exchange's list of markets is downloaded once a
//! day (kept in a cache file) and routes a symbol to the exchange that lists it (`chartizer_core::crypto`). Daily and
//! longer charts on a spot symbol's default feed are stitched: older bars from whichever exchange has the longest
//! history go in front, when the two agree within 1% where they meet. A feed picked for a symbol (prefs.json
//! "crypto.feeds", the Feed menu) is used alone.

use super::{coinbase, DataError, Quote};
use crate::net::{arrays, objects, swift_bool, swift_num as num, swift_split};
use chartizer_core::bars::{clean, resample};
use chartizer_core::crypto::{feed_for, Directory, Pair, Venue};
use chartizer_core::{Bar, Interval};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const KRAKEN: &str = "https://api.kraken.com/0/public";
const BINANCE: &str = "https://data-api.binance.vision/api/v3";
const OKX: &str = "https://www.okx.com/api/v5";

/// A GET read as JSONSerialization reads it (on Apple through URLSession), one retry after a network error.
fn get(url: &str) -> Result<Value, DataError> {
    let headers = [("User-Agent", "Chartizer/0.1"), ("Accept", "application/json")];
    for attempt in 0..2 {
        match crate::net::get(url, &headers, 30) {
            Ok(b) => return crate::net::json(&b).ok_or_else(|| DataError::BadResponse("Unexpected response".into())),
            Err(DataError::Network(_)) if attempt == 0 => std::thread::sleep(Duration::from_millis(400)),
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The largest of `bases` (minutes) that divides the timeframe; 1440 (daily candles) for daily and longer.
pub fn base_minutes(interval: Interval, bases: &[i64]) -> i64 {
    match interval.minutes() {
        Some(m) => bases.iter().copied().filter(|b| m % b == 0).max().unwrap_or(1),
        None => 1440,
    }
}

// MARK: Market lists (parsers are public for the offline tests)

/// Coinbase /products: online, tradable pairs.
pub fn parse_coinbase_products(v: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for p in objects(v).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(p, "id"), str_of(p, "base_currency"), str_of(p, "quote_currency")) else { continue };
        if str_of(p, "status") != Some("online") || p.get("trading_disabled").and_then(swift_bool) == Some(true) {
            continue;
        }
        m.insert(format!("{b}/{q}"), id.to_string());
    }
    m
}

fn str_of<'a>(o: &'a serde_json::Map<String, Value>, k: &str) -> Option<&'a str> {
    o.get(k).and_then(Value::as_str)
}

/// Kraken /AssetPairs: named by their websocket name ("XBT/USD", with XBT as BTC and XDG as DOGE), REST id the key.
pub fn parse_kraken_pairs(v: &Value) -> HashMap<String, String> {
    let fix = |s: &str| match s {
        "XBT" => "BTC".to_string(),
        "XDG" => "DOGE".to_string(),
        s => s.to_string(),
    };
    let mut m = HashMap::new();
    for (key, p) in v["result"].as_object().into_iter().flatten() {
        let Some(p) = p.as_object() else { continue };
        let Some(ws) = str_of(p, "wsname") else { continue };
        if str_of(p, "status").unwrap_or("online") != "online" {
            continue;
        }
        let parts: Vec<String> = swift_split(ws, '/').into_iter().map(fix).collect();
        if parts.len() == 2 {
            m.insert(format!("{}/{}", parts[0], parts[1]), key.clone());
        }
    }
    m
}

/// Binance /exchangeInfo (asked for trading spot pairs only).
pub fn parse_binance_exchange_info(v: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for s in objects(&v["symbols"]).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(s, "symbol"), str_of(s, "baseAsset"), str_of(s, "quoteAsset")) else { continue };
        m.insert(format!("{b}/{q}"), id.to_string());
    }
    m
}

/// OKX /public/instruments: live spot pairs, and linear perpetual swaps (BTC-USDT-SWAP) as "BTC/USDT.P".
pub fn parse_okx_instruments(spot: &Value, swap: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for s in objects(&spot["data"]).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(s, "instId"), str_of(s, "baseCcy"), str_of(s, "quoteCcy")) else { continue };
        if str_of(s, "state") == Some("live") {
            m.insert(format!("{b}/{q}"), id.to_string());
        }
    }
    for s in objects(&swap["data"]).unwrap_or_default() {
        let Some(id) = str_of(s, "instId") else { continue };
        if str_of(s, "state") != Some("live") || str_of(s, "ctType") != Some("linear") {
            continue;
        }
        let Some(fam) = str_of(s, "instFamily") else { continue };
        if let [b, q] = swift_split(fam, '-')[..] {
            m.insert(format!("{b}/{q}.P"), id.to_string());
        }
    }
    m
}

fn fetch_lists(old: Option<&Directory>) -> Directory {
    let jobs: Vec<(Venue, std::thread::JoinHandle<HashMap<String, String>>)> = vec![
        (Venue::Coinbase, std::thread::spawn(|| get("https://api.exchange.coinbase.com/products").map(|v| parse_coinbase_products(&v)).unwrap_or_default())),
        (Venue::Kraken, std::thread::spawn(|| get(&format!("{KRAKEN}/AssetPairs")).map(|v| parse_kraken_pairs(&v)).unwrap_or_default())),
        (
            Venue::Binance,
            std::thread::spawn(|| get(&format!("{BINANCE}/exchangeInfo?permissions=SPOT&symbolStatus=TRADING")).map(|v| parse_binance_exchange_info(&v)).unwrap_or_default()),
        ),
        (
            Venue::Okx,
            std::thread::spawn(|| {
                let spot = get(&format!("{OKX}/public/instruments?instType=SPOT")).unwrap_or(Value::Null);
                let swap = get(&format!("{OKX}/public/instruments?instType=SWAP")).unwrap_or(Value::Null);
                parse_okx_instruments(&spot, &swap)
            }),
        ),
        (Venue::Hyperliquid, std::thread::spawn(crate::hyperliquid::markets)),
    ];
    let mut d = Directory::default();
    for (v, h) in jobs {
        let m = h.join().unwrap_or_default();
        // Keep yesterday's list for a venue whose download failed.
        let m = if m.is_empty() { old.and_then(|o| o.markets.get(&v).cloned()).unwrap_or_default() } else { m };
        d.markets.insert(v, m);
    }
    d
}

// MARK: The directory (cached a day)

struct Dir {
    dir: Option<Arc<Directory>>,
    fetched: f64,
    /// The last download attempt (offline, it isn't retried for 5 minutes).
    tried: f64,
}

fn dir_state() -> &'static Mutex<Dir> {
    static D: OnceLock<Mutex<Dir>> = OnceLock::new();
    D.get_or_init(|| {
        let (dir, fetched) = read_cache().map(|(d, t)| (Some(Arc::new(d)), t)).unwrap_or((None, 0.0));
        Mutex::new(Dir { dir, fetched, tried: 0.0 })
    })
}

fn cache_dir_override() -> &'static Mutex<Option<std::path::PathBuf>> {
    static C: OnceLock<Mutex<Option<std::path::PathBuf>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

/// Where to keep the market lists (an app's own cache folder, e.g. on Android); else the user's cache folder.
pub fn set_cache_dir(dir: &str) {
    if dir.is_empty() {
        return;
    }
    if let Ok(mut c) = cache_dir_override().lock() {
        *c = Some(std::path::PathBuf::from(dir));
    }
    let mut g = dir_state().lock().unwrap_or_else(|e| e.into_inner());
    if g.dir.is_none() {
        if let Some((d, t)) = read_cache() {
            g.dir = Some(Arc::new(d));
            g.fetched = t;
        }
    }
}

fn cache_path() -> Option<std::path::PathBuf> {
    if let Some(d) = cache_dir_override().lock().ok().and_then(|c| c.clone()) {
        return Some(d.join("crypto-markets.json"));
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    Some(base.join("chartizer").join("crypto-markets.json"))
}

fn read_cache() -> Option<(Directory, f64)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(cache_path()?).ok()?).ok()?;
    let mut d = Directory::from_json(&v["markets"]);
    // The HIP-3 perpetuals the index names use are listed whatever the cached list (one saved before a market was
    // added there still has them).
    if let Some(m) = d.markets.get_mut(&Venue::Hyperliquid).filter(|m| !m.is_empty()) {
        for (coin, base) in chartizer_core::symbols::HIP3_PERPS {
            m.entry(format!("{base}/USD.P")).or_insert_with(|| coin.to_string());
        }
    }
    d.is_loaded().then(|| (d, v["fetched"].as_f64().unwrap_or(0.0)))
}

fn write_cache(d: &Directory, t: f64) {
    if let Some(p) = cache_path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, json!({"fetched": t, "markets": d.to_json()}).to_string());
    }
}

/// The exchanges' market lists, downloaded when missing or a day old (blocks then; run off the UI thread).
pub fn directory() -> Arc<Directory> {
    if let Some(d) = fresh() {
        return d;
    }
    // One download at a time; whoever waited finds the fresh lists.
    static FETCH: Mutex<()> = Mutex::new(());
    let _g = FETCH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = fresh() {
        return d;
    }
    refresh()
}

fn fresh() -> Option<Arc<Directory>> {
    let g = dir_state().lock().unwrap_or_else(|e| e.into_inner());
    match &g.dir {
        Some(d) if now() - g.fetched < 86_400.0 || now() - g.tried < 300.0 => Some(d.clone()),
        None if now() - g.tried < 300.0 => Some(Arc::new(Directory::default())),
        _ => None,
    }
}

/// The lists already in memory or in the cache, with no network (the instant part of a search).
pub fn directory_cached() -> Option<Arc<Directory>> {
    dir_state().lock().ok()?.dir.clone()
}

/// Downloads the market lists now.
pub fn refresh() -> Arc<Directory> {
    let old = directory_cached();
    let d = fetch_lists(old.as_deref());
    let mut g = dir_state().lock().unwrap_or_else(|e| e.into_inner());
    g.tried = now();
    if d.is_loaded() {
        let t = now();
        write_cache(&d, t);
        // The first lists: what was charted without them came from Coinbase.
        if g.dir.is_none() {
            crate::shelf::sources_changed();
        }
        g.dir = Some(Arc::new(d));
        g.fetched = t;
    }
    // Offline with no list yet: an empty directory routes everything to Coinbase, as the Coinbase-only app did.
    g.dir.clone().unwrap_or_default()
}

// MARK: Feed choice per symbol (prefs.json "crypto.feeds")

fn feeds() -> &'static Mutex<Value> {
    static F: OnceLock<Mutex<Value>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(json!({})))
}

/// The feed choices, from prefs.json's text (call at start and after each change).
pub fn load_feeds(prefs_file: &str) {
    let v: Value = serde_json::from_str(prefs_file).unwrap_or(Value::Null);
    let mut changed = crate::index::load(&v);
    if let Ok(mut f) = feeds().lock() {
        let picks = v.get("crypto.feeds").filter(|x| x.is_object()).cloned().unwrap_or_else(|| json!({}));
        changed |= *f != picks;
        *f = picks;
    }
    if changed {
        crate::shelf::sources_changed();
    }
}

/// The market picked for a symbol in the Feed menu, if any.
pub fn feed(symbol: &str) -> Option<String> {
    feed_for(&*feeds().lock().ok()?, symbol)
}

/// Where a symbol's prices come from: its picked feed, else its own exchange (or the first that lists it).
pub fn pair(symbol: &str) -> Option<Pair> {
    let d = directory();
    let raw = feed(symbol).unwrap_or_else(|| symbol.to_string());
    d.resolve(&raw)
}

/// The Feed menu for a crypto symbol: the default market, the picked one and every market on each exchange.
pub fn feed_menu(symbol: &str) -> Value {
    let d = directory();
    let all = d.feeds(symbol);
    json!({
        "default": d.resolve(symbol).map(|p| p.label()),
        "current": feed(symbol),
        "source": pair(symbol).map(|p| p.label()),
        "spot": all.iter().filter(|p| !p.perp).map(Pair::to_json).collect::<Vec<_>>(),
        "perp": all.iter().filter(|p| p.perp).map(Pair::to_json).collect::<Vec<_>>(),
    })
}

// MARK: Bars

/// Kraken /OHLC: `{"result": {"XXBTZUSD": [[time, open, high, low, close, vwap, volume, count], …], "last": …}}`.
pub fn parse_kraken_ohlc(v: &Value) -> Vec<Bar> {
    let Some(rows) = v["result"].as_object().and_then(|o| o.iter().find(|(k, _)| k.as_str() != "last")).and_then(|(_, r)| arrays(r)) else { return vec![] };
    rows.into_iter()
        .filter_map(|a| {
            if a.len() < 7 {
                return None;
            }
            Some(Bar { time: num(&a[0])?, open: num(&a[1])?, high: num(&a[2])?, low: num(&a[3])?, close: num(&a[4])?, volume: num(&a[6]).unwrap_or(0.0) })
        })
        .collect()
}

/// `[[time ms, open, high, low, close, volume, …], …]` rows (Binance klines, OKX candles) to bars, in their order.
fn ms_rows(rows: Vec<&Vec<Value>>) -> Vec<Bar> {
    rows.into_iter()
        .filter_map(|a| {
            if a.len() < 6 {
                return None;
            }
            Some(Bar { time: num(&a[0])? / 1000.0, open: num(&a[1])?, high: num(&a[2])?, low: num(&a[3])?, close: num(&a[4])?, volume: num(&a[5]).unwrap_or(0.0) })
        })
        .collect()
}

/// Binance /klines: `[[openTime ms, open, high, low, close, volume, …], …]`, oldest first.
pub fn parse_binance_klines(v: &Value) -> Vec<Bar> {
    arrays(v).map(ms_rows).unwrap_or_default()
}

/// OKX /market/history-candles: `{"data": [[ts ms, o, h, l, c, vol, …], …]}`, newest first; returned oldest first.
pub fn parse_okx_candles(v: &Value) -> Vec<Bar> {
    let mut out = arrays(&v["data"]).map(ms_rows).unwrap_or_default();
    out.reverse();
    out
}

fn kraken_error(v: &Value) -> Option<String> {
    v["error"].as_array().and_then(|e| e.first()).and_then(Value::as_str).map(|e| format!("Kraken: {e}"))
}

/// Kraken keeps the latest 720 candles per interval.
fn kraken_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let m = base_minutes(interval, &[1, 5, 15, 30, 60, 240]);
    let v = get(&format!("{KRAKEN}/OHLC?pair={}&interval={m}", p.rest))?;
    if let Some(e) = kraken_error(&v) {
        return Err(DataError::BadResponse(e));
    }
    Ok(parse_kraken_ohlc(&v))
}

/// Binance's candle name for a base timeframe in minutes.
pub fn binance_interval(m: i64) -> &'static str {
    match m {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1h",
        240 => "4h",
        _ => "1d",
    }
}

/// Up to 1000 candles a page, newest page first (4 pages of daily, 2 of intraday).
fn binance_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let m = base_minutes(interval, &[1, 5, 15, 60, 240]);
    let pages = if m == 1440 { 4 } else { 2 };
    let mut end: Option<i64> = None;
    let mut out: Vec<Bar> = vec![];
    for k in 0..pages {
        let mut url = format!("{BINANCE}/klines?symbol={}&interval={}&limit=1000", p.rest, binance_interval(m));
        if let Some(e) = end {
            url.push_str(&format!("&endTime={e}"));
        }
        let v = match get(&url) {
            Ok(v) => v,
            Err(e) if k == 0 => return Err(e),
            Err(_) => break,
        };
        let n = v.as_array().map(|a| a.len()).unwrap_or(0);
        let page = parse_binance_klines(&v);
        let Some(first) = page.first().copied() else { break };
        out.splice(0..0, page);
        if n < 1000 {
            break;
        }
        end = Some((first.time * 1000.0) as i64 - 1);
    }
    Ok(out)
}

/// OKX's candle name for a base timeframe in minutes (daily candles cut at 00:00 UTC).
pub fn okx_interval(m: i64) -> &'static str {
    match m {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1H",
        240 => "4H",
        _ => "1Dutc",
    }
}

/// 100 candles a page, newest first, paged back with `after` (12 pages of daily, 10 of intraday).
fn okx_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let m = base_minutes(interval, &[1, 5, 15, 60, 240]);
    let mut after: Option<String> = None;
    let mut out: Vec<Bar> = vec![];
    for k in 0..(if m == 1440 { 12 } else { 10 }) {
        let mut url = format!("{OKX}/market/history-candles?instId={}&bar={}&limit=100", p.rest, okx_interval(m));
        if let Some(a) = &after {
            url.push_str(&format!("&after={a}"));
        }
        let v = match get(&url) {
            Ok(v) => v,
            Err(e) if k == 0 => return Err(e),
            Err(_) => break,
        };
        if k == 0 && v["code"].as_str().map(|c| c != "0").unwrap_or(false) {
            return Err(DataError::BadResponse(format!("OKX: {}", v["msg"].as_str().unwrap_or("error"))));
        }
        let rows = v["data"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            break;
        }
        out.splice(0..0, parse_okx_candles(&v));
        let last = rows.last().and_then(|r| r.get(0)).and_then(Value::as_str).map(str::to_string);
        match last {
            Some(l) if rows.len() == 100 => after = Some(l),
            _ => break,
        }
    }
    Ok(out)
}

/// One market's bars at any timeframe, resampled (UTC days) and cleaned.
pub fn market_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let raw = match p.venue {
        Venue::Coinbase => return coinbase::bars(&p.rest, interval),
        Venue::Kraken => kraken_bars(p, interval)?,
        Venue::Binance => binance_bars(p, interval)?,
        Venue::Okx => okx_bars(p, interval)?,
        Venue::Hyperliquid => crate::hyperliquid::bars(p, interval)?,
    };
    if raw.is_empty() {
        return Err(DataError::BadResponse(format!("No bars from {} for {}", p.venue.title(), p.label())));
    }
    let mut raw = raw;
    raw.sort_by(|a, b| a.time.total_cmp(&b.time));
    raw.dedup_by(|b, a| a.time == b.time);
    Ok(clean(&resample(&raw, interval, chrono_tz::UTC), false, false))
}

/// Where older daily history joins `main`: the bars put in front (possibly none), the UTC day of the seam and the gap
/// there in percent. None when the two don't agree within 1% on the day `main` starts. `older`: that exchange's daily
/// bars.
pub fn seam(main: &[Bar], older: &[Bar], interval: Interval) -> Option<(Vec<Bar>, f64, f64)> {
    let first = *main.first()?;
    let day = (first.time / 86_400.0).floor() * 86_400.0;
    let twin = older.iter().rev().find(|b| (b.time / 86_400.0).floor() * 86_400.0 <= day)?;
    if !(twin.close > 0.0) || ((twin.close / first.close - 1.0).abs() >= 0.01 && (twin.close / first.open - 1.0).abs() >= 0.01) {
        return None;
    }
    let before: Vec<Bar> = older.iter().copied().filter(|b| b.time < day).collect();
    let prefix: Vec<Bar> = resample(&before, interval, chrono_tz::UTC).into_iter().filter(|b| b.time < first.time).collect();
    Some((prefix, day, (twin.close / first.close - 1.0) * 100.0))
}

/// Older daily history from another exchange put in front of `main`, when the two agree within 1% on the day `main`
/// starts. None when there's nothing older or they don't agree.
pub fn stitch(main: &[Bar], older: &[Bar], interval: Interval) -> Option<Vec<Bar>> {
    let (mut out, _, _) = seam(main, older, interval)?;
    if out.is_empty() {
        return None;
    }
    out.extend_from_slice(main);
    Some(out)
}

/// The lists in memory (else the cache file, else a download): what a symbol resolves to right away. A symbol the
/// cached lists don't know waits for a fresh download (it may be new).
pub fn pair_now(raw: &str) -> Option<Pair> {
    if let Some(d) = directory_cached().filter(|d| d.is_loaded()) {
        if let Some(p) = d.resolve(raw) {
            return Some(p);
        }
    }
    directory().resolve(raw)
}

/// A crypto symbol's bars and where they came from (`{"sources": [labels], "seams": [{at, from, to, gap_pct}],
/// "note"?}`, for describe_symbol). `raw`: the symbol, or the market picked for it (`picked`: used alone, never
/// stitched).
pub fn bars_with_sources(raw: &str, interval: Interval, picked: bool) -> Result<(Vec<Bar>, Value), DataError> {
    let Some(p) = pair_now(raw) else {
        return Err(DataError::BadResponse(format!("{} isn't listed on Coinbase, Kraken, Binance, OKX or Hyperliquid", chartizer_core::symbols::display(raw))));
    };
    let main = market_bars(&p, interval)?;
    let alone = |main: Vec<Bar>, note: Option<String>| {
        let mut info = json!({"sources": [p.label()], "seams": []});
        if let Some(n) = note {
            info["note"] = json!(n);
        }
        Ok((main, info))
    };
    let Some(first) = main.first().copied() else { return alone(main, None) };
    if interval.is_intraday() || p.perp || picked {
        return alone(main, None);
    }
    // Only dollar markets join (a EUR or BTC price isn't the same series).
    let dir = directory_cached().unwrap_or_default();
    let others: Vec<Pair> = dir
        .feeds(raw)
        .into_iter()
        .filter(|o| !o.perp && *o != p && o.venue != p.venue && ["USD", "USDC", "USDT"].contains(&o.quote.as_str()))
        .collect();
    let got: Vec<(Pair, Vec<Bar>)> = others
        .into_iter()
        .map(|o| std::thread::spawn(move || { let b = market_bars(&o, Interval::D1).unwrap_or_default(); (o, b) }))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|h| h.join().ok())
        .collect();
    let best = got.into_iter().filter(|(_, b)| b.first().map(|f| f.time < first.time - 86_400.0 * 7.0).unwrap_or(false)).min_by(|a, b| a.1[0].time.total_cmp(&b.1[0].time));
    let Some((o, older)) = best else { return alone(main, None) };
    let Some((mut prefix, day, gap)) = seam(&main, &older, interval) else {
        return alone(main, Some(format!("{} has older bars but differs by more than 1% where they meet", o.label())));
    };
    let at = chrono::DateTime::from_timestamp(day as i64, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let info = json!({"sources": [o.label(), p.label()], "seams": [{"at": at, "from": o.label(), "to": p.label(), "gap_pct": gap}]});
    prefix.extend_from_slice(&main);
    Ok((prefix, info))
}

/// A crypto symbol's bars from the exchange that serves it (see the module notes), with its picked feed if any.
/// Where they came from is kept for `bar_sources`.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let f = feed(symbol);
    let (b, info) = bars_with_sources(f.as_deref().unwrap_or(symbol), interval, f.is_some())?;
    if let Ok(mut m) = sources().lock() {
        m.insert(symbol.to_uppercase(), info);
    }
    Ok(b)
}

fn sources() -> &'static Mutex<HashMap<String, Value>> {
    static S: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Where a crypto chart's bars came from (describe_symbol): the exchanges and the seams between them.
pub fn bar_sources(symbol: &str) -> Option<Value> {
    sources().lock().ok()?.get(&symbol.to_uppercase()).cloned()
}

// MARK: Quotes

/// Kraken /Ticker: last trade (`c[0]`) and today's 00:00 UTC open (`o`).
pub fn parse_kraken_ticker(v: &Value) -> Option<Quote> {
    let t = v["result"].as_object()?.values().next()?.as_object()?;
    let last = num(t.get("c")?.as_array()?.first()?)?;
    Some(Quote { price: last, previous_close: t.get("o").and_then(num).unwrap_or(last), ..Default::default() })
}

/// OKX /market/ticker: last price and the 00:00 UTC open (`sodUtc0`).
pub fn parse_okx_ticker(v: &Value) -> Option<Quote> {
    let d = objects(&v["data"])?.into_iter().next()?;
    let last = d.get("last").and_then(num)?;
    Some(Quote { price: last, previous_close: d.get("sodUtc0").and_then(num).unwrap_or(last), ..Default::default() })
}

/// Binance's latest daily kline: its close and its 00:00 UTC open.
pub fn parse_binance_quote(v: &Value) -> Option<Quote> {
    let k = arrays(v)?.into_iter().last()?;
    if k.len() <= 4 {
        return None;
    }
    let (o, c) = (num(&k[1])?, num(&k[4])?);
    Some(Quote { price: c, previous_close: o, ..Default::default() })
}

/// OKX funding (8-hourly) and open interest answers to a perpetual's stats.
pub fn okx_perp_stats(funding: Option<&Value>, oi: Option<&Value>) -> Value {
    let first = |v: Option<&Value>, k: &str| v.and_then(|v| objects(&v["data"])).and_then(|d| d.into_iter().next()).and_then(|d| d.get(k)).and_then(num).unwrap_or(0.0);
    json!({"funding_rate": first(funding, "fundingRate"), "funding_period": "8h", "open_interest_usd": first(oi, "oiUsd")})
}

/// The last price and the 00:00 UTC open (the usual daily change for crypto).
pub fn market_quote(p: &Pair) -> Result<Quote, DataError> {
    let none = || DataError::BadResponse(format!("No price for {}", p.label()));
    match p.venue {
        Venue::Coinbase => coinbase::quote(&p.rest),
        Venue::Kraken => parse_kraken_ticker(&get(&format!("{KRAKEN}/Ticker?pair={}", p.rest))?).ok_or_else(none),
        Venue::Binance => parse_binance_quote(&get(&format!("{BINANCE}/klines?symbol={}&interval=1d&limit=1", p.rest))?).ok_or_else(none),
        Venue::Okx => parse_okx_ticker(&get(&format!("{OKX}/market/ticker?instId={}", p.rest))?).ok_or_else(none),
        // Hyperliquid's daily change is over the last 24 hours.
        Venue::Hyperliquid => crate::hyperliquid::quote(p),
    }
}

/// Funding and open interest of a perpetual (Hyperliquid: hourly funding; OKX: 8-hour); None for spot markets.
pub fn market_perp_stats(p: &Pair) -> Option<Value> {
    if !p.perp {
        return None;
    }
    match p.venue {
        Venue::Hyperliquid => crate::hyperliquid::context(p).map(|c| crate::hyperliquid::stats_from(&c)),
        Venue::Okx => {
            let f = get(&format!("{OKX}/public/funding-rate?instId={}", p.rest)).ok();
            let o = get(&format!("{OKX}/public/open-interest?instId={}", p.rest)).ok();
            Some(okx_perp_stats(f.as_ref(), o.as_ref()))
        }
        _ => None,
    }
}

/// A crypto symbol's perpetual stats (see `market_perp_stats`).
pub fn perp_stats(symbol: &str) -> Option<Value> {
    market_perp_stats(&pair(symbol)?)
}

pub fn quote(symbol: &str) -> Result<Quote, DataError> {
    let p = pair(symbol).ok_or_else(|| DataError::BadResponse(format!("No exchange lists {}", chartizer_core::symbols::display(symbol))))?;
    market_quote(&p)
}
