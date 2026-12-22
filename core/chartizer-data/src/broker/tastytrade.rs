//! tastytrade (funded account): a personal OAuth client made in my.tastytrade.com with the read scope only, and a
//! refresh token from its "Create Grant" button; refresh tokens don't expire. Quotes and option
//! prices from the REST market-data endpoint; chart history from DXLink candles over a websocket.
//! Untested with a live account: written against tastytrade's API reference and recorded responses (dummy values).

use super::http::{json, Req};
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

/// A market request; a refused access token (it lasts 15 minutes) is dropped and the request made once more with a
/// fresh one, so only a refused refresh token ends the sign-in.
fn get(ctx: &Ctx, path: &str, q: &[(String, String)]) -> Result<Value, BrokerError> {
    let send = || {
        let url = format!("{BASE}{path}{}", query_string(q));
        let r = Req::get(url).header("Authorization", format!("Bearer {}", access_token(ctx)?)).header("Accept", "application/json");
        json(ctx.http.as_ref(), &r)
    };
    let cached = ctx.tokens.get(ACCESS_KEY, ctx.now).is_some();
    match send() {
        Err(BrokerError::Auth(_)) if cached => {
            ctx.tokens.clear_prefix(ACCESS_KEY);
            send()
        }
        r => r,
    }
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
    // Without `native-http` (the Mac and iPhone) the shell keeps the websocket: a "WEBSOCKET" request through the
    // broker transport carries the messages to send and answers the FEED_DATA messages received (401: DXLink refused
    // the token).
    #[cfg(not(feature = "native-http"))]
    {
        let msgs: Vec<String> = dxlink::messages(token, &symbol, from).iter().map(|m| m.to_string()).collect();
        let r = ctx
            .http
            .send(&super::http::Req { method: "WEBSOCKET", url: url.to_string(), headers: vec![], body: Some(serde_json::to_string(&msgs).unwrap_or_default()) })
            .map_err(BrokerError::Network)?;
        if r.status == 401 {
            // The quote token (24 hours), not the sign-in: the next request gets a new one.
            return Err(BrokerError::Bad(if r.body.is_empty() { dxlink::REFUSED.into() } else { r.body }));
        }
        let texts: Vec<String> = serde_json::from_str(&r.body).unwrap_or_default();
        Ok(dxlink_rows(&texts))
    }
    #[cfg(feature = "native-http")]
    dxlink::fetch(url, token, &symbol, from)
}

/// The candles in FEED_DATA messages, sorted, at DXLink's own bar size.
pub fn dxlink_rows(messages: &[String]) -> Vec<Bar> {
    let mut rows: std::collections::BTreeMap<i64, Bar> = Default::default();
    for t in messages {
        let Ok(o) = serde_json::from_str::<Value>(t) else { continue };
        if o["type"] != "FEED_DATA" {
            continue;
        }
        for b in dxlink::parse_compact(&o["data"]) {
            rows.insert((b.time * 1000.0) as i64, b);
        }
    }
    rows.into_values().collect()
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
    use chartizer_core::Bar;
    use serde_json::{json, Value};
    #[cfg(feature = "native-http")]
    use std::collections::BTreeMap;
    #[cfg(feature = "native-http")]
    use std::io::ErrorKind;
    #[cfg(feature = "native-http")]
    use std::net::TcpStream;
    #[cfg(feature = "native-http")]
    use std::sync::Arc;
    #[cfg(feature = "native-http")]
    use std::time::{Duration, Instant};
    #[cfg(feature = "native-http")]
    use tungstenite::{Message, WebSocket};

    #[cfg(feature = "native-http")]
    fn tls() -> Arc<rustls::ClientConfig> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for market data and a local gateway.
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        Arc::new(
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    }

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

    pub const REFUSED: &str = "DXLink refused the quote token";
    /// The longest one session waits for its candles, in seconds.
    pub const LONGEST: f64 = 20.0;

    #[derive(Debug, PartialEq)]
    pub enum Step {
        /// Candles: kept.
        Keep,
        Skip,
        /// A second without new candles (that was all of them), or the longest wait is over.
        Done,
        Refused,
    }

    /// What a message (None: a second passed without one) means, `since` seconds into the session and `quiet` seconds
    /// after the last candles; `got`: some have come.
    pub fn step(message: Option<&Value>, since: f64, quiet: f64, got: bool) -> Step {
        let Some(o) = message else { return if (got && quiet > 1.0) || since > LONGEST { Step::Done } else { Step::Skip } };
        // Each session starts unauthorized; still so after 5 seconds is a refusal.
        if o["type"] == "AUTH_STATE" && o["state"] == "UNAUTHORIZED" && !got && since > 5.0 {
            return Step::Refused;
        }
        if o["type"] == "FEED_DATA" { Step::Keep } else { Step::Skip }
    }

    /// Without `native-http` (the Mac and iOS slices) the shell keeps the websocket (`bars` above).
    #[cfg(not(feature = "native-http"))]
    pub fn fetch(_: &str, _: &str, _: &str, _: f64) -> Result<Vec<Bar>, BrokerError> {
        Err(BrokerError::Network("no websocket transport".into()))
    }

    #[cfg(feature = "native-http")]
    pub fn fetch(url: &str, token: &str, symbol: &str, from: f64) -> Result<Vec<Bar>, BrokerError> {
        let net = |e: String| BrokerError::Network(e);
        let rest = url.strip_prefix("wss://").ok_or_else(|| BrokerError::Bad("Unexpected DXLink address".into()))?;
        let authority = rest.split('/').next().unwrap_or("");
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(443)),
            None => (authority.to_string(), 443),
        };
        let stream = TcpStream::connect((host.as_str(), port)).map_err(|e| net(e.to_string()))?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let (mut ws, _) = tungstenite::client_tls_with_config(url, stream, None, Some(tungstenite::Connector::Rustls(tls())))
            .map_err(|e| net(format!("DXLink: {e}")))?;
        set_timeout(&ws, Duration::from_millis(1000));
        for m in messages(token, symbol, from) {
            ws.send(Message::text(m.to_string())).map_err(|e| net(e.to_string()))?;
        }
        let mut rows: BTreeMap<i64, Bar> = BTreeMap::new();
        let start = Instant::now();
        let mut last_data = Instant::now();
        while start.elapsed() < Duration::from_secs_f64(LONGEST) {
            match ws.read() {
                Ok(Message::Text(t)) => {
                    let Ok(o) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    match step(Some(&o), start.elapsed().as_secs_f64(), 0.0, !rows.is_empty()) {
                        Step::Keep => {}
                        Step::Refused => return Err(BrokerError::Bad(REFUSED.into())),
                        _ => continue,
                    }
                    for b in parse_compact(&o["data"]) {
                        rows.insert((b.time * 1000.0) as i64, b);
                    }
                    last_data = Instant::now();
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if step(None, 0.0, last_data.elapsed().as_secs_f64(), !rows.is_empty()) == Step::Done {
                        break;
                    }
                }
                Err(e) => {
                    if rows.is_empty() {
                        return Err(net(e.to_string()));
                    }
                    break;
                }
            }
        }
        let _ = ws.close(None);
        Ok(rows.into_values().collect())
    }

    #[cfg(feature = "native-http")]
    fn set_timeout(ws: &WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>, d: Duration) {
        if let tungstenite::stream::MaybeTlsStream::Rustls(s) = ws.get_ref() {
            s.sock.set_read_timeout(Some(d)).ok();
        }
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
