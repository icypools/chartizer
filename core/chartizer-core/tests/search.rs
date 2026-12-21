use chartizer_core::futures::Now;
use chartizer_core::search::*;
use serde_json::json;

fn now() -> Now {
    Now::new(1_765_000_000.0, chrono_tz::America::New_York)
}

#[test]
fn local_search_matches_symbols_names_and_keywords() {
    let h = search_local("crude", &[], now());
    assert_eq!(h[0].symbol, "CL1!");
    assert!(h[0].exchange.contains("NYMEX"), "{}", h[0].exchange);
    let h = search_local("us10", &[], now());
    assert_eq!(h[0].name, "US 10-Year Yield");
    let h = search_local("ms", &["MSFT".into(), "AAPL".into()], now());
    assert!(h.iter().any(|x| x.symbol == "MSFT"));
    assert!(!h.iter().any(|x| x.symbol == "AAPL"));
    assert!(search_local("  ", &[], now()).is_empty());
}

#[test]
fn yahoo_search_answer_becomes_hits() {
    let v = json!({"quotes": [
        {"symbol": "7203.T", "quoteType": "EQUITY", "shortname": "TOYOTA MOTOR CORP", "exchange": "JPX"},
        {"symbol": "BTC-USD", "quoteType": "CRYPTOCURRENCY", "shortname": "Bitcoin USD", "exchange": "CCC", "exchDisp": "CCC"},
        {"symbol": "MGC=F", "quoteType": "FUTURE", "shortname": "Micro Gold Futures,Feb-2027", "exchange": "CMX"},
        {"symbol": "AAPL250117C00150000", "quoteType": "OPTION"},
        {"symbol": "SPY", "quoteType": "ETF", "longname": "SPDR S&P 500"}
    ]});
    let h = parse_yahoo_search(&v, now());
    assert_eq!(h.len(), 4);
    assert_eq!((h[0].exchange.as_str(), h[0].kind.as_str()), ("🇯🇵 Tokyo", "stock"));
    assert_eq!(h[1].symbol, "COINBASE:BTCUSD");
    assert_eq!((h[2].symbol.as_str(), h[2].name.as_str(), h[2].exchange.as_str()), ("MGC1!", "Micro Gold Futures", "🇺🇸 COMEX"));
    assert_eq!((h[3].name.as_str(), h[3].kind.as_str()), ("SPDR S&P 500", "ETF"));
    assert!(is_continuous_future("cl1!") && is_continuous_future("6E2!") && !is_continuous_future("ABCDE1!"));
}

#[test]
fn futures_names_lose_their_contract_month_as_swift_cut_it() {
    let cut = |s: &str| {
        let mut n = s.to_string();
        chartizer_core::search::strip_contract_month(&mut n);
        n
    };
    assert_eq!(cut("Micro Gold Futures,Feb-2027"), "Micro Gold Futures");
    assert_eq!(cut("Crude Oil, Jan-27"), "Crude Oil");
    assert_eq!(cut("Platinum,Apr-27\n"), "Platinum\n"); // ICU's `$` before a final line terminator
    assert_eq!(cut("Corn, Jul-٢٠٢٧"), "Corn"); // `\d` is any decimal digit
    assert_eq!(cut("Gold,Feb-20270"), "Gold,Feb-20270");
    assert_eq!(cut("Silver,feb-27"), "Silver,feb-27");
    assert_eq!(cut("Copper,Mar-27 "), "Copper,Mar-27 ");
    assert_eq!(cut("Soy,Aug-27,Sep-27"), "Soy,Aug-27");
}

#[test]
fn the_swift_search_steps_keep_swifts_order() {
    use chartizer_core::search::{assemble, local, matches};
    let m = matches("cl1!", &["CL1!".into(), "###x".into(), "CL1!".into()], now());
    assert_eq!(m.builtin.len(), 1);
    assert_eq!(m.watchlist.len(), 2);
    assert_eq!(m.continuous, None);
    assert_eq!(local(m.builtin.clone(), m.watchlist.clone()).len(), 1);
    let m = matches("6E2!", &[], now());
    assert_eq!(m.continuous.as_deref(), Some("6E2!"));
    assert!(matches("CL2!\n", &[], now()).continuous.is_none());
    assert!(matches(" \t ", &["A".into()], now()).watchlist.is_empty());
    let c = chartizer_core::search::continuous_hit("6E2!", &json!({"chart": {"result": [{"meta": {"exchangeName": "CME"}}]}}), now()).unwrap();
    assert_eq!(c.name, "6E continuous futures");
    let out = assemble(vec![], Some(c), vec![], vec![], vec![], vec![], "6E2!");
    assert_eq!(out[0].symbol, "6E2!");
}

/// Economic data (validation 2026-12-16: nothing found on all five): the curated FRED series by id, by `FRED:` symbol
/// and by name, in both search paths (Linux / Windows / Android `search_local`, the Mac and iPhone `matches`), and any
/// series typed as `FRED:<id>`.
#[test]
fn economic_data_found_offline() {
    for q in ["unrate", "UNRATE", "FRED:UNRATE", "fred:unrate", "unemployment rate", "Unemployment"] {
        for hits in [search_local(q, &[], now()), matches(q, &[], now()).builtin] {
            let h = hits.iter().find(|h| h.symbol == "FRED:UNRATE").unwrap_or_else(|| panic!("{q}: {hits:?}"));
            assert_eq!((h.name.as_str(), h.exchange.as_str(), h.kind.as_str()), ("Unemployment Rate", "🇺🇸 FRED", "econ"), "{q}");
        }
    }
    for (q, sym) in [("cpi", "FRED:CPIAUCSL"), ("core pce", "FRED:PCEPILFE"), ("payrolls", "FRED:PAYEMS"), ("sofr", "FRED:SOFR"), ("m2", "FRED:M2SL")] {
        assert!(search_local(q, &[], now()).iter().any(|h| h.symbol == sym), "{q}");
        assert!(matches(q, &[], now()).builtin.iter().any(|h| h.symbol == sym), "{q}");
    }
    // Any series typed in full, curated or not, first.
    let h = search_local("FRED:DEXJPUS", &[], now());
    assert_eq!((h[0].symbol.as_str(), h[0].kind.as_str()), ("FRED:DEXJPUS", "econ"));
    assert_eq!(matches("economics:dexjpus", &[], now()).builtin[0].symbol, "FRED:DEXJPUS");
    assert!(!search_local("FRED:", &[], now()).iter().any(|h| h.symbol == "FRED:"));
    // Each curated series charts as FRED (the symbol routes there) and names itself.
    for (id, name, _) in FRED_SERIES {
        let s = format!("FRED:{id}");
        assert_eq!(chartizer_core::symbols::fred_series(&s).as_deref(), Some(*id));
        assert_eq!(instrument_kind(&s, now()), "econ");
        assert_eq!(fred_name(&s), Some(*name));
    }
    // Stocks are unaffected.
    assert!(!search_local("aapl", &[], now()).iter().any(|h| h.kind == "econ"));
}

#[test]
fn results_rank_exact_then_stocks_then_futures_then_crypto() {
    use chartizer_core::search::{rank, SearchHit};
    let h = |s: &str, n: &str, k: &str| SearchHit { symbol: s.into(), name: n.into(), exchange: String::new(), kind: k.into() };
    let mut v = vec![
        h("COINBASE:MUUSD", "MU / US Dollar", "crypto"),
        h("MU1!", "Mu futures", "futures"),
        h("HYPERLIQUID:MUUSD.P", "MU / USD perpetual", "perp"),
        h("AMUB", "Something with Mu in it", "ETF"),
        h("MUB", "iShares National Muni Bond", "ETF"),
        h("^MUX", "Mu index", "index"),
        h("MU", "Micron Technology", "stock"),
        h("MUFG", "Mitsubishi UFJ", "stock"),
    ];
    rank(&mut v, " mu ");
    let order: Vec<&str> = v.iter().map(|h| h.symbol.as_str()).collect();
    assert_eq!(order, ["MU", "MUB", "MUFG", "AMUB", "MU1!", "^MUX", "COINBASE:MUUSD", "HYPERLIQUID:MUUSD.P"]);
}

#[test]
fn one_hit_per_index() {
    let syms = |q: &str| search_local(q, &[], now()).into_iter().map(|h| h.symbol).collect::<Vec<_>>();
    // Any name of a stock index, its cash index too, finds it under its one name.
    for (q, sym) in [("nas1", "NAS100"), ("us10", "NAS100"), ("ndx", "NAS100"), ("spx", "SPX500"), ("us50", "SPX500"), ("jp2", "JP225"), ("kr2", "KR200"), ("dji", "US30")] {
        let s = syms(q);
        assert!(s.contains(&sym.to_string()), "{q}: {s:?}");
        assert!(!s.iter().any(|x| ["SPX", "NDX", "DJI", "US100", "US500"].contains(&x.as_str())), "{q}: {s:?}");
    }
    assert_eq!(chartizer_core::symbols::display("SPX500"), "S&P 500");
    assert_eq!(chartizer_core::symbols::display("CAPITALCOM:US100"), "Nasdaq 100");
    assert_eq!(chartizer_core::symbols::display("SPX"), "SPX");
    // A commodity's broker name finds its contract.
    assert!(syms("ukoi").contains(&"BZ1!".to_string()));
}

#[test]
fn index_rows_merge() {
    use chartizer_core::watchlist::one_row_each;
    let rows = |v: &[&str]| one_row_each(v.iter().map(|s| s.to_string()).collect());
    assert_eq!(rows(&["###INDICES", "SPX", "NDX", "SPX500", "NAS100", "US500", "^GSPC", "SPY"]), ["###INDICES", "SPX500", "NAS100", "SPY"]);
    assert_eq!(rows(&["US100", "DJI", "RUT", "JP225", "USOIL", "CL1!"]), ["NAS100", "US30", "US2000", "JP225", "CL1!"]);
    // Pinned to a source: its own row, as the user added it.
    assert_eq!(rows(&["NAS100", "TVC:NDX", "NQ1!", "HYPERLIQUID:XYZ100USD.P"]), ["NAS100", "TVC:NDX", "NQ1!", "HYPERLIQUID:XYZ100USD.P"]);
}

#[test]
fn rows_on_one_market_read_apart() {
    use chartizer_core::names::market_label;
    let l = |s: &str| market_label(s).map(|(a, b)| format!("{a} | {b}"));
    assert_eq!(l("COINBASE:BTCUSD").as_deref(), Some("Coinbase | BTC/USD"));
    assert_eq!(l("KRAKEN:BTCUSD").as_deref(), Some("Kraken | BTC/USD"));
    assert_eq!(l("BINANCE:BTCUSDT").as_deref(), Some("Binance | BTC/USDT"));
    assert_eq!(l("HYPERLIQUID:XYZ100USD.P").as_deref(), Some("Pinned | Hyperliquid perp (trade.xyz XYZ100)"));
    assert_eq!(chartizer_core::symbols::display("HYPERLIQUID:XYZ100USD.P"), "Nasdaq 100");
    assert_eq!(l("TVC:NDX").as_deref(), Some("Pinned | Nasdaq 100 cash index"));
    assert_eq!(chartizer_core::symbols::display("TVC:SPX"), "S&P 500");
    assert_eq!((l("NAS100"), l("AAPL"), l("NQ1!"), l("TVC:AAPL")), (None, None, None, None));
    // The source menu's "own row" for the cash index is pinned, so it stays a row of its own.
    let f = chartizer_core::symbols::feed_family("NAS100").unwrap();
    use chartizer_core::symbols::IndexKind;
    assert_eq!(f.row_symbol(IndexKind::Cash).as_deref(), Some("TVC:NDX"));
    assert_eq!(f.row_symbol(IndexKind::Futures).as_deref(), Some("NQ1!"));
    assert_eq!(chartizer_core::symbols::contract_symbol("TVC:NDX"), "TVC:NDX");
}
