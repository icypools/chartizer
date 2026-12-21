//! Live watchlist quotes (CryptoStream.swift and Store.refreshQuotes): crypto trades over each exchange's free public
//! websocket (Coinbase, Kraken, Binance's public data mirror, OKX), one connection per venue carrying every pair the
//! shell asked for; everything else polled (every 5 s while the app is active, 30 s in the background), and streamed
//! pairs re-polled every 5 minutes for their 00:00 UTC baseline or when they go quiet for a minute. Prices pass the
//! Mac's bad-tick guard. Each price change marks a tick flash (green up, red down, at most 4 per second per symbol)
//! that the shell reads with `poll` and shows as a background flash on the row.
//!
//! The shells call `set_symbols` with what they show (watchlist, chart, compares, grid) and whether the window is
//! visible, then `wait` on a background thread: it returns `poll`'s answer as soon as something changed (a price, a
//! flash), so nothing runs while nothing changes (`{"fn":"streamSet"}` / `{"fn":"streamWait"}` / `{"fn":"streamPoll"}`
//! through `cz_call`). Non-crypto symbols are asked for at the pace pace.rs gives (as often as before while their market
//! is open, at the next session while it's closed); a hidden window asks for nothing and streams nothing.

use crate::Quote;
use chartizer_core::crypto::{Pair, Venue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Flash colors and timing (QuoteCell / TickFlash / FlashBackground): the row's background in `UP` or `DOWN` at
/// `STRENGTH` opacity, full for `STEP_MS`, then at `HALF` of that for `STEP_MS`, then gone.
pub mod flash {
    pub const UP: &str = "#089981";
    pub const DOWN: &str = "#F23645";
    pub const STRENGTH: f64 = 0.35;
    pub const HALF: f64 = 0.45;
    pub const STEP_MS: u64 = 180;
    /// At most one flash per symbol in this time.
    pub const MIN_GAP_MS: u64 = 250;
}

/// The id of a market on its venue's websocket: BTC-USD (Coinbase), BTC/USD (Kraken v2), btcusdt (Binance), BTC-USDT
/// or BTC-USDT-SWAP (OKX).
pub fn ws_id(p: &Pair) -> String {
    match p.venue {
        Venue::Coinbase | Venue::Okx | Venue::Hyperliquid => p.rest.clone(),
        Venue::Kraken => format!("{}/{}", if p.base == "XBT" { "BTC" } else { &p.base }, p.quote),
        Venue::Binance => p.rest.to_lowercase(),
    }
}

pub fn ws_url(v: Venue) -> &'static str {
    match v {
        Venue::Coinbase => "wss://ws-feed.exchange.coinbase.com",
        Venue::Kraken => "wss://ws.kraken.com/v2",
        Venue::Binance => "wss://data-stream.binance.vision/ws",
        Venue::Okx => "wss://ws.okx.com:443/ws/v5/public",
        Venue::Hyperliquid => "wss://api.hyperliquid.xyz/ws",
    }
}

/// Subscribe (or unsubscribe) messages for these markets, 50 to a message (Binance and OKX cap arguments).
pub fn subscribe_messages(v: Venue, ids: &[String], on: bool, next_id: &mut u64) -> Vec<String> {
    if v == Venue::Hyperliquid {
        // One subscription per market ("HYPE" perp, "@107" spot).
        let method = if on { "subscribe" } else { "unsubscribe" };
        return ids.iter().map(|c| json!({"method": method, "subscription": {"type": "trades", "coin": c}}).to_string()).collect();
    }
    ids.chunks(50)
        .map(|chunk| {
            match v {
                Venue::Coinbase => json!({"type": if on { "subscribe" } else { "unsubscribe" }, "product_ids": chunk, "channels": ["ticker", "heartbeat"]}),
                Venue::Kraken => json!({"method": if on { "subscribe" } else { "unsubscribe" }, "params": {"channel": "trade", "symbol": chunk, "snapshot": false}}),
                Venue::Binance => {
                    *next_id += 1;
                    json!({"method": if on { "SUBSCRIBE" } else { "UNSUBSCRIBE" }, "params": chunk.iter().map(|c| format!("{c}@trade")).collect::<Vec<_>>(), "id": *next_id})
                }
                Venue::Okx => json!({"op": if on { "subscribe" } else { "unsubscribe" }, "args": chunk.iter().map(|c| json!({"channel": "trades", "instId": c})).collect::<Vec<_>>()}),
                Venue::Hyperliquid => unreachable!(),
            }
            .to_string()
        })
        .collect()
}

/// One trade from a websocket message: the market id as subscribed, price, size and the trade's own time (seconds
/// since 1970; None when the message has none, so it takes the time it arrived).
#[derive(Clone, Debug, PartialEq)]
pub struct Trade {
    pub id: String,
    pub price: f64,
    pub size: f64,
    pub time: Option<f64>,
}

/// The trades in one websocket message, read as CryptoStream.swift read them (JSONSerialization, numbers from strings
/// or numbers, ISO times with fractional seconds, millisecond times); trades without a positive price are dropped.
pub fn parse_trades(v: Venue, text: &str) -> Vec<Trade> {
    use crate::net::{iso8601_ms, objects, swift_num};
    if text == "pong" {
        return vec![];
    }
    let Some(o) = crate::net::json(text.as_bytes()) else { return vec![] };
    let Some(o) = o.as_object() else { return vec![] };
    let mut out = vec![];
    let mut emit = |id: &str, p: Option<f64>, sz: Option<f64>, t: Option<f64>| {
        if let Some(p) = p.filter(|p| *p > 0.0) {
            out.push(Trade { id: id.to_string(), price: p, size: sz.unwrap_or(0.0), time: t });
        }
    };
    let n = |r: &serde_json::Map<String, Value>, k: &str| r.get(k).and_then(swift_num);
    let s = |r: &serde_json::Map<String, Value>, k: &str| r.get(k).and_then(Value::as_str).map(str::to_string);
    let iso = |r: &serde_json::Map<String, Value>, k: &str| r.get(k).and_then(Value::as_str).and_then(iso8601_ms);
    let ms = |r: &serde_json::Map<String, Value>, k: &str| r.get(k).and_then(swift_num).map(|t| t / 1000.0);
    let rows = |k: &str| o.get(k).and_then(objects).unwrap_or_default();
    match v {
        Venue::Coinbase => {
            if let (Some("ticker"), Some(id)) = (s(o, "type").as_deref(), s(o, "product_id")) {
                emit(&id, n(o, "price"), n(o, "last_size"), iso(o, "time"));
            }
        }
        Venue::Kraken if s(o, "channel").as_deref() == Some("trade") => {
            for r in rows("data") {
                if let Some(id) = s(r, "symbol") {
                    emit(&id, n(r, "price"), n(r, "qty"), iso(r, "timestamp"));
                }
            }
        }
        Venue::Binance => {
            if let (Some("trade"), Some(id)) = (s(o, "e").as_deref(), s(o, "s")) {
                emit(&id.to_lowercase(), n(o, "p"), n(o, "q"), ms(o, "T"));
            }
        }
        Venue::Okx => {
            for r in rows("data") {
                if let Some(id) = s(r, "instId") {
                    emit(&id, n(r, "px"), n(r, "sz"), ms(r, "ts"));
                }
            }
        }
        Venue::Hyperliquid if s(o, "channel").as_deref() == Some("trades") => {
            for r in rows("data") {
                if let Some(id) = s(r, "coin") {
                    emit(&id, n(r, "px"), n(r, "sz"), ms(r, "time"));
                }
            }
        }
        _ => {}
    }
    out
}

/// Trades in one websocket message: (market id as subscribed, price, size); finite prices only.
pub fn parse_ticks(v: Venue, text: &str) -> Vec<(String, f64, f64)> {
    parse_trades(v, text).into_iter().filter(|t| t.price.is_finite()).map(|t| (t.id, t.price, t.size)).collect()
}

/// The bad-tick guard (Store.acceptPrice): a price more than 20 % (crypto) or 12 % (everything else) away from the
/// reference (the chart's last close, or the last accepted price) is held back until three in a row agree with each
/// other within 2 %. `held`: the prices held back so far for this symbol, updated. Returns whether to take the price
/// and whether it was out of line (the shell logs that and reloads the chart's bars).
pub fn tick_guard(p: f64, reference: Option<f64>, crypto: bool, held: &mut Vec<f64>) -> (bool, bool) {
    if !p.is_finite() || p <= 0.0 {
        return (false, false);
    }
    let Some(r) = reference.filter(|r| *r > 0.0) else { return (true, false) };
    let limit = if crypto { 0.20 } else { 0.12 };
    if (p / r - 1.0).abs() <= limit {
        held.clear();
        return (true, false);
    }
    if held.first().is_some_and(|f| (p / f - 1.0).abs() > 0.02) {
        held.clear();
    }
    held.push(p);
    if held.len() >= 3 {
        held.clear();
        return (true, true);
    }
    (false, true)
}

/// Quotes, the bad-tick guard and pending flashes (no network; the threads below feed it).
#[derive(Default)]
pub struct Board {
    pub quotes: HashMap<String, Quote>,
    /// "up" / "down" per symbol since the last `take_flashes`.
    flashes: HashMap<String, bool>,
    last_flash: HashMap<String, Instant>,
    /// Prices held back by the guard, per symbol.
    suspect: HashMap<String, Vec<f64>>,
    pub flash_enabled: bool,
}

impl Board {
    pub fn new() -> Board {
        Board { flash_enabled: true, ..Default::default() }
    }

    /// Store.acceptPrice: a price more than 20 % (crypto) or 12 % away from the last accepted one is held back until
    /// three in a row agree with each other.
    pub fn accept(&mut self, symbol: &str, p: f64) -> bool {
        let reference = self.quotes.get(symbol).map(|q| q.price);
        let crypto = chartizer_core::symbols::crypto_product(symbol).is_some();
        let mut held = self.suspect.remove(symbol).unwrap_or_default();
        let (ok, _) = tick_guard(p, reference, crypto, &mut held);
        if !held.is_empty() {
            self.suspect.insert(symbol.to_string(), held);
        }
        ok
    }

    /// A new quote: a changed price flashes (at most once per `MIN_GAP_MS`). Returns whether the quote changed.
    pub fn set(&mut self, symbol: &str, q: Quote, now: Instant) -> bool {
        if let Some(old) = self.quotes.get(symbol).map(|o| o.price) {
            if old != q.price {
                self.tick(symbol, q.price > old, now);
            }
        }
        self.quotes.insert(symbol.to_string(), q) != Some(q)
    }

    pub fn tick(&mut self, symbol: &str, up: bool, now: Instant) {
        if !self.flash_enabled {
            return;
        }
        if self.last_flash.get(symbol).is_some_and(|t| now.duration_since(*t) < Duration::from_millis(flash::MIN_GAP_MS)) {
            return;
        }
        self.last_flash.insert(symbol.to_string(), now);
        self.flashes.insert(symbol.to_string(), up);
    }

    pub fn take_flashes(&mut self) -> HashMap<String, bool> {
        std::mem::take(&mut self.flashes)
    }
}

struct Shared {
    board: Board,
    symbols: Vec<String>,
    /// The symbols charts show (asked more often, pace.rs `cadence`; always among `symbols`).
    charts: Vec<String>,
    /// Chart symbols whose quote changed since the last `poll`: the shell redraws its charts for them.
    chart_ticks: HashSet<String>,
    active: bool,
    /// A window shows the symbols (false: nothing is asked or streamed until it does again).
    visible: bool,
    /// Bumped when a quote or a flash changes; `wait` returns when it differs from `delivered`.
    changed: u64,
    delivered: u64,
    /// Symbol → streamed market (venue, ws id), and when its last trade came.
    streamed: HashMap<String, (Venue, String)>,
    last_tick: HashMap<String, Instant>,
    baseline_at: Option<Instant>,
    /// Bumped by `set_symbols` so the poller runs right away.
    generation: u64,
}

fn shared() -> &'static Arc<Mutex<Shared>> {
    static S: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
    S.get_or_init(|| {
        Arc::new(Mutex::new(Shared {
            board: Board::new(),
            symbols: vec![],
            charts: vec![],
            chart_ticks: HashSet::new(),
            active: true,
            visible: true,
            changed: 0,
            delivered: 0,
            streamed: HashMap::new(),
            last_tick: HashMap::new(),
            baseline_at: None,
            generation: 0,
        }))
    })
}

/// Wakes the poller (new symbols), the venue threads (new markets) and `wait` (a change).
fn wake() -> &'static Condvar {
    static C: OnceLock<Condvar> = OnceLock::new();
    C.get_or_init(Condvar::new)
}

impl Shared {
    fn bump(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        wake().notify_all();
    }
}

/// Each venue's wanted markets (the venue thread diffs them against what it subscribed).
fn venue_markets() -> &'static Mutex<HashMap<Venue, HashSet<String>>> {
    static M: OnceLock<Mutex<HashMap<Venue, HashSet<String>>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn started() -> &'static Mutex<bool> {
    static B: OnceLock<Mutex<bool>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(false))
}

/// The symbols to keep live (watchlist rows, the chart and its compares, grid charts). `demo`: no network (quotes
/// come only from `inject`). `active`: the app is in front (pace.rs FRONT, else BACK).
pub fn set_symbols(symbols: &[String], active: bool, demo: bool) {
    set_symbols_visible(symbols, active, true, demo)
}

/// `set_symbols` with whether a window shows them: a minimised or hidden window (`visible` false) asks for nothing
/// and streams nothing; showing it again asks for what is due at once.
pub fn set_symbols_visible(symbols: &[String], active: bool, visible: bool, demo: bool) {
    set_symbols_charts(symbols, &[], active, visible, demo)
}

/// `set_symbols_visible` with the symbols the charts show (`charts`: the chart in front, grid charts and compares):
/// they are kept live whether or not a watchlist row shows them, asked at the chart's pace, and a change to one is
/// reported in `poll`'s "charts" so the shell redraws.
pub fn set_symbols_charts(symbols: &[String], charts: &[String], active: bool, visible: bool, demo: bool) {
    let clean = |v: &[String]| -> Vec<String> { v.iter().filter(|s| !s.starts_with("###") && !s.trim().is_empty()).map(|s| s.trim().to_string()).collect() };
    let charts = clean(charts);
    let mut syms = clean(symbols);
    for c in &charts {
        if !syms.contains(c) {
            syms.push(c.clone());
        }
    }
    {
        let Ok(mut s) = shared().lock() else { return };
        if !(s.symbols == syms && s.charts == charts && s.active == active && s.visible == visible && s.generation > 0) {
            s.charts = charts;
            s.symbols = syms;
            s.active = active;
            s.visible = visible;
            s.generation += 1;
            wake().notify_all();
        }
    }
    if demo {
        return;
    }
    let mut st = started().lock().unwrap_or_else(|e| e.into_inner());
    if !*st {
        *st = true;
        std::thread::spawn(poller);
        // Without `native-http` (the Mac and iOS slices) the shell keeps the sockets and passes trades in.
        #[cfg(feature = "native-http")]
        for v in Venue::ALL {
            std::thread::spawn(move || venue_thread(v));
        }
    }
}

/// Turns the tick flash on or off (Settings "Flash price changes", prefs.json "flashTicks").
pub fn set_flash_enabled(on: bool) {
    if let Ok(mut s) = shared().lock() {
        s.board.flash_enabled = on;
    }
}

/// A quote from elsewhere (demo ticks, a test): goes through the guard and flashes like a live one.
pub fn inject(symbol: &str, price: f64, previous_close: Option<f64>) {
    if let Ok(mut s) = shared().lock() {
        if !s.board.accept(symbol, price) {
            return;
        }
        let prev = previous_close.or_else(|| s.board.quotes.get(symbol).map(|q| q.previous_close)).unwrap_or(price);
        if s.board.set(symbol, Quote { price, previous_close: prev, ..Default::default() }, Instant::now()) {
            if s.charts.iter().any(|c| c == symbol) {
                s.chart_ticks.insert(symbol.to_string());
            }
            s.bump();
        }
    }
}

/// Debug hook: a pre / post-market or overnight price on `symbol`'s quote ("pre", "post" or "night"; anything else clears it), for CI
/// screenshots of the watchlist's extended-hours line.
pub fn inject_ext(symbol: &str, ext: f64, label: &str) {
    let label = match label {
        "pre" => Some("pre"),
        "post" => Some("post"),
        "night" => Some("night"),
        _ => None,
    };
    if let Ok(mut s) = shared().lock() {
        if let Some(q) = s.board.quotes.get_mut(symbol) {
            q.ext = label.map(|_| ext);
            q.ext_label = label;
            s.bump();
        }
    }
}

/// The latest quote of `symbol` the stream holds (None before its first one): what a chart's extended-hours price
/// line reads on the shells that keep their quotes here.
pub fn quote(symbol: &str) -> Option<Quote> {
    shared().lock().ok()?.board.quotes.get(symbol.trim()).cloned()
}

/// Debug hook: a flash on `symbol` now (CI screenshots of the flash).
pub fn force_flash(symbol: &str, up: bool) {
    if let Ok(mut s) = shared().lock() {
        s.board.last_flash.remove(symbol);
        s.board.tick(symbol, up, Instant::now());
        s.bump();
    }
}

/// What changed for the shell: every quote known for the symbols asked for (`{"SYM":[price, previousClose]}`), the
/// flashes since the last poll (`{"SYM":"up"|"down"}`), the streamed symbols, and the flash look.
pub fn poll() -> Value {
    let Ok(mut s) = shared().lock() else { return json!({}) };
    poll_locked(&mut s)
}

/// `poll`'s answer once something changed since the last answer (at once if it already has), or after `timeout`
/// with nothing new (the same answer, without flashes). The shells call it in a loop off their UI thread.
pub fn wait(timeout: Duration) -> Value {
    let Ok(g) = shared().lock() else { return json!({}) };
    let Ok((mut s, _)) = wake().wait_timeout_while(g, timeout, |s| s.changed == s.delivered) else { return json!({}) };
    poll_locked(&mut s)
}

fn poll_locked(s: &mut Shared) -> Value {
    s.delivered = s.changed;
    let flashes = s.board.take_flashes();
    let chart_ticks: Vec<String> = std::mem::take(&mut s.chart_ticks).into_iter().collect();
    let mut quotes = serde_json::Map::new();
    for sym in &s.symbols {
        if let Some(q) = s.board.quotes.get(sym) {
            quotes.insert(sym.clone(), json!([q.price, q.previous_close, q.ext, q.ext_label]));
        }
    }
    let streaming: Vec<&String> = s.symbols.iter().filter(|x| s.last_tick.get(*x).is_some_and(|t| t.elapsed() < Duration::from_secs(60))).collect();
    // Rows that will have no quote, with the reason to show instead (a FRED series without the key FRED needs here).
    let missing: serde_json::Map<String, Value> =
        s.symbols.iter().filter(|x| !quotes.contains_key(*x)).filter_map(|x| crate::router::missing_reason(x).map(|r| (x.clone(), json!(r)))).collect();
    json!({
        "quotes": quotes,
        "missing": missing,
        "flash": flashes.iter().filter(|(k, _)| s.symbols.contains(k)).map(|(k, up)| (k.clone(), json!(if *up { "up" } else { "down" }))).collect::<serde_json::Map<_, _>>(),
        "streaming": streaming,
        "charts": chart_ticks,
        "style": {"up": flash::UP, "down": flash::DOWN, "strength": flash::STRENGTH, "half": flash::HALF, "stepMs": flash::STEP_MS},
    })
}

/// Asks for the symbols that aren't streaming when pace.rs says they're due (all of them every 5 minutes, for the crypto
/// baseline), sleeping until the next is due or the symbols change: no wake-ups while nothing is due.
fn poller() {
    let mut seen_gen = 0;
    loop {
        let (syms, active, visible, gen) = {
            let Ok(s) = shared().lock() else { return };
            (s.symbols.clone(), s.active, s.visible, s.generation)
        };
        if gen != seen_gen {
            seen_gen = gen;
            update_subscriptions(if visible { &syms } else { &[] });
        }
        let now = Instant::now();
        let t = wall();
        let (want, next) = {
            let Ok(mut s) = shared().lock() else { return };
            let streamed: Vec<String> = if visible { syms.iter().filter(|x| s.streamed.contains_key(*x)).cloned().collect() } else { vec![] };
            let baseline = !streamed.is_empty() && s.baseline_at.is_none_or(|b| now.duration_since(b) > Duration::from_secs(300));
            if baseline {
                s.baseline_at = Some(now);
            }
            let quiet = |x: &String| s.last_tick.get(x).is_none_or(|t| now.duration_since(*t) > Duration::from_secs(60));
            let paced: Vec<String> = if visible { syms.iter().filter(|x| !s.streamed.contains_key(*x) || quiet(x)).cloned().collect() } else { vec![] };
            let charts = s.charts.clone();
            let (mut want, next_due) = crate::pace::due_with(&paced, &charts, active, t, &crate::broker::quoted_by_broker);
            if baseline {
                for x in &streamed {
                    if !want.contains(x) {
                        want.push(x.clone());
                    }
                }
            }
            // Wake for the next due ask, the next baseline, and a streamed pair going quiet.
            let mut wait = if next_due.is_finite() { (next_due - t).max(0.05) } else { 3600.0 };
            if !streamed.is_empty() {
                let b = s.baseline_at.map_or(0.0, |b| 300.0 - now.duration_since(b).as_secs_f64());
                wait = wait.min(b.max(0.05));
                for x in &streamed {
                    if let Some(l) = s.last_tick.get(x) {
                        wait = wait.min((60.5 - now.duration_since(*l).as_secs_f64()).max(0.05));
                    }
                }
            }
            (want, Duration::from_secs_f64(wait))
        };
        if !want.is_empty() {
            let got = crate::quotes(&want);
            if let Ok(mut s) = shared().lock() {
                let now = Instant::now();
                let mut changed = false;
                for (k, q) in got {
                    if s.board.accept(&k, q.price) && s.board.set(&k, q, now) {
                        changed = true;
                        if s.charts.contains(&k) {
                            s.chart_ticks.insert(k);
                        }
                    }
                }
                if changed {
                    s.bump();
                }
            }
            continue;
        }
        let Ok(g) = shared().lock() else { return };
        let _ = wake().wait_timeout_while(g, next, |s| s.generation == seen_gen);
    }
}

fn wall() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Whether a market's live price is its trades: not for the Hyperliquid markets quoted at their mark price (they
/// trade a few times an hour; polled instead, `symbols::hip3_mark_quoted`).
pub fn streams_trades(p: &Pair) -> bool {
    !(p.venue == Venue::Hyperliquid && chartizer_core::symbols::hip3_mark_quoted(&p.rest))
}

/// Which venue market each crypto symbol streams from (its picked feed, else its own exchange).
fn update_subscriptions(syms: &[String]) {
    let mut map = HashMap::new();
    for s in syms {
        if chartizer_core::symbols::crypto_product(s).is_none() {
            continue;
        }
        if let Some(p) = crate::crypto::pair(s).filter(streams_trades) {
            map.insert(s.clone(), (p.venue, ws_id(&p)));
        }
    }
    let mut by_venue: HashMap<Venue, HashSet<String>> = HashMap::new();
    for (v, id) in map.values() {
        by_venue.entry(*v).or_default().insert(id.clone());
    }
    if let Ok(mut m) = venue_markets().lock() {
        *m = by_venue;
    }
    if let Ok(mut s) = shared().lock() {
        s.streamed = map;
    }
    wake().notify_all();
}

#[cfg(feature = "native-http")]
fn record_tick(v: Venue, id: &str, price: f64) {
    let Ok(mut s) = shared().lock() else { return };
    let syms: Vec<String> = s.streamed.iter().filter(|(_, m)| m.0 == v && m.1 == id).map(|(k, _)| k.clone()).collect();
    let now = Instant::now();
    let mut changed = false;
    for sym in syms {
        if !s.board.accept(&sym, price) {
            continue;
        }
        let prev = s.board.quotes.get(&sym).map(|q| q.previous_close).unwrap_or(price);
        if s.board.set(&sym, Quote { price, previous_close: prev, time: Some(wall()), ..Default::default() }, now) {
            changed = true;
            if s.charts.contains(&sym) {
                s.chart_ticks.insert(sym.clone());
            }
        }
        s.last_tick.insert(sym, now);
    }
    if changed {
        s.bump();
    }
}

/// One venue's websocket: connects while it has markets, follows the wanted set, pings, reconnects with backoff.
#[cfg(feature = "native-http")]
fn venue_thread(v: Venue) {
    use std::io::ErrorKind;
    use tungstenite::Message;
    let mut backoff = 1u64;
    loop {
        let want = venue_markets().lock().map(|m| m.get(&v).cloned().unwrap_or_default()).unwrap_or_default();
        if want.is_empty() {
            // Nothing to stream on this venue: sleep until the markets change.
            let empty = || venue_markets().lock().map(|m| m.get(&v).is_none_or(|x| x.is_empty())).unwrap_or(true);
            if let Ok(g) = shared().lock() {
                let _ = wake().wait_timeout_while(g, Duration::from_secs(3600), |_| empty());
            }
            continue;
        }
        let Ok((mut ws, _)) = connect(ws_url(v)) else {
            std::thread::sleep(Duration::from_secs(backoff));
            backoff = (backoff * 2).min(30);
            continue;
        };
        let mut next_id = 1u64;
        let mut subscribed: HashSet<String> = HashSet::new();
        let mut last_msg = Instant::now();
        let mut last_ping = Instant::now();
        loop {
            let want = venue_markets().lock().map(|m| m.get(&v).cloned().unwrap_or_default()).unwrap_or_default();
            if want.is_empty() {
                let _ = ws.close(None);
                break;
            }
            let add: Vec<String> = want.difference(&subscribed).cloned().collect();
            let remove: Vec<String> = subscribed.difference(&want).cloned().collect();
            let mut failed = false;
            for (ids, on) in [(add, true), (remove, false)] {
                if ids.is_empty() {
                    continue;
                }
                for m in subscribe_messages(v, &ids, on, &mut next_id) {
                    failed |= ws.send(Message::text(m)).is_err();
                }
            }
            if failed {
                break;
            }
            subscribed = want;
            // Thin markets can go quiet for minutes: liveness comes from pings, not from trades.
            if last_ping.elapsed() > Duration::from_secs(15) {
                last_ping = Instant::now();
                let r = match v {
                    Venue::Okx => ws.send(Message::text("ping")),
                    Venue::Hyperliquid => ws.send(Message::text(r#"{"method":"ping"}"#)),
                    Venue::Coinbase => Ok(()),
                    _ => ws.send(Message::Ping(Vec::new().into())),
                };
                if r.is_err() {
                    break;
                }
            }
            if last_msg.elapsed() > Duration::from_secs(40) {
                break;
            }
            match ws.read() {
                Ok(msg) => {
                    last_msg = Instant::now();
                    backoff = 1;
                    let text = match &msg {
                        Message::Text(t) => t.as_str().to_string(),
                        Message::Binary(b) => String::from_utf8_lossy(b).into_owned(),
                        _ => continue,
                    };
                    for (id, p, _) in parse_ticks(v, &text) {
                        record_tick(v, &id, p);
                    }
                }
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        }
        std::thread::sleep(Duration::from_secs(backoff));
        backoff = (backoff * 2).min(30);
    }
}

#[cfg(feature = "native-http")]
type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

#[cfg(feature = "native-http")]
fn connect(url: &str) -> Result<(Ws, ()), String> {
    use std::net::{TcpStream, ToSocketAddrs};
    let rest = url.strip_prefix("wss://").ok_or("not wss")?;
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(443)),
        None => (authority.to_string(), 443),
    };
    let addr = (host.as_str(), port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let (ws, _) = tungstenite::client_tls_with_config(url, stream, None, Some(tungstenite::Connector::Rustls(tls()))).map_err(|e| e.to_string())?;
    if let tungstenite::stream::MaybeTlsStream::Rustls(s) = ws.get_ref() {
        s.sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    }
    Ok((ws, ()))
}

#[cfg(feature = "native-http")]
fn tls() -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}
