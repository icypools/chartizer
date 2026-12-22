//! The Mac and iPhone apps' brokers (Brokers.swift and friends are thin wrappers over this): the core builds every
//! request and reads every answer (`chartizer_data::broker`), the shell sends the requests with URLSession.
//!
//! HTTP: the shell registers one C callback (`cz_broker_set_http`) that takes a request as JSON
//! (`{"call","method","url","headers":[[name, value]…],"body"?}`) and answers `{"status","body"}` or `{"error"}` as a
//! string allocated with `malloc` (the core frees it). The core's broker calls run synchronously, so the shell makes them
//! on a queue of its own (never Swift's cooperative pool) and answers each request from URLSession there. `call` is the
//! shell's id for the transport of this call (tests swap in a recording one).
//!
//! Secrets: the credential (`{"key": "value"…}`) comes from the Keychain with each call and is used for that call only;
//! nothing here writes it anywhere, puts it in an answer or an error, or logs it. Short-lived access tokens (Schwab,
//! tastytrade) and IBKR's conids live in memory (`TOKENS`), as `AccessTokens` did.
//!
//! Functions (through `cz_swift_call`, "swift." prefix): `brokerQuotes`, `brokerTest`, `brokerBars`, `brokerChain`, `brokerSearch`
//! (`{"broker","credential","call","now", …}` → the result, or `{"brokerError":{"kind","text"}}`), `brokerDxlinkPlan`
//! (tastytrade's quote token → the websocket address and the messages to send), `brokerDxlinkBars` (the FEED_DATA
//! messages received → bars), `brokerForget` (drop a broker's in-memory tokens), `brokerUsable`, `brokerSymbol`,
//! `brokerInfo` (titles, texts, capabilities). Read-only market data only.

use crate::swift_call::{enc_bars, hex, opt_hex};
use chartizer_core::option_chain::{OptionChain, OptionContract};
use chartizer_core::Interval;
use chartizer_data::broker::http::{Req, Resp, Transport};
use chartizer_data::broker::{self, etrade, tastytrade, BrokerError, BrokerId, Creds, Ctx, Tokens};
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Arc, Mutex, OnceLock};

pub type HttpCallback = extern "C" fn(*const c_char) -> *mut c_char;

static HTTP: Mutex<Option<HttpCallback>> = Mutex::new(None);

extern "C" {
    fn free(p: *mut c_void);
}

/// The shell's HTTP sender (NULL to forget it).
#[no_mangle]
pub extern "C" fn cz_broker_set_http(cb: Option<HttpCallback>) {
    if let Ok(mut h) = HTTP.lock() {
        *h = cb;
    }
}

fn tokens() -> Arc<Tokens> {
    broker::tokens()
}

/// Requests through the shell's callback.
struct Shell {
    call: Value,
}

impl Transport for Shell {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        let cb = HTTP.lock().ok().and_then(|h| *h).ok_or("no HTTP sender")?;
        let mut o = json!({"call": self.call, "method": r.method, "url": r.url,
                           "headers": r.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()});
        if let Some(b) = &r.body {
            o["body"] = json!(b);
        }
        let text = CString::new(o.to_string()).map_err(|_| "request")?;
        let p = cb(text.as_ptr());
        if p.is_null() {
            return Err("no answer".into());
        }
        // SAFETY: the shell returns a NUL-terminated string from malloc, ours to free.
        let answer = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { free(p as *mut c_void) };
        let a: Value = serde_json::from_str(&answer).map_err(|_| "answer")?;
        if let Some(e) = a["error"].as_str() {
            return Err(e.to_string());
        }
        Ok(Resp { status: a["status"].as_u64().unwrap_or(0) as u16, body: a["body"].as_str().unwrap_or("").to_string() })
    }
}

fn creds(v: &Value) -> Creds {
    let mut c = Creds::default();
    if let Some(o) = v["credential"].as_object() {
        for (k, x) in o {
            if let Some(s) = x.as_str() {
                c.set(k, s);
            }
        }
    }
    c
}

fn now_of(v: &Value) -> f64 {
    v["now"].as_f64().unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0))
}

fn err(e: &BrokerError) -> Value {
    let (kind, text) = match e {
        BrokerError::Unsupported => ("unsupported", String::new()),
        BrokerError::NotConnected => ("notConnected", String::new()),
        BrokerError::Auth(s) => ("auth", s.clone()),
        BrokerError::Http(c, s) => return json!({"brokerError": {"kind": "http", "code": c, "text": s}}),
        BrokerError::Bad(s) => ("bad", s.clone()),
        BrokerError::Network(s) => ("network", s.clone()),
    };
    json!({"brokerError": {"kind": kind, "text": text}})
}

fn contract(c: &OptionContract) -> Value {
    json!({"id": c.id, "right": c.right.code(), "strike": hex(c.strike), "expiry": hex(c.expiry), "bid": opt_hex(c.bid),
           "ask": opt_hex(c.ask), "last": opt_hex(c.last), "change": opt_hex(c.change), "volume": c.volume,
           "openInterest": c.open_interest, "sourceIV": opt_hex(c.source_iv)})
}

pub fn chain_json(c: &OptionChain) -> Value {
    json!({"symbol": c.symbol, "underlying": hex(c.underlying), "expiries": c.expiries.iter().map(|x| hex(*x)).collect::<Vec<_>>(),
           "expiry": hex(c.expiry), "calls": c.calls.iter().map(contract).collect::<Vec<_>>(),
           "puts": c.puts.iter().map(contract).collect::<Vec<_>>(), "source": c.source, "multiplier": hex(c.multiplier)})
}

fn with_saved(ctx: &Ctx, mut out: Value) -> Value {
    // E*TRADE: the last use to save in the credential (the shell writes it to the Keychain).
    if let Some(t) = ctx.tokens.get(etrade::SAVE_LAST_USE, ctx.now) {
        ctx.tokens.clear_prefix(etrade::SAVE_LAST_USE);
        out["saveLastUse"] = json!(t);
    }
    out
}

pub fn call(f: &str, v: &Value) -> Result<Value, String> {
    if let Some(r) = hub_call(f, v) {
        return r;
    }
    call_with(f, v, Arc::new(Shell { call: v["call"].clone() }))
}

fn status_json(st: &broker::Status) -> Value {
    match st {
        broker::Status::NotSetUp => json!({"kind": "notSetUp"}),
        broker::Status::Connected { until } => json!({"kind": "connected", "until": until}),
        broker::Status::NeedsSignIn(w) => json!({"kind": "needsSignIn", "text": w}),
        broker::Status::Failed(w) => json!({"kind": "failed", "text": w}),
    }
}

fn cap_of(v: &Value) -> Result<broker::Capability, String> {
    let c = v["cap"].as_str().unwrap_or("");
    [broker::Capability::Quotes, broker::Capability::Bars, broker::Capability::Options, broker::Capability::Search]
        .into_iter()
        .find(|x| x.id() == c)
        .ok_or_else(|| "cap".to_string())
}

fn ids_of(s: std::collections::HashSet<BrokerId>) -> Vec<&'static str> {
    let mut v: Vec<&str> = s.iter().map(|b| b.id()).collect();
    v.sort();
    v
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// The hub's state, for the shell after a call: the version (Settings and the source label redraw when it moves),
/// each broker's status and the credentials to write back to the Keychain.
pub(crate) fn hub_state(mut out: Value) -> Value {
    let saves: serde_json::Map<String, Value> =
        broker::take_saves().into_iter().map(|(b, c)| (b.id().to_string(), json!(c.0))).collect();
    let ids = |v: Vec<BrokerId>| v.iter().map(|b| b.id()).collect::<Vec<_>>();
    out["hub"] = json!({
        "version": broker::version(),
        "status": BrokerId::ALL.iter().map(|b| (b.id().to_string(), status_json(&broker::status(*b)))).collect::<serde_json::Map<_, _>>(),
        "saves": saves,
        // On (connected and not switched off), connected (the switch can be used), and what a connection switched on
        // since the last call (for LocalPrefs' "data.sources.off").
        "on": ids(BrokerId::ALL.into_iter().filter(|b| broker::is_on(*b)).collect()),
        "connected": ids(BrokerId::ALL.into_iter().filter(|b| broker::is_connected(*b)).collect()),
        // The "Connected" section of Settings, in the person's order (set up: a sign-in the broker ended included).
        "ranked": ids(broker::ranked()),
        "switchedOn": ids(broker::take_switched_on()),
    });
    out
}

/// The hub on the Mac and iPhone (BrokerHub.swift is a thin wrapper): order and on / off (from prefs.json, which the
/// shell keeps), the credentials the shell loaded from the Keychain, statuses, the served-by record and the routing.
/// Its requests go out through the shell's HTTP callback (call 0: the hub's own transport there).
/// The hub's requests through the shell's callback (call 0), from the first hub call on.
pub(crate) fn install_hub_transport() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| broker::set_transport(Some(Arc::new(Shell { call: json!(0) }))));
}

fn connected(r: Result<broker::Connected, BrokerError>) -> Value {
    hub_state(match r {
        Ok(c) => json!({"ok": true, "credential": c.creds.0, "message": c.message}),
        Err(e) => json!({"error": e.to_string()}),
    })
}

fn hub_call(f: &str, v: &Value) -> Option<Result<Value, String>> {
    if f.starts_with("brokerHub") {
        install_hub_transport();
    }
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let b = || v["broker"].as_str().and_then(BrokerId::from_id).ok_or_else(|| "broker".to_string());
    let r = (|| -> Result<Value, String> {
        Ok(match f {
            // {"order": [ids], "off": [ids]}
            "brokerHubOrder" => {
                let off = ids(&v["off"]).iter().filter_map(|x| BrokerId::from_id(x)).collect();
                broker::set_order(broker::normalize_order(&ids(&v["order"])), off);
                hub_state(json!({}))
            }
            // {"broker", "credential": {…} | null}: what the Keychain holds now.
            "brokerHubCredential" => {
                let c = v["credential"].as_object().map(|_| creds(v));
                broker::set_credential(b()?, c);
                hub_state(json!({}))
            }
            "brokerHubStatus" => hub_state(json!({})),
            // {"broker", "status": {"kind", "until"?, "text"?}}: "connected" is a connection or sign-in the shell just
            // finished, which switches the broker on.
            "brokerHubSetStatus" => {
                let st = &v["status"];
                let text = st["text"].as_str().unwrap_or("").to_string();
                let connected = st["kind"].as_str() == Some("connected");
                broker::set_status(
                    b()?,
                    match st["kind"].as_str().unwrap_or("") {
                        "connected" => broker::Status::Connected { until: st["until"].as_f64() },
                        "needsSignIn" => broker::Status::NeedsSignIn(text),
                        "failed" => broker::Status::Failed(text),
                        _ => broker::Status::NotSetUp,
                    },
                );
                if connected && broker::is_connected(b()?) {
                    broker::switch_on(b()?);
                }
                hub_state(json!({}))
            }
            // {"broker", "on"}: the person's switch; switching on one that isn't connected is refused.
            "brokerHubSetEnabled" => {
                let on = v["on"].as_bool().unwrap_or(false);
                match broker::set_enabled(b()?, on) {
                    Ok(()) => hub_state(json!({"off": ids_of(broker::disabled())})),
                    Err(e) => hub_state(json!({"error": e, "off": ids_of(broker::disabled())})),
                }
            }
            "brokerHubDisconnect" => {
                broker::disconnect(b()?);
                hub_state(json!({}))
            }
            "brokerHubActive" => json!({"brokers": broker::active(cap_of(v)?).iter().map(|(b, _)| b.id()).collect::<Vec<_>>()}),
            "brokerHubSources" => {
                // The shell's crypto and index feed picks as it holds them now (the label names the picked market).
                if let Some(p) = v.get("prefs").filter(|p| p.is_object()) {
                    chartizer_data::crypto::load_feeds(&p.to_string());
                }
                json!({"sources": broker::sources(&s("symbol")), "label": chartizer_data::source::label(&s("symbol"))})
            }
            "brokerHubNoteFallback" => {
                broker::note_fallback(&s("symbol"), cap_of(v)?);
                hub_state(json!({}))
            }
            "brokerHubQuotes" => {
                let syms = ids(&v["symbols"]);
                let q = broker::route_quotes(&syms);
                hub_state(json!({"quotes": q.iter().map(|(k, q)| (k.clone(), json!({"p": hex(q.price), "c": hex(q.previous_close),
                    "x": opt_hex(q.ext), "xl": q.ext_label, "t": q.time.map(hex), "xt": q.ext_time.map(hex), "s": q.session}))).collect::<serde_json::Map<_, _>>()}))
            }
            "brokerHubBars" => {
                let i = Interval::from_name(&s("interval")).ok_or("interval")?;
                hub_state(match broker::route_bars(&s("symbol"), i) {
                    Some(x) => json!({"bars": enc_bars(&x)}),
                    None => json!({}),
                })
            }
            "brokerHubChain" => hub_state(match broker::route_option_chain(&s("symbol"), v["expiry"].as_f64(), v["rate"].as_f64().unwrap_or(0.0)) {
                Some(c) => json!({"chain": chain_json(&c)}),
                None => json!({}),
            }),
            // Sign-ins that end (broker/reconnect.rs). Tick and Reconnect may wait for the network (the broker queue).
            "brokerHubTick" => {
                let next = broker::tick();
                {
                    let mut s = prompt_state(v);
                    s["nextTick"] = json!(next);
                    hub_state(s)
                }
            }
            "brokerHubPrompt" => hub_state(prompt_state(v)),
            "brokerHubDismissPrompt" => {
                broker::dismiss_prompt(b()?);
                hub_state(prompt_state(v))
            }
            "brokerHubReconnect" => hub_state(broker::begin_reconnect(b()?).unwrap_or_else(|e| json!({"error": e.to_string()}))),
            // The pasted code: the new credential for the Keychain ("credential"), connected and switched on.
            "brokerHubFinishOAuth" => connected(broker::finish_oauth(b()?, &s("code"))),
            // Settings' form ("values", by field key): a key or gateway broker, checked, connected and switched on.
            "brokerHubConnect" => connected(broker::connect(b()?, v["values"].as_object().unwrap_or(&serde_json::Map::new()))),
            // A sign-in in the browser, step 1: {"authorizeUrl","prompt","codeLabel"} or {"error"}; then brokerHubFinishOAuth.
            "brokerHubBeginOAuth" => {
                hub_state(broker::begin_oauth(b()?, v["values"].as_object().unwrap_or(&serde_json::Map::new())).unwrap_or_else(|e| json!({"error": e.to_string()})))
            }
            "brokerHubSearch" => {
                let h = broker::route_search(&s("query"));
                hub_state(json!({"hits": h.iter().map(|x| json!([x.symbol, x.name, x.exchange, x.kind])).collect::<Vec<_>>()}))
            }
            _ => return Err(String::new()),
        })
    })();
    match r {
        Err(e) if e.is_empty() => None,
        r => Some(r),
    }
}

/// `call` with a given transport (tests replay recorded answers).
pub fn call_with(f: &str, v: &Value, http: Arc<dyn Transport>) -> Result<Value, String> {
    let ctx = |v: &Value| Ctx { http: http.clone(), creds: creds(v), tokens: tokens(), now: now_of(v) };
    let b = || v["broker"].as_str().and_then(BrokerId::from_id).ok_or_else(|| "broker".to_string());
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Ok(match f {
        "brokerQuotes" => {
            let c = ctx(v);
            let syms: Vec<String> = v["symbols"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            match broker::quotes(b()?, &c, &syms) {
                Ok(q) => with_saved(&c, json!({"quotes": q.iter().map(|(k, q)| (k.clone(), json!({"p": hex(q.price), "c": hex(q.previous_close),
                    "x": opt_hex(q.ext), "xl": q.ext_label, "t": q.time.map(hex), "xt": q.ext_time.map(hex), "s": q.session}))).collect::<serde_json::Map<_, _>>()})),
                Err(e) => with_saved(&c, err(&e)),
            }
        }
        // Settings' Test Connection: {"broker","credential"} → {"message"}.
        "brokerTest" => {
            let c = ctx(v);
            let b = b()?;
            if !broker::usable(b, &c.creds) {
                return Ok(err(&BrokerError::NotConnected));
            }
            match broker::test_with(b, &c) {
                Ok(m) => with_saved(&c, json!({"message": m})),
                Err(e) => with_saved(&c, err(&e)),
            }
        }
        "brokerBars" => {
            let c = ctx(v);
            let i = Interval::from_name(&s("interval")).ok_or("interval")?;
            match broker::chart_bars(b()?, &c, &s("symbol"), i) {
                Ok(x) => json!({"bars": enc_bars(&x)}),
                Err(e) => err(&e),
            }
        }
        "brokerChain" => {
            let c = ctx(v);
            match broker::option_chain(b()?, &c, &s("underlying"), &s("chartSymbol"), v["expiry"].as_f64(), v["rate"].as_f64().unwrap_or(0.0)) {
                Ok(x) => with_saved(&c, json!({"chain": chain_json(&x)})),
                Err(e) => with_saved(&c, err(&e)),
            }
        }
        "brokerSearch" => {
            let c = ctx(v);
            match broker::search(b()?, &c, &s("query")) {
                Ok(h) => with_saved(&c, json!({"hits": h.iter().map(|x| json!([x.symbol, x.name, x.exchange, x.kind])).collect::<Vec<_>>()})),
                Err(e) => with_saved(&c, err(&e)),
            }
        }
        "brokerDxlinkPlan" => {
            let c = ctx(v);
            let i = Interval::from_name(&s("interval")).ok_or("interval")?;
            match tastytrade::dxlink_plan(&c, &s("symbol"), i) {
                Ok((url, msgs)) => json!({"url": url, "messages": msgs.iter().map(|m| m.to_string()).collect::<Vec<_>>()}),
                Err(e) => err(&e),
            }
        }
        "brokerDxlinkBars" => {
            let i = Interval::from_name(&s("interval")).ok_or("interval")?;
            let texts: Vec<String> = v["messages"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            json!({"bars": enc_bars(&tastytrade::dxlink_bars(&texts, i))})
        }
        "brokerForget" => {
            // `prefix`: only those values (tests: IBKR's conids but not its keep-alive time).
            match v["prefix"].as_str() {
                Some(p) => tokens().clear_prefix(p),
                None => tokens().clear_prefix(&format!("{}:", b()?.id())),
            }
            json!({"ok": true})
        }
        "brokerUsable" => json!({"usable": broker::usable(b()?, &creds(v))}),
        "brokerSymbol" => {
            let now = chartizer_core::futures::Now::new(v["now"].as_f64().unwrap_or(0.0), chrono_tz::America::New_York);
            json!({"symbol": broker::broker_symbol(&s("symbol"), b()?, now)})
        }
        "brokerInfo" => json!({"brokers": BrokerId::ALL.iter().map(|b| json!({
            "id": b.id(), "title": b.title(), "blurb": b.blurb_apple(), "steps": b.setup_steps_apple(), "url": b.setup_url(),
            "capabilities": b.capabilities().iter().map(|c| c.id()).collect::<Vec<_>>(), "testedLive": b.tested_live(),
            "fields": b.fields().iter().map(|f| json!({"key": f.key, "label": f.label, "kind": f.kind, "placeholder": f.placeholder, "required": if f.required() { "1" } else { "" }})).collect::<Vec<_>>(), "flow": b.flow().id(), "connectLabel": b.connect_label(), "codeLabel": b.code_label(),
            "desktopOnly": b.desktop_only().is_some(), "texts": b.texts()})).collect::<Vec<_>>()}),
        _ => return Err(format!("unknown fn {f}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" {
        fn strdup(s: *const c_char) -> *mut c_char;
    }

    /// A shell that answers Tradier's quotes and refuses anything else (401), noting no secret anywhere.
    extern "C" fn fake_http(req: *const c_char) -> *mut c_char {
        let r: Value = serde_json::from_str(&unsafe { CStr::from_ptr(req) }.to_string_lossy()).unwrap();
        let ok = r["url"].as_str().unwrap().contains("/markets/quotes") && r["call"] == json!(7);
        let a = if ok {
            json!({"status": 200, "body": r#"{"quotes":{"quote":{"symbol":"SPY","last":705.29,"prevclose":703.5}}}"#})
        } else {
            json!({"status": 401, "body": "nope"})
        };
        let s = CString::new(a.to_string()).unwrap();
        unsafe { strdup(s.as_ptr()) }
    }

    #[test]
    fn calls_go_through_the_shells_sender() {
        let _state = crate::test_state();
        cz_broker_set_http(Some(fake_http));
        let v = json!({"broker": "tradier", "credential": {"token": "fake-token"}, "call": 7, "symbols": ["SPY"], "now": 1.797e9});
        let r = call("brokerQuotes", &v).unwrap();
        assert_eq!(crate::swift_call::num(&r["quotes"]["SPY"]["p"]).unwrap(), 705.29);
        let r = call("brokerSearch", &v).unwrap();
        assert_eq!(r["brokerError"]["kind"], "auth");
        assert!(!r.to_string().contains("fake-token"), "no secret in an answer");
        let r = call("brokerQuotes", &json!({"broker": "alpaca", "credential": {}, "call": 7, "symbols": ["SPY"]})).unwrap();
        assert_eq!(r["brokerError"]["kind"], "notConnected");
        assert_eq!(call("brokerUsable", &json!({"broker": "etrade", "credential": {"consumerKey": "a", "consumerSecret": "b", "token": "c"}})).unwrap()["usable"], true);
    }

    fn sha8(s: &str) -> String {
        let d = ring_digest(s);
        format!("<h:{}>", d[..4].iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    fn ring_digest(s: &str) -> Vec<u8> {
        // SHA-256 through the data crate's dependency (no new one here).
        chartizer_data::broker::oauth::sha256(s.as_bytes())
    }

    /// BrokerRecordTests' masking.
    fn mask(k: &str, v: &str) -> String {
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
        v.to_string()
    }

    fn mask_body(s: &str) -> String {
        s.split('&')
            .map(|p| match p.split_once('=') {
                Some((k, v)) if ["refresh_token", "client_secret", "code", "access_token"].contains(&k) => format!("{k}={}", sha8(v)),
                _ => p.to_string(),
            })
            .collect::<Vec<_>>()
            .join("&")
    }

    fn describe(r: &Req) -> Value {
        let mut h: Vec<(String, String)> = r.headers.iter().map(|(k, v)| (k.clone(), mask(k, v))).collect();
        h.sort();
        let mut o = json!({"method": r.method, "url": r.url, "headers": h.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()});
        if let Some(b) = &r.body {
            o["body"] = json!(mask_body(b));
        }
        o
    }

    /// Connecting and signing in through the hub, against the Swift flows' recorded requests and results
    /// (fixtures/brokers/swift-recorded.json, "signIns"): what the shell saves comes from these answers. The hub takes
    /// the time itself, so the saved times are only checked to be there.
    #[test]
    fn sign_in_steps_match_the_recorded_swift_flows() {
        let _state = crate::test_state();
        use chartizer_data::broker::http::Fake;
        let p = format!("{}/../../apps/apple/Tests/ChartizerTests/fixtures/brokers/swift-recorded.json", env!("CARGO_MANIFEST_DIR"));
        let rec: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let hub = |f: &str, v: Value| hub_call(f, &v).unwrap().unwrap();
        hub("brokerHubStatus", json!({}));
        let mut diffs: Vec<String> = vec![];
        let cases = rec["signIns"].as_array().unwrap();
        assert_eq!(cases.len(), 21);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let (a, stored) = (&c["args"], &c["stored"]["broker.etrade"]);
            let mut fake = Fake::new();
            for r in c["routes"].as_array().unwrap() {
                fake = fake.on(r[0].as_str().unwrap(), r[1].as_u64().unwrap() as u16, r[2].as_str().unwrap());
            }
            // The first half of a sign-in whose second half was recorded (E*TRADE's asks for the request token).
            let enc = |k: &str| broker::oauth::encode(stored[k].as_str().unwrap_or(""));
            fake = fake.on("/oauth/request_token", 200, &format!("oauth_token={}&oauth_token_secret={}", enc("requestToken"), enc("requestSecret")));
            let fake = Arc::new(fake);
            broker::set_transport(Some(fake.clone()));
            let flow = c["flow"].as_str().unwrap();
            let mut before = 0;
            let (id, r) = match flow {
                "etradeStart" => ("etrade", hub("brokerHubBeginOAuth", json!({"broker": "etrade", "values": a}))),
                "etradeFinish" => {
                    broker::disconnect(BrokerId::Etrade);
                    if stored.is_object() {
                        hub("brokerHubBeginOAuth", json!({"broker": "etrade", "values": stored}));
                    }
                    before = fake.requests().len();
                    ("etrade", hub("brokerHubFinishOAuth", json!({"broker": "etrade", "code": a["verifier"]})))
                }
                "schwabFinish" => {
                    hub("brokerHubBeginOAuth", json!({"broker": "schwab", "values": a}));
                    ("schwab", hub("brokerHubFinishOAuth", json!({"broker": "schwab", "code": a["pasted"]})))
                }
                "tastyConnect" => ("tastytrade", hub("brokerHubConnect", json!({"broker": "tastytrade", "values": a}))),
                _ => ("ibkr", hub("brokerHubConnect", json!({"broker": "ibkr", "values": a}))),
            };
            let got: Vec<Value> = fake.requests().iter().skip(before).map(describe).collect();
            if json!(got) != c["requests"] {
                diffs.push(format!("{name} requests: swift {} | rust {}", c["requests"], json!(got)));
            }
            if c["error"].is_string() != r["error"].is_string() {
                diffs.push(format!("{name} error: swift {} | rust {}", c["error"], r["error"]));
            }
            if flow == "etradeStart" {
                // Since the recording, "+" in the request token is percent-encoded (a server may read it as a space).
                let want = c["result"].as_str().map(|u| match u.split_once("&token=") {
                    Some((a, t)) => json!(format!("{a}&token={}", t.replace('+', "%2B"))),
                    None => json!(u),
                });
                if want.clone().unwrap_or(Value::Null) != r["authorizeUrl"] {
                    diffs.push(format!("{name} url: swift {want:?} | rust {}", r["authorizeUrl"]));
                }
            } else if r["ok"] == true {
                for (k, want) in c["after"][id]["values"].as_object().into_iter().flatten().filter(|(_, x)| **x != json!("")) {
                    let got = &r["credential"][k];
                    let time = ["tokenDay", "lastUse", "refreshIssued"].contains(&k.as_str());
                    if if time { !got.is_string() } else { got != want } {
                        diffs.push(format!("{name} {k}: swift {want} | rust {got}"));
                    }
                }
                assert!(broker::is_connected(BrokerId::from_id(id).unwrap()), "{name}");
            }
            broker::disconnect(BrokerId::from_id(id).unwrap());
        }
        broker::set_transport(Some(Arc::new(Shell { call: json!(0) })));
        for d in &diffs {
            println!("{d}");
        }
        assert!(diffs.is_empty(), "{} differences: {:?}", diffs.len(), diffs.iter().take(8).collect::<Vec<_>>());
    }
}

/// The reconnect prompt to show and the source label's warning once it was dismissed (broker/reconnect.rs).
fn prompt_state(v: &Value) -> Value {
    let mobile = v["mobile"].as_bool().unwrap_or(false);
    json!({"prompt": broker::reconnect_prompt(mobile), "warning": broker::disconnected_warning(mobile)})
}
