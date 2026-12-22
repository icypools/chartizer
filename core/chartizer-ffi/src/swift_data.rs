//! The Mac and iOS apps' data feeds on chartizer-data: the fetching, paging, caching and reading of each source run
//! here (bars and quotes through the router, `routeBars` / `routeQuotes`; events, financials, logos), one
//! `cz_swift_call` per request, made off the main thread by RustData.swift. The bytes travel through the app's
//! URLSession (`cz_set_http`): Swift is handed each request as JSON and answers with `cz_http_reply` before its
//! callback returns.

use crate::swift_call::{enc_bars, hex, interval, st, R};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_data::net;
use serde_json::{json, Map, Value};
use std::ffi::{c_char, c_void, CStr, CString};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "dataInit" => {
            net::set_cache_dir(st(&v["cacheDir"]));
            Ok(json!({}))
        }
        "events" => Ok(events(&chartizer_data::events(st(&v["symbol"])))),
        "yahooEvents" => Ok(events(&chartizer_data::yahoo_events(st(&v["symbol"])))),
        "splits" => Ok(json!({ "splits": chartizer_data::splits(st(&v["symbol"])).iter().map(|s| json!([hex(s.date), hex(s.factor), s.ratio])).collect::<Vec<_>>() })),
        // A company's financials: Yahoo (crumb session), SEC filings and Nasdaq forecasts fetched and merged.
        "finLoad" => Ok(match chartizer_data::financials(st(&v["symbol"])) {
            Ok(f) => json!({ "r": crate::swift_fin::fin_json(&f) }),
            Err(e) => json!({ "failed": e.to_string() }),
        }),
        // The Financials window: its words and a tab's content, as the other apps' (lib.rs `fin_view_call`); a failure
        // comes back as "none" with its heading.
        "finWords" => Ok(chartizer_core::fin_view::words(v["phone"].as_bool() == Some(true), v["tab"].as_str())),
        "eventDetail" => Ok(crate::event_detail_call(v)),
        "finView" => Ok({
            let mut r = crate::fin_view_call(v);
            if let Some(e) = r.as_object_mut().and_then(|o| o.remove("error")) {
                r["none"] = e;
            }
            r
        }),
        // The financials last loaded, from the disk copy (the window shows them at once while finLoad refreshes).
        "finCached" => Ok(match chartizer_data::financials_cached(st(&v["symbol"])) {
            Some((f, age)) => json!({ "r": crate::swift_fin::fin_json(&f), "age": age }),
            None => json!({}),
        }),
        // The stock screener: its window's content, an edit of the saved screens, a run (see `screener_call`).
        "screener" | "screenerEdit" | "screenerAddText" | "screenerRun" | "baskets" | "basketHoldings" => Ok(crate::screener_call(f, v)),
        // Logos (logos.rs): what the disk holds, a fetch or background check, keeping the downsampled image.
        // Which logo a symbol gets (chartizer_core::logo): `{"symbol"}` → `{"kind", …}`.
        "logoKind" => Ok(chartizer_core::logo::kind(st(&v["symbol"]), chartizer_core::names::now()).to_json()),
        "logoLookup" => {
            let l = chartizer_data::logos::lookup(st(&v["key"]), net::now());
            Ok(json!({ "png": l.png.map(|p| p.display().to_string()), "miss": l.miss, "due": l.due }))
        }
        "logoFetch" => {
            let urls: Vec<String> = v["urls"].as_array().map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect()).unwrap_or_default();
            let start = v["start"].as_u64().unwrap_or(0) as usize;
            Ok(match chartizer_data::logos::fetch(st(&v["key"]), &urls, start, v["check"].as_bool().unwrap_or(false), net::now()) {
                chartizer_data::logos::Fetch::New { bytes, hash, index } => json!({ "new": B64.encode(bytes), "hash": hash, "index": index }),
                chartizer_data::logos::Fetch::Unchanged => json!({ "unchanged": true }),
                chartizer_data::logos::Fetch::Failed => json!({ "failed": true }),
            })
        }
        "logoStore" => {
            let png = B64.decode(st(&v["png"])).unwrap_or_default();
            Ok(json!({ "ok": chartizer_data::logos::store(st(&v["key"]), &png, st(&v["hash"]), st(&v["url"]), net::now()) }))
        }
        "logoMiss" => {
            chartizer_data::logos::note_miss(st(&v["key"]));
            Ok(json!({}))
        }
        // The cache folder: its size (Settings), "Clear cache".
        "cacheStatus" => Ok(chartizer_data::cache::status().to_json()),
        "cacheClear" => {
            let (n, b) = chartizer_data::cache::clear();
            Ok(json!({ "files": n, "bytes": b }))
        }
        // A Yahoo API answer through the crumb session (the options chain's v7 call), as the bytes fetched.
        "yahooCrumbData" => Ok(match chartizer_data::yahoo_crumb_bytes(st(&v["url"])) {
            Ok(b) => json!({ "body": B64.encode(b) }),
            Err(e) => json!({ "failed": e.to_string() }),
        }),
        // RoutedProvider's plain symbols, formulas and portfolios (router.rs): `{"symbol", "interval", "eth", "brokers",
        // "tz", "currencies": {symbol: currency}, "prefs": {"crypto.feeds", "index.feeds"}}` → `{"bars"} | {"failed"}`,
        // with the notes and the broker hub's state.
        "routeBars" => {
            let (r, mut notes) = route_setup(&v);
            let out = match chartizer_data::router::bars(st(&v["symbol"]), interval(&v["interval"]).ok()?, r, route_tz(&v), &mut notes) {
                Ok(b) => json!({ "bars": enc_bars(&b) }),
                Err(e) => json!({ "failed": e.to_string() }),
            };
            Ok(route_reply(out, notes, r))
        }
        // What a chart needs beside its bars (`"request"`: its "extrasRequest" answer), through the same routing; the
        // chart takes it with "takeExtras" {"ticket"}.
        "fetchExtras" => {
            let req = chartizer_core::session::ExtrasRequest::from_json(&v["request"])?;
            let (r, notes) = route_setup(&v);
            let notes = std::sync::Mutex::new(notes);
            let tz = route_tz(&v);
            let bars = |s: &str, iv: chartizer_core::Interval| {
                let mut n = Default::default();
                let b = chartizer_data::router::bars(s, iv, r, tz, &mut n);
                if let Ok(mut m) = notes.lock() {
                    m.currencies.extend(n.currencies);
                    m.names.extend(n.names);
                    m.crypto.extend(n.crypto);
                }
                b
            };
            let got = chartizer_data::extras::fetch_with(&req, &bars, &|o| {
                chartizer_data::extras::net_volume_with(&req.symbol, req.interval, o, &bars, chrono_tz::America::New_York)
            });
            let ticket = crate::hold_extras(got);
            Ok(route_reply(json!({ "ticket": ticket }), notes.into_inner().unwrap_or_default(), r))
        }
        // `{"symbols", "brokers", "prefs"}` → `{"quotes": {symbol: {price, prev, ext, extLabel, time, extTime, session}}}`.
        "routeQuotes" => {
            let (r, mut notes) = route_setup(&v);
            let q = chartizer_data::router::quotes(&symbols(&v), r, route_tz(&v), &mut notes);
            let out = json!({ "quotes": q.iter().map(|(s, q)| (s.clone(), json!({ "price": hex(q.price), "prev": hex(q.previous_close),
                "ext": q.ext.map(hex), "extLabel": q.ext_label, "time": q.time.map(hex), "extTime": q.ext_time.map(hex),
                "session": q.session }))).collect::<Map<_, _>>() });
            Ok(route_reply(out, notes, r))
        }
        // Symbol search's requests (searchSymbols): `{"continuous": b64 | null, "yahoo": b64 | null, "fred": [hit]}`
        // (FRED's own series search, only with the person's FRED key).
        "searchFetch" => {
            let (chart, search) = chartizer_data::search_fetch(st(&v["q"]), v["continuous"].as_str());
            let b = |x: Option<Vec<u8>>| x.map(|d| Value::String(B64.encode(d))).unwrap_or(Value::Null);
            let fred: Vec<Value> = chartizer_data::fred::search(st(&v["q"]))
                .iter()
                .map(|h| json!({ "symbol": h.symbol, "name": h.name, "exchange": h.exchange, "kind": h.kind }))
                .collect();
            Ok(json!({ "continuous": b(chart), "yahoo": b(search), "fred": fred }))
        }
        // One futures contract's daily closes for the curve: `{"c": {last, closes: [[t, close]]} | null}`.
        "curveContract" => {
            let (sym, month) = (st(&v["symbol"]), crate::swift_call::num(&v["month"]).ok()?);
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            Ok(json!({ "c": chartizer_data::curve_contract(sym, month, now).map(|c| json!({
                "last": hex(c.last), "closes": c.closes.iter().map(|(t, x)| json!([hex(*t), hex(*x)])).collect::<Vec<_>>() })) }))
        }
        // Deribit's option book summary for a currency (`{"result": rows}`, kept 30 seconds).
        "deribitBook" => Ok(match chartizer_data::deribit_rows(st(&v["cur"])) {
            Ok(rows) => json!({ "body": B64.encode(json!({ "result": rows }).to_string()) }),
            Err(e) => json!({ "failed": e.to_string() }),
        }),
        _ => return crate::swift_crypto::dispatch(f, v),
    })
}

/// `{"events": [[kind, time, value, estimate]]}` (numbers as bit patterns, null when missing).
fn events(e: &[chartizer_core::events::ChartEvent]) -> Value {
    let kind = |k| if k == chartizer_core::events::EventKind::Dividend { "dividend" } else { "earnings" };
    json!({ "events": e.iter().map(|e| json!([kind(e.kind), hex(e.time), e.value.map(hex), e.estimate.map(hex)])).collect::<Vec<_>>() })
}

pub(crate) fn symbols(v: &Value) -> Vec<String> {
    v["symbols"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
}

// MARK: - URLSession as the transport

/// Swift's request handler: given a slot and the request (`{"method","url","headers":{…},"body"?: base64,"timeout"}`),
/// it performs it and calls `cz_http_reply` with the slot before returning.
pub type CzHttp = extern "C" fn(slot: *mut c_void, request: *const c_char);

struct Slot(Option<Result<(u16, Vec<u8>), String>>);

/// Sends chartizer-data's HTTP requests through the app (NULL: back to ureq).
#[no_mangle]
pub extern "C" fn cz_set_http(f: Option<CzHttp>) {
    net::set_transport(f.map(|f| {
        Box::new(move |r: &net::Request| {
            let headers: Map<String, Value> = r.headers.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
            let mut req = json!({ "method": r.method, "url": r.url, "headers": headers, "timeout": r.timeout });
            if let Some(b) = &r.body {
                req["body"] = Value::String(B64.encode(b));
            }
            let text = CString::new(req.to_string()).map_err(|e| e.to_string())?;
            let mut slot = Slot(None);
            f(&mut slot as *mut Slot as *mut c_void, text.as_ptr());
            slot.0.unwrap_or_else(|| Err("no answer".into()))
        }) as net::Transport
    }));
}

/// A request's answer: its status and body, or (status < 0) the error's description in `error`.
#[no_mangle]
pub extern "C" fn cz_http_reply(slot: *mut c_void, status: i32, body: *const u8, len: usize, error: *const c_char) {
    if slot.is_null() {
        return;
    }
    let slot = unsafe { &mut *(slot as *mut Slot) };
    slot.0 = Some(if status < 0 {
        let e = if error.is_null() { "network error".to_string() } else { unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned() };
        Err(e)
    } else {
        let b = if body.is_null() || len == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(body, len) }.to_vec() };
        Ok((status as u16, b))
    });
}

/// A routed call's settings: the feed picks from prefs.json (as the shell holds them) loaded, the chart's ETH setting,
/// brokers first or not.
pub(crate) fn route_setup(v: &Value) -> (chartizer_data::router::Route, chartizer_data::router::Notes) {
    let brokers = v["brokers"].as_bool().unwrap_or(false);
    if let Some(p) = v.get("prefs").filter(|p| p.is_object()) {
        chartizer_data::crypto::load_feeds(&p.to_string());
    }
    if brokers {
        crate::swift_broker::install_hub_transport();
    }
    // The currencies the shell already knows (a portfolio's holdings: Mac SymbolNames).
    for (s, c) in v["currencies"].as_object().into_iter().flatten() {
        chartizer_data::remember_currency(s, c.as_str().unwrap_or_default());
    }
    (chartizer_data::router::Route { extended: v["eth"].as_bool().unwrap_or(false), brokers }, Default::default())
}

/// The device's zone the shell passed (`tz`), else the system's.
pub(crate) fn route_tz(v: &Value) -> chrono_tz::Tz {
    v["tz"].as_str().and_then(|z| z.parse::<chrono_tz::Tz>().ok()).unwrap_or_else(chartizer_core::timezones::local_zone)
}

/// The notes (names, currencies, crypto sources) and, when brokers were asked, the hub's state.
pub(crate) fn route_reply(mut out: Value, n: chartizer_data::router::Notes, r: chartizer_data::router::Route) -> Value {
    out["notes"] = json!({
        "currencies": n.currencies.iter().map(|(s, c)| (s.clone(), json!(c))).collect::<Map<_, _>>(),
        "names": n.names.iter().map(|(s, a, b, c)| (s.clone(), json!([a, b, c]))).collect::<Map<_, _>>(),
        "crypto": n.crypto.iter().map(|(s, i)| (s.clone(), i.clone())).collect::<Map<_, _>>(),
    });
    if r.brokers {
        out = crate::swift_broker::hub_state(out);
    }
    out
}
