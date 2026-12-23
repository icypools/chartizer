//! Webull OpenAPI (US): an app key and app secret (webull.com → Developer Console → API Keys), every request signed
//! with HMAC-SHA256. Real-time quotes and chart history for US stocks and ETFs; Webull asks for an OpenAPI market-data
//! subscription. Where the key has Webull's two-step check on (the default), a token made at Connect is approved once
//! in the Webull app and then sent with every request.
//! Only the market-data paths and the token step are called.
//! Untested with a live account: written against Webull's API reference (developer.webull.com) and made-up responses;
//! the signature is checked against the reference's worked example.

use super::http::{json, Req};
use super::oauth::{encode, query_string};
use super::{base_minutes, list, num, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chartizer_core::{Bar, Interval};
use serde_json::{json as j, Value};
use std::collections::HashMap;

pub const HOST: &str = "api.webull.com";
const SNAPSHOT: &str = "/market-data/stocks/snapshots/list";
const BARS: &str = "/market-data/stocks/bars/list";
const TOKEN_CREATE: &str = "/auth/tokens/create";
/// Webull asks which kind a symbol is; a symbol's kind, once found, is remembered for the session.
const KINDS: [&str; 2] = ["US_STOCK", "US_ETF"];
/// Bar sizes Webull has, in minutes.
pub const SIZES: [i64; 7] = [1, 5, 15, 30, 60, 120, 240];

/// The signature of one request (Webull's "Signature" page): the query items and the signing headers sorted by name
/// and joined as name=value with "&"; the path, that string and (with a body) the body's SHA-256 in upper-case hex,
/// joined with "&"; all of it percent-encoded; HMAC-SHA256 with the app secret plus "&"; base64.
#[allow(clippy::too_many_arguments)]
pub fn signature(path: &str, query: &[(&str, String)], body: Option<&str>, app_key: &str, app_secret: &str, nonce: &str, timestamp: &str, host: &str) -> String {
    let mut items: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    for (k, v) in [
        ("x-app-key", app_key),
        ("x-signature-algorithm", "HMAC-SHA256"),
        ("x-signature-version", "1.0"),
        ("x-signature-nonce", nonce),
        ("x-timestamp", timestamp),
        ("host", host),
    ] {
        items.push((k.to_string(), v.to_string()));
    }
    items.sort();
    let mut s = format!("{path}&{}", items.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"));
    if let Some(b) = body.filter(|b| !b.is_empty()) {
        let hash = ring::digest::digest(&ring::digest::SHA256, b.as_bytes());
        s += "&";
        s += &hash.as_ref().iter().map(|x| format!("{x:02X}")).collect::<String>();
    }
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, format!("{app_secret}&").as_bytes());
    STANDARD.encode(ring::hmac::sign(&key, encode(&s).as_bytes()).as_ref())
}

/// "2026-12-13T17:00:00Z".
fn timestamp(t: f64) -> String {
    use chrono::TimeZone;
    chrono::Utc.timestamp_opt(t as i64, 0).single().map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}

fn request(ctx: &Ctx, method: &'static str, path: &str, query: &[(&str, String)], body: Option<String>) -> Result<Req, BrokerError> {
    let (key, secret) = (ctx.need("appKey")?, ctx.need("appSecret")?);
    let (nonce, ts) = (super::oauth::new_nonce(), timestamp(ctx.now));
    let sig = signature(path, query, body.as_deref(), key, secret, &nonce, &ts, HOST);
    let url = format!("https://{HOST}{path}{}", query_string(query));
    let mut r = Req { method, url, headers: vec![], body }
        .header("x-app-key", key)
        .header("x-timestamp", ts)
        .header("x-signature", sig)
        .header("x-signature-algorithm", "HMAC-SHA256")
        .header("x-signature-version", "1.0")
        .header("x-signature-nonce", nonce)
        .header("x-version", "v3")
        .header("Accept", "application/json");
    if r.body.is_some() {
        r = r.header("Content-Type", "application/json");
    }
    if let Some(t) = ctx.creds.get("accessToken") {
        r = r.header("x-access-token", t);
    }
    Ok(r)
}

fn get(ctx: &Ctx, path: &str, query: &[(&str, String)]) -> Result<Value, BrokerError> {
    json(ctx.http.as_ref(), &request(ctx, "GET", path, query, None)?)
}

fn post(ctx: &Ctx, path: &str, body: &Value) -> Result<Value, BrokerError> {
    // Serialized once, compact: the same text is hashed and sent.
    json(ctx.http.as_ref(), &request(ctx, "POST", path, &[], Some(body.to_string()))?)
}

/// The two-step check's token, made at Connect: the person approves it in the Webull app within 5 minutes (Menu →
/// Messages → OpenAPI Notifications). None when Webull gives none (a key without the check).
pub fn create_token(ctx: &Ctx) -> Result<Option<String>, BrokerError> {
    let v = post(ctx, TOKEN_CREATE, &j!({}))?;
    Ok(str_of(&v["token"]).map(String::from))
}

fn kind_key(sym: &str) -> String {
    format!("webull:kind:{}", sym.to_uppercase())
}

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let mut out: HashMap<String, Quote> = HashMap::new();
    let mut failure = None;
    for kind in KINDS {
        // Symbols known to be of the other kind are not asked for again.
        let ask: Vec<&String> = syms
            .iter()
            .filter(|s| !out.contains_key(&s.to_uppercase()) && ctx.tokens.get(&kind_key(s), ctx.now).is_none_or(|k| k == kind))
            .collect();
        for chunk in ask.chunks(100) {
            let q = [("symbols", chunk.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")), ("category", kind.to_string())];
            match get(ctx, SNAPSHOT, &q) {
                Ok(v) => {
                    for (s, quote) in parse_snapshots(&v) {
                        ctx.tokens.set(&kind_key(&s), kind, 30.0 * 86400.0, ctx.now);
                        out.insert(s, quote);
                    }
                }
                // A refused sign-in is the answer; another error may only mean "none of these is of this kind".
                Err(e @ BrokerError::Auth(_)) => return Err(e),
                Err(e) => failure = Some(e),
            }
        }
    }
    match failure {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

/// [{symbol, price, pre_close, last_trade_time (ms)}] (an array, or wrapped in "data"): numbers are strings.
pub fn parse_snapshots(v: &Value) -> HashMap<String, Quote> {
    let rows = if v.is_array() { list(v) } else { list(&v["data"]) };
    let mut out = HashMap::new();
    for d in rows {
        let (Some(s), Some(last)) = (str_of(&d["symbol"]), num(&d["price"])) else { continue };
        out.insert(
            s.to_uppercase(),
            Quote { price: last, previous_close: num(&d["pre_close"]).unwrap_or(last), time: time_of(&d["last_trade_time"]), ..Default::default() },
        );
    }
    out
}

/// Webull's bar size for a timeframe: (timespan, whether it is a day or longer).
pub fn timespan(interval: Interval) -> (String, bool) {
    match interval.minutes() {
        Some(_) if interval.is_intraday() => (format!("M{}", base_minutes(interval, &SIZES)), false),
        _ => ("D".to_string(), true),
    }
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let (span, daily) = timespan(interval);
    let known = ctx.tokens.get(&kind_key(sym), ctx.now);
    let kinds: Vec<&str> = KINDS.into_iter().filter(|k| known.as_deref().is_none_or(|x| x == *k)).collect();
    let mut failure = None;
    for kind in kinds {
        let mut body = j!({"symbols": [sym], "category": kind, "timespan": span, "count": 1200, "real_time_required": true});
        if !daily {
            body["trading_sessions"] = j!("PRE,RTH,ATH");
        }
        match post(ctx, BARS, &body) {
            Ok(v) => {
                let b = parse_bars(&v, daily);
                if !b.is_empty() {
                    ctx.tokens.set(&kind_key(sym), kind, 30.0 * 86400.0, ctx.now);
                    return Ok(b);
                }
            }
            Err(e @ BrokerError::Auth(_)) => return Err(e),
            Err(e) => failure = Some(e),
        }
    }
    failure.map_or(Ok(vec![]), Err)
}

/// A bar's time: milliseconds, seconds, RFC 3339, or Webull's "2021-12-28T09:00:09.945+0000".
fn bar_time(v: &Value) -> Option<f64> {
    time_of(v).or_else(|| {
        let s = v.as_str()?.trim();
        chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z").ok().map(|d| d.timestamp_millis() as f64 / 1000.0)
    })
}

/// result[] {symbol, result[] {time, open, close, high, low, volume}} (all strings), oldest first here whatever the
/// order sent; a daily bar sits at 00:00 New York of its day.
pub fn parse_bars(v: &Value, daily: bool) -> Vec<Bar> {
    let rows = list(&v["result"]).into_iter().next().map(|r| list(&r["result"])).unwrap_or_default();
    let mut out: Vec<Bar> = rows
        .into_iter()
        .filter_map(|d| {
            let t = bar_time(&d["time"])?;
            Some(Bar {
                time: if daily { chartizer_core::model::ny_day_start(t) } else { t },
                open: num(&d["open"])?,
                high: num(&d["high"])?,
                low: num(&d["low"])?,
                close: num(&d["close"])?,
                volume: num(&d["volume"]).unwrap_or(0.0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out.dedup_by(|a, b| a.time == b.time);
    out
}
