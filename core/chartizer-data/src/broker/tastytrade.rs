//! tastytrade (funded account): a personal OAuth client made in my.tastytrade.com with the read scope only, and a
//! refresh token from its "Create Grant" button; refresh tokens don't expire. Quotes and option
//! prices from the REST market-data endpoint; chart history from DXLink candles over a websocket.
//! Untested with a live account: written against tastytrade's API reference and recorded responses (dummy values).

use super::http::{json, token_get, Req};
use super::oauth::{encode, form_body, query_string};
use super::{base_minutes, list, num, pick_expiry, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::instrument::occ_parse;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::OptionRight;
use chartizer_core::search::SearchHit;
use chartizer_core::{Bar, Interval};
use serde_json::{json as j, Value};
use std::collections::HashMap;

const BASE: &str = "https://api.tastyworks.com";
const ACCESS_KEY: &str = "tastytrade:access";

/// One option of a chain: its symbol, call or put, strike.
pub type Leg = (String, OptionRight, f64);

/// An access token from the refresh token (cached in memory until shortly before it expires).
pub fn access_token(ctx: &Ctx) -> Result<String, BrokerError> {
    if let Some(t) = ctx.tokens.get(ACCESS_KEY, ctx.now) {
        return Ok(t);
    }
    let body = form_body(&[("grant_type", "refresh_token"), ("refresh_token", ctx.need("refreshToken")?), ("client_secret", ctx.need("clientSecret")?)]);
    let r = Req::post(format!("{BASE}/oauth/token"), Some(body)).header("Content-Type", "application/x-www-form-urlencoded");
    let refused = || BrokerError::Auth("tastytrade refused the client secret or refresh token".into());
    // A refusal is the HTTP error itself (401: the usual sign-in error), as on the Mac.
    // 400 (invalid_grant: the grant was deleted or the client secret regenerated) ends the sign-in too.
    let o = json(ctx.http.as_ref(), &r).map_err(|e| match e {
        BrokerError::Http(400, _) => refused(),
        e => e,
    })?;
    let at = str_of(&o["access_token"]).ok_or_else(refused)?;
    ctx.tokens.set_token(ACCESS_KEY, at, num(&o["expires_in"]).unwrap_or(900.0), ctx.now);
    Ok(at.to_string())
}

/// A market request.
fn get(ctx: &Ctx, path: &str, q: &[(String, String)]) -> Result<Value, BrokerError> {
    token_get(ctx, ACCESS_KEY, access_token, &format!("{BASE}{path}{}", query_string(q)))
}

/// The market-data type of a tastytrade symbol: "/ESZ6" future, OCC option, "BTC/USD" crypto, else equity.
pub fn symbol_type(s: &str) -> &'static str {
    if s.starts_with('/') {
        return "future";
    }
    if occ_parse(&s.replace(' ', "")).is_some() {
        return "equity-option";
    }
    if s.chars().count() >= 5 && s.contains('/') && s.ends_with("USD") {
        return "cryptocurrency";
    }
    "equity"
}

fn items(ctx: &Ctx, syms: &[String]) -> Result<Vec<Value>, BrokerError> {
    let mut out = vec![];
    for chunk in syms.chunks(100) {
        let q: Vec<(String, String)> = chunk.iter().map(|s| (symbol_type(s).to_string(), s.clone())).collect();
        let v = get(ctx, "/market-data/by-type", &q)?;
        out.extend(list(&v["data"]["items"]).into_iter().cloned());
    }
    Ok(out)
}

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let mut out = HashMap::new();
    for chunk in syms.chunks(100) {
        for (k, q) in parse_quotes(&j!({"data": {"items": items(ctx, chunk)?}})) {
            out.entry(k).or_insert(q);
        }
    }
    Ok(out)
}

/// data.items[] {symbol, last, mark, prev-close…}.
pub fn parse_quotes(v: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for d in list(&v["data"]["items"]) {
        let (Some(s), Some(last)) = (str_of(&d["symbol"]), num(&d["last"]).or_else(|| num(&d["mark"]))) else { continue };
        if last <= 0.0 {
            continue;
        }
        let prev = num(&d["prev-close"]).or_else(|| num(&d["prev_close"])).unwrap_or(last);
        let time = time_of(&d["updated-at"]).or_else(|| time_of(&d["updated_at"]));
        out.insert(s.to_uppercase(), Quote { price: last, previous_close: prev, time, ..Default::default() });
    }
    out
}

/// DXLink candle period and how far back, for a timeframe.
pub fn candle_period(interval: Interval) -> (String, f64) {
    match interval.minutes() {
        Some(m) if m < 60 => {
            let b = base_minutes(interval, &[1, 5, 15, 30]);
            (format!("{b}m"), if b == 1 { 10.0 } else { 60.0 })
        }
        Some(_) => ("1h".into(), 730.0),
        None => ("1d".into(), 365.0 * 30.0),
    }
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let q = get(ctx, "/api-quote-tokens", &[])?;
    let (Some(token), Some(url)) = (str_of(&q["data"]["token"]), str_of(&q["data"]["dxlink-url"])) else {
        return Err(BrokerError::Bad("No DXLink token".into()));
    };
    let (period, days) = candle_period(interval);
    let (symbol, from) = (format!("{sym}{{={period}}}"), ctx.now - days * 86400.0);
    dxlink::fetch(url, token, &symbol, from)
}

pub fn option_chain(ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    let v = get(ctx, &format!("/option-chains/{}/nested", encode(underlying)), &[])?;
    let by_day = parse_nested(&v);
    let expiries: Vec<f64> = by_day.iter().map(|(d, _)| *d).collect();
    let target = pick_expiry(&expiries, expiry, ctx.now).ok_or_else(|| BrokerError::Bad(format!("tastytrade lists no options for {underlying}")))?;
    let legs: Vec<Leg> = by_day.into_iter().find(|(d, _)| *d == target).map(|(_, l)| l).unwrap_or_default();
    let leg_syms: Vec<String> = legs.iter().map(|l| l.0.clone()).collect();
    let mut syms = leg_syms.clone();
    syms.push(underlying.to_string());
    let q = quotes(ctx, &syms)?;
    let mut rows: HashMap<String, Value> = HashMap::new();
    for chunk in leg_syms.chunks(100) {
        for d in items(ctx, chunk)? {
            if let Some(s) = str_of(&d["symbol"]) {
                rows.insert(s.to_uppercase(), d.clone());
            }
        }
    }
    Ok(build_chain(&legs, &rows, &q, underlying, chart_symbol, expiries, target, rate, ctx.now))
}

/// data.items[].expirations[] {expiration-date, strikes[] {strike-price, call, put}} → (16:00 New York of each
/// expiry, its legs), sorted by day.
pub fn parse_nested(v: &Value) -> Vec<(f64, Vec<Leg>)> {
    let mut by_day: std::collections::BTreeMap<i64, Vec<Leg>> = Default::default();
    for item in list(&v["data"]["items"]) {
        for e in list(&item["expirations"]) {
            let Some(d) = e["expiration-date"].as_str().and_then(oc::parse_day) else { continue };
            let legs = by_day.entry(d as i64).or_default();
            for k in list(&e["strikes"]) {
                let Some(strike) = num(&k["strike-price"]) else { continue };
                if let Some(c) = str_of(&k["call"]) {
                    legs.push((c.to_string(), OptionRight::Call, strike));
                }
                if let Some(p) = str_of(&k["put"]) {
                    legs.push((p.to_string(), OptionRight::Put, strike));
                }
            }
        }
    }
    by_day.into_iter().map(|(d, l)| (d as f64, l)).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn build_chain(
    legs: &[Leg],
    rows: &HashMap<String, Value>,
    quotes: &HashMap<String, Quote>,
    underlying: &str,
    chart_symbol: &str,
    expiries: Vec<f64>,
    expiry: f64,
    rate: f64,
    now: f64,
) -> OptionChain {
    let (mut calls, mut puts) = (vec![], vec![]);
    for (sym, right, k) in legs {
        let d = rows.get(&sym.to_uppercase()).cloned().unwrap_or(Value::Null);
        let c = super::contract(
            sym.replace(' ', ""),
            *right,
            *k,
            expiry,
            num(&d["bid"]),
            num(&d["ask"]),
            quotes.get(&sym.to_uppercase()).map(|q| q.price),
            None,
            num(&d["volume"]),
            num(&d["open-interest"]),
            None,
        );
        if *right == OptionRight::Call {
            calls.push(c)
        } else {
            puts.push(c)
        }
    }
    let u = quotes.get(&underlying.to_uppercase()).map(|q| q.price).unwrap_or(0.0);
    super::chain(chart_symbol, u, expiries, expiry, calls, puts, "tastytrade", rate, now)
}

pub fn search(ctx: &Ctx, q: &str) -> Result<Vec<SearchHit>, BrokerError> {
    Ok(parse_search(&get(ctx, &format!("/symbols/search/{}", encode(q)), &[])?))
}

pub fn parse_search(v: &Value) -> Vec<SearchHit> {
    list(&v["data"]["items"])
        .into_iter()
        .filter_map(|d| {
            Some(SearchHit {
                symbol: str_of(&d["symbol"])?.replace('/', "."),
                name: d["description"].as_str().unwrap_or("").to_string(),
                exchange: "tastytrade".into(),
                kind: String::new(),
            })
        })
        .collect()
}

/// DXLink, tastytrade's market-data websocket: opens a session, subscribes to one Candle symbol from a time, collects
/// events until a second passes without new ones (or 20 seconds), and closes.
pub mod dxlink {
    use super::super::{num, BrokerError};
    use crate::socket::{Heard, Socket};
    use chartizer_core::Bar;
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};

    /// The setup, auth, channel and subscription messages, in order.
    pub fn messages(token: &str, symbol: &str, from: f64) -> Vec<Value> {
        vec![
            json!({"type": "SETUP", "channel": 0, "version": "0.1-DXF-JS/0.3.0", "keepaliveTimeout": 60, "acceptKeepaliveTimeout": 60}),
            json!({"type": "AUTH", "channel": 0, "token": token}),
            json!({"type": "CHANNEL_REQUEST", "channel": 1, "service": "FEED", "parameters": {"contract": "AUTO"}}),
            json!({"type": "FEED_SETUP", "channel": 1, "acceptAggregationPeriod": 0, "acceptDataFormat": "COMPACT",
                   "acceptEventFields": {"Candle": ["eventType", "eventSymbol", "time", "open", "high", "low", "close", "volume"]}}),
            json!({"type": "FEED_SUBSCRIPTION", "channel": 1, "add": [{"type": "Candle", "symbol": symbol, "fromTime": (from * 1000.0) as i64}]}),
        ]
    }

    /// The longest one session waits for its candles, in seconds.
    const LONGEST: u32 = 20;

    pub fn fetch(url: &str, token: &str, symbol: &str, from: f64) -> Result<Vec<Bar>, BrokerError> {
        let net = |e: String| BrokerError::Network(format!("DXLink: {e}"));
        let mut socket = Socket::open(url).map_err(net)?;
        for m in messages(token, symbol, from) {
            socket.send(&m.to_string()).map_err(net)?;
        }
        let second = Duration::from_secs(1);
        let mut rows: BTreeMap<i64, Bar> = BTreeMap::new();
        let begun = Instant::now();
        let mut last = begun;
        while begun.elapsed() < second * LONGEST && (rows.is_empty() || last.elapsed() <= second) {
            let o: Value = match socket.read(second) {
                Ok(Heard::Text(t)) => serde_json::from_str(&t).unwrap_or_default(),
                Ok(_) => continue,
                Err(e) if rows.is_empty() => return Err(net(e)),
                Err(_) => break,
            };
            if o["type"] == "FEED_DATA" {
                rows.extend(parse_compact(&o["data"]).into_iter().map(|b| ((b.time * 1000.0) as i64, b)));
                last = Instant::now();
            } else if o["type"] == "AUTH_STATE" && o["state"] == "UNAUTHORIZED" && rows.is_empty() && begun.elapsed() > second * 5 {
                // Each session starts unauthorized; still so after 5 seconds is a refusal: of the quote token (24 hours),
                // not of the sign-in, so the next request gets a new one.
                return Err(BrokerError::Bad("DXLink refused the quote token".into()));
            }
        }
        Ok(rows.into_values().collect())
    }

    /// COMPACT feed data: ["Candle", [eventType, symbol, time, open, high, low, close, volume, eventType, …]]. A
    /// candle without a volume ("NaN", which DXLink sends for instruments it has none for) gets 0.
    pub fn parse_compact(v: &Value) -> Vec<Bar> {
        let Some(flat) = v.as_array().filter(|a| a.len() >= 2).and_then(|a| a[1].as_array()) else { return vec![] };
        let mut out = vec![];
        for row in flat.chunks_exact(8) {
            let (Some(t), Some(o), Some(h), Some(l), Some(c)) = (num(&row[2]), num(&row[3]), num(&row[4]), num(&row[5]), num(&row[6])) else { continue };
            if o.is_finite() && c.is_finite() && o > 0.0 {
                out.push(Bar { time: t / 1000.0, open: o, high: h, low: l, close: c, volume: num(&row[7]).filter(|v| v.is_finite()).unwrap_or(0.0) });
            }
        }
        out
    }
}
