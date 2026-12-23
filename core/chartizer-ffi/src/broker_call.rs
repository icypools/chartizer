//! Settings > Data Sources, for every app: brokerage accounts as read-only market-data sources
//! (`chartizer_data::broker`) and the FRED key. The shell keeps each secret (an opaque string under an account name) in
//! the OS's secure store only (Keychain, libsecret, Credential Manager, Android Keystore) and passes them in at start;
//! nothing here writes a secret to disk or logs it, and the MCP control layer has no function that reads one.
//!
//! What the apps have in common in every answer: `saves` (`[{"account","secret": string | null}]`: write each to the
//! secure store, null deletes the item) and `version` (moves when something shown changed). With `localDir` the core
//! reads and writes the order and on / off in its prefs.json; without it (the Mac and iPhone, whose prefs.json is held
//! in memory) they come back as `prefs` (key: value, null removes it) with `on` (the brokers in use), and go in with
//! `brokerOrder` {"order","off"}.
//!
//! - `brokerStores` → `{"service","accounts": [name…]}`: the secure-store items to read at start.
//! - `brokerLoad` {"stored": {account: secret}, "fakeEnded"?} → list. `fakeEnded` (a debug hook): a broker id, with
//!   ":dismissed" for the closed prompt, that gets a dummy sign-in the broker ended (never saved).
//! - `brokerList` → `{"sources": [row…],"issuesUrl"}` (broker/mod.rs `sources_json`): a row has its `name`, `status`
//!   {"label","tone" ("good" | "bad" | "plain")}, its form's `fields`, and what shows: `switchable`, `setUp`,
//!   `reconnect`, `signingIn` (the code field), `canUp`, `canDown`, `available`.
//! - `brokerDo` {"broker","act","values"?,"code"?}, off the UI thread (it may wait for the network): "connect" (a key or
//!   gateway broker, or the first half of a browser sign-in: the core knows which), "reconnect" (with the keys already
//!   saved), "finish" (what the broker's page gave back), "test", "disconnect". The answer says what to do next:
//!   `message` to show, `failed`, `open` (a page for the system browser), `paste` with `codeLabel` (show the code field),
//!   `form` (open Settings → Data Sources), `tick` (run brokerTick now), `done` (the list changed: `list` has it, the
//!   broker's row with the `message`).
//! - `brokerSaveFailed` {"broker"?,"reason"}: the secure store refused the last answer's `saves`: the answer to show
//!   in its place (without a broker: the FRED key's).
//! - `brokerSetEnabled` {"broker","enabled"}, `brokerMove` {"broker","delta"}, `brokerResetOrder` → list. Switching on a
//!   broker that isn't connected is refused (`problem`); Reset: the shipped order, every broker off.
//! - `brokerTick` → `nextTick` (seconds) and the prompt: the keep-alive (broker/reconnect.rs: E*TRADE's renewal, IBKR's
//!   tickle, a gateway reconnect noticed). Off the UI thread, at start (after brokerLoad) and after each `nextTick`.
//! - `brokerPrompt` → `{"prompt": null | {"broker","text","button"},"warning": string | null,"nextPoll": seconds}`:
//!   the one "Reconnect <broker>" bar to show now; `warning` ("E*TRADE not connected") once it was closed, for the
//!   chart's source label. `brokerDismissPrompt` {"broker"}: closed until the broker ends a later sign-in.
//! - `sourceLabel` {"symbol","recent"?} → `{"label"}`: the chart's source label (chartizer_data::source), or null;
//!   `recent`: at most a second old (for a label painted with the charts).
//! - `brokerSocket` {"message"?,"since","quiet","got"} → `{"keep","done","refused"?}`: tastytrade's candle socket on the
//!   Mac and iPhone (tastytrade.rs `dxlink::step`).

use chartizer_data::broker::{self, reconnect, tastytrade::dxlink, BrokerId, Creds};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const STORE_SERVICE: &str = "Chartizer";
/// Where Chartizer kept the Tradier token before brokers had an item each.
const OLD_TRADIER: &str = "tradier";

fn store_account(b: BrokerId) -> String {
    format!("broker.{}", b.id())
}

pub(crate) fn platform(v: &Value) -> &str {
    v["platform"].as_str().unwrap_or(match std::env::consts::OS {
        "macos" => "mac",
        os => os,
    })
}

fn mobile(v: &Value) -> bool {
    matches!(platform(v), "ios" | "android")
}

fn list(v: &Value) -> Value {
    let mut l = broker::sources_json(mobile(v));
    for r in l["sources"].as_array_mut().into_iter().flatten() {
        if let Some(why) = r["id"].as_str().and_then(BrokerId::from_id).and_then(|b| refused(&store_account(b))) {
            r["message"] = json!(why);
        }
    }
    l
}

/// The core holds the person's files (docs_call.rs `open`).
fn held(v: &Value) -> bool {
    dir(v).is_none() && chartizer_core::docs::dir().is_some()
}

fn dir(v: &Value) -> Option<&Path> {
    v["localDir"].as_str().filter(|d| !d.is_empty()).map(Path::new)
}

/// The order and switches among the preferences the core holds.
pub(crate) fn save() {
    crate::docs_call::set_prefs(&Value::Object(broker::order_prefs()));
}

/// The order and switches into prefs.json, for a shell that lets the core write it.
fn saved(v: &Value) -> Option<String> {
    if held(v) {
        save();
        return None;
    }
    dir(v).and_then(|d| broker::save_order(d).err()).map(|e| e.to_string())
}

/// The list after a change to it. Refused or not saved: why, in `problem` and in the row of the broker it was about, which
/// opens to show it (`refused`).
fn saved_list(v: &Value, problem: Option<String>) -> Value {
    let Some(e) = problem.or(saved(v)) else { return list(v) };
    let mut out = list(v);
    for r in out["sources"].as_array_mut().into_iter().flatten().filter(|r| r["id"] == v["broker"]) {
        (r["message"], r["refused"]) = (json!(e), json!(true));
    }
    out["problem"] = json!(e);
    out
}

pub(crate) fn prompt(v: &Value) -> Value {
    json!({"prompt": broker::reconnect_prompt(mobile(v)), "warning": broker::disconnected_warning(mobile(v)), "nextPoll": 3})
}

/// The credentials the core changed.
pub(crate) fn secrets() -> Vec<Value> {
    broker::take_saves().into_iter().map(|(b, c)| json!({"account": store_account(b), "secret": c.to_json_string()})).collect()
}

/// What the app's secure store refused, by account: said in the row it is about until its next step.
static REFUSED: std::sync::Mutex<std::collections::BTreeMap<String, String>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

pub(crate) fn refused(account: &str) -> Option<String> {
    REFUSED.lock().unwrap_or_else(|e| e.into_inner()).get(account).cloned()
}

pub(crate) fn refuse(account: &str, reason: Option<&str>) {
    let mut r = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    match reason {
        Some(why) => _ = r.insert(account.into(), format!("{}: {why}", chartizer_core::settings_ui::data_words(platform(&Value::Null))["saveFailed"].as_str().unwrap_or(""))),
        None => _ = r.remove(account),
    }
}

/// What every answer carries: the credentials the core changed, and what a shell shows or keeps of the hub.
pub(crate) fn state(v: &Value) -> Map<String, Value> {
    let mut m = Map::from_iter([("version".to_string(), json!(broker::version()))]);
    if held(v) {
        return m;
    }
    m.insert("saves".into(), json!(secrets()));
    if dir(v).is_none() {
        m.insert("prefs".into(), Value::Object(broker::order_prefs()));
        m.insert("on".into(), json!(broker::order().into_iter().filter(|b| broker::is_on(*b)).map(|b| b.id()).collect::<Vec<_>>()));
    }
    m
}

/// The list with `message` in the broker's row.
fn list_saying(v: &Value, b: BrokerId, message: &Value) -> Value {
    let mut l = list(v);
    for r in l["sources"].as_array_mut().into_iter().flatten().filter(|r| r["id"] == b.id()) {
        r["message"] = message.clone();
    }
    l
}

/// The secure store refused: what was connected works until the app quits.
fn save_failed(v: &Value, b: Option<BrokerId>) -> Value {
    let words = chartizer_core::settings_ui::data_words(platform(v));
    let message = json!(format!("{}: {}", words["saveFailed"].as_str().unwrap_or(""), v["reason"].as_str().unwrap_or("")));
    let mut out = match b {
        Some(b) => json!({"done": true, "list": list_saying(v, b, &message)}),
        None => crate::fred_call::status(v),
    };
    out["message"] = message;
    out["failed"] = json!(true);
    out
}

/// One step of connecting, reconnecting, testing or disconnecting.
fn act(v: &Value, b: BrokerId) -> Value {
    let empty = Map::new();
    let values = v["values"].as_object().unwrap_or(&empty);
    let mut secret = None;
    let connected = |c: broker::Connected, secret: &mut Option<Value>| {
        *secret = Some(json!(c.creds.to_json_string()));
        json!({"message": c.message, "done": true})
    };
    // A page to open, then a code to paste, a wait for the gateway, or Settings' form.
    let page = |r: Value| {
        let finish = r["finish"].as_str().unwrap_or("paste");
        json!({"message": r["prompt"], "open": r["authorizeUrl"], "paste": finish == "paste", "codeLabel": r["codeLabel"], "form": finish == "form", "tick": finish == "auto"})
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
    // A connection switched the broker on: saved with the order.
    broker::take_switched_on();
    refuse(&store_account(b), None);
    if secret.is_some() {
        saved(v);
    }
    if out["done"] == true {
        out["list"] = list_saying(v, b, &out["message"]);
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
    if let Some(d) = dir(v) {
        broker::load_order(d);
    }
    let stored = |a: &str| v["stored"][a].as_str().filter(|s| !s.is_empty());
    for b in BrokerId::ALL {
        let mut c = stored(&store_account(b)).map(Creds::parse);
        if let (BrokerId::Tradier, None, Some(old)) = (b, c.as_ref().and_then(|c| c.get("token")), stored(OLD_TRADIER)) {
            c = Some(Creds::default().with("token", old));
        }
        broker::set_credential(b, c);
    }
    chartizer_data::fred::set_key(stored(crate::fred_call::STORE_ACCOUNT));
    if let Some((id, rest)) = v["fakeEnded"].as_str().map(|s| s.split_once(':').unwrap_or((s, ""))) {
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
    let mut out = answer(v);
    for (k, x) in state(v) {
        // An act's own save goes last: it is the newer one.
        match (k.as_str(), out["saves"].as_array().cloned()) {
            ("saves", Some(mine)) => out["saves"] = json!(x.as_array().into_iter().flatten().filter(|s| !mine.iter().any(|m| m["account"] == s["account"])).chain(&mine).collect::<Vec<_>>()),
            _ => out[k] = x,
        }
    }
    out
}

/// Settings' reset: the shipped order, every broker off, saved in the app's folder.
pub(crate) fn reset_order(dir: &str) {
    let held = chartizer_core::docs::dir().is_some_and(|d| d == Path::new(dir));
    answer(&json!({"fn": "brokerResetOrder", "localDir": (!held).then_some(dir)}));
}

fn answer(v: &Value) -> Value {
    let b = v["broker"].as_str().and_then(BrokerId::from_id);
    let need = |f: &dyn Fn(BrokerId) -> Value| match b {
        Some(b) => f(b),
        None => json!({"message": format!("Unknown broker {}", v["broker"]), "failed": true}),
    };
    match v["fn"].as_str().unwrap_or("") {
        "brokerStores" => {
            let mut a: Vec<String> = BrokerId::ALL.iter().map(|b| store_account(*b)).collect();
            a.extend([OLD_TRADIER.to_string(), crate::fred_call::STORE_ACCOUNT.to_string()]);
            json!({"service": STORE_SERVICE, "accounts": a})
        }
        "brokerLoad" => {
            let r = load(v);
            if held(v) {
                crate::watch::brokers();
            }
            r
        }
        "brokerList" => {
            if let Some(d) = dir(v) {
                broker::load_order(d);
            }
            list(v)
        }
        "brokerOrder" => {
            let ids = |k: &str| -> Vec<String> { chartizer_core::texts(&v[k]) };
            broker::set_order(broker::normalize_order(&ids("order")), ids("off").iter().filter_map(|x| BrokerId::from_id(x)).collect());
            json!({})
        }
        "brokerDo" => need(&|b| act(v, b)),
        "brokerSaveFailed" => save_failed(v, b),
        "brokerSetEnabled" => need(&|b| {
            let e = broker::set_enabled(b, v["enabled"].as_bool().unwrap_or(true)).err();
            saved_list(v, e)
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
            saved_list(v, None)
        }),
        "brokerResetOrder" => {
            broker::reset_order();
            saved_list(v, None)
        }
        "sourceLabel" => {
            let read = if v["recent"] == true { chartizer_data::source::label_recent } else { chartizer_data::source::label };
            json!({"label": read(v["symbol"].as_str().unwrap_or("").trim())})
        }
        "brokerTick" => {
            let next = broker::tick();
            // A gateway reconnect switched the broker on again: saved with the order.
            if !broker::take_switched_on().is_empty() {
                saved(v);
            }
            let mut out = prompt(v);
            out["nextTick"] = json!(next);
            out
        }
        "brokerPrompt" => prompt(v),
        "brokerDismissPrompt" => need(&|b| {
            broker::dismiss_prompt(b);
            prompt(v)
        }),
        "brokerSocket" => {
            let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let m = v["message"].as_str().map(|s| serde_json::from_str::<Value>(s).unwrap_or_default());
            let s = dxlink::step(m.as_ref(), n("since"), n("quiet"), v["got"] == true);
            json!({"keep": s == dxlink::Step::Keep, "done": s == dxlink::Step::Done, "refused": (s == dxlink::Step::Refused).then_some(dxlink::REFUSED)})
        }
        other => json!({"message": format!("unknown fn {other}"), "failed": true}),
    }
}
