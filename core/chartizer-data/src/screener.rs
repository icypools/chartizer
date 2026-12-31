//! Runs a screen (chartizer_core::screener): US stocks and ETFs through Yahoo's screener (it applies the filters it
//! knows and answers quote rows, 250 a page), a watchlist through Yahoo's quote rows for its symbols; the rest of the
//! filters are checked here on the rows, and the technical ones on a year of daily bars per candidate.

use crate::{day_list::{DayList, Fetched}, memo::Memo, net, DataError};
use chartizer_core::format::thousands;
use chartizer_core::lock;
use chartizer_core::screener::{self, bar_metrics, Row, Screen};
use chartizer_core::{baskets, bars::resample, symbols, Interval};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

const SCREENER: &str = "https://query1.finance.yahoo.com/v1/finance/screener?lang=en-US&region=US&formatted=false&corsDomain=finance.yahoo.com";
const PAGE: usize = 250;
/// The most rows read from Yahoo for one run (the checks made here need rows beyond the ones shown).
const MAX_ROWS: usize = 2000;
/// The most symbols whose daily bars are fetched for one run.
const MAX_BARS: usize = 300;
pub const DEFAULT_LIMIT: usize = 100;
pub const MAX_LIMIT: usize = 500;
/// How long a symbol's numbers from bars are reused.
const BARS_TTL: f64 = 600.0;

/// The sectors a stock screen can pick, from Yahoo's list of what its screener filters on, kept a day: when it was
/// downloaded on the first line, then a sector a line.
static SECTORS: DayList<Vec<String>> = DayList::new("sectors.txt", read_sectors, fetch_sectors, || ());

fn read_sectors(file: &str) -> Option<(Vec<String>, f64)> {
    let (t, rows) = file.split_once('\n')?;
    Some((rows.lines().map(String::from).collect(), t.parse().ok()?))
}

fn fetch_sectors(_: Option<&Vec<String>>, t: f64) -> Option<Fetched<Vec<String>>> {
    let v = crate::yahoo_crumb_json("https://query1.finance.yahoo.com/v1/finance/screener/instrument/equity/fields?lang=en-US&region=US").ok()?;
    let sectors = Some(screener::read_sectors(&v)).filter(|s| !s.is_empty())?;
    let file = format!("{t}\n{}", sectors.join("\n"));
    Some((sectors, t, Some(file)))
}

/// The core knows the sectors from here on (waits a moment for the first download).
pub fn know_sectors() {
    if let Some(s) = SECTORS.soon() {
        screener::note_sectors(s.to_vec());
    }
}

type Metrics = Vec<(&'static str, f64)>;

fn page(screen: &Screen, offset: usize) -> Result<(Vec<Row>, usize), DataError> {
    let q = screen.server_query(offset, PAGE).ok_or_else(|| DataError::BadResponse("Not a market screen".into()))?;
    let v = crate::yahoo_crumb_post(SCREENER, &q)?;
    let r = &v["finance"]["result"][0];
    if r.is_null() {
        let msg = v["finance"]["error"]["description"].as_str().unwrap_or("Yahoo's screener gave no answer");
        return Err(DataError::BadResponse(msg.to_string()));
    }
    let now = net::now();
    let rows = r["quotes"].as_array().map(|a| a.iter().filter_map(|q| Row::from_yahoo(q, now)).collect()).unwrap_or_default();
    Ok((rows, r["total"].as_u64().unwrap_or(0) as usize))
}

/// The rows Yahoo's screener answers: as many pages as the screen needs, the later ones in parallel.
fn market_rows(screen: &Screen, limit: usize) -> Result<(Vec<Row>, usize), DataError> {
    let (mut rows, total) = page(screen, 0)?;
    let want = if screen.local_checks() { MAX_ROWS } else { limit }.min(total);
    let offsets: Vec<usize> = (1..).map(|i| i * PAGE).take_while(|o| *o < want).collect();
    let more: Vec<Result<(Vec<Row>, usize), DataError>> = std::thread::scope(|s| {
        let hs: Vec<_> = offsets.iter().map(|o| s.spawn(move || page(screen, *o))).collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(DataError::BadResponse("Yahoo request failed".into())))).collect()
    });
    for m in more {
        rows.extend(m?.0);
    }
    let mut seen = std::collections::HashSet::new();
    // Yahoo files some leveraged single-stock funds under stocks: a stock screen keeps the rows it calls equity.
    let stocks = screen.universe == screener::US_STOCKS;
    rows.retain(|r| (!stocks || r.kind == "EQUITY" && r.v.contains_key("market_cap")) && seen.insert(r.symbol.clone()));
    Ok((rows, total))
}

/// Quote rows for a watchlist's symbols (headers, portfolios and formulas have none), 50 a request.
fn list_rows(symbols_in: &[String]) -> Result<Vec<Row>, DataError> {
    let t = crate::now();
    let mut pairs: Vec<(String, String)> = vec![];
    for s in symbols_in {
        let s = s.trim();
        if s.is_empty() || chartizer_core::watchlist::is_header(s) || chartizer_core::portfolio::Portfolio::is_portfolio(s) || symbols::unsupported(s) {
            continue;
        }
        let y = symbols::yahoo(s, t);
        if y.is_empty() || y.contains(|c: char| c.is_whitespace() || "+*/()".contains(c)) || pairs.iter().any(|p| p.1 == y) {
            continue;
        }
        pairs.push((s.to_string(), y));
    }
    if pairs.is_empty() {
        return Ok(vec![]);
    }
    let now = net::now();
    let chunks: Vec<&[(String, String)]> = pairs.chunks(50).collect();
    let answers: Vec<Result<Value, DataError>> = std::thread::scope(|s| {
        let hs: Vec<_> = chunks
            .iter()
            .map(|c| {
                let list = c.iter().map(|p| crate::encode(&p.1)).collect::<Vec<_>>().join(",");
                s.spawn(move || crate::yahoo_crumb_json(&format!("https://query1.finance.yahoo.com/v7/finance/quote?formatted=false&symbols={list}")))
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(DataError::BadResponse("Yahoo request failed".into())))).collect()
    });
    let mut by_yahoo: HashMap<String, Row> = HashMap::new();
    let mut failed = None;
    for a in answers {
        match a {
            Ok(v) => {
                for q in v["quoteResponse"]["result"].as_array().into_iter().flatten() {
                    if let Some(r) = Row::from_yahoo(q, now) {
                        by_yahoo.insert(r.symbol.clone(), r);
                    }
                }
            }
            Err(e) => failed = Some(e),
        }
    }
    if let (true, Some(e)) = (by_yahoo.is_empty(), failed) {
        return Err(e);
    }
    Ok(pairs
        .into_iter()
        .filter_map(|(sym, y)| {
            by_yahoo.remove(&y).map(|mut r| {
                r.symbol = sym;
                r
            })
        })
        .collect())
}

/// The technical numbers of one symbol on a timeframe's bars: a year of days, three months of hours, five years of
/// weeks; for quarters and years, every month Yahoo has, grouped by calendar quarter or year. A long
/// average needs that many bars: on yearly bars few stocks have a 50-year one and none a 200-year one, and a stock
/// without the number doesn't pass a filter on it.
fn metrics_for(symbol: &str, timeframe: &'static str) -> Result<Metrics, DataError> {
    static KEPT: Memo<(String, &str), Metrics> = Memo::new(4000);
    KEPT.get((symbol.to_string(), timeframe), BARS_TTL, || load_metrics(symbol, timeframe))
}

fn load_metrics(symbol: &str, timeframe: &str) -> Result<Metrics, DataError> {
    let (range, size, interval) = match timeframe {
        "1h" => ("3mo", "60m", None),
        "1w" => ("5y", "1wk", Some(Interval::W1)),
        "1q" => ("max", "1mo", Some(Interval::Mo3)),
        "1y" => ("max", "1mo", Some(Interval::Mo12)),
        _ => ("1y", "1d", None),
    };
    let bars = if size == "1d" {
        crate::yahoo_days(symbol, range, Interval::D1)?
    } else {
        // (Yahoo gives the day under way a row of its own beside its week's and month's: grouped, they are one.)
        let r = crate::chart(symbol, range, size, false)?;
        let bars = crate::parse_yahoo_bars(&r);
        match interval {
            Some(i) => resample(&bars, i, crate::zone_of(&r["meta"])),
            None => bars,
        }
    };
    let m = bar_metrics(&bars, timeframe);
    (!m.is_empty()).then_some(m).ok_or_else(|| DataError::BadResponse(format!("No data for {symbol}")))
}

/// Adds the numbers from bars to each row, twelve symbols at a time: the screen's timeframe for the technical ones
/// (the quote's daily averages go first, so a symbol without bars doesn't pass on them), daily bars for performance.
/// Why some symbol's bars couldn't be asked for, if so.
fn add_bars(screen: &Screen, rows: &mut [Row]) -> Option<DataError> {
    let (tf, daily) = (screen.timeframe, screen.needs_daily());
    if tf != "1d" {
        for r in rows.iter_mut() {
            r.v.retain(|k, _| !screener::TIMEFRAMED.contains(k));
        }
    }
    let lost = Mutex::new(None);
    let numbers = |sym: &str, tf| {
        metrics_for(sym, tf).unwrap_or_else(|e| {
            if e.is_outage() {
                *lock(&lost) = Some(e);
            }
            vec![]
        })
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let syms: Vec<String> = rows.iter().map(|r| r.symbol.clone()).collect();
    let found: Vec<(usize, Metrics)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..12.min(syms.len()))
            .map(|_| {
                s.spawn(|| {
                    let mut out = vec![];
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(sym) = syms.get(i) else { break };
                        let mut m = if tf != "1d" { numbers(sym, tf) } else { vec![] };
                        if daily {
                            m.extend(numbers(sym, "1d").into_iter().filter(|x| tf == "1d" || x.0.starts_with("perf_")));
                        }
                        if !m.is_empty() {
                            out.push((i, m));
                        }
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    for (i, m) in found {
        rows[i].add_bars(&m);
    }
    lost.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// A sector basket as a portfolio's holdings, `{"name", "holdings": [{symbol, weight}]}`: weighted by market cap from
/// the members' quotes, equally when there are none (offline). `demo`: the made-up market's stocks.
pub fn basket_holdings(id: &str, demo: bool) -> Result<Value, String> {
    let funds = || baskets::BASKETS.iter().filter(|b| b.2).map(|b| b.0);
    let id = baskets::find(id).filter(|b| funds().any(|x| x == *b));
    let id = id.ok_or_else(|| format!("from_basket: a sector fund ({})", funds().collect::<Vec<_>>().join(", ")))?;
    let syms = if demo { DEMO.iter().map(|r| r.0.to_string()).collect() } else { crate::members::of(id).map_err(|e| e.to_string())? };
    let caps: HashMap<String, f64> = if demo { HashMap::new() } else { list_rows(&syms).unwrap_or_default().into_iter().filter_map(|r| r.v.get("market_cap").map(|c| (r.symbol, *c))).collect() };
    let hs = chartizer_core::portfolios::cap_holdings(&syms, &caps);
    Ok(json!({"name": baskets::label(id), "holdings": hs.into_iter().map(|(s, w)| json!({"symbol": s, "weight": w})).collect::<Vec<_>>()}))
}

/// Runs a screen and answers its table (`Screen::table`, plus `matched`: how many passed before the cut to `limit`).
/// `watchlist`: the symbols of the list a watchlist screen names; `demo`: the made-up market (`run_demo`).
pub fn run(screen: &Screen, watchlist: Option<&[String]>, limit: usize, demo: bool) -> Result<Value, DataError> {
    let limit = if limit == 0 { DEFAULT_LIMIT } else { limit.min(MAX_LIMIT) };
    if demo {
        return Ok(run_demo(screen, limit));
    }
    let named = |e: DataError| e.checking(&screen.universe_label());
    let mut notes: Vec<String> = vec![];
    let mut server_total = None;
    let basket = screen.basket().map(crate::members::of).transpose()?;
    let list = match screen.watchlist() {
        Some(name) => Some(watchlist.ok_or_else(|| DataError::BadResponse(format!("No watchlist named {name}")))?),
        None => basket.as_deref(),
    };
    let mut rows = match list {
        Some(syms) => {
            let rows = list_rows(syms).map_err(named)?;
            if rows.is_empty() {
                notes.push(format!("{} has no symbols with quotes to screen", screen.universe_label()));
            }
            rows
        }
        None => {
            let (rows, total) = market_rows(screen, limit).map_err(named)?;
            if screen.local_checks() && total > rows.len() {
                notes.push(format!("Checked the first {} of {} that pass Yahoo's own filters ({}); narrow price, volume or market cap to cover them all", thousands(&rows.len().to_string()), thousands(&total.to_string()), if screen.sort.server.is_some() { "in the sort order" } else { "most traded first" }));
            } else if !screen.local_checks() {
                server_total = Some(total);
            }
            rows
        }
    };
    rows.retain(|r| screen.passes_row(r));
    if screen.needs_bars() {
        if screen.has_bar_filters() {
            if rows.len() > MAX_BARS {
                notes.push(format!("The technical filters were checked on the first {} of {} candidates; add filters to narrow them", thousands(&MAX_BARS.to_string()), thousands(&rows.len().to_string())));
                rows.truncate(MAX_BARS);
            }
            let lost = add_bars(screen, &mut rows);
            rows.retain(|r| screen.passes_bars(r));
            if let Some(e) = lost.filter(|_| rows.is_empty()) {
                return Err(named(e));
            }
            screen.sort_rows(&mut rows);
        } else if screen.from_bars(screen.sort) {
            if rows.len() > MAX_BARS {
                notes.push(format!("Sorted the first {} of {} matches; add filters to narrow them", thousands(&MAX_BARS.to_string()), thousands(&rows.len().to_string())));
                rows.truncate(MAX_BARS);
            }
            add_bars(screen, &mut rows);
            screen.sort_rows(&mut rows);
        } else {
            screen.sort_rows(&mut rows);
            rows.truncate(limit);
            add_bars(screen, &mut rows);
        }
    } else {
        screen.sort_rows(&mut rows);
    }
    let matched = server_total.map_or(rows.len(), |t| t.max(rows.len()));
    if matched > limit && notes.is_empty() {
        notes.push(format!("{} match; showing the first {}", thousands(&matched.to_string()), thousands(&limit.to_string())));
    }
    rows.truncate(limit);
    let mut t = screen.table(&rows, &notes);
    t["matched"] = json!(matched);
    Ok(t)
}

/// The made-up market: symbol, name, exchange, price, change %, volume, 3-month volume, market cap, P/E, yield, from
/// 52-week high, 1-year change
const DEMO: [(&str, &str, &str, f64, f64, f64, f64, f64, f64, f64, f64, f64); 12] = [
    ("AAPL", "Apple Inc.", "NMS", 232.4, 1.42, 61e6, 52e6, 3.52e12, 35.1, 0.44, -2.1, 24.0),
    ("MSFT", "Microsoft Corporation", "NMS", 431.9, 0.63, 22e6, 20e6, 3.21e12, 36.4, 0.72, -4.8, 15.5),
    ("NVDA", "NVIDIA Corporation", "NMS", 138.2, 4.85, 410e6, 250e6, 3.39e12, 54.0, 0.03, -1.2, 171.0),
    ("AMD", "Advanced Micro Devices, Inc.", "NMS", 164.7, 6.2, 98e6, 44e6, 266e9, 120.0, 0.0, -9.5, 58.0),
    ("TSLA", "Tesla, Inc.", "NMS", 251.3, -5.4, 142e6, 88e6, 802e9, 70.2, 0.0, -18.0, 3.2),
    ("JPM", "JPMorgan Chase & Co.", "NYQ", 221.6, 0.35, 8.4e6, 9.1e6, 630e9, 12.3, 2.25, -1.9, 44.0),
    ("XOM", "Exxon Mobil Corporation", "NYQ", 117.8, -0.92, 14e6, 15e6, 518e9, 14.1, 3.3, -6.3, 8.9),
    ("KO", "The Coca-Cola Company", "NYQ", 70.5, 0.11, 12e6, 13e6, 304e9, 28.6, 2.75, -4.0, 21.0),
    ("PLTR", "Palantir Technologies Inc.", "NMS", 43.1, 8.9, 120e6, 55e6, 96e9, 215.0, 0.0, -0.4, 162.0),
    ("F", "Ford Motor Company", "NYQ", 10.9, -1.8, 51e6, 49e6, 43e9, 11.2, 5.5, -25.0, -9.0),
    ("PFE", "Pfizer Inc.", "NYQ", 28.7, -4.6, 66e6, 38e6, 163e9, 9.8, 5.85, -10.2, -11.0),
    ("SMCI", "Super Micro Computer, Inc.", "NMS", 47.3, 12.4, 95e6, 40e6, 27.7e9, 23.0, 0.0, -61.0, 75.0),
];

/// A made-up market for demo mode (CI captures, no network): the same checks, sort and table on fixed rows.
fn run_demo(screen: &Screen, limit: usize) -> Value {
    let mut rows: Vec<Row> = DEMO
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let hi = r.3 / (1.0 + r.10 / 100.0);
            let q = json!({"symbol": r.0, "longName": r.1, "exchange": r.2, "quoteType": "EQUITY", "regularMarketPrice": r.3, "regularMarketChangePercent": r.4,
                "regularMarketOpen": r.3 / (1.0 + r.4 / 200.0), "regularMarketPreviousClose": r.3 / (1.0 + r.4 / 100.0), "regularMarketVolume": r.5,
                "averageDailyVolume3Month": r.6, "marketCap": r.7, "trailingPE": r.8, "forwardPE": r.8 * 0.85, "dividendYield": r.9, "priceToBook": 4.0 + i as f64,
                "fiftyTwoWeekHigh": hi, "fiftyTwoWeekHighChangePercent": r.10 / 100.0, "fiftyTwoWeekLowChangePercent": (r.11.max(0.0) + 12.0) / 100.0,
                "fiftyTwoWeekChangePercent": r.11, "fiftyDayAverage": r.3 / (1.0 + r.4 / 50.0), "twoHundredDayAverage": r.3 / (1.0 + r.11 / 300.0),
                "fiftyDayAverageChangePercent": r.4 / 50.0, "twoHundredDayAverageChangePercent": r.11 / 300.0, "sharesOutstanding": r.7 / r.3});
            let mut row = Row::from_yahoo(&q, 0.0)?;
            row.add_bars(&[("rsi", (50.0 + r.4 * 4.0).clamp(8.0, 92.0)), ("vs_ema10", r.4 / 2.0), ("vs_sma20", r.4 / 1.5), ("vs_ema21", r.4 / 1.4), ("adr", 1.5 + r.4.abs() / 2.0), ("atr_pct", 1.8 + r.4.abs() / 2.5),
                ("perf_1w", r.4 * 1.3), ("perf_1m", r.11 / 9.0), ("perf_3m", r.11 / 3.5), ("perf_6m", r.11 / 1.8), ("perf_ytd", r.11 * 0.9)]);
            Some(row)
        })
        .collect();
    rows.retain(|r| screen.passes_row(r) && screen.passes_bars(r));
    screen.sort_rows(&mut rows);
    let matched = rows.len();
    rows.truncate(limit);
    let mut t = screen.table(&rows, &["Demo data".to_string()]);
    t["matched"] = json!(matched);
    t
}
