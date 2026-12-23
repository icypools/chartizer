//! Futures symbols (SymbolNames.swift, FuturesCurve.swift): the table of roots with their names and exchanges, contract
//! codes (ZC1!, ZCZ6, ZCZ26, ZC=F), the Yahoo ticker of the Nth nearest contract, contract multipliers, the curve
//! specs with their listed months, and the curve shape. The Swift code reads the clock; here it is passed in as `Now`.

use crate::symbols::{self, count, drop_first, drop_last, prefix, split, trim_ws};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

/// The clock and the device's zone, as the Swift code reads them (`Date()`, `Calendar.current`).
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
        Utc.timestamp_opt(self.t.floor() as i64, 0).unwrap().with_timezone(&self.tz).year() as i64
    }
}

pub const MONTH_LETTERS: [char; 12] = ['F', 'G', 'H', 'J', 'K', 'M', 'N', 'Q', 'U', 'V', 'X', 'Z'];
const SHORT_MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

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
                        let month = Some(format!("{} {year}", SHORT_MONTHS[m as usize - 1]));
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

/// Yahoo's suffix for dated contracts of each exchange (ZCZ26.CBT).
fn yahoo_suffix(exchange: &str) -> Option<&'static str> {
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

/// A micro or mini contract's full-size root (MES → ES), which lists the same months; any other root as it is.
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
/// for front months (Yahoo's ZC=F) and for exchanges Yahoo doesn't carry.
pub fn yahoo_contract(raw: &str, now: Now) -> Option<String> {
    let f = FuturesInfo::of(raw, now)?;
    let sfx = yahoo_suffix(f.exchange)?;
    if let Some((m, y)) = f.contract {
        return Some(format!("{}{}{:02}.{sfx}", f.root, MONTH_LETTERS[m as usize - 1], y % 100));
    }
    let n = f.nth?;
    if n < 2 {
        return None;
    }
    let spec = CurveSpec::of(&format!("{}1!", full_size(&f.root)), now)?;
    let live: Vec<(String, f64)> = spec.contracts(now.t).into_iter().filter(|c| !expired(spec.root, c.1, now.t)).collect();
    if (live.len() as i64) < n {
        return None;
    }
    // Same month as the full-size curve, with this root and its exchange.
    let code = prefix(&drop_first(&live[n as usize - 1].0, count(spec.root)), 3);
    Some(format!("{}{code}.{sfx}", f.root))
}

fn utc_ymd(t: f64) -> (i64, i64, i64) {
    let d = Utc.timestamp_opt(t.floor() as i64, 0).unwrap();
    (d.year() as i64, d.month() as i64, d.day() as i64)
}

/// Whether a contract month is no longer the one traded, matching when Yahoo's front month (=F) rolls: energy expires
/// late in the month before delivery; index and currency futures trade into mid-month of their own; the rest roll
/// before their month begins.
fn expired(root: &str, month: f64, now: f64) -> bool {
    let (y, m, day) = utc_ymd(now);
    let (cy, cm, _) = utc_ymd(month);
    let ahead = (cy - y) * 12 + (cm - m);
    if ["CL", "BZ", "NG", "RB", "HO"].contains(&root) {
        return ahead <= 0 || (ahead == 1 && day >= 19);
    }
    if ["ES", "NQ", "RTY", "YM", "6E", "6J", "6B"].contains(&root) {
        return ahead < 0 || (ahead == 0 && day >= 14);
    }
    ahead <= 0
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

/// A futures curve: Yahoo per-contract tickers (CLF27.NYM) for the listed months.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveSpec {
    pub root: &'static str,
    /// Yahoo suffix: NYM, CMX, CBT, CME, NYB.
    pub exchange: &'static str,
    pub name: &'static str,
    /// Listed contract months (1…12).
    pub months: &'static [i64],
    /// How many contracts to show.
    pub count: usize,
}

const ALL: &[i64] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const QUARTERLY: &[i64] = &[3, 6, 9, 12];

const fn spec(root: &'static str, exchange: &'static str, name: &'static str, months: &'static [i64], count: usize) -> CurveSpec {
    CurveSpec { root, exchange, name, months, count }
}

pub const CURVES: &[CurveSpec] = &[
    spec("CL", "NYM", "WTI Crude Oil", ALL, 24),
    spec("BZ", "NYM", "Brent Crude Oil", ALL, 24),
    spec("NG", "NYM", "Natural Gas", ALL, 24),
    spec("RB", "NYM", "RBOB Gasoline", ALL, 18),
    spec("HO", "NYM", "Heating Oil", ALL, 18),
    spec("GC", "CMX", "Gold", &[2, 4, 6, 8, 10, 12], 12),
    spec("SI", "CMX", "Silver", &[3, 5, 7, 9, 12], 10),
    spec("HG", "CMX", "Copper", &[3, 5, 7, 9, 12], 10),
    spec("PL", "NYM", "Platinum", &[1, 4, 7, 10], 6),
    spec("PA", "NYM", "Palladium", QUARTERLY, 5),
    spec("ZC", "CBT", "Corn", &[3, 5, 7, 9, 12], 10),
    spec("ZW", "CBT", "Wheat", &[3, 5, 7, 9, 12], 10),
    spec("ZS", "CBT", "Soybeans", &[1, 3, 5, 7, 8, 9, 11], 12),
    spec("ZL", "CBT", "Soybean Oil", &[1, 3, 5, 7, 8, 9, 10, 12], 12),
    spec("ZM", "CBT", "Soybean Meal", &[1, 3, 5, 7, 8, 9, 10, 12], 12),
    spec("KC", "NYB", "Coffee", &[3, 5, 7, 9, 12], 10),
    spec("SB", "NYB", "Sugar", &[3, 5, 7, 10], 8),
    spec("CC", "NYB", "Cocoa", &[3, 5, 7, 9, 12], 10),
    spec("CT", "NYB", "Cotton", &[3, 5, 7, 10, 12], 8),
    spec("LE", "CME", "Live Cattle", &[2, 4, 6, 8, 10, 12], 8),
    spec("HE", "CME", "Lean Hogs", &[2, 4, 5, 6, 7, 8, 10, 12], 10),
    spec("ES", "CME", "S&P 500 E-mini", QUARTERLY, 6),
    spec("NQ", "CME", "Nasdaq-100 E-mini", QUARTERLY, 6),
    spec("RTY", "CME", "Russell 2000 E-mini", QUARTERLY, 5),
    spec("YM", "CBT", "Dow E-mini", QUARTERLY, 5),
    spec("ZN", "CBT", "10-Year T-Note", QUARTERLY, 4),
    spec("ZB", "CBT", "30-Year T-Bond", QUARTERLY, 4),
    spec("ZF", "CBT", "5-Year T-Note", QUARTERLY, 4),
    spec("ZT", "CBT", "2-Year T-Note", QUARTERLY, 4),
    spec("6E", "CME", "Euro FX", QUARTERLY, 6),
    spec("6J", "CME", "Japanese Yen", QUARTERLY, 6),
    spec("6B", "CME", "British Pound", QUARTERLY, 6),
];

fn curve(root: &str) -> Option<CurveSpec> {
    CURVES.iter().find(|c| c.root == root).copied()
}

impl CurveSpec {
    /// The curve a symbol charts: a root's continuous contract (CL1!, CL2!), a spot / CFD alias (USOIL, XAUUSD), or
    /// whatever maps to a Yahoo front month (=F).
    pub fn of(raw: &str, now: Now) -> Option<CurveSpec> {
        let up = raw.to_uppercase();
        let sym = split(&up, ':').last().copied().unwrap_or("");
        let alias = match sym {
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
        if let Some(a) = alias {
            return curve(a);
        }
        // ^([A-Z0-9]{1,3}?)[12]!$
        let c: Vec<char> = sym.chars().collect();
        let n = c.len();
        if (3..=5).contains(&n) && c[n - 1] == '!' && (c[n - 2] == '1' || c[n - 2] == '2')
            && c[..n - 2].iter().all(|x| x.is_ascii_uppercase() || x.is_ascii_digit())
        {
            return curve(&c[..n - 2].iter().collect::<String>());
        }
        let y = symbols::yahoo(raw, now);
        if y.ends_with("=F") {
            return curve(&drop_last(&y, 2));
        }
        None
    }

    /// Contract months from the current month (UTC) forward, e.g. CLF27.NYM, with the first of each month (UTC).
    pub fn contracts(&self, now: f64) -> Vec<(String, f64)> {
        let (mut y, mut m, _) = utc_ymd(now);
        let mut out = vec![];
        for _ in 0..60 {
            if out.len() >= self.count + 2 {
                break; // +2: the nearest may have just expired
            }
            if self.months.contains(&m) {
                let sym = format!("{}{}{:02}.{}", self.root, MONTH_LETTERS[m as usize - 1], y % 100, self.exchange);
                let first = NaiveDate::from_ymd_opt(y as i32, m as u32, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
                out.push((sym, Utc.from_utc_datetime(&first).timestamp() as f64));
            }
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
        out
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
            "–"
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

/// How many dated contracts the menu lists at most (crude oil has 24 on its curve); the quarterly index, rate and
/// currency futures get four, as far out as Yahoo carries them.
pub const CONTRACT_CHOICES_DATED: usize = 8;

/// The contracts a futures symbol can be switched to: the front month (GC1!), the next (GC2!) and the third, then the
/// live dated contracts in order (GCG27, "Feb 2027"), the symbol's own marked. A continuous contract further out
/// (GC5!) gets its own entry after the third. Takes continuous and dated symbols, Yahoo's =F and a commodity's other
/// name (USOIL, SILVER). Empty for anything else and for roots without a curve or a Yahoo exchange suffix, whose
/// other contracts can't be charted.
pub fn contract_choices(raw: &str, now: Now) -> Vec<ContractChoice> {
    let Some(f) = FuturesInfo::of(raw, now).or_else(|| {
        let u = raw.trim().to_uppercase();
        let root = symbols::yahoo_alias(u.rsplit(':').next().unwrap_or(""))?.strip_suffix("=F")?;
        FuturesInfo::of(&format!("{root}1!"), now)
    }) else {
        return vec![];
    };
    if yahoo_suffix(f.exchange).is_none() {
        return vec![];
    }
    let Some(spec) = curve(full_size(&f.root)) else { return vec![] };
    // (month, year) of each live contract, nearest first.
    let live: Vec<(i64, i64)> = spec
        .contracts(now.t)
        .into_iter()
        .filter(|c| !expired(spec.root, c.1, now.t))
        .map(|c| {
            let (y, m, _) = utc_ymd(c.1);
            (m, y)
        })
        .collect();
    let month = |(m, y): (i64, i64)| format!("{} {y}", SHORT_MONTHS[m as usize - 1]);
    let mut nths = vec![1, 2, 3];
    if let Some(n) = f.nth.filter(|n| *n > 3) {
        nths.push(n);
    }
    let mut out = vec![];
    for n in nths {
        let Some(c) = live.get(n as usize - 1) else { continue };
        let label = match n {
            1 => "Front Month".to_string(),
            2 => "Next Month".to_string(),
            _ => format!("{} Month", ordinal(n)),
        };
        let detail = (n > 1).then(|| month(*c));
        out.push(ContractChoice { symbol: format!("{}{n}!", f.root), label, detail, continuous: true, current: f.nth == Some(n) });
    }
    let dated = if spec.months == QUARTERLY { 4 } else { spec.count.min(CONTRACT_CHOICES_DATED) };
    for c in live.iter().take(dated) {
        let symbol = format!("{}{}{:02}", f.root, MONTH_LETTERS[c.0 as usize - 1], c.1 % 100);
        out.push(ContractChoice { symbol, label: month(*c), detail: None, continuous: false, current: f.contract == Some(*c) });
    }
    out
}

/// `contract_choices` as JSON for the shells and AI control: `{"symbol","root","name","choices":[{"symbol","label",
/// "detail"?,"continuous","current"}]}`; `choices` empty where there is nothing to switch to.
pub fn contract_choices_json(raw: &str, now: Now) -> serde_json::Value {
    let choices = contract_choices(raw, now);
    let root = choices.first().map(|c| drop_last(&c.symbol, 2)).unwrap_or_default();
    serde_json::json!({
        "symbol": raw.trim(),
        "root": root,
        "name": self::root(&root).map(|r| r.0).unwrap_or(""),
        "choices": choices.iter().map(|c| serde_json::json!({
            "symbol": c.symbol, "label": c.label, "detail": c.detail, "continuous": c.continuous, "current": c.current,
        })).collect::<Vec<_>>(),
    })
}
