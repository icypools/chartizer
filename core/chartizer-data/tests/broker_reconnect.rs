//! Sign-ins that end (broker/reconnect.rs), offline with recorded answers and dummy values: the end known from the
//! broker's answer (never a clock), the keep-alive's renewal schedule, one prompt per end and its dismissal, no request
//! while a sign-in has ended (Yahoo serves, the label says so), and the broker back on by itself after a reconnect.

use chartizer_data::broker::http::{sign_in_refused, Fake};
use chartizer_data::broker::{self, reconnect, *};
use std::sync::Arc;

/// The tests share the broker hub and its transport: they take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/broker/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64()
}

fn fresh_hub() {
    for b in BrokerId::ALL {
        disconnect(b);
    }
    set_order(DEFAULT_ORDER.to_vec(), Default::default());
    take_switched_on();
    take_saves();
}

fn net(f: Fake) -> Arc<Fake> {
    let f = Arc::new(f);
    broker::set_transport(Some(f.clone()));
    f
}

/// A connected E*TRADE (dummy values) whose token was last used `idle` seconds ago.
fn etrade(idle: f64) -> Creds {
    Creds::default()
        .with("consumerKey", "dummy-ck")
        .with("consumerSecret", "dummy-cs")
        .with("sandbox", "1")
        .with("token", "dummy-access")
        .with("tokenSecret", "dummy-access-secret")
        .with("lastUse", ((now() - idle) as i64).to_string())
}

fn urls(f: &Fake) -> Vec<String> {
    f.requests().iter().map(|r| r.url.clone()).collect()
}

#[test]
fn the_end_comes_from_the_brokers_answer() {
    let _s = serial();
    // OAuth 1's problem codes and plain 401s are a refused sign-in; other errors aren't.
    assert_eq!(sign_in_refused(401, "oauth_problem=token_expired").as_deref(), Some("the broker ended the sign-in (token_expired)"));
    assert_eq!(sign_in_refused(401, "").as_deref(), Some("the broker refused the sign-in (401)"));
    assert_eq!(sign_in_refused(400, "oauth_problem=token_rejected&x=1").as_deref(), Some("the broker ended the sign-in (token_rejected)"));
    assert_eq!(sign_in_refused(400, r#"{"Error":{"code":1021,"message":"Invalid user id."}}"#), None);
    assert_eq!(sign_in_refused(500, "oauth_problem=timestamp_refused"), None, "not about the token");
    assert_eq!(sign_in_refused(200, "{}"), None);
    assert!(!sign_in_refused(401, "oauth_problem=token_expired&oauth_token=SECRET").unwrap().contains("SECRET"), "the body is never echoed");

    // A connected E*TRADE with a token used a minute ago: still connected whatever the date or tokenDay says (no clock).
    fresh_hub();
    set_credential(BrokerId::Etrade, Some(etrade(60.0).with("tokenDay", "2001-01-01")));
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::Connected);
    assert!(is_on(BrokerId::Etrade), "connected, never switched off");

    // E*TRADE refuses the quote and the renewal: the sign-in has ended.
    let f = net(Fake::new().on("/oauth/renew_access_token", 401, "oauth_problem=token_expired").on("/v1/market/quote/", 401, "oauth_problem=token_expired"));
    assert!(route_quotes(&["AAPL".into()]).is_empty(), "Yahoo serves");
    assert_eq!(urls(&f).len(), 2, "the quote, one renewal: {:?}", urls(&f));
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::NeedsReconnect);
    assert!(!is_on(BrokerId::Etrade) && !is_connected(BrokerId::Etrade));
    // Kept in the credential for the secure store, so a restart knows without asking E*TRADE.
    let saves = take_saves();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].1.get(reconnect::ENDED), Some("1"));
    set_credential(BrokerId::Etrade, Some(saves[0].1.clone()));
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::NeedsReconnect, "after a restart");
    let row = sources_json(false)["sources"].as_array().unwrap().iter().find(|r| r["id"] == "etrade").unwrap().clone();
    assert_eq!(row["signIn"], "needsReconnect");
    assert_eq!(row["buttons"][0], serde_json::json!({"id": "reconnect", "label": "Reconnect E*TRADE", "look": "main", "folded": true}));
    assert!(!row.to_string().contains("dummy-access"), "no token in the list");

    // Never connected and connected are told apart from "connected before".
    assert_eq!(sign_in_state(BrokerId::Tradier), SignIn::NeverConnected);
    assert_eq!(SignIn::of(&Status::Failed("x".into())), SignIn::Connected, "a failed request isn't an ended sign-in");

    // A network failure or a server error isn't an end.
    fresh_hub();
    set_credential(BrokerId::Etrade, Some(etrade(60.0)));
    net(Fake::new().on("/v1/market/quote/", 503, "busy"));
    route_quotes(&["AAPL".into()]);
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::Connected);
    net(Fake::new());
    route_quotes(&["AAPL".into()]);
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::Connected);
    fresh_hub();
    broker::set_transport(None);
}

#[test]
fn keep_alive_renews_on_schedule() {
    let _s = serial();
    // E*TRADE inactivates a token after two idle hours: renewed at 90 minutes, not before.
    assert!(!etrade::renew_due(1000.0, 1000.0 + 89.0 * 60.0));
    assert!(etrade::renew_due(1000.0, 1000.0 + 90.0 * 60.0));
    assert!(etrade::renew_due(0.0, 1_800_000_000.0), "never used");

    // Used 10 minutes ago: the tick asks nothing.
    fresh_hub();
    let f = net(Fake::new().on("/oauth/renew_access_token", 200, "Access Token has been renewed"));
    set_credential(BrokerId::Etrade, Some(etrade(600.0)));
    assert_eq!(tick(), reconnect::TICK);
    assert!(f.requests().is_empty());

    // Idle 91 minutes: one renewal, noted (the shell saves the last use), and the next tick asks nothing.
    set_credential(BrokerId::Etrade, Some(etrade(91.0 * 60.0)));
    tick();
    assert_eq!(urls(&f), vec!["https://apisb.etrade.com/oauth/renew_access_token".to_string()]);
    let saves = take_saves();
    assert_eq!(saves.len(), 1, "the last use, saved");
    assert!(saves[0].1.get("lastUse").unwrap().parse::<f64>().unwrap() > now() - 60.0);
    tick();
    assert_eq!(f.requests().len(), 1);
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::Connected);

    // A broker the person switched off isn't kept alive (no request).
    set_credential(BrokerId::Etrade, Some(etrade(91.0 * 60.0)));
    set_enabled(BrokerId::Etrade, false).unwrap();
    tick();
    assert_eq!(f.requests().len(), 1);
    set_enabled(BrokerId::Etrade, true).unwrap();

    // The renewal refused (midnight Eastern passed): ended, by E*TRADE's answer.
    let f = net(Fake::new().on("/oauth/renew_access_token", 401, "oauth_problem=token_expired"));
    tick();
    assert_eq!(f.requests().len(), 1);
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::NeedsReconnect);
    tick();
    assert_eq!(f.requests().len(), 1, "no more requests once it has ended");

    // IBKR: the gateway tickled and checked each tick; signed out there is the end.
    fresh_hub();
    let f = net(Fake::new().on("/tickle", 200, "{}").on("/iserver/auth/status", 200, r#"{"authenticated": true, "connected": true}"#));
    set_credential(BrokerId::Ibkr, Some(Creds::default().with("gateway", "https://localhost:5000")));
    tick();
    let u = urls(&f);
    assert_eq!(u, vec!["https://localhost:5000/v1/api/tickle".to_string(), "https://localhost:5000/v1/api/iserver/auth/status".to_string()]);
    assert!(!u.iter().any(|x| x.contains("ssodh") || x.contains("reauthenticate")), "never starts a brokerage session itself");
    net(Fake::new().on("/tickle", 200, "{}").on("/iserver/auth/status", 200, r#"{"authenticated": false, "connected": true}"#));
    tokens().clear_prefix("ibkr:");
    tick();
    assert_eq!(sign_in_state(BrokerId::Ibkr), SignIn::NeedsReconnect);
    // The gateway not running is no end.
    fresh_hub();
    net(Fake::new());
    set_credential(BrokerId::Ibkr, Some(Creds::default().with("gateway", "https://localhost:5000")));
    tick();
    assert_eq!(sign_in_state(BrokerId::Ibkr), SignIn::Connected);

    // Schwab, tastytrade, Tradier and Alpaca need nothing between requests.
    fresh_hub();
    let f = net(Fake::new());
    set_credential(BrokerId::Schwab, Some(Creds::default().with("appKey", "k").with("appSecret", "s").with("refreshToken", "r")));
    set_credential(BrokerId::Tastytrade, Some(Creds::default().with("clientSecret", "s").with("refreshToken", "r")));
    set_credential(BrokerId::Tradier, Some(Creds::default().with("token", "t")));
    set_credential(BrokerId::Alpaca, Some(Creds::default().with("keyID", "k").with("secret", "s")));
    tick();
    assert!(f.requests().is_empty());
    fresh_hub();
    broker::set_transport(None);
}

#[test]
fn one_prompt_per_end_and_dismissal() {
    let _s = serial();
    fresh_hub();
    assert!(reconnect_prompt(false).is_none(), "nothing connected: no prompt");
    set_credential(BrokerId::Etrade, Some(etrade(60.0)));
    assert!(reconnect_prompt(false).is_none(), "connected: no prompt");

    // The end: one prompt, saying what serves meanwhile.
    net(Fake::new().on("/oauth/renew_access_token", 401, "").on("/v1/market/quote/", 401, ""));
    route_quotes(&["AAPL".into()]);
    let p = reconnect_prompt(false).unwrap();
    assert_eq!(disconnected_warning(false), None, "the prompt says it until it is closed");
    assert_eq!(p["broker"], "etrade");
    assert_eq!(p["button"], "Reconnect E*TRADE");
    assert!(p["code"].is_null(), "{p}");
    assert!(p["text"].as_str().unwrap().contains("Yahoo fills in"), "{p}");
    assert_eq!(reconnect_prompt(true).unwrap()["broker"], "etrade", "the phones too");

    // Dismissed: closed until the next end, across a restart (kept in the credential).
    take_saves();
    dismiss_prompt(BrokerId::Etrade);
    assert!(reconnect_prompt(false).is_none());
    let saved = take_saves().pop().unwrap().1;
    assert_eq!((saved.get(reconnect::ENDED), saved.get(reconnect::DISMISSED)), (Some("1"), Some("1")));
    set_credential(BrokerId::Etrade, Some(saved.clone()));
    assert!(reconnect_prompt(false).is_none(), "still dismissed after a restart");
    assert_eq!(disconnected_warning(false).as_deref(), Some("E*TRADE not connected"), "the source label's mark takes over");
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::NeedsReconnect, "Settings still offers Reconnect");
    // The same end seen again (another refused answer) doesn't bring it back.
    route_quotes(&["AAPL".into()]);
    assert!(reconnect_prompt(false).is_none());

    // Reconnect (Settings or the prompt) from the saved keys: nothing to type, the approve page, then the code.
    net(Fake::new()
        .on("/oauth/request_token", 200, "oauth_token=dummy-req&oauth_token_secret=dummy-req-secret&oauth_callback_confirmed=true")
        .on("/oauth/access_token", 200, "oauth_token=dummy-access-2&oauth_token_secret=dummy-access-secret-2")
        .on("/oauth/renew_access_token", 200, "Access Token has been renewed")
        .on("/v1/market/quote/", 200, &fixture("etrade_quote.json")));
    let r = begin_reconnect(BrokerId::Etrade).unwrap();
    assert_eq!(r["finish"], "paste");
    assert!(r["authorizeUrl"].as_str().unwrap().starts_with("https://us.etrade.com/e/t/etws/authorize?key=dummy-ck&token=dummy-req"), "{r}");
    assert!(!r.to_string().contains("dummy-cs"), "never echoes the secret");
    let code = || sources_json(false)["sources"].as_array().unwrap().iter().find(|r| r["id"] == "etrade").unwrap()["code"].clone();
    assert_eq!(code(), "Code from E*TRADE");
    let done = finish_oauth(BrokerId::Etrade, "V3R1F").unwrap();
    assert!(code().is_null());
    assert_eq!(done.creds.get(reconnect::ENDED), None);
    assert_eq!(done.creds.get(reconnect::DISMISSED), None);
    assert_eq!(sign_in_state(BrokerId::Etrade), SignIn::Connected);
    assert!(is_on(BrokerId::Etrade), "back on by itself");
    assert_eq!(take_switched_on(), vec![BrokerId::Etrade]);
    assert_eq!(route_quotes(&["AAPL".into()]).len(), 1, "E*TRADE serves again");
    assert!(reconnect_prompt(false).is_none());

    // A later end prompts again.
    net(Fake::new().on("/oauth/renew_access_token", 401, "").on("/v1/market/quote/", 401, ""));
    tokens().clear_prefix("etrade:");
    route_quotes(&["MSFT".into()]);
    assert_eq!(reconnect_prompt(false).unwrap()["broker"], "etrade");

    // Switched off by the person: no prompt (it isn't in use). IBKR: never on a phone.
    set_enabled(BrokerId::Etrade, false).unwrap();
    assert!(reconnect_prompt(false).is_none());
    fresh_hub();
    set_credential(BrokerId::Ibkr, Some(Creds::default().with("gateway", "https://localhost:5000").with(reconnect::ENDED, "1")));
    assert_eq!(reconnect_prompt(false).unwrap()["broker"], "ibkr");
    assert!(reconnect_prompt(true).is_none());
    fresh_hub();
    broker::set_transport(None);
}

#[test]
fn no_requests_while_ended_and_back_on_after_a_gateway_reconnect() {
    let _s = serial();
    fresh_hub();
    let f = net(Fake::new()
        .on("/tickle", 200, "{}")
        .on("/iserver/auth/status", 200, r#"{"authenticated": true, "connected": true}"#)
        .on("api.tradier.com", 200, &fixture("tradier_quotes.json")));
    // Every broker connected before, every sign-in ended.
    let ended = |c: Creds| Some(c.with(reconnect::ENDED, "1"));
    set_credential(BrokerId::Etrade, ended(etrade(3.0 * 3600.0)));
    set_credential(BrokerId::Schwab, ended(Creds::default().with("appKey", "k").with("appSecret", "s").with("refreshToken", "r")));
    set_credential(BrokerId::Tastytrade, ended(Creds::default().with("clientSecret", "s").with("refreshToken", "r")));
    set_credential(BrokerId::Tradier, ended(Creds::default().with("token", "t")));
    set_credential(BrokerId::Alpaca, ended(Creds::default().with("keyID", "k").with("secret", "s")));
    set_credential(BrokerId::Ibkr, ended(Creds::default().with("gateway", "https://localhost:5000")));
    set_credential(BrokerId::Public, ended(Creds::default().with("secret", "s")));
    set_credential(BrokerId::Webull, ended(Creds::default().with("appKey", "k").with("appSecret", "s")));
    set_credential(BrokerId::Tradestation, ended(Creds::default().with("appKey", "k").with("appSecret", "s").with("refreshToken", "r")));
    set_credential(BrokerId::Moomoo, ended(Creds::default().with("gateway", "127.0.0.1:11111")));
    note_fallback("AAPL", Capability::Quotes);
    let none = |f: &Fake| {
        assert!(route_quotes(&["AAPL".into(), "SPY".into()]).is_empty());
        assert!(route_bars("AAPL", chartizer_core::Interval::D1).is_none());
        assert!(route_option_chain("AAPL", None, 0.04).is_none());
        assert!(route_search("apple").is_empty());
        for b in BrokerId::ALL {
            assert!(broker::test(b).is_err());
            assert!(!is_on(b));
        }
        tick();
        assert_eq!(label("AAPL"), "Yahoo");
        assert!(f.requests().is_empty(), "{:?}", urls(f));
    };
    none(&f);
    for b in BrokerId::ALL {
        assert_eq!(sign_in_state(b), SignIn::NeedsReconnect, "{b:?}");
    }
    // The prompts come one at a time, in the person's order (IBKR first by default).
    assert_eq!(reconnect_prompt(false).unwrap()["broker"], "ibkr");
    assert_eq!(reconnect_prompt(true).unwrap()["broker"], "schwab");

    // Key brokers reconnect with a new key in Settings: the prompt says so, and nothing is asked of the network.
    let r = begin_reconnect(BrokerId::Tradier).unwrap();
    assert_eq!(r["finish"], "form");
    assert!(r.get("authorizeUrl").is_none());
    assert!(f.requests().is_empty());

    // IBKR: Reconnect opens the gateway's page; the keep-alive notices the sign-in there and switches it on again.
    let r = begin_reconnect(BrokerId::Ibkr).unwrap();
    assert_eq!((r["finish"].as_str(), r["authorizeUrl"].as_str()), (Some("auto"), Some("https://localhost:5000")));
    let p = reconnect_prompt(false).unwrap();
    assert_eq!((p["button"].as_str(), &p["code"]), (Some("Reconnect Interactive Brokers"), &serde_json::Value::Null), "nothing to paste");
    take_saves();
    assert_eq!(tick(), reconnect::TICK_WAITING, "checked every few seconds while it waits");
    assert_eq!(urls(&f), vec!["https://localhost:5000/v1/api/iserver/auth/status".to_string()]);
    assert_eq!(sign_in_state(BrokerId::Ibkr), SignIn::Connected);
    assert!(is_on(BrokerId::Ibkr), "back on by itself");
    assert_eq!(take_switched_on(), vec![BrokerId::Ibkr]);
    let saved = take_saves();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].1.get(reconnect::ENDED), None, "the flag cleared in the secure store");
    assert_eq!(reconnect_prompt(false).unwrap()["broker"], "schwab", "the next one");

    // A key broker's new key (Settings' Connect) clears its end and switches it on.
    connect(BrokerId::Tradier, serde_json::json!({"token": "dummy-tradier-2"}).as_object().unwrap()).unwrap();
    assert!(is_on(BrokerId::Tradier));
    assert_eq!(route_quotes(&["AAPL".into()])["AAPL"].0, BrokerId::Tradier);
    fresh_hub();
    broker::set_transport(None);
}
