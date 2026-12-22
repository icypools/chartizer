//! The stock screener: screens (a universe, filters on price, volume, fundamentals and technicals, a sort), the
//! fields a filter can be on, the saved screens (prefs.json "screener.screens": one JSON text per screen, so they
//! sync) and the built-in ones, the request to Yahoo's screener for what it can filter itself, the checks on the
//! rows it answers and on numbers worked out from daily bars, and the results table every shell shows.
//! chartizer-data's `screener::run` does the fetching.

use crate::format::{compact, fmt, printf_f};
use crate::{ta, Bar};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const KEY: &str = "screener.screens";
/// How many screens a person can save.
pub const MAX_SAVED: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Price,
    /// A percentage; `true`: a change (shown signed, green / red).
    Percent(bool),
    Ratio,
    /// Money or share counts: 1.5B.
    Big,
    /// One of a list of names (sector, exchange).
    Choice,
}

/// Where a field's value comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Src {
    /// Yahoo's quote row.
    Row,
    /// A year of daily bars.
    Bars,
    /// Only Yahoo's screener knows it: a filter on US stocks, never a column.
    Server,
}

pub struct Field {
    pub id: &'static str,
    pub label: &'static str,
    /// The column header.
    pub short: &'static str,
    pub group: &'static str,
    pub unit: Unit,
    pub src: Src,
    /// Yahoo's screener field, when it can filter on it.
    pub server: Option<&'static str>,
}

const PV: &str = "Price & Volume";
const FU: &str = "Fundamentals";
const TE: &str = "Technicals";
const DE: &str = "Descriptive";
pub const GROUPS: [&str; 4] = [PV, FU, TE, DE];

const fn f(id: &'static str, label: &'static str, short: &'static str, group: &'static str, unit: Unit, src: Src, server: Option<&'static str>) -> Field {
    Field { id, label, short, group, unit, src, server }
}

pub const FIELDS: &[Field] = &[
    f("price", "Price", "Price", PV, Unit::Price, Src::Row, Some("intradayprice")),
    f("change", "Change %", "Chg %", PV, Unit::Percent(true), Src::Row, Some("percentchange")),
    f("gap", "Gap % (Open vs Previous Close)", "Gap %", PV, Unit::Percent(true), Src::Row, None),
    f("volume", "Volume", "Volume", PV, Unit::Big, Src::Row, Some("dayvolume")),
    f("avg_volume", "Average Volume (3 Months)", "Avg Vol", PV, Unit::Big, Src::Row, Some("avgdailyvol3m")),
    f("rel_volume", "Relative Volume (vs 3-Month Average)", "Rel Vol", PV, Unit::Ratio, Src::Row, None),
    f("dollar_volume", "Dollar Volume", "$ Vol", PV, Unit::Big, Src::Row, None),
    f("avg_dollar_volume", "Average Dollar Volume (3 Months)", "Avg $ Vol", PV, Unit::Big, Src::Row, None),
    f("market_cap", "Market Cap", "Mkt Cap", FU, Unit::Big, Src::Row, Some("intradaymarketcap")),
    f("pe", "P/E (Trailing 12 Months)", "P/E", FU, Unit::Ratio, Src::Row, Some("peratio.lasttwelvemonths")),
    f("forward_pe", "Forward P/E", "Fwd P/E", FU, Unit::Ratio, Src::Row, None),
    f("pb", "Price / Book", "P/B", FU, Unit::Ratio, Src::Row, Some("pricebookratio.quarterly")),
    f("eps", "EPS (Trailing 12 Months)", "EPS", FU, Unit::Price, Src::Row, None),
    f("eps_forward", "EPS (Forward)", "Fwd EPS", FU, Unit::Price, Src::Row, None),
    f("dividend_yield", "Dividend Yield %", "Yield", FU, Unit::Percent(false), Src::Row, Some("forward_dividend_yield")),
    f("eps_growth", "EPS Growth % (Trailing 12 Months)", "EPS Gr", FU, Unit::Percent(true), Src::Server, Some("epsgrowth.lasttwelvemonths")),
    f("revenue_growth", "Revenue Growth % (Latest Quarter, Year over Year)", "Rev Gr", FU, Unit::Percent(true), Src::Server, Some("quarterlyrevenuegrowth.quarterly")),
    f("revenue", "Revenue (Trailing 12 Months)", "Revenue", FU, Unit::Big, Src::Server, Some("totalrevenues.lasttwelvemonths")),
    f("roe", "Return on Equity %", "ROE", FU, Unit::Percent(false), Src::Server, Some("returnonequity.lasttwelvemonths")),
    f("net_margin", "Net Margin %", "Net Mgn", FU, Unit::Percent(false), Src::Server, Some("netincomemargin.lasttwelvemonths")),
    f("gross_margin", "Gross Margin %", "Gross Mgn", FU, Unit::Percent(false), Src::Server, Some("grossprofitmargin.lasttwelvemonths")),
    f("debt_equity", "Debt / Equity %", "D/E", FU, Unit::Percent(false), Src::Server, Some("totaldebtequity.lasttwelvemonths")),
    f("short_float", "Short Interest, % of Float", "Short %", FU, Unit::Percent(false), Src::Server, Some("short_percentage_of_float.value")),
    f("beta", "Beta", "Beta", FU, Unit::Ratio, Src::Server, Some("beta")),
    f("shares", "Shares Outstanding", "Shares", FU, Unit::Big, Src::Row, Some("totalsharesoutstanding")),
    f("analyst_rating", "Analyst Rating (1 Strong Buy to 5 Sell)", "Rating", FU, Unit::Ratio, Src::Row, None),
    f("days_to_earnings", "Days Until Earnings", "Earnings In", FU, Unit::Ratio, Src::Row, None),
    f("from_high", "From 52-Week High %", "52W High", TE, Unit::Percent(true), Src::Row, None),
    f("from_low", "Above 52-Week Low %", "52W Low", TE, Unit::Percent(true), Src::Row, None),
    f("perf_1w", "1-Week Change %", "1W", TE, Unit::Percent(true), Src::Bars, None),
    f("perf_1m", "1-Month Change %", "1M", TE, Unit::Percent(true), Src::Bars, None),
    f("perf_3m", "3-Month Change %", "3M", TE, Unit::Percent(true), Src::Bars, None),
    f("perf_6m", "6-Month Change %", "6M", TE, Unit::Percent(true), Src::Bars, None),
    f("perf_ytd", "Year-to-Date Change %", "YTD", TE, Unit::Percent(true), Src::Bars, None),
    f("perf_1y", "1-Year Change %", "1Y", TE, Unit::Percent(true), Src::Row, Some("fiftytwowkpercentchange")),
    f("vs_ema10", "Price vs 10-Day EMA %", "vs EMA10", TE, Unit::Percent(true), Src::Bars, None),
    f("vs_sma20", "Price vs 20-Day Average %", "vs SMA20", TE, Unit::Percent(true), Src::Bars, None),
    f("vs_ema21", "Price vs 21-Day EMA %", "vs EMA21", TE, Unit::Percent(true), Src::Bars, None),
    f("vs_sma50", "Price vs 50-Day Average %", "vs SMA50", TE, Unit::Percent(true), Src::Row, None),
    f("vs_sma200", "Price vs 200-Day Average %", "vs SMA200", TE, Unit::Percent(true), Src::Row, None),
    f("sma50_vs_200", "50-Day vs 200-Day Average %", "50 vs 200", TE, Unit::Percent(true), Src::Row, None),
    f("rsi", "RSI (14)", "RSI", TE, Unit::Ratio, Src::Bars, None),
    f("adr", "Average Daily Range % (20 Days)", "ADR %", TE, Unit::Percent(false), Src::Bars, None),
    f("atr_pct", "ATR % of Price (14 Days)", "ATR %", TE, Unit::Percent(false), Src::Bars, None),
    f("sector", "Sector", "Sector", DE, Unit::Choice, Src::Server, Some("sector")),
    f("exchange", "Exchange", "Exchange", DE, Unit::Choice, Src::Row, Some("exchange")),
];

pub const SECTORS: [&str; 11] =
    ["Technology", "Financial Services", "Healthcare", "Consumer Cyclical", "Industrials", "Communication Services", "Consumer Defensive", "Energy", "Basic Materials", "Real Estate", "Utilities"];
/// The exchanges a stock screen covers (US listed, no OTC), with Yahoo's codes.
pub const EXCHANGES: [(&str, &[&str]); 3] = [("Nasdaq", &["NMS", "NGM", "NCM"]), ("NYSE", &["NYQ"]), ("NYSE American", &["ASE"])];

pub const US_STOCKS: &str = "us_stocks";
pub const US_ETFS: &str = "us_etfs";
const WATCHLIST: &str = "watchlist:";

/// The technical numbers that follow a screen's timeframe: on an hourly screen the "50-day average" is the 50-hour
/// one. Performance and the 52-week numbers keep their calendar meaning.
pub const TIMEFRAMED: [&str; 9] = ["rsi", "vs_ema10", "vs_sma20", "vs_ema21", "vs_sma50", "vs_sma200", "sma50_vs_200", "adr", "atr_pct"];

impl Field {
    /// The field's name on a timeframe's bars: "Price vs 50-Day Average %" reads "50-Week" on weekly ones.
    pub fn title(&self, timeframe: &str) -> String {
        let unit = match timeframe {
            "1h" if TIMEFRAMED.contains(&self.id) => ("Hour", "Hourly"),
            "1w" if TIMEFRAMED.contains(&self.id) => ("Week", "Weekly"),
            "1q" if TIMEFRAMED.contains(&self.id) => ("Quarter", "Quarterly"),
            "1y" if TIMEFRAMED.contains(&self.id) => ("Year", "Yearly"),
            _ => return self.label.to_string(),
        };
        self.label.replace("-Day", &format!("-{}", unit.0)).replace("Days)", &format!("{}s)", unit.0)).replace("Daily", unit.1)
    }
}

pub fn field(id: &str) -> Option<&'static Field> {
    let l = id.trim().to_lowercase();
    FIELDS.iter().find(|f| f.id == l || f.label.to_lowercase() == l || f.short.to_lowercase() == l)
}

impl Field {
    pub fn choices(&self) -> Vec<&'static str> {
        match self.id {
            "sector" => SECTORS.to_vec(),
            "exchange" => EXCHANGES.iter().map(|e| e.0).collect(),
            _ => vec![],
        }
    }

    /// How a bound may be typed.
    pub fn hint(&self) -> &'static str {
        match self.unit {
            Unit::Percent(_) => "%",
            Unit::Big => "1.5B, 500M, 20K",
            _ => "",
        }
    }

    /// A value as the table shows it.
    pub fn text(&self, v: f64) -> String {
        match self.unit {
            Unit::Price => fmt(v),
            Unit::Percent(signed) => format!("{}%", printf_f(v, 2, signed)),
            Unit::Ratio => printf_f(v, if self.id == "days_to_earnings" { 0 } else { 2 }, false),
            Unit::Big => compact(v),
            Unit::Choice => String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub field: &'static Field,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// A choice field's picks (any of them).
    pub values: Vec<String>,
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id)
    }
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub id: String,
    pub name: String,
    /// "us_stocks", "us_etfs", a basket's id (baskets.rs: "sp500", "xlk" …) or "watchlist:<name>".
    pub universe: String,
    /// The bars the technical filters are worked out on (`TIMEFRAMED`): "1h", "1d", "1w", "1q" or "1y".
    pub timeframe: &'static str,
    pub filters: Vec<Filter>,
    pub sort: &'static Field,
    pub desc: bool,
    pub builtin: bool,
}

/// A number a person typed: 10, 1.5B, 500M, 20K, 2T, 5%, $10, 1,000,000.
pub fn amount(v: &Value) -> Result<Option<f64>, String> {
    match v {
        Value::Null => Ok(None),
        Value::Number(n) => Ok(n.as_f64().filter(|x| x.is_finite())),
        Value::String(s) => {
            let t: String = s.trim().chars().filter(|c| !matches!(c, ',' | '$' | '%' | ' ' | '_')).collect();
            if t.is_empty() {
                return Ok(None);
            }
            let (num, mult) = match t.chars().last().map(|c| c.to_ascii_uppercase()) {
                Some('K') => (&t[..t.len() - 1], 1e3),
                Some('M') => (&t[..t.len() - 1], 1e6),
                Some('B') => (&t[..t.len() - 1], 1e9),
                Some('T') => (&t[..t.len() - 1], 1e12),
                _ => (t.as_str(), 1.0),
            };
            num.replace('−', "-").parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| Some(x * mult)).ok_or_else(|| format!("{s}: not a number (10, 1.5B, 500M, 20K)"))
        }
        _ => Err("a number (10, 1.5B, 500M, 20K)".into()),
    }
}

/// A filter bound as an edit box shows it: 10, 2.5, 1.5B, 500M.
pub fn amount_text(v: f64) -> String {
    let trim = |x: f64, d: usize| {
        let s = printf_f(x, d, false);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    };
    for (m, u) in [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if v.abs() >= m {
            let s = trim(v / m, 3);
            if (s.parse::<f64>().unwrap_or(f64::NAN) * m - v).abs() <= v.abs() * 1e-9 {
                return format!("{s}{u}");
            }
            return trim(v, 0);
        }
    }
    trim(v, 4)
}

impl Filter {
    pub fn parse(v: &Value) -> Result<Filter, String> {
        let id = v["field"].as_str().unwrap_or("");
        let fd = field(id).ok_or_else(|| format!("Unknown screener field {id:?} (see the field list)"))?;
        let mut out = Filter { field: fd, min: None, max: None, values: vec![] };
        if fd.unit == Unit::Choice {
            let raw: Vec<String> = match &v["values"] {
                Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                Value::String(s) => s.split(',').map(String::from).collect(),
                _ => v["value"].as_str().map(|s| vec![s.to_string()]).unwrap_or_default(),
            };
            let choices = fd.choices();
            for r in raw.iter().map(|r| r.trim()).filter(|r| !r.is_empty()) {
                let c = choices.iter().find(|c| c.eq_ignore_ascii_case(r)).ok_or_else(|| format!("{}: one of {}", fd.label, choices.join(", ")))?;
                if !out.values.iter().any(|x| x == c) {
                    out.values.push(c.to_string());
                }
            }
            if out.values.is_empty() {
                return Err(format!("{}: pick at least one of {}", fd.label, choices.join(", ")));
            }
            return Ok(out);
        }
        out.min = amount(&v["min"]).map_err(|e| format!("{}: {e}", fd.label))?;
        out.max = amount(&v["max"]).map_err(|e| format!("{}: {e}", fd.label))?;
        match (out.min, out.max) {
            (None, None) => Err(format!("{}: give a minimum, a maximum or both", fd.label)),
            (Some(a), Some(b)) if a > b => Err(format!("{}: the minimum is above the maximum", fd.label)),
            _ => Ok(out),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("field".into(), json!(self.field.id));
        if let Some(x) = self.min {
            m.insert("min".into(), json!(x));
        }
        if let Some(x) = self.max {
            m.insert("max".into(), json!(x));
        }
        if !self.values.is_empty() {
            m.insert("values".into(), json!(self.values));
        }
        Value::Object(m)
    }

    /// "Price ≥ 10", "RSI (14) 30 to 70", "Sector: Technology, Energy".
    pub fn text(&self) -> String {
        let l = self.field.label;
        let t = |x: f64| match self.field.unit {
            Unit::Percent(_) => format!("{}%", amount_text(x)),
            _ => amount_text(x),
        };
        match (self.min, self.max) {
            _ if self.field.unit == Unit::Choice => format!("{l}: {}", self.values.join(", ")),
            (Some(a), Some(b)) => format!("{l} {} to {}", t(a), t(b)),
            (Some(a), None) => format!("{l} ≥ {}", t(a)),
            (None, Some(b)) => format!("{l} ≤ {}", t(b)),
            _ => l.to_string(),
        }
    }

    fn holds(&self, row: &Row) -> bool {
        if self.field.unit == Unit::Choice {
            return self.field.id != "exchange" || self.values.iter().any(|v| *v == row.exchange);
        }
        match row.v.get(self.field.id) {
            Some(x) => self.min.is_none_or(|a| *x >= a) && self.max.is_none_or(|b| *x <= b),
            None => false,
        }
    }
}

impl Screen {
    /// A screen from JSON `{id?, name?, universe?, filters: [{field, min?, max?, values?}], sort?, desc?}`; bounds may
    /// be numbers or text ("1.5B").
    pub fn parse(v: &Value) -> Result<Screen, String> {
        let st = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty());
        let universe = match st("universe") {
            None => US_STOCKS.to_string(),
            Some(u) => {
                let l = u.to_lowercase().replace([' ', '-'], "_");
                match l.as_str() {
                    "us_stocks" | "stocks" | "us" => US_STOCKS.to_string(),
                    "us_etfs" | "etfs" => US_ETFS.to_string(),
                    _ if l.starts_with(WATCHLIST) && u.len() > WATCHLIST.len() => format!("{WATCHLIST}{}", u[WATCHLIST.len()..].trim()),
                    _ => match crate::baskets::find(u) {
                        Some(b) => b.to_string(),
                        None => return Err("universe: us_stocks, us_etfs, sp500, nasdaq100, a sector fund (xlk, xlf …) or watchlist:<name>".into()),
                    },
                }
            }
        };
        let mut filters = vec![];
        for x in v["filters"].as_array().into_iter().flatten() {
            let fl = Filter::parse(x)?;
            if filters.iter().any(|o: &Filter| o.field.id == fl.field.id) {
                return Err(format!("{}: one filter per field (use its minimum and maximum)", fl.field.label));
            }
            filters.push(fl);
        }
        if filters.len() > 20 {
            return Err("At most 20 filters".into());
        }
        let sort = match st("sort") {
            None => filters.iter().map(|x| x.field).find(|x| x.src != Src::Server && x.unit != Unit::Choice).unwrap_or(&FIELDS[3]),
            Some(s) => field(s).ok_or_else(|| format!("sort: unknown field {s:?}"))?,
        };
        if sort.src == Src::Server || sort.unit == Unit::Choice {
            return Err(format!("Results can't be sorted by {}: it is a filter only", sort.label));
        }
        let s = Screen {
            id: st("id").unwrap_or("").to_string(),
            name: st("name").unwrap_or("").chars().take(60).collect(),
            universe,
            timeframe: match st("timeframe").map(|t| t.to_lowercase()).as_deref() {
                None | Some("1d" | "d" | "daily" | "day") => "1d",
                Some("1h" | "h" | "60m" | "hourly" | "hour") => "1h",
                Some("1w" | "w" | "1wk" | "weekly" | "week") => "1w",
                Some("1q" | "q" | "3m" | "3mo" | "quarterly" | "quarter") => "1q",
                Some("1y" | "y" | "12m" | "yearly" | "year" | "annual") => "1y",
                Some(_) => return Err("timeframe: 1h, 1d, 1w, 1q or 1y".into()),
            },
            filters,
            sort,
            desc: v["desc"].as_bool().unwrap_or(true),
            builtin: false,
        };
        if s.is_list() {
            if let Some(x) = s.filters.iter().find(|x| x.field.src == Src::Server) {
                return Err(format!("{} can only filter the US stocks universe, not a list of symbols", x.field.label));
            }
        }
        if s.universe == US_ETFS {
            if let Some(x) = s.filters.iter().find(|x| x.field.id == "sector" || x.field.id == "exchange" || (x.field.src == Src::Server)) {
                return Err(format!("{} can only filter US stocks, not ETFs", x.field.label));
            }
        }
        Ok(s)
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"id": self.id, "name": self.name, "universe": self.universe, "filters": self.filters.iter().map(Filter::to_json).collect::<Vec<_>>(), "sort": self.sort.id, "desc": self.desc});
        if self.timeframe != "1d" {
            v["timeframe"] = json!(self.timeframe);
        }
        v
    }

    /// The basket's members, for a screen on one (baskets.rs).
    pub fn basket(&self) -> Option<Vec<String>> {
        Some(crate::baskets::symbols(&self.universe)).filter(|s| !s.is_empty())
    }

    /// Whether the screen runs on a list of symbols (a watchlist or a basket) rather than the whole market.
    pub fn is_list(&self) -> bool {
        self.watchlist().is_some() || self.basket().is_some()
    }

    /// Whether the field's number comes from bars for this screen: always for `Src::Bars`, and for the averages the
    /// quote has (50 and 200 days) when the screen's timeframe isn't daily.
    pub fn from_bars(&self, f: &Field) -> bool {
        f.src == Src::Bars || self.timeframe != "1d" && TIMEFRAMED.contains(&f.id)
    }

    /// A field's name on this screen: "Price vs 50-Day Average %" reads "50-Week" on a weekly screen.
    pub fn title(&self, f: &Field) -> String {
        f.title(self.timeframe)
    }

    fn filter_text(&self, x: &Filter) -> String {
        x.text().replacen(x.field.label, &self.title(x.field), 1)
    }

    /// Whether the calendar performance numbers (always from daily bars) are needed.
    pub fn needs_daily(&self) -> bool {
        self.timeframe == "1d" || self.columns().iter().any(|x| x.id.starts_with("perf_") && x.src == Src::Bars)
    }

    /// The watchlist a screen runs on, when it does.
    pub fn watchlist(&self) -> Option<&str> {
        self.universe.strip_prefix(WATCHLIST)
    }

    pub fn universe_label(&self) -> String {
        match self.watchlist() {
            Some(w) => format!("Watchlist: {w}"),
            None if self.universe == US_ETFS => "US ETFs".into(),
            None if self.basket().is_some() => crate::baskets::label(&self.universe).into(),
            None => "US Stocks".into(),
        }
    }

    /// "US Stocks · Price ≥ 10 · Change % ≥ 4%".
    pub fn summary(&self) -> String {
        let tf = match self.timeframe {
            "1h" => Some("Hourly bars".to_string()),
            "1w" => Some("Weekly bars".to_string()),
            "1q" => Some("Quarterly bars".to_string()),
            "1y" => Some("Yearly bars".to_string()),
            _ => None,
        };
        std::iter::once(self.universe_label()).chain(tf).chain(self.filters.iter().map(|x| self.filter_text(x))).collect::<Vec<_>>().join(" · ")
    }

    /// The table's value columns: the usual four, then every field filtered or sorted on that has a value to show.
    pub fn columns(&self) -> Vec<&'static Field> {
        let mut out: Vec<&'static Field> = ["price", "change", "volume", "market_cap"].iter().filter_map(|i| field(i)).collect();
        if self.universe == US_ETFS {
            out.retain(|x| x.id != "market_cap");
        }
        for x in self.filters.iter().map(|x| x.field).chain(std::iter::once(self.sort)) {
            if x.src != Src::Server && x.unit != Unit::Choice && !out.iter().any(|o| o.id == x.id) {
                out.push(x);
            }
        }
        out
    }

    /// Whether daily bars are needed (a filter, the sort or a column on a number worked out from them).
    pub fn needs_bars(&self) -> bool {
        self.columns().iter().any(|x| self.from_bars(x))
    }

    /// Whether some check can only be made here, on the rows Yahoo answered (so more rows than shown are needed).
    pub fn local_checks(&self) -> bool {
        self.sort.server.is_none() || self.filters.iter().any(|x| x.field.server.is_none())
    }

    /// The filters on the quote row's numbers.
    pub fn passes_row(&self, row: &Row) -> bool {
        self.filters.iter().filter(|x| x.field.src == Src::Row && !self.from_bars(x.field)).all(|x| x.holds(row))
    }

    /// The filters on numbers from bars (after `Row::add_bars`).
    pub fn passes_bars(&self, row: &Row) -> bool {
        self.filters.iter().filter(|x| self.from_bars(x.field)).all(|x| x.holds(row))
    }

    pub fn has_bar_filters(&self) -> bool {
        self.filters.iter().any(|x| self.from_bars(x.field))
    }

    /// The body for Yahoo's screener: US listed stocks (or ETFs) with every filter it can apply itself, sorted by
    /// the screen's field when it knows it (else the most traded first). None for a watchlist screen.
    pub fn server_query(&self, offset: usize, size: usize) -> Option<Value> {
        if self.is_list() {
            return None;
        }
        let etf = self.universe == US_ETFS;
        let any = |field: &str, vals: Vec<&str>| json!({"operator": "or", "operands": vals.iter().map(|v| json!({"operator": "eq", "operands": [field, v]})).collect::<Vec<_>>()});
        let mut ops = vec![json!({"operator": "eq", "operands": ["region", "us"]})];
        let picked = self.filters.iter().find(|x| x.field.id == "exchange");
        if !etf {
            let codes: Vec<&str> = EXCHANGES.iter().filter(|e| picked.is_none_or(|p| p.values.iter().any(|v| v == e.0))).flat_map(|e| e.1.iter().copied()).collect();
            ops.push(any("exchange", codes));
        }
        for x in &self.filters {
            let Some(name) = x.field.server else { continue };
            match x.field.id {
                "exchange" => {}
                "sector" => ops.push(any(name, x.values.iter().map(String::as_str).collect())),
                _ => {
                    if let Some(a) = x.min {
                        ops.push(json!({"operator": "gte", "operands": [name, a]}));
                    }
                    if let Some(b) = x.max {
                        ops.push(json!({"operator": "lte", "operands": [name, b]}));
                    }
                }
            }
        }
        let (sort, dir) = match self.sort.server {
            Some(s) => (s, if self.desc { "DESC" } else { "ASC" }),
            None => ("dayvolume", "DESC"),
        };
        Some(json!({
            "size": size, "offset": offset, "sortField": sort, "sortType": dir, "quoteType": if etf { "ETF" } else { "EQUITY" },
            "query": {"operator": "and", "operands": ops}, "userId": "", "userIdType": "guid",
        }))
    }

    /// Sorts rows by the screen's field (rows without a value last, ties by symbol).
    pub fn sort_rows(&self, rows: &mut [Row]) {
        let k = self.sort.id;
        rows.sort_by(|a, b| match (a.v.get(k), b.v.get(k)) {
            (Some(x), Some(y)) => {
                let o = x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal);
                (if self.desc { o.reverse() } else { o }).then_with(|| a.symbol.cmp(&b.symbol))
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.symbol.cmp(&b.symbol),
        });
    }

    /// The results as every shell shows them: `{name, summary, columns: [{id, label}], rows: [{symbol, name, cells:
    /// [text], tones: [-1|0|1], values: [number|null]}], symbols, count, notes}`.
    pub fn table(&self, rows: &[Row], notes: &[String]) -> Value {
        let cols = self.columns();
        let rows_json: Vec<Value> = rows
            .iter()
            .map(|r| {
                let vals: Vec<Option<f64>> = cols.iter().map(|c| r.v.get(c.id).copied()).collect();
                json!({
                    "symbol": r.symbol, "name": r.name, "exchange": r.exchange,
                    "cells": cols.iter().zip(&vals).map(|(c, v)| v.map(|v| c.text(v)).unwrap_or_else(|| "–".into())).collect::<Vec<_>>(),
                    "tones": cols.iter().zip(&vals).map(|(c, v)| match (c.unit, v) {
                        (Unit::Percent(true), Some(v)) if *v > 0.0 => 1,
                        (Unit::Percent(true), Some(v)) if *v < 0.0 => -1,
                        _ => 0,
                    }).collect::<Vec<_>>(),
                    "values": vals,
                })
            })
            .collect();
        json!({
            "name": self.name, "summary": self.summary(),
            "columns": cols.iter().map(|c| json!({"id": c.id, "label": c.short, "title": self.title(c)})).collect::<Vec<_>>(),
            "rows": rows_json,
            "symbols": rows.iter().map(|r| r.symbol.clone()).collect::<Vec<_>>(),
            "count": rows.len(), "sort": self.sort.id, "desc": self.desc,
            "notes": notes,
        })
    }

    /// The screen as the editor shows it.
    pub fn view(&self) -> Value {
        json!({
            "id": self.id, "name": self.name, "builtin": self.builtin, "universe": self.universe, "universeLabel": self.universe_label(),
            "sort": self.sort.id, "desc": self.desc, "summary": self.summary(), "timeframe": self.timeframe,
            "filters": self.filters.iter().map(|x| json!({
                "field": x.field.id, "label": self.title(x.field), "text": self.filter_text(x), "values": x.values,
                "min": x.min, "max": x.max,
                "minText": x.min.map(amount_text).unwrap_or_default(), "maxText": x.max.map(amount_text).unwrap_or_default(),
            })).collect::<Vec<_>>(),
        })
    }
}

/// One result: a symbol with the numbers known about it, by field id.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    /// Yahoo's quote type: EQUITY, ETF, FUTURE, INDEX, CRYPTOCURRENCY…
    pub kind: String,
    pub v: HashMap<&'static str, f64>,
}

impl Row {
    /// A row from one of Yahoo's quotes (the screener's and v7 quote's rows are the same). `now`: seconds since 1970.
    pub fn from_yahoo(q: &Value, now: f64) -> Option<Row> {
        let n = |k: &str| q[k].as_f64().filter(|x| x.is_finite());
        let symbol = q["symbol"].as_str()?.to_string();
        let price = n("regularMarketPrice")?;
        let code = q["exchange"].as_str().unwrap_or("");
        let exchange = EXCHANGES.iter().find(|e| e.1.contains(&code)).map(|e| e.0.to_string()).unwrap_or_else(|| q["fullExchangeName"].as_str().unwrap_or(code).to_string());
        let mut r = Row { symbol, name: q["longName"].as_str().or(q["shortName"].as_str()).unwrap_or("").to_string(), exchange, kind: q["quoteType"].as_str().unwrap_or("").to_string(), v: HashMap::new() };
        let mut put = |k: &'static str, x: Option<f64>| {
            if let Some(x) = x.filter(|x| x.is_finite()) {
                r.v.insert(k, x);
            }
        };
        let (vol, avg) = (n("regularMarketVolume"), n("averageDailyVolume3Month"));
        put("price", Some(price));
        put("change", n("regularMarketChangePercent"));
        put("gap", n("regularMarketOpen").zip(n("regularMarketPreviousClose")).filter(|(_, p)| *p > 0.0).map(|(o, p)| (o / p - 1.0) * 100.0));
        put("volume", vol);
        put("avg_volume", avg);
        put("rel_volume", vol.zip(avg).filter(|(_, a)| *a > 0.0).map(|(v, a)| v / a));
        put("dollar_volume", vol.map(|v| v * price));
        put("avg_dollar_volume", avg.map(|v| v * price));
        put("market_cap", n("marketCap"));
        put("pe", n("trailingPE"));
        put("forward_pe", n("forwardPE"));
        put("pb", n("priceToBook"));
        put("eps", n("epsTrailingTwelveMonths"));
        put("eps_forward", n("epsForward"));
        put("dividend_yield", n("dividendYield"));
        put("shares", n("sharesOutstanding"));
        put("analyst_rating", q["averageAnalystRating"].as_str().and_then(|s| s.split(' ').next()).and_then(|s| s.parse().ok()));
        let earn = ["earningsTimestamp", "earningsTimestampStart", "earningsTimestampEnd"].iter().filter_map(|k| n(k)).filter(|t| *t >= now - 86_400.0).fold(f64::NAN, f64::min);
        put("days_to_earnings", Some(((earn - now) / 86_400.0).ceil().max(0.0)));
        put("from_high", n("fiftyTwoWeekHighChangePercent").map(|x| x * 100.0));
        put("from_low", n("fiftyTwoWeekLowChangePercent").map(|x| x * 100.0));
        put("perf_1y", n("fiftyTwoWeekChangePercent"));
        put("vs_sma50", n("fiftyDayAverageChangePercent").map(|x| x * 100.0));
        put("vs_sma200", n("twoHundredDayAverageChangePercent").map(|x| x * 100.0));
        put("sma50_vs_200", n("fiftyDayAverage").zip(n("twoHundredDayAverage")).filter(|(_, b)| *b > 0.0).map(|(a, b)| (a / b - 1.0) * 100.0));
        Some(r)
    }

    /// Adds the numbers worked out from bars (`bar_metrics`).
    pub fn add_bars(&mut self, m: &[(&'static str, f64)]) {
        for (k, x) in m {
            if x.is_finite() {
                self.v.insert(k, *x);
            }
        }
    }
}

/// The technical numbers from daily bars (oldest first, a year of them): RSI, distance from the 10 / 21-day EMA and
/// the 20-day average, average daily range, ATR as a percent of price, and the change over a week (5 bars), a month
/// (21), three (63) and six months (126) and since the last close of the year before.
pub fn bar_metrics(bars: &[Bar], timeframe: &str) -> Vec<(&'static str, f64)> {
    let n = bars.len();
    let mut out = vec![];
    if n < 2 {
        return out;
    }
    let c: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let last = c[n - 1];
    if !(last > 0.0) {
        return out;
    }
    let end = |v: Vec<f64>| v.last().copied().unwrap_or(f64::NAN);
    let vs = |avg: f64| (last / avg - 1.0) * 100.0;
    out.push(("rsi", end(ta::rsi(&c, 14))));
    out.push(("vs_ema10", vs(end(ta::ema(&c, 10)))));
    out.push(("vs_sma20", vs(end(ta::sma(&c, 20)))));
    out.push(("vs_ema21", vs(end(ta::ema(&c, 21)))));
    out.push(("atr_pct", end(ta::atr(bars, 14)) / last * 100.0));
    if n >= 20 {
        let w = &bars[n - 20..];
        out.push(("adr", w.iter().filter(|b| b.low > 0.0).map(|b| b.high / b.low - 1.0).sum::<f64>() / 20.0 * 100.0));
    }
    if timeframe != "1d" {
        // The quote has these for days only.
        let (a, b) = (end(ta::sma(&c, 50)), end(ta::sma(&c, 200)));
        out.extend([("vs_sma50", vs(a)), ("vs_sma200", vs(b)), ("sma50_vs_200", (a / b - 1.0) * 100.0)]);
        out.retain(|x| x.1.is_finite());
        return out;
    }
    for (k, back) in [("perf_1w", 5), ("perf_1m", 21), ("perf_3m", 63), ("perf_6m", 126)] {
        if n > back && c[n - 1 - back] > 0.0 {
            out.push((k, (last / c[n - 1 - back] - 1.0) * 100.0));
        }
    }
    let year = |t: f64| chrono::DateTime::from_timestamp(t as i64, 0).map(|d| chrono::Datelike::year(&d));
    let this = year(bars[n - 1].time);
    if let Some(b) = bars.iter().rev().find(|b| year(b.time) != this).filter(|b| b.close > 0.0) {
        out.push(("perf_ytd", (last / b.close - 1.0) * 100.0));
    }
    out.retain(|x| x.1.is_finite());
    out
}

fn preset(id: &str, name: &str, filters: Value, sort: &str, desc: bool) -> Screen {
    let mut s = Screen::parse(&json!({"id": format!("builtin:{id}"), "name": name, "filters": filters, "sort": sort, "desc": desc})).expect("built-in screen");
    s.builtin = true;
    s
}

/// The screens that come with the app. They can be run and copied, not changed.
pub fn builtin() -> Vec<Screen> {
    vec![
        preset("gainers", "Top Gainers", json!([{"field": "price", "min": 5}, {"field": "volume", "min": "1M"}, {"field": "change", "min": 4}]), "change", true),
        preset("losers", "Top Losers", json!([{"field": "price", "min": 5}, {"field": "volume", "min": "1M"}, {"field": "change", "max": -4}]), "change", false),
        preset("active", "Most Active by Dollar Volume", json!([{"field": "price", "min": 1}, {"field": "volume", "min": "1M"}]), "dollar_volume", true),
        preset("relvol", "Unusual Volume", json!([{"field": "price", "min": 5}, {"field": "avg_volume", "min": "500K"}, {"field": "rel_volume", "min": 2}]), "rel_volume", true),
        preset("gaps", "Gapping Up", json!([{"field": "price", "min": 5}, {"field": "volume", "min": "500K"}, {"field": "gap", "min": 3}]), "gap", true),
        preset("highs", "Near 52-Week Highs", json!([{"field": "price", "min": 10}, {"field": "avg_volume", "min": "500K"}, {"field": "market_cap", "min": "1B"}, {"field": "from_high", "min": -3}]), "perf_1y", true),
        preset(
            "momentum",
            "Momentum Leaders",
            json!([{"field": "price", "min": 10}, {"field": "avg_volume", "min": "1M"}, {"field": "market_cap", "min": "1B"}, {"field": "perf_1y", "min": 50}, {"field": "vs_sma50", "min": 0}, {"field": "vs_sma200", "min": 0}, {"field": "from_high", "min": -15}, {"field": "adr", "min": 3}]),
            "perf_3m",
            true,
        ),
        preset("growth", "Fast Growers", json!([{"field": "price", "min": 10}, {"field": "market_cap", "min": "1B"}, {"field": "revenue_growth", "min": 25}, {"field": "eps_growth", "min": 25}, {"field": "vs_sma200", "min": 0}]), "perf_1y", true),
        preset("oversold", "Oversold Large Caps", json!([{"field": "market_cap", "min": "20B"}, {"field": "avg_volume", "min": "1M"}, {"field": "rsi", "max": 30}]), "rsi", false),
        preset("value", "Large-Cap Value with a Dividend", json!([{"field": "market_cap", "min": "10B"}, {"field": "pe", "min": 0, "max": 15}, {"field": "dividend_yield", "min": 2}]), "dividend_yield", true),
    ]
}

/// What "New Screen" starts from: liquid stocks, the day's biggest gains first.
pub fn new_screen() -> Screen {
    let mut s = preset("new", "", json!([{"field": "price", "min": 5}, {"field": "volume", "min": "500K"}]), "change", true);
    (s.id, s.builtin) = (String::new(), false);
    s
}

fn map_of(text: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(text).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// The screens a person saved, in their order (entries that no longer read are skipped).
pub fn saved(prefs: &Map<String, Value>) -> Vec<Screen> {
    prefs
        .get(KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).and_then(|v| Screen::parse(&v).ok()))
        .filter(|s| !s.id.is_empty() && !s.name.is_empty())
        .collect()
}

/// `saved` of a prefs.json text.
pub fn saved_in(prefs_text: &str) -> Vec<Screen> {
    saved(&map_of(prefs_text))
}

/// A screen by id or name (any case): a saved one first, then a built-in one.
pub fn find(prefs_text: &str, key: &str) -> Option<Screen> {
    let k = key.trim().to_lowercase();
    saved_in(prefs_text).into_iter().chain(builtin()).find(|s| s.id.to_lowercase() == k || s.name.to_lowercase() == k)
}

/// The fields a filter can be on: `{id, label, short, group, unit: price|percent|number|amount|choice, choices,
/// filterOnly, bars}`.
pub fn fields_json() -> Value {
    Value::Array(
        FIELDS
            .iter()
            .map(|x| {
                json!({
                    "id": x.id, "label": x.label, "short": x.short, "group": x.group,
                    // The name by the screen's timeframe (the same but for the fields in `TIMEFRAMED`).
                    "labels": {"1h": x.title("1h"), "1d": x.label, "1w": x.title("1w"), "1q": x.title("1q"), "1y": x.title("1y")},
                    "unit": match x.unit { Unit::Price => "price", Unit::Percent(_) => "percent", Unit::Ratio => "number", Unit::Big => "amount", Unit::Choice => "choice" },
                    // What may be typed, beside the fields.
                    "hint": x.hint(),
                    "choices": x.choices(), "filterOnly": x.src == Src::Server || x.unit == Unit::Choice, "bars": x.src == Src::Bars,
                    "sortable": x.src != Src::Server && x.unit != Unit::Choice,
                })
            })
            .collect(),
    )
}

/// What a screen can run on, `[{id, label}]` (`watchlists`: the names of the person's lists, each a universe).
pub fn universes(watchlists: &[String]) -> Vec<Value> {
    let mut out = vec![json!({"id": US_STOCKS, "label": "US Stocks"}), json!({"id": US_ETFS, "label": "US ETFs"})];
    out.extend(crate::baskets::BASKETS.iter().map(|b| json!({"id": b.0, "label": b.1})));
    out.extend(watchlists.iter().map(|w| json!({"id": format!("{WATCHLIST}{w}"), "label": format!("Watchlist: {w}")})));
    out
}

pub fn timeframes() -> Vec<Value> {
    BAR_TIMEFRAMES.iter().map(|t| json!({"id": t.0, "label": t.1})).collect()
}

/// The screens and what they can be made of, for AI control: `{saved: [screen], builtin: [screen], universes, timeframes}`.
pub fn view(prefs_text: &str, watchlists: &[String]) -> Value {
    json!({
        "saved": saved_in(prefs_text).iter().map(Screen::view).collect::<Vec<_>>(),
        "builtin": builtin().iter().map(Screen::view).collect::<Vec<_>>(),
        "universes": universes(watchlists), "timeframes": timeframes(),
    })
}

/// The bars the technical filters are worked out on (the "Technicals On" choices).
const BAR_TIMEFRAMES: [(&str, &str); 5] = [("1h", "Hourly"), ("1d", "Daily"), ("1w", "Weekly"), ("1q", "Quarterly"), ("1y", "Yearly")];

/// The screener window's words on every platform (Title Case for labels, sentence case for messages); `{name}`, `{n}`
/// and `{m}` are filled in by the shell.
const WORDS: &[(&str, &str)] = &[
    ("builtIn", "Built In"), ("myScreens", "My Screens"),
    ("screens", "Screens"), ("universe", "Universe"),
    ("technicalsOn", "Technicals On"),
    ("technicalsHelp", "The bars the moving-average, RSI, ADR and ATR filters use: on Weekly, the 50-day average is the 50-week one"),
    ("sortBy", "Sort By"), ("order", "Order"), ("highest", "Highest First"), ("lowest", "Lowest First"), ("filters", "Filters"),
    ("addFilter", "Add Filter"), ("addFilterHelp", "Filter on another field"), ("removeFilter", "Remove this filter"),
    ("choose", "Choose…"), ("min", "Min"), ("max", "Max"), ("to", "to"), ("run", "Run Screen"), ("runShort", "Run"),
    ("running", "Running…"), ("screening", "Screening…"), ("saveAs", "Save As…"),
    ("saveHelp", "Saves the filters, and the name when you changed it"),
    ("saveAsHelp", "Saves this as one of your screens under its name"), ("rename", "Rename…"), ("duplicate", "Duplicate…"),
    ("renameTitle", "Rename Screen"),
    ("saveTitle", "Save Screen As"), ("screenName", "Screen Name"), ("copyName", "{name} Copy"),
    ("resetTitle", "Reset to Defaults?"),
    ("resetBody", "Every saved screen is deleted; the built-in ones stay."), ("resetButton", "Delete Them"),
    ("empty", "Nothing matches"),
    ("emptyBody", "Loosen a filter and run it again."), ("idle", "Pick a screen, or set filters and run it."),
    ("listName", "Screen"),
    ("addToHelp", "Put these matches in a watchlist"), ("addTo", "Add To"),
    ("newWatchlist", "New Watchlist “{name}”"),
    ("compare", "Compare with Current Chart"), ("alreadyIn", "Already in that list."),
    ("allThere", "All of them are in {name} already"), ("added", "Added {n} to {name}"),
    ("match", "1 match"), ("matches", "{n} matches"), ("matchesOf", "{n} of {m} matches"), ("saveNew", "Save as New"),
    ("noFilters", "No filters: every symbol of the universe matches. Add one below."),
    ("resetHelp", "Forgets your saved screens; the built-in ones stay"), ("back", "Back"), ("edit", "Edit Filters"),
    ("universeHelp", "What to screen: US stocks, US ETFs, an index or sector basket, or one of your watchlists"),
    ("minHelp", "Minimum (leave empty for none)"), ("maxHelp", "Maximum (leave empty for none)"),
    ("sortHelp", "{name}: click to sort"), ("chartHelp", "Chart {name}"), ("addOneHelp", "Add {name} to the current watchlist"),
];
/// The ones that are the shared words (words.rs): this table's key, then theirs.
const SHARED: &[(&str, &str)] = &[
    ("cancel", "cancel"), ("save", "save"), ("deleteButton", "delete"), ("delete", "deleteMore"), ("close", "close"), ("name", "name"), ("more", "more"), ("reset", "resetToDefaultsMore"), ("symbol", "symbol"), ("addToWatchlist", "addToWatchlist"), ("screener", "screener"), ("runFailed", "screenerFailed"), ("newScreen", "newScreen"), ("portfolios", "portfolios"), ("openChart", "openChart"), ("new", "newDraft"), ("edited", "edited"), ("revert", "revert"), ("deleteTitle", "deleteNamed"),
];

/// One of the screener's words; the key itself when there is none.
pub fn word(key: &str) -> &str {
    WORDS.iter().find(|w| w.0 == key).map(|w| w.1).or_else(|| SHARED.iter().find(|w| w.0 == key).map(|w| crate::words::w(w.1))).unwrap_or(key)
}

/// The screener's words, by key (`WORDS`).
pub fn ui_words() -> Value {
    Value::Object(crate::words::with_shared(WORDS, SHARED))
}

/// One edit on a prefs.json text; the new text (the key is removed when no screen is left).
/// `{"op":"save","screen":{…}}` (a saved screen's id, else its name, replaces that one; otherwise it is added),
/// `{"op":"delete","id"|"name"}`, `{"op":"rename","id"|"name","to"}`, `{"op":"reset"}` (forgets every saved screen).
pub fn edit(text: &str, op: &Value) -> Result<String, String> {
    let mut m = map_of(text);
    let mut list = saved(&m);
    let key = || op["id"].as_str().or(op["name"].as_str()).map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty()).ok_or("Which screen? Give its name".to_string());
    let at = |list: &[Screen], k: &str| list.iter().position(|s| s.id.to_lowercase() == k).or_else(|| list.iter().position(|s| s.name.to_lowercase() == k));
    match op["op"].as_str().unwrap_or("") {
        "save" => {
            let mut s = Screen::parse(&op["screen"])?;
            if s.name.is_empty() {
                return Err("name: the screen needs a name".into());
            }
            if builtin().iter().any(|b| b.name.eq_ignore_ascii_case(&s.name)) {
                return Err(format!("{} is a built-in screen: pick another name", s.name));
            }
            let lname = s.name.to_lowercase();
            let by_id = list.iter().position(|o| !s.id.is_empty() && o.id == s.id);
            let by_name = list.iter().position(|o| o.name.to_lowercase() == lname);
            match (by_id, by_name) {
                (Some(i), Some(j)) if i != j => return Err(format!("Another screen is named {}", s.name)),
                (Some(i), _) | (None, Some(i)) => {
                    s.id = list[i].id.clone();
                    list[i] = s;
                }
                (None, None) => {
                    if list.len() >= MAX_SAVED {
                        return Err(format!("At most {MAX_SAVED} saved screens"));
                    }
                    s.id = crate::watchlist::new_id();
                    list.push(s);
                }
            }
        }
        "delete" => {
            let k = key()?;
            let i = at(&list, &k).ok_or_else(|| if builtin().iter().any(|b| b.id == k || b.name.to_lowercase() == k) { "Built-in screens can't be deleted".to_string() } else { "No saved screen by that name".to_string() })?;
            list.remove(i);
        }
        "rename" => {
            let k = key()?;
            let i = at(&list, &k).ok_or("No saved screen by that name")?;
            let to: String = op["to"].as_str().map(str::trim).unwrap_or("").chars().take(60).collect();
            if to.is_empty() {
                return Err("to: the new name".into());
            }
            let l = to.to_lowercase();
            if list.iter().enumerate().any(|(j, o)| j != i && o.name.to_lowercase() == l) || builtin().iter().any(|b| b.name.to_lowercase() == l) {
                return Err(format!("Another screen is named {to}"));
            }
            list[i].name = to;
        }
        "reset" => list.clear(),
        other => return Err(format!("Unknown screen edit {other}")),
    }
    if list.is_empty() {
        m.remove(KEY);
    } else {
        m.insert(KEY.into(), Value::Array(list.iter().map(|s| json!(s.to_json().to_string())).collect()));
    }
    Ok(crate::prefs::file_text(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote() -> Value {
        json!({"symbol": "AAPL", "longName": "Apple Inc.", "exchange": "NMS", "regularMarketPrice": 200.0, "regularMarketChangePercent": 2.5,
            "regularMarketOpen": 197.0, "regularMarketPreviousClose": 195.0, "regularMarketVolume": 90e6, "averageDailyVolume3Month": 45e6,
            "marketCap": 3e12, "trailingPE": 30.0, "dividendYield": 0.5, "fiftyTwoWeekHighChangePercent": -0.02, "fiftyTwoWeekLowChangePercent": 0.5,
            "fiftyTwoWeekChangePercent": 24.0, "fiftyDayAverage": 190.0, "twoHundredDayAverage": 180.0, "fiftyDayAverageChangePercent": 0.0526,
            "twoHundredDayAverageChangePercent": 0.111, "averageAnalystRating": "1.9 - Buy", "earningsTimestampStart": 1_000_000.0 + 5.5 * 86_400.0})
    }

    #[test]
    fn amounts() {
        assert_eq!(amount(&json!("1.5B")).unwrap(), Some(1.5e9));
        assert_eq!(amount(&json!("500m")).unwrap(), Some(5e8));
        assert_eq!(amount(&json!("$1,000")).unwrap(), Some(1000.0));
        assert_eq!(amount(&json!("-4%")).unwrap(), Some(-4.0));
        assert_eq!(amount(&json!("")).unwrap(), None);
        assert!(amount(&json!("abc")).is_err());
        assert_eq!(amount_text(1.5e9), "1.5B");
        assert_eq!(amount_text(500_000.0), "500K");
        assert_eq!(amount_text(1234.0), "1.234K");
        assert_eq!(amount_text(1234.5678), "1235");
        assert_eq!(amount_text(2.5), "2.5");
        assert_eq!(amount_text(-4.0), "-4");
    }

    #[test]
    fn row_and_filters() {
        let r = Row::from_yahoo(&quote(), 1_000_000.0).unwrap();
        assert_eq!(r.exchange, "Nasdaq");
        assert_eq!(r.v["rel_volume"], 2.0);
        assert_eq!(r.v["dollar_volume"], 18e9);
        assert!((r.v["gap"] - (197.0 / 195.0 - 1.0) * 100.0).abs() < 1e-9);
        assert_eq!(r.v["from_high"], -2.0);
        assert_eq!(r.v["analyst_rating"], 1.9);
        assert_eq!(r.v["days_to_earnings"], 6.0);
        let s = Screen::parse(&json!({"filters": [{"field": "price", "min": 10}, {"field": "rel_volume", "min": "1.5"}, {"field": "exchange", "values": ["nasdaq"]}]})).unwrap();
        assert!(s.passes_row(&r));
        assert_eq!(s.sort.id, "price");
        let s = Screen::parse(&json!({"filters": [{"field": "from_high", "min": -1}]})).unwrap();
        assert!(!s.passes_row(&r));
        // A row without the number fails a filter on it.
        let s = Screen::parse(&json!({"filters": [{"field": "forward_pe", "max": 50}]})).unwrap();
        assert!(!s.passes_row(&r));
        assert_eq!(s.summary(), "US Stocks · Forward P/E ≤ 50");
    }

    #[test]
    fn bad_screens() {
        let e = |v: Value| Screen::parse(&v).unwrap_err();
        assert!(e(json!({"filters": [{"field": "nope", "min": 1}]})).contains("Unknown screener field"));
        assert!(e(json!({"filters": [{"field": "price"}]})).contains("minimum"));
        assert!(e(json!({"filters": [{"field": "price", "min": 5, "max": 1}]})).contains("above"));
        assert!(e(json!({"filters": [{"field": "sector", "values": ["Tech"]}]})).contains("one of"));
        assert!(e(json!({"universe": "watchlist:Main", "filters": [{"field": "roe", "min": 5}]})).contains("list of symbols"));
        assert!(e(json!({"sort": "roe"})).contains("filter only"));
        assert!(e(json!({"universe": "mars"})).contains("universe"));
    }

    #[test]
    fn server_query() {
        let s = Screen::parse(&json!({"filters": [{"field": "price", "min": 10, "max": 50}, {"field": "sector", "values": ["Energy", "Utilities"]}, {"field": "rsi", "max": 30}, {"field": "exchange", "values": ["NYSE"]}], "sort": "perf_1y"})).unwrap();
        let q = s.server_query(250, 250).unwrap();
        assert_eq!(q["sortField"], "fiftytwowkpercentchange");
        assert_eq!(q["offset"], 250);
        let ops = q["query"]["operands"].as_array().unwrap();
        assert_eq!(ops[1]["operands"].as_array().unwrap().len(), 1); // NYSE only
        assert_eq!(ops[2], json!({"operator": "gte", "operands": ["intradayprice", 10.0]}));
        assert_eq!(ops[3], json!({"operator": "lte", "operands": ["intradayprice", 50.0]}));
        assert_eq!(ops[4]["operands"].as_array().unwrap().len(), 2);
        assert_eq!(ops.len(), 5);
        assert!(s.needs_bars() && s.local_checks() && s.has_bar_filters());
        let s = Screen::parse(&json!({"universe": "watchlist: Main", "filters": [{"field": "price", "min": 1}]})).unwrap();
        assert_eq!(s.watchlist(), Some("Main"));
        assert!(s.server_query(0, 250).is_none());
        let s = Screen::parse(&json!({"filters": [{"field": "price", "min": 1}], "sort": "volume"})).unwrap();
        assert!(!s.local_checks() && !s.needs_bars());
    }

    #[test]
    fn metrics() {
        let bars: Vec<Bar> = (0..260).map(|i| { let c = 100.0 + i as f64; Bar { time: 1_700_000_000.0 + i as f64 * 86_400.0, open: c, high: c * 1.02, low: c * 0.98, close: c, volume: 1.0 } }).collect();
        let m: HashMap<&str, f64> = bar_metrics(&bars, "1d").into_iter().collect();
        assert_eq!(m["rsi"], 100.0);
        assert!((m["perf_1w"] - (359.0 / 354.0 - 1.0) * 100.0).abs() < 1e-9);
        assert!((m["adr"] - (1.02 / 0.98 - 1.0) * 100.0).abs() < 1e-9);
        assert!((m["vs_sma20"] - (359.0 / 349.5 - 1.0) * 100.0).abs() < 1e-9);
        assert!(m.contains_key("perf_ytd") && m.contains_key("perf_6m") && m.contains_key("atr_pct"));
        assert!(bar_metrics(&bars[..1], "1d").is_empty());
    }

    #[test]
    fn table_and_sort() {
        let s = Screen::parse(&json!({"name": "T", "filters": [{"field": "rel_volume", "min": 1}], "sort": "change", "desc": true})).unwrap();
        let a = Row::from_yahoo(&quote(), 0.0).unwrap();
        let mut b = a.clone();
        b.symbol = "MSFT".into();
        b.v.insert("change", -1.0);
        let mut c = a.clone();
        c.symbol = "ZZZ".into();
        c.v.remove("change");
        let mut rows = vec![c, b, a];
        s.sort_rows(&mut rows);
        assert_eq!(rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(), ["AAPL", "MSFT", "ZZZ"]);
        let t = s.table(&rows, &[]);
        assert_eq!(t["columns"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), ["price", "change", "volume", "market_cap", "rel_volume"]);
        assert_eq!(t["rows"][0]["cells"], json!(["200.00", "+2.50%", "90.00M", "3.00T", "2.00"]));
        assert_eq!(t["rows"][1]["tones"][1], -1);
        assert_eq!(t["rows"][2]["cells"][1], "–");
        assert_eq!(t["symbols"], json!(["AAPL", "MSFT", "ZZZ"]));
    }

    #[test]
    fn saving() {
        assert_eq!(builtin().len(), 10);
        let sc = json!({"name": "Mine", "filters": [{"field": "price", "min": "10"}]});
        let t = edit("{\"aiControl\":true}", &json!({"op": "save", "screen": sc})).unwrap();
        let v = view(&t, &["Main".into()]);
        assert_eq!(v["saved"].as_array().unwrap().len(), 1);
        assert_eq!(v["saved"][0]["filters"][0]["minText"], "10");
        assert_eq!(v["universes"][2]["id"], "sp500");
        assert_eq!(v["universes"].as_array().unwrap().last().unwrap()["id"], "watchlist:Main");
        let id = v["saved"][0]["id"].as_str().unwrap().to_string();
        // Saving under the same name replaces it and keeps the id.
        let t = edit(&t, &json!({"op": "save", "screen": {"name": "mine", "filters": [{"field": "price", "min": 20}]}})).unwrap();
        let s = find(&t, "MINE").unwrap();
        assert_eq!((s.id.as_str(), s.filters[0].min), (id.as_str(), Some(20.0)));
        assert!(edit(&t, &json!({"op": "save", "screen": {"name": "Top Gainers", "filters": []}})).is_err());
        let t = edit(&t, &json!({"op": "rename", "name": "Mine", "to": "Yours"})).unwrap();
        assert!(find(&t, "yours").is_some() && find(&t, &id).is_some());
        assert!(edit(&t, &json!({"op": "delete", "name": "Top Gainers"})).unwrap_err().contains("Built-in"));
        let t = edit(&t, &json!({"op": "delete", "id": id})).unwrap();
        assert!(!t.contains(KEY) && t.contains("aiControl"));
        assert!(find(&t, "top gainers").unwrap().builtin);
        let t2 = edit(&edit(&t, &json!({"op": "save", "screen": sc})).unwrap(), &json!({"op": "reset"})).unwrap();
        assert_eq!(t2, t);
    }

    #[test]
    fn field_names_follow_the_timeframe() {
        let f = fields_json();
        let of = |id: &str| f.as_array().unwrap().iter().find(|x| x["id"] == id).unwrap()["labels"].clone();
        assert_eq!(of("vs_sma50")["1w"], "Price vs 50-Week Average %");
        assert_eq!(of("vs_sma50")["1h"], "Price vs 50-Hour Average %");
        assert_eq!(of("vs_sma50")["1d"], "Price vs 50-Day Average %");
        assert_eq!(of("adr")["1w"], "Average Weekly Range % (20 Weeks)");
        assert_eq!(of("vs_sma50")["1q"], "Price vs 50-Quarter Average %");
        assert_eq!(of("adr")["1y"], "Average Yearly Range % (20 Years)");
        assert_eq!(Screen::parse(&json!({"timeframe": "Quarterly"})).unwrap().timeframe, "1q");
        assert_eq!(Screen::parse(&json!({"timeframe": "annual"})).unwrap().summary(), "US Stocks · Yearly bars");
        // Calendar numbers keep their names.
        assert_eq!(of("perf_1m")["1w"], of("perf_1m")["1d"]);
    }
}