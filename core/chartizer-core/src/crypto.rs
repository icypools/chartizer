//! Crypto venues (CryptoVenues.swift): which exchange serves a crypto symbol, from each exchange's own list of
//! markets. Coinbase → Kraken → Binance → OKX → Hyperliquid: a symbol with an exchange prefix (KRAKEN:KASUSD) goes to that exchange
//! when it lists the pair; otherwise the first exchange that has it wins, USD first, then USDT and USDC. Perpetuals
//! carry a ".P" suffix (HYPERLIQUID:HYPEUSD.P, OKX:BTCUSDT.P), Hyperliquid's first. The lists come from the exchanges' public APIs (chartizer-data); this is the
//! routing and search over them, with no network.

use crate::symbols::{self, USD_LIKE};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Venue {
    Coinbase,
    Kraken,
    Binance,
    Okx,
    Hyperliquid,
}

impl Venue {
    pub const ALL: [Venue; 5] = [Venue::Coinbase, Venue::Kraken, Venue::Binance, Venue::Okx, Venue::Hyperliquid];

    /// The symbol prefix: COINBASE, KRAKEN, BINANCE, OKX, HYPERLIQUID.
    pub fn code(self) -> &'static str {
        match self {
            Venue::Coinbase => "COINBASE",
            Venue::Kraken => "KRAKEN",
            Venue::Binance => "BINANCE",
            Venue::Okx => "OKX",
            Venue::Hyperliquid => "HYPERLIQUID",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Venue::Coinbase => "Coinbase",
            Venue::Kraken => "Kraken",
            Venue::Binance => "Binance",
            Venue::Okx => "OKX",
            Venue::Hyperliquid => "Hyperliquid",
        }
    }

    pub fn from_code(s: &str) -> Option<Venue> {
        Venue::ALL.into_iter().find(|v| v.code() == s.to_uppercase())
    }
}

/// A resolved market: venue, base and quote, and the venue's own id for REST calls (BTC-USD, XXBTZUSD, BTCUSDT,
/// BTC-USDT, BTC-USDT-SWAP).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pair {
    pub venue: Venue,
    pub base: String,
    pub quote: String,
    pub rest: String,
    pub perp: bool,
}

impl Pair {
    /// The symbol that names exactly this market: KRAKEN:BTCUSD, OKX:BTCUSDT.P.
    pub fn symbol(&self) -> String {
        format!("{}:{}{}{}", self.venue.code(), self.base, self.quote, if self.perp { ".P" } else { "" })
    }

    /// "Kraken · BTC/USD · spot".
    pub fn label(&self) -> String {
        format!("{} · {}/{} · {}", self.venue.title(), self.base, self.quote, if self.perp { "perp" } else { "spot" })
    }

    pub fn to_json(&self) -> Value {
        json!({"symbol": self.symbol(), "label": self.label(), "venue": self.venue.code(), "base": self.base, "quote": self.quote, "perp": self.perp})
    }
}

/// A quote currency, then the dollar and its stablecoins.
fn with_usd(quote: &str) -> Vec<String> {
    std::iter::once(quote).chain(USD_LIKE.into_iter().filter(|q| *q != quote)).map(String::from).collect()
}

/// What each venue lists: venue → "BASE/QUOTE" (or "BASE/QUOTE.P" for a perpetual) → the venue's REST id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directory {
    pub markets: HashMap<Venue, HashMap<String, String>>,
}

impl Directory {
    pub fn is_loaded(&self) -> bool {
        self.markets.values().any(|m| !m.is_empty())
    }

    fn market(&self, v: Venue, base: &str, quote: &str, perp: bool) -> Option<Pair> {
        let key = format!("{base}/{quote}{}", if perp { ".P" } else { "" });
        let rest = self.markets.get(&v)?.get(&key)?;
        Some(Pair { venue: v, base: base.into(), quote: quote.into(), rest: rest.clone(), perp })
    }

    /// Whether `v`'s market list has loaded (an exchange whose list failed or hasn't come yet can't be said not to list
    /// a market).
    pub fn lists(&self, v: Venue) -> bool {
        self.venue_known(v)
    }

    fn venue_known(&self, v: Venue) -> bool {
        self.markets.get(&v).map(|m| !m.is_empty()).unwrap_or(false)
    }

    /// Where to get a symbol: COINBASE:BTCUSD, KRAKEN:KASUSD, BINANCE:TRXUSDT, BTC-USD, OKX:BTCUSDT.P. Before the lists
    /// have loaded, everything goes to Coinbase (as the original Coinbase-only app).
    pub fn resolve(&self, raw: &str) -> Option<Pair> {
        let (exch, base, quote) = symbols::crypto_parts(raw)?;
        if symbols::is_perp(raw) {
            let venues: Vec<Venue> = match Venue::from_code(&exch) {
                Some(v) => vec![v],
                None => vec![Venue::Hyperliquid, Venue::Okx],
            };
            for v in venues {
                for q in with_usd(&quote) {
                    if let Some(p) = self.market(v, &base, &q, true) {
                        return Some(p);
                    }
                }
            }
            return None;
        }
        let usd_like = USD_LIKE.contains(&quote.as_str());
        if !self.is_loaded() {
            let q = if usd_like { "USD".to_string() } else { quote };
            return Some(Pair { venue: Venue::Coinbase, rest: format!("{base}-{q}"), base, quote: q, perp: false });
        }
        let quotes = || if usd_like { with_usd(&quote) } else { vec![quote.clone()] };
        if let Some(v) = Venue::from_code(&exch) {
            for q in quotes() {
                if let Some(p) = self.market(v, &base, &q, false) {
                    return Some(p);
                }
            }
            if !self.venue_known(v) {
                return None;
            }
        }
        let qs: Vec<String> = if usd_like { USD_LIKE.iter().map(|s| s.to_string()).collect() } else { vec![quote.clone()] };
        for q in qs {
            for v in Venue::ALL {
                if let Some(p) = self.market(v, &base, &q, false) {
                    return Some(p);
                }
            }
        }
        None
    }

    /// Every market for this coin on each exchange (the Feed menu): spot in the quotes a symbol can name, then
    /// perpetuals; per exchange, dollar quotes first.
    pub fn feeds(&self, raw: &str) -> Vec<Pair> {
        let Some((_, base, _)) = symbols::crypto_parts(raw) else { return vec![] };
        let rank = |q: &str| ["USD", "USDC", "USDT", "USDH", "USDE", "EUR", "BTC", "ETH"].iter().position(|x| *x == q).unwrap_or(99);
        let mut out = vec![];
        let prefix = format!("{base}/");
        for v in Venue::ALL {
            let (mut spot, mut perps) = (vec![], vec![]);
            for (k, id) in self.markets.get(&v).into_iter().flatten() {
                let Some(rest) = k.strip_prefix(&prefix) else { continue };
                let perp = rest.ends_with(".P");
                let q = rest.strip_suffix(".P").unwrap_or(rest);
                if !symbols::CRYPTO_QUOTES.contains(&q) {
                    continue;
                }
                let p = Pair { venue: v, base: base.clone(), quote: q.into(), rest: id.clone(), perp };
                if perp { perps.push(p) } else { spot.push(p) }
            }
            let order = |a: &Pair, b: &Pair| (rank(&a.quote), a.quote.clone()).cmp(&(rank(&b.quote), b.quote.clone()));
            spot.sort_by(order);
            perps.sort_by(order);
            out.extend(spot);
            out.extend(perps);
        }
        out
    }

    /// Search: the venues that list this coin, best first (one hit per venue, USD before USDT), then perpetuals.
    pub fn search(&self, query: &str) -> Vec<Pair> {
        let b = query.trim().to_uppercase().replace('/', "").replace('-', "");
        let n = b.chars().count();
        if !(2..=12).contains(&n) || !self.is_loaded() || !b.chars().all(|c| c.is_ascii_alphanumeric()) {
            return vec![];
        }
        let mut bases = vec![b.clone()];
        for q in ["USDT", "USDC", "USD"] {
            if b.ends_with(q) && b.len() > q.len() {
                bases.insert(0, b[..b.len() - q.len()].to_string());
                break;
            }
        }
        let mut out = vec![];
        for base in bases {
            for v in Venue::ALL {
                if let Some(p) = USD_LIKE.iter().find_map(|q| self.market(v, &base, q, false)) {
                    out.push(p);
                }
            }
            for v in [Venue::Hyperliquid, Venue::Okx] {
                if let Some(p) = USD_LIKE.iter().find_map(|q| self.market(v, &base, q, true)) {
                    out.push(p);
                }
            }
            if !out.is_empty() {
                break;
            }
        }
        out
    }

    /// `{"COINBASE": {"BTC/USD": "BTC-USD", …}, …}` (a cache file).
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        for (v, m) in &self.markets {
            o.insert(v.code().into(), json!(m));
        }
        Value::Object(o)
    }

    pub fn from_json(v: &Value) -> Directory {
        let mut d = Directory::default();
        for (k, m) in v.as_object().into_iter().flatten() {
            let Some(venue) = Venue::from_code(k) else { continue };
            // A REST id, or the Mac app's older cache entries `[rest id, websocket id]`.
            let id = |v: &Value| v.as_str().or_else(|| v.get(0).and_then(Value::as_str)).map(str::to_string);
            let mm: HashMap<String, String> = m.as_object().into_iter().flatten().filter_map(|(k, v)| id(v).map(|s| (k.clone(), s))).collect();
            d.markets.insert(venue, mm);
        }
        d
    }
}

/// The feed picked for each symbol (prefs.json "crypto.feeds": symbol → market symbol, upper case).
pub fn feed_for(feeds: &Value, symbol: &str) -> Option<String> {
    feeds.get(symbol.trim().to_uppercase()).and_then(Value::as_str).map(str::to_string)
}

/// prefs.json's text with a symbol's feed set (None: back to the default). Other keys are kept.
pub fn set_feed_in_prefs(file: &str, symbol: &str, feed: Option<&str>) -> String {
    let mut m: Map<String, Value> = serde_json::from_str(file).ok().and_then(|v: Value| v.as_object().cloned()).unwrap_or_default();
    let mut feeds = m.get("crypto.feeds").and_then(Value::as_object).cloned().unwrap_or_default();
    let key = symbol.trim().to_uppercase();
    match feed.map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) => {
            feeds.insert(key, json!(f.to_uppercase()));
        }
        None => {
            feeds.remove(&key);
        }
    }
    if feeds.is_empty() {
        m.remove("crypto.feeds");
    } else {
        m.insert("crypto.feeds".into(), Value::Object(feeds));
    }
    serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default()
}
