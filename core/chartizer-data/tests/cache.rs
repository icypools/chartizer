//! The cache folder's rules with a fake transport: logos are re-checked after a week (304 or the same bytes keep the
//! cached one, changed bytes come back to be stored, a failure keeps it), SEC's raw answer becomes the compact file,
//! and "Clear cache" empties only the cache's own entries. One test: the cache folder and transport are global.

use chartizer_data::logos::{self, Fetch};
use chartizer_data::{cache, net};
use std::sync::{Arc, Mutex};

/// They share the cache folder (net.rs set_cache_dir).
/// Run in parallel they would change it under each other, so the tests here take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn cache_rules() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("cz-cache-rules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    net::set_cache_dir(dir.to_str().unwrap());
    // What the fake server answers next, and the headers it was asked with.
    let reply: Arc<Mutex<net::Answer>> = Arc::default();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let answers = |status, body, stamp: &net::Stamp| *reply.lock().unwrap() = net::Answer { status, body, stamp: stamp.clone() };
    let last = || asked.lock().unwrap().last().unwrap().clone();
    let stamp = |etag: &str, day: u8| net::Stamp { etag: Some(etag.into()), modified: Some(format!("Tue, {day:02} Dec 2026 10:00:00 GMT")) };
    let none = net::Stamp::default();
    {
        let (reply, asked) = (reply.clone(), asked.clone());
        net::set_transport(Some(Box::new(move |r: &net::Request| {
            asked.lock().unwrap().push(format!("{} {}", r.url, r.headers.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";")));
            Ok(reply.lock().unwrap().clone())
        })));
    }
    let urls = vec!["https://logos.example/a.png".to_string(), "https://other.example/a.png".to_string()];
    let now = 2_000_000_000.0;

    // First fetch: nothing cached.
    assert_eq!(logos::lookup("AAA", now), logos::Lookup::default());
    answers(200, vec![1; 500], &stamp("\"v1\"", 1));
    let Fetch::New { bytes, meta, index } = logos::fetch("AAA", &urls, 0, false, now) else { panic!("new") };
    assert_eq!((bytes.len(), index), (500, 0));
    assert!(logos::store("AAA", b"small png", &meta));
    let l = logos::lookup("AAA", now + 3600.0);
    assert!(l.png.is_some() && !l.due);

    // A week later: due; a 304 keeps it, and only the source it came from was asked, with the stamp it gave.
    assert!(logos::lookup("AAA", now + logos::RECHECK + 1.0).due);
    answers(304, vec![], &none);
    assert_eq!(logos::fetch("AAA", &urls, 0, true, now + logos::RECHECK + 1.0), Fetch::Unchanged);
    let conditional = |v: &str, day: u8| format!("If-None-Match=\"{v}\";If-Modified-Since=Tue, {day:02} Dec 2026 10:00:00 GMT");
    assert!(last().starts_with(&urls[0]) && last().ends_with(&conditional("v1", 1)), "{}", last());
    // Checked in this run: not due again until the app starts again.
    assert!(!logos::lookup("AAA", now + 3.0 * logos::RECHECK).due);
    logos::forget();
    // A week after that check: the same bytes are unchanged too, and their new stamp is kept.
    answers(200, vec![1; 500], &stamp("\"v2\"", 2));
    assert_eq!(logos::fetch("AAA", &urls, 0, true, now + 3.0 * logos::RECHECK), Fetch::Unchanged);
    // Changed bytes come back to be stored.
    answers(200, vec![2; 600], &none);
    assert!(matches!(logos::fetch("AAA", &urls, 0, true, now + 5.0 * logos::RECHECK), Fetch::New { .. }));
    assert!(last().ends_with(&conditional("v2", 2)), "{}", last());
    // A failure keeps the old logo (and asks again a day later, not a week).
    answers(500, vec![], &none);
    assert_eq!(logos::fetch("AAA", &urls, 0, true, now + 6.0 * logos::RECHECK), Fetch::Failed);
    logos::forget();
    let l = logos::lookup("AAA", now + 6.0 * logos::RECHECK + 2.0 * 86_400.0);
    assert!(l.png.is_some() && l.due);
    // Kept without a stamp (before they were, or of a source that gives none): asked for the whole image.
    let kept = logos::Meta { stamp: none.clone(), ..meta };
    assert!(logos::store("AAA", b"small png", &kept));
    answers(200, vec![1; 500], &none);
    assert_eq!(logos::fetch("AAA", &urls, 0, true, now + 7.0 * logos::RECHECK), Fetch::Unchanged);
    assert!(!last().contains("If-"), "{}", last());
    // No source: a miss, remembered.
    answers(500, vec![], &none);
    assert_eq!(logos::fetch("BBB", &urls, 0, false, now), Fetch::Failed);
    assert!(logos::lookup("BBB", net::now()).miss);

    // The compact SEC file and the events' disk copy read back.
    let mut s = chartizer_core::financials::Series::new();
    s.insert("quarterlyTotalRevenue".into(), vec![(1.7e9, 1.25e10), (1.71e9, 1.3e10)]);
    assert_eq!(chartizer_data::sec_compact_read(&chartizer_data::sec_compact_json(&s)), Some(s));
    let ev = vec![chartizer_core::events::ChartEvent { time: 1.7e9, kind: chartizer_core::events::EventKind::Dividend, value: Some(0.24), estimate: None }];
    assert_eq!(chartizer_data::events_read(&chartizer_data::events_json(&ev)), Some(ev));

    // Status counts the cache's own entries only; Clear removes them and leaves the rest.
    std::fs::write(dir.join("keep.txt"), b"not the cache's").unwrap();
    let st = cache::status();
    assert!(st.files >= 3 && st.bytes > 0, "{st:?}");
    let (n, _) = cache::clear();
    assert_eq!(n, st.files);
    assert_eq!(cache::status().files, 0);
    assert!(dir.join("keep.txt").exists());
    net::set_transport(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn financials_kept_without_yahoo() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("cz-cache-fin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fin")).unwrap();
    net::set_cache_dir(dir.to_str().unwrap());
    // Nasdaq answers, Yahoo is out of reach.
    net::set_transport(Some(Box::new(|r: &net::Request| {
        if !r.url.contains("api.nasdaq.com") {
            return Err("no connection".into());
        }
        let row = r#"{"fiscalEnd":"Mar 2027","consensusEPSForecast":"1.50","highEPSForecast":"1.60","lowEPSForecast":"1.40","noOfEstimates":"5"}"#;
        Ok((200, format!(r#"{{"data":{{"quarterlyForecast":{{"rows":[{row}]}},"yearlyForecast":{{"rows":[{row}]}}}}}}"#).into_bytes()).into())
    })));
    // Nothing kept: what came is shown, not kept.
    let _ = chartizer_data::financials("KEPT");
    let file = dir.join("fin").join("KEPT.json");
    assert!(!file.exists());
    // A copy kept stays as it is, and the failure is said.
    let full = chartizer_core::fin_view::demo(net::now());
    let text = serde_json::json!({"fetched": 1.0, "f": full.to_json()}).to_string();
    std::fs::write(&file, &text).unwrap();
    assert!(matches!(chartizer_data::financials("KEPT"), Err(chartizer_data::DataError::Network(_))));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert!(chartizer_data::financials_cached("KEPT").is_some());
    net::set_transport(None);
    let _ = std::fs::remove_dir_all(&dir);
}
