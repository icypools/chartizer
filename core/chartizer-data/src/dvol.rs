//! Deribit's DVOL (bitcoin and ether implied volatility indices): the free
//! public API, at most ~1,000 points per call, paged back with its continuation.

use crate::{net, DataError, Quote};
use chartizer_core::bars::resample;
use chartizer_core::{symbols, Bar, Interval};

/// One answer's candles and its continuation (where the next page back ends, ms).
pub fn parse_page(body: &[u8]) -> (Vec<Bar>, Option<f64>) {
    let Some(v) = net::json(body) else { return (vec![], None) };
    let res = &v["result"];
    // `as? [[Any]]`: every row an array, else none; each row's numbers in order, whatever else it holds dropped.
    let rows: Vec<&Vec<serde_json::Value>> = res["data"].as_array().and_then(|a| a.iter().map(|r| r.as_array()).collect()).unwrap_or_default();
    let bars = rows
        .iter()
        .filter_map(|r| {
            let x: Vec<f64> = r.iter().filter_map(net::num).collect();
            (x.len() >= 5).then(|| Bar { time: x[0] / 1000.0, open: x[1], high: x[2], low: x[3], close: x[4], volume: 0.0 })
        })
        .collect();
    (bars, net::num(&res["continuation"]))
}

fn candles(cur: &str, resolution: &str, seconds: f64) -> Result<Vec<Bar>, DataError> {
    let now = net::now();
    let start_ms = ((now - seconds) * 1000.0) as i64;
    let mut end_ms = (now * 1000.0) as i64;
    let mut out = Vec::new();
    for _ in 0..8 {
        let url = format!(
            "https://www.deribit.com/api/v2/public/get_volatility_index_data?currency={cur}&start_timestamp={start_ms}&end_timestamp={end_ms}&resolution={resolution}"
        );
        let body = net::get(&url, &[("User-Agent", "Chartizer/0.1")], 15)?;
        if !net::json(&body).is_some_and(|v| v.is_object()) {
            return Err(DataError::BadResponse("Unexpected response".into()));
        }
        let (page, cont) = parse_page(&body);
        out.extend(page);
        match cont.map(|c| c as i64) {
            Some(c) if c > start_ms && c < end_ms => end_ms = c,
            _ => break,
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(out)
}

/// DVOL / ETHDVOL bars: minute candles for charts under an hour (a day and a half, or 5 days from 5 minutes up),
/// hourly for 180 days, daily for about 5 years.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let Some(cur) = symbols::dvol_currency(symbol) else { return Ok(vec![]) };
    let m = interval.minutes().unwrap_or(1440);
    let (res, span) = match m {
        ..=59 => ("60", 86_400.0 * if m < 5 { 1.5 } else { 5.0 }),
        60..=1439 => ("3600", 86_400.0 * 180.0),
        _ => ("1D", 86_400.0 * 2000.0),
    };
    Ok(resample(&candles(cur, res, span)?, interval, chrono_tz::America::New_York))
}

/// The latest minute's value against the previous day's close.
pub fn quote(symbol: &str) -> Option<Quote> {
    let cur = symbols::dvol_currency(symbol)?;
    let b = candles(cur, "1D", 86_400.0 * 3.0).ok()?;
    let last = *b.last()?;
    let live = candles(cur, "60", 600.0).ok().and_then(|x| x.last().map(|l| l.close)).unwrap_or(last.close);
    Some(Quote { price: live, previous_close: if b.len() > 1 { b[b.len() - 2].close } else { last.open }, ..Default::default() })
}
