//! Plain names for symbols (SymbolNames.swift): futures with their contract month decoded ("Corn · Dec 2026"), the
//! built-in instruments, aliases of continuous futures and broker index names, and names Yahoo sends with quotes,
//! remembered for the session. What the watchlists, the legend and search show under or beside a ticker.

use crate::futures::{FuturesInfo, Now};
use crate::symbols;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn cache() -> &'static Mutex<HashMap<String, (String, Option<String>)>> {
    static C: OnceLock<Mutex<HashMap<String, (String, Option<String>)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The clock in New York (futures month codes are read against the current year).
pub fn now() -> Now {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    Now::new(t, chrono_tz::America::New_York)
}

/// Remembers the name (and exchange) a quote or search hit gave for a symbol.
pub fn note(symbol: &str, name: Option<&str>, exchange: Option<&str>) {
    let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) else { return };
    if let Ok(mut c) = cache().lock() {
        c.insert(symbol.trim().to_uppercase(), (n.to_string(), exchange.map(str::trim).filter(|e| !e.is_empty()).map(str::to_string)));
    }
}

fn currencies() -> &'static Mutex<HashMap<String, String>> {
    static C: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Remembers the currency ("USD", "GBp" for pence) a symbol's quotes or bars said it trades in.
pub fn note_currency(symbol: &str, currency: &str) {
    if let (false, Ok(mut m)) = (currency.is_empty(), currencies().lock()) {
        m.insert(symbol.trim().to_uppercase(), currency.to_string());
    }
}

fn indices() -> &'static Mutex<std::collections::HashSet<String>> {
    static I: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    I.get_or_init(Default::default)
}

/// Remembers what kind of instrument a symbol's source said it is (Yahoo's "INDEX", "EQUITY", …).
pub fn note_kind(symbol: &str, kind: &str) {
    if let (true, Ok(mut m)) = (kind == "INDEX", indices().lock()) {
        m.insert(symbol.trim().to_uppercase());
    }
}

/// What a symbol's source said its prices are in: "pts" for an index, else its currency.
pub fn unit(symbol: &str) -> Option<String> {
    if indices().lock().is_ok_and(|m| m.contains(&symbol.trim().to_uppercase())) {
        return Some("pts".into());
    }
    currency(symbol)
}

/// The currency noted for a symbol.
pub fn currency(symbol: &str) -> Option<String> {
    currencies().lock().ok()?.get(&symbol.trim().to_uppercase()).cloned()
}

fn cached(symbol: &str) -> Option<(String, Option<String>)> {
    cache().lock().ok()?.get(&symbol.trim().to_uppercase()).cloned()
}

/// The futures contract a symbol names (ZC1!, ZCZ6, CBOT:ZC1!, ZC=F), if any.
pub fn futures(symbol: &str, now: Now) -> Option<FuturesInfo> {
    FuturesInfo::of(symbol, now)
}

/// "Corn · Dec 2026" (the front month: "Corn"), for a futures symbol.
pub fn futures_label(symbol: &str, now: Now) -> Option<String> {
    futures(symbol, now).map(|f| f.label())
}

/// The line under a row on one market, short enough for a narrow column so two rows of one instrument read apart,
/// and the detail after it: a crypto pair on an exchange ("Kraken", "BTC/USD"), a stock index's perpetual
/// or cash index added as its own row (it displays as the index: "Pinned", "Hyperliquid perp (trade.xyz XYZ100)"). None for
/// anything else.
pub fn market_label(symbol: &str) -> Option<(String, String)> {
    let u = symbol.trim().to_uppercase();
    if let Some(f) = symbols::INDEX_FAMILIES.iter().find(|f| f.perp == Some(u.as_str())) {
        return Some(("Pinned".to_string(), symbols::index_source_title(f, symbols::IndexKind::Perp)));
    }
    if let Some(f) = symbols::IndexFamily::of_pinned_cash(&u) {
        return Some(("Pinned".to_string(), symbols::index_source_title(f, symbols::IndexKind::Cash)));
    }
    let (exch, base, quote) = symbols::crypto_parts(&u)?;
    let venue = crate::crypto::Venue::from_code(&exch)?;
    let perp = if u.ends_with(".P") { " perp" } else { "" };
    Some((format!("{}{perp}", venue.title()), format!("{base}/{quote}")))
}

/// Name, exchange and contract month (futures) of a symbol, when known (SymbolNames.describe).
pub fn describe(symbol: &str, now: Now) -> Option<(String, Option<String>, Option<String>)> {
    if let Some((line, detail)) = market_label(symbol) {
        return Some((line, Some(detail), None));
    }
    if let Some(f) = futures(symbol, now) {
        return Some((format!("{} Futures", f.name), Some(f.exchange.to_string()), f.month.clone()));
    }
    if let Some(b) = crate::search::built_in_name(symbol) {
        return Some((b.to_string(), cached(symbol).and_then(|c| c.1), None));
    }
    // Aliases of a continuous future (GOLD, USOIL → GC=F, CL=F): the contract's name.
    let y = symbols::yahoo(symbol, now);
    if let Some(root) = y.strip_suffix("=F") {
        if let Some(f) = futures(&format!("{root}1!"), now) {
            return Some((format!("{} Futures", f.name), Some(f.exchange.to_string()), None));
        }
    }
    // Broker index names (NAS100, US500 …): where the app shows it from (the source picked, else the automatic one); a stock index's own
    // name is its display name.
    if let Some(f) = symbols::index_family(symbol) {
        let k = crate::feeds::in_use(symbol).filter(|k| f.symbol(*k).is_some()).unwrap_or(symbols::IndexKind::Cash);
        if f.is_commodity() {
            return Some((f.name.to_string(), Some(symbols::index_source_title(f, k)), None));
        }
        return Some((symbols::index_source_title(f, k), None, None));
    }
    // The cash indices CNBC serves (no Yahoo answer names them).
    if let Some(i) = symbols::CNBC_INDICES.iter().find(|i| symbols::cnbc_index(symbol) == Some(i.1)) {
        return Some((i.4.to_string(), Some(i.3.to_string()), None));
    }
    cached(symbol).map(|(n, e)| (n, e, None))
}

/// "Corn Futures, Dec 2026 · CBOT", "Apple Inc. · NasdaqGS" (SymbolNames.legendLabel).
pub fn legend_label(symbol: &str, now: Now) -> Option<String> {
    let (name, exchange, month) = describe(symbol, now)?;
    let head = match month {
        Some(m) => format!("{name}, {m}"),
        None => name,
    };
    Some(match exchange {
        Some(e) => format!("{head} · {e}"),
        None => head,
    })
}

/// The line under a ticker in a watchlist: futures as "Corn · Dec 2026" when `futures_names` (the setting), a spread or
/// ratio as "Spread", else what the ticker is, or "" when nothing is known. A phone's tall rows (`full`) say it whole
/// ("Apple Inc. · NasdaqGS"); a desktop's give the name alone, and nothing for a plain stock or fund, whose logo says
/// what it is.
pub fn subtitle(symbol: &str, futures_names: bool, full: bool, now: Now) -> String {
    let future = futures(symbol, now);
    if let Some(f) = future.as_ref().filter(|_| futures_names) {
        return f.label();
    }
    if crate::expr::Expr::parse(symbol).is_some_and(|e| e.symbols().len() > 1) {
        return "Spread".into();
    }
    if full {
        return legend_label(symbol, now).unwrap_or_default();
    }
    let company = future.is_none() && symbols::crypto_product(symbol).is_none() && matches!(crate::logo::kind(symbol, now), crate::logo::LogoKind::Remote { .. });
    if company { String::new() } else { describe(symbol, now).map(|d| d.0).unwrap_or_default() }
}

/// Every name the shells show for `symbols`: `{"SYM": {"display","subtitle","legend","futures"}}` (`futures`: the
/// contract label, or null).
pub fn names_json(symbols_in: &[String], futures_names: bool, full: bool, now: Now) -> Value {
    let mut m = serde_json::Map::new();
    for s in symbols_in {
        if s.starts_with("###") || m.contains_key(s) {
            continue;
        }
        m.insert(
            s.clone(),
            json!({
                "display": symbols::display(s),
                "subtitle": subtitle(s, futures_names, full, now),
                "legend": legend_label(s, now),
                "futures": futures_label(s, now),
            }),
        );
    }
    Value::Object(m)
}
