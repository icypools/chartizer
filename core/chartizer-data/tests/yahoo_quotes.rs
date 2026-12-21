//! Yahoo quotes as the Swift app read them (YahooProvider.quotes, recorded in tests/fixtures/yahoo-quotes/
//! swift-answers.json): saved AAPL / SPY 15-minute answers with pre/post-market, an index, FX and a future, and odd
//! answers (a pre-market last bar, a null last time, no closes, no price), each read with and without the extended
//! session.

mod common;
use chartizer_data::parse_yahoo_quote;
use common::{fixture, hex};
use serde_json::{json, Value};

#[test]
fn as_swift_did() {
    let a: Value = serde_json::from_slice(&fixture("yahoo-quotes", "swift-answers.json")).unwrap();
    for n in ["aapl-15m", "spy-15m", "gspc", "eur", "es", "pre", "pre2", "regular", "lastnull", "noclose", "noprice", "nometa"] {
        let v: Value = chartizer_data::net::json(&fixture("yahoo-quotes", &format!("{n}.json"))).unwrap();
        for (ext, k) in [(true, "ext"), (false, "plain")] {
            let got = parse_yahoo_quote(&v["chart"]["result"][0], ext).map(|(q, m)| {
                json!({"price": hex(q.price), "prev": hex(q.previous_close), "ext": q.ext.map(hex), "extLabel": q.ext_label,
                       "name": m.name, "exchange": m.exchange, "currency": m.currency})
            });
            let mut want = a[format!("{n}|{k}")].clone();
            // The pre- / post-market session now comes from Yahoo's own trading periods in the answer, not from New
            // York hours: EUR/USD's answer says it has no pre/post-market, and the synthetic "pre" answers give no
            // periods, so none of them has an extended price.
            if k == "ext" && ["eur", "pre", "pre2"].contains(&n) {
                (want["ext"], want["extLabel"]) = (Value::Null, Value::Null);
            }
            assert_eq!(got.unwrap_or(Value::Null), want, "{n} {k}");
        }
    }
}

/// The quote's times and session come from Yahoo's answer: regularMarketTime, the last bar's time, and the trading
/// periods the answer gives (no hours of the day).
#[test]
fn times_and_session_from_the_answer() {
    let v: Value = chartizer_data::net::json(&fixture("yahoo-quotes", "aapl-15m.json")).unwrap();
    let (q, _) = parse_yahoo_quote(&v["chart"]["result"][0], true).unwrap();
    assert_eq!((q.time, q.ext_time), (Some(1_797_022_801.0), Some(1_797_037_173.0)));
    assert_eq!((q.ext_label, q.session), (Some("post"), Some("post")));
    // Without the extended session: the regular price, traded at the end of Yahoo's regular period.
    let (q, _) = parse_yahoo_quote(&v["chart"]["result"][0], false).unwrap();
    assert_eq!((q.ext, q.session), (None, Some("closed")));
    // A currency: Yahoo says it has no pre/post-market, so no session is claimed.
    let v: Value = chartizer_data::net::json(&fixture("yahoo-quotes", "eur.json")).unwrap();
    let (q, _) = parse_yahoo_quote(&v["chart"]["result"][0], true).unwrap();
    assert_eq!((q.ext, q.session), (None, None));

    // The per-day periods (meta.tradingPeriods) count as well as the current one.
    let meta = json!({"tradingPeriods": {
        "pre": [[{"start": 100, "end": 200}], [{"start": 1100, "end": 1200}]],
        "regular": [[{"start": 200, "end": 500}], [{"start": 1200, "end": 1500}]],
        "post": [[{"start": 500, "end": 700}], [{"start": 1500, "end": 1700}]]}});
    let m = meta.as_object().unwrap();
    let s = |t: f64| chartizer_data::yahoo_session(m, t);
    assert_eq!([s(150.0), s(300.0), s(600.0), s(900.0), s(1150.0), s(1600.0)], [Some("pre"), Some("regular"), Some("post"), Some("overnight"), Some("pre"), Some("post")]);
    assert_eq!(chartizer_data::yahoo_session(json!({}).as_object().unwrap(), 300.0), None, "no periods: nothing claimed");
}

/// A synthetic chart answer: periods pre 100–200, regular 200–500, post 500–700, the last bar at `last_t`.
fn synthetic(last_t: f64) -> Value {
    json!({"meta": {"regularMarketPrice": 100.0, "chartPreviousClose": 98.0, "regularMarketTime": 500, "fulldayPrice": 97.5,
        "currentTradingPeriod": {"pre": {"start": 100, "end": 200}, "regular": {"start": 200, "end": 500}, "post": {"start": 500, "end": 700}}},
        "timestamp": [600, last_t], "indicators": {"quote": [{"close": [99.0, 99.5]}]}})
}

/// Yahoo's bar stamped at the after-hours period's end (its 20:00 bar) is still after hours: the row keeps its post
/// line (it read as overnight, and the line went).
#[test]
fn a_bar_at_the_post_end_is_post() {
    let (q, _) = parse_yahoo_quote(&synthetic(700.0), true).unwrap();
    assert_eq!((q.ext, q.ext_label, q.session), (Some(99.5), Some("post"), Some("post")));
    // A bar past the end is overnight: no post line from it.
    let (q, _) = parse_yahoo_quote(&synthetic(800.0), true).unwrap();
    assert_eq!((q.ext, q.session), (None, Some("overnight")));
}

/// The overnight price (fulldayPrice) becomes the quote's extended price, labelled "night", in the overnight session.
#[test]
fn overnight_price_is_the_night_line() {
    let (mut q, _) = parse_yahoo_quote(&synthetic(700.0), true).unwrap();
    chartizer_data::with_overnight(&mut q, 97.5, 900.0);
    assert_eq!((q.ext, q.ext_label, q.ext_time, q.session), (Some(97.5), Some("night"), Some(900.0), Some("overnight")));
    assert_eq!(q.newest(), Some(900.0), "the overnight price is the newest");
    // Its move is against the regular close.
    assert!(((q.ext.unwrap() - q.price) / q.price * 100.0 + 2.5).abs() < 1e-9);
}

/// Overnight candles from the prices the app saw: clock-aligned, opening at their first price (no wick back to the
/// close before), only after the source's newest bar.
#[test]
fn overnight_candles_from_ticks() {
    use chartizer_data::overnight::candles;
    let ticks = [(3500.0, 10.0), (3610.0, 11.0), (3700.0, 9.0), (4000.0, 10.5), (7300.0, 12.0)];
    let b = candles(&ticks, 3600.0, 3600.0);
    assert_eq!(b.len(), 2);
    assert_eq!((b[0].time, b[0].open, b[0].high, b[0].low, b[0].close), (3600.0, 11.0, 11.0, 9.0, 10.5));
    assert_eq!((b[1].time, b[1].open, b[1].high, b[1].low, b[1].close), (7200.0, 12.0, 12.0, 12.0, 12.0));
    // A price seen again unchanged keeps the time it was first seen at.
    chartizer_data::overnight::reset();
    assert_eq!(chartizer_data::overnight::seen("ZZTEST", 5.0, 100.0), 100.0);
    assert_eq!(chartizer_data::overnight::seen("zztest", 5.0, 160.0), 100.0);
    assert_eq!(chartizer_data::overnight::seen("ZZTEST", 5.5, 220.0), 220.0);
    assert_eq!(chartizer_data::overnight::bars("ZZTEST", 60.0, 0.0).len(), 2);
}
