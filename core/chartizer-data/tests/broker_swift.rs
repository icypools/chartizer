//! The broker adapters against the Swift adapters' recorded behaviour (tests/fixtures/broker/
//! swift-recorded.json, written by BrokerRecordTests before the Swift logic moved here): the same canned answers
//! replayed through a fake transport must give the same requests (method, URL, headers with secrets hashed, body) and
//! the same parsed results. `BROKER_DIFF=1` prints every difference instead of the count.
//!
//! Zero differences. Tolerated only: Schwab's startDate / endDate within 5 s (Swift read the clock at request time),
//! and the deliberate changes in `CHANGED` (each must still differ, so a stale entry fails too).

use chartizer_core::option_chain::{OptionChain, OptionContract};
use chartizer_core::search::SearchHit;
use chartizer_core::{Bar, Interval};
use chartizer_data::broker::http::{Fake, Req, Transport};
use chartizer_data::broker::{self, BrokerError, BrokerId, Creds, Ctx, Tokens};
use chartizer_data::Quote;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// Deliberate changes since the recording: (start of the difference, why).
const CHANGED: &[(&str, &str)] = &[
    // No clock gate any more (owner: "don't hard code any times"): E*TRADE says itself when a sign-in has ended
    // (reconnect.rs), so a token from an earlier day is tried rather than refused up front.
    ("etrade.quotes.staleDay.", "the end of a sign-in comes from E*TRADE's answer, not the clock"),
    // The setup texts now describe the keep-alive and the Reconnect prompt.
    ("blurbs etrade.blurb:", "Reconnect prompt"),
    ("blurbs etrade.steps[3]:", "Reconnect prompt"),
    // One wording for every app since the Mac and iPhone take the page from the core.
    ("blurbs ibkr.blurb:", "this computer, not this Mac"),
    ("blurbs ibkr.steps[1]:", "names Windows' script too"),
    ("blurbs ibkr.steps[3]:", "keep-alive and Reconnect"),
    ("blurbs schwab.blurb:", "Reconnect prompt"),
    ("blurbs schwab.steps[3]:", "Reconnect prompt"),
    // Sub-day bars sit on the clock (owner 2026-12-16: "1h: 9:00, 10:00 not 10:30; 2/4/6/12h"): the hours made from
    // a broker's finer bars start at :00, not at the session's first bar.
    ("tradier.bars.1h.result[0][0]", "clock-aligned hours"),
    ("tradier.bars.4h.result[0][0]", "clock-aligned hours"),
    ("schwab.bars.4h.result[0][0]", "clock-aligned hours"),
    ("schwab.bars.4h.result[1][0]", "clock-aligned hours"),
    ("tastytrade.chain.requests:", "the legs and the underlying are asked for once, not twice"),
    ("tastytrade.chain.expiry.requests:", "the same"),
];

/// Drops the deliberate changes from `diffs`; an entry of `CHANGED` for this test that no longer differs is itself a
/// difference.
fn without_changes(diffs: Vec<String>, prefixes: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = diffs.iter().filter(|d| !CHANGED.iter().any(|(p, _)| d.starts_with(p))).cloned().collect();
    for (p, why) in CHANGED.iter().filter(|(p, _)| prefixes.iter().any(|x| p.starts_with(x))) {
        if !diffs.iter().any(|d| d.starts_with(p)) {
            out.push(format!("{p} is listed as changed ({why}) but matches the recording"));
        }
    }
    out
}

fn recording() -> Value {
    let p = format!("{}/tests/fixtures/broker/swift-recorded.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).expect("recording")).unwrap()
}

fn sha8(s: &str) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, s.as_bytes());
    format!("<h:{}>", d.as_ref()[..4].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// The recorder's masking (BrokerRecordTests.maskHeader / maskBody).
fn mask_header(k: &str, v: &str) -> String {
    if k.eq_ignore_ascii_case("authorization") {
        if let Some(rest) = v.strip_prefix("OAuth ") {
            let parts: Vec<String> = rest
                .split(',')
                .map(|p| match p.split_once('=') {
                    Some((k, _)) if ["oauth_nonce", "oauth_timestamp", "oauth_signature"].contains(&k) => format!("{k}=*"),
                    Some((k, _)) if ["realm", "oauth_signature_method", "oauth_version"].contains(&k) => p.to_string(),
                    Some((k, v)) => format!("{k}={}", sha8(v)),
                    None => p.to_string(),
                })
                .collect();
            return format!("OAuth {}", parts.join(","));
        }
        return match v.split_once(' ') {
            Some((a, b)) => format!("{a} {}", sha8(b)),
            None => sha8(v),
        };
    }
    if k.to_ascii_lowercase().starts_with("apca-api-") {
        return sha8(v);
    }
    v.to_string()
}

fn mask_body(s: &str) -> String {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) if ["refresh_token", "client_secret", "code", "access_token"].contains(&k) => format!("{k}={}", sha8(v)),
            _ => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn describe(r: &Req) -> Value {
    let mut h: Vec<(String, String)> = r.headers.iter().map(|(k, v)| (k.clone(), mask_header(k, v))).collect();
    h.sort();
    let mut o = json!({"method": r.method, "url": r.url, "headers": h.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()});
    if let Some(b) = &r.body {
        o["body"] = json!(mask_body(b));
    }
    o
}

fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        json!(if x.is_nan() { "nan".to_string() } else if x > 0.0 { "inf".to_string() } else { "-inf".to_string() })
    }
}

fn enc_quotes(q: &HashMap<String, Quote>) -> Value {
    Value::Object(q.iter().map(|(k, v)| (k.clone(), json!({"price": v.price, "previousClose": v.previous_close, "ext": v.ext, "extLabel": v.ext_label}))).collect())
}
fn enc_bars(b: &[Bar]) -> Value {
    json!(b.iter().map(|x| json!([num(x.time), num(x.open), num(x.high), num(x.low), num(x.close), num(x.volume)])).collect::<Vec<_>>())
}
fn opt(x: Option<f64>) -> Value {
    x.map(num).unwrap_or(Value::Null)
}
fn enc_contract(c: &OptionContract) -> Value {
    json!({"id": c.id, "right": c.right.code(), "strike": c.strike, "expiry": c.expiry, "bid": opt(c.bid), "ask": opt(c.ask),
           "last": opt(c.last), "change": opt(c.change), "volume": c.volume, "openInterest": c.open_interest, "sourceIV": opt(c.source_iv)})
}
fn enc_chain(c: &OptionChain) -> Value {
    json!({"symbol": c.symbol, "underlying": c.underlying, "expiries": c.expiries, "expiry": c.expiry,
           "calls": c.calls.iter().map(enc_contract).collect::<Vec<_>>(), "puts": c.puts.iter().map(enc_contract).collect::<Vec<_>>(),
           "source": c.source, "rate": c.rate, "multiplier": c.multiplier})
}
fn enc_hits(h: &[SearchHit]) -> Value {
    json!(h.iter().map(|x| json!([x.symbol, x.name, x.exchange, x.kind])).collect::<Vec<_>>())
}

fn err_text(e: &BrokerError) -> String {
    match e {
        BrokerError::Auth(s) => format!("auth: {s}"),
        BrokerError::Http(c, s) => format!("http {c}: {s}"),
        BrokerError::Bad(s) => format!("bad: {s}"),
        BrokerError::Unsupported => "unsupported".into(),
        BrokerError::NotConnected => "notConnected".into(),
        BrokerError::Network(s) => format!("other: {s}"),
    }
}

/// One recorded case through the Rust adapters.
fn run(c: &Value, tokens: &Arc<Tokens>) -> Value {
    let mut fake = Fake::new();
    for r in c["routes"].as_array().unwrap() {
        fake = fake.on(r[0].as_str().unwrap(), r[1].as_u64().unwrap() as u16, r[2].as_str().unwrap());
    }
    let fake = Arc::new(fake);
    let http: Arc<dyn Transport> = fake.clone();
    let mut creds = Creds::default();
    for (k, v) in c["creds"].as_object().unwrap() {
        creds.set(k, v.as_str().unwrap());
    }
    let b = BrokerId::from_id(c["broker"].as_str().unwrap()).unwrap();
    // One set of in-memory values across the cases, as the Swift run had: IBKR's once-a-minute keep-alive carries over;
    // access tokens and conids were forgotten before each case.
    for p in ["schwab:", "tastytrade:", "ibkr:conid:", "etrade:"] {
        tokens.clear_prefix(p);
    }
    let ctx = Ctx { http, creds, tokens: tokens.clone(), now: c["now"].as_f64().unwrap() };
    let a = &c["args"];
    let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
    let res: Result<Value, BrokerError> = match c["call"].as_str().unwrap() {
        "quotes" => {
            let syms: Vec<String> = a["symbols"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            broker::quotes(b, &ctx, &syms).map(|q| enc_quotes(&q))
        }
        "bars" => {
            let i = Interval::from_name(&s("interval")).unwrap();
            broker::bars(b, &ctx, &s("symbol"), i).map(|x| enc_bars(&broker::as_chart_bars(b, x, i)))
        }
        "chain" => broker::option_chain(b, &ctx, &s("underlying"), &s("chartSymbol"), a["expiry"].as_f64(), a["rate"].as_f64().unwrap())
            .map(|x| enc_chain(&x)),
        _ => broker::search(b, &ctx, &s("query")).map(|x| enc_hits(&x)),
    };
    let mut o = Map::new();
    match res {
        Ok(v) => {
            o.insert("result".into(), v);
        }
        Err(e) => {
            o.insert("error".into(), json!(err_text(&e)));
        }
    }
    o.insert("requests".into(), json!(fake.requests().iter().map(describe).collect::<Vec<_>>()));
    Value::Object(o)
}

/// Numbers equal as f64; everything else structurally.
fn diff(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => {}
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                diff(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), p, q, out);
            }
        }
        _ if a == b => {}
        (Value::String(x), Value::String(y)) if same_but_clock(x, y) => {}
        _ => out.push(format!("{path}: swift {} | rust {}", short(a), short(b))),
    }
}

/// Schwab's startDate / endDate were read from the clock at request time in Swift (milliseconds), the core takes the
/// call's time: equal within 5 s.
fn same_but_clock(a: &str, b: &str) -> bool {
    let (Some((pa, qa)), Some((pb, qb))) = (a.split_once('?'), b.split_once('?')) else { return false };
    if pa != pb {
        return false;
    }
    let (xa, xb): (Vec<&str>, Vec<&str>) = (qa.split('&').collect(), qb.split('&').collect());
    xa.len() == xb.len()
        && xa.iter().zip(&xb).all(|(p, q)| {
            p == q
                || match (p.split_once('='), q.split_once('=')) {
                    (Some((k1, v1)), Some((k2, v2))) if k1 == k2 && (k1 == "startDate" || k1 == "endDate") => {
                        matches!((v1.parse::<i64>(), v2.parse::<i64>()), (Ok(m), Ok(n)) if (m - n).abs() <= 5000)
                    }
                    _ => false,
                }
        })
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 300 { format!("{}…", &s[..300]) } else { s }
}

#[test]
fn adapters_match_the_recorded_swift_behaviour() {
    let rec = recording();
    let mut diffs = vec![];
    let tokens = Arc::new(Tokens::default());
    for c in rec["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let got = run(c, &tokens);
        let want = json!({"result": c.get("result").cloned().unwrap_or(Value::Null), "error": c.get("error").cloned().unwrap_or(Value::Null),
                          "requests": c["requests"]});
        let got = json!({"result": got.get("result").cloned().unwrap_or(Value::Null), "error": got.get("error").cloned().unwrap_or(Value::Null),
                         "requests": got["requests"]});
        diff(name, &want, &got, &mut diffs);
    }
    if std::env::var("BROKER_DIFF").is_ok() {
        for d in &diffs {
            println!("{d}");
        }
    }
    assert!(rec["cases"].as_array().unwrap().len() == 53, "the recording has every case");
    let diffs = without_changes(diffs, &["etrade.", "schwab.", "tastytrade.", "ibkr.", "tradier.", "alpaca."]);
    assert!(diffs.is_empty(), "{} differences from the Swift adapters; first: {:?}", diffs.len(), diffs.iter().take(10).collect::<Vec<_>>());
}

/// The answers that need no network: URLComponents' query encoding, OAuth 1 headers with a fixed nonce and time,
/// DXLink compact candles, broker symbols, IBKR's numbers and history requests, tastytrade's symbol types.
#[test]
fn pure_answers_match_the_recorded_swift_ones() {
    use chartizer_data::broker::oauth::{query_string, OAuth1};
    use chartizer_data::broker::{ibkr, tastytrade};
    let rec = recording();
    let p = &rec["pure"];
    let mut diffs = vec![];
    for q in p["queryItems"].as_array().unwrap() {
        let s = q[0].as_str().unwrap();
        let got = query_string(&[(s, s)]);
        diff(&format!("queryItems {s:?}"), &q[1], &json!(got.trim_start_matches('?')), &mut diffs);
    }
    for o in p["oauth"].as_array().unwrap() {
        let token = o["token"].as_str();
        let extra: Vec<(String, String)> = o["extra"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect();
        let extra: Vec<(&str, &str)> = extra.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let a = OAuth1 { consumer_key: "fake ck", consumer_secret: "fake&cs", token, token_secret: token.map(|_| "s~e*c") };
        let h = a.header("GET", o["url"].as_str().unwrap(), &extra, o["nonce"].as_str().unwrap(), o["timestamp"].as_i64().unwrap());
        diff(&format!("oauth {} {token:?}", o["url"]), &o["header"], &json!(h), &mut diffs);
    }
    // Since the recording, a NaN DXLink volume is 0 on every platform.
    let mut dx = p["dxlink"].clone();
    for row in dx.as_array_mut().unwrap() {
        if row[5] == "nan" {
            row[5] = json!(0.0);
        }
    }
    diff("dxlink", &dx, &enc_bars(&tastytrade::dxlink::parse_compact(&json!(serde_json::from_str::<Value>(
        &std::fs::read_to_string(format!("{}/tests/fixtures/broker/dxlink_feed.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()["data"]))), &mut diffs);
    let now = chartizer_core::futures::Now::new(rec["recordedAt"].as_f64().unwrap(), chrono_tz::America::New_York);
    for (s, m) in p["brokerSymbol"].as_object().unwrap() {
        for (b, want) in m.as_object().unwrap() {
            let got = broker::broker_symbol(s, BrokerId::from_id(b).unwrap(), now);
            diff(&format!("brokerSymbol {s} {b}"), want, &json!(got), &mut diffs);
        }
    }
    for x in p["ibkrNum"].as_array().unwrap() {
        diff(&format!("ibkrNum {}", x[0]), &x[1], &opt(ibkr::field(&x[0])), &mut diffs);
    }
    for x in p["ibkrHistory"].as_array().unwrap() {
        let i = Interval::from_name(x[0].as_str().unwrap()).unwrap();
        let (bar, period) = ibkr::history_request(i);
        diff(&format!("ibkrHistory {}", x[0]), &json!([x[1], x[2]]), &json!([bar, period]), &mut diffs);
    }
    for x in p["tastyType"].as_array().unwrap() {
        diff(&format!("tastyType {}", x[0]), &x[1], &json!(tastytrade::symbol_type(x[0].as_str().unwrap())), &mut diffs);
    }
    for (b, t) in p["blurbs"].as_object().unwrap() {
        let id = BrokerId::from_id(b).unwrap();
        let caps: Vec<&str> = id.capabilities().iter().map(|c| c.id()).collect();
        let got = json!({"title": id.title(), "blurb": id.blurb(), "steps": id.setup_steps(), "url": id.setup_url(), "caps": caps});
        diff(&format!("blurbs {b}"), t, &got, &mut diffs);
    }
    let diffs = without_changes(diffs, &["blurbs "]);
    for d in &diffs {
        println!("{d}");
    }
    assert!(diffs.is_empty(), "{} differences from Swift: {:?}", diffs.len(), diffs.iter().take(10).collect::<Vec<_>>());
}
