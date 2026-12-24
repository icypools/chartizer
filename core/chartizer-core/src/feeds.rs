//! How fresh a symbol's feed is, and which market a CFD index name shows (the choice, the automatic pick and the
//! freshness line). The settings and the brokers' state are
//! the caller's: the picked market (prefs.json "index.feeds") and whether a connected broker carries the future.

use crate::expr::Expr;
use crate::futures::{self, FuturesInfo, Now};
use crate::lock;
use crate::symbols::{self, IndexFamily, IndexKind};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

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

/// How late an exchange's prices are at Yahoo, as Yahoo says: minutes (0: live) and what it calls the exchange.
#[derive(Clone, Debug, PartialEq)]
pub struct YahooDelay {
    pub minutes: i64,
    pub exchange: String,
}

static DELAYS: LazyLock<Mutex<HashMap<String, YahooDelay>>> = LazyLock::new(Default::default);

/// Remembers how late the prices of a `delay_key` are.
pub fn note_delay(key: &str, d: YahooDelay) {
    lock(&DELAYS).insert(key.to_string(), d);
}

fn noted(key: &str) -> Option<YahooDelay> {
    lock(&DELAYS).get(key).cloned()
}

/// What a symbol's delay at Yahoo goes by, and the ticker to ask Yahoo about it: its exchange (".T", a future's ".NYM"),
/// an index by itself ("^N225"). None for what is live there (US stocks and ETFs, currencies) or comes from elsewhere.
pub fn delay_key(raw: &str, now: Now) -> Option<(String, String)> {
    if Expr::parse(raw).is_some() || symbols::crypto_product(raw).is_some() || symbols::dvol_currency(raw).is_some() || symbols::fred_series(raw).is_some() || symbols::cap_series(raw).is_some() || symbols::cnbc_symbol(raw).is_some() {
        return None;
    }
    if let Some(f) = futures::root_of(raw, now).and_then(|r| FuturesInfo::of(&format!("{r}1!"), now)) {
        return Some((format!(".{}", futures::yahoo_suffix(f.exchange)?), format!("{}=F", f.root)));
    }
    let y = symbols::yahoo(raw, now);
    match y.rfind('.') {
        _ if y.starts_with('^') => Some((y.clone(), y)),
        Some(dot) => Some((y[dot..].to_string(), y)),
        None => None,
    }
}

/// None = real-time (or as close as the free feed gets): US stocks / ETFs, US indices, FX, crypto, CNBC's yields; or not
/// known yet (`delay_known`). `effective`: the market an index name shows (`index_effective`), None for any other symbol.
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
    let d = noted(&delay_key(raw, now)?.0).filter(|d| d.minutes > 0)?;
    // An index CNBC serves is as late there as its exchange has it.
    let from = symbols::CNBC_INDICES.iter().find(|i| symbols::cnbc_index(raw) == Some(i.1)).map_or(format!("Yahoo/{}", d.exchange), |i| format!("CNBC/{}", i.2));
    Some(FeedDelay::delayed(d.minutes, &from))
}

/// Whether how late a symbol's prices are is known (`feed_delay`'s None then means live).
pub fn delay_known(raw: &str, now: Now) -> bool {
    delay_key(raw, now).is_none_or(|k| noted(&k.0).is_some())
}

/// What automatic picks: futures when a connected broker carries them (`futures_live`), else the perpetual, else the
/// cash index; for a family whose perpetual comes first (`perp_first`: Nikkei 225, KOSPI 200) the perpetual, else
/// the futures, else the cash index.
pub fn index_automatic(f: &IndexFamily, futures_live: bool) -> IndexKind {
    // A commodity stays on its future, live from a broker or delayed (symbols.rs says why).
    if f.is_commodity() && f.futures.is_some() {
        return IndexKind::Futures;
    }
    if f.perp_first && f.symbol(IndexKind::Perp).is_some() {
        return IndexKind::Perp;
    }
    if futures_live && f.futures.is_some() {
        return IndexKind::Futures;
    }
    if f.symbol(IndexKind::Perp).is_some() { IndexKind::Perp } else { IndexKind::Cash }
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

/// "live", "10-min delayed (Yahoo/CME)", "live via <broker>" (`live_via`: the connected broker carrying the future); empty
/// while it isn't known.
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
        None if !delay_known(s, now) => String::new(),
        None => if k == IndexKind::Cash { "live in US hours (Yahoo)".into() } else { "live".into() },
    }
}
