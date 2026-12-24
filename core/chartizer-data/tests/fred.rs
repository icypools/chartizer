//! FRED's CSV read as the Swift app read it (FREDProvider, recorded in tests/fixtures/fred/swift-answers.json from a
//! saved download and a file of odd rows: CR LF, missing values, signs, short dates; a value that isn't a finite number is no row).

use serde_json::Value;

/// They share the FRED key, its switches and the transport hook (fred.rs, net.rs).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

mod common;
use common::{fixture, hexes};

#[test]
fn reads_as_swift_did() {
    let _serial = serial();
    let answers: Value = serde_json::from_slice(&fixture("fred", "swift-answers.json")).unwrap();
    for name in ["DGS10.csv", "edge.csv"] {
        let got = hexes(&chartizer_data::fred::parse(&fixture("fred", name)));
        let want: Vec<Vec<String>> = serde_json::from_value(answers[name].clone()).unwrap();
        assert_eq!(got.len(), want.len(), "{name}");
        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{name} row {i}");
        }
    }
}

/// Live: `cargo test -p chartizer-data --test fred -- --ignored`. Without the Apple transport (URLSession) FRED's bot
/// manager drops the request (see fred.rs): this checks that it still does, so the doc stays true, and that the error
/// is a network error rather than a bad parse. On the Mac and iOS RustDataTests.testLiveFRED loads it.
#[test]
#[ignore]
fn live_without_apple_transport_is_dropped() {
    let _serial = serial();
    // The download as the Mac would try it (here, without a key, FRED series answer "add a key" without asking).
    chartizer_data::fred::set_public_download(Some(true));
    match chartizer_data::fred::bars("FRED:DGS10", chartizer_core::Interval::D1) {
        Err(chartizer_data::DataError::Network(_)) => {}
        Ok(b) => panic!("FRED answered ureq ({} bars): update fred.rs and the routing notes", b.len()),
        Err(e) => panic!("unexpected: {e}"),
    }
}

/// The FRED key rule, with a fake key and a mock FRED (the transport hook; no network): the API only where the public
/// download doesn't work or failed, "add a key" without one, which source served for the label, and the key never in
/// an error. One test: the key, the switches and the transport are process-wide.
#[test]
fn api_key_rule() {
    let _serial = serial();
    use chartizer_core::feeds::FeedDelay;
    use chartizer_core::Interval::D1;
    use chartizer_data::{fred, net, DataError};
    use std::sync::{Arc, Mutex};
    const KEY: &str = "fakekey0123456789abcdef0123456789";
    let api_body = br#"{"observations":[{"date":"2026-12-10","value":"4.10"},{"date":"2026-12-11","value":"."},{"date":"2026-12-12","value":"4.20"}]}"#;
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    // The mock: the download answers `download` (status), the API the observations or why it refused.
    let mock = |download: u16, api: u16| {
        let rec = seen.clone();
        net::set_transport(Some(Box::new(move |r: &net::Request| {
            rec.lock().unwrap().push(r.url.to_string());
            if r.url.starts_with("https://mock-download/") {
                return if download == 0 { Err(format!("timed out: {}", r.url)) } else { Ok((download, b"DATE,DGS10\n2026-12-11,4.00\n".to_vec()).into()) };
            }
            match api {
                0 => Err(format!("connection reset: {}", r.url)),
                200 => Ok((200, api_body.to_vec()).into()),
                c => Ok((c, format!(r#"{{"error_code":{c},"error_message":"Bad Request. The value {KEY} for variable api_key is not registered."}}"#).into_bytes()).into()),
            }
        })));
        fred::set_bases("https://mock-api", "https://mock-download");
        seen.lock().unwrap().clear();
    };
    let label = |s: &str| match fred::badge(s, Some(FeedDelay::EndOfDay { source: "FRED".into() })) {
        Some(FeedDelay::EndOfDay { source }) => source,
        d => panic!("{d:?}"),
    };

    // Linux / Windows / Android: no public download.
    fred::set_public_download(Some(false));
    fred::set_key(None);
    mock(200, 200);
    match fred::bars("FRED:DGS10", D1) {
        Err(DataError::BadResponse(m)) => assert_eq!(m, fred::NEED_KEY),
        r => panic!("{r:?}"),
    }
    assert!(seen.lock().unwrap().is_empty(), "nothing asked without a key");
    // A watchlist row's reason (streamPoll's "missing"): FRED series only, and only while the key is missing.
    assert_eq!(chartizer_data::router::missing_reason("FRED:UNRATE"), Some(fred::NEED_KEY_SHORT));
    assert_eq!(chartizer_data::router::missing_reason("DE10Y"), None, "CNBC first, FRED only its fallback");
    assert_eq!(chartizer_data::router::missing_reason("FRED:DGS10"), Some(fred::NEED_KEY_SHORT));
    assert_eq!(chartizer_data::router::missing_reason("AAPL"), None);
    fred::set_key(Some(&format!("  {KEY}\n")));
    assert!(fred::has_key());
    assert_eq!(chartizer_data::router::missing_reason("FRED:UNRATE"), None);
    mock(200, 200);
    let b = fred::bars("FRED:DGS10", D1).unwrap();
    assert_eq!(b.iter().map(|x| x.close).collect::<Vec<_>>(), vec![4.10, 4.20], "missing values skipped");
    let urls = seen.lock().unwrap().clone();
    assert_eq!(urls, vec![format!("https://mock-api/fred/series/observations?series_id=DGS10&api_key={KEY}&file_type=json")]);
    assert_eq!(fred::served("FRED:DGS10"), Some(fred::Served::Api));
    assert_eq!(label("FRED:DGS10"), "FRED API");
    assert_eq!(fred::quote("FRED:DGS10").map(|q| (q.price, q.previous_close)), Some((4.20, 4.10)));
    // A refused key, a dropped connection: said, without the key.
    for api in [400, 0] {
        mock(200, api);
        let e = fred::bars("FRED:DGS10", D1).unwrap_err().to_string();
        assert!(!e.contains(KEY), "{e}");
        assert!(if api == 400 { e.contains("not registered") } else { e.contains("connection reset") }, "{e}");
    }

    // The Mac and iPhone: the public download first.
    fred::set_public_download(Some(true));
    mock(200, 200);
    assert_eq!(fred::bars("FRED:DGS10", D1).unwrap().len(), 1);
    assert_eq!(seen.lock().unwrap().len(), 1, "the download only");
    assert_eq!(label("FRED:DGS10"), "FRED");
    // Blocked or timed out: the API with the key.
    for download in [403, 0] {
        mock(download, 200);
        assert_eq!(fred::bars("FRED:DGS10", D1).unwrap().len(), 2, "{download}");
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert_eq!(label("FRED:DGS10"), "FRED API");
    }
    // No key: as before (the download's own error).
    fred::set_key(Some(""));
    assert!(!fred::has_key());
    mock(403, 200);
    assert_eq!(fred::bars("FRED:DGS10", D1).unwrap_err().to_string(), "HTTP 403 from FRED");
    assert_eq!(seen.lock().unwrap().len(), 1);

    fred::set_public_download(None);
    fred::set_bases("", "");
    net::set_transport(None);
}

/// Economic-data search (validation 2026-12-16: "unrate", "FRED:UNRATE", "unemployment rate" found nothing on all
/// five): the curated FRED series show offline with no key; FRED's own series search adds more with a key; where FRED
/// needs a key (Linux, Windows, Android) the hits say so.
#[test]
fn economic_data_search() {
    let _serial = serial();
    use chartizer_data::{fred, net};
    use std::sync::{Arc, Mutex};
    const KEY: &str = "fakekey0123456789abcdef0123456789";
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let rec = seen.clone();
    net::set_transport(Some(Box::new(move |r: &net::Request| {
        rec.lock().unwrap().push(r.url.to_string());
        if r.url.starts_with("https://mock-api/fred/series/search") {
            return Ok((200, br#"{"seriess":[{"id":"UNRATE","title":"Unemployment Rate","frequency_short":"M"},
                {"id":"LNS14000006","title":"Unemployment Rate - Black or African American","frequency_short":"M"},
                {"id":"OLDONE","title":"Old rate (DISCONTINUED)","frequency_short":"Q"}]}"#
                .to_vec()).into());
        }
        Err("offline".into())
    })));
    fred::set_bases("https://mock-api", "https://mock-download");

    // Linux / Windows / Android without a key: found offline, marked, nothing asked.
    fred::set_public_download(Some(false));
    fred::set_key(None);
    for q in ["unrate", "FRED:UNRATE", "unemployment rate", "UNEMPLOYMENT RATE"] {
        let h = chartizer_data::search(q, &[], false);
        let u = h.iter().find(|x| x.symbol == "FRED:UNRATE").unwrap_or_else(|| panic!("{q}: {h:?}"));
        assert_eq!((u.name.as_str(), u.kind.as_str()), ("Unemployment Rate", "econ"));
        assert_eq!(u.exchange, format!("🇺🇸 FRED · {}", fred::SEARCH_NEEDS_KEY), "{q}");
    }
    assert!(fred::search("unemployment").is_empty(), "no key: FRED's search isn't asked");
    assert!(seen.lock().unwrap().is_empty());

    // With a key: FRED's series search, no "needs a key".
    fred::set_key(Some(KEY));
    let h = fred::search("FRED:unemployment rate");
    assert_eq!(h.iter().map(|x| x.symbol.as_str()).collect::<Vec<_>>(), vec!["FRED:UNRATE", "FRED:LNS14000006"], "discontinued left out");
    assert_eq!(h[0].name, "Unemployment Rate (M)");
    let url = seen.lock().unwrap().last().cloned().unwrap();
    assert!(url.starts_with("https://mock-api/fred/series/search?search_text=unemployment%20rate&api_key="), "{url}");
    let h = chartizer_data::search("unrate", &[], false);
    assert_eq!(h.iter().find(|x| x.symbol == "FRED:UNRATE").unwrap().exchange, "🇺🇸 FRED");

    // The Mac and iPhone (public download): never marked, key or not.
    fred::set_key(None);
    fred::set_public_download(Some(true));
    let h = chartizer_data::search("unrate", &[], false);
    assert_eq!(h.iter().find(|x| x.symbol == "FRED:UNRATE").unwrap().exchange, "🇺🇸 FRED");

    fred::set_public_download(None);
    fred::set_bases("", "");
    net::set_transport(None);
}
