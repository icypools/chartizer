//! Yahoo's crumb session on the ureq path (its own cookie store per named session, `net::send_in`): financials and
//! an options chain, live. `cargo test -p chartizer-data --test session_live -- --ignored`. The Mac and iPhone path
//! (URLSession's jar) is checked by RustDataTests.testLiveSessionFetchesThroughRust.

#[test]
#[ignore]
fn crumb_session_live() {
    let f = chartizer_data::financials("AAPL").expect("financials");
    assert!(f.market_cap.unwrap_or(0.0) > 1e11, "market cap from quoteSummary (crumb session)");
    assert!(!f.quarterly.is_empty());
    let c = chartizer_data::options("AAPL", None).expect("chain");
    assert!(!c.calls.is_empty());
}

/// SEC answers the app with no email: the company number through EDGAR's search, then the filings' earnings days
/// (years of them, where Nasdaq has the last four quarters) and the reported series for a share-class ticker.
#[test]
#[ignore]
fn sec_without_an_email_live() {
    use chartizer_core::events::EventKind;
    let dir = std::env::temp_dir().join(format!("cz-sec-live-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(&dir.display().to_string());
    let e = chartizer_data::events("AAPL");
    let earnings = e.iter().filter(|x| x.kind == EventKind::Earnings).count();
    println!("AAPL earnings days: {earnings}");
    assert!(earnings > 12, "SEC's filing days beyond Nasdaq's four quarters: {earnings}");
    let with_eps = e.iter().filter(|x| x.kind == EventKind::Earnings && x.value.is_some()).count();
    println!("with EPS: {with_eps}");
    for x in e.iter().filter(|x| x.kind == EventKind::Earnings).rev().take(8) {
        println!("  {} {:?} est {:?}", chartizer_core::option_chain::day(x.time), x.value, x.estimate);
    }
    assert!(with_eps * 10 >= earnings * 8, "most releases carry their reported EPS: {with_eps} of {earnings}");
    let cik: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("sec").join("cik.json")).expect("cik.json")).unwrap();
    assert_eq!(cik["AAPL"], 320193);
    let f = chartizer_data::financials("BRK-B").expect("financials");
    println!("BRK-B quarters: {}", f.quarterly.len());
    let _ = std::fs::remove_dir_all(&dir);
}
