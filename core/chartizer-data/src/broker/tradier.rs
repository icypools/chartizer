//! Tradier: a brokerage account's personal API token (Settings → API Access on tradier.com). Real-time quotes, daily
//! and intraday history, option chains with greeks, symbol lookup. Market-data endpoints only.
//! Untested with a live account: written against Tradier's API reference and recorded responses (dummy values).

use super::http::{json, Req};
use super::oauth::sorted_query;
use super::{base_minutes, list, num, pick_expiry, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::OptionRight;
use chartizer_core::search::SearchHit;
use chartizer_core::{Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;

const BASE: &str = "https://api.tradier.com/v1";

fn get(ctx: &Ctx, path: &str, q: &[(&str, String)]) -> Result<Value, BrokerError> {
    let r = Req::get(format!("{BASE}{path}{}", sorted_query(q))).header("Authorization", format!("Bearer {}", ctx.need("token")?)).header("Accept", "application/json");
    json(ctx.http.as_ref(), &r)
}

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    Ok(parse_quotes(&get(ctx, "/markets/quotes", &[("symbols", syms.join(","))])?))
}

/// quotes.quote (one object or a list) {symbol, last, prevclose}.
pub fn parse_quotes(v: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for q in list(&v["quotes"]["quote"]) {
        let (Some(s), Some(last)) = (str_of(&q["symbol"]), num(&q["last"])) else { continue };
        let time = time_of(&q["trade_date"]);
        out.insert(s.to_uppercase(), Quote { price: last, previous_close: num(&q["prevclose"]).unwrap_or(last), time, ..Default::default() });
    }
    out
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    if interval.is_intraday() {
        let m = base_minutes(interval, &[1, 5, 15]);
        let start = ctx.now - if m == 1 { 10.0 } else { 40.0 } * 86400.0;
        let v = get(
            ctx,
            "/markets/timesales",
            &[("symbol", sym.into()), ("interval", format!("{m}min")), ("start", format!("{} 04:00", oc::day(start))), ("session_filter", "all".into())],
        )?;
        return Ok(parse_timesales(&v));
    }
    let start = ctx.now - 30.0 * 365.25 * 86400.0;
    Ok(parse_history(&get(ctx, "/markets/history", &[("symbol", sym.into()), ("interval", "daily".into()), ("start", oc::day(start))])?))
}

/// series.data[] {timestamp (s), open, high, low, close, volume}.
pub fn parse_timesales(v: &Value) -> Vec<Bar> {
    list(&v["series"]["data"])
        .into_iter()
        .filter_map(|d| {
            Some(Bar {
                time: num(&d["timestamp"])?,
                open: num(&d["open"])?,
                high: num(&d["high"])?,
                low: num(&d["low"])?,
                close: num(&d["close"])?,
                volume: num(&d["volume"]).unwrap_or(0.0),
            })
        })
        .collect()
}

/// history.day[] {date "YYYY-MM-DD", open, high, low, close, volume}: each bar at 00:00 New York of its day.
pub fn parse_history(v: &Value) -> Vec<Bar> {
    list(&v["history"]["day"])
        .into_iter()
        .filter_map(|d| {
            Some(Bar {
                time: ny_midnight(d["date"].as_str()?)?,
                open: num(&d["open"])?,
                high: num(&d["high"])?,
                low: num(&d["low"])?,
                close: num(&d["close"])?,
                volume: num(&d["volume"]).unwrap_or(0.0),
            })
        })
        .collect()
}

/// "YYYY-MM-DD" → 00:00 New York that day.
pub fn ny_midnight(s: &str) -> Option<f64> {
    use chrono::TimeZone;
    let d = chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()?;
    chrono_tz::America::New_York.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest().map(|x| x.timestamp() as f64)
}

pub fn option_chain(ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    let e = get(ctx, "/markets/options/expirations", &[("symbol", underlying.into()), ("includeAllRoots", "true".into())])?;
    let expiries = parse_expirations(&e);
    let target = pick_expiry(&expiries, expiry, ctx.now).ok_or_else(|| BrokerError::Bad(format!("Tradier lists no options for {underlying}")))?;
    let v = get(ctx, "/markets/options/chains", &[("symbol", underlying.into()), ("expiration", oc::day(target)), ("greeks", "true".into())])?;
    let spot = quotes(ctx, &[underlying.to_string()])?.get(&underlying.to_uppercase()).map(|q| q.price).unwrap_or(0.0);
    Ok(parse_chain(&v, chart_symbol, expiries, target, spot, rate, ctx.now))
}

/// expirations.date: a list of days, or one day as a string.
pub fn parse_expirations(v: &Value) -> Vec<f64> {
    let d = &v["expirations"]["date"];
    let days: Vec<&str> = match d {
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        Value::String(s) => vec![s.as_str()],
        _ => vec![],
    };
    let mut out: Vec<f64> = days.into_iter().filter_map(oc::parse_day).collect();
    out.sort_by(f64::total_cmp);
    out
}

/// options.option[] {symbol, strike, option_type, bid, ask, last, change, volume, open_interest, greeks.mid_iv}.
pub fn parse_chain(v: &Value, chart_symbol: &str, expiries: Vec<f64>, expiry: f64, spot: f64, rate: f64, now: f64) -> OptionChain {
    let (mut calls, mut puts) = (vec![], vec![]);
    for d in list(&v["options"]["option"]) {
        let (Some(id), Some(k), Some(t)) = (str_of(&d["symbol"]), num(&d["strike"]), d["option_type"].as_str()) else { continue };
        let right = if t == "call" { OptionRight::Call } else { OptionRight::Put };
        let g = &d["greeks"];
        let c = super::contract(
            id.to_string(),
            right,
            k,
            expiry,
            num(&d["bid"]),
            num(&d["ask"]),
            num(&d["last"]),
            num(&d["change"]),
            num(&d["volume"]),
            num(&d["open_interest"]),
            num(&g["mid_iv"]).or_else(|| num(&g["smv_vol"])),
        );
        if right == OptionRight::Call {
            calls.push(c)
        } else {
            puts.push(c)
        }
    }
    super::chain(chart_symbol, spot, expiries, expiry, calls, puts, "Tradier (real-time)", rate, now)
}

pub fn search(ctx: &Ctx, q: &str) -> Result<Vec<SearchHit>, BrokerError> {
    Ok(parse_lookup(&get(ctx, "/markets/lookup", &[("q", q.into())])?))
}

pub fn parse_lookup(v: &Value) -> Vec<SearchHit> {
    list(&v["securities"]["security"])
        .into_iter()
        .filter_map(|d| {
            Some(SearchHit {
                symbol: str_of(&d["symbol"])?.to_string(),
                name: d["description"].as_str().unwrap_or("").to_string(),
                exchange: d["exchange"].as_str().unwrap_or("Tradier").to_string(),
                kind: d["type"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}
