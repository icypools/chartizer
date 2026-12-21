//! The saved portfolios (Portfolio.swift `PortfoliosFile`, Store's portfolio helpers, PortfolioView.swift): portfolios.json
//! in the Swift app's shape, so the file syncs between every platform, plus the editor's edits and what it shows.
//!
//! The file is a JSON array of portfolios as Swift's `JSONEncoder` writes them (`.prettyPrinted`, `.sortedKeys`,
//! `.iso8601` dates, upper-case UUID strings): `[{"base","dividends","holdings":[{"currency"?,"id","short","symbol",
//! "weight"}],"id","name","rebalance","start","startValue"}]`. `to_json` writes it byte for byte as Swift does.

use crate::format::printf_f;
use crate::portfolio::{self, Holding, Portfolio, PortfolioResult, Rebalance, CURRENCIES, DEFAULT_START_VALUE};
use crate::watchlist::{self, Watchlist, WatchlistFile, PORTFOLIOS_ID};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::{json, Map, Value};

/// A holding as saved: the engine's holding plus its id (an upper-case UUID).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedHolding {
    pub id: String,
    pub holding: Holding,
}

/// A portfolio as saved: the engine's portfolio plus its id and its holdings' ids.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPortfolio {
    pub id: String,
    pub name: String,
    pub holdings: Vec<SavedHolding>,
    /// Unix seconds.
    pub start: f64,
    pub start_value: f64,
    pub rebalance: Rebalance,
    pub dividends: bool,
    pub base: String,
}

/// One year before `now`, as the Swift default (`Calendar.date(byAdding: .year, value: -1)`), in UTC.
pub fn a_year_before(now: f64) -> f64 {
    use chrono::Datelike;
    let d = Utc.timestamp_opt(now.floor() as i64, 0).single().unwrap_or_default();
    let back = d.with_year(d.year() - 1).or_else(|| (d - chrono::Duration::days(1)).with_year(d.year() - 1)).unwrap_or(d);
    back.timestamp() as f64
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// A watchlist's rows as a portfolio's holdings: each symbol once, equally weighted (percent, two decimals, rounded down). Section
/// headers, portfolios and repeats are left out.
pub fn equal_holdings(symbols: &[String]) -> Vec<(String, f64)> {
    let mut syms: Vec<String> = vec![];
    for x in symbols.iter().map(|x| x.trim().to_uppercase()) {
        let skip = x.is_empty() || watchlist::section(&x).is_some() || x.starts_with(portfolio::PREFIX) || x.starts_with(portfolio::GEO_PREFIX);
        if !skip && !syms.contains(&x) {
            syms.push(x);
        }
    }
    // Rounded down, so the longs never add up to more than 100 %.
    let w = (10_000.0 / syms.len().max(1) as f64).floor() / 100.0;
    syms.into_iter().map(|s| (s, w)).collect()
}

/// A basket's members as holdings weighted by market cap, as an index fund holds them (percent, two decimals,
/// rounded down). Members without a cap are left out; with no caps at all (offline), equal weights.
pub fn cap_holdings(symbols: &[String], caps: &std::collections::HashMap<String, f64>) -> Vec<(String, f64)> {
    let with: Vec<(&String, f64)> = symbols.iter().filter_map(|s| caps.get(s).filter(|c| **c > 0.0).map(|c| (s, *c))).collect();
    let total: f64 = with.iter().map(|x| x.1).sum();
    if with.is_empty() {
        return equal_holdings(symbols);
    }
    let mut out: Vec<(String, f64)> = with.into_iter().map(|(s, c)| (s.clone(), (c / total * 10_000.0).floor() / 100.0)).filter(|x| x.1 > 0.0).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    out
}

impl SavedPortfolio {
    /// A new portfolio as the editor starts one: SPY 60 % and TLT 40 %, bought a year ago.
    pub fn new(id: String, name: &str, now: f64) -> SavedPortfolio {
        SavedPortfolio {
            id,
            name: name.to_string(),
            holdings: vec![
                SavedHolding { id: watchlist::new_id(), holding: Holding { symbol: "SPY".into(), weight: 60.0, short: false, currency: None } },
                SavedHolding { id: watchlist::new_id(), holding: Holding { symbol: "TLT".into(), weight: 40.0, short: false, currency: None } },
            ],
            start: a_year_before(now),
            start_value: DEFAULT_START_VALUE,
            rebalance: Rebalance::Never,
            dividends: false,
            base: "USD".into(),
        }
    }

    /// What the engine charts.
    pub fn engine(&self) -> Portfolio {
        Portfolio {
            name: self.name.clone(),
            holdings: self.holdings.iter().map(|h| h.holding.clone()).collect(),
            start: self.start,
            start_value: self.start_value,
            rebalance: self.rebalance,
            dividends: self.dividends,
            base: self.base.clone(),
        }
    }

    pub fn symbol(&self) -> String {
        format!("{}{}", portfolio::PREFIX, Portfolio::symbol_name(&self.name))
    }
    pub fn geo_symbol(&self) -> String {
        format!("{}{}", portfolio::GEO_PREFIX, Portfolio::symbol_name(&self.name))
    }

    /// Tidied as the editor's Save does: base upper-case (USD when empty), symbols trimmed and upper-cased, an empty
    /// currency is none.
    pub fn normalize(&mut self) {
        let mut e = self.engine();
        portfolio::normalize(&mut e);
        self.base = e.base;
        for (h, n) in self.holdings.iter_mut().zip(e.holdings) {
            h.holding = n;
        }
    }

    /// The weight a new holding starts with: what longs leave, at least 1 %.
    pub fn new_holding_weight(&self) -> f64 {
        self.engine().new_holding_weight()
    }

    /// Parses one portfolio in the Swift shape. Missing keys get the Swift defaults (and fresh ids).
    pub fn from_json(v: &Value) -> Option<SavedPortfolio> {
        let o = v.as_object()?;
        let holdings: Vec<SavedHolding> = o
            .get("holdings")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|h| {
                        let h = h.as_object()?;
                        Some(SavedHolding {
                            id: h.get("id").and_then(Value::as_str).map(str::to_uppercase).unwrap_or_else(watchlist::new_id),
                            holding: Holding {
                                symbol: h.get("symbol").and_then(Value::as_str).unwrap_or("").to_string(),
                                weight: h.get("weight").and_then(Value::as_f64).unwrap_or(0.0),
                                short: h.get("short").and_then(Value::as_bool).unwrap_or(false),
                                currency: h.get("currency").and_then(Value::as_str).map(String::from),
                            },
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let name = o.get("name").and_then(Value::as_str).unwrap_or("");
        Some(SavedPortfolio {
            id: o.get("id").and_then(Value::as_str).map(str::to_uppercase).unwrap_or_else(watchlist::new_id),
            name: if is_old_sample(name, &holdings) { "Sixty Forty".into() } else { name.to_string() },
            holdings,
            start: o.get("start").and_then(parse_date).unwrap_or_else(|| a_year_before(now())),
            start_value: o.get("startValue").and_then(Value::as_f64).unwrap_or(DEFAULT_START_VALUE),
            rebalance: o.get("rebalance").and_then(Value::as_str).and_then(Rebalance::from_name).unwrap_or(Rebalance::Never),
            dividends: o.get("dividends").and_then(Value::as_bool).unwrap_or(false),
            base: o.get("base").and_then(Value::as_str).unwrap_or("USD").to_string(),
        })
    }

    /// In the Swift shape (every key Swift's decoder needs; `currency` only when set).
    pub fn to_value(&self) -> Value {
        let holdings: Vec<Value> = self
            .holdings
            .iter()
            .map(|h| {
                let mut m = Map::new();
                if let Some(c) = &h.holding.currency {
                    m.insert("currency".into(), json!(c));
                }
                m.insert("id".into(), json!(h.id));
                m.insert("short".into(), json!(h.holding.short));
                m.insert("symbol".into(), json!(h.holding.symbol));
                m.insert("weight".into(), json!(h.holding.weight));
                Value::Object(m)
            })
            .collect();
        json!({
            "base": self.base,
            "dividends": self.dividends,
            "holdings": holdings,
            "id": self.id,
            "name": self.name,
            "rebalance": self.rebalance.name(),
            "start": iso8601(self.start),
            "startValue": self.start_value,
        })
    }

    /// Identifies the portfolio's content (a computed series belongs to the portfolio only while this is unchanged).
    pub fn fingerprint(&self) -> String {
        self.to_value().to_string()
    }
}

/// Swift's `.iso8601` date: whole seconds, UTC ("2024-01-02T14:30:00Z").
pub fn iso8601(t: f64) -> String {
    Utc.timestamp_opt(t.floor() as i64, 0).single().map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}

/// A date as ISO-8601 (with or without fractional seconds or an offset), "YYYY-MM-DD" (that day's midnight UTC: a
/// start is a calendar day, `start_day`) or unix seconds.
pub fn parse_date(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let s = v.as_str()?.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.timestamp() as f64 + d.timestamp_subsec_nanos() as f64 / 1e9);
    }
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    Some(utc_day_start(d))
}

/// Midnight UTC of a calendar day: how every shell and AI control save a portfolio's start ("Bought on").
pub fn utc_day_start(d: NaiveDate) -> f64 {
    Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default()).timestamp() as f64
}

/// The calendar day a portfolio's start names ("YYYY-MM-DD", what every editor shows as "Bought on"): a start at
/// midnight UTC (AI control's and every editor's since) is that UTC day wherever the device is, so New York doesn't
/// show the day before; any other time (a start saved by an older editor: midnight on that device, or a year back
/// to the second) is the day it falls on in `tz`, the zone it was picked in.
pub fn start_day(t: f64, tz: chrono_tz::Tz) -> String {
    let secs = t.floor() as i64;
    let at = Utc.timestamp_opt(secs, 0).single().unwrap_or_default();
    if secs.rem_euclid(86_400) == 0 {
        at.format("%Y-%m-%d").to_string()
    } else {
        at.with_timezone(&tz).format("%Y-%m-%d").to_string()
    }
}

/// portfolios.json: the saved portfolios in order.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PortfoliosFile {
    pub portfolios: Vec<SavedPortfolio>,
}

/// The sample Linux, Windows and Android saved the first time Portfolios was opened, until 2026-12-21, untouched: its
/// name was in sentence case. A name the person typed stays as typed. (The symbol, SIXTY_FORTY, is the same.)
fn is_old_sample(name: &str, h: &[SavedHolding]) -> bool {
    let held = |h: &SavedHolding, s: &str, w: f64| h.holding.symbol == s && h.holding.weight == w && !h.holding.short;
    name == "Sixty forty" && h.len() == 2 && held(&h[0], "SPY", 60.0) && held(&h[1], "TLT", 40.0)
}

impl PortfoliosFile {
    /// Parses the file; an empty, missing or unreadable one is no portfolios (as Swift's `load`).
    pub fn parse(json: &str) -> PortfoliosFile {
        let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
        // Also accept `{"portfolios":[…]}`.
        let arr = v.as_array().or_else(|| v["portfolios"].as_array()).cloned().unwrap_or_default();
        PortfoliosFile { portfolios: arr.iter().filter_map(SavedPortfolio::from_json).collect() }
    }

    pub fn to_value(&self) -> Value {
        Value::Array(self.portfolios.iter().map(SavedPortfolio::to_value).collect())
    }

    /// As Swift's encoder writes it (pretty-printed, sorted keys), so a file round-trips unchanged.
    pub fn to_json(&self) -> String {
        swift_json(&self.to_value())
    }

    /// The engine portfolios, for the data layer's book.
    pub fn engines(&self) -> Vec<Portfolio> {
        self.portfolios.iter().map(SavedPortfolio::engine).collect()
    }

    /// By chart symbol ("PF:NAME", "PFGEO:NAME"), name or id (Store.portfolio).
    pub fn find(&self, symbol_or_name: &str) -> Option<&SavedPortfolio> {
        let u = symbol_or_name.trim().to_uppercase();
        let n = Portfolio::symbol_name(symbol_or_name);
        self.portfolios.iter().find(|p| p.symbol() == u || p.geo_symbol() == u || Portfolio::symbol_name(&p.name) == n || p.id == u)
    }

    pub fn by_id(&self, id: &str) -> Option<&SavedPortfolio> {
        let u = id.to_uppercase();
        self.portfolios.iter().find(|p| p.id == u)
    }

    fn index(&self, id: &str) -> Option<usize> {
        let u = id.to_uppercase();
        self.portfolios.iter().position(|p| p.id == u)
    }

    fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let n = Portfolio::symbol_name(name);
        self.portfolios.iter().any(|p| Some(p.id.as_str()) != except && Portfolio::symbol_name(&p.name) == n)
    }

    /// A unique name: "Portfolio", "Portfolio 2"…
    pub fn new_name(&self, base: &str) -> String {
        if !self.name_taken(base, None) {
            return base.to_string();
        }
        self.numbered(base, |b, k| format!("{b} {k}"))
    }

    /// The copy's name: "NAME Copy", "NAME Copy 2"…
    pub fn copy_name(&self, name: &str) -> String {
        let first = format!("{name} Copy");
        if !self.name_taken(&first, None) {
            return first;
        }
        self.numbered(name, |b, k| format!("{b} Copy {k}"))
    }

    /// The first free `make(base, k)` for k = 2, 3… A symbol keeps 24 characters, so for a long base every k past
    /// some point gives the same symbol and the count alone never finds a free one (the app used to hang there).
    /// Past a bound no real list reaches, the base loses characters from its end until a name is free.
    fn numbered(&self, base: &str, make: impl Fn(&str, usize) -> String) -> String {
        let bound = 1000 + 10 * self.portfolios.len();
        for k in 2..bound {
            let n = make(base, k);
            if !self.name_taken(&n, None) {
                return n;
            }
        }
        let mut chars = crate::swift_json::characters(base);
        loop {
            chars.pop();
            let b: String = chars.concat();
            for k in 2..(self.portfolios.len() + 3) {
                let n = make(b.trim_end(), k);
                if !self.name_taken(&n, None) {
                    return n;
                }
            }
        }
    }

    /// Problems that keep a portfolio from being charted, with a clash of names (the editor's list).
    pub fn problems(&self, p: &SavedPortfolio) -> Vec<String> {
        let mut out: Vec<String> = p.engine().problems().into_iter().map(String::from).collect();
        if self.portfolios.iter().any(|o| o.id != p.id && o.symbol() == p.symbol()) {
            out.push("Another portfolio already has this name.".into());
        }
        out
    }

    /// Adds a copy of portfolio `id` under `new_id`, right after it; returns the copy's id.
    pub fn duplicate(&mut self, id: &str, new_id: String) -> Option<String> {
        let i = self.index(id)?;
        let mut c = self.portfolios[i].clone();
        c.id = new_id.clone();
        c.name = self.copy_name(&self.portfolios[i].name);
        for h in &mut c.holdings {
            h.id = watchlist::new_id();
        }
        self.portfolios.push(c);
        Some(new_id)
    }

    /// Renames portfolio `id`; refused (false) for an empty name or one another portfolio charts as.
    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        let Some(i) = self.index(id) else { return false };
        if Portfolio::symbol_name(name).is_empty() || self.name_taken(name, Some(&self.portfolios[i].id.clone())) {
            return false;
        }
        self.portfolios[i].name = name.to_string();
        true
    }

    /// Applies one edit (`portfolioEdit`'s `op`). Returns the id the editor should show afterwards (the new or copied
    /// portfolio, the edited one, or after a delete the first one left), or an error.
    ///
    /// `{"op":"new","id"?,"name"?}`, `{"op":"save","portfolio":{…Swift shape…}}` (inserts or replaces by id),
    /// `{"op":"rename","id","name"}`, `{"op":"duplicate","id","newId"?}`, `{"op":"delete","id"}`,
    /// `{"op":"addHolding","id","symbol"?,"weight"?,"short"?,"currency"?,"holdingId"?}`,
    /// `{"op":"setHolding","id","holding":<holding id or index>,"symbol"?,"weight"?,"short"?,"currency"?}` (currency
    /// null or "" = automatic), `{"op":"removeHolding","id","holding"}`, `{"op":"moveHolding","id","from","to"}`,
    /// `{"op":"set","id","name"?,"start"?,"startValue"?,"rebalance"?,"dividends"?,"base"?}` (`start`: ISO-8601,
    /// "YYYY-MM-DD" or unix seconds).
    pub fn apply(&mut self, op: &Value) -> Result<Option<String>, String> {
        let st = |k: &str| op.get(k).and_then(Value::as_str).map(String::from);
        let id = st("id").map(|s| s.to_uppercase());
        let need = |this: &PortfoliosFile| -> Result<usize, String> {
            id.as_deref().and_then(|i| this.index(i)).ok_or_else(|| format!("No portfolio with id {}", id.clone().unwrap_or_default()))
        };
        match op.get("op").and_then(Value::as_str).unwrap_or("") {
            "new" => {
                let name = st("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| self.new_name("Portfolio"));
                let name = if self.name_taken(&name, None) { self.new_name(&name) } else { name };
                let pid = id.unwrap_or_else(watchlist::new_id);
                if self.index(&pid).is_some() {
                    return Err(format!("A portfolio with id {pid} exists"));
                }
                let mut p = SavedPortfolio::new(pid.clone(), &name, now());
                // "symbols" (a watchlist's rows): the portfolio holds each once, equally weighted, instead of the
                // starting SPY / TLT. Section headers, other portfolios and repeats are left out.
                if let Some(list) = op.get("symbols").and_then(Value::as_array) {
                    let syms: Vec<String> = list.iter().filter_map(Value::as_str).map(String::from).collect();
                    let hs = equal_holdings(&syms);
                    if hs.is_empty() {
                        return Err("That watchlist has no symbols to hold.".into());
                    }
                    p.holdings = hs.into_iter().map(|(symbol, weight)| SavedHolding { id: watchlist::new_id(), holding: Holding { symbol, weight, short: false, currency: None } }).collect();
                }
                // "holdings" ([{symbol, weight}]: a sector basket's, from `basketHoldings`): held as given.
                if let Some(list) = op.get("holdings").and_then(Value::as_array) {
                    let hs: Vec<SavedHolding> = list
                        .iter()
                        .filter_map(|h| Some(SavedHolding { id: watchlist::new_id(), holding: Holding { symbol: h["symbol"].as_str()?.to_uppercase(), weight: h["weight"].as_f64()?, short: false, currency: None } }))
                        .collect();
                    if hs.is_empty() {
                        return Err("That basket has no symbols to hold.".into());
                    }
                    p.holdings = hs;
                }
                self.portfolios.push(p);
                Ok(Some(pid))
            }
            "save" => {
                let mut p = SavedPortfolio::from_json(&op["portfolio"]).ok_or("No portfolio to save")?;
                p.normalize();
                let pid = p.id.clone();
                match self.index(&pid) {
                    Some(i) => self.portfolios[i] = p,
                    None => self.portfolios.push(p),
                }
                Ok(Some(pid))
            }
            "rename" => {
                let i = need(self)?;
                let pid = self.portfolios[i].id.clone();
                let name = st("name").unwrap_or_default();
                if self.portfolios[i].name == name.trim() {
                    return Ok(Some(pid));
                }
                if !self.rename(&pid, &name) {
                    return Err(if Portfolio::symbol_name(&name).is_empty() {
                        "Give it a name (letters and digits).".into()
                    } else {
                        "Another portfolio already has this name.".into()
                    });
                }
                Ok(Some(pid))
            }
            "duplicate" => {
                let i = need(self)?;
                let pid = self.portfolios[i].id.clone();
                let nid = st("newId").map(|s| s.to_uppercase()).unwrap_or_else(watchlist::new_id);
                Ok(self.duplicate(&pid, nid))
            }
            "delete" => {
                let i = need(self)?;
                self.portfolios.remove(i);
                Ok(self.portfolios.first().map(|p| p.id.clone()))
            }
            "addHolding" => {
                let i = need(self)?;
                let p = &mut self.portfolios[i];
                let w = op.get("weight").and_then(Value::as_f64).unwrap_or_else(|| p.new_holding_weight());
                p.holdings.push(SavedHolding {
                    id: st("holdingId").map(|s| s.to_uppercase()).unwrap_or_else(watchlist::new_id),
                    holding: Holding {
                        symbol: st("symbol").unwrap_or_default().trim().to_uppercase(),
                        weight: w,
                        short: op.get("short").and_then(Value::as_bool).unwrap_or(false),
                        currency: st("currency").map(|c| c.trim().to_string()).filter(|c| !c.is_empty()),
                    },
                });
                Ok(Some(p.id.clone()))
            }
            "setHolding" | "removeHolding" => {
                let i = need(self)?;
                let p = &mut self.portfolios[i];
                let k = match &op["holding"] {
                    Value::String(h) => p.holdings.iter().position(|x| x.id == h.to_uppercase()),
                    Value::Number(n) => n.as_u64().map(|n| n as usize).filter(|n| *n < p.holdings.len()),
                    _ => None,
                }
                .ok_or("No such holding")?;
                if op["op"] == "removeHolding" {
                    p.holdings.remove(k);
                } else {
                    let h = &mut p.holdings[k].holding;
                    if let Some(s) = st("symbol") {
                        h.symbol = s.trim().to_uppercase();
                    }
                    if let Some(w) = op.get("weight").and_then(Value::as_f64) {
                        h.weight = w;
                    }
                    if let Some(s) = op.get("short").and_then(Value::as_bool) {
                        h.short = s;
                    }
                    if op.get("currency").is_some() {
                        h.currency = st("currency").map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
                    }
                }
                Ok(Some(p.id.clone()))
            }
            "moveHolding" => {
                let i = need(self)?;
                let p = &mut self.portfolios[i];
                let n = |k: &str| op.get(k).and_then(Value::as_u64).map(|x| x as usize);
                if let (Some(f), Some(t)) = (n("from"), n("to")) {
                    if f < p.holdings.len() && t < p.holdings.len() {
                        let h = p.holdings.remove(f);
                        p.holdings.insert(t, h);
                    }
                }
                Ok(Some(p.id.clone()))
            }
            "set" => {
                let i = need(self)?;
                let pid = self.portfolios[i].id.clone();
                if let Some(name) = st("name") {
                    if self.portfolios[i].name != name.trim() && !self.rename(&pid, &name) {
                        return Err("Another portfolio already has this name, or it has no letters or digits.".into());
                    }
                }
                let p = &mut self.portfolios[i];
                if let Some(t) = op.get("start").and_then(parse_date) {
                    p.start = t;
                }
                if let Some(v) = op.get("startValue").and_then(Value::as_f64) {
                    p.start_value = v;
                }
                if let Some(r) = st("rebalance") {
                    p.rebalance = Rebalance::from_name(&r.to_lowercase()).ok_or_else(|| format!("Unknown rebalance {r}"))?;
                }
                if let Some(d) = op.get("dividends").and_then(Value::as_bool) {
                    p.dividends = d;
                }
                if let Some(b) = st("base") {
                    p.base = b;
                    p.normalize();
                }
                Ok(Some(pid))
            }
            other => Err(format!("unknown op {other}")),
        }
    }
}

/// After the portfolios change (`old` → `self`): a renamed portfolio's symbol follows in every watchlist, then the
/// "Portfolios" list is kept equal to the saved portfolios: there once one exists, gone when none is left (unless it
/// is the only list). Store.portfoliosChanged / syncPortfoliosList. Returns whether the watchlists changed.
pub fn sync_watchlists(old: &PortfoliosFile, new: &PortfoliosFile, wl: &mut WatchlistFile) -> bool {
    let before = wl.clone();
    for o in &old.portfolios {
        if let Some(n) = new.by_id(&o.id) {
            let (os, ns) = (o.symbol(), n.symbol());
            if os != ns {
                for w in &mut wl.watchlists {
                    for s in &mut w.symbols {
                        if *s == os {
                            *s = ns.clone();
                        }
                    }
                }
            }
        }
    }
    let syms: Vec<String> = new.portfolios.iter().map(SavedPortfolio::symbol).collect();
    if let Some(i) = wl.watchlists.iter().position(Watchlist::is_portfolios) {
        if syms.is_empty() {
            if wl.watchlists.len() > 1 {
                wl.watchlists.remove(i);
                if wl.selected_list_id.as_deref() == Some(PORTFOLIOS_ID) {
                    wl.selected_list_id = wl.watchlists.first().map(|w| w.id.clone());
                }
            }
        } else if wl.watchlists[i].symbols != syms || wl.watchlists[i].name != "Portfolios" {
            wl.watchlists[i].symbols = syms;
            wl.watchlists[i].name = "Portfolios".into();
        }
    } else if !syms.is_empty() {
        wl.watchlists.push(Watchlist { id: PORTFOLIOS_ID.into(), name: "Portfolios".into(), symbols: syms });
    }
    *wl != before
}

/// C `%.4g` (the editor's weight summary).
/// "Long 60 % · Short 0 % · Cash 40 %": the editor's line under the holdings.
pub fn weight_summary(long: f64, short: f64, cash: f64) -> String {
    format!("Long {} % · Short {} % · Cash {} %", g4(long), g4(short), g4(cash))
}

pub fn g4(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v.is_finite() { "0".into() } else { format!("{v}") };
    }
    let e = format!("{:.3e}", v);
    let exp: i32 = e.split_once('e').map(|(_, x)| x.parse().unwrap_or(0)).unwrap_or(0);
    let trim = |s: String| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if !(-4..4).contains(&exp) {
        let (m, _) = e.split_once('e').unwrap();
        return format!("{}e{}{:02}", trim(m.to_string()), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    trim(printf_f(v, (3 - exp) as usize, false))
}

/// The editor's content for portfolio `p` (PortfolioView.swift).
///
/// `result`: its latest computed daily series, when it belongs to `p` as saved (shows "now": drifted weights, P&L,
/// value). `currency(symbol)`: the currency a holding's quotes say it trades in, when known. `gains`: each saved
/// portfolio's return since its start, in percent, by id, when its series is known (the list of portfolios).
///
/// `{"id","name","symbol","geoSymbol","saved","start","startIso","startValue","rebalance","rebalanceOptions",
/// "dividends","base","currencies","holdings":[{"id","symbol","display","weight","short","side","currency"(set or
/// null),"detected","shown","foreign","pinned","weightNow"?,"pnl"?}],"longWeight","shortWeight","cashWeight",
/// "weightSummary","overLong","newHoldingWeight","problems","chartable","now":{"columns","rows":[{"symbol","start","now","pnl","up"}],"valueLine","value","gain","startedAt","rebalances",
/// "cash","note"}|null,"portfolios":[{"id","name","symbol","summary","gain"}]}`.
pub fn view(
    file: &PortfoliosFile,
    p: &SavedPortfolio,
    result: Option<&PortfolioResult>,
    currency: &dyn Fn(&str) -> Option<String>,
    gains: &dyn Fn(&str) -> Option<f64>,
) -> Value {
    let e = p.engine();
    let base = p.base.trim().to_uppercase();
    let result = result.filter(|r| r.weights.last().map(|w| w.len()) == Some(p.holdings.len()) && r.pnl.len() == p.holdings.len());
    let holdings: Vec<Value> = p
        .holdings
        .iter()
        .enumerate()
        .map(|(k, h)| {
            let sym = h.holding.symbol.trim().to_uppercase();
            let detected = if sym.is_empty() { None } else { currency(&sym) };
            let shown = h.holding.currency.clone().or(detected.clone());
            let foreign = shown.as_ref().map(|c| portfolio::major_currency(c).0 != base).unwrap_or(false);
            let mut j = json!({
                "id": h.id,
                "symbol": h.holding.symbol,
                "display": crate::symbols::display(&h.holding.symbol),
                "weight": h.holding.weight,
                "short": h.holding.short,
                "side": if h.holding.short { "short" } else { "long" },
                "currency": h.holding.currency,
                "detected": detected,
                "shown": shown,
                "foreign": foreign,
                "pinned": h.holding.currency.is_some(),
            });
            if let Some(r) = result {
                j["weightNow"] = json!(r.weights.last().map(|w| w[k] * 100.0).unwrap_or(0.0));
                j["pnl"] = json!(r.pnl[k]);
            }
            j
        })
        .collect();
    let now = result.and_then(|r| {
        let v = r.bars.last()?.close;
        let started = r.started_at;
        let note = started.map(|s| {
            let d = Utc.timestamp_opt(s as i64, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default();
            let reb = if r.rebalances.is_empty() { String::new() } else { format!(", rebalanced {}×", r.rebalances.len()) };
            format!("Started {d}{reb} (as of the last chart of it).")
        });
        // The Mac's table: a row a holding (its weight at the start and now, its P&L), then the value line.
        let rows: Vec<Value> = p.holdings.iter().enumerate().map(|(k, h)| {
            let (start, now, pnl, up) = portfolio::editor_row(&h.holding, r.weights.last().map(|w| w[k]), Some(r.pnl[k]));
            json!({"symbol": crate::symbols::display(&h.holding.symbol), "start": start, "now": now, "pnl": pnl, "up": up})
        }).collect();
        Some(json!({
            "columns": ["Start", "Now", "P&L"],
            "rows": rows,
            "valueLine": portfolio::value_line(v, p.start_value),
            "value": v,
            "gain": if p.start_value > 0.0 { (v / p.start_value - 1.0) * 100.0 } else { 0.0 },
            "startedAt": started,
            "rebalances": r.rebalances.len(),
            "cash": r.cash,
            "note": note,
        }))
    });
    let mut currencies: Vec<String> = CURRENCIES.iter().map(|c| c.to_string()).collect();
    if !currencies.contains(&base) && !base.is_empty() {
        currencies.push(base.clone());
    }
    let problems = file.problems(p);
    let (lw, sw, cw) = (e.long_weight(), e.short_weight(), e.cash_weight());
    json!({
        "id": p.id,
        "name": p.name,
        "symbol": p.symbol(),
        "geoSymbol": p.geo_symbol(),
        "saved": file.by_id(&p.id).is_some(),
        "start": p.start,
        "startIso": iso8601(p.start),
        "startDay": start_day(p.start, crate::timezones::local_zone()),
        "startValue": p.start_value,
        "rebalance": p.rebalance.name(),
        "rebalanceOptions": Rebalance::ALL.iter().map(|r| {
            let n = r.name();
            json!({"value": n, "title": n[..1].to_uppercase() + &n[1..]})
        }).collect::<Vec<_>>(),
        "dividends": p.dividends,
        "base": base,
        "currencies": currencies,
        "holdings": holdings,
        "longWeight": lw,
        "shortWeight": sw,
        "cashWeight": cw,
        "weightSummary": weight_summary(lw, sw, cw),
        "overLong": lw > 100.0001,
        "newHoldingWeight": p.new_holding_weight(),
        "chartable": problems.is_empty(),
        "problems": problems,
        "now": now,
        "portfolios": file.portfolios.iter().map(|q| json!({
            "id": q.id,
            "name": q.name,
            "symbol": q.symbol(),
            "summary": q.holdings.iter().take(4).map(|h| crate::symbols::display(&h.holding.symbol)).collect::<Vec<_>>().join(", "),
            "gain": gains(&q.id),
        })).collect::<Vec<_>>(),
    })
}

// MARK: - Swift's JSONEncoder output (.prettyPrinted, .sortedKeys)

/// `v` as Swift's `JSONEncoder` with `.prettyPrinted` and `.sortedKeys` writes it (crate::swift_json).
pub fn swift_json(v: &Value) -> String {
    crate::swift_json::encoder(v, true)
}

// MARK: - portfolios.json as the Swift app reads it (PortfoliosFile.load: Swift's decoder, every key required)

fn strict_holding(v: &Value) -> Option<()> {
    let o = v.as_object()?;
    watchlist::swift_uuid(o.get("id")?.as_str()?)?;
    o.get("symbol")?.as_str()?;
    o.get("weight")?.as_f64()?;
    o.get("short")?.as_bool()?;
    match o.get("currency") {
        None | Some(Value::Null) | Some(Value::String(_)) => Some(()),
        _ => None,
    }
}

fn strict_portfolio(v: &Value) -> Option<()> {
    let o = v.as_object()?;
    watchlist::swift_uuid(o.get("id")?.as_str()?)?;
    o.get("name")?.as_str()?;
    for h in o.get("holdings")?.as_array()? {
        strict_holding(h)?;
    }
    crate::strategies::parse_iso(o.get("start")?.as_str()?)?;
    o.get("startValue")?.as_f64()?;
    Rebalance::from_name(o.get("rebalance")?.as_str()?)?;
    o.get("dividends")?.as_bool()?;
    o.get("base")?.as_str()?;
    Some(())
}

impl PortfoliosFile {
    /// The file as `PortfoliosFile.load` reads it: None (no portfolios) when Swift's decoder would fail.
    pub fn parse_swift(text: &str) -> Option<PortfoliosFile> {
        let v: Value = serde_json::from_str(text).ok()?;
        for p in v.as_array()? {
            strict_portfolio(p)?;
        }
        Some(PortfoliosFile::parse(text))
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    fn book(names: &[&str]) -> PortfoliosFile {
        PortfoliosFile { portfolios: names.iter().map(|n| SavedPortfolio::new(String::new(), n, 0.0)).collect() }
    }

    #[test]
    fn the_old_sample_is_in_title_case() {
        let file = |name: &str, spy: f64| format!(r#"[{{"id":"A","name":"{name}","holdings":[{{"id":"B","symbol":"SPY","weight":{spy}}},{{"id":"C","symbol":"TLT","weight":40}}]}}]"#);
        let name = |t: &str| PortfoliosFile::parse(t).portfolios[0].name.clone();
        assert_eq!(name(&file("Sixty forty", 60.0)), "Sixty Forty");
        // The person's own names stay as typed.
        assert_eq!(name(&file("sixty forty", 60.0)), "sixty forty");
        assert_eq!(name(&file("Sixty forty", 50.0)), "Sixty forty");
        assert_eq!(Portfolio::symbol_name("Sixty forty"), Portfolio::symbol_name("Sixty Forty"));
    }

    #[test]
    fn short_names_count_up() {
        let f = book(&["Portfolio", "Portfolio 2", "Growth Copy"]);
        assert_eq!(f.new_name("Portfolio"), "Portfolio 3");
        assert_eq!(f.new_name("Income"), "Income");
        assert_eq!(f.copy_name("Growth"), "Growth Copy 2");
    }

    #[test]
    fn long_names_finish() {
        // The 24-character symbol cuts the number off, so every "… copy k" is the same symbol.
        let long = "Very long portfolio name here";
        let f = book(&[long]);
        let c = f.copy_name(long);
        assert!(!f.name_taken(&c, None), "{c}");
        let g = book(&[long, &c]);
        let c2 = g.copy_name(long);
        assert!(!g.name_taken(&c2, None) && c2 != c, "{c2}");
        let n = g.new_name(long);
        assert!(!g.name_taken(&n, None), "{n}");
    }
}

#[cfg(test)]
mod from_watchlist_tests {
    use super::*;

    #[test]
    fn a_watchlist_becomes_equal_holdings() {
        let rows: Vec<String> = ["###TECH", "aapl", "MSFT", "AAPL", "PF:MINE", " nvda "].iter().map(|s| s.to_string()).collect();
        assert_eq!(equal_holdings(&rows), vec![("AAPL".to_string(), 33.33), ("MSFT".to_string(), 33.33), ("NVDA".to_string(), 33.33)]);
        let mut f = PortfoliosFile { portfolios: vec![] };
        let id = f.apply(&json!({"op": "new", "name": "Tech", "symbols": rows})).unwrap().unwrap();
        let p = f.by_id(&id).unwrap();
        assert_eq!(p.holdings.iter().map(|h| h.holding.symbol.as_str()).collect::<Vec<_>>(), ["AAPL", "MSFT", "NVDA"]);
        assert!(f.apply(&json!({"op": "new", "symbols": ["###ONLY"]})).is_err());
    }
}
