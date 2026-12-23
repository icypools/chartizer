//! FRED (St. Louis Fed) economic series: the free CSV download, no key, daily at
//! best. One fetch per series every 15 minutes.
//!
//! FRED sits behind Akamai's bot manager, which drops (HTTP/2 stream reset, or no answer on HTTP/1.1) requests whose
//! client fingerprint doesn't match the User-Agent: an honest app User-Agent ("Chartizer personal charting app") is
//! answered for Apple's URLSession and browsers, but not for ureq / rustls, curl or Python's urllib (checked
//! 2026-12-13: only a few command-line tool User-Agents get through from those, and passing as one would be getting
//! around the bot check, which the apps don't do). So on the Mac and iOS the request goes through URLSession (the
//! transport in net.rs); on Linux, Windows and Android a FRED series fails with the network error, and the bond yields
//! that have FRED as a fallback keep CNBC and Yahoo.
//!
//! FRED's official API (api.stlouisfed.org, series/observations) works everywhere but needs each person's own free
//! API key, set in Settings and kept only in the OS's secure store (Keychain, libsecret, Credential Manager, Android
//! Keystore); the shell hands it in with `set_key` and it is kept in memory only, never written, logged or shown
//! (an error that would carry the request's address has the key taken out). One rule for every platform: where the
//! public download works (the Mac and iPhone, through URLSession) it is tried first, and FRED's API serves when it
//! fails and a key is set; elsewhere the API serves whenever a key is set, and without one a FRED series answers
//! `NEED_KEY`. Which of the two served each series is recorded for the source label ("End of day (FRED API)").

use crate::{memo::Memo, net, DataError, Quote};
use chartizer_core::bars::resample;
use chartizer_core::{symbols, Bar, Interval};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

/// FRED's page where a free API key is requested.
pub const KEY_PAGE: &str = "https://fredaccount.stlouisfed.org/apikeys";

/// What a FRED series answers on Linux, Windows and Android without a key.
pub const NEED_KEY: &str = "Add a free FRED key in Settings to chart FRED series (get one at fredaccount.stlouisfed.org/apikeys)";

fn key_slot() -> &'static RwLock<Option<String>> {
    static K: OnceLock<RwLock<Option<String>>> = OnceLock::new();
    K.get_or_init(|| RwLock::new(None))
}

fn key() -> Option<String> {
    key_slot().read().ok()?.clone()
}

/// A watchlist row's short reason for a FRED series without a quote where `needs_key` (Linux, Windows, Android).
pub const NEED_KEY_SHORT: &str = "FRED key needed";

/// Whether FRED series can't load here until a key is set: no public download on this platform and no key.
pub fn needs_key() -> bool {
    !public_download() && key().is_none()
}

/// The person's FRED API key, as the shell read it from the secure store or Settings set it (None or empty forgets
/// it). Series fetched before are fetched again.
pub fn set_key(k: Option<&str>) {
    let k = k.map(str::trim).filter(|k| !k.is_empty()).map(String::from);
    if let Ok(mut g) = key_slot().write() {
        *g = k;
    }
    KEPT.clear();
}

/// Whether a key is set (Settings shows it as set; the key itself is never handed back).
pub fn has_key() -> bool {
    key().is_some()
}

// 0: by platform, 1: the public download works, 2: it doesn't.
static PUBLIC: AtomicU8 = AtomicU8::new(0);

/// Whether FRED's public download is tried: on the Mac and iPhone (built without `native-http`, every request goes
/// through URLSession, which FRED answers), not where requests leave through ureq (FRED's bot check drops them).
pub fn public_download() -> bool {
    match PUBLIC.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => !cfg!(feature = "native-http"),
    }
}

/// Tests: whether the public download is tried, else (None) by platform.
pub fn set_public_download(on: Option<bool>) {
    PUBLIC.store(match on { Some(true) => 1, Some(false) => 2, None => 0 }, Ordering::Relaxed);
}

const API: &str = "https://api.stlouisfed.org";
const DOWNLOAD: &str = "https://fred.stlouisfed.org";

fn bases() -> &'static RwLock<(String, String)> {
    static B: OnceLock<RwLock<(String, String)>> = OnceLock::new();
    B.get_or_init(|| RwLock::new((API.into(), DOWNLOAD.into())))
}

/// Tests: where FRED's API and its download are asked (a mock server); empty: FRED's own.
pub fn set_bases(api: &str, download: &str) {
    let pick = |u: &str, d: &str| if u.is_empty() { d.to_string() } else { u.trim_end_matches('/').to_string() };
    if let Ok(mut b) = bases().write() {
        *b = (pick(api, API), pick(download, DOWNLOAD));
    }
    KEPT.clear();
}

/// Which of FRED's two ways served a series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Served {
    Download,
    Api,
}

impl Served {
    /// The source label's name: "FRED" or "FRED API".
    pub fn name(self) -> &'static str {
        match self {
            Served::Download => "FRED",
            Served::Api => "FRED API",
        }
    }
}

/// How a FRED symbol's series was last served, when it has been loaded.
pub fn served(symbol: &str) -> Option<Served> {
    let id = symbols::fred_series(symbol)?;
    KEPT.peek(&id).map(|k| k.0 .1)
}

/// The source to name in a FRED symbol's label: "FRED API" when the API served it, else "FRED".
pub fn source_name(symbol: &str) -> &'static str {
    served(symbol).unwrap_or(Served::Download).name()
}

/// A delay badge with FRED's source as it served the symbol: "End of day (FRED API)" when the API did.
pub fn badge(raw: &str, d: Option<chartizer_core::feeds::FeedDelay>) -> Option<chartizer_core::feeds::FeedDelay> {
    use chartizer_core::feeds::FeedDelay;
    match d {
        Some(FeedDelay::EndOfDay { source }) if source == "FRED" => Some(FeedDelay::EndOfDay { source: source_name(raw).into() }),
        d => d,
    }
}

/// FRED's API answer (`{"observations": [{"date", "value"}]}`) as the CSV's bars; "." (missing) is skipped.
pub fn parse_api(body: &[u8]) -> Result<Vec<Bar>, DataError> {
    let v = net::json(body).ok_or_else(|| DataError::BadResponse("Unexpected response from FRED".into()))?;
    if let Some(m) = v["error_message"].as_str() {
        return Err(DataError::BadResponse(format!("FRED: {m}")));
    }
    let rows = v["observations"].as_array().ok_or_else(|| DataError::BadResponse("Unexpected response from FRED".into()))?;
    Ok(rows
        .iter()
        .filter_map(|o| {
            let t = net::ny_day(o["date"].as_str()?)?;
            let x = net::swift_double(o["value"].as_str()?)?;
            Some(Bar { time: t, open: x, high: x, low: x, close: x, volume: 0.0 })
        })
        .collect())
}

fn scrub(m: String, key: &str) -> String {
    m.replace(key, "…")
}

fn api(id: &str, key: &str) -> Result<Vec<Bar>, DataError> {
    let base = bases().read().map(|b| b.0.clone()).unwrap_or_default();
    let url = format!("{base}/fred/series/observations?series_id={}&api_key={}&file_type=json", net::query_encode(id), net::query_encode(key));
    let headers = [("User-Agent", "Chartizer personal charting app"), ("Accept", "application/json")];
    let (code, body) = net::send(&net::Request { method: "GET", url: &url, headers: &headers, body: None, timeout: 15 })
        .map_err(|e| DataError::Network(scrub(e.to_string(), key)))?;
    match code {
        200 => parse_api(&body).map_err(|e| DataError::BadResponse(scrub(e.to_string(), key))),
        // FRED says why in the body ("The value for variable api_key is not registered…").
        400 | 401 | 403 | 429 => match parse_api(&body) {
            Err(e) => Err(DataError::BadResponse(scrub(e.to_string(), key))),
            Ok(_) => Err(DataError::BadResponse(format!("HTTP {code} from FRED's API"))),
        },
        _ => Err(DataError::BadResponse(format!("HTTP {code} from FRED's API"))),
    }
}

fn download(id: &str) -> Result<Vec<Bar>, DataError> {
    let base = bases().read().map(|b| b.1.clone()).unwrap_or_default();
    let url = format!("{base}/graph/fredgraph.csv?id={id}");
    let body = net::get(&url, &[("User-Agent", "Chartizer personal charting app")], 15).map_err(|e| match e {
        DataError::BadResponse(m) if m.starts_with("HTTP ") => DataError::BadResponse(m.replace("from fred.stlouisfed.org", "from FRED")),
        e => e,
    })?;
    Ok(parse(&body))
}

/// The CSV's rows as flat bars at New York midnight; a value FRED marks missing (".") or a row that doesn't read is
/// skipped, as is the header.
pub fn parse(csv: &[u8]) -> Vec<Bar> {
    let text = String::from_utf8_lossy(csv);
    let mut out = Vec::new();
    // Swift split the text on newlines (a CR LF pair counts as one) and each line on commas, dropping empty pieces.
    for line in text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}']).filter(|l| !l.is_empty()).skip(1) {
        let cols: Vec<&str> = line.split(',').filter(|c| !c.is_empty()).collect();
        if cols.len() < 2 {
            continue;
        }
        let (Some(t), Some(v)) = (net::ny_day(cols[0]), net::swift_double(cols[1])) else { continue };
        out.push(Bar { time: t, open: v, high: v, low: v, close: v, volume: 0.0 });
    }
    out
}

/// Each series' bars and how they were served.
static KEPT: Memo<String, (Arc<Vec<Bar>>, Served)> = Memo::new(64);

fn series(id: &str) -> Result<Arc<Vec<Bar>>, DataError> {
    KEPT.get(id.to_string(), 15.0 * 60.0, || load(id).map(|(b, how)| (Arc::new(b), how))).map(|k| k.0)
}

fn load(id: &str) -> Result<(Vec<Bar>, Served), DataError> {
    let key = key();
    if public_download() {
        // The public download first; FRED's API when it fails (blocked, timed out, an error) and a key is set.
        match (download(id), key) {
            (Ok(b), _) => Ok((b, Served::Download)),
            (Err(_), Some(k)) => Ok((api(id, &k)?, Served::Api)),
            (Err(e), None) => Err(e),
        }
    } else {
        match key {
            Some(k) => Ok((api(id, &k)?, Served::Api)),
            None => Err(DataError::BadResponse(NEED_KEY.into())),
        }
    }
}

/// A FRED symbol's bars (FRED:DGS10, US10Y's fallback …): daily and longer resampled in New York days, intraday as is.
pub fn bars(symbol: &str, interval: Interval) -> Result<Vec<Bar>, DataError> {
    let Some(id) = symbols::fred_series(symbol) else { return Ok(vec![]) };
    let b = series(&id)?;
    Ok(if interval.is_intraday() { b.to_vec() } else { resample(&b, interval, chrono_tz::America::New_York) })
}

/// The latest value and the one before.
pub fn quote(symbol: &str) -> Option<Quote> {
    let b = series(&symbols::fred_series(symbol)?).ok()?;
    let last = b.last()?;
    Some(Quote { price: last.close, previous_close: if b.len() > 1 { b[b.len() - 2].close } else { last.close }, ..Default::default() })
}

/// FRED's series search answer (`{"seriess": [{"id", "title", "frequency_short", …}]}`) as search hits
/// (`FRED:<id>`, the title with its frequency, "🇺🇸 FRED", kind "econ"), most popular first as FRED ranks them;
/// discontinued series ("DISCONTINUED" in the title) left out.
pub fn parse_search(body: &[u8]) -> Vec<chartizer_core::search::SearchHit> {
    let Some(v) = net::json(body) else { return vec![] };
    v["seriess"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = s["id"].as_str()?.trim();
            let title = s["title"].as_str().unwrap_or("").trim();
            if id.is_empty() || title.to_uppercase().contains("DISCONTINUED") {
                return None;
            }
            let freq = s["frequency_short"].as_str().unwrap_or("").trim();
            let name = if freq.is_empty() { title.to_string() } else { format!("{title} ({freq})") };
            Some(chartizer_core::search::SearchHit { symbol: format!("FRED:{}", id.to_uppercase()), name, exchange: "🇺🇸 FRED".into(), kind: "econ".into() })
        })
        .collect()
}

/// FRED's own series search for a typed query, with the person's key; empty without a key, for a query under three
/// characters, or when FRED doesn't answer (the curated list in the core's search still shows).
pub fn search(q: &str) -> Vec<chartizer_core::search::SearchHit> {
    let q = q.trim();
    let Some(k) = key() else { return vec![] };
    if q.chars().count() < 3 || q.contains(['/', '*', '+']) {
        return vec![];
    }
    // "FRED:UNRATE" is looked up as "UNRATE".
    let text = q.split_once(':').map(|(p, r)| if p.eq_ignore_ascii_case("FRED") || p.eq_ignore_ascii_case("ECONOMICS") { r } else { q }).unwrap_or(q);
    let base = bases().read().map(|b| b.0.clone()).unwrap_or_default();
    let url = format!(
        "{base}/fred/series/search?search_text={}&api_key={}&file_type=json&limit=15&order_by=popularity&sort_order=desc",
        net::query_encode(text),
        net::query_encode(&k)
    );
    let headers = [("User-Agent", "Chartizer personal charting app"), ("Accept", "application/json")];
    match net::send(&net::Request { method: "GET", url: &url, headers: &headers, body: None, timeout: 10 }) {
        Ok((200, body)) => parse_search(&body),
        _ => vec![],
    }
}

/// What a FRED search hit's exchange says where FRED series can't load until a key is set (Linux, Windows, Android
/// without a key): "🇺🇸 FRED · needs a free FRED key (Settings)".
pub const SEARCH_NEEDS_KEY: &str = "needs a free FRED key (Settings)";

/// Marks the economic-data hits (FRED series) with `SEARCH_NEEDS_KEY` where `needs_key()`.
pub fn mark_needs_key(hits: &mut [chartizer_core::search::SearchHit]) {
    if !needs_key() {
        return;
    }
    for h in hits.iter_mut().filter(|h| h.kind == "econ" && symbols::fred_series(&h.symbol).is_some()) {
        if !h.exchange.contains(SEARCH_NEEDS_KEY) {
            h.exchange = format!("{} · {SEARCH_NEEDS_KEY}", h.exchange);
        }
    }
}
