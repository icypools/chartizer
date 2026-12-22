//! Which source's quote a symbol shows when a broker and Yahoo both carry it: the freshest, judged from the time of
//! each source's newest trade or quote (Quote.time / ext_time, as the source gives it). No clock times and no
//! session schedules: what the sources' own timestamps say decides.
//!
//! - The newest timestamp wins; sources within `TOLERANCE_SECS` of it count as just as fresh, and among those the
//!   higher-priority one (the broker, then the person's broker order, then Yahoo) wins, so two live sources don't
//!   take turns.
//! - A source that fails, has expired (not connected) or returns nothing has no candidate and loses; one whose
//!   timestamp stops moving loses as soon as another's moves ahead, and wins again once its own moves ahead.
//! - A source that says its market is closed gets no tolerance: it wins only when no other source is newer.
//! - A quote without a timestamp can't be judged: it keeps its place by priority (as before the rule).
//! - Back-off: a source whose timestamp hasn't advanced over `STALE_POLLS` polls is asked only every 2nd, 4th, …
//!   up to every `MAX_SKIPPED_POLLS + 1`th poll for that symbol, and its last quote stands in meanwhile; the first
//!   poll that shows a newer timestamp ends the back-off. A failure doesn't back off (the next poll tries again,
//!   as before). This never adds requests: it only skips some.
use crate::Quote;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Sources whose newest prices are this close (seconds) count as equally fresh: the higher priority one wins.
pub const TOLERANCE_SECS: f64 = 60.0;
/// Polls in a row without a newer timestamp before a source is asked less often.
pub const STALE_POLLS: u32 = 3;
/// The most polls skipped in a row while backing off.
pub const MAX_SKIPPED_POLLS: u32 = 8;

#[derive(Clone, Debug, Default)]
struct Seen {
    newest: Option<f64>,
    still: u32,
    skip: u32,
    quote: Option<Quote>,
}

/// What each (symbol, source) answered lately: its newest timestamp, how many polls it hasn't moved, the polls to
/// skip and its last quote.
#[derive(Debug, Default)]
pub struct Tracker {
    seen: HashMap<(String, String), Seen>,
}

fn key(symbol: &str, source: &str) -> (String, String) {
    (symbol.to_uppercase(), source.to_string())
}

impl Tracker {
    /// Whether to ask `source` for `symbol` on this poll (false while it backs off; each call uses up one skip).
    pub fn due(&mut self, symbol: &str, source: &str) -> bool {
        match self.seen.get_mut(&key(symbol, source)) {
            Some(s) if s.skip > 0 && s.quote.is_some() => {
                s.skip -= 1;
                false
            }
            _ => true,
        }
    }

    /// The last quote `source` gave for `symbol` (stands in while it backs off).
    pub fn cached(&self, symbol: &str, source: &str) -> Option<Quote> {
        self.seen.get(&key(symbol, source)).and_then(|s| s.quote)
    }

    /// One poll's answer: the quote, or None when the source failed or had nothing.
    pub fn observe(&mut self, symbol: &str, source: &str, q: Option<Quote>) {
        let s = self.seen.entry(key(symbol, source)).or_default();
        let Some(q) = q else {
            *s = Seen { newest: s.newest, ..Default::default() };
            return;
        };
        match q.newest() {
            Some(t) if s.newest.is_some_and(|n| t <= n) => {
                s.still += 1;
                if s.still >= STALE_POLLS {
                    s.skip = (1u32 << (s.still - STALE_POLLS).min(8)).min(MAX_SKIPPED_POLLS);
                }
            }
            Some(t) => (s.newest, s.still, s.skip) = (Some(t), 0, 0),
            None => (s.still, s.skip) = (0, 0),
        }
        s.quote = Some(q);
    }

    /// Forgets everything `source` answered (its credential changed or it was disconnected).
    pub fn forget(&mut self, source: &str) {
        self.seen.retain(|(_, s), _| s != source);
    }

    /// Polls in a row `source` hasn't advanced for `symbol`.
    pub fn stale_polls(&self, symbol: &str, source: &str) -> u32 {
        self.seen.get(&key(symbol, source)).map_or(0, |s| s.still)
    }
}

/// The freshest of `candidates` (in priority order, highest first; None: the source failed or had nothing), with
/// ties within `TOLERANCE_SECS` going to the higher priority. Returns its index.
pub fn pick(candidates: &[Option<Quote>]) -> Option<usize> {
    let newest = candidates.iter().flatten().filter_map(Quote::newest).fold(f64::NEG_INFINITY, f64::max);
    let near = |q: &Quote| q.newest().is_none_or(|t| t >= newest - TOLERANCE_SECS);
    // The tolerance is for sources that are trading (so two live ones don't take turns). A source that says its
    // market is closed isn't live: it keeps its place only when nothing else is newer. (After 8 PM E*TRADE held 809
    // against Yahoo's later 812, seconds apart.)
    let live = |q: &Quote| q.session != Some("closed");
    if let Some(i) = candidates.iter().position(|c| c.is_some_and(|q| near(&q) && live(&q))) {
        return Some(i);
    }
    let strictly = candidates.iter().position(|c| c.is_some_and(|q| q.newest().is_some_and(|t| t >= newest)));
    strictly.or_else(|| candidates.iter().position(|c| c.is_some_and(|q| near(&q))))
}

/// During the US overnight session, whether Yahoo's overnight price (`yahoo`: ext labelled "night", first seen at
/// its ext_time) beats a broker's quote that has nothing from that session: the broker's newest price is still the
/// regular close Yahoo has, or its quote has no time to judge it by. A broker whose own timestamp is "now" while its
/// price is Friday's close (a snapshot's update time, not a trade's) would otherwise win by the tolerance. A broker
/// that trades overnight itself (a price that moved off the close) keeps the freshest-wins rule.
pub fn overnight_wins(broker: &Quote, yahoo: &Quote) -> bool {
    if yahoo.ext_label != Some("night") || yahoo.ext.is_none() {
        return false;
    }
    let newest_price = match (broker.ext, broker.ext_time, broker.time) {
        (Some(e), Some(et), t) if t.is_none_or(|t| et > t) => e,
        _ => broker.price,
    };
    broker.newest().is_none() || newest_price == yahoo.price
}

/// Seconds around Yahoo's closing print in which a broker's last regular trade is that same close.
const CLOSE_SECS: f64 = 600.0;

/// Outside the regular session a US stock's price is its official close and the later trade goes on the line under it,
/// whichever source won (`q`: a broker's quote; `yahoo`: Yahoo's, whose regular price is the exchange's close once its
/// session isn't "regular"). Two things brokers do differently:
/// - The evening before an ex-dividend day E*TRADE gives the close less the dividend (GFS 39.38 for a 39.50 close with
///   0.12 going ex the next day), so the day's change read wrong.
/// - Most give one last price, which after hours is the extended trade: it stood as the day's price.
///
/// `in_regular`: whether a time is in the symbol's regular session (Yahoo's answer may be from just before the open).
pub fn settle(q: &mut Quote, yahoo: &Quote, in_regular: impl Fn(f64) -> bool) {
    let Some(close) = yahoo.time.filter(|_| yahoo.session.is_some_and(|s| s != "regular")) else { return };
    if q.session == Some("regular") || q.time.is_some_and(&in_regular) {
        return;
    }
    match q.time {
        Some(t) if t > close + CLOSE_SECS => {
            if q.ext.is_some() || q.price == yahoo.price {
                return;
            }
            let label = crate::ext_label_at(t, close);
            (q.ext, q.ext_label, q.ext_time) = (Some(q.price), Some(label), Some(t));
            q.session = Some(if label == "night" { "overnight" } else { label });
            (q.price, q.time) = (yahoo.price, yahoo.time);
        }
        Some(t) if t < close - CLOSE_SECS => {}
        _ => (q.price, q.time) = (yahoo.price, yahoo.time),
    }
}

/// One poll for a symbol that several sources serve, in priority order: each source's answer this poll is noted
/// (`Some(Some(q))`: a quote; `Some(None)`: it failed or had nothing; `None`: not asked this poll, as while it backs
/// off, its last quote standing in), then the freshest current quote wins (`pick`). Returns the winner's index.
pub fn decide(t: &mut Tracker, symbol: &str, answers: &[(&str, Option<Option<Quote>>)]) -> Option<(usize, Quote)> {
    let current: Vec<Option<Quote>> = answers
        .iter()
        .map(|(source, a)| {
            if let Some(a) = a {
                t.observe(symbol, source, *a);
            }
            t.cached(symbol, source)
        })
        .collect();
    let i = pick(&current)?;
    Some((i, current[i]?))
}

static TRACKER: OnceLock<Mutex<Tracker>> = OnceLock::new();

/// The app's tracker (the router's polls).
pub fn with<R>(f: impl FnOnce(&mut Tracker) -> R) -> R {
    let mut t = TRACKER.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    f(&mut t)
}
