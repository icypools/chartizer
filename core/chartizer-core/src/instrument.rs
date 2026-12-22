//! What a symbol is, whatever source it comes from (Instrument.swift). Chartizer's own symbols (AAPL, TSX:SHOP, ZC1!,
//! ZCZ6, EURUSD, COINBASE:BTCUSD, BINANCE:BTCUSDT.P, FRED:SOFR, AAPL261218C00200000) parse into an `Instrument` by
//! rules; each data source has a `SymbolTranslator` that turns an Instrument into that source's symbol and back.

use crate::futures::{self, FuturesInfo, Now, MONTH_LETTERS};
use crate::options::OptionRight;
use crate::symbols::{self, count, drop_first, drop_last, prefix, split, suffix, trim_ws};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssetClass {
    Equity,
    Index,
    Fx,
    Future,
    Option,
    Crypto,
    Rate,
    Econ,
}

impl AssetClass {
    pub const ALL: [AssetClass; 8] =
        [AssetClass::Equity, AssetClass::Index, AssetClass::Fx, AssetClass::Future, AssetClass::Option, AssetClass::Crypto, AssetClass::Rate, AssetClass::Econ];
    pub fn name(self) -> &'static str {
        match self {
            AssetClass::Equity => "equity",
            AssetClass::Index => "index",
            AssetClass::Fx => "fx",
            AssetClass::Future => "future",
            AssetClass::Option => "option",
            AssetClass::Crypto => "crypto",
            AssetClass::Rate => "rate",
            AssetClass::Econ => "econ",
        }
    }
    pub fn from_name(s: &str) -> Option<AssetClass> {
        Self::ALL.into_iter().find(|c| c.name() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Instrument {
    pub asset_class: AssetClass,
    /// Ticker, futures root, option underlying, crypto base asset, currency pair or series id.
    pub root: String,
    /// Exchange as Chartizer names it (NASDAQ, TSX, CME, CBOT, COINBASE…); None when not given.
    pub venue: Option<String>,
    /// Quote currency (crypto: USD, USDT…; FX: the second currency).
    pub currency: Option<String>,
    /// Futures: the Nth nearest contract, or a dated one.
    pub continuous: Option<i64>,
    pub contract_month: Option<i64>,
    pub contract_year: Option<i64>,
    /// Options (OCC): expiry as yyyy-MM-dd, right, strike.
    pub expiry: Option<String>,
    pub right: Option<OptionRight>,
    pub strike: Option<f64>,
    /// Crypto perpetual futures market.
    pub perp: bool,
}

/// Venues that need no prefix (US listings).
pub const HOME_VENUES: [&str; 7] = ["NASDAQ", "NYSE", "AMEX", "ARCA", "BATS", "CBOE", "US"];
pub const INDEX_SHORTCUTS: [&str; 11] = ["SPX", "NDX", "DJI", "VIX", "RUT", "IXIC", "DXY", "NIKKEI", "NI225", "KOSPI", "MOVE"];

fn is_home(v: &str) -> bool {
    HOME_VENUES.contains(&v)
}

/// Stablecoins quoted as USD.
fn usd_folded(c: Option<&str>) -> &str {
    match c {
        Some("USDT") | Some("USDC") => "USD",
        Some(c) => c,
        None => "USD",
    }
}

impl Instrument {
    pub fn new(asset_class: AssetClass, root: impl Into<String>) -> Instrument {
        Instrument {
            asset_class,
            root: root.into(),
            venue: None,
            currency: None,
            continuous: None,
            contract_month: None,
            contract_year: None,
            expiry: None,
            right: None,
            strike: None,
            perp: false,
        }
    }

    fn at(mut self, venue: Option<&str>) -> Instrument {
        self.venue = venue.map(String::from);
        self
    }

    /// The canonical Chartizer symbol for this instrument.
    pub fn symbol(&self) -> String {
        match self.asset_class {
            AssetClass::Future => {
                if let Some(n) = self.continuous {
                    return format!("{}{n}!", self.root);
                }
                if let (Some(m), Some(y)) = (self.contract_month, self.contract_year) {
                    return format!("{}{}{}", self.root, MONTH_LETTERS[m as usize - 1], y % 10);
                }
                format!("{}1!", self.root)
            }
            AssetClass::Option => occ_symbol(self, false).unwrap_or_else(|| self.root.clone()),
            AssetClass::Crypto => format!(
                "{}{}{}{}",
                self.venue.as_ref().map(|v| format!("{v}:")).unwrap_or_default(),
                self.root,
                self.currency.as_deref().unwrap_or("USD"),
                if self.perp { ".P" } else { "" }
            ),
            AssetClass::Fx => self.root.clone() + self.currency.as_deref().unwrap_or(""),
            AssetClass::Econ => format!("FRED:{}", self.root),
            AssetClass::Equity | AssetClass::Index | AssetClass::Rate => match &self.venue {
                Some(v) if !is_home(v) => format!("{v}:{}", self.root),
                _ => self.root.clone(),
            },
        }
    }

    /// Parses a Chartizer symbol. Formulas (AAPL/MSFT) aren't instruments: None.
    pub fn parse(raw: &str, now: Now) -> Option<Instrument> {
        let up = raw.to_uppercase();
        let u = trim_ws(&up);
        if u.is_empty() || u.chars().any(|c| "/*+ ()".contains(c)) {
            return None;
        }
        let parts = split(u, ':');
        let venue = if parts.len() > 1 { Some(parts[0]) } else { None };
        let body = parts.last().copied().unwrap_or("");

        if let Some(series) = symbols::fred_series(u) {
            return Some(Instrument::new(AssetClass::Econ, series).at(Some("FRED")));
        }
        if symbols::cnbc_symbol(u).is_some() {
            return Some(Instrument::new(AssetClass::Rate, body).at(venue));
        }
        if let Some((ex, base, quote)) = symbols::crypto_parts(u) {
            let mut i = Instrument::new(AssetClass::Crypto, base).at(if ex.is_empty() { None } else { Some(&ex) });
            i.currency = Some(quote);
            i.perp = symbols::is_perp(u);
            return Some(i);
        }
        if let Some(o) = occ_parse(body) {
            return Some(o);
        }
        if let Some(f) = FuturesInfo::of(u, now) {
            return Some(from_futures(&f, true));
        }
        // Market-cap series (CRYPTOCAP:TOTAL) are indices of the crypto market.
        if symbols::cap_series(u).is_some() {
            return Some(Instrument::new(AssetClass::Index, body).at(venue));
        }
        // Aliases of a continuous future or an index (GOLD, USOIL -> GC=F, CL=F; NAS100 -> ^NDX): what they chart.
        let y = symbols::yahoo(u, now);
        if y.ends_with("=F") {
            if let Some(f) = FuturesInfo::of(&(drop_last(&y, 2) + "1!"), now) {
                let mut i = Instrument::new(AssetClass::Future, f.root).at(Some(f.exchange));
                i.continuous = Some(1);
                return Some(i);
            }
        }
        if y.starts_with('^') && !body.starts_with('^') && !INDEX_SHORTCUTS.contains(&body) {
            return Some(Instrument::new(AssetClass::Index, drop_first(&y, 1)).at(venue));
        }
        if count(body) == 6
            && symbols::is_currency(&prefix(body, 3))
            && symbols::is_currency(&suffix(body, 3))
            && venue.map_or(true, |v| ["FX", "OANDA", "FX_IDC", "FOREXCOM"].contains(&v))
        {
            let mut i = Instrument::new(AssetClass::Fx, prefix(body, 3));
            i.currency = Some(suffix(body, 3));
            return Some(i);
        }
        if body.starts_with('^') || INDEX_SHORTCUTS.contains(&body) {
            let root = if body.starts_with('^') { drop_first(body, 1) } else { body.to_string() };
            return Some(Instrument::new(AssetClass::Index, root).at(venue));
        }
        Some(Instrument::new(AssetClass::Equity, body).at(venue))
    }
}

/// A future from its decoded symbol: dated, or the Nth nearest (the front month when `continuous` and no N given).
fn from_futures(f: &FuturesInfo, continuous: bool) -> Instrument {
    let mut i = Instrument::new(AssetClass::Future, f.root.clone()).at(Some(f.exchange));
    if let Some((m, y)) = f.contract {
        i.contract_month = Some(m);
        i.contract_year = Some(y);
    } else if continuous {
        i.continuous = Some(f.nth.unwrap_or(1));
    }
    i
}

// MARK: - OCC option symbols

/// The OCC option symbol: underlying (up to 6, space-padded in the 21-character form), yymmdd, C/P, strike × 1000 in 8
/// digits. AAPL261218C00200000 = AAPL Dec 18 2026 200 call.
pub fn occ_parse(s0: &str) -> Option<Instrument> {
    let s = s0.replace(' ', "").to_uppercase();
    let c: Vec<char> = s.chars().collect();
    let n = c.len();
    if !(16..=21).contains(&n) {
        return None;
    }
    let strike: String = c[n - 8..].iter().collect();
    let right = c[n - 9];
    let date = &c[n - 15..n - 9];
    let under: String = c[..n - 15].iter().collect();
    if under.is_empty() || !under.chars().all(|x| x.is_alphabetic() || x == '.') {
        return None;
    }
    let k = strike.parse::<i64>().ok()?;
    if !date.iter().all(|x| x.is_numeric()) {
        return None;
    }
    let r = match right {
        'C' => OptionRight::Call,
        'P' => OptionRight::Put,
        _ => return None,
    };
    let d = |a: usize, b: usize| date[a..b].iter().collect::<String>();
    let mut i = Instrument::new(AssetClass::Option, under);
    i.expiry = Some(format!("20{}-{}-{}", d(0, 2), d(2, 4), d(4, 6)));
    i.right = Some(r);
    i.strike = Some(k as f64 / 1000.0);
    Some(i)
}

/// The OCC symbol of an option; `padded`: the underlying space-padded to 6 (the 21-character form).
pub fn occ_symbol(i: &Instrument, padded: bool) -> Option<String> {
    if i.asset_class != AssetClass::Option {
        return None;
    }
    let (e, r, k) = (i.expiry.as_ref()?, i.right?, i.strike?);
    let ymd = drop_first(&e.replace('-', ""), 2);
    let under = if padded {
        let mut u = prefix(&i.root, 6);
        u.extend(std::iter::repeat(' ').take(6 - count(&u)));
        u
    } else {
        i.root.clone()
    };
    // %08d reads a 32-bit int.
    Some(format!("{under}{ymd}{}{:08}", r.code(), (k * 1000.0).round() as i64 as i32))
}

// MARK: - Swift number text

/// Swift's `String(x)` / `description` for a Double: shortest digits that round-trip, ".0" on whole numbers,
/// exponent form ("1e-05", "1e+16") below 1e-4 and above 2^53.
pub fn swift_description(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x == 0.0 {
        return format!("{sign}0.0");
    }
    // Rust's {:e} gives the same shortest digits: "1.2345e-7".
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let a = x.abs();
    if a < 1e-4 || a > 9007199254740992.0 {
        let rest = &digits[1..];
        let m = if rest.is_empty() { digits[..1].to_string() } else { format!("{}.{rest}", &digits[..1]) };
        return format!("{sign}{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let s = if exp < 0 {
        format!("0.{}{digits}", "0".repeat((-exp - 1) as usize))
    } else {
        let int_len = exp as usize + 1;
        if digits.len() <= int_len {
            format!("{digits}{}.0", "0".repeat(int_len - digits.len()))
        } else {
            format!("{}.{}", &digits[..int_len], &digits[int_len..])
        }
    };
    format!("{sign}{s}")
}

// MARK: - Translators

/// A data source's symbols, both ways, by rules. None: the source doesn't carry it (or a lookup is needed: see
/// `needs_lookup`).
pub trait SymbolTranslator {
    fn provider(&self) -> &'static str;
    fn symbol(&self, i: &Instrument, now: Now) -> Option<String>;
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument>;
    /// True when the source identifies this instrument by an id only its own lookup API gives (IBKR conids).
    fn needs_lookup(&self, _i: &Instrument) -> bool {
        false
    }
}

/// Futures contract code with an N-digit year: ES + Z + 26.
fn futures_code(i: &Instrument, year_digits: usize) -> Option<String> {
    let (m, y) = (i.contract_month?, i.contract_year?);
    let yy = if year_digits == 1 { y % 10 } else { y % 100 };
    Some(format!("{}{}{:0w$}", i.root, MONTH_LETTERS[m as usize - 1], yy, w = year_digits))
}

/// A dated futures code (ESZ26, ESZ6).
fn parse_futures(s: &str, now: Now) -> Option<Instrument> {
    let f = FuturesInfo::of(s, now)?;
    f.contract?;
    Some(from_futures(&f, false))
}

/// Yahoo Finance: suffix per exchange, =F / =X, ^ indices; dated futures ROOT+M+YY.SUFFIX.
pub struct YahooTranslator;

impl SymbolTranslator for YahooTranslator {
    fn provider(&self) -> &'static str {
        "Yahoo"
    }
    fn symbol(&self, i: &Instrument, now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Econ | AssetClass::Rate => None,
            AssetClass::Crypto => Some(format!("{}-{}", i.root, usd_folded(i.currency.as_deref()))),
            AssetClass::Option => occ_symbol(i, false),
            _ => Some(symbols::yahoo(&i.symbol(), now)),
        }
    }
    fn instrument(&self, s0: &str, now: Now) -> Option<Instrument> {
        let s = s0.to_uppercase();
        if s.ends_with("=X") {
            return Instrument::parse(&drop_last(&s, 2), now);
        }
        if s.ends_with("=F") {
            return Instrument::parse(&(drop_last(&s, 2) + "1!"), now);
        }
        if let Some(o) = occ_parse(&s) {
            return Some(o);
        }
        if let Some(dot) = s.rfind('.') {
            let (base, sfx) = (&s[..dot], &s[dot + 1..]);
            if let Some(f) = parse_futures(base, now) {
                if ["CBT", "CME", "NYM", "CMX", "NYB", "MGE"].contains(&sfx) {
                    return Some(f);
                }
            }
            let venue = match sfx {
                "TO" => Some("TSX"),
                "L" => Some("LSE"),
                "HK" => Some("HKEX"),
                "SS" => Some("SSE"),
                "SZ" => Some("SZSE"),
                "KS" => Some("KRX"),
                "T" => Some("TSE"),
                "PA" => Some("EURONEXT"),
                "MI" => Some("MIL"),
                "DE" => Some("XETR"),
                _ => None,
            };
            if let Some(v) = venue {
                let root = match v {
                    "HKEX" => base.trim_start_matches('0').to_string(),
                    "TSX" => base.replace('-', "."),
                    _ => base.to_string(),
                };
                return Some(Instrument::new(AssetClass::Equity, root).at(Some(v)));
            }
        }
        let reverse = match s.as_str() {
            "^GSPC" => Some("SPX"),
            "^NDX" => Some("NDX"),
            "^DJI" => Some("DJI"),
            "^VIX" => Some("VIX"),
            "^RUT" => Some("RUT"),
            "^IXIC" => Some("IXIC"),
            "DX-Y.NYB" => Some("DXY"),
            _ => None,
        };
        if let Some(r) = reverse {
            return Some(Instrument::new(AssetClass::Index, r));
        }
        if s.starts_with('^') {
            return Some(Instrument::new(AssetClass::Index, drop_first(&s, 1)));
        }
        if s.contains('-') {
            if let Some(c) = Instrument::parse(&s, now) {
                if c.asset_class == AssetClass::Crypto {
                    return Some(c);
                }
            }
        }
        Some(Instrument::new(AssetClass::Equity, s.replace('-', ".")))
    }
}

/// Charles Schwab: equities as listed, indices "$SPX", futures "/ESZ26" ("/ES" for the front month), options OCC with
/// the underlying padded to 6.
pub struct SchwabTranslator;

impl SymbolTranslator for SchwabTranslator {
    fn provider(&self) -> &'static str {
        "Schwab"
    }
    fn symbol(&self, i: &Instrument, _now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Equity => is_home(i.venue.as_deref().unwrap_or("US")).then(|| i.root.clone()),
            AssetClass::Index => Some(format!("${}", i.root)),
            AssetClass::Future => {
                if i.continuous == Some(1) {
                    return Some(format!("/{}", i.root));
                }
                futures_code(i, 2).map(|c| format!("/{c}"))
            }
            AssetClass::Option => occ_symbol(i, true),
            _ => None,
        }
    }
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument> {
        if s.starts_with('$') {
            return Some(Instrument::new(AssetClass::Index, drop_first(s, 1)));
        }
        if s.starts_with('/') {
            let b = drop_first(s, 1);
            return parse_futures(&b, now).or_else(|| {
                futures::root(&b).map(|(_, ex)| {
                    let mut i = Instrument::new(AssetClass::Future, b.clone()).at(Some(ex));
                    i.continuous = Some(1);
                    i
                })
            });
        }
        if let Some(o) = occ_parse(s) {
            return Some(o);
        }
        Some(Instrument::parse(s, now).unwrap_or_else(|| Instrument::new(AssetClass::Equity, s)))
    }
}

/// tastytrade: equities with "/" for share classes (BRK/B), futures "/ESZ6" (1-digit year), options OCC padded to 6.
pub struct TastytradeTranslator;

impl SymbolTranslator for TastytradeTranslator {
    fn provider(&self) -> &'static str {
        "tastytrade"
    }
    fn symbol(&self, i: &Instrument, _now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Equity => is_home(i.venue.as_deref().unwrap_or("US")).then(|| i.root.replace('.', "/")),
            AssetClass::Future => futures_code(i, 1).map(|c| format!("/{c}")),
            AssetClass::Option => occ_symbol(i, true),
            AssetClass::Crypto => (!i.perp).then(|| format!("{}/{}", i.root, usd_folded(i.currency.as_deref()))),
            _ => None,
        }
    }
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument> {
        if s.starts_with('/') {
            return parse_futures(&drop_first(s, 1), now);
        }
        if let Some(o) = occ_parse(s) {
            return Some(o);
        }
        if let Some(slash) = s.find('/') {
            if count(&s[slash..]) == 4 {
                let mut i = Instrument::new(AssetClass::Crypto, &s[..slash]);
                i.currency = Some(s[slash + 1..].to_string());
                return Some(i);
            }
        }
        Some(Instrument::new(AssetClass::Equity, s.replace('/', ".")))
    }
}

/// Tradier: US equities and indices as listed, options OCC without padding.
pub struct TradierTranslator;

impl SymbolTranslator for TradierTranslator {
    fn provider(&self) -> &'static str {
        "Tradier"
    }
    fn symbol(&self, i: &Instrument, _now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Equity | AssetClass::Index => is_home(i.venue.as_deref().unwrap_or("US")).then(|| i.root.clone()),
            AssetClass::Option => occ_symbol(i, false),
            _ => None,
        }
    }
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument> {
        occ_parse(s).or_else(|| Some(Instrument::parse(s, now).unwrap_or_else(|| Instrument::new(AssetClass::Equity, s))))
    }
}

/// E*TRADE: US equities as listed; options quoted as "AAPL:2026:12:18:CALL:200".
pub struct ETradeTranslator;

impl ETradeTranslator {
    /// "200", "202.5".
    pub fn strike(k: f64) -> String {
        if k == k.round() { (k as i64).to_string() } else { swift_description(k) }
    }
}

impl SymbolTranslator for ETradeTranslator {
    fn provider(&self) -> &'static str {
        "E*TRADE"
    }
    fn symbol(&self, i: &Instrument, _now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Equity | AssetClass::Index => is_home(i.venue.as_deref().unwrap_or("US")).then(|| i.root.clone()),
            AssetClass::Option => {
                let (e, r, k) = (i.expiry.as_ref()?, i.right?, i.strike?);
                let ymd = split(e, '-').join(":");
                Some(format!("{}:{ymd}:{}:{}", i.root, if r == OptionRight::Call { "CALL" } else { "PUT" }, Self::strike(k)))
            }
            _ => None,
        }
    }
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument> {
        let p = split(s, ':');
        if p.len() == 6 {
            if let Ok(k) = p[5].parse::<f64>() {
                let mut i = Instrument::new(AssetClass::Option, p[0]);
                i.expiry = Some(format!("{}-{}-{}", p[1], p[2], p[3]));
                i.right = Some(if p[4] == "CALL" { OptionRight::Call } else { OptionRight::Put });
                i.strike = Some(k);
                return Some(i);
            }
        }
        Some(Instrument::parse(s, now).unwrap_or_else(|| Instrument::new(AssetClass::Equity, s)))
    }
}

/// Alpaca: US equities with "." for share classes, crypto as "BTC/USD", options OCC without padding.
pub struct AlpacaTranslator;

impl SymbolTranslator for AlpacaTranslator {
    fn provider(&self) -> &'static str {
        "Alpaca"
    }
    fn symbol(&self, i: &Instrument, _now: Now) -> Option<String> {
        match i.asset_class {
            AssetClass::Equity => is_home(i.venue.as_deref().unwrap_or("US")).then(|| i.root.clone()),
            AssetClass::Option => occ_symbol(i, false),
            AssetClass::Crypto => (!i.perp).then(|| format!("{}/{}", i.root, i.currency.as_deref().unwrap_or("USD"))),
            _ => None,
        }
    }
    fn instrument(&self, s: &str, now: Now) -> Option<Instrument> {
        if let Some(o) = occ_parse(s) {
            return Some(o);
        }
        if let Some(slash) = s.find('/') {
            let mut i = Instrument::new(AssetClass::Crypto, &s[..slash]);
            i.currency = Some(s[slash + 1..].to_string());
            return Some(i);
        }
        Some(Instrument::parse(s, now).unwrap_or_else(|| Instrument::new(AssetClass::Equity, s)))
    }
}

/// Interactive Brokers: every contract is a numeric conid, which only IBKR's contract search gives. The rules give the
/// search key.
pub struct IbkrTranslator;

impl IbkrTranslator {
    /// Search parameters for /iserver/secdef/search and /trsrv/futures.
    pub fn search_key(&self, i: &Instrument) -> Option<BTreeMap<&'static str, String>> {
        let mut k = BTreeMap::new();
        match i.asset_class {
            AssetClass::Equity => {
                k.insert("symbol", i.root.replace('.', " "));
                k.insert("secType", "STK".into());
            }
            AssetClass::Index => {
                k.insert("symbol", i.root.clone());
                k.insert("secType", "IND".into());
            }
            AssetClass::Future => {
                k.insert("symbol", i.root.clone());
                k.insert("secType", "FUT".into());
                k.insert("exchange", i.venue.clone().unwrap_or_default());
                if let (Some(m), Some(y)) = (i.contract_month, i.contract_year) {
                    k.insert("month", mon_yy(m, y));
                }
            }
            AssetClass::Option => {
                let (e, r, s) = (i.expiry.as_ref()?, i.right?, i.strike?);
                k.insert("symbol", i.root.clone());
                k.insert("secType", "OPT".into());
                k.insert("month", prefix(e, 7));
                k.insert("right", r.code().into());
                k.insert("strike", swift_description(s));
            }
            AssetClass::Fx => {
                k.insert("symbol", i.root.clone());
                k.insert("secType", "CASH".into());
                k.insert("currency", i.currency.clone().unwrap_or_else(|| "USD".into()));
            }
            _ => return None,
        }
        Some(k)
    }
}

/// IBKR month keys: "DEC26".
fn mon_yy(m: i64, y: i64) -> String {
    const MONS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    format!("{}{:02}", MONS[m as usize - 1], y % 100)
}

impl SymbolTranslator for IbkrTranslator {
    fn provider(&self) -> &'static str {
        "IBKR"
    }
    fn symbol(&self, _i: &Instrument, _now: Now) -> Option<String> {
        None
    }
    fn instrument(&self, _s: &str, _now: Now) -> Option<Instrument> {
        None
    }
    fn needs_lookup(&self, i: &Instrument) -> bool {
        matches!(i.asset_class, AssetClass::Equity | AssetClass::Index | AssetClass::Future | AssetClass::Option | AssetClass::Fx)
    }
}

/// Every translator, in the app's order.
pub fn translators() -> Vec<Box<dyn SymbolTranslator>> {
    vec![
        Box::new(YahooTranslator),
        Box::new(SchwabTranslator),
        Box::new(ETradeTranslator),
        Box::new(TradierTranslator),
        Box::new(AlpacaTranslator),
        Box::new(TastytradeTranslator),
        Box::new(IbkrTranslator),
    ]
}

