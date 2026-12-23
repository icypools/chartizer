//! A list a source publishes for the day (the exchanges' markets, the US listings): in memory and in a file of the cache
//! folder, downloaded again when it is a day old.

use crate::net;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;

/// How long `soon` waits for a list there is no copy of.
const SOON: Duration = Duration::from_secs(1);

pub struct DayList<T: 'static> {
    file: &'static str,
    /// The file's text as the list and when it was downloaded.
    read: fn(&str) -> Option<(T, f64)>,
    /// Downloads the list (the old one is given), as itself and as the file's text at that time. None: no answer.
    fetch: fn(Option<&T>, f64) -> Option<(T, String)>,
    /// Run once there is a first list.
    first: fn(),
    state: Mutex<State<T>>,
    fetching: Mutex<()>,
}

struct State<T> {
    list: Option<Arc<T>>,
    fetched: f64,
    /// The last download attempt (offline, it isn't retried for 5 minutes).
    tried: f64,
    /// The file looked at so far (the cache folder can be set after the first question).
    looked: Option<PathBuf>,
}

impl<T: Send + Sync> DayList<T> {
    pub const fn new(file: &'static str, read: fn(&str) -> Option<(T, f64)>, fetch: fn(Option<&T>, f64) -> Option<(T, String)>, first: fn()) -> Self {
        let state = State { list: None, fetched: 0.0, tried: 0.0, looked: None };
        DayList { file, read, fetch, first, state: Mutex::new(state), fetching: Mutex::new(()) }
    }

    fn path(&self) -> Option<PathBuf> {
        net::cache_dir().map(|d| d.join(self.file))
    }

    fn state(&self) -> MutexGuard<'_, State<T>> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.list.is_none() {
            let path = self.path();
            if path != g.looked {
                if let Some((l, t)) = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| (self.read)(&s)) {
                    (g.list, g.fetched) = (Some(Arc::new(l)), t);
                }
                g.looked = path;
            }
        }
        g
    }

    /// The list in memory or in the cache folder, of any age, with no network.
    pub fn cached(&self) -> Option<Arc<T>> {
        self.state().list.clone()
    }

    fn due(&self) -> bool {
        let (g, now) = (self.state(), net::now());
        now - g.tried >= 300.0 && (g.list.is_none() || now - g.fetched >= 86_400.0)
    }

    /// Today's list, downloaded when there is none or it is a day old (blocks then; run off the UI thread). The old one
    /// when that fails, None without one.
    pub fn today(&self) -> Option<Arc<T>> {
        if self.due() {
            // One download at a time; whoever waited finds the new list.
            let _g = self.fetching.lock().unwrap_or_else(|e| e.into_inner());
            if self.due() {
                let t = net::now();
                let got = (self.fetch)(self.cached().as_deref(), t);
                let mut g = self.state();
                g.tried = net::now();
                if let Some((l, text)) = got {
                    let first = g.list.is_none();
                    (g.list, g.fetched) = (Some(Arc::new(l)), t);
                    drop(g);
                    if let Some(p) = self.path() {
                        crate::cache::write(&p, text.as_bytes());
                    }
                    if first {
                        (self.first)();
                    }
                }
            }
        }
        self.cached()
    }

    /// The list of any age at once, downloading today's behind it; without one, waits a moment for the download.
    pub fn soon(&'static self) -> Option<Arc<T>> {
        let old = self.cached();
        if !self.due() {
            return old;
        }
        let (done, got) = mpsc::channel();
        std::thread::spawn(move || done.send(self.today()));
        old.or_else(|| got.recv_timeout(SOON).ok().flatten())
    }
}
