//! Crypto venues: which exchange serves a crypto symbol, from each exchange's own list of
//! markets. Coinbase → Kraken → Binance → OKX → Hyperliquid: a symbol with an exchange prefix (KRAKEN:KASUSD) goes to
//! that exchange when it lists the pair; otherwise the first exchange that has it wins, USD first, then USDT and USDC.
//! Perpetuals carry a ".P" suffix (HYPERLIQUID:HYPEUSD.P, OKX:BTCUSDT.P), Hyperliquid's first. The lists come from the
//! exchanges' public APIs (chartizer-data); this is the routing and search over them, with no network.

use crate::symbols::{self, USD_LIKE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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

/// What each venue lists: venue → "BASE/QUOTE" (or "BASE/QUOTE.P" for a perpetual) → the venue's REST id. `hip3`: the index
/// and commodity names' perpetuals among Hyperliquid's (symbols.rs `note_hip3`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directory {
    pub markets: HashMap<Venue, HashMap<String, String>>,
    pub hip3: BTreeMap<String, bool>,
    /// When each venue's list was downloaded, and the venues that gave none when last asked.
    pub fetched: BTreeMap<Venue, f64>,
    pub down: BTreeSet<Venue>,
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

    /// Whether `v`'s market list has loaded, today's or an older one.
    pub fn lists(&self, v: Venue) -> bool {
        self.markets.get(&v).is_some_and(|m| !m.is_empty())
    }

    /// The venues that could have `raw`: a perpetual's own (Hyperliquid and OKX when it names none), for a spot pair the
    /// one it names while that one's list is missing, else all.
    pub fn candidates(&self, raw: &str) -> Vec<Venue> {
        let named = symbols::crypto_parts(raw).and_then(|p| Venue::from_code(&p.0));
        match named {
            Some(v) if symbols::is_perp(raw) || self.is_loaded() && !self.lists(v) => vec![v],
            None if symbols::is_perp(raw) => vec![Venue::Hyperliquid, Venue::Okx],
            _ => Venue::ALL.to_vec(),
        }
    }

    /// Those of `venues` that can't be said not to list a market: their list never came, or they gave none when last asked.
    pub fn unanswered(&self, venues: &[Venue]) -> Vec<Venue> {
        venues.iter().copied().filter(|v| !self.lists(*v) || self.down.contains(v)).collect()
    }

    /// Where to get a symbol: COINBASE:BTCUSD, KRAKEN:KASUSD, BINANCE:TRXUSDT, BTC-USD, OKX:BTCUSDT.P. Before the lists
    /// have loaded, everything goes to Coinbase (as the original Coinbase-only app).
    pub fn resolve(&self, raw: &str) -> Option<Pair> {
        let (exch, base, quote) = symbols::crypto_parts(raw)?;
        if symbols::is_perp(raw) {
            for v in self.candidates(raw) {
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
            if !self.lists(v) {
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
            let mm: HashMap<String, String> = m.as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.into()))).collect();
            d.markets.insert(venue, mm);
        }
        d
    }
}

/// The feed picked for each symbol (prefs.json "crypto.feeds": symbol → market symbol, upper case).
pub fn feed_for(feeds: &Value, symbol: &str) -> Option<String> {
    feeds.get(symbol.trim().to_uppercase()).and_then(Value::as_str).map(str::to_string)
}

/// prefs.json's text with a symbol's feed set (None: back to the default). Other keys are kept. Refused: another coin's
/// market (a menu still open from the symbol before).
pub fn set_feed_in_prefs(file: &str, symbol: &str, feed: Option<&str>) -> Result<String, String> {
    let feed = feed.map(|f| f.trim().to_uppercase()).filter(|f| !f.is_empty());
    let coin = |s: &str| symbols::crypto_parts(s).map(|p| p.1);
    if let Some(f) = feed.as_deref().filter(|f| coin(f).is_none() || coin(f) != coin(symbol)) {
        return Err(format!("{f} isn't a market of {}", symbols::display(symbol)));
    }
    Ok(crate::prefs::set_pick(file, "crypto.feeds", symbol, feed.as_deref()))
}
