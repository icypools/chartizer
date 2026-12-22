//! Option chains (Options.swift: `OptionContract`, `OptionChain`, `OptionVenue`, the parsing half of
//! chains and their expiries). Chains come from Yahoo v7 (US stocks, ETFs and indices; 15-minute delayed) and
//! Deribit's book summary (BTC and ETH, live); the fetching lives in chartizer-data, the parsing here so it is
//! testable offline. IV, greeks and a theoretical value are computed from the mid price (`OptionChain::price`).
//! Times are seconds since 1970.

use crate::futures::Now;
use crate::options::{self, Greeks, OptionModel, OptionRight};
use crate::symbols;
use chrono::{Datelike, NaiveDate, TimeZone, Timelike};
use chrono_tz::America::New_York;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct OptionContract {
    /// Contract symbol, e.g. AAPL261218C00200000.
    pub id: String,
    pub right: OptionRight,
    pub strike: f64,
    pub expiry: f64,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    pub last: Option<f64>,
    pub change: Option<f64>,
    pub volume: Option<i64>,
    pub open_interest: Option<i64>,
    pub source_iv: Option<f64>,
    // Computed from the mid price (OptionChain::price).
    pub iv: Option<f64>,
    pub greeks: Option<Greeks>,
    pub theo: Option<f64>,
}

impl OptionContract {
    /// Mid of bid and ask; the last trade when there is no two-sided market.
    pub fn mid(&self) -> Option<f64> {
        if let (Some(b), Some(a)) = (self.bid, self.ask) {
            if b > 0.0 && a > 0.0 && a >= b {
                return Some((a + b) / 2.0);
            }
        }
        if let Some(a) = self.ask {
            if a > 0.0 && self.bid.unwrap_or(0.0) == 0.0 {
                return Some(self.last.map(|l| l.min(a)).unwrap_or(a / 2.0));
            }
        }
        self.last
    }

    /// The price a new leg gets: buy at the ask, sell at the bid (the mid, then the theoretical value, when that side
    /// is empty).
    pub fn fill_price(&self, quantity: i64) -> f64 {
        let side = if quantity > 0 { self.ask } else { self.bid };
        side.filter(|v| *v > 0.0).or_else(|| self.mid()).or(self.theo).unwrap_or(0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionChain {
    pub symbol: String,
    /// Spot (stocks) or the expiry's forward (Deribit).
    pub underlying: f64,
    pub expiries: Vec<f64>,
    pub expiry: f64,
    pub calls: Vec<OptionContract>,
    pub puts: Vec<OptionContract>,
    pub source: String,
    pub as_of: f64,
    pub rate: f64,
    pub yield_: f64,
    pub model: OptionModel,
    /// 100 for US equity options, 1 for Deribit (one coin).
    pub multiplier: f64,
    pub currency: String,
}

impl OptionChain {
    /// Every listed strike, ascending.
    pub fn strikes(&self) -> Vec<f64> {
        let mut k: Vec<f64> = self.calls.iter().chain(self.puts.iter()).map(|c| c.strike).collect();
        k.sort_by(f64::total_cmp);
        k.dedup();
        k
    }

    pub fn carry(&self) -> f64 {
        if self.model == OptionModel::Black76 { self.rate } else { self.yield_ }
    }

    pub fn call(&self, k: f64) -> Option<&OptionContract> {
        self.calls.iter().find(|c| c.strike == k)
    }
    pub fn put(&self, k: f64) -> Option<&OptionContract> {
        self.puts.iter().find(|c| c.strike == k)
    }
    pub fn contract(&self, r: OptionRight, k: f64) -> Option<&OptionContract> {
        if r == OptionRight::Call { self.call(k) } else { self.put(k) }
    }

    /// Implied volatility, greeks and theoretical value for every contract.
    pub fn price(&mut self, now: f64) {
        let (s, r, q) = (self.underlying, self.rate, self.carry());
        let fill = |c: &mut OptionContract| {
            let t = options::years(c.expiry, now);
            let iv = c.mid().and_then(|m| options::implied_vol(c.right, m, s, c.strike, t, r, q)).or(c.source_iv);
            c.iv = iv;
            if let Some(v) = iv.filter(|v| *v > 0.0) {
                c.greeks = Some(options::greeks(c.right, s, c.strike, t, r, q, v));
                c.theo = Some(options::price(c.right, s, c.strike, t, r, q, v));
            }
        };
        self.calls.iter_mut().for_each(fill);
        self.puts.iter_mut().for_each(fill);
    }

    /// Strike nearest the underlying.
    pub fn atm_strike(&self) -> Option<f64> {
        let u = self.underlying;
        self.strikes().into_iter().reduce(|a, b| if (b - u).abs() < (a - u).abs() { b } else { a })
    }

    /// Volatility at the money (average of the call and put there).
    pub fn atm_iv(&self) -> Option<f64> {
        let k = self.atm_strike()?;
        let v: Vec<f64> = [self.call(k).and_then(|c| c.iv), self.put(k).and_then(|c| c.iv)].into_iter().flatten().collect();
        if v.is_empty() { None } else { Some(v.iter().sum::<f64>() / v.len() as f64) }
    }
}

/// Which venue serves options for a chart symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionVenue {
    /// Yahoo ticker.
    Yahoo(String),
    /// BTC, ETH.
    Deribit(String),
    /// No chain; theoretical only.
    Futures(String),
    None,
}

impl OptionVenue {
    pub fn of(raw: &str, now: Now) -> OptionVenue {
        // The Swift app also asks its crypto directory; bare BTC / ETH stand in for it here.
        let s = raw.to_uppercase();
        let bare = s.trim();
        Self::with_directory(raw, now, ["BTC", "ETH"].contains(&bare).then_some(bare), true)
    }

    /// `of` with the base the Swift app's crypto directory gives for `raw` (it comes first, as there); `last`: the
    /// directory's answer is the last resort instead (`of`'s stand-in).
    pub fn with_directory(raw: &str, now: Now, directory: Option<&str>, last: bool) -> OptionVenue {
        let s = raw.to_uppercase();
        if crate::expr::Expr::parse(raw).is_some() || symbols::cap_series(raw).is_some() || symbols::fred_series(raw).is_some() {
            return OptionVenue::None;
        }
        let y = symbols::yahoo(raw, now);
        let dir = || directory.map(str::to_string);
        let base = (if last { None } else { dir() })
            .or_else(|| symbols::crypto_product(raw).and_then(|p| p.split('-').next().map(str::to_string)))
            .or_else(|| ["-USD", "-USDT", "-USDC"].iter().any(|q| y.ends_with(q)).then(|| y.split('-').next().unwrap_or("").to_string()))
            .or_else(|| if last { dir() } else { None });
        if let Some(b) = base {
            return if b == "BTC" || b == "ETH" { OptionVenue::Deribit(b) } else { OptionVenue::None };
        }
        if s.ends_with("1!") || s.ends_with("2!") || s.ends_with("=F") {
            return OptionVenue::Futures(raw.to_string());
        }
        if symbols::cnbc_symbol(raw).is_some() || symbols::dvol_currency(raw).is_some() || symbols::unsupported(raw) {
            return OptionVenue::None;
        }
        // Yahoo lists S&P 500 index options under ^SPX (the chart uses ^GSPC).
        OptionVenue::Yahoo(if y == "^GSPC" { "^SPX".into() } else { y })
    }
}

// MARK: - Days (OptionDays)

fn ny(t: f64) -> chrono::DateTime<chrono_tz::Tz> {
    New_York.timestamp_opt(t.floor() as i64, 0).single().unwrap_or_else(|| New_York.timestamp_opt(0, 0).unwrap())
}

fn ny_at(d: NaiveDate, hour: u32) -> f64 {
    New_York.from_local_datetime(&d.and_hms_opt(hour, 0, 0).unwrap()).earliest().map(|x| x.timestamp() as f64).unwrap_or(0.0)
}

/// US equity options stop trading at 16:00 New York time on their expiry day: that time on the UTC date of
/// `utc_midnight` (Yahoo dates an expiry at 00:00 UTC of its day).
pub fn close_of(utc_midnight: f64) -> f64 {
    let d = chrono::Utc.timestamp_opt(utc_midnight.floor() as i64, 0).single().map(|x| x.date_naive()).unwrap_or_default();
    ny_at(d, 16)
}

/// 00:00 UTC of the New York day of `t` (what Yahoo's `date` parameter wants).
pub fn utc_day(t: f64) -> f64 {
    let d = ny(t).date_naive();
    chrono::Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).timestamp() as f64
}

/// "2026-12-18", in New York time.
pub fn day(t: f64) -> String {
    ny(t).format("%Y-%m-%d").to_string()
}

/// "YYYY-MM-DD" to 16:00 New York that day.
pub fn parse_day(s: &str) -> Option<f64> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok().map(|d| ny_at(d, 16))
}

/// "Jan 8 '27": the expiry as shown (always with the year, so contracts a year apart don't look alike).
pub fn label(t: f64) -> String {
    ny(t).format("%b %-d '%y").to_string()
}

pub fn year(t: f64) -> i32 {
    ny(t).year()
}

/// Same New York calendar day (the exchange's): what "same expiry" means on every platform.
pub fn same_day(a: f64, b: f64) -> bool {
    ny(a).date_naive() == ny(b).date_naive()
}

/// Days to expiry: calendar days from today to the expiry date, both in New York time (Dec 12 → Jan 8 is 27).
pub fn dte(t: f64, now: f64) -> i64 {
    (ny(t).date_naive() - ny(now).date_naive()).num_days().max(0)
}

/// "16:05", New York time.
pub fn time_label(t: f64) -> String {
    let d = ny(t);
    format!("{:02}:{:02}", d.hour(), d.minute())
}

/// The expiry nearest `days` days out (the panel opens on the one about a month away, not this week's).
pub fn nearest_expiry(expiries: &[f64], now: f64, days: f64) -> Option<f64> {
    expiries.iter().copied().reduce(|a, b| if ((b - now) / 86400.0 - days).abs() < ((a - now) / 86400.0 - days).abs() { b } else { a })
}

// MARK: - Parsing

/// A number, a numeric string, or Yahoo's `{"raw": …}`, as Swift's `OptionsProvider.num` reads what
/// `JSONSerialization` gives: true / false are 1 / 0, strings as `Double(String)` (hexadecimal too).
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Object(o) => o.get("raw").and_then(num),
        _ => crate::financials::num(v),
    }
}

/// `as? [NSNumber]`: every element a number (or true / false), else None.
fn numbers(v: &Value) -> Option<Vec<f64>> {
    v.as_array()?.iter().map(|x| if x.is_number() || x.is_boolean() { num(x) } else { None }).collect()
}

/// A Yahoo v7 options answer (`{"optionChain":{"result":[…]}}`) to a chain (not priced yet). `rate`: the risk-free
/// rate to price with; `now`: the time when the quote has none.
pub fn parse_yahoo(v: &Value, symbol: &str, rate: f64, now: f64) -> Result<OptionChain, String> {
    use crate::financials::objects;
    let no = || format!("No options for {}", symbols::display(symbol));
    let r = objects(&v["optionChain"]["result"]).first().ok_or_else(no)?;
    let dates = numbers(&r["expirationDates"]).filter(|d| !d.is_empty()).ok_or_else(no)?;
    let quote = if r["quote"].is_object() { &r["quote"] } else { &Value::Null };
    let spot = num(&quote["regularMarketPrice"]).unwrap_or(0.0);
    let yield_pct = num(&quote["dividendYield"]).or_else(|| num(&quote["trailingAnnualDividendYield"]).map(|y| y * 100.0)).unwrap_or(0.0);
    let opts = objects(&r["options"]).first().unwrap_or(&Value::Null);
    let exp = close_of(num(&opts["expirationDate"]).unwrap_or(dates[0]));
    // In Yahoo's order (strikes ascending).
    let parse = |a: &Value, right: OptionRight| -> Vec<OptionContract> {
        objects(a)
            .iter()
            .filter_map(|d| {
                let k = num(&d["strike"])?;
                let id = d["contractSymbol"].as_str()?.to_string();
                Some(OptionContract {
                    id,
                    right,
                    strike: k,
                    expiry: exp,
                    bid: num(&d["bid"]),
                    ask: num(&d["ask"]),
                    last: num(&d["lastPrice"]),
                    change: num(&d["change"]),
                    volume: num(&d["volume"]).map(|x| x as i64),
                    open_interest: num(&d["openInterest"]).map(|x| x as i64),
                    source_iv: num(&d["impliedVolatility"]),
                    iv: None,
                    greeks: None,
                    theo: None,
                })
            })
            .collect()
    };
    Ok(OptionChain {
        symbol: symbol.to_string(),
        underlying: spot,
        expiries: dates.iter().map(|d| close_of(*d)).collect(),
        expiry: exp,
        calls: parse(&opts["calls"], OptionRight::Call),
        puts: parse(&opts["puts"], OptionRight::Put),
        source: "Yahoo (15 min delayed)".into(),
        as_of: num(&quote["regularMarketTime"]).unwrap_or(now),
        rate,
        yield_: yield_pct / 100.0,
        model: OptionModel::Bsm,
        multiplier: 100.0,
        currency: quote["currency"].as_str().unwrap_or("USD").to_string(),
    })
}

/// "BTC-26DEC26-100000-C": expiry (08:00 UTC), strike and right, read as the Swift app reads it: the parts between
/// dashes (empty ones skipped), the day as `DateFormatter("dMMMyy")` takes it, the strike as `Double(String)`, and any
/// right but "C" a put.
pub fn parse_deribit_name(n: &str) -> Option<(f64, f64, OptionRight)> {
    let p: Vec<&str> = n.split('-').filter(|x| !x.is_empty()).collect();
    if p.len() != 4 {
        return None;
    }
    let date = deribit_day(p[1])?;
    let exp = chrono::Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0)?).timestamp() as f64 + 8.0 * 3600.0;
    let k = crate::financials::num(&Value::String(p[2].to_string()))?;
    let right = if p[3] == "C" { OptionRight::Call } else { OptionRight::Put };
    Some((exp, k, right))
}

/// "26DEC26" as Foundation's `DateFormatter` with "dMMMyy" (en_US_POSIX) reads it: day digits (leading zeros
/// allowed), a month's short or full English name in any case, the year (two digits: 1950…2049; any other count of
/// digits: that year), spaces allowed around the parts.
fn deribit_day(s: &str) -> Option<NaiveDate> {
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let s = s.trim_matches(char::is_whitespace);
    let digits = |t: &str| t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let n = digits(s);
    let (dd, rest) = s.split_at(n);
    let rest = rest.trim_start_matches(char::is_whitespace);
    let m = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
    let (mon, rest) = rest.split_at(m);
    let yy = rest.trim_start_matches(char::is_whitespace);
    if dd.is_empty() || yy.is_empty() || digits(yy) != yy.len() {
        return None;
    }
    let mon = mon.to_ascii_lowercase();
    let month = MONTHS.iter().position(|full| mon == *full || (mon.len() == 3 && full.starts_with(mon.as_str())))? as u32 + 1;
    let day: u32 = dd.trim_start_matches('0').parse().ok()?;
    let y: i32 = yy.trim_start_matches('0').parse().unwrap_or(0);
    let year = if yy.len() == 2 { if y < 50 { 2000 + y } else { 1900 + y } } else { y };
    if year < 1 {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Deribit's `get_book_summary_by_currency` rows (`result`) to the chain of the expiry nearest `expiry` (the first
/// one ahead of `now` when None). Prices are quoted in coins and shown in dollars at the index price; the underlying
/// is the expiry's forward (Black-76).
pub fn parse_deribit(rows: &[Value], symbol: &str, cur: &str, expiry: Option<f64>, now: f64) -> Result<OptionChain, String> {
    let rows = if rows.iter().all(Value::is_object) { rows } else { &[] };
    struct Row<'a> {
        name: &'a str,
        exp: f64,
        k: f64,
        right: OptionRight,
        d: &'a Value,
    }
    let parsed: Vec<Row> = rows
        .iter()
        .filter_map(|d| {
            let name = d["instrument_name"].as_str()?;
            let (exp, k, right) = parse_deribit_name(name)?;
            Some(Row { name, exp, k, right, d })
        })
        .collect();
    let mut expiries: Vec<f64> = parsed.iter().map(|r| r.exp).filter(|e| *e > now).collect();
    expiries.sort_by(f64::total_cmp);
    expiries.dedup();
    let Some(&first) = expiries.first() else { return Err(format!("No {cur} options on Deribit")) };
    let exp = expiry.and_then(|e| expiries.iter().copied().reduce(|a, b| if (b - e).abs() < (a - e).abs() { b } else { a })).unwrap_or(first);
    let these: Vec<&Row> = parsed.iter().filter(|r| r.exp == exp).collect();
    let index = these.iter().find_map(|r| num(&r.d["estimated_delivery_price"])).unwrap_or(0.0);
    let fwd = these.iter().find_map(|r| num(&r.d["underlying_price"])).unwrap_or(index);
    let usd = |v: &Value| num(v).map(|x| x * index);
    let contract = |r: &&Row| OptionContract {
        id: r.name.to_string(),
        right: r.right,
        strike: r.k,
        expiry: r.exp,
        bid: usd(&r.d["bid_price"]),
        ask: usd(&r.d["ask_price"]),
        last: usd(&r.d["last"]).or_else(|| usd(&r.d["mark_price"])),
        change: None,
        volume: num(&r.d["volume"]).map(|x| x.round() as i64),
        open_interest: num(&r.d["open_interest"]).map(|x| x.round() as i64),
        source_iv: num(&r.d["mark_iv"]).map(|x| x / 100.0),
        iv: None,
        greeks: None,
        theo: None,
    };
    let side = |right: OptionRight| {
        let mut v: Vec<OptionContract> = these.iter().filter(|r| r.right == right).map(contract).collect();
        v.sort_by(|a, b| a.strike.total_cmp(&b.strike));
        v
    };
    Ok(OptionChain {
        symbol: symbol.to_string(),
        underlying: fwd,
        expiries,
        expiry: exp,
        calls: side(OptionRight::Call),
        puts: side(OptionRight::Put),
        source: "Deribit (live; forward for this expiry)".into(),
        as_of: now,
        rate: 0.0,
        yield_: 0.0,
        model: OptionModel::Black76,
        multiplier: 1.0,
        currency: "USD".into(),
    })
}
