//! What a symbol search shows before and after the online sources answer, with the cache folder and the network of a
//! test of its own (both are read once per process).

use chartizer_core::crypto::{Directory, Venue};
use chartizer_data::{listings::LISTINGS, net, search};
use std::sync::atomic::{AtomicUsize, Ordering};

const US: &str = "Nasdaq Traded|Symbol|Security Name|Listing Exchange|Market Category|ETF|Round Lot Size|Test Issue|Financial Status|CQS Symbol|NASDAQ Symbol|NextShares
Y|BRK.B|Berkshire Hathaway Inc. New Common Stock|N| |N|40|N||BRK.B|BRK.B|N
Y|BRKC|YieldMax BRK.B Option Income Strategy ETF|P| |Y|100|N||BRKC|BRKC|N
Y|QQQ|Invesco QQQ Trust, Series 1|Q|G|Y|40|N|N||QQQ|N
Y|QQQM|Invesco NASDAQ 100 ETF|Q|G|Y|100|N|N||QQQM|N
Y|QQQX|Nuveen NASDAQ 100 Dynamic Overwrite Fund Common Shares|Q|Q|N|100|N|N||QQQX|N
";

/// QQQ is on top the moment it is typed, not the pairs that carry its name.
#[test]
fn a_stock_comes_before_its_perpetual_at_once() {
    let dir = std::env::temp_dir().join(format!("chartizer-search-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Directory::default();
    d.markets.insert(Venue::Hyperliquid, [("QQQ/USDC".to_string(), "@1".to_string())].into());
    d.markets.insert(Venue::Okx, [("QQQ/USDT.P".to_string(), "QQQ-USDT-SWAP".to_string())].into());
    std::fs::write(dir.join("crypto-markets.json"), serde_json::json!({"fetched": {"COINBASE": net::now(), "KRAKEN": net::now(), "BINANCE": net::now(), "OKX": net::now(), "HYPERLIQUID": net::now()}, "markets": d.to_json(), "hip3": {}}).to_string()).unwrap();
    net::set_cache_dir(dir.to_str().unwrap());
    static DOWNLOADS: AtomicUsize = AtomicUsize::new(0);
    net::set_transport(Some(Box::new(|r: &net::Request| {
        if r.url.contains("nasdaqtraded.txt") {
            DOWNLOADS.fetch_add(1, Ordering::SeqCst);
            return Ok((200, US.as_bytes().to_vec()).into());
        }
        if r.url.contains("finance/search") && r.url.contains("q=QQQ&") {
            let hit = |s: &str, n: &str| serde_json::json!({"symbol": s, "shortname": n, "quoteType": "ETF", "exchange": "NGM"});
            return Ok((200, serde_json::json!({"quotes": [hit("QQQ", "Invesco QQQ Trust, Series 1"), hit("TQQQ", "ProShares UltraPro QQQ")]}).to_string().into_bytes()).into());
        }
        Ok((500, b"down".to_vec()).into())
    })));
    let symbols = |q: &str, online: bool| search(q, &[], online).0.into_iter().map(|h| h.symbol).collect::<Vec<_>>();
    let pairs = |v: &[String]| v.iter().filter(|s| s.contains(':')).count();

    // No listings yet: only the pairs are known. The first online search brings the list.
    assert_eq!(pairs(&symbols("qqq", false)), 2);
    let online = symbols("QQQ", true);
    assert_eq!((&online[..2], pairs(&online), online.len()), (&["QQQ".to_string(), "TQQQ".to_string()][..], 2, 4));
    let now = symbols("qqq", false);
    assert_eq!((&now[..3], pairs(&now)), (&["QQQ".to_string(), "QQQM".to_string(), "QQQX".to_string()][..], 2));

    assert_eq!(symbols("brk.b", false), ["BRK-B", "BRKC"]);

    // Yahoo down: the listings still answer. The list isn't downloaded twice in a day, and it is kept on disk.
    assert_eq!(symbols("qqqm", true), ["QQQM"]);
    assert_eq!(DOWNLOADS.load(Ordering::SeqCst), 1);
    assert!(std::fs::read_to_string(dir.join("us-listings.txt")).unwrap().ends_with(LISTINGS.cached().unwrap().text()));
    let _ = std::fs::remove_dir_all(dir);
}

/// Live: `cargo test -p chartizer-data --test search -- --ignored --nocapture`.
#[test]
#[ignore]
fn live() {
    let dir = std::env::temp_dir().join(format!("chartizer-search-live-{}", std::process::id()));
    net::set_cache_dir(dir.to_str().unwrap());
    for q in ["QQQ", "app", "tesla", "q", "brk.b", "BTC", "7203.T", "microsoft", "bank of am", "hype"] {
        for online in [true, false] {
            let t = std::time::Instant::now();
            let (hits, _) = search(q, &[], online);
            let first: Vec<String> = hits.iter().take(6).map(|h| format!("{} [{}, {}]", h.symbol, h.name, h.kind)).collect();
            println!("{q:<10} {} {:>5.1} ms, {} hits: {}", if online { "online" } else { "local " }, t.elapsed().as_secs_f64() * 1000.0, hits.len(), first.join(" · "));
        }
    }
    let top = |q: &str| search(q, &[], false).0.remove(0).symbol;
    assert_eq!((top("qqq"), top("nvda")), ("QQQ".to_string(), "NVDA".to_string()));
    let _ = std::fs::remove_dir_all(dir);
}
