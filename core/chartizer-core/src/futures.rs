//! Futures symbols: the table of roots with their names and exchanges, contract codes (ZC1!, ZCZ6, ZCZ26, ZC=F), each
//! root's listed contracts as its source names them (`note_contracts`: which one the front month is, which ones trade),
//! the Yahoo ticker of the Nth nearest contract, contract multipliers, and the curve with its shape. The clock is passed
//! in as `Now`.

use crate::lock;
use crate::symbols::{self, count, drop_first, drop_last, prefix, split, trim_ws};
use crate::timezones::{at, utc, MONTHS};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// The clock and the device's zone, passed in.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// Seconds since 1970.
    pub t: f64,
    pub tz: Tz,
}

impl Now {
    pub fn new(t: f64, tz: Tz) -> Now {
        Now { t, tz }
    }
    /// The current year in the zone.
    pub fn year(self) -> i64 {
        at(self.t, self.tz).year() as i64
    }
}

pub const MONTH_LETTERS: [char; 12] = ['F', 'G', 'H', 'J', 'K', 'M', 'N', 'Q', 'U', 'V', 'X', 'Z'];

/// A dated contract's code, its year in one digit or two: ESZ6, ESZ26.
pub fn code(root: &str, (month, year): (i64, i64), digits: usize) -> String {
    format!("{root}{}{:0digits$}", MONTH_LETTERS[month as usize - 1], if digits == 1 { year % 10 } else { year % 100 })
}

fn month_code(c: char) -> Option<i64> {
    MONTH_LETTERS.iter().position(|x| *x == c).map(|i| i as i64 + 1)
}

/// Futures roots: (root, name, exchange).
pub const ROOTS: &[(&str, &str, &str)] = &[
    // Equity indices
    ("ES", "E-mini S&P 500", "CME"), ("MES", "Micro E-mini S&P 500", "CME"), ("NQ", "E-mini Nasdaq-100", "CME"),
    ("MNQ", "Micro E-mini Nasdaq-100", "CME"), ("YM", "E-mini Dow", "CBOT"), ("MYM", "Micro E-mini Dow", "CBOT"),
    ("RTY", "E-mini Russell 2000", "CME"), ("M2K", "Micro E-mini Russell 2000", "CME"), ("EMD", "E-mini S&P MidCap 400", "CME"),
    ("NKD", "Nikkei 225 (USD)", "CME"), ("NIY", "Nikkei 225 (Yen)", "CME"),
    ("FDAX", "DAX", "Eurex"), ("FDXM", "Mini-DAX", "Eurex"), ("FESX", "Euro Stoxx 50", "Eurex"), ("FSMI", "SMI", "Eurex"),
    // Rates
    ("ZT", "2-Year T-Note", "CBOT"), ("Z3N", "3-Year T-Note", "CBOT"), ("ZF", "5-Year T-Note", "CBOT"), ("ZN", "10-Year T-Note", "CBOT"),
    ("TN", "Ultra 10-Year T-Note", "CBOT"), ("ZB", "30-Year T-Bond", "CBOT"), ("UB", "Ultra T-Bond", "CBOT"),
    ("ZQ", "30-Day Fed Funds", "CBOT"), ("SR3", "3-Month SOFR", "CME"), ("SR1", "1-Month SOFR", "CME"), ("GE", "Eurodollar", "CME"),
    ("FGBL", "Euro-Bund", "Eurex"), ("FGBM", "Euro-Bobl", "Eurex"), ("FGBS", "Euro-Schatz", "Eurex"), ("FGBX", "Euro-Buxl", "Eurex"),
    ("FOAT", "Euro-OAT", "Eurex"), ("FBTP", "Euro-BTP", "Eurex"),
    // Currencies
    ("6E", "Euro FX", "CME"), ("M6E", "Micro EUR/USD", "CME"), ("6J", "Japanese Yen", "CME"), ("6B", "British Pound", "CME"),
    ("M6B", "Micro GBP/USD", "CME"), ("6A", "Australian Dollar", "CME"), ("M6A", "Micro AUD/USD", "CME"), ("6C", "Canadian Dollar", "CME"),
    ("6S", "Swiss Franc", "CME"), ("6N", "New Zealand Dollar", "CME"), ("6M", "Mexican Peso", "CME"), ("6L", "Brazilian Real", "CME"),
    ("DX", "US Dollar Index", "ICE US"),
    // Energy
    ("CL", "WTI Crude Oil", "NYMEX"), ("MCL", "Micro WTI Crude Oil", "NYMEX"), ("QM", "E-mini Crude Oil", "NYMEX"),
    ("BZ", "Brent Crude Oil", "NYMEX"), ("NG", "Natural Gas", "NYMEX"), ("QG", "E-mini Natural Gas", "NYMEX"),
    ("RB", "RBOB Gasoline", "NYMEX"), ("HO", "Heating Oil (ULSD)", "NYMEX"),
    // Metals
    ("GC", "Gold", "COMEX"), ("MGC", "Micro Gold", "COMEX"), ("SI", "Silver", "COMEX"), ("SIL", "Micro Silver", "COMEX"),
    ("HG", "Copper", "COMEX"), ("MHG", "Micro Copper", "COMEX"), ("ALI", "Aluminum", "COMEX"),
    ("PL", "Platinum", "NYMEX"), ("PA", "Palladium", "NYMEX"),
    // Grains and oilseeds
    ("ZC", "Corn", "CBOT"), ("XC", "Mini Corn", "CBOT"), ("ZW", "Chicago Wheat", "CBOT"), ("XW", "Mini Wheat", "CBOT"),
    ("KE", "KC HRW Wheat", "CBOT"), ("MWE", "Spring Wheat", "MGEX"), ("ZS", "Soybeans", "CBOT"), ("XK", "Mini Soybeans", "CBOT"),
    ("ZM", "Soybean Meal", "CBOT"), ("ZL", "Soybean Oil", "CBOT"), ("ZO", "Oats", "CBOT"), ("ZR", "Rough Rice", "CBOT"),
    // Livestock and dairy
    ("LE", "Live Cattle", "CME"), ("GF", "Feeder Cattle", "CME"), ("HE", "Lean Hogs", "CME"), ("DC", "Class III Milk", "CME"),
    ("LBR", "Lumber", "CME"), ("LBS", "Lumber", "CME"),
    // Softs
    ("KC", "Coffee", "ICE US"), ("CC", "Cocoa", "ICE US"), ("SB", "Sugar No. 11", "ICE US"), ("CT", "Cotton", "ICE US"),
    ("OJ", "Orange Juice", "ICE US"),
    // Volatility and crypto
    ("VX", "VIX Futures", "Cboe CFE"), ("VXM", "Mini VIX Futures", "Cboe CFE"),
    ("BTC", "Bitcoin (CME)", "CME"), ("MBT", "Micro Bitcoin", "CME"), ("ETH", "Ether (CME)", "CME"), ("MET", "Micro Ether", "CME"),
];

/// Name and exchange of a futures root.
pub fn root(r: &str) -> Option<(&'static str, &'static str)> {
    ROOTS.iter().find(|x| x.0 == r).map(|x| (x.1, x.2))
}

/// A futures symbol decoded: the Nth nearest contract or a dated one.
#[derive(Clone, Debug, PartialEq)]
pub struct FuturesInfo {
    pub root: String,
    /// "Corn".
    pub name: &'static str,
    /// "CBOT".
    pub exchange: &'static str,
    /// "2nd month", "Dec 2026"; None for the front month (N = 1).
    pub month: Option<String>,
    /// Continuous: 1 for ZC1!, 2 for ZC2!.
    pub nth: Option<i64>,
    /// Dated: ZCZ6 -> (12, 2026).
    pub contract: Option<(i64, i64)>,
}

impl FuturesInfo {
    /// "Corn · Dec 2026", or just "Corn" for the front month.
    pub fn label(&self) -> String {
        match &self.month {
            Some(m) => format!("{} · {m}", self.name),
            None => self.name.to_string(),
        }
    }

    /// ZC1!, ZC2!, ZCZ6, ZCZ26, ZCZ2026, ZC=F, ZCZ26.CBT, CBOT:ZC1!. A one-digit year is read against `now`'s year.
    pub fn of(raw: &str, now: Now) -> Option<FuturesInfo> {
        let up = raw.to_uppercase();
        let mut s = trim_ws(&up).to_string();
        if let Some(c) = s.rfind(':') {
            s = s[c + 1..].to_string();
        }
        if let Some(d) = s.find('.') {
            s = s[..d].to_string();
        }
        if s.ends_with("=F") {
            s = drop_last(&s, 2) + "1!";
        }
        // Longest root first, so MES isn't read as ES and M6E not as 6E.
        for len in (1..=count(&s).min(4)).rev() {
            let r = prefix(&s, len);
            let Some((name, ex)) = root(&r) else { continue };
            let rest = drop_first(&s, len);
            // A bare root (CL, GE, ZS…) is a stock ticker, not a future: a contract needs N! or a month and year.
            if rest.ends_with('!') {
                if let Ok(n) = drop_last(&rest, 1).parse::<i64>() {
                    if n >= 1 {
                        let month = if n == 1 { None } else { Some(format!("{} month", ordinal(n))) };
                        return Some(FuturesInfo { root: r, name, exchange: ex, month, nth: Some(n), contract: None });
                    }
                }
            }
            let digits = count(&rest) as i64 - 1;
            if let Some(m) = rest.chars().next().and_then(month_code) {
                if let Ok(yy) = drop_first(&rest, 1).parse::<i64>() {
                    if (1..=4).contains(&digits) {
                        let year = full_year(yy, digits, now);
                        let month = Some(format!("{} {year}", &MONTHS[m as usize - 1][..3]));
                        return Some(FuturesInfo { root: r, name, exchange: ex, month, nth: None, contract: Some((m, year)) });
                    }
                }
            }
        }
        None
    }
}

fn ordinal(n: i64) -> String {
    let suffix = if (11..=13).contains(&(n % 100)) {
        "th"
    } else {
        match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

/// One digit: the year of this decade or the next that is closest ahead (Z6 in 2026 is 2026, Z5 is 2035).
fn full_year(y: i64, digits: i64, now: Now) -> i64 {
    let n = now.year();
    match digits {
        4 => y,
        2 => 2000 + y,
        _ => {
            let base = n - n % 10 + y;
            if base < n - 1 { base + 10 } else { base }
        }
    }
}

/// Yahoo's suffix for dated contracts of each exchange (ZCZ26.CBT); None for one Yahoo doesn't carry.
pub fn yahoo_suffix(exchange: &str) -> Option<&'static str> {
    Some(match exchange {
        "CBOT" => "CBT",
        "CME" => "CME",
        "NYMEX" => "NYM",
        "COMEX" => "CMX",
        "ICE US" => "NYB",
        "MGEX" => "MGE",
        _ => return None,
    })
}

/// A micro or mini contract's full-size root (MES → ES); any other root as it is.
pub fn full_size(r: &str) -> &str {
    match r {
        "MES" => "ES",
        "MNQ" => "NQ",
        "M2K" => "RTY",
        "MYM" => "YM",
        "MCL" | "QM" => "CL",
        "QG" => "NG",
        "MGC" => "GC",
        "SIL" => "SI",
        "MHG" => "HG",
        "M6E" => "6E",
        "M6B" => "6B",
        "M6A" => "6A",
        "XC" => "ZC",
        "XW" => "ZW",
        "XK" => "ZS",
        "FDXM" => "FDAX",
        "VXM" => "VX",
        "MBT" => "BTC",
        "MET" => "ETH",
        _ => r,
    }
}

/// The Yahoo ticker of a dated contract (ZCZ6 -> ZCZ26.CBT) or of the Nth nearest contract (CL2! -> CLG27.NYM); None
/// for front months (Yahoo's ZC=F), for exchanges Yahoo doesn't carry and while the root's contracts aren't known.
pub fn yahoo_contract(raw: &str, now: Now) -> Option<String> {
    let f = FuturesInfo::of(raw, now)?;
    let sfx = yahoo_suffix(f.exchange)?;
    let month = match f.contract {
        Some(m) => m,
        None => *contracts(&f.root)?.traded().get(usize::try_from(f.nth?).ok().filter(|n| *n > 1)? - 1)?,
    };
    Some(format!("{}.{sfx}", code(&f.root, month, 2)))
}

/// The root whose contracts must be known before `raw` can be charted: one counted from the front past the first (CL2!).
pub fn counted_root(raw: &str, now: Now) -> Option<&'static str> {
    let f = FuturesInfo::of(raw, now).filter(|f| f.nth.is_some_and(|n| n > 1))?;
    listed_root(&f.root)
}

/// The root of a future whose contracts Yahoo lists: a contract (CL1!, CLZ26, CL=F) or a commodity's other name (USOIL).
pub fn root_of(raw: &str, now: Now) -> Option<&'static str> {
    listed_root(&info_of(raw, now)?.root)
}

fn listed_root(r: &str) -> Option<&'static str> {
    ROOTS.iter().find(|x| x.0 == r && yahoo_suffix(x.2).is_some()).map(|x| x.0)
}

/// `FuturesInfo::of`, a commodity's other name (USOIL, SILVER) as its front month.
fn info_of(raw: &str, now: Now) -> Option<FuturesInfo> {
    FuturesInfo::of(raw, now).or_else(|| {
        let u = raw.trim().to_uppercase();
        let root = symbols::yahoo_alias(u.rsplit(':').next().unwrap_or(""))?.strip_suffix("=F")?;
        FuturesInfo::of(&format!("{root}1!"), now)
    })
}

fn utc_ymd(t: f64) -> (i64, i64, i64) {
    let d = utc(t);
    (d.year() as i64, d.month() as i64, d.day() as i64)
}

// MARK: - Listed contracts

/// A contract as its source lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// (month, year)
    pub month: (i64, i64),
    pub open_interest: f64,
    /// When it last traded, seconds since 1970.
    pub traded: f64,
}

/// A root's contracts, nearest first, from the one its front month (CL1!, Yahoo's CL=F) charts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contracts(pub Vec<Listed>);

impl Contracts {
    /// A month counts when it trades: not one that few hold (under a twentieth of the most held of the three after it:
    /// gold's March beside April and June), nor one whose last trade is ten days older than the newest here.
    const HELD: f64 = 0.05;
    const QUIET: f64 = 10.0 * 86_400.0;

    /// The months that trade, the front one first: what "next month" and the curve count through.
    pub fn traded(&self) -> Vec<(i64, i64)> {
        let newest = self.0.iter().map(|c| c.traded).fold(0.0, f64::max);
        let held = |i: usize| self.0.iter().skip(i + 1).take(3).map(|c| c.open_interest).fold(0.0, f64::max) * Self::HELD;
        self.0.iter().enumerate().filter(|(i, c)| *i == 0 || (c.open_interest >= held(*i) && newest - c.traded <= Self::QUIET)).map(|(_, c)| c.month).collect()
    }

    /// Two years of months from the next one on, for the demo and offline pictures.
    pub fn made_up(now: f64) -> Contracts {
        let (y, m, _) = utc_ymd(now);
        Contracts((m..m + 24).map(|k| Listed { month: (k % 12 + 1, y + k / 12), open_interest: 1.0, traded: now }).collect())
    }

    /// `[["G27", open interest, last trade], …]`, for the cache.
    pub fn to_json(&self) -> Value {
        self.0.iter().map(|c| json!([code("", c.month, 2), c.open_interest, c.traded])).collect()
    }

    pub fn from_json(v: &Value) -> Option<Contracts> {
        let one = |c: &Value| Some(Listed { month: month_year(c[0].as_str()?)?, open_interest: c[1].as_f64()?, traded: c[2].as_f64()? });
        v.as_array()?.iter().map(one).collect::<Option<_>>().map(Contracts)
    }
}

/// A contract code's month and year: "G27" → (2, 2027).
pub fn month_year(code: &str) -> Option<(i64, i64)> {
    Some((month_code(code.chars().next()?)?, 2000 + code.get(1..).filter(|y| y.len() == 2)?.parse::<i64>().ok()?))
}

static CONTRACTS: LazyLock<Mutex<HashMap<String, Arc<Contracts>>>> = LazyLock::new(Default::default);

/// Remembers a root's contracts as its source lists them.
pub fn note_contracts(root: &str, c: Contracts) {
    lock(&CONTRACTS).insert(root.to_string(), Arc::new(c));
}

/// Made-up contracts for every root (the demo).
pub fn note_made_up(now: f64) {
    ROOTS.iter().for_each(|r| note_contracts(r.0, Contracts::made_up(now)));
}

/// A root's contracts; None while they aren't known.
pub fn contracts(root: &str) -> Option<Arc<Contracts>> {
    lock(&CONTRACTS).get(root).cloned()
}

/// Contract multiplier of a future (dollars per point of its quoted price); 1 when unknown.
pub fn multiplier(s: &str, now: Now) -> f64 {
    let Some(f) = FuturesInfo::of(s, now) else { return 1.0 };
    match f.root.as_str() {
        "ES" => 50.0, "MES" => 5.0, "NQ" => 20.0, "MNQ" => 2.0, "YM" => 5.0, "MYM" => 0.5, "RTY" => 50.0, "M2K" => 5.0, "EMD" => 100.0,
        "NKD" => 5.0, "CL" => 1000.0, "MCL" => 100.0, "QM" => 500.0, "BZ" => 1000.0, "NG" => 10000.0, "QG" => 2500.0, "RB" => 42000.0,
        "HO" => 42000.0, "GC" => 100.0, "MGC" => 10.0, "SI" => 5000.0, "SIL" => 1000.0, "HG" => 25000.0, "MHG" => 2500.0, "PL" => 50.0,
        "PA" => 100.0, "ZC" => 50.0, "ZW" => 50.0, "ZS" => 50.0, "KE" => 50.0, "ZM" => 100.0, "ZL" => 600.0, "ZO" => 50.0,
        "ZT" => 2000.0, "ZF" => 1000.0, "ZN" => 1000.0, "TN" => 1000.0, "ZB" => 1000.0, "UB" => 1000.0, "SR3" => 2500.0, "ZQ" => 4167.0,
        "6E" => 125000.0, "6J" => 12_500_000.0, "6B" => 62500.0, "6A" => 100000.0, "6C" => 100000.0, "6S" => 125000.0,
        "LE" => 400.0, "GF" => 500.0, "HE" => 400.0, "KC" => 375.0, "CC" => 10.0, "SB" => 1120.0, "CT" => 500.0, "OJ" => 150.0,
        "VX" => 1000.0, "BTC" => 5.0, "MBT" => 0.1, "ETH" => 50.0, "MET" => 0.1,
        _ => 1.0,
    }
}

// MARK: - Curves

/// A future with a curve: its contracts are Yahoo's (CLF27.NYM).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveSpec {
    pub root: &'static str,
    /// Yahoo's suffix: NYM, CMX, CBT, CME, NYB.
    pub exchange: &'static str,
    pub name: &'static str,
}

impl CurveSpec {
    /// How many contracts a curve shows at most.
    pub const MOST: usize = 24;

    /// The curve a symbol charts: a future's (CL1!, CL2!, CLZ26), a commodity's or spot name's (USOIL, XAUUSD), an index's or
    /// currency pair's of the same name (SPX, EURUSD). None when its source lists no contracts.
    pub fn of(raw: &str, now: Now) -> Option<CurveSpec> {
        let up = raw.to_uppercase();
        let alias = match split(&up, ':').last().copied().unwrap_or("") {
            "BRENT" => Some("BZ"),
            "NATGAS" | "NGAS" => Some("NG"),
            "XAUUSD" => Some("GC"),
            "XAGUSD" => Some("SI"),
            "XPTUSD" => Some("PL"),
            "XPDUSD" => Some("PA"),
            "SPX" => Some("ES"),
            "NDX" => Some("NQ"),
            "EURUSD" => Some("6E"),
            _ => None,
        };
        let root = alias.or_else(|| root_of(raw, now)).filter(|r| contracts(r).is_none_or(|c| c.0.len() > 1))?;
        let (name, exchange) = self::root(root)?;
        Some(CurveSpec { root, exchange: yahoo_suffix(exchange)?, name })
    }

    /// The contracts of `c` the curve shows, CLF27.NYM with the first of its month (UTC).
    pub fn contracts(&self, c: &Contracts) -> Vec<(String, f64)> {
        let first = |(m, y): (i64, i64)| Some(Utc.from_utc_datetime(&NaiveDate::from_ymd_opt(y as i32, m as u32, 1)?.and_hms_opt(0, 0, 0)?).timestamp() as f64);
        c.traded().into_iter().take(Self::MOST).filter_map(|m| Some((format!("{}.{}", code(self.root, m, 2), self.exchange), first(m)?))).collect()
    }
}

/// The curve's shape over its first 12 contracts: each adjacent spread is up, down or flat (within ±0.1% of price).
/// Contango or backwardation when at least 75% of the non-flat steps agree, flat when at least 75% of all steps are
/// flat, otherwise mixed.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveStructure {
    pub label: &'static str,
    pub up: usize,
    pub down: usize,
    pub flat: usize,
}

impl CurveStructure {
    pub const FLAT_BAND: f64 = 0.001;
    pub const AGREE: f64 = 0.75;

    pub fn new(prices: &[f64]) -> CurveStructure {
        let p = &prices[..prices.len().min(12)];
        let (mut up, mut down, mut flat) = (0, 0, 0);
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            // Swift's max(abs(a), 1e-9): NaN when a is.
            let scale = crate::ta::max2(a.abs(), 1e-9);
            if (b - a).abs() <= Self::FLAT_BAND * scale {
                flat += 1;
            } else if b > a {
                up += 1;
            } else {
                down += 1;
            }
        }
        let steps = up + down + flat;
        let moving = up + down;
        let label = if steps == 0 {
            crate::format::NONE
        } else if flat as f64 >= Self::AGREE * steps as f64 || moving == 0 {
            "Flat"
        } else if up as f64 >= Self::AGREE * moving as f64 {
            "Contango"
        } else if down as f64 >= Self::AGREE * moving as f64 {
            "Backwardation"
        } else {
            "Mixed"
        };
        CurveStructure { label, up, down, flat }
    }
}

// MARK: - Contract choices

/// One entry of a future's contract menu.
#[derive(Clone, Debug, PartialEq)]
pub struct ContractChoice {
    /// What to chart: GC1!, GC2!, GCG27 (a micro's own root: MGCG27).
    pub symbol: String,
    /// "Front Month", "Next Month", "3rd Month"; a dated contract's month, "Feb 2027".
    pub label: String,
    /// The month the next and later continuous contracts chart today ("Apr 2027"). None for dated contracts and for
    /// the front month, which is the data feed's own (it rolls on its own days).
    pub detail: Option<String>,
    /// A continuous contract (N!) rather than a dated one.
    pub continuous: bool,
    /// The contract the symbol asked about is this one.
    pub current: bool,
}

/// How many dated contracts the menu lists at most (crude oil has 24 on its curve).
pub const CONTRACT_CHOICES_DATED: usize = 8;

/// The contracts a futures symbol can be switched to: the front month (GC1!), the next (GC2!) and the third, then the
/// dated contracts that trade in order (GCG27, "Feb 2027"), the symbol's own marked. A continuous contract further out
/// (GC5!) gets its own entry after the third, a listed one that hardly trades its own when the symbol is it. Takes
/// continuous and dated symbols, Yahoo's =F and a commodity's other name (USOIL, SILVER). While the root's contracts
/// aren't known, the first three without their months. Empty for anything else and for roots without a Yahoo exchange
/// suffix, whose other contracts can't be charted.
pub fn contract_choices(raw: &str, now: Now) -> Vec<ContractChoice> {
    let Some(f) = info_of(raw, now).filter(|f| listed_root(&f.root).is_some()) else { return vec![] };
    let known = contracts(&f.root);
    let trade = known.as_ref().map(|c| c.traded()).unwrap_or_default();
    let month = |(m, y): (i64, i64)| format!("{} {y}", &MONTHS[m as usize - 1][..3]);
    let mut out = vec![];
    for n in [1, 2, 3].into_iter().chain(f.nth.filter(|n| *n > 3)) {
        let c = trade.get(n as usize - 1);
        if known.is_some() && c.is_none() {
            continue;
        }
        let label = match n {
            1 => "Front Month".to_string(),
            2 => "Next Month".to_string(),
            _ => format!("{} Month", ordinal(n)),
        };
        let detail = c.filter(|_| n > 1).map(|c| month(*c));
        out.push(ContractChoice { symbol: format!("{}{n}!", f.root), label, detail, continuous: true, current: f.nth == Some(n) });
    }
    let mut dated: Vec<(i64, i64)> = trade.into_iter().take(CONTRACT_CHOICES_DATED).collect();
    if let Some(own) = f.contract.filter(|c| !dated.contains(c) && known.is_some_and(|k| k.0.iter().any(|x| x.month == *c))) {
        dated.push(own);
        dated.sort_by_key(|(m, y)| (*y, *m));
    }
    for c in dated {
        out.push(ContractChoice { symbol: code(&f.root, c, 2), label: month(c), detail: None, continuous: false, current: f.contract == Some(c) });
    }
    out
}

/// `contract_choices` as JSON for AI control: `{"symbol","root","name","choices":[{"symbol","label",
/// "detail"?,"continuous","current"}]}`; `choices` empty where there is nothing to switch to.
pub fn contract_choices_json(raw: &str, now: Now) -> Value {
    let choices = contract_choices(raw, now);
    let root = choices.first().map(|c| drop_last(&c.symbol, 2)).unwrap_or_default();
    json!({
        "symbol": raw.trim(),
        "root": root,
        "name": self::root(&root).map(|r| r.0).unwrap_or(""),
        "choices": choices.iter().map(|c| json!({
            "symbol": c.symbol, "label": c.label, "detail": c.detail, "continuous": c.continuous, "current": c.current,
        })).collect::<Vec<_>>(),
    })
}
