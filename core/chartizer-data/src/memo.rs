//! Answers kept in memory: the one cache of every feed (charts' bars go through shelf.rs, a list published for the day
//! through day_list.rs). One fetch for all who ask for the same at the same time, none while the kept answer is young
//! enough, the least recently used out past `max`. What is kept on disk goes through cache.rs.

use crate::{net::now, DataError};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

type Flight<V> = Arc<(Mutex<Option<Result<V, DataError>>>, Condvar)>;

struct Kept<V> {
    v: V,
    at: f64,
    used: f64,
}

struct State<K, V> {
    kept: BTreeMap<K, Kept<V>>,
    flights: BTreeMap<K, Flight<V>>,
}

pub struct Memo<K, V> {
    max: usize,
    state: Mutex<State<K, V>>,
}

impl<K: Ord + Clone, V: Clone> Memo<K, V> {
    pub const fn new(max: usize) -> Self {
        Memo { max, state: Mutex::new(State { kept: BTreeMap::new(), flights: BTreeMap::new() }) }
    }

    fn lock(&self) -> MutexGuard<'_, State<K, V>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `k`'s answer: the one kept for less than `secs` seconds, else `load`'s (blocks). A failure isn't kept.
    pub fn get(&self, k: K, secs: f64, load: impl FnOnce() -> Result<V, DataError>) -> Result<V, DataError> {
        self.get_if(k, |_, age| age < secs, || load().map(|v| (v, Some(now()))))
    }

    /// `get` for an answer with its own rule (`fresh`: the answer and its age in seconds) or its own date: `load` says
    /// since when the answer stands, None for one that isn't worth keeping.
    pub fn get_if(&self, k: K, fresh: impl Fn(&V, f64) -> bool, load: impl FnOnce() -> Result<(V, Option<f64>), DataError>) -> Result<V, DataError> {
        let flight = {
            let mut s = self.lock();
            if let Some(e) = s.kept.get_mut(&k).filter(|e| fresh(&e.v, now() - e.at)) {
                e.used = now();
                return Ok(e.v.clone());
            }
            if let Some(f) = s.flights.get(&k).cloned() {
                drop(s);
                let g = f.0.lock().unwrap_or_else(|e| e.into_inner());
                let g = f.1.wait_while(g, |x| x.is_none()).unwrap_or_else(|e| e.into_inner());
                return g.clone().unwrap_or_else(no_data);
            }
            let f: Flight<V> = Arc::new((Mutex::new(None), Condvar::new()));
            s.flights.insert(k.clone(), f.clone());
            f
        };
        // (A panic in a parser is a failed load: whoever waits for it must hear.)
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load)).unwrap_or_else(|_| no_data());
        {
            let mut s = self.lock();
            // Emptied meanwhile: this is the old source's answer.
            if s.flights.get(&k).is_some_and(|f| Arc::ptr_eq(f, &flight)) {
                s.flights.remove(&k);
                if let Ok((v, Some(at))) = &got {
                    s.kept.insert(k, Kept { v: v.clone(), at: *at, used: now() });
                    while s.kept.len() > self.max {
                        let Some(old) = s.kept.iter().min_by(|a, b| a.1.used.total_cmp(&b.1.used)).map(|e| e.0.clone()) else { break };
                        s.kept.remove(&old);
                    }
                }
            }
        }
        let got = got.map(|(v, _)| v);
        *flight.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(got.clone());
        flight.1.notify_all();
        got
    }

    /// The answer kept, however old, and its age in seconds. No network.
    pub fn peek(&self, k: &K) -> Option<(V, f64)> {
        self.lock().kept.get(k).map(|e| (e.v.clone(), now() - e.at))
    }

    /// Drops what `keep` refuses.
    pub fn retain(&self, keep: impl Fn(&K, &V) -> bool) {
        self.lock().kept.retain(|k, e| keep(k, &e.v));
    }

    /// Forgets everything, a load still running included (whoever asked for it gets it, nobody after).
    pub fn clear(&self) {
        let mut s = self.lock();
        s.kept.clear();
        s.flights.clear();
    }
}

fn no_data<T>() -> Result<T, DataError> {
    Err(DataError::BadResponse(chartizer_core::words::w("noData").into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn one_load_for_all_who_ask_and_none_for_a_fresh_answer() {
        static M: Memo<&str, u8> = Memo::new(2);
        static LOADS: AtomicUsize = AtomicUsize::new(0);
        let ask = |k: &'static str, secs: f64| {
            M.get(k, secs, || {
                std::thread::sleep(Duration::from_millis(80));
                Ok(LOADS.fetch_add(1, Ordering::SeqCst) as u8)
            })
            .unwrap()
        };
        std::thread::scope(|s| {
            let all: Vec<_> = (0..4).map(|_| s.spawn(|| ask("a", 15.0))).collect();
            all.into_iter().for_each(|t| assert_eq!(t.join().unwrap(), 0));
        });
        assert_eq!((ask("a", 15.0), ask("a", 0.0)), (0, 1), "a fresh one is kept, asked for a new one loads");
        assert_eq!((ask("b", 15.0), ask("a", 15.0), ask("c", 15.0)), (2, 1, 3));
        assert!(M.peek(&"b").is_none() && M.peek(&"a").is_some(), "the least recently used goes first");
        assert_eq!(M.get("d", 15.0, || Err(DataError::Network("offline".into()))).unwrap_err().to_string(), "network: offline");
        assert_eq!(M.get("d", 15.0, || Ok(9)).unwrap(), 9, "a failure isn't kept");
        assert!(M.get("e", 15.0, || panic!("parser")).is_err());
        assert_eq!(M.get_if("e", |_, _| true, || Ok((7, None))).unwrap(), 7);
        assert!(M.peek(&"e").is_none(), "an answer not worth keeping isn't kept");
        M.clear();
        assert!(M.peek(&"a").is_none());
    }
}
