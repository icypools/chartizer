//! Settings > Data Sources, for every app: brokerage accounts as read-only market-data sources
//! (`chartizer_data::broker`) and the FRED key. The app keeps each secret (an opaque string under an account name) in
//! the OS's secure store only (Keychain, libsecret, Credential Manager, Android Keystore) and passes them in at start;
//! nothing here writes a secret to disk or logs it, and the MCP control layer has no function that reads one.
//!
//! A secret to write comes with the next `wait` ({"secrets": [{"account","secret": string | null}]}, null deletes the item;
//! watch.rs), and what the store refused goes back with `secretFailed`. The order and on / off are among the preferences.
//!
//! - `brokerStores` → `{"service","accounts": [name…]}`: the secure-store items to read at start (none with generated data).
//! - `brokerLoad` {"stored": {account: secret}} → list. CHARTIZER_FAKE_ENDED (a debug hook): a broker id, with
//!   ":dismissed" for the closed prompt, that gets a dummy sign-in the broker ended (never saved).
//! - `brokerList` → `{"sources": [row…],"issuesUrl"}` (broker/mod.rs `sources_json`): a row has its `name`, `status`
//!   {"label","tone" ("good" | "bad" | "plain")}, its form's `fields` (`placeholder`: what a field left empty stands for),
//!   what shows (`switchable`, `switchTip`, `canUp`, `canDown`, `available`), and `step`, where connecting it stands.
//! - `brokerStep` {"broker"} → a row's step: {"message","busy" (its buttons wait),"code": the label of the field for what
//!   the broker's page gives back | null,"buttons": [{"id","label","look": "main" | "danger" | null,"folded": it shows
//!   while the row is folded too}],"opens": there is something to read or fill in, the row unfolds}. The page
//!   "broker/<id>" reads otherwise when it moved on, "sources" when the list did (what was typed in a form is used then).
//! - `brokerDo` {"broker","act": a button's id, or "finish" with what the page gave back,"values"?: the form as it was filled
//!   in (a field left alone may be missing or empty),"code"?}, off the UI thread (it may wait for the network). The answer is what
//!   only the app can do: `open` a page in the system browser ("noPage" when it couldn't), or the `form` in Settings →
//!   Data Sources; `failed` and the `message` are in the step too.
//! - `brokerSetEnabled` {"broker","enabled"}, `brokerMove` {"broker","delta"}, `brokerResetOrder` → list. Switching on a
//!   broker that isn't connected is refused (`problem`); Reset: the shipped order, every broker off.
//! - `brokerPrompt` → {"prompt": null | {"broker","text","busy","button" | null,"code" | null}}: the one "Reconnect
//!   <broker>" bar to show now (its button is "reconnect"; the code field takes its place). `brokerDismissPrompt`
//!   {"broker"}: closed until the broker ends a later sign-in; the chart's source label warns meanwhile (pages.rs
//!   `chartSource`).

use chartizer_core::lock;
use chartizer_data::broker::{self, reconnect, BrokerId, Creds};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const STORE_SERVICE: &str = "Chartizer";
/// Where Chartizer kept the Tradier token before brokers had an item each.
const OLD_TRADIER: &str = "tradier";

const ACCOUNT: &str = "broker.";

fn store_account(b: BrokerId) -> String {
    format!("{ACCOUNT}{}", b.id())
}

fn mobile(v: &Value) -> bool {
    matches!(chartizer_core::platform(v), "ios" | "android")
}

/// What the last step of connecting a broker said, and whether one is under way.
struct Step {
    text: String,
    busy: bool,
    at: Instant,
}
static STEPS: Mutex<BTreeMap<&'static str, Step>> = Mutex::new(BTreeMap::new());
/// How long it is shown (as long as a sign-in is waited for).
const SHOWN: Duration = Duration::from_secs(15 * 60);

fn say(b: BrokerId, text: &str, busy: bool) {
    lock(&STEPS).insert(b.id(), Step { text: text.into(), busy, at: Instant::now() });
    crate::windows::tell_page(format!("broker/{}", b.id()));
    crate::windows::tell(|n| n.brokers = true);
}

/// (text, busy) of a broker's step.
fn said(id: &str) -> (String, bool) {
    if let Some(why) = refused(&format!("{ACCOUNT}{id}")) {
        return (why, false);
    }
    lock(&STEPS).get(id).filter(|s| s.busy || s.at.elapsed() < SHOWN).map(|s| (s.text.clone(), s.busy)).unwrap_or_default()
}

fn list(v: &Value) -> Value {
    let mut l = broker::sources_json(mobile(v));
    for r in l["sources"].as_array_mut().into_iter().flatten() {
        let (text, busy) = said(r["id"].as_str().unwrap_or(""));
        let opens = !text.is_empty() || !r["code"].is_null();
        r["step"] = json!({"message": text, "busy": busy, "code": r["code"].take(), "buttons": r["buttons"].take(), "opens": opens});
    }
    l
}

fn step(v: &Value) -> Value {
    list(v)["sources"].as_array_mut().into_iter().flatten().find(|r| r["id"] == v["broker"]).map(|r| r["step"].take()).unwrap_or_default()
}

/// The Data Sources page reads otherwise.
pub(crate) fn tell_page() {
    crate::windows::tell_page("sources".into());
}

/// The order and switches among the preferences.
fn save() {
    crate::docs_call::set_prefs(&Value::Object(broker::order_prefs()));
}

/// Brokers a sign-in elsewhere brought back (IBKR's gateway): switched on with them.
pub(crate) fn back_on(l: &[BrokerId]) {
    if !l.is_empty() {
        l.iter().for_each(|b| say(*b, "", false));
        save();
        tell_page();
    }
}

/// The list after a change to it.
fn saved_list(v: &Value) -> Value {
    save();
    tell_page();
    list(v)
}

pub(crate) fn prompt(v: &Value) -> Value {
    let mut p = broker::reconnect_prompt(mobile(v)).unwrap_or_default();
    if p.is_object() {
        let (text, busy) = said(p["broker"].as_str().unwrap_or(""));
        p["busy"] = json!(busy);
        if !text.is_empty() {
            p["text"] = json!(text);
        }
    }
    json!({"prompt": p})
}

/// "E*TRADE not connected", once its prompt was closed.
pub(crate) fn warning() -> Option<String> {
    broker::disconnected_warning(mobile(&Value::Null))
}

/// The credentials the core changed.
pub(crate) fn secrets() -> Vec<Value> {
    broker::take_saves().into_iter().map(|(b, c)| json!({"account": store_account(b), "secret": c.to_json_string()})).collect()
}

/// What the app's secure store refused, by account: said in the row it is about until its next step.
static REFUSED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub(crate) fn refused(account: &str) -> Option<String> {
    lock(&REFUSED).get(account).cloned()
}

pub(crate) fn refuse(account: &str, reason: Option<&str>) {
    let mut r = lock(&REFUSED);
    match reason {
        Some(why) => _ = r.insert(account.into(), format!("{}: {why}", word("saveFailed"))),
        None => _ = r.remove(account),
    }
    crate::windows::tell_page(account.strip_prefix(ACCOUNT).map_or("sources".into(), |b| format!("broker/{b}")));
}

fn word(key: &str) -> String {
    chartizer_core::settings_ui::data_words(chartizer_core::platform(&Value::Null))[key].as_str().unwrap_or("").into()
}

/// One step of connecting, reconnecting, testing or disconnecting.
fn act(v: &Value, b: BrokerId) -> Value {
    if v["act"] == "noPage" {
        say(b, &word("noPage"), false);
        return json!({});
    }
    let mut values = v["values"].as_object().cloned().unwrap_or_default();
    // A field left alone holds what it shows.
    for f in b.fields().iter().filter(|f| !f.placeholder.is_empty()) {
        if values.get(f.key).and_then(Value::as_str).is_none_or(|t| t.trim().is_empty()) {
            values.insert(f.key.into(), json!(f.placeholder));
        }
    }
    let values = &values;
    refuse(&store_account(b), None);
    say(b, &word(if v["act"] == "test" { "testing" } else { "working" }), true);
    let mut secret = None;
    let connected = |c: broker::Connected, secret: &mut Option<Value>| {
        *secret = Some(json!(c.creds.to_json_string()));
        json!({"message": c.message, "done": true})
    };
    // A page to open, then a code to paste, a wait for the gateway, or Settings' form.
    let page = |r: Value| {
        let finish = r["finish"].as_str().unwrap_or("paste");
        json!({"message": r["prompt"], "open": r["authorizeUrl"], "form": finish == "form"})
    };
    let r = match v["act"].as_str().unwrap_or("") {
        "connect" if b.flow().in_browser() => broker::begin_oauth(b, values).map(page),
        "connect" => broker::connect(b, values).map(|c| connected(c, &mut secret)),
        "reconnect" => broker::begin_reconnect(b).map(page),
        "finish" => broker::finish_oauth(b, v["code"].as_str().unwrap_or("")).map(|c| connected(c, &mut secret)),
        "test" => broker::test(b).map(|m| json!({"message": m, "done": true})),
        "disconnect" => {
            broker::disconnect(b);
            secret = Some(Value::Null);
            Ok(json!({"message": "", "done": true}))
        }
        other => Ok(json!({"message": format!("unknown act {other}"), "failed": true})),
    };
    // A failed test changes the status it shows; any other failure leaves the form as it was typed.
    let testing = v["act"] == "test";
    let mut out = r.unwrap_or_else(|e| json!({"message": e.to_string(), "failed": true, "done": testing}));
    say(b, out["message"].as_str().unwrap_or(""), false);
    // A connection switched the broker on: saved with the order.
    broker::take_switched_on();
    if secret.is_some() {
        save();
    }
    if out.as_object_mut().and_then(|o| o.remove("done")) == Some(json!(true)) {
        tell_page();
    }
    if let Some(s) = secret {
        out["saves"] = json!([{"account": store_account(b), "secret": s}]);
        if b == BrokerId::Tradier {
            out["saves"].as_array_mut().unwrap().push(json!({"account": OLD_TRADIER, "secret": null}));
        }
    }
    out
}

fn load(v: &Value) -> Value {
    let stored = |a: &str| v["stored"][a].as_str().filter(|s| !s.is_empty());
    for b in BrokerId::ALL {
        let mut c = stored(&store_account(b)).map(Creds::parse);
        if let (BrokerId::Tradier, None, Some(old)) = (b, c.as_ref().and_then(|c| c.get("token")), stored(OLD_TRADIER)) {
            c = Some(Creds::default().with("token", old));
        }
        broker::set_credential(b, c);
    }
    chartizer_data::fred::set_key(stored(crate::fred_call::STORE_ACCOUNT));
    let fake = std::env::var("CHARTIZER_FAKE_ENDED").unwrap_or_default();
    if let Some((id, rest)) = Some(fake.split_once(':').unwrap_or((&fake, ""))) {
        if let Some(b) = BrokerId::from_id(id) {
            let mut c = b.fields().iter().fold(Creds::default(), |c, f| c.with(f.key, "dummy"));
            for k in ["token", "tokenSecret", "refreshToken"] {
                c.set(k, "dummy");
            }
            c = c.with("gateway", "https://localhost:5000").with(reconnect::ENDED, "1");
            if rest == "dismissed" {
                c.set(reconnect::DISMISSED, "1");
            }
            broker::set_credential(b, Some(c));
        }
    }
    list(v)
}

pub fn call(v: &Value) -> Value {
    let b = v["broker"].as_str().and_then(BrokerId::from_id);
    let need = |f: &dyn Fn(BrokerId) -> Value| match b {
        Some(b) => f(b),
        None => json!({"message": format!("Unknown broker {}", v["broker"]), "failed": true}),
    };
    match v["fn"].as_str().unwrap_or("") {
        "brokerStores" => {
            let mut a: Vec<String> = BrokerId::ALL.iter().map(|b| store_account(*b)).collect();
            a.extend([OLD_TRADIER.to_string(), crate::fred_call::STORE_ACCOUNT.to_string()]);
            json!({"service": STORE_SERVICE, "accounts": if crate::demo() { vec![] } else { a }})
        }
        "brokerLoad" => {
            let r = load(v);
            crate::watch::brokers();
            r
        }
        "brokerList" => list(v),
        "brokerStep" => step(v),
        "brokerDo" => need(&|b| act(v, b)),
        "brokerSetEnabled" => need(&|b| {
            let e = broker::set_enabled(b, v["enabled"].as_bool().unwrap_or(true)).err();
            // Refused: why, in its row, which opens to show it.
            say(b, e.as_deref().unwrap_or(""), false);
            let mut out = saved_list(v);
            out["problem"] = json!(e);
            out
        }),
        "brokerMove" => need(&|b| {
            let mut o = broker::order();
            // The neighbour in the "Connected" section (only those are ranked).
            let shown: Vec<BrokerId> = broker::ranked().into_iter().filter(|x| !mobile(v) || x.desktop_only().is_none()).collect();
            let at = |x: &BrokerId, l: &[BrokerId]| l.iter().position(|y| y == x);
            let to = at(&b, &shown).and_then(|i| usize::try_from(i as i64 + v["delta"].as_i64().unwrap_or(0)).ok()).and_then(|j| shown.get(j));
            if let (Some(a), Some(c)) = (at(&b, &o), to.and_then(|t| at(t, &o))) {
                o.swap(a, c);
            }
            broker::set_order(o, broker::disabled());
            saved_list(v)
        }),
        "brokerResetOrder" => {
            broker::reset_order();
            saved_list(v)
        }
        "brokerPrompt" => prompt(v),
        "brokerDismissPrompt" => need(&|b| {
            broker::dismiss_prompt(b);
            prompt(v)
        }),
        other => json!({"message": format!("unknown fn {other}"), "failed": true}),
    }
}

#[cfg(test)]
mod tests {
    use chartizer_data::broker::http::Req;
    use chartizer_data::broker::{self, BrokerId};
    use serde_json::{json, Value};
    use std::sync::Arc;

    fn call(v: Value) -> Value {
        super::call(&v)
    }

    fn sha8(s: &str) -> String {
        let d = ring_digest(s);
        format!("<h:{}>", d[..4].iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    fn ring_digest(s: &str) -> Vec<u8> {
        // SHA-256 through the data crate's dependency (no new one here).
        chartizer_data::broker::oauth::sha256(s.as_bytes())
    }

    /// The recorder's masking.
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
    /// (fixtures/broker/swift-recorded.json, "signIns"): what the app keeps in its secure store comes from these answers. The hub takes
    /// the time itself, so the saved times are only checked to be there.
    #[test]
    fn sign_in_steps_match_the_recorded_swift_flows() {
        let _state = crate::test_state();
        use chartizer_data::broker::http::Fake;
        let p = format!("{}/../chartizer-data/tests/fixtures/broker/swift-recorded.json", env!("CARGO_MANIFEST_DIR"));
        let rec: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let hub = |act: &str, mut v: Value| {
            (v["fn"], v["act"]) = (json!("brokerDo"), json!(act));
            call(v)
        };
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
                for (k, want) in c["after"][id]["values"].as_object().into_iter().flatten().filter(|(k, x)| **x != json!("") && *k != "tokenDay") {
                    let got = &saved[k];
                    let time = ["lastUse", "refreshIssued"].contains(&k.as_str());
                    if if time { !got.is_string() } else { got != want } {
                        diffs.push(format!("{name} {k}: swift {want} | rust {got}"));
                    }
                }
                assert!(broker::is_on(BrokerId::from_id(id).unwrap()), "{name}");
            }
            broker::disconnect(BrokerId::from_id(id).unwrap());
        }
        broker::set_transport(None);
        for d in &diffs {
            println!("{d}");
        }
        assert!(diffs.is_empty(), "{} differences: {:?}", diffs.len(), diffs.iter().take(8).collect::<Vec<_>>());
    }
}
