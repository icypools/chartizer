//! The Mac and iPhone apps' brokers: the core builds every request and reads every answer (`chartizer_data::broker`), the
//! shell sends the requests with URLSession. The calls are every app's (broker_call.rs).
//!
//! HTTP: the shell registers one C callback (`cz_broker_set_http`) that takes a request as JSON
//! (`{"method","url","headers":[[name, value]…],"body"?}`) and answers `{"status","body"}` or `{"error"}` as a
//! string allocated with `malloc` (the core frees it). The core's broker calls run synchronously, so the shell makes them
//! on a queue of its own (never Swift's cooperative pool) and answers each request from URLSession there.

use chartizer_data::broker;
use chartizer_data::broker::http::{Req, Resp, Transport};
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
    install_hub_transport();
}

/// Requests through the shell's callback.
struct Shell;

impl Transport for Shell {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        let cb = HTTP.lock().ok().and_then(|h| *h).ok_or("no HTTP sender")?;
        let mut o = json!({"method": r.method, "url": r.url,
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

/// The hub's requests go through the shell's callback, from the first call on.
pub(crate) fn install_hub_transport() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| broker::set_transport(Some(Arc::new(Shell))));
}

/// A routed answer (bars, quotes…) with what the brokers changed on the way.
pub(crate) fn hub_state(mut out: Value) -> Value {
    out["hub"] = Value::Object(crate::broker_call::state(&Value::Null));
    out
}

pub fn call(f: &str, v: &Value) -> Value {
    install_hub_transport();
    let mut v = v.clone();
    v["fn"] = json!(f);
    crate::broker_call::call(&v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chartizer_data::broker::BrokerId;

    extern "C" {
        fn strdup(s: *const c_char) -> *mut c_char;
    }

    /// A shell that answers Tradier's quotes and refuses anything else (401), noting no secret anywhere.
    extern "C" fn fake_http(req: *const c_char) -> *mut c_char {
        let r: Value = serde_json::from_str(&unsafe { CStr::from_ptr(req) }.to_string_lossy()).unwrap();
        let a = if r["url"].as_str().unwrap().contains("/markets/quotes") {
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
        // The item as the Mac saved it before every app shared one form.
        call("brokerLoad", &json!({"stored": {"broker.tradier": r#"{"values":{"token":"fake-token"}}"#}}));
        broker::set_transport(Some(Arc::new(Shell)));
        let r = call("brokerDo", &json!({"broker": "tradier", "act": "test"}));
        assert_eq!(r["message"], "Connected: SPY 705.29");
        assert!(!r.to_string().contains("fake-token"), "no secret in an answer");
        let r = call("brokerDo", &json!({"broker": "tradier", "act": "disconnect"}));
        assert_eq!(r["saves"], json!([{"account": "broker.tradier", "secret": null}, {"account": "tradier", "secret": null}]));
        cz_broker_set_http(None);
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
    /// (fixtures/broker/swift-recorded.json, "signIns"): what the shell saves comes from these answers. The hub takes
    /// the time itself, so the saved times are only checked to be there.
    #[test]
    fn sign_in_steps_match_the_recorded_swift_flows() {
        let _state = crate::test_state();
        use chartizer_data::broker::http::Fake;
        let p = format!("{}/../chartizer-data/tests/fixtures/broker/swift-recorded.json", env!("CARGO_MANIFEST_DIR"));
        let rec: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let hub = |act: &str, mut v: Value| {
            v["act"] = json!(act);
            call("brokerDo", &v)
        };
        install_hub_transport();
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
                "etradeStart" => ("etrade", hub("connect", json!({"broker": "etrade", "values": a}))),
                "etradeFinish" => {
                    broker::disconnect(BrokerId::Etrade);
                    if stored.is_object() {
                        hub("connect", json!({"broker": "etrade", "values": stored}));
                    }
                    before = fake.requests().len();
                    ("etrade", hub("finish", json!({"broker": "etrade", "code": a["verifier"]})))
                }
                "schwabFinish" => {
                    hub("connect", json!({"broker": "schwab", "values": a}));
                    ("schwab", hub("finish", json!({"broker": "schwab", "code": a["pasted"]})))
                }
                "tastyConnect" => ("tastytrade", hub("connect", json!({"broker": "tastytrade", "values": a}))),
                _ => ("ibkr", hub("connect", json!({"broker": "ibkr", "values": a}))),
            };
            let got: Vec<Value> = fake.requests().iter().skip(before).map(describe).collect();
            if json!(got) != c["requests"] {
                diffs.push(format!("{name} requests: swift {} | rust {}", c["requests"], json!(got)));
            }
            if c["error"].is_string() != (r["failed"] == true) {
                diffs.push(format!("{name} error: swift {} | rust {}", c["error"], r["message"]));
            }
            if flow == "etradeStart" {
                // Since the recording, "+" in the request token is percent-encoded (a server may read it as a space).
                let want = c["result"].as_str().map(|u| match u.split_once("&token=") {
                    Some((a, t)) => json!(format!("{a}&token={}", t.replace('+', "%2B"))),
                    None => json!(u),
                });
                if want.clone().unwrap_or(Value::Null) != r["open"] {
                    diffs.push(format!("{name} url: swift {want:?} | rust {}", r["open"]));
                }
            } else if r["done"] == true {
                let saved: Value = serde_json::from_str(r["saves"][0]["secret"].as_str().unwrap()).unwrap();
                for (k, want) in c["after"][id]["values"].as_object().into_iter().flatten().filter(|(_, x)| **x != json!("")) {
                    let got = &saved[k];
                    let time = ["tokenDay", "lastUse", "refreshIssued"].contains(&k.as_str());
                    if if time { !got.is_string() } else { got != want } {
                        diffs.push(format!("{name} {k}: swift {want} | rust {got}"));
                    }
                }
                assert!(broker::is_on(BrokerId::from_id(id).unwrap()), "{name}");
            }
            broker::disconnect(BrokerId::from_id(id).unwrap());
        }
        broker::set_transport(Some(Arc::new(Shell)));
        for d in &diffs {
            println!("{d}");
        }
        assert!(diffs.is_empty(), "{} differences: {:?}", diffs.len(), diffs.iter().take(8).collect::<Vec<_>>());
    }
}
