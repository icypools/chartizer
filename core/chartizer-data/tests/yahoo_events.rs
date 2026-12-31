//! The D / E markers as the Swift app read them (recorded in
//! tests/fixtures/yahoo-events/swift-answers.json): Yahoo's dividends (saved AAPL and COST answers, an
//! error answer), SEC's ticker list and 8-K item 2.02 filings (a trimmed AAPL submissions file, lenient
//! dates, a null column), and the two merged.

mod common;
use chartizer_core::events::{ChartEvent, EventKind};
use chartizer_core::financials::parse_dividends_splits;
use chartizer_data::{parse_sec_cik, parse_sec_earnings};
use common::{fixture, hex};
use serde_json::{json, Value};

fn v(n: &str) -> Value {
    chartizer_data::net::json(&fixture("yahoo-events", n)).unwrap()
}

fn enc(e: &[ChartEvent]) -> Value {
    json!(e
        .iter()
        .map(|e| json!([hex(e.time), if e.kind == EventKind::Dividend { "dividend" } else { "earnings" }, e.value.map(hex), e.estimate.map(hex)]))
        .collect::<Vec<_>>())
}

#[test]
fn as_swift_did() {
    let a = v("swift-answers.json");
    let dividends = |n: &str| parse_dividends_splits(&v(n)["chart"]["result"][0]).0;
    for n in ["AAPL.json", "COST.json", "bad.json"] {
        assert_eq!(enc(&dividends(n)), a[format!("yahoo:{n}")], "{n}");
    }
    for n in ["sec-sub.json", "sec-sub-edge.json", "sec-sub-null.json", "AAPL.json"] {
        assert_eq!(enc(&parse_sec_earnings(&v(n))), a[format!("sec:{n}")], "{n}");
    }
    // EDGAR's company search: the company that lists the ticker itself, not one whose ticker starts with it.
    let found = json!({"hits": {"hits": [
        {"_id": "1109354", "_source": {"tickers": "BRKR, BRKRP"}},
        {"_id": "1067983", "_source": {"tickers": "BRK-A, BRK-B"}},
        {"_id": "5", "_source": {"entity": "No tickers"}}]}});
    assert_eq!(parse_sec_cik(&found, "BRK-B"), Some(1067983));
    assert_eq!(parse_sec_cik(&found, "BRK"), None);
    assert_eq!(parse_sec_cik(&json!({"hits": {"hits": []}}), "AAPL"), None);
    let mut all = dividends("AAPL.json");
    all.extend(parse_sec_earnings(&v("sec-sub.json")));
    all.sort_by(|x, y| x.time.total_cmp(&y.time));
    assert_eq!(enc(&all), a["combined"]);
}

#[test]
fn only_for_yahoo_symbols() {
    // No requests at all for the series other sources serve.
    for s in ["CRYPTOCAP:TOTAL", "COINBASE:BTCUSD", "US10Y", "FRED:SOFR", "DERIBIT:DVOL", "NVDA/AMD"] {
        assert!(chartizer_data::events(s).unwrap().is_empty(), "{s}");
    }
}

/// Earnings days come from Nasdaq (with EPS and consensus) and from SEC's filings (the older ones), and SEC is asked
/// as the app, with no email: the company number through EDGAR's search, the filings from data.sec.gov. A refusal
/// from SEC leaves Nasdaq's days.
#[test]
fn earnings_from_nasdaq_and_sec_without_an_email() {
    use chartizer_data::net;
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let rec = seen.clone();
    let nasdaq = br#"{"data":{"symbol":"zzev","earningsSurpriseTable":{"rows":[
        {"fiscalQtrEnd":"Sep 2026","dateReported":"11/2/2026","eps":2.05,"consensusForecast":"1.98","percentageSurprise":"3.54"},
        {"fiscalQtrEnd":"Jun 2026","dateReported":"7/30/2026","eps":1.91,"consensusForecast":"1.88"},
        {"fiscalQtrEnd":"Mar 2026","dateReported":"bad","eps":2.01,"consensusForecast":"1.92"}]}}}"#
        .to_vec();
    let sub = br#"{"filings":{"recent":{"form":["8-K","8-K","10-Q"],"items":["2.02,9.01","2.02","" ],"filingDate":["2026-07-31","2025-10-30","2026-08-01"]}}}"#.to_vec();
    let div = br#"{"chart":{"result":[{"meta":{"symbol":"ZZEV"},"timestamp":[],"events":{"dividends":{"1786000000":{"amount":0.26,"date":1786000000}}}}],"error":null}}"#.to_vec();
    net::set_transport(Some(Box::new(move |r: &net::Request| {
        rec.lock().unwrap().push(r.url.to_string());
        if r.url.contains("api.nasdaq.com/api/company/ZZEV/earnings-surprise") {
            return Ok((200, nasdaq.clone()).into());
        }
        // Dividends every day: weekly bars leave some out, daily ones have them all.
        if r.url.contains("finance.yahoo.com/v8/finance/chart/ZZDD") {
            let days = if r.url.contains("interval=1d") { 0..5 } else { 0..2 };
            let d: serde_json::Map<String, Value> = days.map(|k| 1_786_000_000 + k * 86_400).map(|t| (t.to_string(), json!({"amount": 0.03, "date": t}))).collect();
            return Ok((200, json!({"chart": {"result": [{"meta": {"symbol": "ZZDD"}, "events": {"dividends": d}}], "error": null}}).to_string().into_bytes()).into());
        }
        if r.url.contains("finance.yahoo.com/v8/finance/chart/ZZEV") {
            return Ok((200, div.clone()).into());
        }
        assert!(!r.headers.iter().any(|(_, v)| v.contains('@')), "no email goes out: {:?}", r.headers);
        if r.url.contains("efts.sec.gov/LATEST/search-index?keysTyped=ZZEV") {
            return Ok((200, br#"{"hits":{"hits":[{"_id":"987654","_source":{"tickers":"ZZEV"}}]}}"#.to_vec()).into());
        }
        if r.url.contains("data.sec.gov/submissions/CIK0000987654.json") {
            return Ok((200, sub.clone()).into());
        }
        if r.url.contains("sec.gov") {
            return Ok((403, b"Your request has been identified as part of a network automated tool".to_vec()).into());
        }
        Err(format!("offline: {}", r.url))
    })));
    // Its own cache folder: a copy saved by an earlier run would answer without asking anyone.
    let dir = std::env::temp_dir().join(format!("cz-events-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    net::set_cache_dir(&dir.display().to_string());
    let e = chartizer_data::events("ZZEV").unwrap();
    let daily = chartizer_data::dividends("ZZDD").unwrap().0;
    let urls = seen.lock().unwrap().clone();
    net::set_transport(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(urls.iter().any(|u| u.contains("data.sec.gov/submissions")), "SEC is asked: {urls:?}");
    let earn: Vec<_> = e.iter().filter(|x| x.kind == EventKind::Earnings).collect();
    // SEC's older filing day, then Nasdaq's two (the filing a day after Nasdaq's July report is the same release).
    assert_eq!(earn.len(), 3, "{e:?}");
    assert_eq!((earn[0].time, earn[0].value), (net::ny_day("2025-10-30").unwrap(), None));
    assert_eq!((earn[2].value, earn[2].estimate), (Some(2.05), Some(1.98)));
    assert_eq!(earn[1].time, net::ny_day("2026-07-30").unwrap());
    assert!(e.iter().any(|x| x.kind == EventKind::Dividend));
    assert_eq!(daily.len(), 5);
    assert!(!urls.iter().any(|u| u.contains("chart/ZZEV") && u.contains("interval=1d")), "a rare payer needs no daily bars: {urls:?}");

    // The EPS a release reported: the quarter that ended before it, not one further back or still to end.
    let day = |d: &str| net::ny_day(d).unwrap();
    let mut filed = vec![ChartEvent { time: day("2025-10-30"), kind: EventKind::Earnings, value: None, estimate: None },
        ChartEvent { time: day("2026-01-29"), kind: EventKind::Earnings, value: None, estimate: None },
        ChartEvent { time: day("2020-01-29"), kind: EventKind::Earnings, value: None, estimate: None }];
    chartizer_data::fill_reported_eps(&mut filed, &vec![(day("2025-06-28"), 1.57), (day("2025-09-27"), 1.85), (day("2025-12-27"), 2.84)]);
    assert_eq!(filed.iter().map(|e| e.value).collect::<Vec<_>>(), vec![Some(1.85), Some(2.84), None]);

    // Reports Nasdaq no longer lists keep the consensus this machine saw; an upcoming one is shown, not kept.
    let ev = |d: &str, kind, value, estimate| ChartEvent { time: day(d), kind, value, estimate };
    let old = vec![ev("2025-01-30", EventKind::Earnings, Some(2.4), Some(2.35)), ev("2025-05-01", EventKind::Earnings, Some(1.6), Some(1.62))];
    let now = vec![ev("2025-05-01", EventKind::Earnings, Some(1.65), Some(1.62)), ev("2025-07-31", EventKind::Earnings, Some(1.57), Some(1.43)), ev("2025-10-30", EventKind::Upcoming, None, Some(1.7))];
    let (keep, all) = chartizer_data::keep_estimates(old, now);
    assert_eq!(keep.iter().map(|e| (e.value, e.estimate)).collect::<Vec<_>>(), vec![(Some(2.4), Some(2.35)), (Some(1.65), Some(1.62)), (Some(1.57), Some(1.43))]);
    assert_eq!(all.len(), 4);

    // SEC's filings (no numbers) and Nasdaq's report days: Nasdaq's replaces a filing within 3 days.
    let at = |d: &str, v: Option<f64>| ChartEvent { time: net::ny_day(d).unwrap(), kind: EventKind::Earnings, value: v, estimate: None };
    let m = chartizer_data::merge_earnings(vec![at("2026-07-31", None), at("2025-10-30", None)], vec![at("2026-07-30", Some(1.0))]);
    assert_eq!(m.iter().map(|x| x.value).collect::<Vec<_>>(), vec![None, Some(1.0)]);
}
