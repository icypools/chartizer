//! Public, Webull, TradeStation and moomoo, offline: made-up responses in the shapes their API references document,
//! Webull's signature against the reference's worked example, TradeStation's sign-in over a fake transport, moomoo
//! against a stand-in OpenD on this computer, and the list order (connected brokers first). None of the four has been
//! run against a live account.

use chartizer_core::futures::Now;
use chartizer_core::Interval;
use chartizer_data::broker::http::{Fake, Transport};
use chartizer_data::broker::{self, moomoo, public, tradestation, webull, BrokerId, Capability, Creds, Ctx};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Arc;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// 2026-12-13 12:00 New York.
const NOW: f64 = 1_797_181_200.0;

fn ctx(fake: Fake, creds: Creds) -> (Ctx, Arc<Fake>) {
    let f = Arc::new(fake);
    let http: Arc<dyn Transport> = f.clone();
    (Ctx::new(http, creds, NOW), f)
}

fn header<'a>(r: &'a broker::http::Req, k: &str) -> Option<&'a str> {
    r.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
}

#[test]
fn us_stocks_and_etfs_only() {
    let now = Now::new(NOW, chrono_tz::America::New_York);
    for b in [BrokerId::Public, BrokerId::Webull, BrokerId::Tradestation, BrokerId::Moomoo] {
        assert_eq!(broker::broker_symbol("AAPL", b, now).as_deref(), Some("AAPL"), "{b:?}");
        for s in ["BTC-USD", "ES=F", "^SPX", "EURUSD=X", "TSX:SHOP"] {
            assert_eq!(broker::broker_symbol(s, b, now), None, "{b:?} {s}");
        }
        assert!(!b.tested_live());
        assert!(b.capabilities().contains(&Capability::Quotes));
    }
    assert!(BrokerId::Moomoo.desktop_only().is_some() && BrokerId::Public.desktop_only().is_none());
    assert_eq!(BrokerId::ALL.len(), broker::DEFAULT_ORDER.len());
    for b in BrokerId::ALL {
        assert_eq!(BrokerId::from_id(b.id()), Some(b));
        assert!(broker::DEFAULT_ORDER.contains(&b));
    }
}

// MARK: - Webull

/// The worked example on Webull's "Signature" page (documentation values, not real keys).
#[test]
fn webull_signature_matches_the_reference_example() {
    let q: Vec<(&str, String)> = [("a1", "webull"), ("a2", "123"), ("a3", "xxx"), ("q1", "yyy")].iter().map(|(k, v)| (*k, v.to_string())).collect();
    let body = r#"{"k1":123,"k2":"this is the api request body","k3":true,"k4":{"foo":[1,2]}}"#;
    let path = ["/tra", "de/place_order"].concat();
    let sig = webull::signature(
        &path,
        &q,
        Some(body),
        "776da210ab4a452795d74e726ebd74b6",
        "0f50a2e853334a9aae1a783bee120c1f",
        "48ef5afed43d4d91ae514aaeafbc29ba",
        "2022-01-04T03:55:31Z",
        "api.webull.com",
    );
    assert_eq!(sig, "WmKFpDtQMSUhCYjmgA66EX5dQo+pS4qOwu3Kl0tb6KU=");
}

#[test]
fn webull_quotes_and_bars() {
    let fake = Fake::new()
        .on("category=US_STOCK", 200, r#"[{"symbol":"AAPL","price":"251.20","pre_close":"249.00","last_trade_time":1797181100000}]"#)
        .on("category=US_ETF", 200, r#"[{"symbol":"SPY","price":"705.29","pre_close":"703.50","last_trade_time":"1797181090000"}]"#)
        .on(
            "bars/list",
            200,
            r#"{"result":[{"symbol":"AAPL","result":[
                {"time":"2026-12-11T15:35:00.000+0000","open":"250.5","close":"251.0","high":"251.2","low":"250.4","volume":"1200"},
                {"time":"2026-12-11T15:30:00.000+0000","open":"250.0","close":"250.5","high":"250.8","low":"249.9","volume":"3400"}]}]}"#,
        );
    let (c, f) = ctx(fake, Creds::default().with("appKey", "dummy-key").with("appSecret", "dummy-secret").with("accessToken", "dummy-2fa"));
    let q = webull::quotes(&c, &["AAPL".into(), "SPY".into()]).unwrap();
    assert_eq!((q["AAPL"].price, q["AAPL"].previous_close, q["AAPL"].time), (251.2, 249.0, Some(1_797_181_100.0)));
    assert_eq!(q["SPY"].price, 705.29);
    let reqs = f.requests();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[1].url.contains("symbols=SPY") && !reqs[1].url.contains("AAPL"), "the ETF pass asks only for what is missing: {}", reqs[1].url);
    for r in &reqs {
        assert_eq!(header(r, "x-app-key"), Some("dummy-key"));
        assert_eq!(header(r, "x-access-token"), Some("dummy-2fa"));
        assert_eq!(header(r, "x-timestamp"), Some("2026-12-13T17:00:00Z"));
        assert!(header(r, "x-signature").is_some_and(|s| s.len() == 44));
        assert!(!r.url.contains("dummy-secret") && !r.url.contains("dummy-key"), "no key in an address");
    }
    // The kind found is remembered: one request next time.
    webull::quotes(&c, &["SPY".into()]).unwrap();
    assert_eq!(f.requests().len(), 3);

    let b = webull::bars(&c, "AAPL", Interval::M5).unwrap();
    assert_eq!(b.len(), 2);
    assert!(b[0].time < b[1].time, "oldest first");
    assert_eq!((b[0].open, b[0].volume), (250.0, 3400.0));
    let sent: Value = serde_json::from_str(f.requests().last().unwrap().body.as_deref().unwrap()).unwrap();
    assert_eq!((sent["timespan"].clone(), sent["category"].clone()), (json!("M5"), json!("US_STOCK")));
    assert_eq!(webull::timespan(Interval::D1), ("D".to_string(), true));
}

// MARK: - Public

#[test]
fn public_token_quotes_and_chain() {
    let fake = Fake::new()
        .on("personal/access-tokens", 200, r#"{"accessToken":"dummy-access"}"#)
        .on(public::ACCOUNT_LIST_PATH, 200, r#"{"accounts":[{"accountId":"IRA1","accountType":"ROTH_IRA"},{"accountId":"BRK1","accountType":"BROKERAGE"}]}"#)
        .on(
            "/marketdata/BRK1/quotes",
            200,
            r#"{"quotes":[{"instrument":{"symbol":"AAPL","type":"EQUITY"},"outcome":"SUCCESS","last":"251.20","lastTimestamp":"2026-12-11T20:59:59Z","previousClose":"249.00"},
                {"instrument":{"symbol":"NOPE","type":"EQUITY"},"outcome":"UNKNOWN"}]}"#,
        )
        .on("/marketdata/BRK1/option-expirations", 200, r#"{"baseSymbol":"AAPL","expirations":["2026-12-18","2027-01-15"]}"#)
        .on(
            "/marketdata/BRK1/option-chain",
            200,
            r#"{"baseSymbol":"AAPL","calls":[{"instrument":{"symbol":"AAPL261218C00250000","type":"OPTION"},"outcome":"SUCCESS","last":"4.10","bid":"4.00","ask":"4.20","volume":120,"openInterest":900,
                    "optionDetails":{"strikePrice":"250","greeks":{"impliedVolatility":"0.31","delta":"0.55"}}}],
                "puts":[{"instrument":{"symbol":"AAPL261218P00245000","type":"OPTION"},"outcome":"SUCCESS","bid":"1.10","ask":"1.20"}]}"#,
        );
    let (c, f) = ctx(fake, Creds::default().with("secret", "dummy-secret"));
    let q = public::quotes(&c, &["AAPL".into(), "NOPE".into()]).unwrap();
    assert_eq!(q.len(), 1);
    assert_eq!((q["AAPL"].price, q["AAPL"].previous_close), (251.2, 249.0));
    let reqs = f.requests();
    assert_eq!(reqs.len(), 3, "token, the id, quotes");
    assert!(reqs[0].body.as_deref().unwrap().contains("dummy-secret") && !reqs[0].url.contains("dummy-secret"));
    assert_eq!(header(&reqs[2], "Authorization"), Some("Bearer dummy-access"));
    public::quotes(&c, &["AAPL".into()]).unwrap();
    assert_eq!(f.requests().len(), 4, "the token and the id are kept for the session");

    let ch = public::option_chain(&c, "AAPL", "AAPL", None, 0.04).unwrap();
    assert_eq!(ch.expiries.len(), 2);
    assert_eq!((ch.calls.len(), ch.puts.len()), (1, 1));
    assert_eq!((ch.calls[0].strike, ch.calls[0].bid, ch.calls[0].source_iv), (250.0, Some(4.0), Some(0.31)));
    assert_eq!(ch.puts[0].strike, 245.0, "from the OSI symbol");
    assert_eq!(ch.underlying, 251.2);

    // An id typed in the form: Public's list is never read.
    let fake = Fake::new().on("personal/access-tokens", 200, r#"{"accessToken":"t2"}"#).on("/marketdata/MINE/quotes", 200, r#"{"quotes":[]}"#);
    let (c, f) = ctx(fake, Creds::default().with("secret", "s2").with("accountId", "MINE"));
    c.tokens.clear_prefix("public:");
    public::quotes(&c, &["AAPL".into()]).unwrap();
    assert!(f.requests().iter().all(|r| !r.url.ends_with(public::ACCOUNT_LIST_PATH)));
}

// MARK: - TradeStation

#[test]
fn tradestation_sign_in_quotes_and_bars() {
    let url = tradestation::authorize_url("dummy-key", "st4te");
    assert!(url.starts_with("https://signin.tradestation.com/authorize?response_type=code&client_id=dummy-key"));
    assert!(url.contains("scope=openid%20offline_access%20MarketData") && url.contains("state=st4te") && url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A3000"));
    assert!(!url.contains("Trade&") && !url.contains("ReadAccount"), "market data only");
    assert_eq!(tradestation::code_from("http://localhost:3000/?code=abc123&state=st4te", Some("st4te")).unwrap(), "abc123");
    assert!(tradestation::code_from("http://localhost:3000/?code=abc123&state=other", Some("st4te")).is_err());

    let fake = Fake::new()
        .on("signin.tradestation.com/oauth/token", 200, r#"{"access_token":"dummy-access","refresh_token":"dummy-refresh","expires_in":1200}"#)
        .on("/v3/marketdata/quotes/MSFT,AAPL", 200, r#"{"Quotes":[{"Symbol":"MSFT","Last":"212.85","PreviousClose":"214.46","TradeTime":"2026-12-11T20:59:14Z"}],"Errors":[{"Symbol":"AAPL","Error":"x"}]}"#)
        .on(
            "/v3/marketdata/barcharts/MSFT",
            200,
            r#"{"Bars":[{"High":"218.32","Low":"212.42","Open":"214.02","Close":"216.39","TimeStamp":"2026-12-11T14:35:00Z","TotalVolume":"42311777","Epoch":1797000900000,"BarStatus":"Closed"}]}"#,
        );
    let (c, f) = ctx(fake, Creds::default().with("appKey", "dummy-key").with("appSecret", "dummy-secret").with("refreshToken", "dummy-refresh"));
    let p = tradestation::exchange_code(c.http.as_ref(), "dummy-key", "dummy-secret", "abc123").unwrap();
    assert_eq!((p.refresh.as_str(), p.expires_in), ("dummy-refresh", 1200.0));
    assert!(f.requests()[0].body.as_deref().unwrap().contains("grant_type=authorization_code"));

    let q = tradestation::quotes(&c, &["MSFT".into(), "AAPL".into()]).unwrap();
    assert_eq!(q.len(), 1);
    assert_eq!((q["MSFT"].price, q["MSFT"].previous_close), (212.85, 214.46));
    let reqs = f.requests();
    assert!(reqs[1].body.as_deref().unwrap().contains("grant_type=refresh_token"), "an access token from the refresh token");
    assert_eq!(header(&reqs[2], "Authorization"), Some("Bearer dummy-access"));

    let b = tradestation::bars(&c, "MSFT", Interval::M5).unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].time, 1_797_000_900.0 - 300.0, "stamped at its close: moved to its open");
    assert_eq!((b[0].open, b[0].close, b[0].volume), (214.02, 216.39, 42_311_777.0));
    let u = f.requests().last().unwrap().url.clone();
    assert!(u.contains("unit=Minute") && u.contains("interval=5") && u.contains("sessiontemplate=USEQPreAndPost"), "{u}");
    assert_eq!(tradestation::bars_request(Interval::D1).0, "Daily");
    assert!(f.requests().iter().all(|r| !r.url.contains("dummy-secret") && !r.url.contains("dummy-refresh")), "no secret in an address");
}

// MARK: - moomoo

/// A stand-in OpenD: answers each framed request with the canned "s2c" for its message number.
fn fake_opend(answers: Vec<(u32, Value)>) -> (String, std::thread::JoinHandle<Vec<(u32, Value)>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut seen = vec![];
        loop {
            let mut head = [0u8; 44];
            if s.read_exact(&mut head).is_err() {
                break;
            }
            let (proto, serial, len) = moomoo::read_header(&head).unwrap();
            let mut body = vec![0u8; len];
            s.read_exact(&mut body).unwrap();
            seen.push((proto, serde_json::from_slice::<Value>(&body).unwrap()));
            let s2c = answers.iter().find(|(p, _)| *p == proto).map(|(_, v)| v.clone()).unwrap_or(json!({}));
            let out = json!({"retType": 0, "retMsg": "", "errCode": 0, "s2c": s2c}).to_string();
            s.write_all(&moomoo::frame(proto, serial, out.as_bytes())).unwrap();
        }
        seen
    });
    (addr, h)
}

#[test]
fn moomoo_through_a_stand_in_opend() {
    let f = moomoo::frame(3203, 7, b"{}");
    assert_eq!(f.len(), 46);
    assert_eq!(moomoo::read_header(&f), Some((3203, 7, 2)));
    assert_eq!(&f[..2], b"FT");
    assert_eq!(f[6], 1, "JSON");
    assert!(moomoo::address("192.168.1.20:11111").is_err(), "this computer only");
    assert!(moomoo::address("").unwrap().ip().is_loopback());
    assert!(moomoo::answer(json!({"retType": -1, "retMsg": "no quote right"})).is_err());

    let http: Arc<dyn Transport> = Arc::new(Fake::new());
    let (addr, h) = fake_opend(vec![
        (1001, json!({"serverVer": 900, "loginUserID": "1", "connID": "2", "connAESKey": "", "keepAliveInterval": 10})),
        (3203, json!({"snapshotList": [{"basic": {"security": {"market": 11, "code": "AAPL"}, "curPrice": 251.2, "lastClosePrice": 249.0, "updateTimestamp": 1797181100.0}}]})),
    ]);
    let c = Ctx::new(http.clone(), Creds::default().with("gateway", addr), NOW);
    let q = moomoo::quotes(&c, &["aapl".into()]).unwrap();
    assert_eq!((q["AAPL"].price, q["AAPL"].previous_close, q["AAPL"].time), (251.2, 249.0, Some(1_797_181_100.0)));
    let seen = h.join().unwrap();
    assert_eq!(seen.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1001, 3203]);
    assert_eq!(seen[1].1["c2s"]["securityList"], json!([{"market": 11, "code": "AAPL"}]));

    let (addr, h) = fake_opend(vec![(
        3103,
        json!({"klList": [
            {"time": "2026-12-11 10:35:00", "isBlank": false, "timestamp": 1797003300.0, "openPrice": 250.0, "highPrice": 250.8, "lowPrice": 249.9, "closePrice": 250.5, "volume": "3400"},
            {"time": "2026-12-11 10:40:00", "isBlank": true, "timestamp": 1797003600.0}]}),
    )]);
    let c = Ctx::new(http.clone(), Creds::default().with("gateway", addr), NOW);
    let b = moomoo::bars(&c, "AAPL", Interval::M5).unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].time, b[0].close, b[0].volume), (1_797_003_300.0 - 300.0, 250.5, 3400.0));
    let seen = h.join().unwrap();
    assert_eq!((seen[1].1["c2s"]["klType"].clone(), seen[1].1["c2s"]["security"]["code"].clone()), (json!(6), json!("AAPL")));

    // OpenD not running: a plain error, at once.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = l.local_addr().unwrap().to_string();
    drop(l);
    let c = Ctx::new(http, Creds::default().with("gateway", dead), NOW);
    assert!(matches!(moomoo::quotes(&c, &["AAPL".into()]), Err(broker::BrokerError::Network(_))));
}

// MARK: - The hub: connect, route, and the list order

#[test]
fn connected_brokers_are_listed_first() {
    let _serial = serial();
    broker::set_order(broker::DEFAULT_ORDER.to_vec(), Default::default());
    let fake = Arc::new(
        Fake::new()
            .on("personal/access-tokens", 200, r#"{"accessToken":"dummy-access"}"#)
            .on("signin.tradestation.com/oauth/token", 200, r#"{"access_token":"a","refresh_token":"r","expires_in":1200}"#)
            .on("/v3/marketdata/quotes/AAPL", 200, r#"{"Quotes":[{"Symbol":"AAPL","Last":"251.2","PreviousClose":"249"}]}"#),
    );
    broker::set_transport(Some(fake.clone()));
    let ids = |mobile: bool| -> Vec<String> {
        broker::sources_json(mobile)["sources"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect()
    };
    let shipped: Vec<String> = broker::DEFAULT_ORDER.iter().map(|b| b.id().to_string()).collect();
    assert_eq!(ids(false), shipped, "nothing connected: the person's order");
    assert_eq!(ids(false).len(), 10);

    // TradeStation: the browser sign-in, finished with the pasted address.
    let o = broker::begin_oauth(BrokerId::Tradestation, json!({"appKey": "k", "appSecret": "s"}).as_object().unwrap()).unwrap();
    let page = o["authorizeUrl"].as_str().unwrap();
    let state = broker::oauth::query_param(page, "state").unwrap();
    broker::finish_oauth(BrokerId::Tradestation, &format!("http://localhost:3000/?code=c0de&state={state}")).unwrap();
    assert!(broker::is_on(BrokerId::Tradestation));
    assert_eq!(ids(false)[0], "tradestation");
    assert_eq!(&ids(false)[1..3], &["ibkr".to_string(), "schwab".to_string()], "the rest keep their order");

    // Public: a secret key.
    broker::connect(BrokerId::Public, json!({"secret": "dummy"}).as_object().unwrap()).unwrap();
    assert_eq!(&ids(false)[..2], &["public".to_string(), "tradestation".to_string()], "connected ones in the person's order");
    let rows = broker::sources_json(false);
    assert_eq!(rows["sources"][0]["position"], json!(1));
    assert_eq!(broker::ranked(), [BrokerId::Public, BrokerId::Tradestation]);
    // Two sections: the set-up ones ranked under "Connected", the rest unranked under "Not Connected".
    assert_eq!((rows["ranked"].clone(), rows["sources"][0]["heading"].clone(), rows["sources"][1]["heading"].clone()), (json!(2), json!("Connected"), json!(null)));
    assert_eq!((rows["sources"][2]["heading"].clone(), rows["sources"][2]["position"].clone()), (json!("Not Connected"), json!(null)));
    // A sign-in the broker ended keeps its place in "Connected" (it was set up; it needs signing in again).
    broker::set_status(BrokerId::Tradestation, broker::Status::NeedsSignIn("ended".into()));
    assert!(!broker::is_connected(BrokerId::Tradestation));
    assert_eq!(broker::ranked(), [BrokerId::Public, BrokerId::Tradestation]);
    assert_eq!(broker::sources_json(false)["sources"][1]["position"], json!(2));
    broker::set_status(BrokerId::Tradestation, broker::Status::Connected { until: None });
    assert_eq!(broker::order(), broker::DEFAULT_ORDER.to_vec(), "the saved order is untouched");
    // The phone's list: the desktop-only ones last, as before.
    let m = ids(true);
    assert_eq!(&m[..2], &["public".to_string(), "tradestation".to_string()]);
    assert_eq!(&m[m.len() - 2..], &["ibkr".to_string(), "moomoo".to_string()]);

    // Quotes come from the first connected broker in the person's order that has the symbol.
    let q = broker::route_quotes(&["AAPL".into()]);
    assert_eq!(q["AAPL"].1.price, 251.2);

    // Disconnected: back down the list.
    broker::disconnect(BrokerId::Tradestation);
    broker::disconnect(BrokerId::Public);
    assert_eq!(ids(false), shipped);
    broker::set_transport(None);
}
