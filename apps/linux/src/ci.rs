//! When the app has settled, for CI captures: background loads (`blocking`, every
//! `gio::spawn_blocking` of the shell) and one-shot timers (`after`, the debug hooks' delays) are counted, and the app
//! is settled once the first chart has its data (`loaded`) and nothing counted has been pending for a while.
//! Debug hook CHARTIZER_READY=<file>: written once settled (the desktop captures in linux.yml wait for it);
//! CHARTIZER_SCREENSHOT waits for the same (main.rs).
use gtk::{gio, glib};
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    static BUSY: Cell<u32> = const { Cell::new(0) };
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

struct Busy;

impl Busy {
    fn new() -> Self {
        BUSY.with(|b| b.set(b.get() + 1));
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.with(|b| b.set(b.get().saturating_sub(1)));
    }
}

/// `gio::spawn_blocking`, counted while it runs.
pub async fn blocking<T, F>(f: F) -> Result<T, Box<dyn std::any::Any + Send + 'static>>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let _busy = Busy::new();
    gio::spawn_blocking(f).await
}

/// `glib::timeout_add_local_once`, counted until it has run.
pub fn after(d: Duration, f: impl FnOnce() + 'static) {
    let busy = Busy::new();
    glib::timeout_add_local_once(d, move || {
        f();
        drop(busy);
    });
}

/// A chart has its data (or the generated bars standing in for it).
pub fn loaded() {
    LOADED.with(|l| l.set(true));
}

/// Calls `then` once settled: loaded and nothing counted pending for `quiet` (checked every 100 ms), or after `limit`
/// regardless (said on stderr).
pub fn when_settled(quiet: Duration, limit: Duration, then: impl FnOnce() + 'static) {
    let start = Instant::now();
    let mut since: Option<Instant> = None;
    let mut then = Some(then);
    glib::timeout_add_local(Duration::from_millis(100), move || {
        let idle = LOADED.with(|l| l.get()) && BUSY.with(|b| b.get()) == 0;
        since = if idle { since.or_else(|| Some(Instant::now())) } else { None };
        let settled = since.is_some_and(|s| s.elapsed() >= quiet);
        if settled || start.elapsed() >= limit {
            if !settled {
                eprintln!("not settled after {} s: going on", limit.as_secs());
            }
            if let Some(f) = then.take() {
                f();
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

/// Debug hook CHARTIZER_READY=<file> (see above).
pub fn ready_hook() {
    let Some(path) = crate::env("CHARTIZER_READY") else { return };
    when_settled(Duration::from_millis(1500), Duration::from_secs(45), move || match std::fs::write(&path, "ready\n") {
        Ok(_) => println!("ready {path}"),
        Err(e) => eprintln!("ready file {path}: {e}"),
    });
}
