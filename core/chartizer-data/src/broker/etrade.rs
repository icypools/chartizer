//! E*TRADE (Morgan Stanley) market data, read-only: quotes, option chains with greeks, symbol lookup.
//!
//! OAuth 1.0a with the person's own consumer key and secret. Sign-in: a request token, E*TRADE's authorize page in
//! the system browser (the person signs in there and gets a short verifier code), the code pasted back, exchanged for
//! an access token. E*TRADE's documented rules (developer docs, authorization/renew_access_token and get_access_token):
//! the token is inactivated after two hours without a request, which `renew_access_token` undoes, and it ends at
//! midnight US Eastern, after which only a new sign-in works. Here the token is renewed after 90 idle minutes (on use,
//! and by the hub's keep-alive while the app runs, `broker::tick`), and once more on a refused request; an ended
//! sign-in is known from E*TRADE's own answer (401 / oauth_problem=token_expired…), never from the clock.
//! callback "oob": E*TRADE shows the code to paste (a callback address works only once E*TRADE's customer service has
//! tied it to the consumer key, and `oauth_callback` must still say "oob"). No candle history: charts stay on Yahoo.
//! Untested with a live account: written against E*TRADE's API reference and recorded responses (dummy values).

use super::http::{json, text, Req, Transport};
use super::oauth::{encode, form_get, new_nonce, OAuth1};
use super::{list, num, pick_expiry, str_of, time_of, BrokerError, Ctx, Tokens};
use crate::Quote;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::OptionRight;
use chartizer_core::search::SearchHit;
use chrono::{Datelike, TimeZone};
use chrono_tz::America::New_York;
use serde_json::Value;
use std::collections::HashMap;

pub fn base(sandbox: bool) -> &'static str {
    if sandbox { "https://apisb.etrade.com" } else { "https://api.etrade.com" }
}

/// E*TRADE's day, "2026-12-14" in New York: tokens end at midnight there.
pub fn et_day(t: f64) -> String {
    New_York.timestamp_opt(t as i64, 0).single().map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// The next midnight in New York.
pub fn next_midnight_et(t: f64) -> f64 {
    let Some(d) = New_York.timestamp_opt(t as i64, 0).single() else { return t + 86400.0 };
    let next = d.date_naive().succ_opt().unwrap_or(d.date_naive());
    New_York.from_local_datetime(&next.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|x| x.timestamp() as f64).unwrap_or(t + 86400.0)
}

fn last_use_key(token: &str) -> String {
    // Keyed by a hash so the token itself isn't a map key anyone could print.
    let h = ring::digest::digest(&ring::digest::SHA256, token.as_bytes());
    format!("etrade:lastUse:{}", h.as_ref().iter().take(8).map(|b| format!("{b:02x}")).collect::<String>())
}

/// Notes a use of the access token (it needs renewing after 90 idle minutes).
pub fn note_use(tokens: &Tokens, token: &str, now: f64) {
    tokens.set(&last_use_key(token), &(now as i64).to_string(), 86400.0, now);
}

/// Set by a market request when the credential's "lastUse" should be saved again (more than 5 minutes old, as the
/// Mac saves it): the shell stores the credential with this value (`swift_broker`'s "saveLastUse").
pub const SAVE_LAST_USE: &str = "etrade:saveLastUse";

fn signed(ctx: &Ctx, path: &str, query: &[(&str, String)]) -> Result<Req, BrokerError> {
    let mut q: Vec<(&str, String)> = query.to_vec();
    q.sort();
    let qs = q.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&");
    let url = format!("{}{path}{}", base(ctx.creds.get("sandbox") == Some("1")), if qs.is_empty() { String::new() } else { format!("?{qs}") });
    let o = OAuth1 {
        consumer_key: ctx.need("consumerKey")?,
        consumer_secret: ctx.need("consumerSecret")?,
        token: Some(ctx.need("token")?),
        token_secret: ctx.creds.get("tokenSecret"),
    };
    let auth = o.header("GET", &url, &[], &new_nonce(), ctx.now as i64);
    Ok(Req::get(url).header("Authorization", auth).header("Accept", "application/json"))
}

/// Renewed after this long without a request (E*TRADE inactivates the token after two hours).
pub const RENEW_IDLE: f64 = 90.0 * 60.0;

/// The token's last use: the credential's (saved by the shell, as the Mac keeps it in the Keychain) or a later one
/// noted in memory (0 when none).
pub fn last_use(ctx: &Ctx) -> f64 {
    let Some(token) = ctx.creds.get("token") else { return 0.0 };
    let saved = ctx.creds.get("lastUse").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let noted = ctx.tokens.get(&last_use_key(token), ctx.now).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    saved.max(noted)
}

/// Due for a renewal: no request for `RENEW_IDLE` (the hub's keep-alive and every market request ask this).
pub fn renew_due(last_use: f64, now: f64) -> bool {
    now - last_use >= RENEW_IDLE
}

/// Notes a use now, and asks the shell to save it in the credential when the saved one is over 5 minutes old.
fn used(ctx: &Ctx, last: f64) {
    if ctx.now - last > 5.0 * 60.0 {
        if let Some(token) = ctx.creds.get("token") {
            note_use(&ctx.tokens, token, ctx.now);
            ctx.tokens.set(SAVE_LAST_USE, &(ctx.now as i64).to_string(), 60.0, ctx.now);
        }
    }
}

/// `renew_access_token`: reactivates a token idle for two hours or more (E*TRADE answers "Access Token has been
/// renewed"); a token that has ended (midnight Eastern, revoked) is refused, which is how the end is known.
pub fn renew(ctx: &Ctx) -> Result<(), BrokerError> {
    text(ctx.http.as_ref(), &signed(ctx, "/oauth/renew_access_token", &[])?)?;
    used(ctx, 0.0);
    Ok(())
}

/// A market request: renews a token idle for 90 minutes or more first, notes the use, and on a refused answer renews
/// once and asks again (an inactivated token); a refused renewal is the end of the sign-in (`BrokerError::Auth`).
fn get(ctx: &Ctx, path: &str, query: &[(&str, String)]) -> Result<Value, BrokerError> {
    ctx.need("token")?;
    let last = last_use(ctx);
    let mut renewed = false;
    if renew_due(last, ctx.now) {
        renew(ctx)?;
        renewed = true;
    }
    used(ctx, last);
    match json(ctx.http.as_ref(), &signed(ctx, path, query)?) {
        Err(BrokerError::Auth(_)) if !renewed => {
            renew(ctx)?;
            json(ctx.http.as_ref(), &signed(ctx, path, query)?)
        }
        r => r,
    }
}

// MARK: Sign-in

/// Step 1: a request token and secret (callback "oob": E*TRADE shows the person a code to paste).
pub fn request_token(http: &dyn Transport, ck: &str, cs: &str, sandbox: bool, now: f64) -> Result<(String, String), BrokerError> {
    let url = format!("{}/oauth/request_token", base(sandbox));
    let o = OAuth1 { consumer_key: ck, consumer_secret: cs, token: None, token_secret: None };
    let r = Req::get(&url).header("Authorization", o.header("GET", &url, &[("oauth_callback", "oob")], &new_nonce(), now as i64));
    // A refused key is the usual 401 sign-in error, as on the Mac.
    let body = text(http, &r)?;
    match (form_get(&body, "oauth_token"), form_get(&body, "oauth_token_secret")) {
        (Some(t), Some(s)) => Ok((t, s)),
        _ => Err(BrokerError::Auth("E*TRADE didn't accept the consumer key and secret".into())),
    }
}

/// The page where the person approves the request token (opened in the system browser). Both values are
/// percent-encoded as RFC 3986 says (`oauth::encode`): a "+" in a request token goes as "%2B", which a server can't read
/// as a space (URLComponents, the Mac's encoding before, leaves "+", "/", "?" and the like as they are).
pub fn authorize_url(ck: &str, request_token: &str) -> String {
    use super::oauth::encode;
    format!("https://us.etrade.com/e/t/etws/authorize?key={}&token={}", encode(ck), encode(request_token))
}

/// Step 2: the verifier code → an access token and secret for today.
#[allow(clippy::too_many_arguments)]
pub fn access_token(http: &dyn Transport, ck: &str, cs: &str, sandbox: bool, rt: &str, rs: &str, verifier: &str, now: f64) -> Result<(String, String), BrokerError> {
    let url = format!("{}/oauth/access_token", base(sandbox));
    let o = OAuth1 { consumer_key: ck, consumer_secret: cs, token: Some(rt), token_secret: Some(rs) };
    let r = Req::get(&url).header("Authorization", o.header("GET", &url, &[("oauth_verifier", verifier)], &new_nonce(), now as i64));
    let refused = || BrokerError::Auth("E*TRADE didn't accept that code; codes work once, within a few minutes".into());
    let body = text(http, &r)?;
    match (form_get(&body, "oauth_token"), form_get(&body, "oauth_token_secret")) {
        (Some(t), Some(s)) => Ok((t, s)),
        _ => Err(refused()),
    }
}

// MARK: Quotes

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let mut out = HashMap::new();
    // Up to 50 symbols a request (with overrideSymbolCount).
    for chunk in syms.chunks(50) {
        let path = format!("/v1/market/quote/{}.json", chunk.iter().map(|s| encode(s)).collect::<Vec<_>>().join(","));
        let v = get(ctx, &path, &[("detailFlag", "ALL".into()), ("overrideSymbolCount", "true".into())])?;
        for (k, q) in parse_quotes(&v, ctx.now) {
            out.entry(k).or_insert(q);
        }
    }
    Ok(out)
}

/// QuoteResponse.QuoteData[]: Product.symbol, All.lastTrade / previousClose.
/// With the after-hours price when E*TRADE flags the quote as extended hours ("pre", "post" or "night": `ext_session`).
pub fn parse_quotes(v: &Value, _now: f64) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for d in list(&v["QuoteResponse"]["QuoteData"]) {
        let all = &d["All"];
        let (Some(sym), Some(last)) = (str_of(&d["Product"]["symbol"]), num(&all["lastTrade"])) else { continue };
        if last <= 0.0 {
            continue;
        }
        let status = d["quoteStatus"].as_str().unwrap_or("");
        // The day's change against the last close: E*TRADE's own (lastTrade - changeClose) when it gives one, since
        // its previousClose can already be today's close after hours (the row then read +0.00%).
        let prev = match num(&all["changeClose"]).filter(|c| c.is_finite() && *c != 0.0 && *c < last) {
            Some(c) => last - c,
            None => num(&all["previousClose"]).unwrap_or(last),
        };
        let mut q = Quote { price: last, previous_close: prev, ..Default::default() };
        // When the price traded. The answer's own time (dateTimeUTC: when it was quoted) stands in only while the
        // market it is from is trading; once E*TRADE says closed it would make an old price look new for ever.
        let live = matches!(status, "REALTIME" | "INDICATIVE_REALTIME" | "EH_REALTIME" | "EH_BEFORE_OPEN");
        // (In extended hours it is no regular trade's time either.)
        let regular = matches!(status, "REALTIME" | "INDICATIVE_REALTIME");
        q.time = time_of(&all["timeOfLastTrade"]).or_else(|| time_of(&d["dateTimeUTC"]).filter(|_| regular));
        // The extended-hours quote: "ehQuote" in E*TRADE's reference (inside All), "ExtendedHourQuoteDetail" in its
        // model's name; both are read.
        let eh = [&all["ehQuote"], &all["ExtendedHourQuoteDetail"]].into_iter().find(|x| x.is_object());
        let ah = d["ahFlag"].as_str() == Some("true") || d["ahFlag"].as_bool() == Some(true) || matches!(status, "EH_REALTIME" | "EH_BEFORE_OPEN");
        if let Some(eh) = eh.filter(|_| ah) {
            if let Some(ext) = num(&eh["lastPrice"]).filter(|x| *x > 0.0) {
                q.ext = Some(ext);
                // Overnight too it can't stand in: the price may be from before 8 PM.
                q.ext_time = time_of(&eh["timeOfLastTrade"]).or_else(|| time_of(&d["dateTimeUTC"]).filter(|t| live && !chartizer_core::symbols::in_us_overnight(*t)));
                q.ext_label = ext_session(status, q.time, q.ext_time);
            }
        }
        q.session = match status {
            "REALTIME" | "DELAYED" | "INDICATIVE_REALTIME" => Some("regular"),
            "EH_BEFORE_OPEN" => Some("pre"),
            "EH_REALTIME" if q.ext_label == Some("night") => Some("overnight"),
            "EH_REALTIME" => q.ext_label.or(Some("post")),
            "CLOSING" | "EH_CLOSED" => Some("closed"),
            _ => None,
        };
        out.insert(sym.to_uppercase(), q);
    }
    out
}

/// Pre- or post-market for E*TRADE's extended-hours trade, from what the quote says: its quoteStatus
/// (EH_BEFORE_OPEN: before the open), else the trades' own times: on the regular trade's day it is after the close,
/// on a later day before the next open. In the overnight session (8 PM to 4 AM) it is "night": E*TRADE carries those
/// trades as extended hours too, and they read "post" beside Yahoo's "night".
fn ext_session(status: &str, regular: Option<f64>, ext: Option<f64>) -> Option<&'static str> {
    if status == "EH_BEFORE_OPEN" {
        return Some("pre");
    }
    match (regular, ext) {
        (Some(r), Some(e)) => Some(crate::ext_label_at(e, r)),
        // Without its time, a price quoted overnight is from after the close.
        _ => (status == "EH_REALTIME").then_some("post"),
    }
}

// MARK: Options

pub fn option_chain(ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    let ex = get(ctx, "/v1/market/optionexpiredate.json", &[("symbol", underlying.into()), ("expiryType", "ALL".into())])?;
    let expiries = parse_expiries(&ex);
    let target = pick_expiry(&expiries, expiry, ctx.now).ok_or_else(|| BrokerError::Bad(format!("E*TRADE lists no options for {underlying}")))?;
    let ny = New_York.timestamp_opt(target as i64, 0).single().ok_or_else(|| BrokerError::Bad("bad expiry".into()))?;
    let v = get(
        ctx,
        "/v1/market/optionchains.json",
        &[
            ("symbol", underlying.into()),
            ("expiryYear", ny.year().to_string()),
            ("expiryMonth", ny.month().to_string()),
            ("expiryDay", ny.day().to_string()),
            ("includeWeekly", "true".into()),
            ("chainType", "CALLPUT".into()),
            ("priceType", "ALL".into()),
            ("optionCategory", "STANDARD".into()),
        ],
    )?;
    let spot = quotes(ctx, &[underlying.to_string()])?.get(&underlying.to_uppercase()).map(|q| q.price);
    Ok(parse_chain(&v, chart_symbol, expiries, target, spot, rate, ctx.now))
}

/// OptionExpireDateResponse.ExpirationDate[] {year, month, day} → 16:00 New York on each day, sorted.
pub fn parse_expiries(v: &Value) -> Vec<f64> {
    let mut out: Vec<f64> = list(&v["OptionExpireDateResponse"]["ExpirationDate"])
        .into_iter()
        .filter_map(|d| {
            let (y, m, dd) = (num(&d["year"])?, num(&d["month"])?, num(&d["day"])?);
            oc::parse_day(&format!("{:04}-{:02}-{:02}", y as i64, m as i64, dd as i64))
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// OptionChainResponse.OptionPair[] {Call, Put}: bid, ask, last, volume, open interest, strike, OSI key and greeks
/// (E*TRADE's iv is a fraction).
pub fn parse_chain(v: &Value, chart_symbol: &str, expiries: Vec<f64>, expiry: f64, spot: Option<f64>, rate: f64, now: f64) -> OptionChain {
    let r = &v["OptionChainResponse"];
    let contract = |d: &Value, right: OptionRight| -> Option<oc::OptionContract> {
        let k = num(&d["strikePrice"])?;
        let id = str_of(&d["osiKey"]).map(|s| s.replace(' ', "")).or_else(|| str_of(&d["symbol"]).map(String::from)).unwrap_or_else(|| format!("{k}{}", right.code()));
        Some(super::contract(
            id,
            right,
            k,
            expiry,
            num(&d["bid"]),
            num(&d["ask"]),
            num(&d["lastPrice"]),
            num(&d["netChange"]),
            num(&d["volume"]),
            num(&d["openInterest"]),
            num(&d["OptionGreeks"]["iv"]).filter(|x| *x > 0.0),
        ))
    };
    let (mut calls, mut puts) = (vec![], vec![]);
    for p in list(&r["OptionPair"]) {
        if let Some(c) = contract(&p["Call"], OptionRight::Call).filter(|_| p["Call"].is_object()) {
            calls.push(c);
        }
        if let Some(c) = contract(&p["Put"], OptionRight::Put).filter(|_| p["Put"].is_object()) {
            puts.push(c);
        }
    }
    let real_time = r["quoteType"].as_str().map(|s| s.eq_ignore_ascii_case("REALTIME")).unwrap_or(false);
    let source = if real_time { "E*TRADE (real-time)" } else { "E*TRADE (delayed)" };
    super::chain(chart_symbol, spot.or_else(|| num(&r["nearPrice"])).unwrap_or(0.0), expiries, expiry, calls, puts, source, rate, now)
}

// MARK: Lookup

pub fn search(ctx: &Ctx, q: &str) -> Result<Vec<SearchHit>, BrokerError> {
    Ok(parse_lookup(&get(ctx, &format!("/v1/market/lookup/{}.json", encode(q)), &[])?))
}

pub fn parse_lookup(v: &Value) -> Vec<SearchHit> {
    list(&v["LookupResponse"]["Data"])
        .into_iter()
        .filter_map(|d| {
            Some(SearchHit {
                symbol: str_of(&d["symbol"])?.to_string(),
                name: d["description"].as_str().unwrap_or("").to_string(),
                exchange: "E*TRADE".into(),
                kind: d["type"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect()
}
