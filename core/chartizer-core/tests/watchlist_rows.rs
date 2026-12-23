//! One row per instrument: two names of the same continuous future (USOIL and CL1!) are one row in a list, shown
//! under the contract symbol (CL1!); a stock index's names and cash index (US100, NDX) one row as NAS100.
use chartizer_core::watchlist::{instrument_key, one_row_each, Watchlist};

#[test]
fn names_of_one_future_share_a_row() {
    assert_eq!(instrument_key("USOIL").as_deref(), Some("CL=F"));
    assert_eq!(instrument_key("NYMEX:CL1!").as_deref(), Some("CL=F"));
    assert_eq!(instrument_key("NATURALGAS"), instrument_key("NG1!"));
    assert_eq!(instrument_key("SOYBEAN"), instrument_key("ZS1!"));
    assert_eq!((instrument_key("GOLD"), instrument_key("CORN")), (None, None));
    // The second contract, a stock, a cash index pinned to an exchange: rows of their own.
    for s in ["CL2!", "AAPL", "TVC:NDX", "###FUTURES", "1!"] {
        assert_eq!(instrument_key(s), None, "{s}");
    }
    // A stock index's names and its plain cash index: one row (the source pill picks the market).
    assert_eq!(instrument_key("NAS100"), instrument_key("NDX"));
    assert_eq!(instrument_key("US100"), instrument_key("NAS100"));
    let rows = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Yahoo's spellings and the app's names: one row under the app's.
    assert_eq!(one_row_each(rows(&["VIX", "^VIX", "DX-Y.NYB", "DXY", "EURUSD=X", "EURUSD", "GC=F", "GC1!", "CBOE:VIX"])), rows(&["VIX", "DXY", "EURUSD", "GC1!", "CBOE:VIX"]));
    assert_eq!(
        one_row_each(rows(&["###MACRO", "USOIL", "GOLD", "###FUTURES", "CL1!", "NG1!", "CL2!", "NATURALGAS", "AAPL", "AAPL"])),
        rows(&["###MACRO", "CL1!", "GOLD", "###FUTURES", "NG1!", "CL2!", "AAPL"])
    );
    assert_eq!(
        one_row_each(rows(&["WHEAT", "SOYBEAN", "UKOIL", "TVC:USOIL", "COPPER", "PLATINUM", "SILVER", "US10Y", "DXY", "NAS100"])),
        rows(&["ZW1!", "ZS1!", "BZ1!", "CL1!", "HG1!", "PL1!", "SI1!", "US10Y", "DXY", "NAS100"])
    );
    // GOLD (Gold.com) and CORN (Teucrium's ETF) are listed tickers: they stay, except in a file written before they
    // were (version 1), where they meant the futures.
    assert_eq!(one_row_each(rows(&["GOLD", "CORN", "GC1!"])), rows(&["GOLD", "CORN", "GC1!"]));
    let file = |v: i64| format!(r#"{{"version": {v}, "watchlists": [{{"id": "11111111-2222-4333-8444-555555555555", "name": "L", "symbols": ["GOLD", "CORN", "GC1!"]}}]}}"#);
    let old = chartizer_core::watchlist::WatchlistFile::parse(&file(1)).unwrap();
    assert_eq!(old.watchlists[0].symbols, rows(&["GC1!", "ZC1!"]));
    assert!(old.to_json().contains("\"version\" : 2"), "{}", old.to_json());
    assert_eq!(chartizer_core::watchlist::WatchlistFile::parse(&file(2)).unwrap().watchlists[0].symbols, rows(&["GOLD", "CORN", "GC1!"]));
    assert_eq!(chartizer_core::watchlist::parse_swift(&file(1)).unwrap().0[0].symbols, rows(&["GC1!", "ZC1!"]));
    let mut w = Watchlist { id: "x".into(), name: "L".into(), symbols: rows(&["CL1!"]) };
    w.add("USOIL", None);
    w.add("SILVER", None);
    w.add("ES1!", None);
    assert_eq!(w.symbols, rows(&["CL1!", "SI1!", "ES1!"]));
    // Below a row; still one row for each instrument.
    w.add_after("AAPL", None, Some("cl1!"));
    w.add_after("USOIL", None, Some("ES1!"));
    assert_eq!(w.symbols, rows(&["CL1!", "AAPL", "SI1!", "ES1!"]));
    // A flag set on the other name is the contract's.
    let prefs = chartizer_core::flags::edit("{}", &serde_json::json!({"op": "set", "symbol": "usoil", "color": "red"})).unwrap();
    assert!(prefs.contains("\"CL1!\""), "{prefs}");
    let old: serde_json::Map<String, serde_json::Value> = serde_json::from_str(r#"{"watchlist.flags": {"SILVER": "blue"}}"#).unwrap();
    assert_eq!(chartizer_core::flags::flags(&old).get("SI1!").and_then(|v| v.as_str()), Some("blue"));
    // Flags set before GOLD and CORN were the stock and the ETF meant the futures; an edit writes them as such.
    let before = r#"{"watchlist.flags": {"GOLD": "red", "CORN": "blue"}}"#;
    let f = chartizer_core::flags::flags(&serde_json::from_str(before).unwrap());
    assert_eq!((f.get("GC1!"), f.get("ZC1!"), f.get("GOLD")), (Some(&serde_json::json!("red")), Some(&serde_json::json!("blue")), None));
    let after = chartizer_core::flags::edit(before, &serde_json::json!({"op": "set", "symbol": "GOLD", "color": "green"})).unwrap();
    let v = chartizer_core::flags::view(&after);
    assert_eq!((v["flags"]["GC1!"]["color"].as_str(), v["flags"]["ZC1!"]["color"].as_str(), v["flags"]["GOLD"]["color"].as_str(), v["count"].as_u64()), (Some("red"), Some("blue"), Some("green"), Some(3)));
}
