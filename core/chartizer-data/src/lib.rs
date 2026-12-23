//! Market data for the non-Apple apps (DataProvider.swift): Yahoo Finance charts and quotes, routed by symbol, with
//! every series passed through the core's cleaning. Blocking calls: run them off the UI thread.
//!
//! Market data only: no accounts, keys or broker connections here.

use chartizer_core::bars::{clean, resample};
use chartizer_core::futures::Now;
use chartizer_core::symbols;
use chartizer_core::ta::{max2, min2};
use chartizer_core::{Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub mod broker;
pub mod cache;
pub mod cap;
pub mod cnbc;
pub mod crypto;
pub mod day_list;
pub mod dvol;
pub mod extras;
pub mod fred;
pub mod fresh;
pub mod hyperliquid;
pub mod index;
pub mod listings;
pub mod logos;
pub mod net;
pub mod overnight;
pub mod pace;
pub mod portfolio;
pub mod router;
pub mod screener;
pub mod shelf;
pub mod source;
pub mod stream;
pub mod wti;
pub use portfolio::set_portfolios;

#[derive(Debug)]
pub enum DataError {
    Network(String),
    BadResponse(String),
}

impl std::fmt::Display for DataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataError::Network(e) => write!(f, "network: {e}"),
            DataError::BadResponse(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DataError {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quote {
    pub price: f64,
    pub previous_close: f64,
    /// Pre-market / after-hours / overnight price (stocks) and its label, "pre", "post" or "night" (Quote.ext / extLabel
    /// in Models.swift): E*TRADE's extended-hours quote, Yahoo's latest pre- or post-market trade, or its overnight
    /// price (overnight.rs).
    pub ext: Option<f64>,
    pub ext_label: Option<&'static str>,
    /// When `price` was traded or quoted (seconds since 1970), as the source says; None when it doesn't say.
    pub time: Option<f64>,
    /// When `ext` was traded (seconds since 1970).
    pub ext_time: Option<f64>,
    /// The session of the source's newest price, from the source's own fields ("pre", "regular", "post",
    /// "overnight", "closed"; E*TRADE's quoteStatus, Yahoo's trading periods); None when it doesn't say.
    pub session: Option<&'static str>,
}

impl Quote {
    /// The time of the newest price this quote holds (the extended-hours trade's when it is later).
    pub fn newest(&self) -> Option<f64> {
        match (self.time, self.ext_time.filter(|_| self.ext.is_some())) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        }
    }
    pub fn change(&self) -> f64 {
        self.price - self.previous_close
    }
    pub fn change_percent(&self) -> f64 {
        if self.previous_close == 0.0 { 0.0 } else { self.change() / self.previous_close * 100.0 }
    }
}

pub(crate) fn now() -> Now {
    chartizer_core::names::now()
}

/// A GET read as JSON, through `net::send` (the app's URLSession on the Mac and iPhone). A non-200 answer is Yahoo's
/// own error text when it gives one, else "HTTP <code> from <host>".
fn get_json(url: &str) -> Result<Value, DataError> {
    let (code, body) = net::send(&net::Request { method: "GET", url, headers: &[("User-Agent", "Mozilla/5.0 (Macintosh)")], body: None, timeout: 20 })?;
    if code != 200 {
        let text = String::from_utf8_lossy(&body);
        return Err(DataError::BadResponse(yahoo_error(&text).unwrap_or_else(|| format!("HTTP {code} from {}", host(url)))));
    }
    serde_json::from_slice::<Value>(&body).map_err(|_| DataError::BadResponse("Unexpected response".into()))
}

fn yahoo_error(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["chart"]["error"]["description"].as_str().map(String::from)
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// The range and interval to ask Yahoo for, for a chart timeframe.
pub fn yahoo_request(interval: Interval) -> (&'static str, &'static str) {
    if let Some(m) = interval.minutes() {
        let base = [1, 2, 5, 15, 30].into_iter().filter(|s| m % s == 0).max().unwrap_or(1);
        return match base {
            1 => ("7d", "1m"),
            2 => ("7d", "2m"),
            5 => ("60d", "5m"),
            15 => ("60d", "15m"),
            // Hourly and longer sub-day timeframes too: Yahoo's own 60-minute bars start on the half hour for
            // markets that open on one (09:30, 10:30 …), and clock hours (09:00, 10:00) can't be made from them.
            // The 60-minute bars only fill in the history before the 30-minute ones (`with_older_hours`).
            _ => ("60d", "30m"),
        };
    }
    match interval {
        Interval::W1 | Interval::W2 => ("max", "1wk"),
        // Yahoo's monthly series is shorter than its daily one, so months are built from days.
        _ => ("max", "1d"),
    }
}

/// The close of a result's last row when Yahoo left it empty: after hours and overnight it sends the day's (week's,
/// month's) open, high, low and volume without one. It is then the meta's regular price, when that traded in the row's
/// own period.
fn open_close(meta: &Value, t: f64) -> Option<f64> {
    let span = match meta["dataGranularity"].as_str()? {
        "1mo" => 31.0 * 86_400.0,
        "3mo" => 92.0 * 86_400.0,
        g if g.ends_with("wk") => 7.0 * 86_400.0,
        g if g.ends_with('d') => 86_400.0,
        g if g.ends_with('h') => g.trim_end_matches('h').parse::<f64>().ok()? * 3600.0,
        g => g.trim_end_matches('m').parse::<f64>().ok()? * 60.0,
    };
    let at = num(&meta["regularMarketTime"])?;
    num(&meta["regularMarketPrice"]).filter(|p| *p > 0.0 && at >= t && at <= t + span)
}

/// Bars from a Yahoo v8 chart result (`chart.result[0]`): rows with a missing price are skipped, except the last
/// row's close (`open_close`).
pub fn parse_yahoo_bars(result: &Value) -> Vec<Bar> {
    let ts = result["timestamp"].as_array().cloned().unwrap_or_default();
    let q = &result["indicators"]["quote"][0];
    let col = |k: &str| q[k].as_array().cloned().unwrap_or_default();
    let (o, h, l, c, v) = (col("open"), col("high"), col("low"), col("close"), col("volume"));
    let mut out = Vec::with_capacity(ts.len());
    for i in 0..ts.len().min(c.len()) {
        let get = |a: &Vec<Value>| a.get(i).and_then(num);
        let (Some(t), Some(oo), Some(hh), Some(ll)) = (num(&ts[i]), get(&o), get(&h), get(&l)) else { continue };
        let last = || (i + 1 == ts.len()).then(|| open_close(&result["meta"], t)).flatten();
        let (Some(cc), given) = (get(&c).or_else(last), get(&c).is_some()) else { continue };
        let (hh, ll) = if given { (hh, ll) } else { (max2(hh, cc), min2(ll, cc)) };
        out.push(Bar { time: t, open: oo, high: hh, low: ll, close: cc, volume: get(&v).unwrap_or(0.0) });
    }
    out
}

/// Yahoo's daily FX bars carry the day's open as their close; a day closes where the next one opens, the last day at
/// the live price.
pub fn fix_fx_daily_closes(bars: &[Bar], last: Option<f64>) -> Vec<Bar> {
    if bars.len() <= 1 {
        return bars.to_vec();
    }
    (0..bars.len())
        .map(|i| {
            let b = bars[i];
            let c = if i + 1 < bars.len() { Some(bars[i + 1].open) } else { last };
            match c {
                Some(c) if c > 0.0 => Bar { high: max2(b.high, c), low: min2(b.low, c), close: c, ..b },
                _ => b,
            }
        })
        .collect()
}

pub(crate) fn chart(symbol: &str, range: &str, interval: &str, pre_post: bool) -> Result<Value, DataError> {
    chart_with(symbol, range, interval, pre_post, "")
}

fn chart_with(symbol: &str, range: &str, interval: &str, pre_post: bool, extra: &str) -> Result<Value, DataError> {
    let ys = symbols::yahoo(symbol, now());
    let span = if range == "max" {
        // range=max is silently downsampled; explicit periods return the interval asked for.
        format!("period1=-2208988800&period2={}", now().t as i64 + 86_400)
    } else {
        format!("range={range}")
    };
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?{span}&interval={interval}&includePrePost={pre_post}{extra}",
        encode(&ys)
    );
    let v = get_json(&url)?;
    let r = &v["chart"]["result"][0];
    if r.is_null() {
        let msg = v["chart"]["error"]["description"].as_str().map(String::from);
        return Err(DataError::BadResponse(msg.unwrap_or_else(|| format!("No data for {symbol}"))));
    }
    Ok(r.clone())
}

pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'=' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A symbol's bars for a timeframe, cleaned and resampled: crypto from Coinbase, everything else from Yahoo.
/// `extended`: pre- and post-market bars on intraday charts.
pub fn bars(symbol: &str, interval: Interval, extended: bool) -> Result<Vec<Bar>, DataError> {
    // The Mac's routing (router.rs): portfolios ("PF:NAME", "PFGEO:NAME", from the book `set_portfolios` set) built
    // from their holdings, formulas from their tickers, plain symbols by source; daily dates in the device's zone.
    let r = router::Route { extended, brokers: true };
    router::bars(symbol, interval, r, chartizer_core::timezones::local_zone())
}

fn leaf_bars(symbol: &str, interval: Interval, extended: bool) -> Result<Vec<Bar>, DataError> {
    // The Mac's routing (router.rs): source by symbol, brokers first for what Yahoo would serve, cleaned.
    router::leaf_bars(symbol, interval, router::Route { extended, brokers: true })
}

/// The latest price and previous close (crypto: change since 00:00 UTC, as in the Mac app).
pub fn quote(symbol: &str) -> Result<Quote, DataError> {
    quote_with(symbol, true)
}

/// `brokers`: ask the connected brokers first (false when the caller already did).
fn quote_with(symbol: &str, brokers: bool) -> Result<Quote, DataError> {
    let r = router::Route { extended: false, brokers };
    router::quotes(&[symbol.to_string()], r, chartizer_core::timezones::local_zone())
        .remove(symbol)
        .ok_or_else(|| DataError::BadResponse(format!("No quote for {symbol}")))
}

fn note_currency(symbol: &str, meta: &Value) {
    // The name and exchange the chart meta carries, for the legend and watchlist subtitles (chartizer_core::names).
    let name = meta["longName"].as_str().or(meta["shortName"].as_str());
    chartizer_core::names::note(symbol, name, meta["fullExchangeName"].as_str().or(meta["exchangeName"].as_str()));
    chartizer_core::names::note_kind(symbol, meta["instrumentType"].as_str().unwrap_or(""));
    chartizer_core::names::note_currency(symbol, meta["currency"].as_str().unwrap_or(""));
}

/// The currency a symbol trades in ("USD", "GBp" for pence), as its quotes or bars said, when they have been loaded
/// (crypto: the product's quote currency, the dollar stablecoins as USD). No network.
pub fn currency(symbol: &str) -> Option<String> {
    let u = symbol.trim().to_uppercase();
    if let Some(p) = symbols::crypto_product(&u) {
        return p.split_once('-').map(|(_, q)| q.to_string());
    }
    chartizer_core::names::currency(&u)
}

/// A symbol's Yahoo bars for a timeframe as Yahoo sent them (daily FX closes repaired), with the currency; not yet
/// resampled or cleaned (the Mac and iPhone apps do that themselves).
pub fn yahoo_raw(symbol: &str, interval: Interval, extended: bool) -> Result<(Vec<Bar>, Option<String>), DataError> {
    let (range, iv) = yahoo_request(interval);
    let r = chart(symbol, range, iv, interval.is_intraday() && extended)?;
    note_currency(symbol, &r["meta"]);
    let mut out = parse_yahoo_bars(&r);
    if iv == "30m" && interval.minutes().is_some_and(|m| m % 60 == 0) {
        out = with_older_hours(symbol, extended, out);
    }
    if iv == "1d" && symbols::yahoo(symbol, now()).ends_with("=X") {
        out = fix_fx_daily_closes(&out, num(&r["meta"]["regularMarketPrice"]));
    }
    Ok((out, r["meta"]["currency"].as_str().map(String::from)))
}


/// Yahoo's 60-minute bars (two years) in front of its 30-minute ones (60 days), for the hourly and longer sub-day
/// timeframes: the recent bars are exact clock hours made from half hours; the older ones are Yahoo's own hours, which
/// for a market that opens on the half hour run 09:30-10:30 and are shown at the clock hour they start in. The older
/// part doesn't change, so it is kept for six hours per symbol.
fn with_older_hours(symbol: &str, extended: bool, recent: Vec<Bar>) -> Vec<Bar> {
    type Memo = HashMap<(String, bool), (f64, std::sync::Arc<Vec<Bar>>)>;
    static OLD: OnceLock<Mutex<Memo>> = OnceLock::new();
    let memo = OLD.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (symbol.to_string(), extended);
    let held = memo.lock().ok().and_then(|m| m.get(&key).filter(|(t, _)| net::now() - t < 6.0 * 3600.0).map(|(_, b)| b.clone()));
    let old = match held {
        Some(b) => b,
        None => {
            let Ok(r) = chart(symbol, "730d", "60m", extended) else { return recent };
            let b = std::sync::Arc::new(parse_yahoo_bars(&r));
            if let Ok(mut m) = memo.lock() {
                if m.len() > 64 {
                    m.clear();
                }
                m.insert(key, (net::now(), b.clone()));
            }
            b
        }
    };
    let Some(first) = recent.first().map(|b| b.time) else { return old.to_vec() };
    // Whole hours only: an old hour that reaches into the first recent one stays out.
    let mut out: Vec<Bar> = old.iter().filter(|b| b.time + 3600.0 <= first).copied().collect();
    out.extend(recent);
    out
}

/// What a Yahoo quote answer says besides the price: the name, the exchange and the currency (for the watchlist
/// subtitles and the legend).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuoteMeta {
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub currency: Option<String>,
    /// "INDEX", "EQUITY", …
    pub kind: Option<String>,
}

/// A Yahoo chart result (`chart.result[0]`) to a quote: the regular price and the previous close, and with `ext`
/// (a US stock or ETF, asked for 15-minute bars with pre/post-market) the latest pre- or post-market trade.
pub fn parse_yahoo_quote(r: &Value, ext: bool) -> Option<(Quote, QuoteMeta)> {
    let meta = r.get("meta")?.as_object()?;
    let n = |k: &str| meta.get(k).and_then(net::swift_num);
    let s = |k: &str| meta.get(k).and_then(Value::as_str).map(String::from);
    let price = n("regularMarketPrice")?;
    let prev = n("chartPreviousClose").or_else(|| n("previousClose")).unwrap_or(price);
    let mut q = Quote { price, previous_close: prev, time: n("regularMarketTime"), ..Default::default() };
    q.session = q.time.and_then(|t| yahoo_regular_session(meta, t));
    if ext {
        let last_t = r["timestamp"].as_array().and_then(|a| a.last()).and_then(net::swift_num);
        let closes = r["indicators"]["quote"].as_array().and_then(|a| net::objects(&Value::Array(a.clone())).and_then(|o| o.first().and_then(|q| q.get("close").cloned())));
        let last_c = closes.as_ref().and_then(Value::as_array).and_then(|c| c.iter().rev().find_map(net::swift_num));
        if let (Some(t), Some(c)) = (last_t, last_c) {
            // The session is Yahoo's own: the trading periods its answer gives for the day, not a table of hours.
            // A bar stamped at a period's end (Yahoo's 20:00 bar holding the after-hours closing print) is that
            // period's: it read as overnight, and the row lost its post line.
            let session = yahoo_session(meta, t).filter(|s| *s != "overnight").or_else(|| yahoo_session(meta, t - 1.0));
            match session {
                Some(l @ ("pre" | "post")) => {
                    (q.ext, q.ext_label, q.ext_time) = (Some(c), Some(l), Some(t));
                    q.session = Some(l);
                }
                Some(l) if q.time.is_none_or(|rt| t > rt) => q.session = Some(l),
                _ => {}
            }
        }
    }
    Some((q, QuoteMeta { name: s("longName").or_else(|| s("shortName")), exchange: s("fullExchangeName"), currency: s("currency"), kind: s("instrumentType") }))
}

/// Yahoo's trading periods in a chart answer (`meta.tradingPeriods`, per day, and `meta.currentTradingPeriod`), as
/// (kind, start, end); none for a symbol Yahoo says has no pre- / post-market (`hasPrePostMarketData: false`).
fn yahoo_periods(meta: &serde_json::Map<String, Value>) -> Vec<(&'static str, f64, f64)> {
    if meta.get("hasPrePostMarketData").and_then(Value::as_bool) == Some(false) {
        return vec![];
    }
    let mut out = vec![];
    let mut add = |k: &'static str, p: &Value| {
        if let (Some(a), Some(b)) = (net::swift_num(&p["start"]), net::swift_num(&p["end"])) {
            if b > a {
                out.push((k, a, b));
            }
        }
    };
    for k in ["pre", "regular", "post"] {
        if let Some(days) = meta.get("tradingPeriods").and_then(|t| t[k].as_array()) {
            for p in days.iter().flat_map(|d| d.as_array().cloned().unwrap_or_else(|| vec![d.clone()])) {
                add(k, &p);
            }
        }
        if let Some(p) = meta.get("currentTradingPeriod").map(|c| &c[k]) {
            add(k, p);
        }
    }
    out
}

/// The session a trade at `t` belongs to by the trading periods Yahoo's answer gives: "pre", "regular", "post", or
/// "overnight" outside them all. None when the answer gives no periods (or says the symbol has no pre/post-market).
pub fn yahoo_session(meta: &serde_json::Map<String, Value>, t: f64) -> Option<&'static str> {
    let p = yahoo_periods(meta);
    if p.is_empty() {
        return None;
    }
    Some(p.iter().find(|(_, a, b)| t >= *a && t < *b).map_or("overnight", |x| x.0))
}

/// The session of Yahoo's regular price traded at `t`: "regular" while its regular period runs, "closed" once the
/// trade is at (or past) that period's end. None without periods.
fn yahoo_regular_session(meta: &serde_json::Map<String, Value>, t: f64) -> Option<&'static str> {
    let p = yahoo_periods(meta);
    let reg: Vec<&(&str, f64, f64)> = p.iter().filter(|x| x.0 == "regular").collect();
    if reg.is_empty() {
        return None;
    }
    Some(if reg.iter().any(|(_, a, b)| t >= *a && t < *b) { "regular" } else { "closed" })
}

/// A symbol's Yahoo quote (with its pre/post-market trade for US stocks and ETFs) and what the answer says about it.
pub fn yahoo_quote_meta(symbol: &str) -> Result<(Quote, QuoteMeta), DataError> {
    let t = now();
    let has_ext = symbols::has_extended_session(symbol, t);
    // Inside the regular session (by the periods Yahoo gave last time) the extended-hours bars add nothing: the plain
    // answer is a quarter the size.
    let ext = has_ext && !pace::in_regular(symbol, t.t);
    let r = if ext { chart(symbol, "1d", "15m", true)? } else { chart(symbol, "1d", "1d", false)? };
    note_currency(symbol, &r["meta"]);
    if let Some(m) = r["meta"].as_object() {
        // A future trades nearly round the clock from Sunday evening to Friday afternoon; Yahoo's periods for one
        // are the calendar day, which left Sunday evening and the hour after midnight counted as closed.
        let y = symbols::yahoo(symbol, t);
        let future = y.ends_with("=F") || [".NYM", ".CME", ".CBT", ".CMX"].iter().any(|x| y.ends_with(x));
        let mut h = if future { index::futures_hours(t.t) } else { pace::yahoo_hours(m, has_ext) };
        if has_ext && !future {
            // The overnight session isn't among Yahoo's periods: asked at the open cadence through it too.
            h.periods.extend(symbols::us_overnight_periods(t.t));
        }
        pace::note_hours(symbol, h);
    }
    let (mut q, m) = parse_yahoo_quote(&r, ext).ok_or_else(|| DataError::BadResponse(format!("No price for {symbol}")))?;
    if has_ext && symbols::in_us_overnight(t.t) {
        // Equal to the regular close it is no overnight trade (Yahoo's value before the first one): the post line stays.
        if let Some(p) = r["meta"].get("fulldayPrice").and_then(net::swift_num).filter(|p| *p != q.price) {
            let at = overnight::seen(symbol, p, t.t);
            with_overnight(&mut q, p, at);
        }
    }
    Ok((q, m))
}

/// What an extended-hours trade at `t` is, after a regular close at `close`: "night" in the overnight session, else
/// "post" on the close's day (New York) and "pre" on a later one.
pub fn ext_label_at(t: f64, close: f64) -> &'static str {
    use chrono::TimeZone;
    let day = |t: f64| chrono_tz::America::New_York.timestamp_opt(t as i64, 0).single().map(|d| d.date_naive());
    if symbols::in_us_overnight(t) {
        "night"
    } else if day(t) > day(close) {
        "pre"
    } else {
        "post"
    }
}

/// The overnight session's price (Yahoo's `fulldayPrice` during it, first seen at `at`) as the quote's
/// extended-hours price, labelled "night"; the quote's session is then "overnight".
pub fn with_overnight(q: &mut Quote, price: f64, at: f64) {
    if price.is_finite() && price > 0.0 {
        (q.ext, q.ext_label, q.ext_time, q.session) = (Some(price), Some("night"), Some(at), Some("overnight"));
    }
}

/// Quotes for many symbols, fetched in parallel; symbols that fail are left out. A portfolio ("PF:NAME") is valued
/// from its holdings' quotes (fetched with the rest) and the shares its series ended with.
pub fn quotes(syms: &[String]) -> Vec<(String, Quote)> {
    // The Mac's routing (router.rs): grouped by source, brokers first for what Yahoo would serve; formulas from their
    // tickers' quotes, portfolios from their holdings'.
    let r = router::Route { extended: false, brokers: true };
    let mut q = router::quotes(syms, r, chartizer_core::timezones::local_zone());
    syms.iter().filter_map(|s| q.remove(s).map(|x| (s.clone(), x))).collect()
}

/// Coinbase Exchange public candles and stats (no account needed).
pub mod coinbase {
    use super::*;

    const BASE: &str = "https://api.exchange.coinbase.com";

    /// A GET read as JSONSerialization reads it (on Apple through URLSession), tried three times.
    fn get(url: &str) -> Result<Value, DataError> {
        let headers = [("User-Agent", "Chartizer/0.1"), ("Accept", "application/json")];
        for attempt in 0..3 {
            match net::get(url, &headers, 30).and_then(|b| net::json(&b).ok_or_else(|| DataError::BadResponse("Unexpected response".into()))) {
                Ok(v) => return Ok(v),
                Err(_) if attempt < 2 => std::thread::sleep(Duration::from_millis(400 * (attempt + 1))),
                Err(e) => return Err(e),
            }
        }
        unreachable!()
    }

    /// Granularity in seconds and how many 300-candle pages to load, for a timeframe.
    pub fn plan(interval: Interval) -> (i64, usize) {
        let gran = match interval.minutes() {
            Some(m) => [1, 5, 15, 60, 360].into_iter().filter(|s| m % s == 0).max().unwrap_or(1) * 60,
            None => 86_400,
        };
        let pages = match gran {
            60 => 7,
            300 | 900 => 10,
            3600 => 15,
            21_600 => 12,
            _ => 14,
        };
        (gran, pages)
    }

    /// Rows `[time, low, high, open, close, volume]` (newest first, possibly overlapping) to bars.
    pub fn parse(rows: &[Value]) -> Vec<Bar> {
        let mut out: Vec<Bar> = rows
            .iter()
            .filter_map(|r| {
                let a: Vec<f64> = r.as_array()?.iter().filter_map(net::swift_num).collect();
                (a.len() >= 6).then(|| Bar { time: a[0], open: a[3], high: a[2], low: a[1], close: a[4], volume: a[5] })
            })
            .collect();
        out.sort_by(|a, b| a.time.total_cmp(&b.time));
        out.dedup_by(|b, a| a.time == b.time);
        out
    }

    /// A product's bars, 300 candles a page cut at fixed times, so an older page is asked for once (`crypto::page`).
    /// `first`: the newest page and the one before it alone.
    pub fn bars(product: &str, interval: Interval, first: bool) -> Result<Vec<Bar>, DataError> {
        let (gran, pages) = plan(interval);
        let (t, span) = (now().t as i64, gran * 300);
        let page = |start: i64| {
            let iso = chartizer_core::strategies::iso;
            let url = format!("{BASE}/products/{product}/candles?granularity={gran}&start={}&end={}", iso(start), iso(start + span - gran));
            // (The newest candle of a page just over may still be corrected.)
            let secs = if t < start + span + gran { crate::crypto::NEW_PAGE } else { crate::crypto::OLD_PAGE };
            crate::crypto::page(&url, secs, || match get(&url)? {
                Value::Array(a) => Ok(parse(&a)),
                v => Err(DataError::BadResponse(v["message"].as_str().unwrap_or("Coinbase returned no candles").to_string())),
            })
        };
        let newest = t.div_euclid(span) * span;
        let starts: Vec<i64> = (0..if first { 2 } else { pages as i64 + 1 }).map(|k| newest - k * span).collect();
        // Three pages at a time (Coinbase limits bursts), newest first; history stops at the first page that fails
        // or comes back empty, so there's never a hole in the middle.
        let mut parts: Vec<Vec<Bar>> = vec![];
        'fetch: for (k, batch) in starts.chunks(3).enumerate() {
            let got: Vec<_> = std::thread::scope(|s| {
                let jobs: Vec<_> = batch.iter().map(|b| s.spawn(|| page(*b))).collect();
                jobs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(DataError::Network("thread".into())))).collect()
            });
            for (j, p) in got.into_iter().enumerate() {
                match p {
                    // (The newest page has no candle yet just after its start.)
                    Ok(b) if !b.is_empty() || (k, j) == (0, 0) => parts.push(b),
                    Err(e) if (k, j) == (0, 0) => return Err(e),
                    _ => break 'fetch,
                }
            }
        }
        let bars: Vec<Bar> = parts.into_iter().rev().flatten().collect();
        Ok(clean(&resample(&bars, interval, chrono_tz::UTC), false, false))
    }

    pub fn quote(product: &str) -> Result<Quote, DataError> {
        let stats = get(&format!("{BASE}/products/{product}/stats"))?;
        let last = num(&stats["last"]).ok_or_else(|| DataError::BadResponse(format!("No price for {product}")))?;
        let mut open = num(&stats["open"]).unwrap_or(last);
        // The daily change is measured from today's 00:00 UTC open.
        let today = (now().t / 86_400.0).floor() * 86_400.0;
        if let Ok(Value::Array(a)) = get(&format!("{BASE}/products/{product}/candles?granularity=86400")) {
            if let Some(first) = a.first().and_then(|f| f.as_array()) {
                if let (Some(t), Some(o)) = (first.first().and_then(num), first.get(3).and_then(num)) {
                    if t >= today {
                        open = o;
                    }
                }
            }
        }
        Ok(Quote { price: last, previous_close: open, ..Default::default() })
    }
}

/// Symbol search, in `search::rank`'s order. At once, from what is on this device: built-in instruments, the watchlists'
/// symbols, the exchanges' coins and the US listings. `online` adds what FRED (with the person's key), Yahoo and a
/// connected broker find, all asked at the same time, and a continuous future typed as root + 1!/2! that Yahoo knows.
pub fn search(q: &str, watchlist: &[String], online: bool) -> Vec<chartizer_core::search::SearchHit> {
    use chartizer_core::search::{add_hit, crypto_hits, exchange_name, is_continuous_future, is_typed, parse_yahoo_search, rank, search_local, SearchHit};
    let raw = q.trim();
    let mut out = search_local(raw, watchlist, now());
    if raw.is_empty() {
        return out;
    }
    let mut add = |hits: Vec<SearchHit>| hits.into_iter().for_each(|h| add_hit(&mut out, h));
    let coins = |d: &chartizer_core::crypto::Directory| crypto_hits(&d.search(raw));
    let listed = |l: Option<std::sync::Arc<chartizer_core::listings::Listings>>| l.map(|l| l.find(raw, now())).unwrap_or_default();
    if online && chartizer_core::expr::Expr::parse(raw).is_none() {
        let future = || {
            let u = raw.to_uppercase();
            let meta = is_continuous_future(&u).then(|| chart(&u, "5d", "1d", false).ok()).flatten()?["meta"].clone();
            let name = meta["shortName"].as_str().map(str::to_string).unwrap_or_else(|| format!("{} continuous futures", &u[..u.len() - 2]));
            let exchange = exchange_name(&u, meta["exchangeName"].as_str(), None, now());
            Some(SearchHit { symbol: u, name, exchange, kind: "futures".into() })
        };
        let yahoo = || {
            let url = format!("https://query2.finance.yahoo.com/v1/finance/search?q={}&quotesCount=20&newsCount=0", encode(&raw.replace('!', "")));
            get_json(&url).map(|v| parse_yahoo_search(&v, now())).unwrap_or_default()
        };
        std::thread::scope(|s| {
            let (coin, us) = (s.spawn(|| coins(&crypto::directory_soon())), s.spawn(|| listed(listings::LISTINGS.soon())));
            let (future, fred, yahoo, broker) = (s.spawn(future), s.spawn(|| fred::search(raw)), s.spawn(yahoo), s.spawn(|| broker::route_search(raw)));
            add(coin.join().unwrap_or_default());
            add(future.join().unwrap_or_default().into_iter().collect());
            add(fred.join().unwrap_or_default());
            let found = yahoo.join().unwrap_or_default();
            // Yahoo orders by what people look for; the listings then only make sure of the symbol typed.
            let all = found.is_empty();
            add(found);
            add(broker.join().unwrap_or_default());
            add(us.join().unwrap_or_default().into_iter().filter(|h| all || is_typed(h, raw)).collect());
        });
        // Names seen in search show later as the legend's and the watchlist's subtitle.
        for h in &out {
            if chartizer_core::names::futures(&h.symbol, now()).is_none() {
                chartizer_core::names::note(&h.symbol, Some(&h.name), Some(&h.exchange));
            }
        }
    } else {
        add(crypto::directory_cached().map(|d| coins(&d)).unwrap_or_default());
        add(listed(listings::LISTINGS.cached()));
    }
    fred::mark_needs_key(&mut out);
    rank(&mut out, raw);
    out
}

// MARK: Earnings and dividends (DataProvider.events)

/// The D / E markers under a chart: Yahoo's dividends (and earnings, where it has them), Nasdaq's earnings report days
/// (with EPS and consensus) and SEC 8-K item 2.02 filings (earnings releases, the older ones), oldest first. Only for
/// symbols Yahoo serves (RoutedProvider.events): not formulas, portfolios, crypto, market caps or the CNBC / FRED /
/// DVOL series.
pub fn events(symbol: &str) -> Vec<chartizer_core::events::ChartEvent> {
    let other_source = symbols::cap_series(symbol).is_some()
        || symbols::crypto_product(symbol).is_some()
        || symbols::cnbc_symbol(symbol).is_some()
        || symbols::cnbc_index(symbol).is_some()
        || symbols::fred_series(symbol).is_some()
        || symbols::dvol_currency(symbol).is_some()
        || symbols::unsupported(symbol);
    if other_source || chartizer_core::expr::Expr::parse(symbol).is_some() || chartizer_core::portfolio::Portfolio::is_portfolio(symbol) {
        return vec![];
    }
    let mem = events_mem();
    if let Some((t, e)) = mem.lock().ok().and_then(|g| g.get(symbol).cloned()) {
        if now().t - t < 30.0 * 60.0 {
            return e;
        }
    }
    // The compact history on disk (a few KB a symbol): fresh for 12 hours, and a stale copy beats an empty answer.
    let file = net::cache_dir().map(|d| d.join("events").join(format!("{}.json", safe_name(&symbols::yahoo(symbol, now())))));
    let disk = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| events_read(&v));
    let out = match disk {
        Some((e, t)) if now().t - t < 12.0 * 3600.0 => {
            if let Some(f) = &file {
                cache::touch(f);
            }
            e
        }
        stale => {
            let sym = symbol.to_string();
            let sec = std::thread::spawn(move || sec_earnings(&sym));
            let sym = symbol.to_string();
            let nasdaq = std::thread::spawn(move || nasdaq_earnings(&sym));
            let mut out = yahoo_events(symbol);
            // The declared dividend still ahead, for a symbol that pays them (one more Yahoo request, with the
            // history's 12 hours).
            if let Some(d) = upcoming_dividend(symbol, &out, now().t) {
                out.push(d);
            }
            let nasdaq = kept_estimates(symbol, nasdaq.join().unwrap_or_default());
            out.extend(merge_earnings(sec.join().unwrap_or_default(), nasdaq));
            out.sort_by(|a, b| a.time.total_cmp(&b.time));
            match stale {
                Some((e, _)) if out.is_empty() => e,
                _ => {
                    if let (Some(f), false) = (&file, out.is_empty()) {
                        cache::write(f, events_json(&out, now().t).to_string().as_bytes());
                    }
                    out
                }
            }
        }
    };
    if let Ok(mut g) = mem.lock() {
        g.insert(symbol.to_string(), (now().t, out.clone()));
    }
    out
}

type EventsMem = Mutex<HashMap<String, (f64, Vec<chartizer_core::events::ChartEvent>)>>;
fn events_mem() -> &'static EventsMem {
    static M: OnceLock<EventsMem> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The events' disk copy: `{"fetched": t, "e": [[kind, time, value, estimate]]}`.
pub fn events_json(e: &[chartizer_core::events::ChartEvent], fetched: f64) -> Value {
    serde_json::json!({"fetched": fetched, "e": e.iter().map(|x| serde_json::json!([x.kind.name(), x.time, x.value, x.estimate])).collect::<Vec<_>>()})
}

/// `events_json` read back: (events, fetched).
pub fn events_read(v: &Value) -> Option<(Vec<chartizer_core::events::ChartEvent>, f64)> {
    use chartizer_core::events::{ChartEvent, EventKind};
    let e = v["e"]
        .as_array()?
        .iter()
        .filter_map(|x| {
            let kind = match x[0].as_str()? {
                "dividend" => EventKind::Dividend,
                "earnings" => EventKind::Earnings,
                "upcoming" => EventKind::Upcoming,
                _ => return None,
            };
            Some(ChartEvent { time: x[1].as_f64()?, kind, value: x[2].as_f64(), estimate: x[3].as_f64() })
        })
        .collect();
    Some((e, v["fetched"].as_f64()?))
}

/// A Yahoo chart result's (`chart.result[0]`, asked with `events=div`) dividends and earnings, oldest first.
pub fn parse_yahoo_events(r: &Value) -> Vec<chartizer_core::events::ChartEvent> {
    use chartizer_core::events::{ChartEvent, EventKind};
    let mut out = vec![];
    if let Some(d) = r["events"]["dividends"].as_object() {
        for v in d.values() {
            if let Some(t) = net::swift_num(&v["date"]) {
                out.push(ChartEvent { time: t, kind: EventKind::Dividend, value: net::swift_num(&v["amount"]), estimate: None });
            }
        }
    }
    if let Some(d) = r["events"]["earnings"].as_object() {
        for v in d.values() {
            if let Some(t) = net::swift_num(&v["date"]) {
                let value = net::swift_num(&v["epsActual"]).or_else(|| net::swift_num(&v["actual"]));
                let estimate = net::swift_num(&v["epsEstimate"]).or_else(|| net::swift_num(&v["estimate"]));
                out.push(ChartEvent { time: t, kind: EventKind::Earnings, value, estimate });
            }
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// Yahoo's dividends and earnings for a symbol (no SEC), oldest first.
pub fn yahoo_events(symbol: &str) -> Vec<chartizer_core::events::ChartEvent> {
    // Weekly bars: with 3-month bars Yahoo keeps only one dividend per bar.
    chart_with(symbol, "max", "1wk", false, "&events=div").map(|r| parse_yahoo_events(&r)).unwrap_or_default()
}

/// Share splits, oldest first (the Financials window and describe_symbol): the dividends call's splits.
pub fn splits(symbol: &str) -> Vec<chartizer_core::financials::Split> {
    dividends(symbol).1
}

type DividendsMem = Mutex<HashMap<String, (f64, Vec<chartizer_core::events::ChartEvent>, Vec<chartizer_core::financials::Split>)>>;
fn dividends_mem() -> &'static DividendsMem {
    static M: OnceLock<DividendsMem> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Dividends (amount > 0) and splits for the Financials window's Dividends tab, oldest first: one weekly Yahoo chart
/// over the full history (3-month bars keep only one dividend each). Empty for symbols Yahoo doesn't chart; cached in
/// memory for 30 minutes.
pub fn dividends(symbol: &str) -> (Vec<chartizer_core::events::ChartEvent>, Vec<chartizer_core::financials::Split>) {
    use chartizer_core::financials::parse_dividends_splits;
    if chartizer_core::expr::Expr::parse(symbol).is_some() || symbols::crypto_product(symbol).is_some() || chartizer_core::portfolio::Portfolio::is_portfolio(symbol) {
        return (vec![], vec![]);
    }
    let cache = dividends_mem();
    if let Some((t, d, s)) = cache.lock().ok().and_then(|g| g.get(symbol).cloned()) {
        if now().t - t < 30.0 * 60.0 {
            return (d, s);
        }
    }
    let Ok(r) = chart_with(symbol, "max", "1wk", false, "&events=div%7Csplit") else { return dividends_cached(symbol).unwrap_or_default() };
    let (d, s) = parse_dividends_splits(&r);
    if let Some(f) = dividends_file(symbol) {
        let splits: Vec<Value> = s.iter().map(|x| serde_json::json!([x.date, x.factor, x.ratio])).collect();
        let mut j = events_json(&d, now().t);
        j["splits"] = Value::Array(splits);
        cache::write(&f, j.to_string().as_bytes());
    }
    if let Ok(mut g) = cache.lock() {
        g.insert(symbol.to_string(), (now().t, d.clone(), s.clone()));
    }
    (d, s)
}

fn dividends_file(symbol: &str) -> Option<std::path::PathBuf> {
    net::cache_dir().map(|d| d.join("events").join(format!("{}.div.json", safe_name(&symbols::yahoo(symbol, now())))))
}

/// The dividends and splits last loaded (the Financials window's Dividends tab, shown at once while `dividends`
/// refreshes): the compact disk copy, no network.
pub fn dividends_cached(symbol: &str) -> Option<(Vec<chartizer_core::events::ChartEvent>, Vec<chartizer_core::financials::Split>)> {
    if let Some((_, d, s)) = dividends_mem().lock().ok().and_then(|g| g.get(symbol).cloned()) {
        return Some((d, s));
    }
    let f = dividends_file(symbol)?;
    let v: Value = serde_json::from_slice(&std::fs::read(&f).ok()?).ok()?;
    let (d, _) = events_read(&v)?;
    let s = v["splits"]
        .as_array()?
        .iter()
        .filter_map(|x| Some(chartizer_core::financials::Split { date: x[0].as_f64()?, factor: x[1].as_f64()?, ratio: x[2].as_str()?.to_string() }))
        .collect();
    cache::touch(&f);
    Some((d, s))
}

/// A GET to SEC as the app, with no personal contact: data.sec.gov and EDGAR's search answer that.
fn sec_get(url: &str, timeout: u64) -> Option<Value> {
    net::json(&net::get(url, &[("User-Agent", "Chartizer/1.0 (charting app)"), ("Accept", "application/json")], timeout).ok()?)
}

/// EDGAR's company search answer (efts.sec.gov search-index) to the Central Index Key of the company that lists
/// `ticker` (upper case, share classes with a dash: BRK-B).
pub fn parse_sec_cik(v: &Value, ticker: &str) -> Option<u64> {
    v["hits"]["hits"].as_array()?.iter().find(|h| h["_source"]["tickers"].as_str().is_some_and(|l| l.split(',').any(|x| x.trim().eq_ignore_ascii_case(ticker))))?["_id"].as_str()?.parse().ok()
}

/// A company's submissions file to its earnings releases (8-K filings with item 2.02), at midnight New York on the
/// filing day, oldest first. Nothing when the recent filings' columns aren't all text.
pub fn parse_sec_earnings(v: &Value) -> Vec<chartizer_core::events::ChartEvent> {
    use chartizer_core::events::{ChartEvent, EventKind};
    let r = &v["filings"]["recent"];
    let col = |k: &str| -> Option<Vec<&str>> { r[k].as_array()?.iter().map(Value::as_str).collect() };
    let (Some(forms), Some(items), Some(dates)) = (col("form"), col("items"), col("filingDate")) else { return vec![] };
    let mut out: Vec<ChartEvent> = (0..forms.len().min(items.len()).min(dates.len()))
        .filter(|&i| forms[i] == "8-K" && items[i].contains("2.02"))
        .filter_map(|i| net::ny_day(dates[i]))
        .map(|t| ChartEvent { time: t, kind: EventKind::Earnings, value: None, estimate: None })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// Nasdaq's `company/{sym}/earnings-surprise` answer as earnings events: each reported quarter's report day
/// ("dateReported", M/D/YYYY, at midnight New York), its EPS and the consensus it was measured against; oldest first.
/// Rows that don't read are skipped.
pub fn parse_nasdaq_earnings(v: &Value) -> Vec<chartizer_core::events::ChartEvent> {
    use chartizer_core::events::{ChartEvent, EventKind};
    let num = |x: &Value| x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().replace(',', "").parse::<f64>().ok())).filter(|x| x.is_finite());
    let mut out: Vec<ChartEvent> = v["data"]["earningsSurpriseTable"]["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let d = r["dateReported"].as_str()?.trim();
            let p: Vec<&str> = d.split('/').collect();
            if p.len() != 3 {
                return None;
            }
            let t = net::ny_day(&format!("{}-{}-{}", p[2], p[0], p[1]))?;
            Some(ChartEvent { time: t, kind: EventKind::Earnings, value: num(&r["eps"]), estimate: num(&r["consensusForecast"]) })
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// The declared dividend whose ex-date is still ahead (Yahoo's calendar: `exDividendDate` after `now`), with the
/// amount a payment comes to: the yearly rate over the payments of the last year. None for a symbol whose history
/// has no dividend in the last 400 days, or when nothing is declared.
fn upcoming_dividend(symbol: &str, history: &[chartizer_core::events::ChartEvent], now: f64) -> Option<chartizer_core::events::ChartEvent> {
    use chartizer_core::events::{ChartEvent, EventKind};
    let paid = |days: f64| history.iter().filter(|e| e.kind == EventKind::Dividend && e.time <= now && e.time > now - days * 86_400.0).count();
    if paid(400.0) == 0 {
        return None;
    }
    let f = fin_summary(&symbols::yahoo(symbol, self::now())).ok()?;
    chartizer_core::events::upcoming_dividend(f.ex_dividend_date, f.dividend_rate, paid(365.0), now).map(|(time, value)| ChartEvent { time, kind: EventKind::Dividend, value, estimate: None })
}

/// Earnings report days from Nasdaq (the last four quarters, with EPS and consensus): asked with no contact address,
/// the same source the Financials window's forecasts come from. Empty for symbols Nasdaq doesn't list.
fn nasdaq_earnings(symbol: &str) -> Vec<chartizer_core::events::ChartEvent> {
    let sym = symbols::yahoo(symbol, now()).to_uppercase();
    if !chartizer_core::financials::nasdaq_symbol_ok(&sym) {
        return vec![];
    }
    let url = format!("https://api.nasdaq.com/api/company/{}/earnings-surprise", encode(&sym));
    match yahoo_session_get(&url, false, true) {
        Ok((_, body)) => net::json(&body).map(|v| parse_nasdaq_earnings(&v)).unwrap_or_default(),
        Err(_) => vec![],
    }
}

/// The earnings events from SEC's filings (`sec`, no numbers) and
/// from Nasdaq (`nasdaq`, with EPS and consensus): a Nasdaq report day replaces an SEC filing within 3 days of it.
pub fn merge_earnings(sec: Vec<chartizer_core::events::ChartEvent>, nasdaq: Vec<chartizer_core::events::ChartEvent>) -> Vec<chartizer_core::events::ChartEvent> {
    let mut out: Vec<_> = sec.into_iter().filter(|e| !nasdaq.iter().any(|n| (n.time - e.time).abs() <= 3.0 * 86_400.0)).collect();
    out.extend(nasdaq);
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// Nasdaq's earnings reports with the ones this machine saw before: Nasdaq gives the consensus for the last four
/// quarters only, so each report seen is kept (estimates/<ticker>.json in the cache folder, a few KB) and older
/// bubbles keep their estimate and surprise. Not one of `cache::ENTRIES`: it can't be fetched again, so neither the
/// size cap nor "Clear cache" removes it.
fn kept_estimates(symbol: &str, nasdaq: Vec<chartizer_core::events::ChartEvent>) -> Vec<chartizer_core::events::ChartEvent> {
    let Some(file) = net::cache_dir().map(|d| d.join("estimates").join(format!("{}.json", safe_name(&symbols::yahoo(symbol, now()))))) else { return nasdaq };
    let old = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| events_read(&v)).map(|(e, _)| e).unwrap_or_default();
    let (keep, all) = keep_estimates(old.clone(), nasdaq);
    if keep != old {
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&file, events_json(&keep, now().t).to_string());
    }
    all
}

/// (what to keep, what to show): the reports kept before (`old`) and Nasdaq's now. Kept: every report with its EPS
/// and consensus, Nasdaq's copy replacing a kept one within 3 days of it. Shown: Nasdaq's events and the kept ones it
/// no longer has.
pub fn keep_estimates(old: Vec<chartizer_core::events::ChartEvent>, nasdaq: Vec<chartizer_core::events::ChartEvent>) -> (Vec<chartizer_core::events::ChartEvent>, Vec<chartizer_core::events::ChartEvent>) {
    use chartizer_core::events::EventKind;
    let gone: Vec<_> = old.into_iter().filter(|o| !nasdaq.iter().any(|n| (n.time - o.time).abs() <= 3.0 * 86_400.0)).collect();
    let mut keep = gone.clone();
    keep.extend(nasdaq.iter().filter(|n| n.kind == EventKind::Earnings && n.value.is_some() && n.estimate.is_some()).cloned());
    keep.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut all = gone;
    all.extend(nasdaq);
    all.sort_by(|a, b| a.time.total_cmp(&b.time));
    (keep, all)
}

/// SEC Central Index Keys by ticker: looked up once a ticker through EDGAR's company search and kept in the cache
/// (sec/cik.json; a company's number doesn't change). None when SEC doesn't list the ticker or didn't answer.
fn sec_cik(ticker: &str) -> Option<u64> {
    static CIK: OnceLock<Mutex<Option<HashMap<String, u64>>>> = OnceLock::new();
    let file = net::cache_dir().map(|d| d.join("sec").join("cik.json"));
    let ticker = ticker.replace('.', "-");
    let mut g = CIK.get_or_init(|| Mutex::new(None)).lock().ok()?;
    let map = g.get_or_insert_with(|| file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    if let Some(c) = map.get(&ticker) {
        return Some(*c);
    }
    let cik = parse_sec_cik(&sec_get(&format!("https://efts.sec.gov/LATEST/search-index?keysTyped={}", encode(&ticker)), 20)?, &ticker)?;
    map.insert(ticker, cik);
    if let (Some(f), Ok(bytes)) = (&file, serde_json::to_vec(&*map)) {
        cache::write(f, &bytes);
    }
    Some(cik)
}

/// A symbol's earnings releases from SEC, kept for the session once read.
fn sec_earnings(symbol: &str) -> Vec<chartizer_core::events::ChartEvent> {
    use chartizer_core::events::ChartEvent;
    static CACHE: OnceLock<Mutex<HashMap<String, Vec<ChartEvent>>>> = OnceLock::new();
    let ticker = symbols::yahoo(symbol, now()).to_uppercase();
    // Indices, FX and foreign listings have no SEC filings (BRK.B and the like do).
    if ticker.contains('=') || ticker.contains('^') || ticker.contains('.') && !ticker.ends_with(".B") && !ticker.ends_with(".A") {
        return vec![];
    }
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(c) = cache.lock().ok().and_then(|g| g.get(&ticker).cloned()) {
        return c;
    }
    let Some(id) = sec_cik(&ticker) else { return vec![] };
    let Some(v) = sec_get(&format!("https://data.sec.gov/submissions/CIK{id:010}.json"), 20) else { return vec![] };
    let mut out = parse_sec_earnings(&v);
    // The filing list has the days only: the EPS each release reported is in the company's filed facts.
    if !out.is_empty() {
        if let Some(eps) = sec_series(symbol).get("quarterlyDilutedEPS") {
            fill_reported_eps(&mut out, eps);
        }
    }
    if let Ok(mut g) = cache.lock() {
        g.insert(ticker, out.clone());
    }
    out
}

/// Gives each earnings release the diluted EPS of the quarter it reported: the latest quarter in `eps` (quarter end,
/// value) that ended before the release, within 100 days of it (a year's last quarter is reported up to three months
/// after it ends). A release with no such quarter keeps no number.
pub fn fill_reported_eps(events: &mut [chartizer_core::events::ChartEvent], eps: &chartizer_core::financials::Points) {
    for e in events.iter_mut().filter(|e| e.value.is_none()) {
        e.value = eps.iter().filter(|(end, _)| *end < e.time && e.time - *end <= 100.0 * 86_400.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, v)| (*v * 1e4).round() / 1e4);
    }
}

// MARK: Financials

const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";

/// The anonymous Yahoo session's crumb (its cookies live in the "yahoo" session: `net::send_in`).
fn yahoo_crumb_state() -> &'static std::sync::Mutex<Option<String>> {
    static S: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    &S
}

/// A GET in the Yahoo session with Safari's User-Agent: status and body.
fn yahoo_session_get(url: &str, reset: bool, accept_json: bool) -> Result<(u16, Vec<u8>), DataError> {
    let mut headers = vec![("User-Agent", SAFARI_UA)];
    if accept_json {
        headers.push(("Accept", "application/json"));
    }
    net::send_in("yahoo", reset, &net::Request { method: "GET", url, headers: &headers, body: None, timeout: 15 })
}

/// A GET in the Yahoo session read as a JSON object (else "HTTP <code> from <host>").
fn session_json(url: &str) -> Result<Value, DataError> {
    let (code, body) = yahoo_session_get(url, false, false)?;
    match net::json(&body) {
        Some(v) if code == 200 && v.is_object() => Ok(v),
        _ => Err(DataError::BadResponse(format!("HTTP {code} from {}", host(url)))),
    }
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("Yahoo")
}

/// The session crumb, fetched anonymously (fc.yahoo.com sets the cookie, getcrumb returns the crumb for it); `force`
/// starts a new session (fresh cookies).
fn yahoo_crumb(force: bool) -> Result<String, DataError> {
    let mut s = yahoo_crumb_state().lock().map_err(|_| DataError::BadResponse("Yahoo session unavailable".into()))?;
    if let (Some(c), false) = (&*s, force) {
        return Ok(c.clone());
    }
    let _ = yahoo_session_get("https://fc.yahoo.com", force, false); // answers 404, but sets the session cookie
    let (code, body) = yahoo_session_get("https://query1.finance.yahoo.com/v1/test/getcrumb", false, false)?;
    let c = String::from_utf8_lossy(&body).trim().to_string();
    if code != 200 || c.is_empty() || c.contains('<') {
        return Err(DataError::BadResponse(format!("Yahoo refused the session (HTTP {code})")));
    }
    *s = Some(c.clone());
    Ok(c)
}

/// A Yahoo API call with the session crumb added to `url`'s query, retried once with a new
/// session.
pub fn yahoo_crumb_json(url: &str) -> Result<Value, DataError> {
    yahoo_crumb_bytes(url).and_then(|b| net::json(&b).ok_or_else(|| DataError::BadResponse("Unexpected response".into())))
}

/// A JSON POST in the Yahoo session with the crumb added to `url`'s query (the screener), retried once with a new
/// session.
pub fn yahoo_crumb_post(url: &str, payload: &Value) -> Result<Value, DataError> {
    yahoo_crumb_send(url, Some(payload)).and_then(|b| net::json(&b).ok_or_else(|| DataError::BadResponse("Unexpected response".into())))
}

/// `yahoo_crumb_json`'s answer as the bytes fetched (a JSON object, else it's asked again with a new crumb).
pub fn yahoo_crumb_bytes(url: &str) -> Result<Vec<u8>, DataError> {
    yahoo_crumb_send(url, None)
}

fn yahoo_crumb_send(url: &str, payload: Option<&Value>) -> Result<Vec<u8>, DataError> {
    let mut last = DataError::BadResponse("Yahoo request failed".into());
    for attempt in 0..2 {
        let r = yahoo_crumb(attempt > 0).and_then(|c| {
            let u = format!("{url}{}crumb={}", if url.contains('?') { "&" } else { "?" }, encode(&c));
            let (code, body) = match payload {
                None => yahoo_session_get(&u, false, false)?,
                Some(p) => {
                    let headers = [("User-Agent", SAFARI_UA), ("Content-Type", "application/json")];
                    net::send_in("yahoo", false, &net::Request { method: "POST", url: &u, headers: &headers, body: Some(p.to_string().into_bytes()), timeout: 20 })?
                }
            };
            match net::json(&body) {
                Some(v) if code == 200 && v.is_object() => Ok(body),
                _ => Err(DataError::BadResponse(format!("HTTP {code} from {}", host(&u)))),
            }
        });
        match r {
            Ok(v) => return Ok(v),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn fin_timeseries(sym: &str) -> Result<chartizer_core::financials::Series, DataError> {
    use chartizer_core::financials::{parse_timeseries, TIMESERIES_TYPES};
    let url = format!(
        "https://query2.finance.yahoo.com/ws/fundamentals-timeseries/v1/finance/timeseries/{s}?symbol={s}&type={}&period1=493590046&period2={}",
        TIMESERIES_TYPES.join(","),
        now().t as i64,
        s = encode(sym)
    );
    // In the session (as the Mac did), but without waiting for the crumb.
    Ok(parse_timeseries(&session_json(&url)?))
}

fn fin_summary(sym: &str) -> Result<chartizer_core::financials::Financials, DataError> {
    let url = format!(
        "https://query2.finance.yahoo.com/v10/finance/quoteSummary/{}?modules=price,summaryDetail,defaultKeyStatistics,earningsTrend,earningsHistory,calendarEvents,earnings",
        encode(sym)
    );
    // An answer without a result is asked again with a new session.
    let mut failed = DataError::BadResponse(format!("No summary for {sym}"));
    for attempt in 0..2 {
        match yahoo_crumb(attempt > 0).and_then(|c| session_json(&format!("{url}&crumb={}", encode(&c)))) {
            Ok(v) if v["quoteSummary"]["result"][0].is_object() => {
                return Ok(chartizer_core::financials::parse_summary(&v["quoteSummary"]["result"][0]));
            }
            Err(e @ DataError::Network(_)) => failed = e,
            _ => {}
        }
    }
    Err(failed)
}

fn nasdaq_forecasts(sym: &str) -> Vec<chartizer_core::financials::Forecast> {
    use chartizer_core::financials::{nasdaq_symbol_ok, parse_nasdaq};
    if !nasdaq_symbol_ok(sym) {
        return vec![];
    }
    let url = format!("https://api.nasdaq.com/api/analyst/{}/earnings-forecast", encode(sym));
    match yahoo_session_get(&url, false, true) {
        Ok((_, body)) => net::json(&body).filter(Value::is_object).map(|v| parse_nasdaq(&v)).unwrap_or_default(),
        Err(_) => vec![],
    }
}

type SecMem = Mutex<HashMap<u64, chartizer_core::financials::Series>>;
fn sec_mem() -> &'static SecMem {
    static MEM: OnceLock<SecMem> = OnceLock::new();
    MEM.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The compact SEC file: the parsed series only (the ~12 years of revenue, EPS and income lines the Financials window
/// shows), a few KB instead of SEC's multi-MB raw companyfacts answer. `{"fetched": t, "series": {name: [[t, v]]}}`.
pub fn sec_compact_json(series: &chartizer_core::financials::Series, fetched: f64) -> Value {
    let m: serde_json::Map<String, Value> = series.iter().map(|(k, v)| (k.clone(), Value::Array(v.iter().map(|(t, x)| serde_json::json!([t, x])).collect()))).collect();
    serde_json::json!({"fetched": fetched, "series": m})
}

/// `sec_compact_json` read back: (series, fetched).
pub fn sec_compact_read(v: &Value) -> Option<(chartizer_core::financials::Series, f64)> {
    let fetched = v["fetched"].as_f64()?;
    let mut out = chartizer_core::financials::Series::new();
    for (k, pts) in v["series"].as_object()? {
        let p: Vec<(f64, f64)> = pts.as_array()?.iter().filter_map(|x| Some((x[0].as_f64()?, x[1].as_f64()?))).collect();
        out.insert(k.clone(), p);
    }
    Some((out, fetched))
}

/// SEC filings' series for a company (empty without a CIK: SEC doesn't list the ticker).
/// Parsed series are kept in memory per CIK, and on disk as the compact file (net::cache_dir()/sec/CIK….series.json)
/// for a day; a stale copy beats nothing. An older raw companyfacts file (the Mac's cache before) is read once,
/// replaced by the compact one and removed.
fn sec_series(symbol: &str) -> chartizer_core::financials::Series {
    if !symbols::has_financials(symbol, now()) {
        return Default::default();
    }
    let ticker = symbols::yahoo(symbol, now()).to_uppercase();
    let Some(cik) = sec_cik(&ticker) else { return Default::default() };
    let mem = sec_mem();
    if let Some(m) = mem.lock().ok().and_then(|g| g.get(&cik).cloned()) {
        return m;
    }
    let dir = net::cache_dir().map(|d| d.join("sec"));
    let file = dir.as_ref().map(|d| d.join(format!("CIK{cik:010}.series.json")));
    let raw = dir.as_ref().map(|d| d.join(format!("CIK{cik:010}.json")));
    let disk = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| sec_compact_read(&v));
    let keep = |out: chartizer_core::financials::Series, fetched: f64| {
        if let Some(f) = &file {
            cache::write(f, sec_compact_json(&out, fetched).to_string().as_bytes());
        }
        out
    };
    // Migration: the raw answer an older version kept.
    let disk = disk.or_else(|| {
        let r = raw.as_ref()?;
        let fetched = std::fs::metadata(r).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        let v = std::fs::read(r).ok().and_then(|b| net::json(&b));
        let _ = std::fs::remove_file(r);
        let out = chartizer_core::financials::parse_sec_facts(&v?, now().t);
        Some((keep(out, fetched), fetched))
    });
    let out = match disk {
        Some((s, fetched)) if now().t - fetched < 86_400.0 => {
            if let Some(f) = &file {
                cache::touch(f);
            }
            s
        }
        stale => {
            let url = format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik:010}.json");
            match sec_get(&url, 30) {
                Some(v) => keep(chartizer_core::financials::parse_sec_facts(&v, now().t), now().t),
                None => match stale {
                    Some((s, _)) => s,
                    None => return Default::default(),
                },
            }
        }
    };
    if let Ok(mut g) = mem.lock() {
        g.insert(cik, out.clone());
    }
    out
}

type FinMem = Mutex<HashMap<String, (f64, chartizer_core::financials::Financials)>>;
fn fin_mem() -> &'static FinMem {
    static CACHE: OnceLock<FinMem> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn safe_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '=' || c == '^' { c } else { '_' }).collect()
}

fn fin_file(sym: &str) -> Option<std::path::PathBuf> {
    net::cache_dir().map(|d| d.join("fin").join(format!("{}.json", safe_name(sym))))
}

/// The financials last loaded for a symbol, read from the disk copy (the Financials window shows it at once while
/// `financials` refreshes): (financials, seconds since they were fetched). Instant; no network.
pub fn financials_cached(symbol: &str) -> Option<(chartizer_core::financials::Financials, f64)> {
    let sym = symbols::yahoo(symbol, now());
    if let Some((t, f)) = fin_mem().lock().ok().and_then(|g| g.get(&sym).cloned()) {
        return Some((f, now().t - t));
    }
    let file = fin_file(&sym)?;
    let v: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let f = chartizer_core::financials::Financials::from_json(&v["f"])?;
    cache::touch(&file);
    Some((f, now().t - v["fetched"].as_f64().unwrap_or(0.0)))
}

/// A company's financials: Yahoo timeseries and quoteSummary, SEC filings and Nasdaq
/// forecasts fetched in parallel and merged; cached in memory for 30 minutes and kept on disk as the compact
/// `to_json` (net::cache_dir()/fin, what the window shows, for `financials_cached`). With Yahoo out of reach the copy
/// kept is better than the rest alone: an error then, and what little came is never kept.
pub fn financials(symbol: &str) -> Result<chartizer_core::financials::Financials, DataError> {
    use chartizer_core::financials::assemble;
    let cache = fin_mem();
    let sym = symbols::yahoo(symbol, now());
    // A chart and its Financials window asking at once share one fetch.
    type Turns = std::collections::BTreeMap<String, std::sync::Arc<Mutex<()>>>;
    static BUSY: Mutex<Turns> = Mutex::new(Turns::new());
    let turn = BUSY.lock().map(|mut m| m.entry(sym.clone()).or_default().clone()).unwrap_or_default();
    let _turn = turn.lock();
    if let Some((t, f)) = cache.lock().ok().and_then(|g| g.get(&sym).cloned()) {
        if now().t - t < 30.0 * 60.0 {
            return Ok(f);
        }
    }
    let (s1, s2, s3) = (sym.clone(), sym.clone(), sym.clone());
    let raw = symbol.to_string();
    let series = std::thread::spawn(move || fin_timeseries(&s1));
    let summary = std::thread::spawn(move || fin_summary(&s2));
    let filings = std::thread::spawn(move || sec_series(&raw));
    let forecasts = std::thread::spawn(move || nasdaq_forecasts(&s3));
    let (ts, summary) = (series.join().unwrap_or_else(|_| Ok(Default::default())), summary.join().ok());
    let lost = [ts.as_ref().err(), summary.as_ref().and_then(|s| s.as_ref().err())].into_iter().flatten().find(|e| matches!(e, DataError::Network(_))).map(|e| e.to_string());
    let (ts, summary) = (ts.unwrap_or_default(), summary.and_then(Result::ok));
    let sec = filings.join().unwrap_or_default();
    let forecasts = forecasts.join().unwrap_or_default();
    if let Some(e) = lost.as_ref().filter(|_| financials_cached(symbol).is_some()) {
        return Err(DataError::Network(e.clone()));
    }
    let mut f = assemble(summary, ts, sec, &forecasts)
        .ok_or_else(|| DataError::BadResponse(format!("No financial data for {}", symbols::display(symbol))))?;
    // A forward rate several times what was paid (a one-off payment annualized): what was paid.
    if f.dividend_rate.is_some() {
        chartizer_core::financials::settle_dividend_rate(&mut f, &dividends(symbol).0, now().t);
    }
    if lost.is_some() {
        return Ok(f);
    }
    if let Some(file) = fin_file(&sym) {
        cache::write(&file, serde_json::json!({"fetched": now().t, "f": f.to_json()}).to_string().as_bytes());
    }
    if let Ok(mut g) = cache.lock() {
        g.insert(sym, (now().t, f.clone()));
    }
    Ok(f)
}

/// Forgets the in-memory copies of what the cache folder holds ("Clear cache").
pub fn forget_cached() {
    if let Ok(mut g) = fin_mem().lock() {
        g.clear();
    }
    if let Ok(mut g) = sec_mem().lock() {
        g.clear();
    }
    if let Ok(mut g) = events_mem().lock() {
        g.clear();
    }
    if let Ok(mut g) = dividends_mem().lock() {
        g.clear();
    }
    logos::forget();
}

// MARK: Options (OptionsProvider)

/// Annual risk-free rate: the 13-week T-bill (^IRX), else 4%. Kept for an hour.
pub fn risk_free_rate() -> f64 {
    use std::sync::Mutex;
    static MEM: Mutex<Option<(f64, f64)>> = Mutex::new(None);
    if let Some((t, r)) = MEM.lock().ok().and_then(|g| *g) {
        if now().t - t < 3600.0 {
            return r;
        }
    }
    let r = match quote("^IRX") {
        Ok(q) if q.price > 0.0 && q.price < 20.0 => q.price / 100.0,
        _ => chartizer_core::options::DEFAULT_RATE,
    };
    if let Ok(mut g) = MEM.lock() {
        *g = Some((now().t, r));
    }
    r
}

fn yahoo_options(symbol: &str, ticker: &str, expiry: Option<f64>, rate: f64) -> Result<chartizer_core::option_chain::OptionChain, DataError> {
    use chartizer_core::option_chain::{parse_yahoo, utc_day};
    // Yahoo dates an expiry at 00:00 UTC of its day. The crumb goes after a query, so there always is one.
    let q = expiry.map(|e| format!("date={}", utc_day(e) as i64)).unwrap_or_else(|| "straddle=false".into());
    let url = format!("https://query2.finance.yahoo.com/v7/finance/options/{}?{q}", encode(ticker));
    let v = yahoo_crumb_json(&url)?;
    parse_yahoo(&v, symbol, rate, now().t).map_err(DataError::BadResponse)
}

pub fn deribit_rows(cur: &str) -> Result<Vec<Value>, DataError> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static MEM: OnceLock<Mutex<HashMap<String, (f64, Vec<Value>)>>> = OnceLock::new();
    let mem = MEM.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((t, r)) = mem.lock().ok().and_then(|g| g.get(cur).cloned()) {
        if now().t - t < 30.0 {
            return Ok(r);
        }
    }
    let v = get_json(&format!("https://www.deribit.com/api/v2/public/get_book_summary_by_currency?currency={cur}&kind=option"))
        .map_err(|_| DataError::BadResponse("Deribit options didn't load".into()))?;
    let rows = v["result"].as_array().cloned().ok_or_else(|| DataError::BadResponse("Deribit options didn't load".into()))?;
    if let Ok(mut g) = mem.lock() {
        g.insert(cur.to_string(), (now().t, rows.clone()));
    }
    Ok(rows)
}

/// Which venue serves options for a chart symbol: the crypto directory's coin first (every exchange's own spelling),
/// then the symbol's own form.
pub fn option_venue(symbol: &str) -> chartizer_core::option_chain::OptionVenue {
    use chartizer_core::option_chain::OptionVenue;
    // Before the first list arrives, an empty directory: everything on Coinbase.
    match crypto::directory_cached().unwrap_or_default().resolve(symbol) {
        Some(p) => OptionVenue::with_directory(symbol, now(), Some(&p.base), false),
        None => OptionVenue::of(symbol, now()),
    }
}

type OptionCache = std::sync::Mutex<std::collections::HashMap<String, (f64, chartizer_core::option_chain::OptionChain)>>;

fn option_cache() -> &'static OptionCache {
    static CACHE: std::sync::OnceLock<OptionCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Forgets `symbol`'s chains, so the next `options` asks the source again (the window's Reload).
pub fn forget_options(symbol: &str) {
    if let Ok(mut g) = option_cache().lock() {
        g.retain(|k, _| k.split('|').next() != Some(symbol));
    }
}

/// What a future's strategies are priced from, having no free chain (Store.loadOptionChain): an empty Black-76
/// strategy with its multiplier, its last daily close, and the volatility of its last 30 closes. Blocks.
pub fn futures_options_base(symbol: &str) -> Result<(chartizer_core::options::OptionStrategy, f64, f64), String> {
    use chartizer_core::options_view as ov;
    let closes: Vec<f64> = bars(symbol, Interval::D1, false).map_err(|e| e.to_string())?.iter().map(|b| b.close).collect();
    let spot = closes.last().copied().filter(|p| *p > 0.0).ok_or_else(|| format!("No price for {symbol}"))?;
    let mut s = chartizer_core::options::OptionStrategy::new(symbol);
    s.model = chartizer_core::options::OptionModel::Black76;
    s.multiplier = chartizer_core::futures::multiplier(symbol, now());
    s.rate = risk_free_rate();
    Ok((s, spot, ov::realized_vol(&closes).unwrap_or(ov::DEFAULT_IV)))
}

/// The options chain of `symbol` for the expiry nearest `expiry` (unix seconds), priced (IV, greeks, theoretical
/// value from the mids). Without an expiry: the one nearest a month out, as the Options window opens. Stocks, ETFs and
/// indices from Yahoo (crumb session; ^GSPC as ^SPX), BTC and ETH from Deribit. Cached for 60 seconds. Blocks.
pub fn options(symbol: &str, expiry: Option<f64>) -> Result<chartizer_core::option_chain::OptionChain, DataError> {
    use chartizer_core::option_chain::{nearest_expiry, parse_deribit, OptionVenue};
    let cache = option_cache();
    let key = format!("{symbol}|{}", expiry.map(|e| e as i64).unwrap_or(0));
    if let Some((t, c)) = cache.lock().ok().and_then(|g| g.get(&key).cloned()) {
        if now().t - t < 60.0 {
            return Ok(c);
        }
    }
    let n = now().t;
    let mut c = match option_venue(symbol) {
        OptionVenue::Yahoo(y) => {
            let rate = risk_free_rate();
            // A connected broker's chain (real-time, Settings > Data sources) first; Yahoo's otherwise.
            if let Some(mut b) = broker::route_option_chain(symbol, expiry, rate) {
                if expiry.is_none() {
                    // First look at a symbol: the expiry nearest a month out, whatever the broker opens with.
                    let target = nearest_expiry(&b.expiries, n, chartizer_core::options_view::DEFAULT_DAYS).filter(|t| *t != b.expiry);
                    if let Some(c) = target.and_then(|t| broker::route_option_chain(symbol, Some(t), rate)) {
                        b = c;
                    }
                }
                if let Ok(mut g) = cache.lock() {
                    keep_fresh(&mut g, n, 60.0);
                    g.insert(key, (n, b.clone()));
                }
                return Ok(b);
            }
            let mut c = yahoo_options(symbol, &y, expiry, rate)?;
            if expiry.is_none() {
                if let Some(target) = nearest_expiry(&c.expiries, n, chartizer_core::options_view::DEFAULT_DAYS).filter(|t| *t != c.expiry) {
                    c = yahoo_options(symbol, &y, Some(target), rate)?;
                }
            }
            c
        }
        OptionVenue::Deribit(cur) => {
            let rows = deribit_rows(&cur)?;
            let first = parse_deribit(&rows, symbol, &cur, expiry, n).map_err(DataError::BadResponse)?;
            match expiry {
                Some(_) => first,
                None => {
                    let target = nearest_expiry(&first.expiries, n, chartizer_core::options_view::DEFAULT_DAYS);
                    parse_deribit(&rows, symbol, &cur, target, n).map_err(DataError::BadResponse)?
                }
            }
        }
        OptionVenue::Futures(_) => {
            return Err(DataError::BadResponse("No free source has futures options chains. Use Strategy to price legs from a volatility you set.".into()))
        }
        OptionVenue::None => return Err(DataError::BadResponse(format!("{} has no listed options", symbols::display(symbol)))),
    };
    c.price(n);
    if let Ok(mut g) = cache.lock() {
        keep_fresh(&mut g, n, 60.0);
        g.insert(key, (n, c.clone()));
    }
    Ok(c)
}

/// Drops the entries older than `ttl` seconds (they would be fetched again anyway), so a cache keyed by symbol and
/// expiry doesn't keep every chain looked at in the session.
fn keep_fresh<V>(m: &mut std::collections::HashMap<String, (f64, V)>, now: f64, ttl: f64) {
    m.retain(|_, (t, _)| now - *t < ttl);
}

// MARK: - Futures curves

/// One contract's year of daily closes, or None when Yahoo has nothing recent for it (expired or not yet listed).
/// Times that aren't numbers are dropped before pairing with the closes; a `meta` object is required.
pub fn parse_curve_contract(v: &Value, symbol: &str, month: f64, now: f64) -> Option<chartizer_core::curve_view::CurveContract> {
    let res = net::objects(&v["chart"]["result"])?.into_iter().next()?;
    let meta = res.get("meta")?.as_object()?;
    // `as? NSNumber`: numbers and booleans.
    let n = |x: &Value| match x {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    };
    let ts: Vec<f64> = res.get("timestamp").and_then(Value::as_array).map(|a| a.iter().filter_map(n).collect()).unwrap_or_default();
    let quote = res.get("indicators").and_then(|i| net::objects(&i["quote"])).and_then(|q| q.into_iter().next().cloned());
    let cl: Vec<Value> = quote.as_ref().and_then(|q| q.get("close")).and_then(Value::as_array).cloned().unwrap_or_default();
    let closes: Vec<(f64, f64)> = ts.iter().enumerate().filter(|(i, _)| *i < cl.len()).filter_map(|(i, t)| Some((*t, n(&cl[i])?))).collect();
    // The daily bar's close (settlement), not regularMarketPrice, which for thin back months can be a stale print.
    let last = closes.last().map(|c| c.1).or_else(|| meta.get("regularMarketPrice").and_then(n))?;
    if !last.is_finite() || closes.last().is_some_and(|(t, _)| now - t > 10.0 * 86_400.0) {
        return None;
    }
    Some(chartizer_core::curve_view::CurveContract { symbol: symbol.into(), month, last, closes })
}

/// `parse_curve_contract` on the contract's Yahoo chart (a year of daily bars).
pub fn curve_contract(symbol: &str, month: f64, now: f64) -> Option<chartizer_core::curve_view::CurveContract> {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?range=1y&interval=1d");
    let v = net::json(&net::get(&url, &[("User-Agent", "Mozilla/5.0 (Macintosh)")], 15).ok()?)?;
    parse_curve_contract(&v, symbol, month, now)
}

/// A curve's contracts, kept five minutes; `again` takes what is loaded, however old (a redraw never waits for the network).
pub fn curve(spec: &chartizer_core::futures::CurveSpec, again: bool) -> Vec<chartizer_core::curve_view::CurveContract> {
    use chartizer_core::curve_view::CurveContract;
    type Cache = Mutex<HashMap<&'static str, (std::time::Instant, Vec<CurveContract>)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((t, c)) = cache.lock().ok().and_then(|m| m.get(spec.root).cloned()) {
        if again || t.elapsed() < Duration::from_secs(300) {
            return c;
        }
    }
    let t = now().t;
    let list = spec.contracts(t);
    let mut out: Vec<CurveContract> = vec![];
    for part in list.chunks(6) {
        let got: Vec<Option<CurveContract>> = std::thread::scope(|s| {
            let hs: Vec<_> = part.iter().map(|(sym, m)| s.spawn(move || curve_contract(sym, *m, t))).collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        out.extend(got.into_iter().flatten());
    }
    out.sort_by(|a, b| a.month.total_cmp(&b.month));
    out.truncate(spec.count);
    if let Ok(mut m) = cache.lock() {
        m.insert(spec.root, (std::time::Instant::now(), out.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn keep_fresh_drops_only_stale_entries() {
        let mut m: std::collections::HashMap<String, (f64, u8)> = [("old".to_string(), (0.0, 1)), ("new".to_string(), (50.0, 2))].into();
        super::keep_fresh(&mut m, 70.0, 60.0);
        assert_eq!(m.len(), 1);
        assert!(m.contains_key("new"));
    }
}
