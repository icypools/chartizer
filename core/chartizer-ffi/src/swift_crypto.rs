//! The Mac and iOS apps' crypto exchanges on chartizer-data: the market lists (downloaded a day at a time,
//! cached in Platform.cacheDir), routing a symbol to an exchange, the Feed menu's markets, search hits and perpetual
//! stats (bars and quotes go through the router, swift_data.rs `routeBars` / `routeQuotes`). Swift keeps the feed
//! choices (prefs.json) and hands Rust the market a symbol is set to; CryptoVenues.swift wraps these calls. Live prices
//! are the core's stream (`liveSet` / `liveWait`, stream.rs); its websockets travel through the app's URLSession
//! (`cz_set_sockets`, LiveStream.swift).

use crate::swift_call::{hex, st, R};
use chartizer_core::crypto::{Directory, Pair, Venue};
use chartizer_data::{crypto, stream};
use std::ffi::{c_char, CStr, CString};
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
        // What the app shows: `{"symbols", "charts", "active", "visible", "flash"}` with the routing's `brokers` and
        // `prefs`; the core keeps them live (stream.rs) until told otherwise.
        "liveSet" => {
            let (_, _) = crate::swift_data::route_setup(v);
            let list = |k: &str| -> Vec<String> { v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() };
            stream::keep_notes();
            stream::set_flash_enabled(v["flash"].as_bool().unwrap_or(true));
            stream::set_symbols_charts(&list("symbols"), &list("charts"), v["active"].as_bool().unwrap_or(true), v["visible"].as_bool().unwrap_or(true), false);
            Ok(json!({}))
        }
        // Blocks until a price or a flash changed (or `ms` passed): `{"quotes": as routeQuotes gives them, "traded": {chart
        // symbol: size on its stream so far}, "charts": [those whose price changed], "flash": {symbol: "up" | "down"},
        // "style"}`, with the notes and the brokers' state.
        "liveWait" => {
            let a = stream::wait(std::time::Duration::from_millis(v["ms"].as_u64().unwrap_or(60_000)));
            let quotes: serde_json::Map<String, Value> = a["quotes"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(s, _)| Some((s.clone(), crate::swift_data::quote_json(&stream::quote(s)?))))
                .collect();
            let traded: serde_json::Map<String, Value> =
                a["charts"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(|s| (s.to_string(), hex(stream::traded(s))))).collect();
            let out = json!({ "quotes": quotes, "traded": traded, "charts": a["charts"], "flash": a["flash"], "style": a["style"] });
            let r = chartizer_data::router::Route { extended: false, brokers: true };
            Ok(crate::swift_data::route_reply(out, stream::take_notes(), r))
        }
        // Everything asked again now (Reload, pull to refresh).
        "liveRefresh" => {
            stream::refresh();
            Ok(json!({}))
        }
        "liveWoke" => {
            stream::woke();
            Ok(json!({}))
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

/// One thing to do with a venue's websocket: `op` 0 open `text` (a URL) as socket `id`, 1 send `text`, 2 ping, 3 close.
pub type CzSocket = extern "C" fn(venue: *const c_char, op: i32, id: u64, text: *const c_char);

/// The app carries the live trades' websockets. Call it once, before "liveSet".
#[no_mangle]
pub extern "C" fn cz_set_sockets(f: CzSocket) {
    stream::set_sockets(Box::new(move |v, a| {
        let (op, id, text) = match a {
            stream::Act::Open(url, id) => (0, *id, *url),
            stream::Act::Send(t) => (1, 0, t.as_str()),
            stream::Act::Ping => (2, 0, ""),
            stream::Act::Close => (3, 0, ""),
        };
        if let (Ok(v), Ok(t)) = (CString::new(v.code()), CString::new(text)) {
            f(v.as_ptr(), op, id, t.as_ptr());
        }
    }));
}

/// What socket `id` of a venue heard: `kind` 0 a message (`text`), 1 a pong, 2 it failed. Any thread.
#[no_mangle]
pub extern "C" fn cz_socket_event(venue: *const c_char, id: u64, kind: i32, text: *const c_char) {
    let read = |p: *const c_char| if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() };
    let _ = std::panic::catch_unwind(|| {
        let Some(v) = Venue::from_code(&read(venue)) else { return };
        let text = read(text);
        stream::socket_event(v, id, match kind {
            0 => stream::SocketEvent::Message(&text),
            1 => stream::SocketEvent::Alive,
            _ => stream::SocketEvent::Failed,
        });
    });
}
