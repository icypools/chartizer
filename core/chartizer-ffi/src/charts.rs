//! The charts, by the ids the apps know them by, and the one lock that every use of a chart or a window takes.
//!
//! An id is never given twice, so a call about a chart that has closed finds nothing. The apps need no lock of their
//! own: a load that ends while a chart is drawn waits for it. Never hold it over a request to a server.

use chartizer_core::model::Interval;
use chartizer_core::session::Session;
use chartizer_core::window::ChartCell;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

static GATE: Mutex<()> = Mutex::new(());

thread_local! {
    /// How often this thread holds the lock, and the lock.
    static MINE: RefCell<(usize, Option<MutexGuard<'static, ()>>)> = const { RefCell::new((0, None)) };
}

/// While one of these lives no other thread uses a chart or a window; the thread that has one may take another.
pub struct Held(std::marker::PhantomData<*const ()>);

pub fn hold() -> Held {
    MINE.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 == 0 {
            m.1 = Some(GATE.lock().unwrap_or_else(|e| e.into_inner()));
        }
        m.0 += 1;
    });
    Held(std::marker::PhantomData)
}

impl Drop for Held {
    fn drop(&mut self) {
        MINE.with(|m| {
            let mut m = m.borrow_mut();
            m.0 -= 1;
            if m.0 == 0 {
                m.1 = None;
            }
        });
    }
}

/// (Boxed: a chart stays where it is while others come and go.)
static CHARTS: Mutex<(usize, BTreeMap<usize, Box<Session>>)> = Mutex::new((0, BTreeMap::new()));

fn charts() -> MutexGuard<'static, (usize, BTreeMap<usize, Box<Session>>)> {
    CHARTS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn add(s: Session) -> usize {
    let mut c = charts();
    c.0 += 1;
    let id = c.0;
    c.1.insert(id, Box::new(s));
    id
}

pub(crate) fn remove(id: usize) {
    let _held = hold();
    let gone = charts().1.remove(&id);
    drop(gone);
}

/// The chart with this id, for as long as the caller holds the lock.
pub(crate) fn at(id: usize) -> Option<*mut Session> {
    charts().1.get_mut(&id).map(|s| &mut **s as *mut Session)
}

/// Runs `f` on chart `id`; None when there is no such chart (any more).
pub fn with<R>(id: usize, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let _held = hold();
    // The lock keeps every other thread out, and nothing under `f` closes the chart it is given.
    at(id).map(|s| f(unsafe { &mut *s }))
}

/// A window's chart: it goes with the window that has it.
pub(crate) struct Chart(pub usize);

impl Chart {
    fn with<R>(&self, f: impl FnOnce(&mut Session) -> R) -> R {
        with(self.0, f).expect("a window's chart is there as long as the window has it")
    }
}

impl Drop for Chart {
    fn drop(&mut self) {
        remove(self.0);
    }
}

impl ChartCell for Chart {
    fn symbol(&self) -> String {
        self.with(|s| s.symbol.clone())
    }
    fn set_symbol(&mut self, symbol: &str) {
        self.with(|s| s.set_symbol(symbol))
    }
    fn interval(&self) -> Interval {
        self.with(|s| s.interval)
    }
    fn set_interval(&mut self, interval: Interval) {
        self.with(|s| s.interval = interval)
    }
    fn setup(&self) -> Value {
        self.with(|s| s.setup())
    }
    fn restore(&mut self, layout: &Value) {
        self.with(|s| s.restore(layout))
    }
    fn set_extended_hours(&mut self, on: bool) {
        self.with(|s| s.set_extended_hours(on))
    }
    fn incomplete(&self) -> bool {
        self.with(|s| s.incomplete())
    }
    fn copy(&self) -> Chart {
        Chart(add(self.with(|s| s.copy())))
    }
}
