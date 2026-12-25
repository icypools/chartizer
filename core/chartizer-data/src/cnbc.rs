//! CNBC: government bond yields with real OHLC (any country's) and the cash index
//! Yahoo keeps too little of (`symbols::cnbc_index`), free, no key. Bars kept a minute per symbol and
//! resolution.

use crate::{memo::Memo, net, DataError, Quote};
use chartizer_core::bars::{complete_days, day_turn, resample, weekends_folded};
use chartizer_core::lock;
use chartizer_core::ta::{max2, min2};
use chartizer_core::{names, symbols, Bar, Interval};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// A bars answer's rows (`barData.priceBars`); each candle made to hold its open and close.
pub fn parse_bars(v: &Value) -> Vec<Bar> {
    let rows = net::objects(&v["barData"]["priceBars"]).unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let n = |k: &str| r.get(k).and_then(net::num);
            let (t, o, h, l, c) = (n("tradeTimeinMills")?, n("open")?, n("high")?, n("low")?, n("close")?);
            Some(Bar { time: t / 1000.0, open: o, high: max2(max2(h, o), c), low: min2(min2(l, o), c), close: c, volume: 0.0 })
        })
        .collect()
}

/// A quote answer read for `pairs` (the app's symbol, CNBC's symbol): last and previous close ("4.895%"), and when it
/// traded.
pub fn parse_quotes(v: &Value, pairs: &[(String, String)]) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    let fq = &v["FormattedQuoteResult"]["FormattedQuote"];
    let list: Vec<&serde_json::Map<String, Value>> = match fq {
        Value::Object(o) => vec![o],
        _ => net::objects(fq).unwrap_or_default(),
    };
    let pct = |v: Option<&Value>| -> Option<f64> {
        let v = v?;
        match v {
            Value::String(s) => net::number(&s.replace(['%', ','], "")),
            _ => net::num(v),
        }
    };
    let mut by_sym: HashMap<String, Quote> = HashMap::new();
    for q in &list {
        let (Some(s), Some(last)) = (q.get("symbol").and_then(|s| s.as_str()), pct(q.get("last"))) else { continue };
        by_sym.insert(s.to_uppercase(), Quote { price: last, previous_close: pct(q.get("previous_day_closing")).unwrap_or(last), time: q.get("last_time").and_then(|t| net::iso8601_ms(t.as_str()?)), ..Default::default() });
    }
    for (s, cs) in pairs {
        let is = |q: &&&serde_json::Map<String, Value>| q.get("symbol").and_then(Value::as_str).is_some_and(|x| x.eq_ignore_ascii_case(cs));
        if let Some(q) = list.iter().find(is) {
            let text = |k: &str| q.get(k).and_then(Value::as_str);
            names::note(s, text("name"), text("exchange").filter(|_| symbols::cnbc_index(s).is_some()));
            names::note_currency(s, text("currencyCode").unwrap_or_default());
        }
        if let Some(q) = by_sym.get(&cs.to_uppercase()) {
            out.insert(s.clone(), *q);
        }
    }
    out
}

fn fetch(sym: &str, tf: &str, start: f64) -> Result<Arc<Vec<Bar>>, DataError> {
    static KEPT: Memo<String, Arc<Vec<Bar>>> = Memo::new(64);
    KEPT.get(format!("{sym}|{tf}"), 60.0, || load(sym, tf, start).map(Arc::new))
}

fn load(sym: &str, tf: &str, start: f64) -> Result<Vec<Bar>, DataError> {
    let f = "%Y%m%d%H%M%S";
    let url = format!(
        "https://ts-api.cnbc.com/harmony/app/bars/{sym}/{tf}/{}/{}/adjusted/EST5EDT.json",
        net::ny_format(start, f),
        net::ny_format(net::now() + 86_400.0, f)
    );
    let b = parse_bars(&net::get_json(&url, net::UA, 15)?);
    if b.is_empty() {
        return Err(DataError::BadResponse(format!("No CNBC data for {sym}")));
    }
    Ok(b)
}

/// A yield's or a cash index's (`symbols::cnbc_index`) bars: intraday from 5-minute or hourly bars (about 3 months),
/// longer ones from the daily bars since 1980, with the days CNBC leaves out of them (the one under way until it is
/// over) made from its hourly bars.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let Some(sym) = cnbc_name(symbol) else { return Ok(vec![]) };
    // From a whole hour: CNBC's bars start at the requested start's minute (asked at 10:02, the hourly bars came
    // stamped 02:02, 04:02 …).
    let start = ((net::now() - 95.0 * 86_400.0) / 3600.0).floor() * 3600.0;
    if let Some(m) = interval.minutes() {
        return Ok(resample(&fetch(&sym, if m % 60 == 0 { "1H" } else { "5M" }, start)?, interval, NY));
    }
    let (days, hours) = std::thread::scope(|s| {
        let hours = s.spawn(|| fetch(&sym, "1H", start).unwrap_or_default());
        (fetch(&sym, "1D", 315_532_800.0), hours.join().unwrap_or_default())
    });
    let days = weekends_folded(&days?, NY);
    if !hours.is_empty() {
        lock(&TURNS).insert(symbol.to_uppercase(), day_turn(&days, &hours, NY));
    }
    Ok(resample(&complete_days(&days, &hours, NY), interval, NY))
}

/// CNBC dates its daily bars by New York's calendar, whatever the market.
const NY: chrono_tz::Tz = chrono_tz::America::New_York;

static TURNS: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);

/// How many hours before New York's midnight CNBC starts `symbol`'s day (9 for a US yield), once its daily bars have
/// been loaded; None for another source's symbol.
pub fn day_turn_of(symbol: &str) -> Option<i64> {
    lock(&TURNS).get(&symbol.to_uppercase()).copied()
}

fn cnbc_name(symbol: &str) -> Option<String> {
    symbols::cnbc_symbol(symbol).or_else(|| symbols::cnbc_index(symbol).map(String::from))
}

/// Quotes for the symbols CNBC carries, in one request.
pub fn quotes(symbols_in: &[String]) -> HashMap<String, Quote> {
    let pairs: Vec<(String, String)> = symbols_in
        .iter()
        .filter_map(|s| Some((s.clone(), cnbc_name(s)?)))
        .collect();
    if pairs.is_empty() {
        return HashMap::new();
    }
    let list = pairs.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join("|");
    let url = format!(
        "https://quote.cnbc.com/quote-html-webservice/restQuote/symbolType/symbol?symbols={}&requestMethod=itv&noform=1&partnerId=2&fund=1&exthrs=1&output=json",
        net::query_encode(&list)
    );
    net::get_json(&url, net::UA, 15).map(|v| parse_quotes(&v, &pairs)).unwrap_or_default()
}
