//! The Nikkei 225 and KOSPI 200 index names (JP225, KR200 …): their sources in the owner's order (the perpetual, then
//! the future, then the cash index), names, titles, flags and delays; and the plain names that stay what they were
//! (NIKKEI / NI225 / ^N225 the cash Nikkei, KOSPI / ^KS11 the KOSPI Composite).

use chartizer_core::exchanges;
use chartizer_core::feeds::{self, FeedDelay};
use chartizer_core::futures::Now;
use chartizer_core::logo::{self, LogoKind};
use chartizer_core::symbols::{self as sm, IndexKind, INDEX_FAMILIES};

/// With what the feeds would have told the core: Hyperliquid's markets, the thin ones among them, and Yahoo's delays.
fn now() -> Now {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        sm::note_hip3(sm::hip3_bases().map(|b| (b.to_string(), ["JP225", "KR200"].contains(&b))).collect());
        for (key, minutes, name, country, zone) in [("^N225", 20, "Osaka", "JP", "Asia/Tokyo"), ("^KS11", 20, "KSE", "KR", "Asia/Seoul"), ("^KS200", 20, "KSE", "KR", "Asia/Seoul"), ("^GSPC", 0, "SNP", "US", "America/New_York"), (".CME", 10, "CME", "US", "America/New_York")] {
            exchanges::note(key, exchanges::Market { minutes: Some(minutes), name: name.into(), country: country.into(), zone: zone.parse().ok(), ..Default::default() });
        }
    });
    Now::new(1_797_400_000.0, chrono_tz::America::New_York)
}

fn fam(raw: &str) -> &'static str {
    sm::index_family(raw).map(|f| f.name).unwrap_or("-")
}

#[test]
fn names_and_aliases() {
    for raw in ["JP225", "jp225", "JPN225", "NIKKEI225", "JP225USD", "OANDA:JP225USD", "PEPPERSTONE:JPN225", "CAPITALCOM:JP225"] {
        assert_eq!(fam(raw), "Nikkei 225", "{raw}");
    }
    for raw in ["KR200", "kr200", "KOSPI200", "KR200USD", "FOREXCOM:KR200"] {
        assert_eq!(fam(raw), "KOSPI 200", "{raw}");
    }
    // Not index names: the plain names, the cash symbols, the perpetual itself, other exchanges' prefixes.
    for raw in ["NIKKEI", "NI225", "^N225", "TVC:NI225", "KOSPI", "^KS11", "KRX:KOSPI", "^KS200", "NKD1!", "HYPERLIQUID:JP225USD.P", "JP225.P", "KRX:KR200"] {
        assert_eq!(fam(raw), "-", "{raw}");
    }
    // The canonical names (first alias) the owner's watchlist rows use.
    let names: Vec<(&str, &str)> = INDEX_FAMILIES.iter().map(|f| (f.name, f.aliases[0])).collect();
    assert_eq!(&names[4..6], [("Nikkei 225", "JP225"), ("KOSPI 200", "KR200")]);
    // Index names, not crypto pairs.
    for raw in ["JP225", "JP225USD", "KR200", "KR200USD"] {
        assert_eq!(sm::crypto_product(raw), None, "{raw}");
    }
}

#[test]
fn plain_names_keep_their_meaning() {
    let n = now();
    for (raw, y) in [("NIKKEI", "^N225"), ("NI225", "^N225"), ("^N225", "^N225"), ("KOSPI", "^KS11"), ("^KS11", "^KS11")] {
        assert_eq!(sm::yahoo(raw, n), y, "{raw}");
        assert_eq!(feeds::index_effective(raw, Some("perp"), false), None, "{raw} has no picker");
    }
    assert_eq!(feeds::feed_delay("NIKKEI", None, n), Some(FeedDelay::Delayed { minutes: 20, source: "Yahoo/Osaka".into() }));
    assert_eq!(feeds::feed_delay("KOSPI", None, n), Some(FeedDelay::Delayed { minutes: 20, source: "Yahoo/KSE".into() }));
    assert_eq!(logo::kind("NIKKEI", n), LogoKind::Flag("🇯🇵".into()));
    assert_eq!(logo::kind("KOSPI", n), LogoKind::Flag("🇰🇷".into()));
    // KOSPI Composite stays on Yahoo; only KOSPI 200's cash symbol goes to CNBC.
    assert_eq!(sm::cnbc_index("^KS11"), None);
    assert_eq!(sm::cnbc_symbol("^KS200"), None, "not a bond");
    // Any country's bond of any term, as CNBC writes it.
    for (s, cnbc) in [("US03MY", "US3M"), ("US2Y", "US2Y"), ("TNX", "US10Y"), ("TVC:DE02Y", "DE2Y-DE"), ("es10y", "ES10Y-ES"), ("JP30Y", "JP30Y-JP")] {
        assert_eq!(sm::cnbc_symbol(s).as_deref(), Some(cnbc), "{s}");
    }
    for s in ["Y", "USY", "ESZ26", "ESH7", "ZN100Y", "NASDAQ:US10Y", "6E10Y", "É10Y"] {
        assert_eq!(sm::cnbc_symbol(s), None, "{s}");
    }
}

#[test]
fn sources_in_order() {
    let nk = sm::index_family("JP225").unwrap();
    assert_eq!(nk.kinds(), [IndexKind::Perp, IndexKind::Futures, IndexKind::Cash]);
    assert_eq!([nk.perp, nk.futures, Some(nk.cash)], [Some("HYPERLIQUID:JP225USD.P"), Some("NKD1!"), Some("^N225")]);
    let ks = sm::index_family("KR200").unwrap();
    assert_eq!(ks.kinds(), [IndexKind::Perp, IndexKind::Cash]);
    assert_eq!([ks.perp, ks.futures, Some(ks.cash)], [Some("HYPERLIQUID:KR200USD.P"), None, Some("^KS200")]);
    // Automatic: the perpetual, even with a connected broker carrying the future (the US families take the future then).
    for live in [false, true] {
        assert_eq!(feeds::index_automatic(nk, live), IndexKind::Perp);
        assert_eq!(feeds::index_automatic(ks, live), IndexKind::Perp);
    }
    assert_eq!(feeds::index_automatic(sm::index_family("NAS100").unwrap(), true), IndexKind::Futures);
    assert_eq!(feeds::index_automatic(sm::index_family("NAS100").unwrap(), false), IndexKind::Perp);
    // The pick, if the family has it.
    assert_eq!(feeds::index_effective("JP225", None, true), Some("HYPERLIQUID:JP225USD.P"));
    assert_eq!(feeds::index_effective("JP225", Some("futures"), false), Some("NKD1!"));
    assert_eq!(feeds::index_effective("JP225", Some("cash"), false), Some("^N225"));
    assert_eq!(feeds::index_effective("KR200", Some("futures"), false), Some("HYPERLIQUID:KR200USD.P"), "no future: automatic");
    assert_eq!(feeds::index_effective("KOSPI200", Some("cash"), false), Some("^KS200"));
    // The thin perpetuals are quoted at their mark price.
    now();
    assert!(sm::hip3_mark_quoted("xyz:JP225") && sm::hip3_mark_quoted("xyz:KR200"));
    assert!(!sm::hip3_mark_quoted("xyz:XYZ100") && !sm::hip3_mark_quoted("xyz:SP500") && !sm::hip3_mark_quoted("BTC"));
}

#[test]
fn titles_freshness_and_flags() {
    let n = now();
    let nk = sm::index_family("JP225").unwrap();
    let ks = sm::index_family("KR200").unwrap();
    let t = |f, k| sm::index_source_title(f, k);
    assert_eq!(t(nk, IndexKind::Perp), "Hyperliquid perp (trade.xyz JP225, mark price)");
    assert_eq!(t(nk, IndexKind::Futures), "CME NKD futures");
    assert_eq!(t(nk, IndexKind::Cash), "Nikkei 225 cash index");
    assert_eq!(t(ks, IndexKind::Perp), "Hyperliquid perp (trade.xyz KR200, mark price)");
    assert_eq!(t(ks, IndexKind::Cash), "KOSPI 200 cash index");
    assert_eq!(t(sm::index_family("NAS100").unwrap(), IndexKind::Perp), "Hyperliquid perp (trade.xyz XYZ100)", "unchanged");
    let fr = |f, k, via| feeds::index_freshness(f, k, via, n);
    assert_eq!(fr(nk, IndexKind::Perp, None), "live");
    assert_eq!(fr(nk, IndexKind::Futures, None), "10-min delayed (Yahoo/CME)");
    assert_eq!(fr(nk, IndexKind::Futures, Some("Schwab")), "live via Schwab");
    assert_eq!(fr(nk, IndexKind::Cash, None), "20-min delayed (Yahoo/Osaka)");
    assert_eq!(fr(ks, IndexKind::Perp, None), "live");
    assert_eq!(fr(ks, IndexKind::Cash, None), "20-min delayed (CNBC/KSE)");
    // The index names' own badges are their market's.
    assert_eq!(feeds::feed_delay("JP225", feeds::index_effective("JP225", None, false), n), None);
    assert_eq!(feeds::feed_delay("KR200", Some("^KS200"), n), Some(FeedDelay::Delayed { minutes: 20, source: "CNBC/KSE".into() }));
    assert_eq!(sm::cnbc_index("^ks200"), Some(".KS200"));
    // Their flags, and the US families' still the US one.
    for (raw, f) in [("JP225", "🇯🇵"), ("JPN225", "🇯🇵"), ("KR200", "🇰🇷"), ("KOSPI200", "🇰🇷"), ("NAS100", "🇺🇸"), ("US30", "🇺🇸"), ("SPX", "🇺🇸")] {
        assert_eq!(logo::kind(raw, n), LogoKind::Flag(f.into()), "{raw}");
    }
    // A watchlist row: the index as its name, its automatic source on the line under it.
    assert_eq!(chartizer_core::symbols::display("JP225"), "Nikkei 225");
    let d = chartizer_core::names::describe("JP225", n).unwrap();
    assert_eq!((d.0.as_str(), d.1.as_deref()), ("Hyperliquid perp (trade.xyz JP225, mark price)", None));
    assert_eq!(chartizer_core::symbols::display("KR200"), "KOSPI 200");
    // Exchange time zone of the KOSPI 200 cash index.
    assert_eq!(chartizer_core::timezones::exchange_zone_at("^KS200", n), chrono_tz::Asia::Seoul);
}

/// Commodities: a future or a perpetual, never an index name; automatic stays on the future.
#[test]
fn commodities_have_a_future_and_a_perpetual() {
    for (raw, name, fut, perp) in [
        ("USOIL", "WTI Crude Oil", "CL1!", "HYPERLIQUID:CLUSD.P"), ("CL1!", "WTI Crude Oil", "CL1!", "HYPERLIQUID:CLUSD.P"),
        ("GC1!", "Gold", "GC1!", "HYPERLIQUID:GOLDUSD.P"), ("NATURALGAS", "Natural Gas", "NG1!", "HYPERLIQUID:NATGASUSD.P"),
        ("UKOIL", "Brent Crude Oil", "BZ1!", "HYPERLIQUID:BRENTOILUSD.P"), ("PA1!", "Palladium", "PA1!", "HYPERLIQUID:PALLADIUMUSD.P"),
    ] {
        let f = sm::feed_family(raw).unwrap_or_else(|| panic!("{raw}"));
        assert_eq!(f.name, name);
        assert!(sm::index_family(raw).is_none(), "{raw} is no index name");
        assert_eq!(f.kinds(), vec![IndexKind::Perp, IndexKind::Futures], "{raw}");
        for live in [false, true] {
            assert_eq!(feeds::index_effective(raw, None, live), Some(fut), "{raw} automatic");
        }
        assert_eq!(feeds::index_effective(raw, Some("perp"), false), Some(perp), "{raw} picked");
        assert_eq!(feeds::index_effective(raw, Some("cash"), false), Some(fut), "{raw} has no cash market");
        assert!(sm::hip3_bases().any(|b| perp == format!("HYPERLIQUID:{b}USD.P")), "{perp} listed");
    }
    // Not commodities with sources: other contracts, the soybean future (no perpetual), stocks (GOLD is Gold.com).
    for raw in ["GOLD", "CL2!", "CLZ6", "SOYBEAN", "ZS1!", "AAPL", "HYPERLIQUID:CLUSD.P", "NYMEX:CL1!"] {
        assert!(sm::feed_family(raw).is_none(), "{raw}");
    }
    let t = |raw: &str, k| sm::index_source_title(sm::feed_family(raw).unwrap(), k);
    assert_eq!(t("USOIL", IndexKind::Futures), "NYMEX CL futures");
    assert_eq!(t("GC1!", IndexKind::Futures), "COMEX GC futures");
    assert_eq!(t("GC1!", IndexKind::Perp), "Hyperliquid perp (trade.xyz GOLD)");
    assert_eq!(t("NAS100", IndexKind::Futures), "CME NQ futures", "unchanged");
    // The logo and the name stay the future's.
    assert_eq!(logo::kind("USOIL", now()), logo::kind("CL1!", now()));
}
