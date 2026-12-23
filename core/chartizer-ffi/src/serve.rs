//! AI control's channel. While prefs.json's "aiControl" is on (off by default; CHARTIZER_MCP=1 stands for it in one run
//! without being saved) the `chartizer-mcp` bridge reaches the commands (agent.rs `control`) with one JSON line each way:
//! {"command","args"} → {"ok","result" | "error"}. A phone has none.
//!
//! - Mac and Linux: a Unix socket that only this user can open, served here (its place: channel.rs).
//! - Windows: a named pipe, which the app makes for this user alone: `wait`'s "control" {"on","pipe"} says when, and each
//!   line it reads is a call of `control` {"command","args"}. Blocks.
//! - What a command leaves to the app comes with `wait`, after the windows it is about: "asks" [{"id","window","do"}]:
//!   "screenshot"; "close" (every panel over the window and Settings, or its "page"); "open" the "page" as `windowRun`'s
//!   "open" names it, with the "name" to show in it, "builder": on the strategy just built, "over" false: only when no
//!   panel is open. The app does it and says so with
//!   `controlDone` {"id","result"? (the picture), "error"?}.

use crate::{agent, docs_call, windows};
use chartizer_core::{docs, lock, words::w};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;

#[path = "../../chartizer-mcp/src/channel.rs"]
mod place;

const KEY: &str = "aiControl";

/// What the app is doing for a command, by number.
static ASKED: Mutex<BTreeMap<u64, Sender<Value>>> = Mutex::new(BTreeMap::new());

fn failed(e: &str) -> Value {
    json!({"ok": false, "error": e})
}

/// A command's answer, once the app has done its part.
fn answer(v: &Value) -> Value {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let mut r = agent::control(v);
    let Some(mut ask) = r.as_object_mut().and_then(|o| o.remove("app")) else { return r };
    let id = LAST.fetch_add(1, Relaxed) + 1;
    let (done, wait) = channel();
    lock(&ASKED).insert(id, done);
    ask["id"] = json!(id);
    windows::tell(|n| n.asks.push(ask));
    let did = wait.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| json!({"error": w("timedOut")}));
    lock(&ASKED).remove(&id);
    if let Some(e) = did["error"].as_str() {
        return failed(e);
    }
    if !did["result"].is_null() {
        r["result"] = did["result"].clone();
    }
    r
}

fn on() -> bool {
    !crate::phone() && (std::env::var("CHARTIZER_MCP").is_ok_and(|v| !v.is_empty()) || docs::pref(KEY) == true)
}

/// The switch may have moved.
pub(crate) fn follow() {
    if channel::set(on()) == Some(false) {
        // An agent's undo steps go with it.
        crate::control::clear_undo();
    }
}

/// Reset to Defaults, by the person: off again. (An agent's reset leaves the switch alone.)
pub(crate) fn reset() {
    docs_call::set_prefs(&json!({KEY: null}));
}

#[cfg(unix)]
mod channel {
    use super::{answer, failed, lock, place, w, Mutex, Value};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::sync::Arc;

    static SERVER: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

    /// None: as it was.
    pub fn set(on: bool) -> Option<bool> {
        let mut server = lock(&SERVER);
        if on == server.is_some() {
            return None;
        }
        if let Some((path, running)) = server.take() {
            running.store(false, Relaxed);
            // The accept loop wakes, sees it is over and ends; then the socket goes.
            let _ = UnixStream::connect(&path);
            let _ = std::fs::remove_file(path);
            return Some(false);
        }
        let path = place::path();
        match listen(&path) {
            Ok(l) => {
                let running = Arc::new(AtomicBool::new(true));
                *server = Some((path, running.clone()));
                std::thread::spawn(move || {
                    for s in l.incoming() {
                        if !running.load(Relaxed) {
                            break;
                        }
                        if let Ok(s) = s {
                            let running = running.clone();
                            std::thread::spawn(move || serve(s, &running));
                        }
                    }
                });
            }
            Err(e) => eprintln!("AI control: can't listen on {path}: {e}"),
        }
        Some(true)
    }

    fn listen(path: &str) -> std::io::Result<UnixListener> {
        let only_mine = |p: &Path, mode| std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
        let path = Path::new(path);
        let dir = path.parent().unwrap_or(Path::new("."));
        let new = !dir.exists();
        std::fs::create_dir_all(dir)?;
        // Our own folder is this user's alone (a place somebody else chose stays as it is).
        if new || !cfg!(target_os = "macos") && std::env::var_os("CHARTIZER_SOCKET").is_none() {
            only_mine(dir, 0o700)?;
        }
        let _ = std::fs::remove_file(path);
        let l = UnixListener::bind(path)?;
        only_mine(path, 0o600)?;
        Ok(l)
    }

    /// One connection: a line in, a line out, until it closes.
    fn serve(s: UnixStream, running: &AtomicBool) {
        let Ok(reader) = s.try_clone() else { return };
        let mut out = s;
        for line in BufReader::new(reader).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()) {
            if !running.load(Relaxed) {
                break;
            }
            let ask: Value = serde_json::from_str(&line).unwrap_or_default();
            let a = crate::caught(|| answer(&ask)).unwrap_or_else(|| failed(w("noAnswer")));
            if writeln!(out, "{a}").is_err() {
                break;
            }
        }
    }

    pub fn news(_: bool) -> Value {
        Value::Null
    }
}

#[cfg(windows)]
mod channel {
    use super::{json, place, windows, Relaxed, Value};
    use std::sync::atomic::AtomicBool;

    static ON: AtomicBool = AtomicBool::new(false);

    /// None: as it was.
    pub fn set(on: bool) -> Option<bool> {
        let new = ON.swap(on, Relaxed) != on;
        if new {
            windows::tell(|n| n.control = true);
        }
        new.then_some(on)
    }

    /// What the app is told of its pipe.
    pub fn news(changed: bool) -> Value {
        if changed { json!({"on": ON.load(Relaxed), "pipe": place::path()}) } else { Value::Null }
    }
}

pub(crate) use channel::news;

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    Some(match v["fn"].as_str().unwrap_or("") {
        "control" => answer(v),
        "controlDone" => {
            if let Some(done) = v["id"].as_u64().and_then(|id| lock(&ASKED).remove(&id)) {
                let _ = done.send(v.clone());
            }
            json!({})
        }
        _ => return None,
    })
}
