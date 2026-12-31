//! Crypto from several exchanges' free public market data, no keys:
//! Coinbase, Kraken, Binance (its public data mirror), OKX and Hyperliquid (hyperliquid.rs). Each exchange's list of
//! markets is downloaded once a day (kept in a cache file) and routes a symbol to the exchange that lists it
//! (`chartizer_core::crypto`). Daily and longer charts on a spot symbol's default feed are stitched: older bars from
//! whichever exchange has the longest history go in front, when the two agree within 1% where they meet. A feed picked
//! for a symbol (prefs.json "crypto.feeds", the Feed menu) is used alone.

use chartizer_core::lock;
use super::{coinbase, DataError, Quote};
use crate::day_list::{DayList, DAY, RETRY};
use crate::memo::Memo;
use crate::net::{arrays, objects, bool_like, num, pieces};
use chartizer_core::bars::{clean, resample};
use chartizer_core::crypto::{feed_for, Directory, Pair, Venue};
use chartizer_core::{Bar, Interval};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};

const KRAKEN: &str = "https://api.kraken.com/0/public";
const BINANCE: &str = "https://data-api.binance.vision/api/v3";
const OKX: &str = "https://www.okx.com/api/v5";

/// How long a chart's newest page of candles stands for (the pages behind it load right after it), and an older page,
/// which its address pins to a time.
pub(crate) const NEW_PAGE: f64 = 5.0;
pub(crate) const OLD_PAGE: f64 = 12.0 * 3600.0;

/// One page of an exchange's candles by its address: the one kept when younger than `secs`, else fetched, so a chart
/// drawn again asks for its newest page only.
pub(crate) fn page(url: &str, secs: f64, fetch: impl FnOnce() -> Result<Vec<Bar>, DataError>) -> Result<Vec<Bar>, DataError> {
    static PAGES: Memo<String, Vec<Bar>> = Memo::new(120);
    PAGES.get(url.to_string(), secs, fetch)
}

// MARK: Market lists (parsers are public for the offline tests)

/// Coinbase /products: online, tradable pairs.
pub fn parse_coinbase_products(v: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for p in objects(v).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(p, "id"), str_of(p, "base_currency"), str_of(p, "quote_currency")) else { continue };
        if str_of(p, "status") != Some("online") || p.get("trading_disabled").and_then(bool_like) == Some(true) {
            continue;
        }
        m.insert(format!("{b}/{q}"), id.to_string());
    }
    m
}

fn str_of<'a>(o: &'a serde_json::Map<String, Value>, k: &str) -> Option<&'a str> {
    o.get(k).and_then(Value::as_str)
}

/// Kraken /AssetPairs: named by their websocket name ("XBT/USD", with XBT as BTC and XDG as DOGE), REST id the key.
pub fn parse_kraken_pairs(v: &Value) -> HashMap<String, String> {
    let fix = |s: &str| match s {
        "XBT" => "BTC".to_string(),
        "XDG" => "DOGE".to_string(),
        s => s.to_string(),
    };
    let mut m = HashMap::new();
    for (key, p) in v["result"].as_object().into_iter().flatten() {
        let Some(p) = p.as_object() else { continue };
        let Some(ws) = str_of(p, "wsname") else { continue };
        if str_of(p, "status").unwrap_or("online") != "online" {
            continue;
        }
        let parts: Vec<String> = pieces(ws, '/').into_iter().map(fix).collect();
        if parts.len() == 2 {
            m.insert(format!("{}/{}", parts[0], parts[1]), key.clone());
        }
    }
    m
}

/// Binance /exchangeInfo (asked for trading spot pairs only).
pub fn parse_binance_exchange_info(v: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for s in objects(&v["symbols"]).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(s, "symbol"), str_of(s, "baseAsset"), str_of(s, "quoteAsset")) else { continue };
        m.insert(format!("{b}/{q}"), id.to_string());
    }
    m
}

/// OKX /public/instruments: live spot pairs, and linear perpetual swaps (BTC-USDT-SWAP) as "BTC/USDT.P".
pub fn parse_okx_instruments(spot: &Value, swap: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for s in objects(&spot["data"]).unwrap_or_default() {
        let (Some(id), Some(b), Some(q)) = (str_of(s, "instId"), str_of(s, "baseCcy"), str_of(s, "quoteCcy")) else { continue };
        if str_of(s, "state") == Some("live") {
            m.insert(format!("{b}/{q}"), id.to_string());
        }
    }
    for s in objects(&swap["data"]).unwrap_or_default() {
        let Some(id) = str_of(s, "instId") else { continue };
        if str_of(s, "state") != Some("live") || str_of(s, "ctType") != Some("linear") {
            continue;
        }
        let Some(fam) = str_of(s, "instFamily") else { continue };
        if let [b, q] = pieces(fam, '-')[..] {
            m.insert(format!("{b}/{q}.P"), id.to_string());
        }
    }
    m
}

/// A venue's list, and the index and commodity names' perpetuals in it (Hyperliquid's).
fn fetch_list(v: Venue) -> Result<(HashMap<String, String>, BTreeMap<String, bool>), DataError> {
    use crate::net::get_json as get;
    let okx = |kind: &str| get(&format!("{OKX}/public/instruments?instType={kind}"));
    let m = match v {
        Venue::Coinbase => parse_coinbase_products(&get("https://api.exchange.coinbase.com/products")?),
        Venue::Kraken => parse_kraken_pairs(&get(&format!("{KRAKEN}/AssetPairs"))?),
        Venue::Binance => parse_binance_exchange_info(&get(&format!("{BINANCE}/exchangeInfo?permissions=SPOT&symbolStatus=TRADING"))?),
        Venue::Okx => parse_okx_instruments(&okx("SPOT")?, &okx("SWAP")?),
        Venue::Hyperliquid => return crate::hyperliquid::markets(),
    };
    Ok((m, Default::default()))
}

/// `old` with the lists that are missing or a day old downloaded again; a venue that gives none keeps its old one and is
/// noted as down. Whether any came.
fn fetch_lists(old: Option<&Directory>, t: f64) -> (Directory, bool) {
    let mut d = old.cloned().unwrap_or_default();
    // (Those a try away from a day old too: no list gets older than that without being asked for.)
    let due = |v: &Venue| d.fetched.get(v).is_none_or(|at| t - at >= DAY - RETRY);
    let jobs: Vec<_> = Venue::ALL.into_iter().filter(due).map(|v| (v, std::thread::spawn(move || fetch_list(v)))).collect();
    let mut any = false;
    for (v, h) in jobs {
        match h.join() {
            Ok(Ok((m, hip3))) if !m.is_empty() => {
                if v == Venue::Hyperliquid {
                    d.hip3 = hip3;
                }
                d.markets.insert(v, m);
                d.fetched.insert(v, t);
                d.down.remove(&v);
                any = true;
            }
            _ => {
                d.down.insert(v);
            }
        }
    }
    (d, any)
}

// MARK: The directory (cached a day)

static LISTS: DayList<Directory> = DayList::new(
    "crypto-markets.json",
    read_lists,
    |old, t| {
        let (d, any) = fetch_lists(old, t);
        let times: BTreeMap<&str, f64> = d.fetched.iter().map(|(v, t)| (v.code(), *t)).collect();
        let file = any.then(|| json!({"fetched": times, "markets": d.to_json(), "hip3": d.hip3}).to_string());
        noted(d).map(|d| (since(&d), d, file)).map(|(at, d, file)| (d, at, file))
    },
    // What was charted without the lists came from Coinbase.
    crate::shelf::sources_changed,
);

fn read_lists(file: &str) -> Option<(Directory, f64)> {
    let v: Value = serde_json::from_str(file).ok()?;
    let mut d = Directory::from_json(&v["markets"]);
    d.hip3 = v["hip3"].as_object()?.iter().filter_map(|(k, x)| Some((k.clone(), x.as_bool()?))).collect();
    d.fetched = v["fetched"].as_object().into_iter().flatten().filter_map(|(k, t)| Some((Venue::from_code(k)?, t.as_f64()?))).collect();
    let at = since(&d);
    Some((noted(d)?, at))
}

/// Since when all the lists stand: the oldest's time, 0 while one is missing (asked for again soon).
fn since(d: &Directory) -> f64 {
    Venue::ALL.iter().map(|v| d.fetched.get(v).copied().unwrap_or(0.0)).fold(f64::INFINITY, f64::min)
}

/// Lists worth keeping, the core told of the perpetuals in them.
fn noted(d: Directory) -> Option<Directory> {
    if !d.hip3.is_empty() {
        chartizer_core::symbols::note_hip3(d.hip3.clone());
    }
    d.is_loaded().then_some(d)
}

/// The exchanges' market lists, downloaded when missing or a day old (blocks then; run off the UI thread). Offline with
/// no list yet: an empty directory, which routes everything to Coinbase.
pub fn directory() -> Arc<Directory> {
    LISTS.today().unwrap_or_default()
}

/// The lists already in memory or in the cache, with no network (the instant part of a search).
pub fn directory_cached() -> Option<Arc<Directory>> {
    LISTS.cached()
}

/// The lists for a search: those there are, at once (`DayList::soon`).
pub fn directory_soon() -> Arc<Directory> {
    LISTS.soon().unwrap_or_default()
}

// MARK: Feed choice per symbol (prefs.json "crypto.feeds")

static FEEDS: LazyLock<Mutex<Value>> = LazyLock::new(|| Mutex::new(json!({})));

/// The feed choices, from prefs.json's text (call at start and after each change).
pub fn load_feeds(prefs_file: &str) {
    let v: Value = serde_json::from_str(prefs_file).unwrap_or(Value::Null);
    let mut changed = crate::index::load(&v);
    {
        let mut f = lock(&FEEDS);
        let picks = v.get("crypto.feeds").filter(|x| x.is_object()).cloned().unwrap_or_else(|| json!({}));
        changed |= *f != picks;
        *f = picks;
    }
    if changed {
        crate::shelf::sources_changed();
    }
}

/// The market picked for a symbol in the Feed menu, if any.
pub fn feed(symbol: &str) -> Option<String> {
    feed_for(&*lock(&FEEDS), symbol)
}

/// Where a symbol's prices come from: its picked feed, else its own exchange (or the first that lists it).
pub fn pair(symbol: &str) -> Option<Pair> {
    pair_now(&feed(symbol).unwrap_or_else(|| symbol.to_string()))
}

/// The Feed menu for a crypto symbol: the default market, the picked one and every market on each exchange.
pub fn feed_menu(symbol: &str) -> Value {
    let d = directory();
    let all = d.feeds(symbol);
    json!({
        "default": d.resolve(symbol).map(|p| p.label()),
        "current": feed(symbol),
        "source": pair(symbol).map(|p| p.label()),
        "spot": all.iter().filter(|p| !p.perp).map(Pair::to_json).collect::<Vec<_>>(),
        "perp": all.iter().filter(|p| p.perp).map(Pair::to_json).collect::<Vec<_>>(),
    })
}

// MARK: Bars

/// Kraken /OHLC: `{"result": {"XXBTZUSD": [[time, open, high, low, close, vwap, volume, count], …], "last": …}}`.
pub fn parse_kraken_ohlc(v: &Value) -> Vec<Bar> {
    let Some(rows) = v["result"].as_object().and_then(|o| o.iter().find(|(k, _)| k.as_str() != "last")).and_then(|(_, r)| arrays(r)) else { return vec![] };
    rows.into_iter()
        .filter_map(|a| {
            if a.len() < 7 {
                return None;
            }
            Some(Bar { time: num(&a[0])?, open: num(&a[1])?, high: num(&a[2])?, low: num(&a[3])?, close: num(&a[4])?, volume: num(&a[6]).unwrap_or(0.0) })
        })
        .collect()
}

/// `[[time ms, open, high, low, close, volume, …], …]` rows (Binance klines, OKX candles) to bars, in their order.
fn ms_rows(rows: Vec<&Vec<Value>>) -> Vec<Bar> {
    rows.into_iter()
        .filter_map(|a| {
            if a.len() < 6 {
                return None;
            }
            Some(Bar { time: num(&a[0])? / 1000.0, open: num(&a[1])?, high: num(&a[2])?, low: num(&a[3])?, close: num(&a[4])?, volume: num(&a[5]).unwrap_or(0.0) })
        })
        .collect()
}

/// Binance /klines: `[[openTime ms, open, high, low, close, volume, …], …]`, oldest first.
pub fn parse_binance_klines(v: &Value) -> Vec<Bar> {
    arrays(v).map(ms_rows).unwrap_or_default()
}

/// OKX /market/history-candles: `{"data": [[ts ms, o, h, l, c, vol, …], …]}`, newest first; returned oldest first.
pub fn parse_okx_candles(v: &Value) -> Vec<Bar> {
    let mut out = arrays(&v["data"]).map(ms_rows).unwrap_or_default();
    out.reverse();
    out
}

fn kraken_error(v: &Value) -> Option<String> {
    v["error"].as_array().and_then(|e| e.first()).and_then(Value::as_str).map(|e| format!("Kraken: {e}"))
}

/// Kraken keeps the latest 720 candles per interval.
fn kraken_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let m = interval.base(&[1, 5, 15, 30, 60, 240, 1440]);
    let url = format!("{KRAKEN}/OHLC?pair={}&interval={m}", p.rest);
    page(&url, NEW_PAGE, || {
        let v = crate::net::get_json(&url)?;
        kraken_error(&v).map_or(Ok(parse_kraken_ohlc(&v)), |e| Err(DataError::BadResponse(e)))
    })
}

/// Binance's and Hyperliquid's candle name for a base timeframe in minutes.
pub fn candle_name(m: i64) -> &'static str {
    match m {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1h",
        240 => "4h",
        _ => "1d",
    }
}

/// Up to 1000 candles a page, newest page first (4 pages of daily, 2 of intraday; `first`: the newest only).
fn binance_bars(p: &Pair, interval: Interval, first: bool) -> Result<Vec<Bar>, DataError> {
    let m = interval.base(&[1, 5, 15, 60, 240, 1440]);
    let pages = if first { 1 } else if m == 1440 { 4 } else { 2 };
    let mut end: Option<i64> = None;
    let mut out: Vec<Bar> = vec![];
    for k in 0..pages {
        let mut url = format!("{BINANCE}/klines?symbol={}&interval={}&limit=1000", p.rest, candle_name(m));
        if let Some(e) = end {
            url.push_str(&format!("&endTime={e}"));
        }
        let page = match page(&url, if k == 0 { NEW_PAGE } else { OLD_PAGE }, || Ok(parse_binance_klines(&crate::net::get_json(&url)?))) {
            Ok(b) => b,
            Err(e) if k == 0 => return Err(e),
            Err(_) => break,
        };
        let n = page.len();
        let Some(first) = page.first().copied() else { break };
        out.splice(0..0, page);
        if n < 1000 {
            break;
        }
        end = Some((first.time * 1000.0) as i64 - 1);
    }
    Ok(out)
}

/// OKX's candle name for a base timeframe in minutes (daily candles cut at 00:00 UTC).
pub fn okx_interval(m: i64) -> &'static str {
    match m {
        1 => "1m",
        5 => "5m",
        15 => "15m",
        60 => "1H",
        240 => "4H",
        _ => "1Dutc",
    }
}

/// 100 candles a page, newest first, paged back with `after` (12 pages of daily, 10 of intraday; `first`: the newest only).
fn okx_bars(p: &Pair, interval: Interval, first: bool) -> Result<Vec<Bar>, DataError> {
    let m = interval.base(&[1, 5, 15, 60, 240, 1440]);
    let mut after: Option<i64> = None;
    let mut out: Vec<Bar> = vec![];
    for k in 0..(if first { 1 } else if m == 1440 { 12 } else { 10 }) {
        let mut url = format!("{OKX}/market/history-candles?instId={}&bar={}&limit=100", p.rest, okx_interval(m));
        if let Some(a) = after {
            url.push_str(&format!("&after={a}"));
        }
        let fetch = || {
            let v = crate::net::get_json(&url)?;
            if v["code"].as_str().is_some_and(|c| c != "0") {
                return Err(DataError::BadResponse(format!("OKX: {}", v["msg"].as_str().unwrap_or("error"))));
            }
            Ok(parse_okx_candles(&v))
        };
        let page = match page(&url, if k == 0 { NEW_PAGE } else { OLD_PAGE }, fetch) {
            Ok(b) => b,
            Err(e) if k == 0 => return Err(e),
            Err(_) => break,
        };
        let (n, oldest) = (page.len(), page.first().map(|b| (b.time * 1000.0) as i64));
        out.splice(0..0, page);
        if n < 100 {
            break;
        }
        after = oldest;
    }
    Ok(out)
}

/// One market's bars at any timeframe, resampled (UTC days) and cleaned.
pub fn market_bars(p: &Pair, interval: Interval) -> Result<Vec<Bar>, DataError> {
    pages(p, interval, false)
}

/// `first`: the newest page alone, the one request a chart can be drawn from.
fn pages(p: &Pair, interval: Interval, first: bool) -> Result<Vec<Bar>, DataError> {
    let raw = match p.venue {
        Venue::Coinbase => return coinbase::bars(&p.rest, interval, first),
        Venue::Kraken => kraken_bars(p, interval)?,
        Venue::Binance => binance_bars(p, interval, first)?,
        Venue::Okx => okx_bars(p, interval, first)?,
        Venue::Hyperliquid => page(&format!("{} {}", p.symbol(), interval.name()), NEW_PAGE, || crate::hyperliquid::bars(p, interval))?,
    };
    if raw.is_empty() {
        return Err(DataError::BadResponse(format!("No bars from {} for {}", p.venue.title(), p.label())));
    }
    Ok(clean(&resample(&crate::in_order(raw), interval, chrono_tz::UTC), false, false))
}

/// Where older daily history joins `main`: the bars put in front (possibly none), the UTC day of the seam and the gap
/// there in percent. None when the two don't agree within 1% on the day `main` starts. `older`: that exchange's daily
/// bars.
pub fn seam(main: &[Bar], older: &[Bar], interval: Interval) -> Option<(Vec<Bar>, f64, f64)> {
    let first = *main.first()?;
    let day = (first.time / 86_400.0).floor() * 86_400.0;
    let twin = older.iter().rev().find(|b| (b.time / 86_400.0).floor() * 86_400.0 <= day)?;
    if !(twin.close > 0.0) || ((twin.close / first.close - 1.0).abs() >= 0.01 && (twin.close / first.open - 1.0).abs() >= 0.01) {
        return None;
    }
    let before: Vec<Bar> = older.iter().copied().filter(|b| b.time < day).collect();
    let prefix: Vec<Bar> = resample(&before, interval, chrono_tz::UTC).into_iter().filter(|b| b.time < first.time).collect();
    Some((prefix, day, (twin.close / first.close - 1.0) * 100.0))
}

/// The market a symbol is, by the lists there are (`DayList::soon`: a day-old one is good while today's downloads).
/// Before the first ones are in, Coinbase's; a symbol the lists don't know waits for a fresh download (it may be new).
pub fn pair_now(raw: &str) -> Option<Pair> {
    directory_soon().resolve(raw).or_else(|| directory().resolve(raw))
}

/// A coin chart's newest bars, from one request to its own exchange, to draw while the pages behind them and the older
/// history from the other exchanges load. None: `bars` has them as soon.
pub fn newest_bars(symbol: &str, interval: Interval) -> Option<Vec<Bar>> {
    let p = pair(symbol)?;
    let paged = matches!(p.venue, Venue::Coinbase | Venue::Binance | Venue::Okx);
    if !paged && !joins(&p, interval, feed(symbol).is_some()) {
        return None;
    }
    pages(&p, interval, true).ok().filter(|b| !b.is_empty())
}

/// Whether a coin's chart has older history from another exchange in front of its own: daily and longer, not a
/// perpetual's or a market picked by hand.
fn joins(p: &Pair, interval: Interval, picked: bool) -> bool {
    !(interval.is_intraday() || p.perp || picked)
}

/// The exchange with the oldest daily history of `raw`, other than `p`'s own, and that history: asked once in 12 hours.
/// Only dollar markets join (a EUR or BTC price isn't the same series).
fn older_history(raw: &str, p: &Pair) -> Option<(Pair, Vec<Bar>)> {
    static KEPT: Memo<String, Option<(Pair, Vec<Bar>)>> = Memo::new(24);
    KEPT.get_if(raw.to_string(), |_, age| age < OLD_PAGE, || {
        let jobs: Vec<_> = directory_soon()
            .feeds(raw)
            .into_iter()
            .filter(|o| !o.perp && o != p && o.venue != p.venue && chartizer_core::symbols::USD_LIKE.contains(&o.quote.as_str()))
            .map(|o| std::thread::spawn(move || (market_bars(&o, Interval::D1), o)))
            .collect();
        let got: Vec<_> = jobs.into_iter().filter_map(|h| h.join().ok()).collect();
        let all_answered = got.iter().all(|(b, _)| b.is_ok());
        let start = |b: &[Bar]| b.first().map_or(f64::INFINITY, |f| f.time);
        let oldest = got.into_iter().filter_map(|(b, o)| Some((o, b.ok()?))).filter(|(_, b)| !b.is_empty()).min_by(|a, b| start(&a.1).total_cmp(&start(&b.1)));
        Ok((oldest, all_answered.then(crate::net::now)))
    })
    .ok()?
}

/// Why no market is known for `raw`: the exchanges that could have it don't list it, or some of them couldn't be asked
/// (`no`: one that said no without its list).
pub fn unlisted(raw: &str, d: &Directory, no: Option<Venue>) -> DataError {
    let names = |v: &[Venue]| v.iter().map(|v| v.title()).collect::<Vec<_>>();
    let (asked, name) = (d.candidates(raw), chartizer_core::symbols::display(raw));
    match d.unanswered(&asked).into_iter().filter(|v| Some(*v) != no).collect::<Vec<_>>() {
        down if !down.is_empty() => DataError::unreached(&names(&down), &name),
        _ => DataError::BadResponse(chartizer_core::words::at_sources("notListed", &name, &names(&asked), "or")),
    }
}

/// A crypto symbol's bars and where they came from (`{"sources": [labels], "seams": [{at, from, to, gap_pct}],
/// "note"?}`, for describe_symbol). `raw`: the symbol, or the market picked for it (`picked`: used alone, never
/// stitched).
pub fn bars_with_sources(raw: &str, interval: Interval, picked: bool) -> Result<(Vec<Bar>, Value), DataError> {
    let guess = directory_cached().is_none();
    let Some(p) = pair_now(raw) else {
        return Err(unlisted(raw, &directory_cached().unwrap_or_default(), None));
    };
    let (main, older) = std::thread::scope(|s| {
        let older = joins(&p, interval, picked).then(|| s.spawn(|| older_history(raw, &p)));
        (market_bars(&p, interval), older.and_then(|h| h.join().ok()).flatten())
    });
    let main = match main {
        // Coinbase was a guess: by the lists, once there are any.
        Err(_) if guess && directory().is_loaded() => return bars_with_sources(raw, interval, picked),
        Err(e) if guess => return Err(unlisted(raw, &Directory::default(), (!e.is_outage()).then_some(p.venue))),
        main => main?,
    };
    let alone = |main: Vec<Bar>, note: Option<String>| {
        let mut info = json!({"sources": [p.label()], "seams": []});
        if let Some(n) = note {
            info["note"] = json!(n);
        }
        Ok((main, info))
    };
    let Some(first) = main.first().copied() else { return alone(main, None) };
    let Some((o, older)) = older.filter(|(_, b)| b[0].time < first.time - 86_400.0 * 7.0) else { return alone(main, None) };
    let Some((mut prefix, day, gap)) = seam(&main, &older, interval) else {
        return alone(main, Some(format!("{} has older bars but differs by more than 1% where they meet", o.label())));
    };
    let at = chartizer_core::timezones::utc(day).format("%Y-%m-%d").to_string();
    let info = json!({"sources": [o.label(), p.label()], "seams": [{"at": at, "from": o.label(), "to": p.label(), "gap_pct": gap}]});
    prefix.extend_from_slice(&main);
    Ok((prefix, info))
}

/// A crypto symbol's bars from the exchange that serves it (see the module notes), with its picked feed if any.
/// Where they came from is kept for `bar_sources`.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let f = feed(symbol);
    let (b, info) = bars_with_sources(f.as_deref().unwrap_or(symbol), interval, f.is_some())?;
    lock(&SOURCES).insert(symbol.to_uppercase(), info);
    Ok(b)
}

static SOURCES: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(Default::default);

/// Where a crypto chart's bars came from (describe_symbol): the exchanges and the seams between them.
pub fn bar_sources(symbol: &str) -> Option<Value> {
    lock(&SOURCES).get(&symbol.to_uppercase()).cloned()
}

// MARK: Quotes

/// Kraken /Ticker: last trade (`c[0]`) and today's 00:00 UTC open (`o`).
pub fn parse_kraken_ticker(v: &Value) -> Option<Quote> {
    let t = v["result"].as_object()?.values().next()?.as_object()?;
    let last = num(t.get("c")?.as_array()?.first()?)?;
    Some(Quote { price: last, previous_close: t.get("o").and_then(num).unwrap_or(last), ..Default::default() })
}

/// OKX /market/ticker: last price and the 00:00 UTC open (`sodUtc0`).
pub fn parse_okx_ticker(v: &Value) -> Option<Quote> {
    let d = objects(&v["data"])?.into_iter().next()?;
    let last = d.get("last").and_then(num)?;
    Some(Quote { price: last, previous_close: d.get("sodUtc0").and_then(num).unwrap_or(last), ..Default::default() })
}

/// Binance's latest daily kline: its close and its 00:00 UTC open.
pub fn parse_binance_quote(v: &Value) -> Option<Quote> {
    let k = arrays(v)?.into_iter().last()?;
    if k.len() <= 4 {
        return None;
    }
    let (o, c) = (num(&k[1])?, num(&k[4])?);
    Some(Quote { price: c, previous_close: o, ..Default::default() })
}

/// OKX funding (8-hourly) and open interest answers to a perpetual's stats.
pub fn okx_perp_stats(funding: &Value, oi: &Value) -> Option<Value> {
    let first = |v: &Value, k: &str| objects(&v["data"])?.into_iter().next()?.get(k).and_then(num);
    Some(json!({"funding_rate": first(funding, "fundingRate")?, "funding_period": "8h", "open_interest_usd": first(oi, "oiUsd")?}))
}

/// The last price and the 00:00 UTC open (the usual daily change for crypto).
pub fn market_quote(p: &Pair) -> Result<Quote, DataError> {
    let none = || DataError::BadResponse(format!("No price for {}", p.label()));
    match p.venue {
        Venue::Coinbase => coinbase::quote(&p.rest),
        Venue::Kraken => parse_kraken_ticker(&crate::net::get_json(&format!("{KRAKEN}/Ticker?pair={}", p.rest))?).ok_or_else(none),
        Venue::Binance => parse_binance_quote(&crate::net::get_json(&format!("{BINANCE}/klines?symbol={}&interval=1d&limit=1", p.rest))?).ok_or_else(none),
        Venue::Okx => parse_okx_ticker(&crate::net::get_json(&format!("{OKX}/market/ticker?instId={}", p.rest))?).ok_or_else(none),
        // Hyperliquid's daily change is over the last 24 hours.
        Venue::Hyperliquid => crate::hyperliquid::quote(p),
    }
}

/// Funding and open interest of a perpetual (Hyperliquid: hourly funding; OKX: 8-hour).
pub fn perp_stats(symbol: &str) -> Result<Value, DataError> {
    let p = pair(symbol).ok_or_else(|| unlisted(symbol, &directory_cached().unwrap_or_default(), None))?;
    let stats = match p.venue {
        Venue::Hyperliquid if p.perp => crate::hyperliquid::context(&p).map(|c| c.map(|c| crate::hyperliquid::stats_from(&c))),
        Venue::Okx if p.perp => {
            let get = |what: &str| crate::net::get_json(&format!("{OKX}/public/{what}?instId={}", p.rest));
            get("funding-rate").and_then(|f| Ok(okx_perp_stats(&f, &get("open-interest")?)))
        }
        _ => Ok(None),
    };
    let name = chartizer_core::symbols::display(symbol);
    stats.map_err(|e| e.checking(&name))?.ok_or_else(|| DataError::BadResponse(format!("No funding or open interest for {name}")))
}
