//! Interactive Brokers through the Client Portal Gateway: the person runs IBKR's gateway on this
//! computer and signs in to it in the browser at https://localhost:5000; Chartizer then reads market data from that
//! local gateway. Desktop only (the gateway is a Java program). Only loopback gateways are accepted, because the
//! gateway's self-signed certificate is trusted (see `http::LocalGateway`).
//!
//! Read-only: only market-data and contract-search endpoints are called. The one exception to the no-account rule is
//! the gateway's account list (`ACCOUNTS_PATH`), which IBKR requires once before market-data snapshots; its answer is
//! ignored.

use super::http::{json, Req};
use super::oauth::sorted_query;
use super::{base_minutes, list, num, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::instrument::{IbkrTranslator, Instrument};
use chartizer_core::{Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;

pub const DEFAULT_GATEWAY: &str = "https://localhost:5000";
/// Required by IBKR before /iserver/marketdata/snapshot answers; read-only, the answer is not used.
pub const ACCOUNTS_PATH: &str = "/iserver/accounts";

fn base(ctx: &Ctx) -> Result<String, BrokerError> {
    let g = ctx.need("gateway")?.trim().trim_end_matches('/').to_string();
    if !super::http::is_loopback_url(&g) {
        return Err(BrokerError::Bad("The gateway must run on this computer (https://localhost:5000)".into()));
    }
    Ok(g + "/v1/api")
}

fn get(ctx: &Ctx, path: &str, q: &[(&str, String)]) -> Result<Value, BrokerError> {
    let url = format!("{}{path}{}", base(ctx)?, sorted_query(q));
    json(ctx.http.as_ref(), &Req::get(url).header("Accept", "application/json").header("User-Agent", "Chartizer"))
}

fn post(ctx: &Ctx, path: &str) -> Result<Value, BrokerError> {
    json(ctx.http.as_ref(), &Req::post(format!("{}{path}", base(ctx)?), None).header("User-Agent", "Chartizer"))
}

/// Signed in to the gateway in the browser?
pub fn check_sign_in(ctx: &Ctx) -> Result<(), BrokerError> {
    let o = get(ctx, "/iserver/auth/status", &[])?;
    if o["authenticated"].as_bool() == Some(true) {
        return Ok(());
    }
    let g = ctx.creds.get("gateway").unwrap_or(DEFAULT_GATEWAY).trim_matches(|c: char| c == '/' || c == ' ');
    Err(BrokerError::Auth(format!("sign in to the gateway at {g} in your browser first")))
}

/// The gateway's own page, where the person signs in (opened in the system browser; Chartizer never fills it in).
pub fn sign_in_page(ctx: &Ctx) -> String {
    ctx.creds.get("gateway").unwrap_or(DEFAULT_GATEWAY).trim().trim_end_matches('/').to_string()
}

/// The hub's keep-alive while the app runs (`broker::tick`): /tickle (IBKR ends an idle session after about 5 minutes),
/// then the sign-in check; `authenticated: false` is the end of the session (BrokerError::Auth). Chartizer never starts
/// a brokerage session itself (/iserver/auth/ssodh/init): IBKR allows one per username, so that could end the
/// person's session in TWS or on their phone. Signing in again at the gateway's page is theirs to do.
pub fn keep_session(ctx: &Ctx) -> Result<(), BrokerError> {
    ctx.tokens.set("ibkr:alive", "1", 55.0, ctx.now);
    let _ = post(ctx, "/tickle");
    check_sign_in(ctx)
}

/// Keeps the gateway session alive (IBKR ends it after a few minutes without requests) and makes the account-list call
/// IBKR requires before snapshots. At most once every 55 seconds.
fn keep_alive(ctx: &Ctx) {
    if ctx.tokens.get("ibkr:alive", ctx.now).is_some() {
        return;
    }
    ctx.tokens.set("ibkr:alive", "1", 55.0, ctx.now);
    let _ = post(ctx, "/tickle");
    let _ = get(ctx, ACCOUNTS_PATH, &[]);
}

/// The conid of a Chartizer symbol, through IBKR's contract search; cached for a day in memory.
pub fn conid(ctx: &Ctx, symbol: &str) -> Option<String> {
    let key = format!("ibkr:conid:{}", symbol.to_uppercase());
    if let Some(c) = ctx.tokens.get(&key, ctx.now) {
        return Some(c);
    }
    let i = Instrument::parse(symbol, crate::now())?;
    let k = IbkrTranslator.search_key(&i)?;
    let q: Vec<(&str, String)> = k.iter().map(|(a, b)| (*a, b.clone())).collect();
    let hits = get(ctx, "/iserver/secdef/search", &q).ok()?;
    let c = pick_conid(&hits, k.get("secType").map(String::as_str).unwrap_or("STK"))?;
    ctx.tokens.set(&key, &c, 86400.0, ctx.now);
    Some(c)
}

/// The first US listing of the right type in a contract-search answer.
pub fn pick_conid(hits: &Value, sec_type: &str) -> Option<String> {
    let l = list(hits);
    let typed: Vec<&Value> = l
        .into_iter()
        .filter(|h| {
            if sec_type == "STK" {
                h["description"].as_str().map(|d| !d.is_empty()).unwrap_or(true)
            } else {
                h["sections"].as_array().map(|s| s.iter().any(|x| x["secType"].as_str() == Some(sec_type))).unwrap_or(true)
            }
        })
        .collect();
    const US: [&str; 6] = ["NASDAQ", "NYSE", "ARCA", "AMEX", "BATS", "CBOE"];
    let pick = typed
        .iter()
        .find(|h| {
            let d = h["description"].as_str().unwrap_or("").to_uppercase();
            US.iter().any(|u| d.contains(u))
        })
        .or(typed.first())?;
    match &pick["conid"] {
        Value::Number(n) => n.as_i64().map(|x| x.to_string()),
        Value::String(s) if s.parse::<i64>().is_ok() => Some(s.clone()),
        _ => None,
    }
}

/// Quotes keyed by the Chartizer symbols asked for (IBKR has no symbol of its own: conids).
pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    keep_alive(ctx);
    let mut by_conid: HashMap<String, String> = HashMap::new();
    for s in syms {
        if let Some(c) = conid(ctx, s) {
            by_conid.insert(c, s.to_uppercase());
        }
    }
    if by_conid.is_empty() {
        return Ok(HashMap::new());
    }
    let mut ids: Vec<&String> = by_conid.keys().collect();
    ids.sort();
    let q = [("conids", ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",")), ("fields", "31,7741,7295".into())];
    let mut out = parse_snapshot(&get(ctx, "/iserver/marketdata/snapshot", &q)?, &by_conid);
    if out.len() < by_conid.len() {
        // The first snapshot of a contract only subscribes it; the values come on the next call.
        std::thread::sleep(std::time::Duration::from_millis(600));
        for (k, v) in parse_snapshot(&get(ctx, "/iserver/marketdata/snapshot", &q)?, &by_conid) {
            out.entry(k).or_insert(v);
        }
    }
    Ok(out)
}

/// Snapshot fields: 31 last, 7741 prior close. Values may carry a letter prefix ("C189.50" closing price, "H" halted).
pub fn parse_snapshot(v: &Value, by_conid: &HashMap<String, String>) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for d in list(v) {
        let c = match &d["conid"] {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => continue,
        };
        let (Some(s), Some(last)) = (by_conid.get(&c), field(&d["31"])) else { continue };
        out.insert(s.clone(), Quote { price: last, previous_close: field(&d["7741"]).unwrap_or(last), time: time_of(&d["_updated"]), ..Default::default() });
    }
    out
}

/// A snapshot value: a number, or a string with thousands separators and a letter prefix.
pub fn field(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.replace(',', "").trim_start_matches(|c: char| c.is_alphabetic()).parse().ok(),
        _ => None,
    }
}

/// IBKR's history request for a timeframe: bar size and period (under its 1000-bar cap).
pub fn history_request(interval: Interval) -> (&'static str, &'static str) {
    if interval.is_intraday() {
        return match base_minutes(interval, &[1, 5, 15, 30, 60, 240]) {
            1 => ("1min", "1d"),
            5 => ("5min", "5d"),
            15 => ("15min", "10d"),
            30 => ("30min", "20d"),
            60 => ("1h", "2m"),
            _ => ("4h", "6m"),
        };
    }
    if interval.days().is_some() {
        return ("1d", "3y");
    }
    ("1w", "15y")
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    keep_alive(ctx);
    let Some(c) = conid(ctx, sym) else { return Ok(vec![]) };
    let (bar, period) = history_request(interval);
    let v = get(ctx, "/iserver/marketdata/history", &[("conid", c), ("bar", bar.into()), ("period", period.into()), ("outsideRth", "true".into())])?;
    Ok(parse_history(&v))
}

/// data[] {t (ms), o, h, l, c, v}, sorted by time.
pub fn parse_history(v: &Value) -> Vec<Bar> {
    let mut out: Vec<Bar> = list(&v["data"])
        .into_iter()
        .filter_map(|d| {
            Some(Bar { time: num(&d["t"])? / 1000.0, open: num(&d["o"])?, high: num(&d["h"])?, low: num(&d["l"])?, close: num(&d["c"])?, volume: num(&d["v"]).unwrap_or(0.0) })
        })
        .collect();
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}
