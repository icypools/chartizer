//! The Mac and iOS apps' crypto exchanges on chartizer-data: the market lists (downloaded a day at a time,
//! cached in Platform.cacheDir), routing a symbol to an exchange, the Feed menu's markets, search hits and perpetual
//! stats (bars and quotes go through the router, swift_data.rs `routeBars` / `routeQuotes`). Swift keeps the feed
//! choices (prefs.json) and hands Rust the market a symbol is set to; CryptoVenues.swift wraps these calls. The
//! websockets stay URLSession's (CryptoStream.swift); their subscribe messages and trades are the core's (stream.rs).

use crate::swift_call::{hex, st, R};
use chartizer_core::crypto::{Directory, Pair, Venue};
use chartizer_data::crypto;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "cryptoLoaded" => Ok(json!({ "loaded": cached().is_loaded() })),
        // The lists, downloaded when there are none (or, with "wait", when they're a day old); "changed" when new
        // lists arrived.
        "cryptoEnsure" => {
            let before = crypto::directory_cached();
            if before.as_ref().map(|d| d.is_loaded()).unwrap_or(false) && v["wait"].as_bool() != Some(true) {
                return Some(Ok(json!({ "changed": false })));
            }
            let after = crypto::directory();
            let changed = !before.map(|b| Arc::ptr_eq(&b, &after)).unwrap_or(false) && after.is_loaded();
            Ok(json!({ "changed": changed }))
        }
        "cryptoResolve" => Ok(json!({ "pair": cached().resolve(st(&v["raw"])).as_ref().map(pair_json) })),
        "cryptoFeeds" => Ok(json!({ "pairs": cached().feeds(st(&v["raw"])).iter().map(pair_json).collect::<Vec<_>>() })),
        "cryptoSearch" => Ok(json!({ "pairs": cached().search(st(&v["query"])).iter().map(pair_json).collect::<Vec<_>>() })),
        "cryptoPerpStats" => Ok(match pair_of(&v["pair"]).and_then(|p| crypto::market_perp_stats(&p)) {
            Some(s) => {
                let h = |k: &str| s.get(k).and_then(Value::as_f64).map(hex);
                json!({ "stats": { "funding_rate": h("funding_rate"), "funding_period": s["funding_period"], "open_interest_usd": h("open_interest_usd"), "mark": h("mark") } })
            }
            None => json!({}),
        }),
        "tickGuard" => {
            let num = |x: &Value| crate::swift_call::num(x).ok();
            let mut held: Vec<f64> = v["held"].as_array().into_iter().flatten().filter_map(num).collect();
            let p = num(&v["p"]).unwrap_or(f64::NAN);
            let (ok, out) = chartizer_data::stream::tick_guard(p, num(&v["ref"]), v["crypto"].as_bool().unwrap_or(false), &mut held);
            Ok(json!({ "ok": ok, "out": out, "held": held.iter().map(|x| hex(*x)).collect::<Vec<_>>() }))
        }
        // Which quotes are due (pace.rs): `{"symbols","active"}` → `{"due": [...], "nextMs": ms until the next is due, or
        // null for none}`; the ones returned count as asked.
        "paceDue" => {
            let syms: Vec<String> = v["symbols"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let charts: Vec<String> = v["charts"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
            let (due, next) = chartizer_data::pace::due_with(&syms, &charts, v["active"].as_bool().unwrap_or(true), now, &chartizer_data::broker::quoted_by_broker);
            let ms = next.is_finite().then(|| ((next - now).max(0.0) * 1000.0).ceil() as u64);
            Ok(json!({ "due": due, "nextMs": ms }))
        }
        // Whether bars loaded `age` seconds ago are still what a new load would bring (pace.rs `bars_final`).
        "barsFinal" => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            Ok(json!({ "final": chartizer_data::pace::bars_final(st(&v["symbol"]), v["age"].as_f64().unwrap_or(f64::MAX), now) }))
        }
        // Seconds until a chart's bars are loaded again ({symbol, interval, age: seconds since the last load}): 0 due,
        // null not at all (pace.rs `bars_due`).
        "barsDue" => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let iv = chartizer_core::Interval::from_name(st(&v["interval"]));
            Ok(json!({ "in": iv.and_then(|i| chartizer_data::pace::bars_due(st(&v["symbol"]), i, v["age"].as_f64().unwrap_or(0.0), now)) }))
        }
        // The websockets stay URLSession's; their messages are built and read here.
        "streamSubscribe" => {
            let venue = Venue::from_code(st(&v["venue"]))?;
            let ids: Vec<String> = v["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
            let mut next = v["nextID"].as_u64().unwrap_or(1);
            let msgs = chartizer_data::stream::subscribe_messages(venue, &ids, v["on"].as_bool().unwrap_or(true), &mut next);
            Ok(json!({ "messages": msgs, "nextID": next }))
        }
        // `{"trades": [[market id, price, size, time | null]]}` (numbers as bit patterns).
        "streamTrades" => {
            let venue = Venue::from_code(st(&v["venue"]))?;
            let t = chartizer_data::stream::parse_trades(venue, st(&v["text"]));
            Ok(json!({ "trades": t.iter().map(|t| json!([t.id, hex(t.price), hex(t.size), t.time.map(hex)])).collect::<Vec<_>>() }))
        }
        _ => return None,
    })
}

/// The lists in memory or in the cache file (no network): empty before the first download, which routes everything
/// to Coinbase as the Coinbase-only app did.
fn cached() -> Arc<Directory> {
    crypto::directory_cached().unwrap_or_default()
}

/// A market as CryptoPair holds it: venue, base, quote, REST id, websocket id, perpetual or not.
fn pair_json(p: &Pair) -> Value {
    json!({ "venue": p.venue.code(), "base": p.base, "quote": p.quote, "rest": p.rest, "ws": chartizer_data::stream::ws_id(p), "perp": p.perp })
}

fn pair_of(v: &Value) -> Option<Pair> {
    Some(Pair {
        venue: Venue::from_code(v["venue"].as_str()?)?,
        base: st(&v["base"]).to_string(),
        quote: st(&v["quote"]).to_string(),
        rest: st(&v["rest"]).to_string(),
        perp: v["perp"].as_bool().unwrap_or(false),
    })
}
