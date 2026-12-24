//! The kept market list (crypto-markets.json), in a test binary of its own: it is read once per process.

use chartizer_core::symbols::{index_family, IndexKind};
use chartizer_data::{crypto, net};
use serde_json::json;

/// It tells the core which index perpetuals there are; one kept before it had them is asked for again.
#[test]
fn a_kept_list_names_the_index_perpetuals() {
    let root = std::env::temp_dir().join(format!("chartizer-crypto-lists-{}", std::process::id()));
    let mut kept = json!({"fetched": net::now(), "markets": {"HYPERLIQUID": {"BTC/USD.P": "BTC", "XYZ100/USD.P": "xyz:XYZ100"}}});
    let mut put = |name: &str| {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("crypto-markets.json"), kept.to_string()).unwrap();
        net::set_cache_dir(dir.to_str().unwrap());
        kept["hip3"] = json!({"XYZ100": false});
        crypto::directory_cached()
    };
    let perp = |name: &str| index_family(name).unwrap().symbol(IndexKind::Perp);
    assert!(put("before").is_none());
    assert_eq!((perp("NAS100"), perp("US500")), (Some("HYPERLIQUID:XYZ100USD.P"), Some("HYPERLIQUID:SP500USD.P")), "not known yet: as named");
    let d = put("after").unwrap();
    assert_eq!(d.resolve("HYPERLIQUID:XYZ100USD.P").map(|p| p.rest).as_deref(), Some("xyz:XYZ100"));
    assert_eq!((perp("NAS100"), perp("US500")), (Some("HYPERLIQUID:XYZ100USD.P"), None));
    let _ = std::fs::remove_dir_all(root);
}
