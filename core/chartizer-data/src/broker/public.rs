//! Public.com: a personal secret key (Settings → Security → API on public.com) is exchanged for a short-lived access
//! token; real-time quotes and option chains with greeks for US stocks and ETFs. No chart history here (Public's
//! history comes by period, not by bar size): charts stay on Yahoo.
//!
//! Public puts an id of the brokerage account in every market-data address. Unless the person typed it in the setup
//! form, it is read once a session from Public's own list (`ACCOUNT_LIST_PATH`): only the id is taken, nothing else of
//! the answer is kept, shown or sent anywhere (the second documented exception to "no account endpoint", after IBKR's).
//! Untested with a live account: written against Public's API reference (public.com/api/docs) and made-up responses.

use super::http::{json, Req};
use super::{list, num, pick_expiry, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::OptionRight;
use serde_json::{json as j, Value};
use std::collections::HashMap;

const BASE: &str = "https://api.public.com";
const TOKEN_PATH: &str = "/userapiauthservice/personal/access-tokens";
/// Read for the id that market-data addresses need, and for nothing else.
pub const ACCOUNT_LIST_PATH: &str = "/userapigateway/trading/account";
const ACCESS_KEY: &str = "public:access";
const ID_KEY: &str = "public:id";
/// Minutes an access token is asked for (Public allows 5 to 1,440).
const VALIDITY: i64 = 60;

/// The access token for the saved secret (in memory, an hour at a time). A refused secret ends the sign-in.
pub fn access_token(ctx: &Ctx) -> Result<String, BrokerError> {
    if let Some(t) = ctx.tokens.get(ACCESS_KEY, ctx.now) {
        return Ok(t);
    }
    let body = j!({"validityInMinutes": VALIDITY, "secret": ctx.need("secret")?}).to_string();
    let r = Req::post(format!("{BASE}{TOKEN_PATH}"), Some(body)).header("Content-Type", "application/json");
    let o = json(ctx.http.as_ref(), &r).map_err(|e| match e {
        BrokerError::Http(400 | 403, _) => BrokerError::Auth("Public refused the saved secret key".into()),
        e => e,
    })?;
    let t = str_of(&o["accessToken"]).ok_or_else(|| BrokerError::Auth("Public refused the saved secret key".into()))?;
    ctx.tokens.set_token(ACCESS_KEY, t, VALIDITY as f64 * 60.0, ctx.now);
    Ok(t.to_string())
}

fn send(ctx: &Ctx, make: impl Fn(&str) -> Req) -> Result<Value, BrokerError> {
    let go = || json(ctx.http.as_ref(), &make(&access_token(ctx)?).header("Accept", "application/json"));
    let cached = ctx.tokens.get(ACCESS_KEY, ctx.now).is_some();
    match go() {
        // An access token refused before its hour was up: once more with a new one.
        Err(BrokerError::Auth(_)) if cached => {
            ctx.tokens.clear_prefix(ACCESS_KEY);
            go()
        }
        r => r,
    }
}

/// The id market-data addresses carry: the one typed in the form, else the first brokerage one Public lists.
fn market_id(ctx: &Ctx) -> Result<String, BrokerError> {
    if let Some(id) = ctx.creds.get("accountId").or(ctx.tokens.get(ID_KEY, ctx.now).as_deref()).map(String::from) {
        return Ok(id);
    }
    let v = send(ctx, |t| Req::get(format!("{BASE}{ACCOUNT_LIST_PATH}")).header("Authorization", format!("Bearer {t}")))?;
    let id = pick_id(&v).ok_or_else(|| BrokerError::Bad("Public listed no brokerage account for this key".into()))?;
    ctx.tokens.set(ID_KEY, &id, 30.0 * 86400.0, ctx.now);
    Ok(id)
}

/// accounts[] {accountId, accountType}: the first "BROKERAGE" one, else the first.
pub fn pick_id(v: &Value) -> Option<String> {
    let all = list(&v["accounts"]);
    let pick = all.iter().find(|a| a["accountType"].as_str() == Some("BROKERAGE")).or(all.first())?;
    str_of(&pick["accountId"]).map(String::from)
}

fn post(ctx: &Ctx, what: &str, body: Value) -> Result<Value, BrokerError> {
    let id = market_id(ctx)?;
    let url = format!("{BASE}/userapigateway/marketdata/{}/{what}", super::oauth::encode(&id));
    let body = body.to_string();
    send(ctx, |t| Req::post(url.clone(), Some(body.clone())).header("Authorization", format!("Bearer {t}")).header("Content-Type", "application/json"))
}

fn equity(sym: &str) -> Value {
    j!({"symbol": sym, "type": "EQUITY"})
}

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let v = post(ctx, "quotes", j!({"instruments": syms.iter().map(|s| equity(s)).collect::<Vec<_>>()}))?;
    Ok(parse_quotes(&v))
}

/// quotes[] {instrument{symbol}, outcome, last, lastTimestamp, previousClose}: prices are strings.
pub fn parse_quotes(v: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for q in list(&v["quotes"]) {
        if q["outcome"].as_str().is_some_and(|o| o != "SUCCESS") {
            continue;
        }
        let (Some(s), Some(last)) = (str_of(&q["instrument"]["symbol"]), num(&q["last"])) else { continue };
        out.insert(
            s.to_uppercase(),
            Quote { price: last, previous_close: num(&q["previousClose"]).unwrap_or(last), time: time_of(&q["lastTimestamp"]), ..Default::default() },
        );
    }
    out
}

pub fn option_chain(ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    let e = post(ctx, "option-expirations", j!({"instrument": equity(underlying)}))?;
    let expiries = parse_expirations(&e);
    let target = pick_expiry(&expiries, expiry, ctx.now).ok_or_else(|| BrokerError::Bad(format!("Public lists no options for {underlying}")))?;
    let v = post(ctx, "option-chain", j!({"instrument": equity(underlying), "expirationDate": oc::day(target)}))?;
    let spot = quotes(ctx, &[underlying.to_string()])?.get(&underlying.to_uppercase()).map(|q| q.price).unwrap_or(0.0);
    Ok(parse_chain(&v, chart_symbol, expiries, target, spot, rate, ctx.now))
}

/// expirations: ["YYYY-MM-DD"].
pub fn parse_expirations(v: &Value) -> Vec<f64> {
    let mut out: Vec<f64> = v["expirations"].as_array().map(|a| a.iter().filter_map(Value::as_str).filter_map(oc::parse_day).collect()).unwrap_or_default();
    out.sort_by(f64::total_cmp);
    out
}

/// calls[] / puts[]: a quote each {instrument{symbol (OSI)}, bid, ask, last, volume, openInterest, oneDayChange{change},
/// optionDetails{strikePrice, greeks{impliedVolatility}}}. The strike falls back to the OSI symbol's last 8 digits.
pub fn parse_chain(v: &Value, chart_symbol: &str, expiries: Vec<f64>, expiry: f64, spot: f64, rate: f64, now: f64) -> OptionChain {
    let side = |key: &str, right: OptionRight| {
        list(&v[key])
            .into_iter()
            .filter_map(|d| {
                let id = str_of(&d["instrument"]["symbol"])?;
                let k = num(&d["optionDetails"]["strikePrice"]).or_else(|| osi_strike(id))?;
                Some(super::contract(
                    id.to_string(),
                    right,
                    k,
                    expiry,
                    num(&d["bid"]),
                    num(&d["ask"]),
                    num(&d["last"]),
                    num(&d["oneDayChange"]["change"]),
                    num(&d["volume"]),
                    num(&d["openInterest"]),
                    num(&d["optionDetails"]["greeks"]["impliedVolatility"]),
                ))
            })
            .collect::<Vec<_>>()
    };
    let (calls, puts) = (side("calls", OptionRight::Call), side("puts", OptionRight::Put));
    super::chain(chart_symbol, spot, expiries, expiry, calls, puts, "Public (real-time)", rate, now)
}

/// "AAPL261218C00250000" → 250.
fn osi_strike(id: &str) -> Option<f64> {
    let digits = id.get(id.len().checked_sub(8)?..)?;
    digits.parse::<f64>().ok().map(|x| x / 1000.0)
}
