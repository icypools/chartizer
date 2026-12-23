//! Financials and earnings data: the model, the parsers for each free source and the logic that
//! merges them. No network here; `chartizer-data` fetches and calls these.
//!
//! Sources (all free):
//!  - Yahoo fundamentals-timeseries: reported revenue and GAAP diluted EPS, quarterly and annual.
//!  - Yahoo quoteSummary: market cap, P/E, dividends, analyst EPS / revenue estimates for this and next quarter and
//!    year, adjusted EPS actual vs. estimate for the last 4 quarters, and revenue from the latest earnings releases.
//!  - Nasdaq analyst forecasts: consensus EPS for the next ~5 quarters and 2 fiscal years.
//!  - SEC EDGAR company facts (XBRL from 10-Q / 10-K): up to ~12 years of revenue, GAAP EPS and income lines.
//!
//! Dates are unix seconds (UTC).

use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

const DAY: f64 = 86_400.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estimate {
    pub avg: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub count: Option<i64>,
}

impl Estimate {
    pub fn avg(v: f64) -> Estimate {
        Estimate { avg: Some(v), ..Default::default() }
    }
    pub fn to_json(&self) -> Value {
        json!({"avg": self.avg, "high": self.high, "low": self.low, "count": self.count})
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FinPeriod {
    /// "yyyy-MM" of the period end (`key`).
    pub key: String,
    pub end: f64,
    pub is_estimate: bool,
    /// Adjusted EPS, as analysts report it.
    pub eps_actual: Option<f64>,
    /// GAAP diluted EPS from filings.
    pub eps_gaap: Option<f64>,
    pub eps_est: Option<Estimate>,
    pub revenue: Option<f64>,
    pub rev_est: Option<Estimate>,
    /// Revenue taken from the earnings release because the quarterly filing isn't out yet.
    pub revenue_from_release: bool,
}

impl FinPeriod {
    pub fn new(end: f64) -> FinPeriod {
        FinPeriod { key: key(end), end, ..Default::default() }
    }
    pub fn estimate(end: f64) -> FinPeriod {
        FinPeriod { is_estimate: true, ..FinPeriod::new(end) }
    }
    pub fn eps(&self) -> Option<f64> {
        self.eps_actual.or(self.eps_gaap)
    }
    pub fn to_json(&self, annual: bool) -> Value {
        json!({
            "key": self.key,
            "end": secs(self.end),
            "label": if annual { fiscal_year_label(self.end) } else { quarter_label(self.end) },
            "isEstimate": self.is_estimate,
            "epsActual": self.eps_actual,
            "epsGAAP": self.eps_gaap,
            "eps": self.eps(),
            "epsEst": self.eps_est.as_ref().map(Estimate::to_json),
            "revenue": self.revenue,
            "revEst": self.rev_est.as_ref().map(Estimate::to_json),
            "revenueFromRelease": self.revenue_from_release,
        })
    }
}

/// (period end, value) pairs, oldest first.
pub type Points = Vec<(f64, f64)>;

/// Series by name ("quarterlyTotalRevenue", "annualNetIncome", …): (period end, value), oldest first.
pub type Series = BTreeMap<String, Points>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Financials {
    pub name: Option<String>,
    pub currency: Option<String>,
    pub market_cap: Option<f64>,
    pub trailing_pe: Option<f64>,
    pub forward_pe: Option<f64>,
    pub trailing_eps: Option<f64>,
    pub forward_eps: Option<f64>,
    pub next_earnings: Option<f64>,
    pub next_earnings_is_estimate: bool,
    /// Fraction, e.g. 0.0052.
    pub dividend_yield: Option<f64>,
    /// Annual amount per share.
    pub dividend_rate: Option<f64>,
    pub ex_dividend_date: Option<f64>,
    pub dividend_pay_date: Option<f64>,
    /// Fraction of earnings paid as dividends.
    pub payout_ratio: Option<f64>,
    pub quarterly: Vec<FinPeriod>,
    pub annual: Vec<FinPeriod>,
    /// Reported line items by series name, oldest first.
    pub statements: Series,
    pub from_sec: bool,
    /// Revenue per quarter from Yahoo's earnings module (latest releases), oldest first.
    pub release_revenue: Vec<f64>,
    /// Where forward estimates came from ("Yahoo", "Nasdaq").
    pub estimate_sources: Vec<String>,
}

fn secs(t: f64) -> i64 {
    t.round() as i64
}

impl Financials {
    /// The reported quarter an earnings release on `date` belongs to: the latest period ending within ~100 days before it.
    pub fn quarter_reported_on(&self, date: f64) -> Option<&FinPeriod> {
        quarter_reported_on(&self.quarterly, date)
    }

    /// Consensus for the upcoming report: the first estimate period ending within ~100 days before the next date.
    pub fn upcoming_quarter(&self) -> Option<&FinPeriod> {
        let first = || self.quarterly.iter().find(|p| p.is_estimate);
        let Some(next) = self.next_earnings else { return first() };
        latest(self.quarterly.iter().filter(|p| p.is_estimate && p.end < next + 5.0 * DAY && next - p.end <= 100.0 * DAY))
            .or_else(first)
    }

    /// Everything the financials sheet shows, as one JSON object (camelCase keys, dates as unix seconds).
    /// `statements` is `{"quarterlyTotalRevenue": [{"date", "value"}, …], …}`; `upcomingQuarter` is the key of
    /// `upcoming_quarter()`.
    pub fn to_json(&self) -> Value {
        let date = |t: Option<f64>| t.map(secs);
        let statements: Map<String, Value> = self
            .statements
            .iter()
            .map(|(k, v)| (k.clone(), Value::Array(v.iter().map(|(d, x)| json!({"date": secs(*d), "value": x})).collect())))
            .collect();
        json!({
            "name": self.name,
            "currency": self.currency,
            "marketCap": self.market_cap,
            "trailingPE": self.trailing_pe,
            "forwardPE": self.forward_pe,
            "trailingEPS": self.trailing_eps,
            "forwardEPS": self.forward_eps,
            "nextEarnings": date(self.next_earnings),
            "nextEarningsIsEstimate": self.next_earnings_is_estimate,
            "dividendYield": self.dividend_yield,
            "dividendRate": self.dividend_rate,
            "exDividendDate": date(self.ex_dividend_date),
            "dividendPayDate": date(self.dividend_pay_date),
            "payoutRatio": self.payout_ratio,
            "quarterly": self.quarterly.iter().map(|p| p.to_json(false)).collect::<Vec<_>>(),
            "annual": self.annual.iter().map(|p| p.to_json(true)).collect::<Vec<_>>(),
            "statements": statements,
            "fromSEC": self.from_sec,
            "releaseRevenue": self.release_revenue,
            "estimateSources": self.estimate_sources,
            "upcomingQuarter": self.upcoming_quarter().map(|p| p.key.clone()),
        })
    }
}

impl Estimate {
    /// `to_json` read back.
    pub fn from_json(v: &Value) -> Option<Estimate> {
        v.is_object().then(|| Estimate { avg: v["avg"].as_f64(), high: v["high"].as_f64(), low: v["low"].as_f64(), count: v["count"].as_i64() })
    }
}

impl FinPeriod {
    /// `to_json` read back (the label and the derived EPS are recomputed).
    pub fn from_json(v: &Value) -> Option<FinPeriod> {
        Some(FinPeriod {
            key: v["key"].as_str()?.to_string(),
            end: v["end"].as_f64()?,
            is_estimate: v["isEstimate"].as_bool().unwrap_or(false),
            eps_actual: v["epsActual"].as_f64(),
            eps_gaap: v["epsGAAP"].as_f64(),
            eps_est: Estimate::from_json(&v["epsEst"]),
            revenue: v["revenue"].as_f64(),
            rev_est: Estimate::from_json(&v["revEst"]),
            revenue_from_release: v["revenueFromRelease"].as_bool().unwrap_or(false),
        })
    }
}

impl Financials {
    /// `to_json` read back: the compact copy the apps keep on disk to show at once while a fresh one loads.
    pub fn from_json(v: &Value) -> Option<Financials> {
        if !v.is_object() {
            return None;
        }
        let s = |k: &str| v[k].as_str().map(String::from);
        let periods = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(FinPeriod::from_json).collect()).unwrap_or_default();
        let statements = v["statements"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, pts)| (k.clone(), pts.as_array().map(|a| a.iter().filter_map(|p| Some((p["date"].as_f64()?, p["value"].as_f64()?))).collect()).unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default();
        Some(Financials {
            name: s("name"),
            currency: s("currency"),
            market_cap: v["marketCap"].as_f64(),
            trailing_pe: v["trailingPE"].as_f64(),
            forward_pe: v["forwardPE"].as_f64(),
            trailing_eps: v["trailingEPS"].as_f64(),
            forward_eps: v["forwardEPS"].as_f64(),
            next_earnings: v["nextEarnings"].as_f64(),
            next_earnings_is_estimate: v["nextEarningsIsEstimate"].as_bool().unwrap_or(false),
            dividend_yield: v["dividendYield"].as_f64(),
            dividend_rate: v["dividendRate"].as_f64(),
            ex_dividend_date: v["exDividendDate"].as_f64(),
            dividend_pay_date: v["dividendPayDate"].as_f64(),
            payout_ratio: v["payoutRatio"].as_f64(),
            quarterly: periods("quarterly"),
            annual: periods("annual"),
            statements,
            from_sec: v["fromSEC"].as_bool().unwrap_or(false),
            release_revenue: v["releaseRevenue"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default(),
            estimate_sources: crate::texts(&v["estimateSources"]),
        })
    }
}

/// The first of the periods with the greatest end (as Swift's `max(by:)`).
/// `Financials::quarter_reported_on` over a list of quarters.
pub fn quarter_reported_on(quarterly: &[FinPeriod], date: f64) -> Option<&FinPeriod> {
    latest(quarterly.iter().filter(|p| !p.is_estimate && p.end < date && date - p.end <= 100.0 * DAY))
}

fn latest<'a>(it: impl Iterator<Item = &'a FinPeriod>) -> Option<&'a FinPeriod> {
    it.fold(None, |best: Option<&FinPeriod>, p| match best {
        Some(b) if p.end <= b.end => Some(b),
        _ => Some(p),
    })
}

// MARK: dates and labels

fn ymd(t: f64) -> (i32, u32) {
    let d = Utc.timestamp_opt(t.floor() as i64, 0).single().unwrap_or_default();
    (d.year(), d.month())
}

/// "yyyy-MM-dd" (UTC) to unix seconds, as the Swift app's `DateFormatter` read it: surrounding spaces, one-digit
/// months and days, extra leading zeros and "/" separators are fine; a day the month doesn't have is not. (Years
/// before the Gregorian calendar, which that formatter counts in the Julian one, never come from these services.)
pub fn parse_ymd(s: &str) -> Option<f64> {
    let t = s.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\n' || c == '\r');
    let mut parts = t.split(['-', '/']);
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || [y, m, d].iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let num = |p: &str| p.trim_start_matches('0').parse::<u32>().ok().or((p.bytes().all(|b| b == b'0')).then_some(0));
    let (y, m, d) = (num(y)?, num(m)?, num(d)?);
    let date = NaiveDate::from_ymd_opt(i32::try_from(y).ok()?, m, d)?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp() as f64)
}

/// The period key "yyyy-MM". Fiscal periods end on slightly different days (e.g. Sep 28 vs Sep 30); key by the
/// nearest month end: the month before the one a week later.
pub fn key(t: f64) -> String {
    let (y, m) = ymd(t + 7.0 * DAY);
    let (y, m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    format!("{y:04}-{m:02}")
}

/// "Q3 2025": the calendar quarter of the month the period ends in (by `key`).
pub fn quarter_label(end: f64) -> String {
    let k = key(end);
    let y: i32 = k[..4].parse().unwrap_or(0);
    let m: i32 = k[5..].parse().unwrap_or(1);
    format!("Q{} {y}", (m - 1) / 3 + 1)
}

/// "FY 2025": the year 20 days before the fiscal year's end (FinancialsView's `periodLabel`, desktop form).
pub fn fiscal_year_label(end: f64) -> String {
    format!("FY {}", ymd(end - 20.0 * DAY).0)
}

// MARK: JSON helpers

/// A number (a boolean is 1 or 0), or a string `swift_double` reads.
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => swift_double(s),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// Swift's `Double(String)`: a decimal, a hexadecimal float ("0x1p3") or an "inf" / "infinity" / "nan" spelling,
/// with an optional sign and nothing around it.
pub fn swift_double(s: &str) -> Option<f64> {
    if s.is_empty() || s.starts_with(|c: char| c.is_whitespace()) || s.ends_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let (neg, rest) = match s.as_bytes()[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    if rest.len() > 2 && (rest.starts_with("0x") || rest.starts_with("0X")) {
        let v = hex_float(&rest[2..])?;
        return Some(if neg { -v } else { v });
    }
    if rest.starts_with(['+', '-']) {
        return None;
    }
    s.parse::<f64>().ok()
}

/// The digits of a hexadecimal float after "0x": hex digits, an optional point and more, an optional "p" exponent.
fn hex_float(s: &str) -> Option<f64> {
    let (mant, exp) = match s.find(['p', 'P']) {
        Some(i) => (&s[..i], s[i + 1..].parse::<i32>().ok()?),
        None => (s, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    let mut m: u64 = 0;
    let mut e = exp;
    let mut sticky = false;
    let mut digits = 0;
    for (i, c) in int.chars().chain(frac.chars()).enumerate() {
        let d = c.to_digit(16)? as u64;
        let in_frac = i >= int.len();
        if m == 0 && d == 0 {
            if in_frac {
                e -= 4;
            }
            continue;
        }
        if digits < 15 {
            m = m * 16 + d;
            digits += 1;
            if in_frac {
                e -= 4;
            }
        } else {
            sticky |= d != 0;
            if !in_frac {
                e += 4;
            }
        }
    }
    if sticky {
        m = m << 1 | 1;
        e -= 1;
    }
    Some(m as f64 * 2f64.powi(e))
}

/// An array whose elements are all objects (Swift's `as? [[String: Any]]`, which gives nothing when one isn't).
/// An array whose elements are all objects (Swift's `as? [[String: Any]]`), else empty.
pub fn objects(v: &Value) -> &[Value] {
    match v.as_array() {
        Some(a) if a.iter().all(Value::is_object) => a,
        _ => &[],
    }
}

/// Swift's `as? Bool` on what `JSONSerialization` read: true, false, or a number that is exactly 1 or 0.
fn bool_like(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => match n.as_f64() {
            Some(1.0) => Some(true),
            Some(0.0) => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Yahoo wraps numbers as {"raw": 1.23, "fmt": "1.23"}; accept either that or a bare number.
fn raw(d: &Value, key: &str) -> Option<f64> {
    let v = d.get(key)?;
    if v.is_object() {
        return num(&v["raw"]);
    }
    num(v)
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

// MARK: Yahoo quoteSummary

/// `quoteSummary.result[0]` (modules price, summaryDetail, defaultKeyStatistics, earningsTrend, earningsHistory,
/// calendarEvents, earnings) to the summary fields, the last 4 reported quarters and the forward estimates.
pub fn parse_summary(r: &Value) -> Financials {
    let mut f = Financials::default();
    let price = &r["price"];
    let sd = &r["summaryDetail"];
    let ks = &r["defaultKeyStatistics"];
    let s = |v: &Value| v.as_str().map(str::to_string);
    f.name = s(&price["longName"]).or_else(|| s(&price["shortName"]));
    f.currency = s(&price["financialCurrency"]).or_else(|| s(&price["currency"]));
    f.market_cap = raw(price, "marketCap").or_else(|| raw(sd, "marketCap"));
    f.trailing_pe = raw(sd, "trailingPE");
    f.forward_pe = raw(sd, "forwardPE").or_else(|| raw(ks, "forwardPE"));
    f.trailing_eps = raw(ks, "trailingEps");
    f.forward_eps = raw(ks, "forwardEps");
    let cal = &r["calendarEvents"];
    let ce = &cal["earnings"];
    if ce.is_object() {
        if let Some(t) = array(&ce["earningsDate"]).first().and_then(|e| num(&e["raw"])) {
            f.next_earnings = Some(t);
            f.next_earnings_is_estimate = bool_like(&ce["isEarningsDateEstimate"]).unwrap_or(false);
        }
    }
    f.ex_dividend_date = raw(cal, "exDividendDate");
    f.dividend_pay_date = raw(cal, "dividendDate");
    f.dividend_yield = raw(sd, "dividendYield").or_else(|| raw(sd, "trailingAnnualDividendYield"));
    f.dividend_rate = raw(sd, "dividendRate").or_else(|| raw(sd, "trailingAnnualDividendRate"));
    // Yahoo's forward rate is the latest payment times the payments a year: after a one-off payment (Samsung's
    // special dividend) it reads several times what was paid. More than twice the trailing year's: the trailing
    // year's rate and yield, which are what was paid.
    if let (Some(fwd), Some(tr), Some(ty)) = (raw(sd, "dividendRate"), raw(sd, "trailingAnnualDividendRate"), raw(sd, "trailingAnnualDividendYield")) {
        if tr > 0.0 && ty > 0.0 && fwd > 2.0 * tr {
            f.dividend_rate = Some(tr);
            f.dividend_yield = Some(ty);
        }
    }
    f.payout_ratio = raw(sd, "payoutRatio");

    // Last 4 quarters: adjusted EPS actual vs. consensus.
    for h in objects(&r["earningsHistory"]["history"]) {
        let Some(t) = raw(h, "quarter") else { continue };
        let mut p = FinPeriod::new(t);
        p.eps_actual = raw(h, "epsActual");
        p.eps_est = raw(h, "epsEstimate").map(Estimate::avg);
        f.quarterly.push(p);
    }

    // Revenue in the latest earnings releases (last 4 quarters, oldest first).
    f.release_revenue = objects(&r["earnings"]["financialsChart"]["quarterly"]).iter().filter_map(|q| raw(q, "revenue")).collect();

    // Forward estimates: this/next quarter (0q, +1q) and this/next fiscal year (0y, +1y).
    let est = |d: &Value| {
        let e = Estimate { avg: raw(d, "avg"), high: raw(d, "high"), low: raw(d, "low"), count: raw(d, "numberOfAnalysts").map(|c| c as i64) };
        e.avg.is_some().then_some(e)
    };
    for t in objects(&r["earningsTrend"]["trend"]) {
        let (Some(period), Some(end)) = (t["period"].as_str(), t["endDate"].as_str().and_then(parse_ymd)) else { continue };
        let mut p = FinPeriod::estimate(end);
        p.eps_est = est(&t["earningsEstimate"]);
        p.rev_est = est(&t["revenueEstimate"]);
        // Yahoo's forward P/E is the price over next fiscal year's consensus: that is the forward EPS when the
        // statistics have none (non-US listings such as 005930.KS).
        if period == "+1y" && f.forward_eps.is_none() {
            f.forward_eps = p.eps_est.as_ref().and_then(|e| e.avg);
        }
        if period.ends_with('q') {
            f.quarterly.push(p);
        } else if period.ends_with('y') {
            f.annual.push(p);
        }
    }
    // Trailing EPS and P/E the statistics leave out (non-US listings): the last four reported quarters' EPS, and
    // the price over it.
    if f.trailing_eps.is_none() {
        let last4: Vec<f64> = f.quarterly.iter().filter(|q| !q.is_estimate).filter_map(|q| q.eps_actual).collect();
        if last4.len() == 4 {
            f.trailing_eps = Some(last4.iter().sum());
        }
    }
    if f.trailing_pe.is_none() {
        if let (Some(px), Some(e)) = (raw(price, "regularMarketPrice"), f.trailing_eps.filter(|e| *e > 0.0)) {
            f.trailing_pe = Some(px / e);
        }
    }
    f
}

// MARK: Yahoo fundamentals-timeseries

/// The series types asked of Yahoo's fundamentals-timeseries.
pub const TIMESERIES_TYPES: [&str; 4] = ["quarterlyDilutedEPS", "quarterlyTotalRevenue", "annualDilutedEPS", "annualTotalRevenue"];

/// A fundamentals-timeseries response to series by type: (asOfDate, reportedValue.raw), in the order given.
pub fn parse_timeseries(o: &Value) -> Series {
    let mut out = Series::new();
    for r in objects(&o["timeseries"]["result"]) {
        // Swift's `as? [String]`: every type a string.
        let types = r["meta"]["type"].as_array().filter(|a| a.iter().all(Value::is_string));
        let Some(ty) = types.and_then(|a| a.first()).and_then(Value::as_str) else { continue };
        let Some(rows) = r[ty].as_array() else { continue };
        let pts = rows
            .iter()
            .filter_map(|row| Some((parse_ymd(row["asOfDate"].as_str()?)?, num(&row["reportedValue"]["raw"])?)))
            .collect();
        out.insert(ty.to_string(), pts);
    }
    out
}

// MARK: Nasdaq forecasts

#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    pub end: f64,
    pub annual: bool,
    pub est: Estimate,
}

/// Whether Nasdaq's forecast endpoint can be asked about this Yahoo symbol (plain US tickers).
pub fn nasdaq_symbol_ok(sym: &str) -> bool {
    !sym.is_empty() && !sym.contains(['.', '^', '=', '-'])
}

/// Nasdaq's `analyst/{sym}/earnings-forecast` response: quarterly and yearly consensus EPS, each period ending on the
/// last day of its "fiscalEnd" month ("Dec 2025").
pub fn parse_nasdaq(o: &Value) -> Vec<Forecast> {
    let data = &o["data"];
    if !data.is_object() {
        return vec![];
    }
    let mut out = vec![];
    for (k, annual) in [("quarterlyForecast", false), ("yearlyForecast", true)] {
        for row in objects(&data[k]["rows"]) {
            let (Some(label), Some(avg)) = (row["fiscalEnd"].as_str(), num(&row["consensusEPSForecast"])) else { continue };
            let Some(end) = month_end(label) else { continue };
            let est = Estimate { avg: Some(avg), high: num(&row["highEPSForecast"]), low: num(&row["lowEPSForecast"]), count: num(&row["noOfEstimates"]).map(|c| c as i64) };
            out.push(Forecast { end, annual, est });
        }
    }
    out
}

/// "Dec 2025" → 2025-12-31 00:00 UTC. Read as the Swift app's "MMM yyyy" `DateFormatter` did: any case, full month
/// names too, spaces around and between ("Sept" and "Dec2025" are not read).
fn month_end(label: &str) -> Option<f64> {
    const NAMES: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let mut words = label.split_whitespace();
    let (m, y) = (words.next()?.to_lowercase(), words.next()?);
    if words.next().is_some() || !y.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let month = NAMES.iter().position(|n| *n == m || n[..3] == m)? as u32 + 1;
    let start = NaiveDate::from_ymd_opt(y.trim_start_matches('0').parse().ok()?, month, 1)?;
    let next = if start.month() == 12 { NaiveDate::from_ymd_opt(start.year() + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(start.year(), start.month() + 1, 1)? };
    let end = next.pred_opt()?;
    Some(end.and_hms_opt(0, 0, 0)?.and_utc().timestamp() as f64)
}

// MARK: SEC company facts

/// (series suffix, unit, us-gaap tags in order of preference).
pub const SEC_METRICS: [(&str, &str, &[&str]); 5] = [
    (
        "TotalRevenue",
        "USD",
        &["RevenueFromContractWithCustomerExcludingAssessedTax", "Revenues", "SalesRevenueNet", "RevenueFromContractWithCustomerIncludingAssessedTax", "SalesRevenueGoodsNet"],
    ),
    ("DilutedEPS", "USD/shares", &["EarningsPerShareDiluted", "EarningsPerShareBasicAndDiluted"]),
    ("GrossProfit", "USD", &["GrossProfit"]),
    ("OperatingIncome", "USD", &["OperatingIncomeLoss"]),
    ("NetIncome", "USD", &["NetIncomeLoss", "ProfitLoss"]),
];

#[derive(Clone, Debug)]
struct Row {
    start: f64,
    end: f64,
    val: f64,
    filed: String,
}

/// SEC companyfacts JSON to quarterly and annual series ("quarterlyTotalRevenue", "annualDilutedEPS", …): 3-month facts
/// are quarters, 12-month facts years (the last ~12 years before `now`); Q4, not filed on its own, is the fiscal year
/// minus Q1–Q3.
pub fn parse_sec_facts(o: &Value, now: f64) -> Series {
    let facts = &o["facts"]["us-gaap"];
    let mut out = Series::new();
    if !facts.is_object() {
        return out;
    }
    for (k, unit, tags) in SEC_METRICS {
        let (q, a) = sec_split(&sec_rows(facts, tags, unit), now);
        if !q.is_empty() {
            out.insert(format!("quarterly{k}"), q);
        }
        if !a.is_empty() {
            out.insert(format!("annual{k}"), a);
        }
    }
    out
}

/// All duration facts from 10-Q / 10-K filings for the tags; earlier tags win for the same period, the latest filing
/// (restatements) within a tag.
fn sec_rows(facts: &Value, tags: &[&str], unit: &str) -> Vec<Row> {
    let mut by_period: BTreeMap<(i64, i64), Row> = BTreeMap::new();
    for tag in tags {
        let Some(list) = facts[*tag]["units"][unit].as_array().filter(|a| a.iter().all(Value::is_object)) else { continue };
        let mut mine: BTreeMap<(i64, i64), Row> = BTreeMap::new();
        for r in list {
            let Some(form) = r["form"].as_str() else { continue };
            if !(form.starts_with("10-Q") || form.starts_with("10-K")) {
                continue;
            }
            let (Some(s), Some(e), Some(v)) =
                (r["start"].as_str().and_then(parse_ymd), r["end"].as_str().and_then(parse_ymd), num(&r["val"]))
            else {
                continue;
            };
            let filed = r["filed"].as_str().unwrap_or("").to_string();
            let k = ((s / DAY) as i64, (e / DAY) as i64);
            if mine.get(&k).is_some_and(|old| old.filed >= filed) {
                continue;
            }
            mine.insert(k, Row { start: s, end: e, val: v, filed });
        }
        for (k, r) in mine {
            by_period.entry(k).or_insert(r);
        }
    }
    by_period.into_values().collect()
}

/// 3-month rows → quarterly, 12-month rows → annual (last ~12 years), plus derived Q4s.
fn sec_split(rows: &[Row], now: f64) -> (Points, Points) {
    let cutoff = now - 12.0 * 366.0 * DAY;
    let days = |r: &Row| (r.end - r.start) / DAY;
    let dedupe = |rs: Vec<&Row>| -> Vec<Row> {
        // Same week = same period; the latest filing wins.
        let mut m: BTreeMap<i64, Row> = BTreeMap::new();
        for r in rs {
            let k = (r.end / DAY / 7.0) as i64;
            if m.get(&k).is_some_and(|o| o.filed >= r.filed) {
                continue;
            }
            m.insert(k, r.clone());
        }
        let mut v: Vec<Row> = m.into_values().collect();
        v.sort_by(|a, b| a.end.total_cmp(&b.end));
        v
    };
    let mut q = dedupe(rows.iter().filter(|r| (80.0..=100.0).contains(&days(r)) && r.end > cutoff).collect());
    let a = dedupe(rows.iter().filter(|r| (350.0..=380.0).contains(&days(r)) && r.end > cutoff).collect());
    for y in &a {
        if q.iter().any(|r| (r.end - y.end).abs() < 10.0 * DAY) {
            continue;
        }
        let in_year: Vec<&Row> = q.iter().filter(|r| r.end > y.start + 20.0 * DAY && r.end < y.end - 20.0 * DAY).collect();
        if in_year.len() != 3 {
            continue;
        }
        let start = in_year[2].end;
        let val = y.val - in_year.iter().fold(0.0, |s, r| s + r.val);
        q.push(Row { start, end: y.end, val, filed: y.filed.clone() });
    }
    q.sort_by(|a, b| a.end.total_cmp(&b.end));
    (q.iter().map(|r| (r.end, r.val)).collect(), a.iter().map(|r| (r.end, r.val)).collect())
}

// MARK: merge, releases and forecasts

/// Folds the reported series (Yahoo timeseries or SEC) into the summary's periods: one period per key, GAAP EPS and
/// revenue added, a period with an actual number counted as reported. Annual adjusted EPS is the sum of the fiscal
/// year's 4 adjusted quarters when all are known.
pub fn merge(f: &mut Financials, ts: &Series) {
    fn fold(list: &mut Vec<FinPeriod>, eps: Option<&Points>, rev: Option<&Points>) {
        let mut by_key: BTreeMap<String, FinPeriod> = BTreeMap::new();
        for p in list.drain(..) {
            match by_key.get_mut(&p.key) {
                Some(q) => {
                    q.eps_actual = q.eps_actual.or(p.eps_actual);
                    if let Some(e) = p.eps_est {
                        if q.eps_est.as_ref().and_then(|x| x.high).is_none() {
                            q.eps_est = Some(e);
                        }
                    }
                    q.rev_est = q.rev_est.take().or(p.rev_est);
                    q.is_estimate = q.is_estimate && p.is_estimate;
                }
                None => {
                    by_key.insert(p.key.clone(), p);
                }
            }
        }
        for &(d, v) in eps.map(Vec::as_slice).unwrap_or(&[]) {
            let p = by_key.entry(key(d)).or_insert_with(|| FinPeriod::new(d));
            p.eps_gaap = Some(v);
            p.is_estimate = false;
        }
        for &(d, v) in rev.map(Vec::as_slice).unwrap_or(&[]) {
            let p = by_key.entry(key(d)).or_insert_with(|| FinPeriod::new(d));
            p.revenue = Some(v);
            p.is_estimate = false;
        }
        // A period with an actual number is reported, even if an estimate also exists for it.
        for p in by_key.values_mut() {
            if p.eps_actual.is_some() || p.revenue.is_some() {
                p.is_estimate = false;
            }
        }
        *list = by_key.into_values().collect();
        list.sort_by(|a, b| a.end.total_cmp(&b.end));
    }
    fold(&mut f.quarterly, ts.get("quarterlyDilutedEPS"), ts.get("quarterlyTotalRevenue"));
    fold(&mut f.annual, ts.get("annualDilutedEPS"), ts.get("annualTotalRevenue"));
    for i in 0..f.annual.len() {
        if f.annual[i].eps_actual.is_some() {
            continue;
        }
        let end = f.annual[i].end;
        let qs: Vec<&FinPeriod> = f.quarterly.iter().filter(|q| q.end <= end + 5.0 * DAY && q.end > end - 360.0 * DAY).collect();
        let adj: Vec<f64> = qs.iter().filter_map(|q| q.eps_actual).collect();
        if qs.len() == 4 && adj.len() == 4 {
            f.annual[i].eps_actual = Some(adj.iter().fold(0.0, |s, x| s + x));
        }
    }
}

/// Yahoo's forward dividend rate is the latest payment times the payments a year, so after a one-off payment (a
/// special dividend, as Samsung's) it reads several times what is paid. When it is more than twice what was paid over
/// the last year (`dividends`: the history, any order), the rate becomes that sum and the yield is scaled with it.
pub fn settle_dividend_rate(f: &mut Financials, dividends: &[crate::events::ChartEvent], now: f64) {
    let paid: f64 = dividends
        .iter()
        .filter(|e| e.kind == crate::events::EventKind::Dividend && e.time <= now && e.time > now - 366.0 * DAY)
        .filter_map(|e| e.value)
        .sum();
    if let (Some(rate), true) = (f.dividend_rate, paid > 0.0) {
        if rate > 2.0 * paid {
            f.dividend_yield = f.dividend_yield.map(|y| y * paid / rate);
            f.dividend_rate = Some(paid);
        }
    }
}

/// Quarters reported in an earnings release but not yet filed: revenue from the release. The release's quarters line
/// up with the latest reported quarters; that is only trusted when the quarters both sources have agree within 1%.
/// A fiscal year whose 4 quarters are then all known but whose annual report isn't filed gets their sum.
pub fn fill_from_releases(f: &mut Financials) {
    let rel = f.release_revenue.clone();
    if rel.is_empty() {
        return;
    }
    let mut reported: Vec<usize> = (0..f.quarterly.len()).filter(|&i| !f.quarterly[i].is_estimate).collect();
    reported.sort_by(|&a, &b| f.quarterly[a].end.total_cmp(&f.quarterly[b].end));
    if reported.len() < rel.len() {
        return;
    }
    let tail = &reported[reported.len() - rel.len()..];
    let mut matches = 0;
    for (&i, &v) in tail.iter().zip(&rel) {
        if let Some(known) = f.quarterly[i].revenue {
            if (known - v).abs() > 0.01 * known.abs() {
                return;
            }
            matches += 1;
        }
    }
    // Nothing to check against: fine when no reported quarter has a filed revenue at all (Yahoo has no statement
    // series for many non-US listings) and the release covers exactly the reported quarters; otherwise not trusted.
    let none_filed = reported.iter().all(|&i| f.quarterly[i].revenue.is_none());
    if matches == 0 && !(none_filed && reported.len() == rel.len()) {
        return;
    }
    for (&i, &v) in tail.iter().zip(&rel) {
        if f.quarterly[i].revenue.is_none() {
            f.quarterly[i].revenue = Some(v);
            f.quarterly[i].revenue_from_release = true;
        }
    }
    for i in 0..f.annual.len() {
        if f.annual[i].revenue.is_some() {
            continue;
        }
        let end = f.annual[i].end;
        let qs: Vec<&FinPeriod> = f.quarterly.iter().filter(|q| !q.is_estimate && q.end <= end + 5.0 * DAY && q.end > end - 360.0 * DAY).collect();
        let revs: Vec<f64> = qs.iter().filter_map(|q| q.revenue).collect();
        if qs.len() != 4 || revs.len() != 4 || !qs.iter().any(|q| q.revenue_from_release) {
            continue;
        }
        f.annual[i].revenue = Some(revs.iter().fold(0.0, |s, x| s + x));
        f.annual[i].revenue_from_release = true;
        f.annual[i].is_estimate = false;
    }
}

/// Nasdaq's forecasts: fills estimate periods Yahoo has no EPS estimate for and adds the later ones, but only for
/// the kind (quarterly / annual) where Nasdaq agrees with Yahoo within 8% on the periods both have (sources sometimes
/// count EPS differently: GAAP vs adjusted, or a shifted fiscal year). Records the estimate sources.
pub fn add_forecasts(f: &mut Financials, list: &[Forecast]) {
    if f.quarterly.iter().any(|p| p.is_estimate) || f.annual.iter().any(|p| p.is_estimate) {
        f.estimate_sources.push("Yahoo".into());
    }
    let agrees = |periods: &[FinPeriod], annual: bool| {
        list.iter().filter(|fc| fc.annual == annual).all(|fc| {
            let k = key(fc.end);
            let y = periods.iter().find(|p| p.key == k && p.is_estimate).and_then(|p| p.eps_est.as_ref()).and_then(|e| e.avg);
            match (y, fc.est.avg) {
                (Some(y), Some(n)) => (y - n).abs() <= 0.08 * y.abs().max(n.abs()).max(0.05),
                _ => true,
            }
        })
    };
    let (ok_q, ok_y) = (agrees(&f.quarterly, false), agrees(&f.annual, true));
    let mut used = false;
    for fc in list.iter().filter(|fc| if fc.annual { ok_y } else { ok_q }) {
        let k = key(fc.end);
        let periods = if fc.annual { &mut f.annual } else { &mut f.quarterly };
        if let Some(p) = periods.iter_mut().find(|p| p.key == k) {
            if p.is_estimate && p.eps_est.is_none() {
                p.eps_est = Some(fc.est.clone());
                used = true;
            }
        } else if !periods.iter().any(|p| !p.is_estimate && p.end >= fc.end) {
            periods.push(FinPeriod { eps_est: Some(fc.est.clone()), ..FinPeriod::estimate(fc.end) });
            used = true;
        }
    }
    if used {
        f.estimate_sources.push("Nasdaq".into());
        f.quarterly.sort_by(|a, b| a.end.total_cmp(&b.end));
        f.annual.sort_by(|a, b| a.end.total_cmp(&b.end));
    }
}

/// The steps after fetching, in the Swift order: SEC series replace Yahoo's timeseries where present, the statements
/// keep every series, then merge, release revenue and forecasts. `None` when there is nothing at all.
pub fn assemble(summary: Option<Financials>, mut ts: Series, sec: Series, forecasts: &[Forecast]) -> Option<Financials> {
    let mut f = summary.unwrap_or_default();
    f.from_sec = !sec.is_empty();
    for (k, v) in sec {
        if !v.is_empty() {
            ts.insert(k, v);
        }
    }
    f.statements = ts.clone();
    if ts.is_empty() && f.market_cap.is_none() {
        return None;
    }
    merge(&mut f, &ts);
    fill_from_releases(&mut f);
    add_forecasts(&mut f, forecasts);
    Some(f)
}

// MARK: Dividends and splits (YahooProvider.events / splits)

/// A stock split: `factor` new shares per old one (numerator / denominator; below 1 for a reverse split).
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub date: f64,
    pub factor: f64,
    /// "4:1".
    pub ratio: String,
}

/// Yahoo chart `result[0]` with `events=div|split` to the dividends (amount > 0) and splits, each oldest first.
pub fn parse_dividends_splits(r: &Value) -> (Vec<crate::events::ChartEvent>, Vec<Split>) {
    use crate::events::{ChartEvent, EventKind};
    let mut divs: Vec<ChartEvent> = r["events"]["dividends"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|v| {
            let (t, a) = (num(&v["date"])?, num(&v["amount"])?);
            (a > 0.0).then_some(ChartEvent { time: t, kind: EventKind::Dividend, value: Some(a), estimate: None })
        })
        .collect();
    divs.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut splits: Vec<Split> = r["events"]["splits"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|v| {
            let (t, n, d) = (num(&v["date"])?, num(&v["numerator"])?, num(&v["denominator"])?);
            (n > 0.0 && d > 0.0).then(|| Split { date: t, factor: n / d, ratio: v["splitRatio"].as_str().map(String::from).unwrap_or_else(|| format!("{}:{}", n as i64, d as i64)) })
        })
        .collect();
    splits.sort_by(|a, b| a.date.total_cmp(&b.date));
    (divs, splits)
}
