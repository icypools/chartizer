//! How fresh a symbol's feed is (FeedDelay.swift: the "D" / "EOD" badge) and which market a CFD index name shows
//! (IndexCFD.swift: the choice, the automatic pick and the freshness line). The settings and the brokers' state are
//! the caller's: the picked market (prefs.json "index.feeds") and whether a connected broker carries the future.

use crate::expr::Expr;
use crate::futures::{FuturesInfo, Now};
use crate::symbols::{self, IndexFamily, IndexKind};

#[derive(Clone, Debug, PartialEq)]
pub enum FeedDelay {
    Delayed { minutes: i64, source: String },
    EndOfDay { source: String },
}

impl FeedDelay {
    pub fn tooltip(&self) -> String {
        match self {
            FeedDelay::Delayed { minutes, source } => format!("Delayed {minutes} min ({source})"),
            FeedDelay::EndOfDay { source } => format!("End of day ({source})"),
        }
    }

    fn delayed(minutes: i64, source: &str) -> FeedDelay {
        FeedDelay::Delayed { minutes, source: source.to_string() }
    }
}

const ICE: [&str; 7] = ["BZ=F", "KC=F", "CC=F", "SB=F", "CT=F", "OJ=F", "DX=F"];

/// None = real-time (or as close as the free feed gets): US stocks / ETFs, US indices, FX, crypto, CNBC's yields.
/// `effective`: the market an index name shows (`index_effective`), None for any other symbol.
pub fn feed_delay(raw: &str, effective: Option<&str>, now: Now) -> Option<FeedDelay> {
    if let Some(e) = effective {
        return feed_delay(e, None, now);
    }
    if Expr::parse(raw).is_some() || symbols::crypto_product(raw).is_some() || symbols::dvol_currency(raw).is_some() {
        return None;
    }
    if symbols::fred_series(raw).is_some() {
        return Some(FeedDelay::EndOfDay { source: "FRED".into() });
    }
    if let Some(c) = symbols::cap_series(raw) {
        return Some(match c {
            "USDT" | "USDC" | "USDT.D" | "USDC.D" | "OTHERS" | "OTHERS.D" => FeedDelay::delayed(1, "CoinGecko / DefiLlama"),
            _ => FeedDelay::delayed(5, "CoinMarketCap"),
        });
    }
    if let Some(i) = symbols::CNBC_INDICES.iter().find(|i| symbols::cnbc_index(raw) == Some(i.1)) {
        return Some(FeedDelay::delayed(i.2, &format!("CNBC/{}", i.3)));
    }
    if symbols::cnbc_symbol(raw).is_some() {
        return None;
    }
    let y = symbols::yahoo(raw, now);
    if y.ends_with("=F") || raw.ends_with('!') || FuturesInfo::of(raw, now).is_some() {
        let ice = ICE.contains(&y.as_str()) || y.ends_with(".NYB");
        return Some(FeedDelay::delayed(10, if ice { "Yahoo/ICE" } else { "Yahoo/CME" }));
    }
    crate::exchanges::of(&y).filter(|e| e.delay > 0).map(|e| FeedDelay::delayed(e.delay, &format!("Yahoo/{}", e.source)))
}

/// What automatic picks: futures when a connected broker carries them (`futures_live`), else the perpetual, else the
/// cash index; for a family whose perpetual comes first (`perp_first`: Nikkei 225, KOSPI 200) the perpetual, else
/// the futures, else the cash index.
pub fn index_automatic(f: &IndexFamily, futures_live: bool) -> IndexKind {
    // A commodity stays on its future, live from a broker or delayed (symbols.rs says why).
    if f.is_commodity() && f.futures.is_some() {
        return IndexKind::Futures;
    }
    if f.perp_first && f.perp.is_some() {
        return IndexKind::Perp;
    }
    if futures_live && f.futures.is_some() {
        return IndexKind::Futures;
    }
    if f.perp.is_some() { IndexKind::Perp } else { IndexKind::Cash }
}

pub fn index_kind_named(s: &str) -> Option<IndexKind> {
    IndexKind::ALL.into_iter().find(|k| k.name() == s)
}

/// The market an index name shows: the pick (`choice`, prefs.json "index.feeds"), if the family has it, else automatic.
pub fn index_kind(raw: &str, choice: Option<&str>, futures_live: bool) -> Option<IndexKind> {
    let f = symbols::feed_family(raw)?;
    if let Some(c) = choice.and_then(index_kind_named) {
        if f.symbol(c).is_some() {
            return Some(c);
        }
    }
    Some(index_automatic(f, futures_live))
}

type InUse = fn(&str) -> Option<IndexKind>;
static IN_USE: std::sync::OnceLock<InUse> = std::sync::OnceLock::new();

/// Who knows the picks and the connected brokers (chartizer_data::index).
pub fn set_in_use(f: InUse) {
    let _ = IN_USE.set(f);
}

/// The market an index name shows now, by its pick and the connected brokers (automatic without either).
pub fn in_use(raw: &str) -> Option<IndexKind> {
    match IN_USE.get() {
        Some(f) => f(raw),
        None => index_kind(raw, None, false),
    }
}

/// An index or commodity name showing its perpetual: real candles around the clock in UTC days, like crypto.
pub fn perp_backed(raw: &str) -> bool {
    in_use(raw) == Some(IndexKind::Perp)
}

/// A market open around the clock in UTC days: crypto, a crypto market cap, or an index name on its perpetual.
pub fn around_the_clock(raw: &str) -> bool {
    symbols::crypto_product(raw).is_some() || symbols::cap_series(raw).is_some() || perp_backed(raw)
}

/// The symbol whose prices an index name shows (HYPERLIQUID:XYZ100USD.P, NQ1!, NDX), or None for any other symbol.
pub fn index_effective(raw: &str, choice: Option<&str>, futures_live: bool) -> Option<&'static str> {
    let f = symbols::feed_family(raw)?;
    f.symbol(index_kind(raw, choice, futures_live)?)
}

/// "live", "10-min delayed (Yahoo/CME)", "live via <broker>" (`live_via`: the connected broker carrying the future).
pub fn index_freshness(f: &IndexFamily, k: IndexKind, live_via: Option<&str>, now: Now) -> String {
    let Some(s) = f.symbol(k) else { return String::new() };
    if k == IndexKind::Futures {
        if let Some(b) = live_via {
            return format!("live via {b}");
        }
    }
    match feed_delay(s, None, now) {
        Some(FeedDelay::Delayed { minutes, source }) => format!("{minutes}-min delayed ({source})"),
        Some(FeedDelay::EndOfDay { source }) => format!("end of day ({source})"),
        None => if k == IndexKind::Cash { "live in US hours (Yahoo)".into() } else { "live".into() },
    }
}
