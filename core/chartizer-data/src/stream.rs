//! Live quotes on every platform: crypto trades over each exchange's free public
//! websocket (Coinbase, Kraken, Binance's public data mirror, OKX), one connection per venue carrying every pair the
//! shell asked for; everything else polled (every 5 s while the app is active, 30 s in the background), and streamed
//! pairs re-polled every 5 minutes for their 00:00 UTC baseline or when they go quiet for a minute. Prices pass the
//! Mac's bad-tick guard. Each price change marks a tick flash (green up, red down, at most 4 per second per symbol)
//! that the shell reads with `poll` and shows as a background flash on the row.
//!
//! The sockets: `Link` holds every rule (what to subscribe, pings, silence, reconnecting); a transport only carries it
//! out. That is tungstenite on Linux, Windows and Android (`venue_thread`), and the app's own on Apple (`set_sockets`:
//! URLSession, so the Mac and iPhone slices need no TLS stack of their own).
//!
//! The shells call `set_symbols` with what they show (watchlist, chart, compares, grid) and whether the window is
//! visible, then `wait` on a background thread: it returns `poll`'s answer as soon as something changed (a price, a
//! flash), so nothing runs while nothing changes (`{"fn":"streamSet"}` / `{"fn":"streamWait"}` / `{"fn":"streamPoll"}`
//! through `cz_call`). Non-crypto symbols are asked for at the pace pace.rs gives (as often as before while their market
//! is open, at the next session while it's closed); a hidden window asks for nothing and streams nothing.

use crate::{net, Quote};
use chartizer_core::crypto::{Pair, Venue};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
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

/// What a venue's connection has to do next, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Open a new socket (the one before, if any, is gone); `u64`: its number, told back with what it hears.
    Open(&'static str, u64),
    Send(String),
    /// A websocket ping frame (its pong counts as `heard`).
    Ping,
    Close,
}

/// One venue's connection, without the socket: connects while it has markets, follows the wanted set, pings, drops a
/// silent socket and reconnects with backoff. Times are wall-clock seconds, so a device that slept sees the silence.
pub struct Link {
    venue: Venue,
    open: bool,
    /// The number of the latest socket: news from an earlier one is ignored.
    id: u64,
    subscribed: HashSet<String>,
    last_msg: f64,
    last_ping: f64,
    backoff: f64,
    retry_at: f64,
    next_id: u64,
}

impl Link {
    /// Thin markets can go quiet for minutes: liveness comes from pings, not from trades.
    const PING_SECS: f64 = 15.0;
    const SILENT_SECS: f64 = 40.0;
    const MAX_BACKOFF: f64 = 30.0;

    pub fn new(venue: Venue) -> Link {
        Link { venue, open: false, id: 0, subscribed: HashSet::new(), last_msg: 0.0, last_ping: 0.0, backoff: 1.0, retry_at: 0.0, next_id: 1 }
    }

    /// What to do now for the markets wanted, and when to ask again (None: when the markets change).
    pub fn step(&mut self, want: &HashSet<String>, now: f64) -> (Vec<Act>, Option<f64>) {
        let mut acts = vec![];
        if want.is_empty() {
            if self.open {
                acts.push(Act::Close);
                self.open = false;
            }
            return (acts, None);
        }
        if self.open && now - self.last_msg > Self::SILENT_SECS {
            acts.push(Act::Close);
            self.open = false;
            self.retry_at = now;
        }
        if !self.open {
            if now < self.retry_at {
                return (acts, Some(self.retry_at));
            }
            self.open = true;
            self.id += 1;
            self.subscribed.clear();
            self.last_msg = now;
            self.last_ping = now;
            acts.push(Act::Open(ws_url(self.venue), self.id));
        }
        for (ids, on) in [(want.difference(&self.subscribed), true), (self.subscribed.difference(want), false)] {
            let mut ids: Vec<String> = ids.cloned().collect();
            ids.sort();
            if !ids.is_empty() {
                acts.extend(subscribe_messages(self.venue, &ids, on, &mut self.next_id).into_iter().map(Act::Send));
            }
        }
        self.subscribed.clone_from(want);
        if now - self.last_ping >= Self::PING_SECS {
            self.last_ping = now;
            match self.venue {
                Venue::Okx => acts.push(Act::Send("ping".into())),
                Venue::Hyperliquid => acts.push(Act::Send(r#"{"method":"ping"}"#.into())),
                // Its heartbeat channel says it's alive.
                Venue::Coinbase => {}
                _ => acts.push(Act::Ping),
            }
        }
        (acts, Some((self.last_ping + Self::PING_SECS).min(self.last_msg + Self::SILENT_SECS + 0.1)))
    }

    /// Socket `id` heard something.
    pub fn heard(&mut self, id: u64, now: f64) {
        if self.open && id == self.id {
            self.last_msg = now;
            self.backoff = 1.0;
        }
    }

    /// Socket `id` is open (a transport that waits for it): the silence and the pings count from now.
    pub fn heard_open(&mut self, id: u64, now: f64) {
        if self.open && id == self.id {
            self.last_msg = now;
            self.last_ping = now;
        }
    }

    /// Socket `id` failed or couldn't open: the next one after the backoff. Returns whether it was the current one.
    pub fn failed(&mut self, id: u64, now: f64) -> bool {
        if !self.open || id != self.id {
            return false;
        }
        self.open = false;
        self.retry_at = now + self.backoff;
        self.backoff = (self.backoff * 2.0).min(Self::MAX_BACKOFF);
        true
    }

    /// Take the socket for lost (the device woke up): a new one at the next `step`.
    pub fn drop_socket(&mut self) {
        self.last_msg = f64::MIN;
        self.retry_at = 0.0;
    }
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
    /// "up" or not per symbol since the last `take_flashes`.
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

    fn forget(&mut self, symbol: &str) {
        self.quotes.remove(symbol);
        self.suspect.remove(symbol);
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
        self.last_flash.retain(|_, t| t.elapsed() < FLASH_AGE);
        let mut f = std::mem::take(&mut self.flashes);
        f.retain(|s, _| self.last_flash.contains_key(s));
        f
    }
}

/// What one window (or tab) shows.
struct Shown {
    symbols: Vec<String>,
    charts: Vec<String>,
    active: bool,
    visible: bool,
}

/// A flash not read within this isn't shown.
const FLASH_AGE: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Shared {
    board: Board,
    /// By window. The fields below are what all of them need together.
    windows: BTreeMap<String, Shown>,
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
    /// Symbols nothing shows any more, and since when: after a minute their price is no longer one to show.
    left: HashMap<String, Instant>,
    /// Symbol → the size traded on its stream since the app started (a chart adds what came since it last looked).
    traded: HashMap<String, f64>,
    baseline_at: Option<Instant>,
    /// A chart's first price is in, or one the shells must drop: `wait` answers now, not with its next batch.
    urgent: bool,
    /// When `wait` last answered.
    answered_at: Option<Instant>,
    /// Bumped by `set_symbols` so the poller runs right away.
    generation: u64,
    /// Bumped when the shell's sockets have something to do now (new markets, one failed).
    sockets: u64,
}

fn shared() -> &'static Arc<Mutex<Shared>> {
    static S: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
    S.get_or_init(|| {
        Arc::new(Mutex::new(Shared { board: Board::new(), active: true, visible: true, ..Default::default() }))
    })
}

/// Wakes the poller (new symbols), the venue threads (new markets) and `wait` (a change).
fn wake() -> &'static Condvar {
    static C: OnceLock<Condvar> = OnceLock::new();
    C.get_or_init(Condvar::new)
}

/// Whether a window with a chart in it is in front.
pub fn front() -> bool {
    shared().lock().unwrap_or_else(|e| e.into_inner()).windows.values().any(|w| w.visible && w.active)
}

impl Shared {
    /// What the windows that show need together; with none, the last one's symbols, asleep.
    fn join_windows(&mut self) {
        let visible = self.windows.values().any(|w| w.visible);
        let (mut symbols, mut charts, mut active) = (vec![], vec![], false);
        for w in self.windows.values().filter(|w| w.visible == visible) {
            for (from, to) in [(&w.symbols, &mut symbols), (&w.charts, &mut charts)] {
                for x in from {
                    if !to.contains(x) {
                        to.push(x.clone());
                    }
                }
            }
            active |= w.active;
        }
        for c in &charts {
            if !symbols.contains(c) {
                symbols.push(c.clone());
            }
        }
        for s in self.symbols.iter().filter(|s| !symbols.contains(s)) {
            self.left.insert(s.clone(), Instant::now());
        }
        self.forget_old();
        self.left.retain(|s, _| !symbols.contains(s));
        // A symbol that comes back soon shows the price it had at once, not with its next change.
        if symbols.iter().any(|s| !self.symbols.contains(s) && self.board.quotes.contains_key(s)) {
            self.urgent = true;
            self.bump();
        }
        if self.generation == 0 || (&self.symbols, &self.charts, self.active, self.visible) != (&symbols, &charts, active, visible) {
            (self.symbols, self.charts, self.active, self.visible) = (symbols, charts, active, visible);
            self.generation += 1;
            wake().notify_all();
        }
    }

    /// Drops the prices of symbols that nothing has shown for a minute.
    fn forget_old(&mut self) {
        let old: Vec<String> = self.left.iter().filter(|(_, t)| t.elapsed() > Duration::from_secs(60)).map(|(s, _)| s.clone()).collect();
        for s in old {
            self.left.remove(&s);
            self.board.forget(&s);
            self.urgent = true;
            self.bump();
        }
    }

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

/// What `window` keeps live: `symbols` (its watchlist's rows) and `charts` (what its charts show, compares too: asked at
/// the chart's pace, and a change to one is in `poll`'s "charts" so the shell redraws). `active`: it is in front
/// (pace.rs FRONT, else BACK). A minimised or hidden one (`visible` false) asks for nothing and streams nothing; showing
/// it again asks for what is due at once. `demo`: no network (quotes come only from `inject`).
pub fn set_symbols(window: &str, symbols: &[String], charts: &[String], active: bool, visible: bool, demo: bool) {
    let clean = |v: &[String]| -> Vec<String> { v.iter().filter(|s| !s.starts_with("###") && !s.trim().is_empty()).map(|s| s.trim().to_string()).collect() };
    if let Ok(mut s) = shared().lock() {
        s.windows.insert(window.to_string(), Shown { symbols: clean(symbols), charts: clean(charts), active, visible });
        s.join_windows();
    }
    if demo {
        return;
    }
    let mut st = started().lock().unwrap_or_else(|e| e.into_inner());
    if !*st {
        *st = true;
        std::thread::spawn(poller);
        if sockets().get().is_some() {
            std::thread::spawn(shell_sockets);
            return;
        }
        #[cfg(feature = "native-http")]
        for v in Venue::ALL {
            std::thread::spawn(move || venue_thread(v));
        }
    }
}

/// Without a network each symbol gets a made-up quote once: the last two closes of generated bars, and for those in
/// `ext` ("AAPL,SPY") a post-market price.
pub fn demo_quotes(symbols: &[String], ext: &str) {
    let wanted = |s: &&str| !s.is_empty() && !s.starts_with("###") && quote(s).is_none() && crate::router::missing_reason(s).is_none();
    for s in symbols.iter().map(|s| s.trim()).filter(wanted) {
        let seed = s.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64)) % 1000;
        if let [.., prev, last] = &chartizer_core::session::demo_bars(30, seed, chartizer_core::Interval::D1)[..] {
            inject(s, last.close, Some(prev.close));
            if ext.split(',').any(|x| x.trim() == s) {
                inject_ext(s, (last.close * 100.42).round() / 100.0, "post");
            }
        }
    }
}

/// `window` closed: what only it showed is no longer kept live.
pub fn close_window(window: &str) {
    if let Ok(mut s) = shared().lock() {
        s.windows.remove(window);
        s.join_windows();
    }
}

/// A chart is loading `symbol`: a price it doesn't have yet is asked for now and on its own, so it waits neither for the
/// shell's next list nor for the others the poller is asking for. Not when nothing is kept live (a demo, no window shown).
pub fn ahead(symbol: &str) {
    let on = *started().lock().unwrap_or_else(|e| e.into_inner());
    let Ok(mut s) = shared().lock() else { return };
    if !on || !s.visible || s.generation == 0 || s.symbols.iter().any(|x| x == symbol) {
        return;
    }
    s.symbols.push(symbol.to_string());
    s.charts.push(symbol.to_string());
    s.forget_old();
    s.left.remove(symbol);
    s.generation += 1;
    wake().notify_all();
    drop(s);
    crate::pace::note_asked(symbol, net::now());
    let symbol = symbol.to_string();
    std::thread::spawn(move || took(crate::quotes(&[symbol])));
}

/// When the sources last answered with quotes (unix seconds; 0: not yet).
static CAME: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub fn came() -> i64 {
    CAME.load(std::sync::atomic::Ordering::Relaxed)
}

/// Quotes the sources answered, through the bad-price guard.
fn took(got: Vec<(String, Quote)>) {
    if !got.is_empty() {
        CAME.store(net::now() as i64, std::sync::atomic::Ordering::Relaxed);
    }
    let Ok(mut s) = shared().lock() else { return };
    let now = Instant::now();
    let mut changed = false;
    for (k, q) in got {
        let first = !s.board.quotes.contains_key(&k);
        if s.board.accept(&k, q.price) && s.board.set(&k, q, now) {
            changed = true;
            if s.charts.contains(&k) {
                s.urgent |= first;
                s.chart_ticks.insert(k);
            }
        }
    }
    if changed {
        s.bump();
    }
}

/// A chart's load failed: the poller looks again at when it is next needed.
pub(crate) fn replan() {
    if let Ok(mut s) = shared().lock() {
        if s.generation > 0 {
            s.generation += 1;
            wake().notify_all();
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

/// The rows of the watchlists on screen: what `poll` tells the quotes of.
pub fn rows() -> Vec<String> {
    shared().lock().map(|s| s.symbols.iter().cloned().collect()).unwrap_or_default()
}

/// The latest quote of `symbol` the stream holds (None before its first one): what a chart's extended-hours price
/// line reads on the shells that keep their quotes here.
pub fn quote(symbol: &str) -> Option<Quote> {
    shared().lock().ok()?.board.quotes.get(symbol.trim()).cloned()
}

/// The size traded on `symbol`'s stream since the app started (0 for one that isn't streamed).
pub fn traded(symbol: &str) -> f64 {
    shared().lock().ok().and_then(|s| s.traded.get(symbol.trim()).copied()).unwrap_or(0.0)
}

/// Asks for every symbol again now (Reload, pull to refresh, another order of sources), and
/// for every chart's bars when it next loads.
pub fn refresh() {
    crate::shelf::sources_changed();
    crate::pace::reset_asks();
    if let Ok(mut s) = shared().lock() {
        s.baseline_at = None;
        s.generation += 1;
        wake().notify_all();
    }
}

/// Every chart is told as if its price had changed: the shell looks whether its bars are due.
pub fn tick_charts() {
    if let Ok(mut s) = shared().lock() {
        let charts = s.charts.clone();
        s.chart_ticks.extend(charts);
        s.bump();
    }
}

/// Something else the apps wait for happened: `wait` answers now.
pub fn poke() {
    if let Ok(mut s) = shared().lock() {
        s.urgent = true;
        s.bump();
    }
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
/// flashes since the last poll (`{"SYM":"up"|"down"}`; none older than `FLASH_AGE`, from while the app was away), and the flash look.
pub fn poll() -> Value {
    let Ok(mut s) = shared().lock() else { return json!({}) };
    poll_locked(&mut s)
}

/// `poll`'s answer once something changed since the last answer (at once if it already has), or after `timeout`
/// with nothing new (the same answer, without flashes). Trades that come faster are answered together, `BATCH` apart,
/// so a busy pair doesn't redraw a chart for each. The shells call it in a loop off their UI thread.
pub fn wait(timeout: Duration) -> Value {
    const BATCH: Duration = Duration::from_millis(333);
    let Ok(g) = shared().lock() else { return json!({}) };
    let Ok((s, _)) = wake().wait_timeout_while(g, timeout, |s| s.changed == s.delivered) else { return json!({}) };
    let early = s.answered_at.map(|t| BATCH.saturating_sub(t.elapsed())).unwrap_or_default();
    let Ok((mut s, _)) = wake().wait_timeout_while(s, early, |s| !s.urgent) else { return json!({}) };
    s.urgent = false;
    s.answered_at = Some(Instant::now());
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
    // Rows that will have no quote, with the reason to show instead (a FRED series without the key FRED needs here).
    let missing: serde_json::Map<String, Value> =
        s.symbols.iter().filter(|x| !quotes.contains_key(*x)).filter_map(|x| crate::router::missing_reason(x).map(|r| (x.clone(), json!(r)))).collect();
    json!({
        "quotes": quotes,
        "missing": missing,
        "flash": flashes.iter().filter(|(k, _)| s.symbols.contains(k)).map(|(k, up)| (k.clone(), json!(if *up { "up" } else { "down" }))).collect::<serde_json::Map<_, _>>(),
        "charts": chart_ticks,
        "style": {"up": flash::UP, "down": flash::DOWN, "strength": flash::STRENGTH, "half": flash::HALF, "stepMs": flash::STEP_MS},
    })
}

/// Asks for the symbols that aren't streaming when pace.rs says they're due (all of them every 5 minutes, for the crypto
/// baseline), sleeping until the next is due or the symbols change: no wake-ups while nothing is due.
fn poller() {
    let mut seen_gen = 0;
    let mut met = HashSet::new();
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
        let t = net::now();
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
            want.extend(newcomers(&paced, &want, &mut met, &s.board.quotes));
            if baseline {
                for x in &streamed {
                    if !want.contains(x) {
                        want.push(x.clone());
                    }
                }
            }
            // A chart whose load failed is told to try again when its time comes, also while no price moves.
            let (again, next_try) = if visible { crate::pace::retries(&charts, t) } else { (vec![], f64::INFINITY) };
            if !again.is_empty() {
                s.chart_ticks.extend(again);
                s.bump();
            }
            // Wake for the next due ask or retry, the next baseline, and a streamed pair going quiet.
            let next_due = next_due.min(next_try);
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
            took(crate::quotes(&want));
            continue;
        }
        let Ok(g) = shared().lock() else { return };
        let _ = wake().wait_timeout_while(g, next, |s| s.generation == seen_gen);
    }
}

/// Symbols shown for the first time without a price: asked now, whatever their turn. (A ratio's turn is its tickers',
/// which may have been asked a moment ago for themselves.) `met`: those seen before.
fn newcomers(shown: &[String], want: &[String], met: &mut HashSet<String>, quotes: &HashMap<String, Quote>) -> Vec<String> {
    met.retain(|x| shown.contains(x));
    shown.iter().filter(|x| met.insert((*x).clone()) && !quotes.contains_key(*x) && !want.contains(x)).cloned().collect()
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
        // An index name whose feed is a perpetual streams that market.
        let market = crate::index::effective(s).unwrap_or(s);
        if chartizer_core::symbols::crypto_product(market).is_none() {
            continue;
        }
        if let Some(p) = crate::crypto::pair(market).filter(streams_trades) {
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
        // Another market has another 00:00 UTC price.
        if map.iter().any(|(k, m)| s.streamed.get(k).is_some_and(|o| o != m)) {
            s.baseline_at = None;
        }
        s.streamed = map;
        s.sockets += 1;
    }
    wake().notify_all();
}

fn record(v: Venue, trades: Vec<Trade>) {
    if trades.is_empty() {
        return;
    }
    let Ok(mut s) = shared().lock() else { return };
    let now = Instant::now();
    let mut changed = false;
    for t in trades.into_iter().filter(|t| t.price.is_finite()) {
        let syms: Vec<String> = s.streamed.iter().filter(|(_, m)| m.0 == v && m.1 == t.id).map(|(k, _)| k.clone()).collect();
        for sym in syms {
            s.last_tick.insert(sym.clone(), now);
            if !s.board.accept(&sym, t.price) {
                continue;
            }
            let previous_close = s.board.quotes.get(&sym).map(|q| q.previous_close).unwrap_or(t.price);
            *s.traded.entry(sym.clone()).or_default() += t.size;
            s.board.set(&sym, Quote { price: t.price, previous_close, time: t.time.or(Some(net::now())), ..Default::default() }, now);
            changed = true;
            if s.charts.contains(&sym) {
                s.chart_ticks.insert(sym);
            }
        }
    }
    if changed {
        s.bump();
    }
}

fn wanted(v: Venue) -> HashSet<String> {
    venue_markets().lock().map(|m| m.get(&v).cloned().unwrap_or_default()).unwrap_or_default()
}

/// Carries out a venue's `Act`s (the app's sockets on Apple).
pub type Sockets = Box<dyn Fn(Venue, &Act) + Send + Sync>;

fn sockets() -> &'static OnceLock<Sockets> {
    static S: OnceLock<Sockets> = OnceLock::new();
    &S
}

/// The app carries the websockets: `f` opens, sends, pings and closes, and the app answers with `socket_event`. Call it
/// before the first `set_symbols`.
pub fn set_sockets(f: Sockets) {
    let _ = sockets().set(f);
}

fn links() -> &'static Mutex<HashMap<Venue, Link>> {
    static L: OnceLock<Mutex<HashMap<Venue, Link>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Venue::ALL.into_iter().map(|v| (v, Link::new(v))).collect()))
}

pub enum SocketEvent<'a> {
    Message(&'a str),
    /// A pong.
    Alive,
    Failed,
}

/// What the app's socket `id` of a venue heard.
pub fn socket_event(v: Venue, id: u64, e: SocketEvent) {
    let failed = {
        let Ok(mut l) = links().lock() else { return };
        let Some(link) = l.get_mut(&v) else { return };
        if matches!(e, SocketEvent::Failed) {
            link.failed(id, net::now())
        } else {
            link.heard(id, net::now());
            false
        }
    };
    if failed {
        nudge_sockets();
    }
    if let SocketEvent::Message(text) = e {
        record(v, parse_trades(v, text));
    }
}

fn nudge_sockets() {
    if let Ok(mut s) = shared().lock() {
        s.sockets += 1;
        wake().notify_all();
    }
}

/// The device woke up: its sockets are dead, whatever they say.
pub fn woke() {
    if let Ok(mut l) = links().lock() {
        l.values_mut().for_each(Link::drop_socket);
    }
    nudge_sockets();
}

/// Drives the app's sockets: does what each venue's `Link` says, then sleeps until the next is due or something
/// changed.
fn shell_sockets() {
    let Some(carry) = sockets().get() else { return };
    loop {
        let seen = shared().lock().map(|s| s.sockets).unwrap_or(0);
        let mut next: Option<f64> = None;
        for v in Venue::ALL {
            let (acts, due) = match links().lock() {
                Ok(mut l) => l.get_mut(&v).map(|l| l.step(&wanted(v), net::now())).unwrap_or_default(),
                Err(_) => return,
            };
            for a in &acts {
                carry(v, a);
            }
            next = match (next, due) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        let sleep = Duration::from_secs_f64(next.map_or(3600.0, |t| (t - net::now()).clamp(0.05, 3600.0)));
        let Ok(g) = shared().lock() else { return };
        let _ = wake().wait_timeout_while(g, sleep, |s| s.sockets == seen);
    }
}

/// One venue's websocket on tungstenite, driven by its `Link`.
#[cfg(feature = "native-http")]
fn venue_thread(v: Venue) {
    use std::io::ErrorKind;
    use tungstenite::Message;
    let mut link = Link::new(v);
    let mut ws: Option<Ws> = None;
    let mut id = 0;
    loop {
        let (acts, due) = link.step(&wanted(v), net::now());
        for a in acts {
            let ok = match (a, ws.as_mut()) {
                (Act::Open(url, n), _) => {
                    id = n;
                    ws = connect(url).ok();
                    // Connecting took a while: the silence counts from here.
                    link.heard_open(id, net::now());
                    ws.is_some()
                }
                (Act::Send(t), Some(w)) => w.send(Message::text(t)).is_ok(),
                (Act::Ping, Some(w)) => w.send(Message::Ping(Vec::new().into())).is_ok(),
                (Act::Close, Some(w)) => {
                    let _ = w.close(None);
                    ws = None;
                    true
                }
                (_, None) => true,
            };
            if !ok {
                link.failed(id, net::now());
                ws = None;
                break;
            }
        }
        let Some(w) = ws.as_mut() else {
            // Until the next try, or for as long as there is nothing to stream on this venue.
            let sleep = Duration::from_secs_f64(due.map_or(3600.0, |t| (t - net::now()).clamp(0.05, 60.0)));
            let empty = due.is_none();
            if let Ok(g) = shared().lock() {
                let _ = wake().wait_timeout_while(g, sleep, |_| !empty || wanted(v).is_empty());
            }
            continue;
        };
        match w.read() {
            Ok(msg) => {
                link.heard(id, net::now());
                match &msg {
                    Message::Text(t) => record(v, parse_trades(v, t.as_str())),
                    Message::Binary(b) => record(v, parse_trades(v, &String::from_utf8_lossy(b))),
                    _ => {}
                }
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => {
                link.failed(id, net::now());
                ws = None;
            }
        }
    }
}

#[cfg(feature = "native-http")]
pub(crate) type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

#[cfg(feature = "native-http")]
pub(crate) fn connect(url: &str) -> Result<Ws, String> {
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
    Ok(ws)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn show(s: &mut Shared, symbols: &[&str]) {
        let shown = Shown { symbols: symbols.iter().map(|x| x.to_string()).collect(), charts: vec![], active: true, visible: true };
        s.windows.insert(String::new(), shown);
        s.join_windows();
    }

    /// A ratio opened right after its tickers were asked for has its price at once, and is asked for once.
    #[test]
    fn a_new_ratio_does_not_wait_for_its_tickers_turn() {
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (mut met, mut quotes) = (HashSet::new(), HashMap::new());
        assert_eq!(newcomers(&s(&["AAPL", "SPY"]), &s(&["AAPL", "SPY"]), &mut met, &quotes), s(&[]));
        assert_eq!(newcomers(&s(&["AAPL", "SPY", "AAPL/SPY"]), &[], &mut met, &quotes), s(&["AAPL/SPY"]));
        assert_eq!(newcomers(&s(&["AAPL", "SPY", "AAPL/SPY"]), &[], &mut met, &quotes), s(&[]));
        quotes.insert("AAPL/SPY".to_string(), Quote { price: 0.5, ..Default::default() });
        newcomers(&s(&["AAPL"]), &[], &mut met, &quotes);
        assert_eq!(newcomers(&s(&["AAPL/SPY"]), &[], &mut met, &quotes), s(&[]), "its price is still there");
    }

    /// A list or chart that comes back soon has its price at once; after a minute it waits for a new one.
    #[test]
    fn a_price_nothing_has_shown_for_a_minute_is_dropped() {
        let mut s = Shared::default();
        show(&mut s, &["AAPL", "MSFT"]);
        for k in ["AAPL", "MSFT"] {
            s.board.set(k, Quote { price: 10.0, ..Default::default() }, Instant::now());
        }
        show(&mut s, &["MSFT"]);
        show(&mut s, &["AAPL", "MSFT"]);
        assert!(s.board.quotes.contains_key("AAPL") && s.left.is_empty());
        show(&mut s, &["MSFT"]);
        *s.left.get_mut("AAPL").unwrap() -= Duration::from_secs(61);
        s.urgent = false;
        show(&mut s, &["AAPL", "MSFT"]);
        assert!(!s.board.quotes.contains_key("AAPL") && s.board.quotes.contains_key("MSFT") && s.urgent);
    }
}
