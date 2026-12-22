//! The bars charts loaded lately, for every chart of the app: one fetch for all that ask for the same at the same time,
//! none for bars that are fresh or can't have changed since (`pace::bars_final`), and an older copy to show while a slow
//! source answers. In memory only; another source for prices empties it (`sources_changed`).

use crate::{net::now, router, DataError};
use chartizer_core::{Bar, Interval};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The most kept (a grid of 32 charts on two timeframes, and their compares).
const LIMIT: usize = 80;

type Got = Result<Vec<Bar>, String>;
type Flight = Arc<(Mutex<Option<Got>>, Condvar)>;

struct Entry {
    bars: Vec<Bar>,
    at: f64,
    used: f64,
}

#[derive(Default)]
struct Shelf {
    entries: HashMap<String, Entry>,
    flights: HashMap<String, Flight>,
}

fn shelf() -> &'static Mutex<Shelf> {
    static S: OnceLock<Mutex<Shelf>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn key(symbol: &str, interval: Interval, r: router::Route) -> String {
    format!("{symbol}|{}|{}|{}", interval.name(), r.extended && interval.is_intraday(), r.brokers)
}

/// `symbol`'s bars: the ones kept when younger than `max_age` seconds or final, else loaded (blocks).
pub fn bars(symbol: &str, interval: Interval, r: router::Route, tz: chrono_tz::Tz, max_age: f64) -> Result<Vec<Bar>, DataError> {
    get(key(symbol, interval, r), symbol, max_age, || router::bars(symbol, interval, r, tz).map_err(|e| e.to_string())).map_err(DataError::BadResponse)
}

fn get(k: String, symbol: &str, max_age: f64, load: impl FnOnce() -> Got) -> Got {
    let lock = || shelf().lock().unwrap_or_else(|e| e.into_inner());
    let flight = {
        let mut s = lock();
        if let Some(e) = s.entries.get_mut(&k) {
            let age = now() - e.at;
            if age <= max_age || (max_age > 0.0 && crate::pace::bars_final(symbol, age, now())) {
                e.used = now();
                return Ok(e.bars.clone());
            }
        }
        if let Some(f) = s.flights.get(&k).cloned() {
            drop(s);
            let g = f.0.lock().unwrap_or_else(|e| e.into_inner());
            let g = f.1.wait_while(g, |x| x.is_none()).unwrap_or_else(|e| e.into_inner());
            return g.clone().unwrap_or_else(|| Err(String::new()));
        }
        let f: Flight = Default::default();
        s.flights.insert(k.clone(), f.clone());
        f
    };
    // (A panic in a parser is a failed load: whoever waits for it must hear.)
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load)).unwrap_or_else(|_| Err(chartizer_core::words::w("noData").into()));
    {
        let mut s = lock();
        // Emptied meanwhile: these are the old source's bars.
        if s.flights.get(&k).is_some_and(|f| Arc::ptr_eq(f, &flight)) {
            s.flights.remove(&k);
            if let Ok(b) = got.as_ref() {
                s.entries.insert(k, Entry { bars: b.clone(), at: now(), used: now() });
                while s.entries.len() > LIMIT {
                    let Some(old) = s.entries.iter().min_by(|a, b| a.1.used.total_cmp(&b.1.used)).map(|e| e.0.clone()) else { break };
                    s.entries.remove(&old);
                }
            }
        }
    }
    *flight.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(got.clone());
    flight.1.notify_all();
    got
}

/// The copy kept, however old. No network.
pub fn peek(symbol: &str, interval: Interval, r: router::Route) -> Option<Vec<Bar>> {
    shelf().lock().ok()?.entries.get(&key(symbol, interval, r)).map(|e| e.bars.clone())
}

/// Prices come from elsewhere now (a feed picked, a broker connected or moved, a portfolio edited, the exchanges'
/// lists loaded), or the person asked for fresh ones: nothing kept counts.
pub fn sources_changed() {
    if let Ok(mut s) = shelf().lock() {
        *s = Shelf::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn one_load_for_all_who_ask_and_none_for_fresh_bars() {
        static LOADS: AtomicUsize = AtomicUsize::new(0);
        let bar = Bar { time: 1.0, open: 1.0, high: 1.0, low: 1.0, close: 1.0, volume: 1.0 };
        let ask = |age: f64| {
            get("SHELF1|D".into(), "SHELF1", age, || {
                LOADS.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(80));
                Ok(vec![bar])
            })
        };
        std::thread::scope(|s| {
            let all: Vec<_> = (0..4).map(|_| s.spawn(|| ask(15.0))).collect();
            all.into_iter().for_each(|t| assert_eq!(t.join().unwrap().unwrap().len(), 1));
        });
        assert_eq!(LOADS.load(Ordering::SeqCst), 1);
        assert!(ask(15.0).is_ok());
        assert_eq!(LOADS.load(Ordering::SeqCst), 1, "fresh");
        assert!(ask(0.0).is_ok());
        assert_eq!(LOADS.load(Ordering::SeqCst), 2, "asked for fresh ones");
        let failed = get("SHELF2|D".into(), "SHELF2", 15.0, || Err("offline".into()));
        assert_eq!(failed.unwrap_err(), "offline");
        assert_eq!(get("SHELF2|D".into(), "SHELF2", 15.0, || Ok(vec![bar])).unwrap().len(), 1, "a failure isn't kept");
    }
}
