//! Watchlist editing, matching WatchlistEdit.swift's rules.
use chartizer_core::watchlist::*;
use serde_json::json;

fn file() -> WatchlistFile {
    WatchlistFile { version: 1, watchlists: defaults("A".into()), selected_list_id: Some("A".into()) }
}

#[test]
fn sections_and_tickers() {
    let mut f = file();
    assert!(f.apply(&json!({"op":"add","symbol":" intc ","section":"STOCKS"})));
    let w = f.current();
    let i = w.symbols.iter().position(|s| s == "INTC").unwrap();
    assert_eq!(w.symbols[i - 1], "WMT");
    assert_eq!(w.symbols[i + 1], "###CRYPTO");
    assert_eq!(w.section_of("INTC").as_deref(), Some("STOCKS"));
    assert!(!f.apply(&json!({"op":"add","symbol":"INTC"})), "no duplicates");
    assert!(f.apply(&json!({"op":"add","symbol":"US10Y - US02Y"})));
    assert_eq!(f.current().symbols.last().unwrap(), "US10Y - US02Y");
    f.apply(&json!({"op":"moveToSection","symbol":"INTC","section":"MACRO"}));
    assert_eq!(f.current().section_of("INTC").as_deref(), Some("MACRO"));
    f.apply(&json!({"op":"renameSection","old":"MACRO","name":"rates and macro"}));
    assert!(f.current().sections().contains(&"RATES AND MACRO".to_string()));
    assert!(!f.apply(&json!({"op":"renameSection","old":"STOCKS","name":"crypto"})), "names stay unique");
    f.apply(&json!({"op":"addSection","name":"ETFs","before":"SPY"}));
    assert_eq!(f.current().symbols[1], "###ETFS");
    f.apply(&json!({"op":"removeSection","name":"ETFS"}));
    assert_eq!(f.current().symbols[1], "SPY");
    let n = f.current().symbols.len();
    f.apply(&json!({"op":"deleteSection","name":"CRYPTO"}));
    assert_eq!(f.current().symbols.len(), n - 3);
    f.apply(&json!({"op":"remove","symbol":"SPY"}));
    assert!(!f.current().symbols.contains(&"SPY".to_string()));
}

#[test]
fn moving_rows() {
    let mut f = file();
    // SwiftUI's move(fromOffsets: [1], toOffset: 3): QQQ, SPY, DIA…
    f.apply(&json!({"op":"move","from":1,"to":3}));
    assert_eq!(&f.current().symbols[1..4], &["QQQ", "SPY", "DIA"]);
    f.apply(&json!({"op":"move","from":3,"to":1}));
    assert_eq!(&f.current().symbols[1..4], &["DIA", "QQQ", "SPY"]);
    assert!(!f.apply(&json!({"op":"move","from":99,"to":0})));
}

#[test]
fn lists() {
    let mut f = file();
    f.apply(&json!({"op":"newList","name":"  ","id":"B"}));
    assert_eq!(f.current().name, "New List");
    // The same new list again (an edit replayed on a file that kept it): no second list with that id.
    let n = f.watchlists.len();
    f.apply(&json!({"op":"select","id":"A"}));
    f.apply(&json!({"op":"newList","name":"Other","id":"B"}));
    assert_eq!(f.watchlists.len(), n);
    assert_eq!((f.current().id.as_str(), f.current().name.as_str()), ("B", "New List"));
    f.apply(&json!({"op":"renameList","id":"B","name":"Swing"}));
    assert_eq!(f.current().name, "Swing");
    f.apply(&json!({"op":"moveList","id":"B","by":-1}));
    assert_eq!(f.watchlists[0].id, "B");
    f.apply(&json!({"op":"select","id":"A"}));
    assert_eq!(f.current().id, "A");
    f.apply(&json!({"op":"deleteList","id":"A"}));
    assert_eq!(f.current().id, "B");
    assert!(!f.apply(&json!({"op":"deleteList","id":"B"})), "the last list stays");
    f.watchlists.push(Watchlist { id: PORTFOLIOS_ID.into(), name: "Portfolios".into(), symbols: vec![] });
    assert!(!f.apply(&json!({"op":"add","symbol":"X","list":PORTFOLIOS_ID})), "Portfolios is read-only");
    assert!(!f.apply(&json!({"op":"deleteList","id":PORTFOLIOS_ID})));
}

/// A row's symbol replaced in place (a future switched to another contract).
#[test]
fn replace_in_place() {
    use chartizer_core::watchlist::Watchlist;
    let mut w = Watchlist { id: "A".into(), name: "W".into(), symbols: ["###METALS", "GC1!", "SI1!", "###OTHER", "AAPL"].map(String::from).to_vec() };
    assert!(w.replace("gc1!", "GCG27"));
    assert_eq!(w.symbols, ["###METALS", "GCG27", "SI1!", "###OTHER", "AAPL"]);
    assert!(w.replace("GCG27", "USOIL"), "a commodity's other name becomes its contract");
    assert_eq!(w.symbols[1], "CL1!");
    // Already a row: the old one goes, one row per symbol.
    assert!(w.replace("CL1!", "SI1!"));
    assert_eq!(w.symbols, ["###METALS", "SI1!", "###OTHER", "AAPL"]);
    for (old, new) in [("NOPE", "GC2!"), ("SI1!", "SI1!"), ("SI1!", ""), ("###METALS", "GC1!"), ("SI1!", "###X")] {
        assert!(!w.replace(old, new), "{old} -> {new}");
    }
    assert_eq!(w.symbols.len(), 4);
}
