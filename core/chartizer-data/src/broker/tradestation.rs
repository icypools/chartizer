//! TradeStation API v3: an API key and secret (asked for from TradeStation's Client Experience team) and a browser
//! sign-in (OAuth 2 authorization code, scope MarketData only). Real-time quotes and long chart history at any bar
//! size, for US stocks and ETFs. TradeStation's option chain exists only as a stream, so chains stay on Yahoo.
//! By default TradeStation's refresh tokens don't end; a key set to rotating tokens asks for a new sign-in each day.
//! Untested with a live account: written against TradeStation's API specification and its own example responses.

use super::http::{json, Req, Transport};
use super::oauth::{encode, form_body, sorted_query};
use super::schwab::TokenPair;
use super::{list, num, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::{Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;

/// One of the callback addresses every TradeStation key allows. Nothing listens there: the page fails to load and the
/// person pastes its address.
pub const CALLBACK: &str = "http://localhost:3000";
const BASE: &str = "https://api.tradestation.com/v3";
const AUTHORIZE: &str = "https://signin.tradestation.com/authorize";
const TOKEN: &str = "https://signin.tradestation.com/oauth/token";
pub const ACCESS_KEY: &str = "tradestation:access";
/// Market data only: no scope that reads the brokerage side or sends anything.
const SCOPE: &str = "openid offline_access MarketData";

pub fn authorize_url(api_key: &str, state: &str) -> String {
    format!(
        "{AUTHORIZE}?response_type=code&client_id={}&redirect_uri={}&audience={}&scope={}&state={}",
        encode(api_key),
        encode(CALLBACK),
        encode("https://api.tradestation.com"),
        encode(SCOPE),
        encode(state)
    )
}

/// The code in the pasted address (Schwab's reader, with this broker's address in the message).
pub fn code_from(pasted: &str, expected_state: Option<&str>) -> Result<String, BrokerError> {
    super::schwab::code_from(pasted, expected_state).map_err(|e| match e {
        BrokerError::Auth(s) if s.contains("127.0.0.1") => BrokerError::Auth(format!("Paste the whole address the browser ended on ({CALLBACK}/?code=…)")),
        e => e,
    })
}

fn token_request(params: &[(&str, &str)]) -> Req {
    Req::post(TOKEN, Some(form_body(params))).header("Content-Type", "application/x-www-form-urlencoded")
}

/// Sign-in, step 2: the code → refresh token and access token (20 minutes).
pub fn exchange_code(http: &dyn Transport, api_key: &str, secret: &str, code: &str) -> Result<TokenPair, BrokerError> {
    let p = [("grant_type", "authorization_code"), ("client_id", api_key), ("client_secret", secret), ("code", code), ("redirect_uri", CALLBACK)];
    let o = json(http, &token_request(&p))?;
    match (str_of(&o["refresh_token"]), str_of(&o["access_token"])) {
        (Some(r), Some(a)) => Ok(TokenPair { refresh: r.into(), access: a.into(), expires_in: num(&o["expires_in"]).unwrap_or(1200.0) }),
        _ => Err(BrokerError::Auth("TradeStation didn't accept the sign-in; start it again".into())),
    }
}

fn access_token(ctx: &Ctx) -> Result<String, BrokerError> {
    if let Some(t) = ctx.tokens.get(ACCESS_KEY, ctx.now) {
        return Ok(t);
    }
    let p = [
        ("grant_type", "refresh_token"),
        ("client_id", ctx.need("appKey")?),
        ("client_secret", ctx.need("appSecret")?),
        ("refresh_token", ctx.need("refreshToken")?),
    ];
    let refused = || BrokerError::Auth("TradeStation refused the saved sign-in".into());
    let o = json(ctx.http.as_ref(), &token_request(&p)).map_err(|e| match e {
        BrokerError::Http(400 | 403, _) => refused(),
        e => e,
    })?;
    let at = str_of(&o["access_token"]).ok_or_else(refused)?;
    ctx.tokens.set_token(ACCESS_KEY, at, num(&o["expires_in"]).unwrap_or(1200.0), ctx.now);
    Ok(at.to_string())
}

/// A market request; a refused access token is dropped and the request made once more with a fresh one.
fn get(ctx: &Ctx, path: &str, q: &[(&str, String)]) -> Result<Value, BrokerError> {
    let send = || {
        let r = Req::get(format!("{BASE}{path}{}", sorted_query(q))).header("Authorization", format!("Bearer {}", access_token(ctx)?)).header("Accept", "application/json");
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

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let mut out = HashMap::new();
    // "No more than 100 symbols per request."
    for chunk in syms.chunks(100) {
        let list = chunk.iter().map(|s| encode(s)).collect::<Vec<_>>().join(",");
        out.extend(parse_quotes(&get(ctx, &format!("/marketdata/quotes/{list}"), &[])?));
    }
    Ok(out)
}

/// Quotes[] {Symbol, Last, PreviousClose, TradeTime}: numbers are strings. Unknown symbols come in "Errors".
pub fn parse_quotes(v: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for q in list(&v["Quotes"]) {
        let (Some(s), Some(last)) = (str_of(&q["Symbol"]), num(&q["Last"])) else { continue };
        out.insert(
            s.to_uppercase(),
            Quote { price: last, previous_close: num(&q["PreviousClose"]).unwrap_or(last), time: time_of(&q["TradeTime"]), ..Default::default() },
        );
    }
    out
}

/// What to ask for: (unit, interval, bars back, minutes per bar when intraday). Minute bars come at the timeframe
/// itself (TradeStation allows up to 1,440 minutes a bar), within its limits of 57,600 bars and 500,000 minutes a
/// request; everything longer from daily bars.
pub fn bars_request(interval: Interval) -> (&'static str, i64, i64, Option<i64>) {
    match interval.minutes() {
        Some(m) if interval.is_intraday() && (1..=1440).contains(&m) => ("Minute", m, (500_000 / m).clamp(1, 20_000), Some(m)),
        _ => ("Daily", 1, 7_600, None),
    }
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let (unit, n, back, minutes) = bars_request(interval);
    let mut q = vec![("unit", unit.to_string()), ("interval", n.to_string()), ("barsback", back.to_string())];
    if minutes.is_some() {
        q.push(("sessiontemplate", "USEQPreAndPost".into()));
    }
    Ok(parse_bars(&get(ctx, &format!("/marketdata/barcharts/{}", encode(sym)), &q)?, minutes))
}

/// Bars[] {TimeStamp, Epoch (ms), Open, High, Low, Close, TotalVolume}: prices are strings. TradeStation stamps a bar
/// with the time it closes, so an intraday bar is moved back by its length to where it opens, and a daily or longer
/// bar to 00:00 New York of its day.
pub fn parse_bars(v: &Value, minutes: Option<i64>) -> Vec<Bar> {
    let mut out: Vec<Bar> = list(&v["Bars"])
        .into_iter()
        .filter_map(|d| {
            let t = time_of(&d["Epoch"]).or_else(|| time_of(&d["TimeStamp"]))?;
            Some(Bar {
                time: match minutes {
                    Some(m) => t - m as f64 * 60.0,
                    None => chartizer_core::model::ny_day_start(t),
                },
                open: num(&d["Open"])?,
                high: num(&d["High"])?,
                low: num(&d["Low"])?,
                close: num(&d["Close"])?,
                volume: num(&d["TotalVolume"]).unwrap_or(0.0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out.dedup_by(|a, b| a.time == b.time);
    out
}
