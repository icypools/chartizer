//! What runs beside the windows for as long as the app does: the brokers' keep-alive and the settings sync, each on a
//! thread of its own. What they need of the app, which alone can reach the OS's secure store and some shared places, is
//! told in `wait`:
//!
//! - "secrets" [{"account","secret": string | null}]: to keep in the secure store (null: to delete). Refused there:
//!   `secretFailed` {"account","reason"}, and the page says so ("sources" in "pages").
//! - "brokers" {"prompt","warning"}: broker_call.rs `brokerPrompt`, when it changed.
//! - "sync" {"read": place, "names", "times": bool}: a shared place only the app reads (`open`'s "readsPlace", or a
//!   "content:" address). "times": when its files changed, back with `syncTimes` {"times": {name: ms}}. Else their
//!   texts, with `syncNow` {"remote","fileOnly"?}; the app writes the answer's "writeRemote" and ends with `syncCommit`
//!   {"error"?}.
//! - "notices" [text]: about the person's own files.

use crate::windows::tell;
use crate::{broker_call, sync_call, windows};
use chartizer_core::docs::{self, Doc};
use chartizer_data::broker;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::Duration;

/// What the apps were last told of the brokers, and the ones whose data is used, in order.
static BROKERS: Mutex<(Value, Option<Vec<&'static str>>)> = Mutex::new((Value::Null, None));

/// The hub changed: new secrets go to the app's store, and the charts ask again when other brokers answer from now on.
pub(crate) fn brokers_changed(anew: bool) -> Option<Value> {
    keep(broker_call::secrets());
    let used: Vec<&str> = broker::ranked().into_iter().filter(|b| broker::is_on(*b)).map(|b| b.id()).collect();
    let now = broker_call::prompt(&json!({}));
    let mut was = BROKERS.lock().unwrap_or_else(|e| e.into_inner());
    if was.1.replace(used.clone()).is_some_and(|w| w != used) {
        std::thread::spawn(windows::reload);
    }
    (std::mem::replace(&mut was.0, now.clone()) != now || anew).then(|| json!({"prompt": now["prompt"], "warning": now["warning"]}))
}

/// Secrets for the app's secure store.
pub(crate) fn keep(secrets: Vec<Value>) {
    if !secrets.is_empty() {
        tell(|n| n.secrets.extend(secrets));
    }
}

/// The keep-alive (broker/reconnect.rs `tick`), once the app gave the stored sign-ins (`brokerLoad`): only while a window
/// can be seen.
pub(crate) fn brokers() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        broker::on_change(|| tell(|n| n.brokers = true));
        tell(|n| n.brokers = true);
        std::thread::spawn(|| loop {
            windows::until_seen();
            let next = broker::tick();
            if !broker::take_switched_on().is_empty() {
                broker_call::save();
            }
            // (A sign-in someone is at, and a prompt's own time, move without the hub changing.)
            tell(|n| n.brokers = true);
            windows::pause(Duration::from_secs_f64(next));
        });
    });
}

/// A pass the app reads the shared place for is under way.
static READING: AtomicBool = AtomicBool::new(false);

/// The sync, from `open` on: a pass at start, then whenever one is due (sync_call.rs `next`).
pub(crate) fn sync() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            pass();
            loop {
                match sync_call::next() {
                    sync_call::Next::Notices(t) => tell(|n| n.notices.extend(t)),
                    sync_call::Next::Look => ask(true),
                    sync_call::Next::Pass => pass(),
                    sync_call::Next::Nothing => {}
                }
            }
        });
    });
}

/// The app is in front again: what other devices saved meanwhile is looked at now.
pub(crate) fn front() {
    std::thread::spawn(|| match sync_call::app_place() {
        Some(_) => ask(true),
        None if sync_call::changed() => pass(),
        None => {}
    });
}

fn ask(times: bool) {
    if let Some(place) = sync_call::app_place() {
        tell(|n| {
            if n.sync.is_null() || n.sync["times"] == true {
                n.sync = json!({"read": place, "names": sync_call::names(), "times": times});
            }
        });
    }
}

/// One pass, here or through the app; the Sync page is told when it is done.
pub(crate) fn pass() {
    if !sync_call::on() {
        return;
    }
    if sync_call::app_place().is_some() {
        if !READING.swap(true, Ordering::Relaxed) {
            ask(false);
        }
    } else {
        docs::flush();
        sync_call::call(&json!({"fn": "syncNow"}));
        done();
    }
}

/// A pass ended: what it brought is on the screen (docs_call.rs `changed`).
pub(crate) fn done() {
    READING.store(false, Ordering::Relaxed);
    tell(|n| _ = n.pages.insert("sync".into()));
}

/// The files another device's pass can hold under a name of this app's: read once more where one didn't read.
pub(crate) fn restore(name: &str, text: Option<&str>) {
    if let (Some(dir), Some(d)) = (docs::dir(), Doc::ALL.into_iter().find(|d| chartizer_core::userfile::sync_name(d.file(docs::own_names())) == Some(name))) {
        chartizer_core::userfile::restore(&dir.join(d.file(docs::own_names())), text);
        docs::reread(d);
    }
}
