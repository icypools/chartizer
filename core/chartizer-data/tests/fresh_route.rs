//! The router's quotes when a broker and Yahoo both carry a symbol (router.rs `stocks_quotes`, fresh.rs): the
//! freshest wins, judged from the two answers' own timestamps; the label says which and its session. Offline: a fake
//! broker transport and a fake Yahoo answer (the saved AAPL 15-minute chart, whose newest bar is an after-hours one
//! at 1797037173).

mod common;
use chartizer_data::broker::http::Fake;
use chartizer_data::broker::{self, label, set_credential, BrokerId, Creds};
use chartizer_data::{net, router};
use std::sync::Arc;

/// Both tests change the broker hub, its transport and the freshness tracker: they take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn tradier(trade_ms: i64) -> String {
    format!(r#"{{"quotes": {{"quote": {{"symbol": "AAPL", "last": 251.0, "prevclose": 248.5, "trade_date": {trade_ms}}}}}}}"#)
}

fn quotes(brokers: bool) -> chartizer_data::Quote {
    let r = router::Route { extended: false, brokers };
    router::quotes(&["AAPL".to_string()], r, chrono_tz::America::New_York, &mut router::Notes::default())["AAPL"]
}

#[test]
fn the_freshest_source_serves_the_quote() {
    let _serial = serial();
    let yahoo = common::fixture("yahoo-quotes", "aapl-15m.json");
    net::set_transport(Some(Box::new(move |r: &net::Request| {
        if r.url.contains("finance.yahoo.com/v8/finance/chart/AAPL") { Ok((200, yahoo.clone())) } else { Err(format!("offline: {}", r.url)) }
    })));
    set_credential(BrokerId::Tradier, Some(Creds::parse(r#"{"token": "dummy-tradier-token"}"#)));
    let at = |ms: i64| {
        let f = Arc::new(Fake::new().on("api.tradier.com/v1/markets/quotes", 200, &tradier(ms)));
        broker::set_transport(Some(f.clone()));
        f
    };

    // The broker's last trade is the close (15:59:59); Yahoo has an after-hours trade at 1797037173: Yahoo's quote.
    let f = at(1_797_022_799_000);
    let q = quotes(true);
    assert_eq!(f.requests().len(), 1, "the broker is asked as before");
    assert_eq!((q.price, q.ext.is_some(), q.ext_label), (338.65, true, Some("post")));
    assert_eq!(label("AAPL"), "Yahoo · after hours");

    // The broker's trade is 30 s newer than Yahoo's: within the tolerance either way, the broker (higher priority).
    at(1_797_037_203_000);
    let q = quotes(true);
    // Its one last price is an after-hours trade (its time says so): it goes under the exchange's close.
    assert_eq!((q.price, q.ext, q.ext_label), (338.65, Some(251.0), Some("post")));
    assert_eq!(label("AAPL"), "Tradier · after hours · Yahoo history");
    assert_eq!(chartizer_data::source::label("AAPL").as_deref(), Some("Tradier · after hours · Yahoo history"), "the chart's label is the same rule");

    // The broker fails: Yahoo, at once.
    broker::set_transport(Some(Arc::new(Fake::new().on("api.tradier.com", 500, "busy"))));
    assert_eq!(quotes(true).price, 338.65);
    assert_eq!(label("AAPL"), "Yahoo · after hours");

    // Its timestamp moves ahead again: back to the broker.
    at(1_797_040_000_000);
    assert_eq!(quotes(true).ext, Some(251.0));

    // Brokers not in play for this call (the shell asked without them): Yahoo, and the broker isn't asked.
    let f = at(1_797_050_000_000);
    assert_eq!(quotes(false).price, 338.65);
    assert!(f.requests().is_empty());

    broker::disconnect(BrokerId::Tradier);
    broker::set_transport(None);
    net::set_transport(None);
}

/// A broker backing off (its timestamp stopped) is asked again from the first poll once its credential changes or it
/// is disconnected: what it answered before doesn't stand in for the new connection.
#[test]
fn a_new_credential_ends_the_back_off() {
    let _serial = serial();
    let creds = || Some(Creds::parse(r#"{"token": "dummy-tradier-token-2"}"#));
    set_credential(BrokerId::Tradier, creds());
    let syms = ["MSFT".to_string()];
    let ask = || broker::route_quotes_by(&syms);
    let f2 = Arc::new(Fake::new().on("api.tradier.com/v1/markets/quotes", 200, &tradier(1_797_022_799_000).replace("AAPL", "MSFT")));
    broker::set_transport(Some(f2.clone()));
    for _ in 0..6 {
        assert_eq!(ask().len(), 1);
    }
    assert!(f2.requests().len() < 6, "backing off: {} requests in 6 polls", f2.requests().len());
    // Connected again (a new credential), and the broker now fails: it is asked, and its old quote doesn't stand in.
    set_credential(BrokerId::Tradier, creds());
    let bad = Arc::new(Fake::new().on("api.tradier.com", 500, "busy"));
    broker::set_transport(Some(bad.clone()));
    assert!(ask().is_empty());
    assert_eq!(bad.requests().len(), 1);
    broker::disconnect(BrokerId::Tradier);
    broker::set_transport(None);
}

/// No broker connected (E*TRADE signed out at the end of its day, or none set up): the chart's source label still
/// shows, saying Yahoo and the session Yahoo's own answer gives.
#[test]
fn without_a_broker_the_label_says_yahoo_and_its_session() {
    let _serial = serial();
    for b in BrokerId::ALL {
        broker::disconnect(b);
    }
    let yahoo = common::fixture("yahoo-quotes", "aapl-15m.json");
    net::set_transport(Some(Box::new(move |r: &net::Request| {
        if r.url.contains("finance.yahoo.com/v8/finance/chart/AAPL") { Ok((200, yahoo.clone())) } else { Err(format!("offline: {}", r.url)) }
    })));
    assert!(!broker::any_active(broker::Capability::Quotes));
    assert_eq!(quotes(true).price, 338.65);
    assert_eq!(chartizer_data::source::label("AAPL").as_deref(), Some("Yahoo · after hours"));
    net::set_transport(None);
}
