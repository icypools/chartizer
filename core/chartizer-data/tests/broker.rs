//! Broker market-data sources, offline: recorded responses with dummy values (tests/fixtures/broker), symbol mapping,
//! OAuth 1 signing, PKCE and state, the sign-in flows over a fake transport, routing, and a check that no broker
//! module names an order, trade, account, balance, position or transfer endpoint.

use chartizer_core::futures::Now;
use chartizer_core::options::OptionRight;
use chartizer_core::Interval;
use chartizer_data::broker::http::{is_loopback_url, Fake, Transport};
use chartizer_data::broker::oauth::{self, OAuth1};
use chartizer_data::broker::{self, *};
use serde_json::{json, Value};
use std::sync::Arc;

/// They share the broker hub and its transport (broker/mod.rs).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/broker/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn fx(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

/// 2026-12-13 12:00 New York.
const NOW: f64 = 1_797_181_200.0;

fn now() -> Now {
    Now::new(NOW, chrono_tz::America::New_York)
}

fn ctx(fake: Fake, creds: Creds) -> (Ctx, Arc<Fake>) {
    let f = Arc::new(fake);
    let http: Arc<dyn Transport> = f.clone();
    (Ctx::new(http, creds, NOW), f)
}

// MARK: - Sign-in helpers

#[test]
fn oauth1_signature_matches_the_rfc_example() {
    let _serial = serial();
    // RFC 5849 section 1.2 / the OAuth 1.0 spec's photos.example.net example (documentation values, not real keys).
    let o = OAuth1 { consumer_key: "dpf43f3p2l4k3l03", consumer_secret: "kd94hf93k423kf44", token: Some("nnch734d00sl2jdk"), token_secret: Some("pfkkdhi9sl3r4s00") };
    let params: Vec<(String, String)> = [
        ("oauth_consumer_key", "dpf43f3p2l4k3l03"),
        ("oauth_nonce", "kllo9940pd9333jh"),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_timestamp", "1191242096"),
        ("oauth_token", "nnch734d00sl2jdk"),
        ("oauth_version", "1.0"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    assert_eq!(o.signature("GET", "http://photos.example.net/photos?file=vacation.jpg&size=original", &params), "tR3+Ty81lMeYAr/Fid0kMTYa/WM=");
    let h = o.header("GET", "http://photos.example.net/photos?file=vacation.jpg&size=original", &[], "kllo9940pd9333jh", 1191242096);
    assert!(h.starts_with("OAuth realm=\"\","));
    assert!(h.contains("oauth_signature=\"tR3%2BTy81lMeYAr%2FFid0kMTYa%2FWM%3D\""), "{h}");
    assert!(!h.contains("kd94hf93k423kf44") && !h.contains("pfkkdhi9sl3r4s00"), "secrets never go in the header");
}

#[test]
fn pkce_and_state() {
    let _serial = serial();
    // RFC 7636 appendix B.
    assert_eq!(oauth::pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    let (v1, c1) = oauth::pkce();
    let (v2, _) = oauth::pkce();
    assert_eq!(v1.len(), 43);
    assert!(v1.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_ne!(v1, v2);
    assert_eq!(c1, oauth::pkce_challenge(&v1));
    let (s1, s2) = (oauth::new_state(), oauth::new_state());
    assert!(s1.len() >= 22 && s1 != s2);
    assert_eq!(oauth::new_nonce().len(), 32);
}

#[test]
fn encoding_and_forms() {
    let _serial = serial();
    assert_eq!(oauth::encode("a b&c=d/é~"), "a%20b%26c%3Dd%2F%C3%A9~");
    assert_eq!(oauth::decode("a%20b%26c%3Dd%2F%C3%A9~"), "a b&c=d/é~");
    assert_eq!(oauth::form_get("oauth_token=abc%2B1&oauth_token_secret=xyz", "oauth_token").as_deref(), Some("abc+1"));
    assert_eq!(oauth::query_param("https://127.0.0.1/?code=C0DE%40x&session=s&state=st", "code").as_deref(), Some("C0DE@x"));
    assert_eq!(oauth::form_body(&[("b", "2 3"), ("a", "1")]), "a=1&b=2%203");
    assert!(is_loopback_url("https://localhost:5000"));
    assert!(is_loopback_url("https://127.0.0.1:5000/v1/api"));
    assert!(is_loopback_url("https://[::1]:5000"));
    assert!(!is_loopback_url("https://example.com:5000"));
    assert!(!is_loopback_url("https://localhost.example.com"));
}

// MARK: - Symbol mapping

#[test]
fn symbol_mapping() {
    let _serial = serial();
    let n = now();
    let m = |s: &str, b: BrokerId| broker_symbol(s, b, n);
    assert_eq!(m("AAPL", BrokerId::Schwab).as_deref(), Some("AAPL"));
    assert_eq!(m("SPX", BrokerId::Schwab).as_deref(), Some("$SPX"));
    assert_eq!(m("ES1!", BrokerId::Schwab).as_deref(), Some("/ES"));
    assert_eq!(m("AAPL261218C00250000", BrokerId::Schwab).as_deref(), Some("AAPL  261218C00250000"));
    assert_eq!(m("BRK.B", BrokerId::Tastytrade).as_deref(), Some("BRK/B"));
    assert_eq!(m("AAPL261218C00250000", BrokerId::Tastytrade).as_deref(), Some("AAPL  261218C00250000"));
    assert_eq!(m("AAPL261218C00250000", BrokerId::Etrade).as_deref(), Some("AAPL:2026:12:18:CALL:250"));
    assert_eq!(m("AAPL261218C00250000", BrokerId::Tradier).as_deref(), Some("AAPL261218C00250000"));
    assert_eq!(m("SPX", BrokerId::Tradier).as_deref(), Some("SPX"));
    assert_eq!(m("TSX:SHOP", BrokerId::Tradier), None);
    assert_eq!(m("ES1!", BrokerId::Tradier), None);
    assert_eq!(m("SPX", BrokerId::Alpaca), None);
    assert_eq!(m("AAPL", BrokerId::Alpaca).as_deref(), Some("AAPL"));
    assert_eq!(m("AAPL", BrokerId::Ibkr).as_deref(), Some("AAPL"));
    assert_eq!(m("ES1!", BrokerId::Ibkr), None);
    assert_eq!(m("LSE:VOD", BrokerId::Ibkr), None);
    // Back to Chartizer's symbols (search hits).
    assert_eq!(chart_symbol("$SPX", BrokerId::Schwab, n), "SPX");
    assert_eq!(chart_symbol("BRK/B", BrokerId::Tastytrade, n), "BRK.B");
}

// MARK: - Parsers

#[test]
fn etrade_parsers() {
    let _serial = serial();
    let q = etrade::parse_quotes(&fx("etrade_quote.json"), NOW);
    assert_eq!(q.len(), 2);
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(q["AAPL"].previous_close, 248.5);
    assert_eq!(q["MSFT"].price, 430.10);
    assert_eq!((q["AAPL"].session, q["AAPL"].ext), (Some("regular"), None), "quoteStatus REALTIME");

    // Extended hours, as E*TRADE's reference names the fields: `ehQuote` inside All, the session from quoteStatus,
    // pre / post from the quote's own fields and trade times (no hours of the day; `now` plays no part).
    for now in [NOW, 0.0] {
        let q = etrade::parse_quotes(&fx("etrade_quote_eh.json"), now);
        let a = q["AAPL"];
        assert_eq!((a.price, a.ext, a.ext_label, a.session), (251.25, Some(252.1), Some("post"), Some("post")));
        assert_eq!((a.time, a.ext_time, a.newest()), (Some(1_797_022_799.0), Some(1_797_037_110.0), Some(1_797_037_110.0)));
        let m = q["MSFT"];
        assert_eq!((m.ext, m.ext_label, m.session), (Some(431.0), Some("pre"), Some("pre")), "EH_BEFORE_OPEN");
        // The older field name still reads; a trade on a later day than the regular one is pre-market (ms times too).
        let n = q["NVDA"];
        assert_eq!((n.ext, n.ext_label, n.session, n.ext_time), (Some(181.5), Some("pre"), None, Some(1_797_250_502.0)));
        // In the overnight session the trade is "night", before midnight and after; without a trade time "post".
        for (t, label, session) in [(1_797_906_840.0, Some("night"), "overnight"), (1_797_922_800.0, Some("night"), "overnight"), (0.0, Some("post"), "post")] {
            let mut eh = serde_json::json!({"lastPrice": 39.09});
            if t > 0.0 {
                eh["timeOfLastTrade"] = serde_json::json!(t);
            }
            let v = serde_json::json!({"QuoteResponse": {"QuoteData": [{"dateTimeUTC": 1_797_907_000, "quoteStatus": "EH_REALTIME", "ahFlag": "true", "Product": {"symbol": "GFS"},
                "All": {"lastTrade": 39.38, "changeClose": -0.74, "timeOfLastTrade": 1_797_886_800, "ehQuote": eh}}]}});
            let g = etrade::parse_quotes(&v, now)["GFS"];
            assert_eq!((g.ext_label, g.session, g.newest()), (label, Some(session), Some(if t > 0.0 { t } else { 1_797_886_800.0 })));
        }
        // EH_CLOSED, no after-hours flag: the regular price only, the session closed.
        let d = q["AMD"];
        assert_eq!((d.ext, d.session, d.time), (None, Some("closed"), Some(1_797_022_799.0)));
    }
    let e = etrade::parse_expiries(&fx("etrade_expiries.json"));
    assert_eq!(e.len(), 2);
    assert!(e[0] < e[1]);
    assert_eq!(chartizer_core::option_chain::day(e[0]), "2026-12-18");
    let c = etrade::parse_chain(&fx("etrade_chain.json"), "AAPL", e.clone(), e[0], None, 0.04, NOW);
    assert_eq!(c.underlying, 250.0);
    assert_eq!(c.source, "E*TRADE (real-time)");
    assert_eq!(c.calls.len(), 2);
    assert_eq!(c.calls[0].strike, 240.0);
    assert_eq!(c.calls[1].id, "AAPL261218C00250000");
    assert_eq!(c.calls[1].source_iv, Some(0.27));
    assert_eq!(c.puts[0].source_iv, None);
    assert_eq!(c.puts[0].right, OptionRight::Put);
    assert_eq!(etrade::parse_lookup(&fx("etrade_lookup.json"))[0].symbol, "AAPL");
    assert_eq!(etrade::et_day(NOW), "2026-12-13");
    assert_eq!(etrade::next_midnight_et(NOW), NOW + 12.0 * 3600.0);
}

#[test]
fn schwab_parsers() {
    let _serial = serial();
    let q = schwab::parse_quotes(&fx("schwab_quotes.json"));
    assert_eq!(q.len(), 2);
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(q["$SPX"].price, 6050.5);
    let b = schwab::parse_candles(&fx("schwab_candles.json"));
    assert_eq!(b.len(), 2);
    assert_eq!(b[0].time, 1765519200.0);
    let e = schwab::parse_expiries(&fx("schwab_expirations.json"));
    assert_eq!(e.len(), 2);
    let c = schwab::parse_chain(&fx("schwab_chain.json"), "AAPL", e.clone(), e[0], 0.04, NOW);
    assert_eq!(c.underlying, 251.25);
    assert_eq!(c.calls.iter().map(|x| x.strike).collect::<Vec<_>>(), vec![240.0, 250.0]);
    assert_eq!(c.calls[1].id, "AAPL261218C00250000");
    assert_eq!(c.calls[1].source_iv, Some(0.275));
    assert_eq!(c.calls[0].source_iv, None, "Schwab's -999 means none");
    assert_eq!(c.puts.len(), 1);
}

#[test]
fn schwab_sign_in_address() {
    let _serial = serial();
    let u = schwab::authorize_url("dummy-app-key", "st4te", None);
    assert!(u.starts_with("https://api.schwabapi.com/v1/oauth/authorize?client_id=dummy-app-key&redirect_uri=https%3A%2F%2F127.0.0.1&response_type=code&state=st4te"));
    assert!(!u.contains("code_challenge"));
    assert!(schwab::authorize_url("k", "s", Some("chal")).contains("&code_challenge=chal&code_challenge_method=S256"));
    assert_eq!(schwab::code_from("https://127.0.0.1/?code=C0.DE%40&session=x&state=st4te", Some("st4te")).unwrap(), "C0.DE@");
    assert_eq!(schwab::code_from("https://127.0.0.1/?code=C0DE", Some("st4te")).unwrap(), "C0DE");
    assert!(matches!(schwab::code_from("https://127.0.0.1/?code=C0DE&state=other", Some("st4te")), Err(BrokerError::Auth(_))));
    assert_eq!(schwab::code_from("  C0DE%40  ", None).unwrap(), "C0DE@");
    assert!(schwab::code_from("", None).is_err());
    assert!(schwab::code_from("not a code", None).is_err());
}

#[test]
fn schwab_code_exchange_and_refresh() {
    let _serial = serial();
    let fake = Fake::new().on("/v1/oauth/token", 200, &fixture("schwab_token.json")).on("/marketdata/v1/quotes", 200, &fixture("schwab_quotes.json"));
    let (c, f) = ctx(fake, Creds::default());
    let t = schwab::exchange_code(c.http.as_ref(), "dummy-app-key", "dummy-app-secret", "C0DE", None).unwrap();
    assert_eq!(t.refresh, "dummy-refresh-0000");
    assert_eq!(t.expires_in, 1800.0);
    let r = &f.requests()[0];
    assert_eq!(r.method, "POST");
    assert_eq!(r.header_value("Authorization"), Some(oauth::basic("dummy-app-key", "dummy-app-secret").as_str()));
    assert_eq!(r.body.as_deref(), Some("code=C0DE&grant_type=authorization_code&redirect_uri=https%3A%2F%2F127.0.0.1"));
    // A saved sign-in: the access token comes from the refresh token once, then from memory.
    let creds = Creds::default()
        .with("appKey", "dummy-app-key")
        .with("appSecret", "dummy-app-secret")
        .with("refreshToken", "dummy-refresh-0000")
        .with("refreshIssued", ((NOW - 86400.0) as i64).to_string());
    let c = Ctx { creds, ..c };
    let q = schwab::quotes(&c, &["AAPL".into()]).unwrap();
    assert_eq!(q["AAPL"].price, 251.25);
    schwab::quotes(&c, &["AAPL".into()]).unwrap();
    let reqs = f.requests();
    assert_eq!(reqs.iter().filter(|r| r.url.contains("/oauth/token")).count(), 2, "one exchange, one refresh");
    assert_eq!(reqs.last().unwrap().header_value("Authorization"), Some("Bearer dummy-access-0000"));
    // A week later: Schwab refuses the refresh token (its answer, not the clock), which ends the sign-in, after one
    // request; a refused access token alone is refreshed and the request made again.
    let refused = Fake::new().on("/v1/oauth/token", 400, r#"{"error":"invalid_client","error_description":"refresh token invalid"}"#);
    let (old, f2) = ctx(refused, c.creds.clone().with("refreshIssued", ((NOW - 8.0 * 86400.0) as i64).to_string()));
    assert!(matches!(schwab::quotes(&old, &["AAPL".into()]), Err(BrokerError::Auth(_))));
    assert_eq!(f2.requests().len(), 1, "one refresh, no market request");
    let (stale, f3) = ctx(Fake::new().on("/v1/oauth/token", 200, &fixture("schwab_token.json")).on("/marketdata/v1/quotes", 401, ""), c.creds.clone());
    stale.tokens.set_token(schwab::ACCESS_KEY, "dummy-stale-access", 1800.0, NOW);
    assert!(matches!(schwab::quotes(&stale, &["AAPL".into()]), Err(BrokerError::Auth(_))));
    let urls: Vec<String> = f3.requests().iter().map(|r| r.url.clone()).collect();
    assert_eq!(urls.len(), 3, "quote refused, a fresh access token, the quote again: {urls:?}");
}

#[test]
fn tradier_parsers_and_requests() {
    let _serial = serial();
    let q = tradier::parse_quotes(&fx("tradier_quotes.json"));
    assert_eq!(q["AAPL"].previous_close, 248.5);
    assert_eq!(q["SPY"].previous_close, 600.1);
    assert_eq!(tradier::parse_quotes(&fx("tradier_quote_single.json")).len(), 1, "one quote comes as an object");
    let h = tradier::parse_history(&fx("tradier_history.json"));
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].time, tradier::ny_midnight("2026-12-10").unwrap());
    assert_eq!(tradier::parse_timesales(&fx("tradier_timesales.json"))[1].close, 248.8);
    let e = tradier::parse_expirations(&fx("tradier_expirations.json"));
    assert_eq!(e.len(), 2);
    assert_eq!(tradier::parse_expirations(&json!({"expirations": {"date": "2026-12-18"}})).len(), 1);
    let c = tradier::parse_chain(&fx("tradier_chain.json"), "AAPL", e.clone(), e[0], 251.0, 0.04, NOW);
    assert_eq!(c.calls[0].source_iv, Some(0.275));
    assert_eq!(c.puts[0].source_iv, None);
    assert_eq!(c.source, "Tradier (real-time)");
    assert_eq!(tradier::parse_lookup(&fx("tradier_lookup.json"))[0].name, "Apple Inc");

    let (c, f) = ctx(Fake::new().on("/markets/quotes", 200, &fixture("tradier_quotes.json")), Creds::default().with("token", "dummy-tradier-token"));
    let q = tradier::quotes(&c, &["AAPL".into(), "SPY".into()]).unwrap();
    assert_eq!(q.len(), 2);
    let r = &f.requests()[0];
    assert_eq!(r.url, "https://api.tradier.com/v1/markets/quotes?symbols=AAPL,SPY", "the query as URLComponents writes it");
    assert_eq!(r.header_value("Authorization"), Some("Bearer dummy-tradier-token"));
    // A refused token is a sign-in problem.
    let (c, _) = ctx(Fake::new().on("/markets/quotes", 401, "Invalid Access Token"), Creds::default().with("token", "dummy"));
    assert!(matches!(tradier::quotes(&c, &["AAPL".into()]), Err(BrokerError::Auth(_))));
}

#[test]
fn alpaca_parsers_and_paging() {
    let _serial = serial();
    let q = alpaca::parse_snapshots(&fx("alpaca_snapshots.json"));
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(q["AAPL"].previous_close, 248.5);
    assert_eq!(q["MSFT"].price, 430.1);
    let fake = Fake::new().on("page_token=dummy-page-2", 200, &fixture("alpaca_bars_page2.json")).on("/v2/stocks/AAPL/bars", 200, &fixture("alpaca_bars_page1.json"));
    let (c, f) = ctx(fake, Creds::default().with("keyID", "dummy-key-id").with("secret", "dummy-secret").with("feed", "iex"));
    let b = alpaca::bars(&c, "AAPL", Interval::D1).unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[1].close, 251.25);
    let reqs = f.requests();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[0].url.starts_with("https://data.alpaca.markets/v2/stocks/AAPL/bars?"));
    assert!(reqs[0].url.contains("feed=iex") && reqs[0].url.contains("timeframe=1Day"));
    assert_eq!(reqs[0].header_value("APCA-API-KEY-ID"), Some("dummy-key-id"));
}

#[test]
fn tastytrade_parsers() {
    let _serial = serial();
    let q = tastytrade::parse_quotes(&fx("tastytrade_quotes.json"));
    assert_eq!(q.len(), 2);
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(q["/ESZ6"].price, 6050.25);
    assert_eq!(tastytrade::symbol_type("/ESZ6"), "future");
    assert_eq!(tastytrade::symbol_type("AAPL  261218C00250000"), "equity-option");
    assert_eq!(tastytrade::symbol_type("BTC/USD"), "cryptocurrency");
    assert_eq!(tastytrade::symbol_type("BRK/B"), "equity");
    let n = tastytrade::parse_nested(&fx("tastytrade_nested.json"));
    assert_eq!(n.len(), 2);
    assert_eq!(n[0].1.len(), 4);
    let rows: std::collections::HashMap<String, Value> = [
        ("AAPL  261218C00250000".to_string(), json!({"bid": "5.1", "ask": "5.3", "mark": "5.2", "open-interest": 8000})),
        ("AAPL".to_string(), json!({"last": "251.25"})),
    ]
    .into_iter()
    .collect();
    let e: Vec<f64> = n.iter().map(|x| x.0).collect();
    let quotes: std::collections::HashMap<String, chartizer_data::Quote> =
        [("AAPL".to_string(), chartizer_data::Quote { price: 251.25, previous_close: 250.0, ..Default::default() })].into_iter().collect();
    let c = tastytrade::build_chain(&n[0].1, &rows, &quotes, "AAPL", "AAPL", e.clone(), e[0], 0.04, NOW);
    assert_eq!(c.underlying, 251.25);
    assert_eq!(c.calls.len(), 2);
    assert_eq!(c.calls[1].id, "AAPL261218C00250000");
    assert_eq!(c.calls[1].bid, Some(5.1));
    assert_eq!(c.calls[1].open_interest, Some(8000));
    let s = tastytrade::parse_search(&fx("tastytrade_search.json"));
    assert_eq!(s[0].symbol, "BRK.B");
    let bars = tastytrade::dxlink::parse_compact(&fx("dxlink_feed.json")["data"]);
    assert_eq!(bars.len(), 2, "NaN prices are skipped");
    assert_eq!(bars[1].volume, 0.0, "a NaN volume becomes 0 (on every platform, the Mac included)");
    assert!(tastytrade::dxlink_rows(&[json!({"type": "FEED_DATA", "data": fx("dxlink_feed.json")["data"]}).to_string()]).iter().all(|b| b.volume.is_finite()));
    let m = tastytrade::dxlink::messages("dummy-quote-token", "AAPL{=1d}", 1.0);
    assert_eq!(m[1]["token"], "dummy-quote-token");
    assert_eq!(m[4]["add"][0]["fromTime"], 1000);
    assert_eq!(tastytrade::candle_period(Interval::M5).0, "5m");
    assert_eq!(tastytrade::candle_period(Interval::H4).0, "1h");
    assert_eq!(tastytrade::candle_period(Interval::W1).0, "1d");
}

#[test]
fn tastytrade_access_token_is_cached() {
    let _serial = serial();
    let fake = Fake::new()
        .on("/oauth/token", 200, r#"{"access_token": "dummy-tt-access", "expires_in": 900}"#)
        .on("/market-data/by-type", 200, &fixture("tastytrade_quotes.json"));
    let (c, f) = ctx(fake, Creds::default().with("clientSecret", "dummy-client-secret").with("refreshToken", "dummy-refresh"));
    tastytrade::quotes(&c, &["AAPL".into(), "/ESZ6".into()]).unwrap();
    tastytrade::quotes(&c, &["AAPL".into()]).unwrap();
    let reqs = f.requests();
    assert_eq!(reqs.iter().filter(|r| r.url.contains("/oauth/token")).count(), 1);
    assert_eq!(reqs[1].url, "https://api.tastyworks.com/market-data/by-type?equity=AAPL&future=/ESZ6");
    let tok = &reqs[0];
    assert!(tok.body.as_deref().unwrap().contains("grant_type=refresh_token"));
    let (c, _) = ctx(Fake::new().on("/oauth/token", 400, r#"{"error": "invalid_grant"}"#), Creds::default().with("clientSecret", "x").with("refreshToken", "y"));
    // A deleted grant or a regenerated secret (400 invalid_grant): the sign-in has ended.
    assert!(matches!(tastytrade::access_token(&c), Err(BrokerError::Auth(_))));
}

#[test]
fn ibkr_parsers_and_local_only() {
    let _serial = serial();
    assert_eq!(ibkr::pick_conid(&fx("ibkr_search.json"), "STK").as_deref(), Some("265598"), "the US listing");
    let by: std::collections::HashMap<String, String> = [("265598".to_string(), "AAPL".to_string()), ("756733".to_string(), "SPY".to_string())].into_iter().collect();
    let q = ibkr::parse_snapshot(&fx("ibkr_snapshot.json"), &by);
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(q["AAPL"].previous_close, 248.5);
    assert_eq!(q["SPY"].price, 6050.5);
    let h = ibkr::parse_history(&fx("ibkr_history.json"));
    assert!(h[0].time < h[1].time);
    assert_eq!(ibkr::history_request(Interval::M15), ("15min", "10d"));
    assert_eq!(ibkr::history_request(Interval::D1), ("1d", "3y"));
    assert_eq!(ibkr::history_request(Interval::W1), ("1w", "15y"));
    // A gateway elsewhere is refused before any request.
    let (c, f) = ctx(Fake::new(), Creds::default().with("gateway", "https://example.com:5000"));
    assert!(ibkr::check_sign_in(&c).is_err());
    assert!(f.requests().is_empty());
    let (c, _) = ctx(Fake::new().on("/iserver/auth/status", 200, r#"{"authenticated": false}"#), Creds::default().with("gateway", "https://localhost:5000"));
    assert!(matches!(ibkr::check_sign_in(&c), Err(BrokerError::Auth(_))));
    assert!(chartizer_data::broker::http::LocalGateway::new().send(&chartizer_data::broker::http::Req::get("https://example.com/")).is_err());
}

#[test]
fn etrade_sign_in_and_renewal() {
    let _serial = serial();
    let fake = Fake::new()
        .on("/oauth/request_token", 200, "oauth_token=dummy-req%2Btoken&oauth_token_secret=dummy-req-secret&oauth_callback_confirmed=true")
        .on("/oauth/access_token", 200, "oauth_token=dummy-access&oauth_token_secret=dummy-access-secret")
        .on("/oauth/renew_access_token", 200, "Access Token has been renewed")
        .on("/v1/market/quote/", 200, &fixture("etrade_quote.json"));
    let (c, f) = ctx(fake, Creds::default());
    let (t, s) = etrade::request_token(c.http.as_ref(), "dummy-ck", "dummy-cs", true, NOW).unwrap();
    assert_eq!((t.as_str(), s.as_str()), ("dummy-req+token", "dummy-req-secret"));
    assert_eq!(etrade::authorize_url("dummy-ck", &t), "https://us.etrade.com/e/t/etws/authorize?key=dummy-ck&token=dummy-req%2Btoken", "'+' percent-encoded, so it can't read as a space");
    // Every reserved character of a request token is percent-encoded (RFC 3986), the unreserved ones kept.
    assert_eq!(etrade::authorize_url("a b", "x+y/z=?&#%~._-"), "https://us.etrade.com/e/t/etws/authorize?key=a%20b&token=x%2By%2Fz%3D%3F%26%23%25~._-");
    let r0 = &f.requests()[0];
    assert_eq!(r0.url, "https://apisb.etrade.com/oauth/request_token");
    assert!(r0.header_value("Authorization").unwrap().contains("oauth_callback=\"oob\""));
    let (at, ats) = etrade::access_token(c.http.as_ref(), "dummy-ck", "dummy-cs", true, &t, &s, "V3R1F", NOW).unwrap();
    assert_eq!((at.as_str(), ats.as_str()), ("dummy-access", "dummy-access-secret"));
    assert!(f.requests()[1].header_value("Authorization").unwrap().contains("oauth_verifier=\"V3R1F\""));
    // Today's token: renewed once (nothing noted its use yet), then used.
    let creds = Creds::default()
        .with("consumerKey", "dummy-ck")
        .with("consumerSecret", "dummy-cs")
        .with("sandbox", "1")
        .with("token", "dummy-access")
        .with("tokenSecret", "dummy-access-secret")
        .with("tokenDay", etrade::et_day(NOW));
    let c = Ctx { creds: creds.clone(), ..c };
    let q = etrade::quotes(&c, &["AAPL".into(), "MSFT".into()]).unwrap();
    assert_eq!(q.len(), 2);
    etrade::quotes(&c, &["AAPL".into()]).unwrap();
    let reqs = f.requests();
    assert_eq!(reqs.iter().filter(|r| r.url.contains("renew_access_token")).count(), 1);
    assert_eq!(reqs[3].url, "https://apisb.etrade.com/v1/market/quote/AAPL,MSFT.json?detailFlag=ALL&overrideSymbolCount=true");
    // An ended token (E*TRADE's own answer, not the clock: yesterday's tokenDay still asks): the quote is refused, the
    // renewal too, and that is the end of the sign-in.
    let ended = Fake::new().on("/oauth/renew_access_token", 401, "oauth_problem=token_expired").on("/v1/market/quote/", 401, "oauth_problem=token_expired");
    let (c2, f2) = ctx(ended, creds.with("tokenDay", "2026-12-12").with("lastUse", (NOW as i64).to_string()));
    match etrade::quotes(&c2, &["AAPL".into()]) {
        Err(BrokerError::Auth(why)) => assert!(why.contains("token_expired"), "{why}"),
        r => panic!("{r:?}"),
    }
    let urls: Vec<String> = f2.requests().iter().map(|r| r.url.clone()).collect();
    assert_eq!(urls.len(), 2, "the quote, then one renewal: {urls:?}");
    assert!(urls[1].contains("renew_access_token"));
}

#[test]
fn secrets_never_go_in_urls() {
    let _serial = serial();
    let fake = || {
        Fake::new()
            .on("/oauth/token", 200, &fixture("schwab_token.json"))
            .on("/marketdata/v1/quotes", 200, &fixture("schwab_quotes.json"))
            .on("api.tradier.com", 200, &fixture("tradier_quotes.json"))
            .on("data.alpaca.markets", 200, &fixture("alpaca_snapshots.json"))
            .on("/market-data/by-type", 200, &fixture("tastytrade_quotes.json"))
    };
    let secret = "SECRET-dummy-0000";
    let cases = [
        (BrokerId::Schwab, Creds::default().with("appKey", "k").with("appSecret", secret).with("refreshToken", secret).with("refreshIssued", (NOW as i64).to_string())),
        (BrokerId::Tradier, Creds::default().with("token", secret)),
        (BrokerId::Alpaca, Creds::default().with("keyID", "k").with("secret", secret)),
        (BrokerId::Tastytrade, Creds::default().with("clientSecret", secret).with("refreshToken", secret)),
    ];
    for (b, creds) in cases {
        let (c, f) = ctx(fake(), creds);
        broker::quotes(b, &c, &["AAPL".into()]).unwrap();
        for r in f.requests() {
            assert!(!r.url.contains(secret), "{b:?} put a secret in {}", r.url);
        }
    }
}

// MARK: - Hub: credentials in memory, routing, order, Settings rows

#[test]
fn hub_routing_status_and_order() {
    let _serial = serial();
    let fake = Arc::new(Fake::new().on("api.tradier.com/v1/markets/quotes", 200, &fixture("tradier_quotes.json")).on("/markets/history", 200, &fixture("tradier_history.json")));
    broker::set_transport(Some(fake.clone()));

    // Nothing connected: no broker in play, nothing requested.
    assert!(route_quotes(&["AAPL".into()]).is_empty());
    assert!(fake.requests().is_empty());
    assert_eq!(status(BrokerId::Tradier), Status::NotSetUp);

    // The shell hands over the credential it loaded from the secure store.
    set_credential(BrokerId::Tradier, Some(Creds::parse(r#"{"token": "dummy-tradier-token"}"#)));
    assert_eq!(status(BrokerId::Tradier), Status::Connected { until: None });
    let q = route_quotes(&["AAPL".into(), "TSX:SHOP".into(), "SPY".into()]);
    assert_eq!(q.len(), 2, "Tradier doesn't carry TSX listings");
    assert_eq!(q["AAPL"].price, 251.25);
    assert_eq!(label("AAPL"), "Tradier · Yahoo history", "no history served yet");
    let bars = route_bars("AAPL", Interval::D1).unwrap();
    assert_eq!(bars.len(), 2);
    assert_eq!(label("AAPL"), "Tradier");
    let info = route_info("AAPL");
    assert_eq!(info["routes"]["quotes"][0]["broker"], "tradier");
    assert_eq!(info["routes"]["options"][0]["brokerSymbol"], "AAPL");

    // Switched off: the free feeds serve it.
    let off: std::collections::HashSet<BrokerId> = [BrokerId::Tradier].into_iter().collect();
    set_order(DEFAULT_ORDER.to_vec(), off);
    assert!(route_quotes(&["AAPL".into()]).is_empty());
    set_order(DEFAULT_ORDER.to_vec(), Default::default());

    // A refused token asks for a new sign-in and stops routing there.
    broker::set_transport(Some(Arc::new(Fake::new().on("api.tradier.com", 401, ""))));
    assert!(route_quotes(&["AAPL".into()]).is_empty());
    assert!(matches!(status(BrokerId::Tradier), Status::NeedsSignIn(_)));
    assert!(!any_active(Capability::Quotes));

    // Settings rows.
    let rows = sources_json(false);
    let ids: Vec<&str> = rows["sources"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
    // Tradier was set up, so it stays in the "Connected" section though its sign-in ended; the rest follow, unranked.
    assert_eq!(ids[0], "tradier");
    assert_eq!(ids[1..], DEFAULT_ORDER.iter().map(|b| b.id()).filter(|b| *b != "tradier").collect::<Vec<_>>());
    assert_eq!((rows["ranked"].clone(), rows["sources"][0]["heading"].clone(), rows["sources"][1]["heading"].clone()), (json!(1), json!("Connected"), json!("Not Connected")));
    let tr = rows["sources"].as_array().unwrap().iter().find(|r| r["id"] == "tradier").unwrap();
    assert_eq!(tr["status"]["state"], "needsSignIn");
    assert_eq!(tr["fields"][0]["kind"], "secret");
    assert!(!rows.to_string().contains("dummy-tradier-token"), "the list never shows a secret");
    let mobile = sources_json(true);
    let all = mobile["sources"].as_array().unwrap();
    assert_eq!(all[all.len() - 2]["id"], "ibkr");
    let last = all.last().unwrap().clone();
    assert_eq!(last["id"], "moomoo");
    assert_eq!(last["available"], false);
    assert!(last["unavailableReason"].as_str().unwrap().contains("Desktop only"));

    // Disconnect forgets it.
    disconnect(BrokerId::Tradier);
    assert_eq!(status(BrokerId::Tradier), Status::NotSetUp);
    assert_eq!(label("AAPL"), "Yahoo", "its records gone: the free feed");

    // Order and on / off in prefs.json, other keys kept.
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("broker-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("prefs.json"), r#"{"chart.eth": false}"#).unwrap();
    let off: std::collections::HashSet<BrokerId> = [BrokerId::Alpaca].into_iter().collect();
    set_order(normalize_order(&["schwab".into(), "bogus".into()]), off);
    save_order(&dir).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(saved["chart.eth"], false);
    assert_eq!(saved["data.sources"], json!(["schwab", "ibkr", "etrade", "tastytrade", "tradier", "alpaca", "public", "webull", "tradestation", "moomoo"]));
    assert_eq!(saved["data.sources.off"], json!(["alpaca"]));
    set_order(DEFAULT_ORDER.to_vec(), Default::default());
    load_order(&dir);
    assert_eq!(order()[0], BrokerId::Schwab);
    assert!(disabled().contains(&BrokerId::Alpaca));
    set_order(DEFAULT_ORDER.to_vec(), Default::default());
    save_order(&dir).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert!(saved.get("data.sources").is_none() && saved.get("data.sources.off").is_none(), "defaults remove the keys");

    // Connect returns the credential for the secure store; begin/finish keep the sign-in state in memory.
    let m = json!({"token": "  dummy-tradier-token \n"});
    let c = connect(BrokerId::Tradier, m.as_object().unwrap()).unwrap();
    assert_eq!(c.creds.to_json_string(), r#"{"token":"dummy-tradier-token"}"#);
    disconnect(BrokerId::Tradier);
    let v = json!({"appKey": "dummy-app-key", "appSecret": "dummy-app-secret"});
    let begin = begin_oauth(BrokerId::Schwab, v.as_object().unwrap()).unwrap();
    let state = begin["state"].as_str().unwrap().to_string();
    assert!(begin["authorizeUrl"].as_str().unwrap().contains(&format!("state={state}")));
    assert!(!begin.to_string().contains("dummy-app-secret"), "begin never echoes the secret");
    broker::set_transport(Some(Arc::new(Fake::new().on("/v1/oauth/token", 200, &fixture("schwab_token.json")))));
    assert!(finish_oauth(BrokerId::Schwab, "https://127.0.0.1/?code=C&state=wrong").is_err());
    let done = finish_oauth(BrokerId::Schwab, &format!("https://127.0.0.1/?code=C&state={state}")).unwrap();
    assert_eq!(done.creds.get("refreshToken"), Some("dummy-refresh-0000"));
    assert!(matches!(status(BrokerId::Schwab), Status::Connected { until: Some(_) }));
    assert!(finish_oauth(BrokerId::Schwab, "C").is_err(), "a sign-in finishes once");
    disconnect(BrokerId::Schwab);
    broker::set_transport(None);
}

/// A clean hub: nothing connected, the shipped order, nothing switched off.
fn fresh_hub() {
    for b in BrokerId::ALL {
        disconnect(b);
    }
    set_order(DEFAULT_ORDER.to_vec(), Default::default());
    take_switched_on();
}

/// Brokers that aren't connected make no request at all: routing, the free feeds' fallback notes, the source label,
/// the Settings rows, the route info and the test call, with no credential, with one that needs a new sign-in, and
/// with an empty off list (every broker "on" as earlier versions saved it).
#[test]
fn unconnected_brokers_make_no_requests() {
    let _serial = serial();
    fresh_hub();
    let fake = Arc::new(Fake::new());
    broker::set_transport(Some(fake.clone()));
    let syms: Vec<String> = ["AAPL", "SPY", "MSFT", "^SPX", "TSX:SHOP"].iter().map(|s| s.to_string()).collect();
    let exercise = || {
        assert!(route_quotes(&syms).is_empty());
        assert!(route_bars("AAPL", Interval::D1).is_none());
        assert!(route_bars("SPY", Interval::M5).is_none());
        assert!(route_option_chain("AAPL", None, 0.04).is_none());
        assert!(route_search("apple").is_empty());
        note_fallback("AAPL", Capability::Quotes);
        assert_eq!(label("AAPL"), "Yahoo", "no broker: the label still says the source");
        let info = route_info("AAPL");
        for c in ["quotes", "bars", "options", "search"] {
            assert_eq!(info["routes"][c], json!([]), "{c}");
        }
        for mobile in [false, true] {
            for r in sources_json(mobile)["sources"].as_array().unwrap() {
                assert_eq!(r["enabled"], false, "{} is off", r["id"]);
                assert_eq!(r["switchable"], false, "{}'s switch can't be used", r["id"]);
            }
        }
        for b in BrokerId::ALL {
            assert!(!is_on(b) && !is_connected(b));
            assert!(!any_active(Capability::Quotes));
        }
    };
    // Nothing stored.
    exercise();
    for b in BrokerId::ALL {
        assert_eq!(broker::test(b), Err(BrokerError::NotConnected), "{b:?}");
    }
    // Credentials whose sign-in the broker ended (kept in the secure store, `reconnect::ENDED`) and an incomplete one
    // (keys saved, no sign-in finished).
    set_credential(BrokerId::Etrade, Some(Creds::default().with("consumerKey", "k").with("consumerSecret", "s").with("token", "t").with("tokenSecret", "x").with(reconnect::ENDED, "1")));
    set_credential(BrokerId::Schwab, Some(Creds::default().with("appKey", "k").with("appSecret", "s").with("refreshToken", "r").with("refreshIssued", "0").with(reconnect::ENDED, "1")));
    set_credential(BrokerId::Ibkr, Some(Creds::default().with("gateway", "https://localhost:5000").with(reconnect::ENDED, "1")));
    set_credential(BrokerId::Tastytrade, Some(Creds::default().with("clientSecret", "s")));
    set_credential(BrokerId::Alpaca, Some(Creds::default().with("keyID", "k")));
    exercise();
    // The keep-alive asks nothing of them either, and their test call says to reconnect without a request.
    assert_eq!(tick(), reconnect::TICK);
    for b in [BrokerId::Etrade, BrokerId::Schwab, BrokerId::Ibkr] {
        assert!(matches!(broker::test(b), Err(BrokerError::Auth(_))), "{b:?}");
        assert_eq!(sign_in_state(b), SignIn::NeedsReconnect);
    }
    assert!(set_enabled(BrokerId::Schwab, true).is_err(), "a broker that needs a sign-in can't be switched on");
    assert!(set_enabled(BrokerId::Tradier, true).is_err());
    assert!(!is_on(BrokerId::Tradier));
    assert!(fake.requests().is_empty(), "requests: {:?}", fake.requests().iter().map(|r| r.url.clone()).collect::<Vec<_>>());
    fresh_hub();
    broker::set_transport(None);
}

/// On / off: off until connected; a connection switches it on; only a connected broker can be switched on; earlier
/// versions' prefs.json (an off list where an unconnected broker is "on") reads as off; Reset switches every broker off;
/// prefs.json is written whole and one that doesn't read is moved aside, not written over.
#[test]
fn switches_follow_the_connection() {
    let _serial = serial();
    fresh_hub();
    let fake = Arc::new(Fake::new().on("api.tradier.com/v1/markets/quotes", 200, &fixture("tradier_quotes.json")));
    broker::set_transport(Some(fake.clone()));
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("broker-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // An earlier version's prefs.json: Alpaca switched off, everything else "on" but nothing connected.
    std::fs::write(dir.join("prefs.json"), r#"{"chart.eth": false, "data.sources.off": ["alpaca"]}"#).unwrap();
    load_order(&dir);
    assert!(BrokerId::ALL.iter().all(|b| !is_on(*b)), "not connected: off");
    assert_eq!(off_now().len(), BrokerId::ALL.len());

    // Connecting switches it on (and says so once, for the shell that keeps prefs.json).
    let c = connect(BrokerId::Tradier, json!({"token": "dummy-tradier-token"}).as_object().unwrap()).unwrap();
    assert!(!c.creds.is_empty());
    assert!(is_on(BrokerId::Tradier) && is_connected(BrokerId::Tradier));
    assert_eq!(take_switched_on(), vec![BrokerId::Tradier]);
    assert!(take_switched_on().is_empty());
    let row = |id: &str| sources_json(false)["sources"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap().clone();
    assert_eq!((row("tradier")["enabled"].clone(), row("tradier")["switchable"].clone()), (json!(true), json!(true)));
    assert_eq!((row("alpaca")["enabled"].clone(), row("alpaca")["switchable"].clone()), (json!(false), json!(false)));
    assert_eq!(route_quotes(&["AAPL".into()]).len(), 1);

    // A connected broker can be switched off and on again; one that isn't connected can't be switched on.
    set_enabled(BrokerId::Tradier, false).unwrap();
    assert!(!is_on(BrokerId::Tradier) && is_connected(BrokerId::Tradier));
    let n = fake.requests().len();
    assert!(route_quotes(&["AAPL".into()]).is_empty());
    assert_eq!(fake.requests().len(), n, "switched off: no request");
    set_enabled(BrokerId::Tradier, true).unwrap();
    let e = set_enabled(BrokerId::Alpaca, true).unwrap_err();
    assert!(e.contains("isn't connected"), "{e}");
    assert!(!is_on(BrokerId::Alpaca));

    // Saved whole, other keys kept; only the switched-off list ("data.sources.off") is written, as before.
    save_order(&dir).unwrap();
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("prefs.json")).unwrap()).unwrap();
    assert_eq!(saved["chart.eth"], false);
    assert_eq!(saved["data.sources.off"], json!(["alpaca"]));
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, vec!["prefs.json".to_string()], "no temporary file left");

    // Disconnecting turns it off (nothing to switch: it isn't connected any more); connecting again turns it on.
    disconnect(BrokerId::Tradier);
    assert!(!is_on(BrokerId::Tradier));
    assert!(set_enabled(BrokerId::Tradier, true).is_err());
    connect(BrokerId::Tradier, json!({"token": "dummy-tradier-token"}).as_object().unwrap()).unwrap();
    assert!(is_on(BrokerId::Tradier));

    // Reset to defaults: the shipped order, every broker off, connected ones included.
    set_order(normalize_order(&["alpaca".into()]), Default::default());
    reset_order();
    assert_eq!(order(), DEFAULT_ORDER.to_vec());
    assert!(BrokerId::ALL.iter().all(|b| !is_on(*b)));
    assert!(is_connected(BrokerId::Tradier), "the connection is kept");
    save_order(&dir).unwrap();
    load_order(&dir);
    assert!(!is_on(BrokerId::Tradier), "still off after a restart");

    // A prefs.json that doesn't read is moved aside, never written over.
    std::fs::write(dir.join("prefs.json"), "{\"chart.eth\": fal").unwrap();
    save_order(&dir).unwrap();
    let names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let aside: Vec<&String> = names.iter().filter(|n| n.starts_with("prefs-damaged-")).collect();
    assert_eq!(aside.len(), 1, "{names:?}");
    assert_eq!(std::fs::read_to_string(dir.join(aside[0])).unwrap(), "{\"chart.eth\": fal");
    let _ = chartizer_core::userfile::take_notices();

    let _ = std::fs::remove_dir_all(&dir);
    fresh_hub();
    broker::set_transport(None);
}

#[test]
fn status_labels() {
    let _serial = serial();
    assert_eq!(Status::NotSetUp.label(0.0), "Not connected");
    assert_eq!(Status::Connected { until: None }.label(0.0), "Connected");
    assert_eq!(Status::Connected { until: Some(6.5 * 86400.0) }.label(0.0), "Connected for 6 more days");
    assert_eq!(Status::Connected { until: Some(5.0 * 3600.0) }.label(0.0), "Connected for 5 more hours");
    assert_eq!(Status::Connected { until: Some(100.0) }.label(200.0), "Connected", "an estimate that has passed isn't a countdown");
    assert_eq!(Status::NeedsSignIn("x".into()).label(0.0), "Sign in again: x");
    assert_eq!(BrokerId::from_id("IBKR"), Some(BrokerId::Ibkr));
    assert_eq!(base_minutes(Interval::M45, &[1, 5, 15, 30]), 15);
    assert_eq!(base_minutes(Interval::H2, &[1, 5, 10, 15, 30]), 30);
}

// MARK: - Read-only check

/// No broker module names an order, trade, account, balance, position or transfer endpoint. The one documented
/// exception: IBKR's gateway requires its account list (/iserver/accounts) once before market-data snapshots answer;
/// it is only read, and its answer is ignored (`ibkr::ACCOUNTS_PATH`).
/// A second one: Public puts an id of the brokerage account in every market-data address, so its list is read once for
/// that id and nothing else (`public::ACCOUNT_LIST_PATH`), unless the person typed the id in the setup form.
#[test]
fn broker_modules_name_no_order_or_account_endpoints() {
    let _serial = serial();
    const FORBIDDEN: [&str; 14] = [
        "/orders", "/order", "/accounts", "/account", "/trade", "/trading", "/positions", "/position", "/balances", "/balance",
        "/transfers", "/transfer", "/portfolio", "/preview",
    ];
    const ALLOWED: [&str; 2] = ["/iserver/accounts", "/userapigateway/trading/account"];
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("src/broker");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    // The C ABI's broker calls and the Mac / iPhone shell's broker code (thin wrappers over this module).
    let repo = root.join("../..");
    for f in ["core/chartizer-ffi/src/swift_broker.rs", "core/chartizer-ffi/src/broker_call.rs", "apps/apple/Sources/ChartizerCore/Brokers.swift",
              "apps/apple/Sources/ChartizerCore/TokenBrokers.swift", "apps/apple/Tests/ChartizerTests/BrokerRecordTests.swift",
              "apps/apple/Sources/ChartizerCore/DXLinkCandles.swift",
              "apps/apple/Sources/ChartizerCore/IBKRBroker.swift", "apps/apple/Sources/ChartizerCore/DataSourcesView.swift",
              "apps/apple/Sources/ChartizerCore/BrokerReconnect.swift"] {
        let p = repo.join(f);
        if p.exists() {
            files.push(p);
        } else {
            assert!(f.ends_with("TokenBrokers.swift"), "{f} is missing");
        }
    }
    let mut checked = 0;
    for p in files {
        if !matches!(p.extension().and_then(|x| x.to_str()), Some("rs" | "swift")) {
            continue;
        }
        let mut src = std::fs::read_to_string(&p).unwrap().to_lowercase();
        for a in ALLOWED {
            src = src.replace(a, "");
        }
        for f in FORBIDDEN {
            for (i, _) in src.match_indices(f) {
                // A whole path segment ("/trade\"", "/orders?"), not the start of a longer word ("/tradier").
                let next = src[i + f.len()..].chars().next().unwrap_or(' ');
                assert!(next.is_ascii_alphanumeric(), "{} names a forbidden endpoint fragment {f:?}", p.display());
            }
        }
        checked += 1;
    }
    assert!(checked >= 12, "every broker module and shell file was read");
}

/// Broker times in the forms their APIs give them: seconds, milliseconds, numeric text, RFC 3339.
#[test]
fn broker_times() {
    use chartizer_data::broker::time_of;
    use serde_json::json;
    assert_eq!(time_of(&json!(1_797_022_799)), Some(1_797_022_799.0));
    assert_eq!(time_of(&json!(1_797_022_799_500i64)), Some(1_797_022_799.5));
    assert_eq!(time_of(&json!("1797022799")), Some(1_797_022_799.0));
    assert_eq!(time_of(&json!("2026-12-11T20:59:59Z")), Some(1_797_022_799.0));
    assert_eq!(time_of(&json!("2026-12-11T15:59:59.250-05:00")), Some(1_797_022_799.25));
    assert_eq!(time_of(&json!(0)), None);
    assert_eq!(time_of(&json!(null)), None);
    assert_eq!(time_of(&json!("soon")), None);
}

/// The source label says the quote's source and the session that source gave (fresh.rs picks the source).
#[test]
fn label_says_source_and_session() {
    let _serial = serial();
    fresh_hub();
    let fake = Arc::new(Fake::new().on("api.tradier.com/v1/markets/quotes", 200, &fixture("tradier_quotes.json")));
    broker::set_transport(Some(fake));
    set_credential(BrokerId::Tradier, Some(Creds::parse(r#"{"token": "dummy-tradier-token"}"#)));
    note_quote("ZZLBL", "Tradier", Some("post"));
    assert_eq!(label("ZZLBL"), "Tradier · after hours · Yahoo history");
    note_quote("ZZLBL", "Yahoo", Some("overnight"));
    assert_eq!(label("ZZLBL"), "Yahoo · overnight");
    note_quote("ZZLBL", "Yahoo", None);
    assert_eq!(label("ZZLBL"), "Yahoo", "no session given: none shown");
    note_quote("ZZLBL", "Tradier", Some("pre"));
    assert_eq!(label("ZZLBL"), "Tradier · pre-market · Yahoo history");
    disconnect(BrokerId::Tradier);
    assert_eq!(label("ZZLBL"), "Yahoo", "disconnected: its quote and session go, the free feed is named");
    broker::set_transport(None);
}
