//! Charles Schwab's individual API, market data only. The person registers an app at
//! developer.schwab.com with the callback https://127.0.0.1 and enters its key and secret; signing in opens Schwab's
//! page in the system browser, which ends on an address starting https://127.0.0.1/?code=… that the browser can't
//! open: the person pastes that address back (a loopback listener can't serve Schwab's required https callback
//! without a certificate warning). The `state` sent is checked against the pasted address. The refresh token lasts about
//! 7 days and can't be extended; access tokens (30 minutes) are refreshed silently and stay in memory. The end of the
//! sign-in is Schwab's own refusal of the refresh token, not a clock.
//! Untested with a live account: written against Schwab's API reference and recorded responses (dummy values).

use super::http::{json, Req, Transport};
use super::oauth::{basic, encode, form_body, query_param, sorted_query};
use super::{base_minutes, list, num, pick_expiry, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::OptionRight;
use chartizer_core::search::SearchHit;
use chartizer_core::{Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;

pub const CALLBACK: &str = "https://127.0.0.1";
const BASE: &str = "https://api.schwabapi.com/marketdata/v1";
const AUTHORIZE: &str = "https://api.schwabapi.com/v1/oauth/authorize";
const TOKEN: &str = "https://api.schwabapi.com/v1/oauth/token";
/// Seven days.
pub const REFRESH_LIFETIME: f64 = 7.0 * 86400.0;
pub const ACCESS_KEY: &str = "schwab:access";
/// Schwab documents no PKCE for its individual API.
pub const SUPPORTS_PKCE: bool = false;

/// The sign-in page. `challenge`: a PKCE S256 challenge, for when Schwab supports it.
pub fn authorize_url(app_key: &str, state: &str, challenge: Option<&str>) -> String {
    let mut u = format!(
        "{AUTHORIZE}?client_id={}&redirect_uri={}&response_type=code&state={}",
        encode(app_key),
        encode(CALLBACK),
        encode(state)
    );
    if let Some(c) = challenge {
        u += &format!("&code_challenge={}&code_challenge_method=S256", encode(c));
    }
    u
}

/// The code from the pasted redirect address (or a bare code). When the address carries a `state`, it must be the one
/// this sign-in sent.
pub fn code_from(pasted: &str, expected_state: Option<&str>) -> Result<String, BrokerError> {
    let s = pasted.trim();
    let bad = || BrokerError::Auth("Paste the whole address the browser ended on (https://127.0.0.1/?code=…)".into());
    if s.is_empty() {
        return Err(bad());
    }
    if s.contains("code=") {
        if let (Some(got), Some(want)) = (query_param(s, "state"), expected_state) {
            if got != want {
                return Err(BrokerError::Auth("That address is from another sign-in: start again".into()));
            }
        }
        return query_param(s, "code").ok_or_else(bad);
    }
    if s.contains(' ') || s.contains("://") {
        return Err(bad());
    }
    Ok(super::oauth::decode(s))
}

fn token_request(app_key: &str, app_secret: &str, params: &[(&str, &str)]) -> Req {
    Req::post(TOKEN, Some(form_body(params)))
        .header("Authorization", basic(app_key, app_secret))
        .header("Content-Type", "application/x-www-form-urlencoded")
}

pub struct TokenPair {
    pub refresh: String,
    pub access: String,
    pub expires_in: f64,
}

/// Sign-in, step 2: the code → refresh token (7 days) and access token (30 minutes).
pub fn exchange_code(http: &dyn Transport, app_key: &str, app_secret: &str, code: &str, verifier: Option<&str>) -> Result<TokenPair, BrokerError> {
    let mut p = vec![("grant_type", "authorization_code"), ("code", code), ("redirect_uri", CALLBACK)];
    if let Some(v) = verifier {
        p.push(("code_verifier", v));
    }
    let refused = || BrokerError::Auth("Schwab didn't accept the sign-in; codes work once, for about 30 seconds".into());
    // A refusal is the HTTP error itself (401: sign in again; 400: Schwab's reason), as on the Mac.
    let o = json(http, &token_request(app_key, app_secret, &p))?;
    match (str_of(&o["refresh_token"]), str_of(&o["access_token"])) {
        (Some(r), Some(a)) => Ok(TokenPair { refresh: r.into(), access: a.into(), expires_in: num(&o["expires_in"]).unwrap_or(1800.0) }),
        _ => Err(refused()),
    }
}

fn access_token(ctx: &Ctx) -> Result<String, BrokerError> {
    if let Some(t) = ctx.tokens.get(ACCESS_KEY, ctx.now) {
        return Ok(t);
    }
    // No clock check: Schwab says when the refresh token has ended (about 7 days, "sooner or later" by its own account)
    // by refusing it (400 invalid_client / invalid_grant, or 401), which ends the sign-in.
    let r = token_request(ctx.need("appKey")?, ctx.need("appSecret")?, &[("grant_type", "refresh_token"), ("refresh_token", ctx.need("refreshToken")?)]);
    let o = json(ctx.http.as_ref(), &r).map_err(|e| match e {
        BrokerError::Http(400, _) => BrokerError::Auth("Schwab refused the saved sign-in".into()),
        e => e,
    })?;
    let at = str_of(&o["access_token"]).ok_or_else(|| BrokerError::Auth("Schwab refused the saved sign-in".into()))?;
    ctx.tokens.set_token(ACCESS_KEY, at, num(&o["expires_in"]).unwrap_or(1800.0), ctx.now);
    Ok(at.to_string())
}

/// A market request; a refused access token (it lasts 30 minutes) is dropped and the request made once more with a
/// fresh one, so only a refused refresh token ends the sign-in.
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
    Ok(parse_quotes(&get(ctx, "/quotes", &[("symbols", syms.join(",")), ("fields", "quote".into()), ("indicative", "false".into())])?))
}

/// {SYM: {quote: {lastPrice, closePrice, mark…}}}.
pub fn parse_quotes(v: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    if let Some(o) = v.as_object() {
        for (s, d) in o {
            let q = &d["quote"];
            let Some(last) = num(&q["lastPrice"]).or_else(|| num(&q["mark"])) else { continue };
            let time = time_of(&q["tradeTime"]).or_else(|| time_of(&q["quoteTime"]));
            out.insert(s.to_uppercase(), Quote { price: last, previous_close: num(&q["closePrice"]).unwrap_or(last), time, ..Default::default() });
        }
    }
    out
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let mut q: Vec<(&str, String)> = vec![("symbol", sym.into()), ("needExtendedHoursData", "true".into())];
    if interval.is_intraday() {
        let m = base_minutes(interval, &[1, 5, 10, 15, 30]);
        let days = if m == 1 { 47.0 } else { 260.0 };
        q.push(("frequencyType", "minute".into()));
        q.push(("frequency", m.to_string()));
        q.push(("startDate", (((ctx.now - days * 86400.0) * 1000.0) as i64).to_string()));
        q.push(("endDate", ((ctx.now * 1000.0) as i64).to_string()));
    } else {
        q.push(("periodType", "year".into()));
        q.push(("period", "20".into()));
        q.push(("frequencyType", "daily".into()));
        q.push(("frequency", "1".into()));
    }
    Ok(parse_candles(&get(ctx, "/pricehistory", &q)?))
}

/// candles[] {datetime (ms), open, high, low, close, volume}.
pub fn parse_candles(v: &Value) -> Vec<Bar> {
    list(&v["candles"])
        .into_iter()
        .filter_map(|d| {
            Some(Bar {
                time: num(&d["datetime"])? / 1000.0,
                open: num(&d["open"])?,
                high: num(&d["high"])?,
                low: num(&d["low"])?,
                close: num(&d["close"])?,
                volume: num(&d["volume"]).unwrap_or(0.0),
            })
        })
        .collect()
}

pub fn option_chain(ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    let e = get(ctx, "/expirationchain", &[("symbol", underlying.into())])?;
    let expiries = parse_expiries(&e);
    let target = pick_expiry(&expiries, expiry, ctx.now).ok_or_else(|| BrokerError::Bad(format!("Schwab lists no options for {underlying}")))?;
    let day = oc::day(target);
    let v = get(
        ctx,
        "/chains",
        &[
            ("symbol", underlying.into()),
            ("contractType", "ALL".into()),
            ("includeUnderlyingQuote", "true".into()),
            ("fromDate", day.clone()),
            ("toDate", day),
        ],
    )?;
    Ok(parse_chain(&v, chart_symbol, expiries, target, rate, ctx.now))
}

/// expirationList[] {expirationDate: "2026-12-18"} → 16:00 New York, sorted.
pub fn parse_expiries(v: &Value) -> Vec<f64> {
    let mut out: Vec<f64> = list(&v["expirationList"]).into_iter().filter_map(|d| oc::parse_day(d["expirationDate"].as_str()?)).collect();
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

/// callExpDateMap / putExpDateMap: {"2026-12-18:6": {"200.0": [contract]}}; volatility is in percent.
pub fn parse_chain(v: &Value, chart_symbol: &str, expiries: Vec<f64>, expiry: f64, rate: f64, now: f64) -> OptionChain {
    let side = |key: &str, right: OptionRight| -> Vec<oc::OptionContract> {
        let mut out = vec![];
        for strikes in v[key].as_object().map(|o| o.values().collect::<Vec<_>>()).unwrap_or_default() {
            for l in strikes.as_object().map(|o| o.values().collect::<Vec<_>>()).unwrap_or_default() {
                for d in list(l) {
                    let Some(k) = num(&d["strikePrice"]) else { continue };
                    out.push(super::contract(
                        d["symbol"].as_str().unwrap_or("").replace(' ', ""),
                        right,
                        k,
                        expiry,
                        num(&d["bid"]),
                        num(&d["ask"]),
                        num(&d["last"]),
                        num(&d["netChange"]),
                        num(&d["totalVolume"]),
                        num(&d["openInterest"]),
                        num(&d["volatility"]).filter(|x| *x > 0.0 && *x < 1000.0).map(|x| x / 100.0),
                    ));
                }
            }
        }
        out
    };
    let (calls, puts) = (side("callExpDateMap", OptionRight::Call), side("putExpDateMap", OptionRight::Put));
    super::chain(chart_symbol, num(&v["underlyingPrice"]).unwrap_or(0.0), expiries, expiry, calls, puts, "Schwab (real-time)", rate, now)
}

pub fn search(ctx: &Ctx, q: &str) -> Result<Vec<SearchHit>, BrokerError> {
    let v = get(ctx, "/instruments", &[("symbol", format!("{}.*", q.to_uppercase())), ("projection", "symbol-regex".into())])?;
    Ok(parse_instruments(&v))
}

pub fn parse_instruments(v: &Value) -> Vec<SearchHit> {
    list(&v["instruments"])
        .into_iter()
        .take(20)
        .filter_map(|d| {
            Some(SearchHit {
                symbol: str_of(&d["symbol"])?.to_string(),
                name: d["description"].as_str().unwrap_or("").to_string(),
                exchange: d["exchange"].as_str().unwrap_or("Schwab").to_string(),
                kind: d["assetType"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}
