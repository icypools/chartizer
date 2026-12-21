//! Symbol search for the Swift apps (Store.swift `searchSymbols`, `ExchangeName`, `instrumentKind`, `builtInName`):
//! Swift fetches (Yahoo's chart and search answers, the crypto directory) and names the watchlist symbols from its
//! caches; the matching, the parsing and the order of the results are the core's (chartizer_core::search).

use crate::swift_call::{num, st, zone, R};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_core::futures::Now;
use chartizer_core::search::{self as sr, SearchHit};
use chartizer_core::swift_json;
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "exchangeName" => now(v).map(|n| json!({ "r": sr::exchange_name(st(&v["symbol"]), v["code"].as_str(), v["display"].as_str(), n) })),
        "instrumentKind" => now(v).map(|n| json!({ "r": sr::instrument_kind(st(&v["s"]), n) })),
        "builtInName" => Ok(json!({ "r": sr::built_in_name(st(&v["s"])) })),
        "searchMatches" => search_matches(v),
        "searchLocal" => Ok(json!({ "r": hits_json(&sr::local(hits(&v["builtin"]), hits(&v["watchlist"]))) })),
        "searchAssemble" => search_assemble(v),
        "searchPick" => {
            let syms: Vec<&str> = v["symbols"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            Ok(json!({ "r": chartizer_core::search::pick_after_update(v["moved"].as_str(), &syms) }))
        }
        _ => return None,
    })
}

fn now(v: &Value) -> Result<Now, String> {
    Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?))
}

fn hit_json(h: &SearchHit) -> Value {
    json!({ "symbol": h.symbol, "name": h.name, "exchange": h.exchange, "kind": h.kind })
}

fn hits_json(h: &[SearchHit]) -> Value {
    Value::Array(h.iter().map(hit_json).collect())
}

fn hits(v: &Value) -> Vec<SearchHit> {
    let s = |h: &Value, k: &str| st(&h[k]).to_string();
    v.as_array().into_iter().flatten().map(|h| SearchHit { symbol: s(h, "symbol"), name: s(h, "name"), exchange: s(h, "exchange"), kind: s(h, "kind") }).collect()
}

/// Bytes Swift fetched (base64) read as `JSONSerialization` reads them; None for no answer or one that doesn't parse.
fn body(v: &Value) -> Option<Value> {
    let bytes = B64.decode(v.as_str()?).ok()?;
    swift_json::parse_serialization(std::str::from_utf8(&bytes).ok()?)
}

fn search_matches(v: &Value) -> R {
    let n = now(v)?;
    let wl: Vec<String> = v["watchlist"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    let m = sr::matches(st(&v["q"]), &wl, n);
    Ok(json!({ "builtin": hits_json(&m.builtin), "watchlist": hits_json(&m.watchlist), "continuous": m.continuous }))
}

fn search_assemble(v: &Value) -> R {
    let n = now(v)?;
    if sr::trim_spaces(st(&v["q"])).is_empty() {
        return Ok(json!({ "r": [] }));
    }
    let c = &v["continuous"];
    let cont = body(&c["body"]).and_then(|b| sr::continuous_hit(st(&c["symbol"]), &b, n));
    let crypto = v["crypto"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| sr::crypto_hit(st(&p["symbol"]), st(&p["base"]), st(&p["quote"]), p["perp"].as_bool().unwrap_or(false), st(&p["title"])))
        .collect();
    let yahoo = body(&v["yahoo"]).and_then(|b| sr::yahoo_hits(&b, n)).unwrap_or_default();
    let fred = hits(&v["fred"]);
    Ok(json!({ "r": hits_json(&sr::assemble(hits(&v["builtin"]), cont, hits(&v["watchlist"]), crypto, fred, yahoo, st(&v["q"]))) }))
}
