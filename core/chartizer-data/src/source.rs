//! The chart's source label, bottom left of the chart on every platform: where the chart's live prices come from, for
//! any symbol, whether or not a broker is connected. One rule for every kind of symbol:
//!
//! - an index name (NAS100, US500 …): the market in use and how fresh it is, "Hyperliquid perp (trade.xyz XYZ100) ·
//!   live" (index.rs, as the index Feed menu shows it);
//! - a crypto symbol: the exchange market it reads, "Coinbase · BTC/USD · spot · live" (the Feed pick, else its own
//!   exchange; crypto.rs);
//! - FRED, CNBC, Deribit's DVOL and the market-cap series: that feed's name;
//! - everything else (stocks, ETFs, indices, futures, FX: Yahoo or a connected broker): the source of the live quote
//!   (the freshest, fresh.rs) with the session that source's own answer gives, and the history's source when it
//!   differs: "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history" (broker::label). No session text when the
//!   source doesn't say; no clock times or session schedules.
//!
//! - a formula ("(NVDA+AMD)/2", "AAPL/MSFT"): its symbols' labels, each once, joined with " + " ("Yahoo · after
//!   hours"; "Yahoo + Coinbase · BTC/USD · spot · live");
//! - a portfolio (PF:, PFGEO:): "Portfolio · from its holdings' prices".
//!
//! None for a symbol nothing serves. No network: what the last polls served.
use chartizer_core::crypto::Directory;
use chartizer_core::symbols;
use serde_json::Value;

/// `label`, worked out at most once a second per symbol, for what asks with every paint (a grid's other charts).
pub fn label_recent(symbol: &str) -> Option<String> {
    use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
    static READ: Mutex<Option<HashMap<String, (Option<String>, Instant)>>> = Mutex::new(None);
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let read = read.get_or_insert_with(HashMap::new);
    if let Some((l, _)) = read.get(symbol).filter(|(_, at)| at.elapsed() < Duration::from_secs(1)) {
        return l.clone();
    }
    read.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(60));
    let l = label(symbol);
    read.insert(symbol.to_string(), (l.clone(), Instant::now()));
    l
}

/// The chart's source label for `symbol` (see the module's rule).
pub fn label(symbol: &str) -> Option<String> {
    let s = symbol.trim();
    if s.is_empty() {
        return None;
    }
    if chartizer_core::portfolio::Portfolio::is_portfolio(s) {
        return Some(PORTFOLIO.into());
    }
    if let Some(e) = chartizer_core::expr::Expr::parse(s) {
        let mut parts: Vec<String> = vec![];
        for leg in e.symbols() {
            if leg.trim() == s || chartizer_core::expr::Expr::parse(&leg).is_some() {
                continue;
            }
            if let Some(t) = label(&leg) {
                if !parts.contains(&t) {
                    parts.push(t);
                }
            }
        }
        return (!parts.is_empty()).then(|| parts.join(" + "));
    }
    if let Some(i) = crate::index::info(s) {
        return index_text(&i);
    }
    if symbols::cap_series(s).is_some() {
        return Some(FEED_CAP.into());
    }
    if symbols::crypto_product(s).is_some() {
        let d = crate::crypto::directory_cached().unwrap_or_default();
        return Some(crypto_text(s, &d, crate::crypto::feed(s).as_deref()));
    }
    if symbols::cnbc_symbol(s).is_some() || symbols::cnbc_index(s).is_some() {
        return Some("CNBC".into());
    }
    if symbols::fred_series(s).is_some() {
        return Some("FRED".into());
    }
    if symbols::dvol_currency(s).is_some() {
        return Some("Deribit".into());
    }
    if symbols::unsupported(s) {
        return None;
    }
    Some(crate::broker::label(s))
}

/// A portfolio chart's label: its line is worked out from its holdings' prices.
pub const PORTFOLIO: &str = "Portfolio · from its holdings' prices";

/// The market-cap series' feeds (cap.rs).
pub const FEED_CAP: &str = "CoinMarketCap · CoinGecko · DefiLlama";

/// "Coinbase · BTC/USD · spot · live": the market a crypto symbol reads (the Feed pick `feed`, else its own exchange),
/// or "No exchange lists …" when the exchanges' lists say none does. While the named exchange's list isn't in (not
/// fetched yet, or its fetch failed) the symbol's own exchange and market, "Hyperliquid · BTC/USD · perp": the BTC
/// perpetual's label read "No exchange lists BTCUSD.P" on Android before the lists came.
pub fn crypto_text(symbol: &str, d: &Directory, feed: Option<&str>) -> String {
    let raw = feed.unwrap_or(symbol);
    if let Some(p) = d.resolve(raw) {
        return format!("{} · live", p.label());
    }
    let kind = if symbols::is_perp(raw) { "perp" } else { "spot" };
    match symbols::crypto_parts(raw) {
        Some((exch, base, quote)) => match chartizer_core::crypto::Venue::from_code(&exch) {
            Some(v) if !d.lists(v) => format!("{} · {base}/{quote} · {kind}", v.title()),
            None if !d.is_loaded() => format!("{base}/{quote} · {kind}"),
            _ => format!("No exchange lists {}", symbols::display(symbol)),
        },
        None => format!("No exchange lists {}", symbols::display(symbol)),
    }
}

/// "Hyperliquid perp (trade.xyz XYZ100) · live" from an index name's `index::info`.
pub fn index_text(info: &Value) -> Option<String> {
    let src = info["in_use_source"].as_str().filter(|x| !x.is_empty())?;
    Some(match info["in_use_freshness"].as_str().filter(|x| !x.is_empty()) {
        Some(f) => format!("{src} · {f}"),
        None => src.to_string(),
    })
}
