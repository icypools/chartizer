//! AI control (MCP): serves the core's commands (chartizer-ffi agent.rs `control`) to the `chartizer-mcp` bridge over a Unix
//! socket, only while Settings > "Allow AI Control (MCP)" is on (off by default). The socket (mode 0600, in a 0700 folder)
//! is `$XDG_RUNTIME_DIR/chartizer/control.sock`, else `<config dir>/chartizer/control.sock`; `CHARTIZER_SOCKET` overrides
//! it. The core does what a command says; this opens the panels and dialogs and takes the pictures.
//! Debug hook: CHARTIZER_MCP=1 turns the server on at start without saving the setting (CI).

use crate::widgets::text;
use crate::{app, env, windows, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct Server {
    path: PathBuf,
    running: Arc<AtomicBool>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

const PREF_KEY: &str = "aiControl";

/// At start: the server runs when the setting (or CHARTIZER_MCP) is on.
pub fn init() {
    if app::pref(PREF_KEY) == true || env("CHARTIZER_MCP").is_some() {
        start();
    }
}

/// The Settings switch: saved, then the server starts or stops.
pub fn set_enabled(on: bool) {
    app::set_prefs(json!({PREF_KEY: on}));
    if on { start() } else { stop() }
}

/// The settings group with the switch, for the Settings window.
pub fn settings_group() -> adw::PreferencesGroup {
    let words = chartizer_core::settings_ui::ai_words("linux");
    let group = adw::PreferencesGroup::builder().description(crate::esc(text(&words, "footer"))).build();
    let on = SERVER.lock().is_ok_and(|s| s.is_some());
    let row = adw::SwitchRow::builder().use_markup(false).title(text(&words, "on")).active(on).build();
    row.connect_active_notify(|r| set_enabled(r.is_active()));
    group.add(&row);
    group
}

fn start() {
    let Ok(mut guard) = SERVER.lock() else { return };
    if guard.is_some() {
        return;
    }
    let path = chartizer_ffi::control::socket_path();
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        eprintln!("AI control: can't create {}", dir.display());
        return;
    }
    // Our own folder is private to this user (an overridden path keeps its folder as it is).
    if env("CHARTIZER_SOCKET").is_none() {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("AI control: can't listen on {}: {e}", path.display());
            return;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let running = Arc::new(AtomicBool::new(true));
    *guard = Some(Server { path: path.clone(), running: running.clone() });
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if !running.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(s) = stream {
                let running = running.clone();
                std::thread::spawn(move || serve(s, running));
            }
        }
    });
}

fn stop() {
    let Some(srv) = SERVER.lock().ok().and_then(|mut g| g.take()) else { return };
    srv.running.store(false, Ordering::SeqCst);
    // Wake the accept loop so it sees the flag, then remove the socket.
    let _ = UnixStream::connect(&srv.path);
    let _ = std::fs::remove_file(&srv.path);
    // An agent's undo steps go with it.
    chartizer_ffi::call(&json!({"fn": "controlStopped"}));
}

/// One connection: a JSON line in, a JSON line out, until it closes.
fn serve(stream: UnixStream, running: Arc<AtomicBool>) {
    let Ok(reader) = stream.try_clone() else { return };
    let mut w = stream;
    for line in BufReader::new(reader).lines() {
        let Ok(line) = line else { break };
        if !running.load(Ordering::SeqCst) {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        if writeln!(w, "{}", answer(serde_json::from_str(&line).unwrap_or_default())).is_err() {
            break;
        }
    }
}

/// One command, on the connection's thread, then what it leaves to the app, on the main one.
fn answer(mut req: Value) -> Value {
    req["fn"] = json!("control");
    let mut r = chartizer_ffi::call(&req);
    let Some(left) = r.as_object_mut().and_then(|o| o.remove("app")) else { return r };
    let (tx, rx) = mpsc::channel();
    glib::MainContext::default().invoke(move || _ = glib::spawn_future_local(async move { tx.send(run(&left).await) }));
    let failed = |e: &str| json!({"ok": false, "error": e});
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(Ok(Value::Null)) => r,
        Ok(Ok(result)) => json!({"ok": true, "result": result}),
        Ok(Err(e)) => failed(e),
        Err(_) => failed(crate::w("timedOut")),
    }
}

thread_local! {
    /// The event card show_event_card opened.
    static EVENT_CARD: RefCell<glib::WeakRef<gtk::Popover>> = RefCell::default();
}

/// What a command leaves to the app (agent.rs `app`). Answers the result when it isn't the core's.
async fn run(left: &Value) -> Result<Value, &'static str> {
    // A window the command made is there once the core's news has been read.
    let id = text(left, "window");
    for _ in 0..40 {
        if windows::find(id).is_some() {
            break;
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    let ui = windows::find(id).or_else(windows::front).ok_or(crate::w("appNotReady"))?;
    ui.show_now();
    let args = &left["args"];
    let panel = text(args, "panel");
    match text(left, "command") {
        "show_event_card" => {
            if let Some(old) = EVENT_CARD.take().upgrade() {
                old.popdown();
            }
            if args["spot"].is_object() {
                EVENT_CARD.replace(crate::events::card(&ui, &args["spot"]).downgrade());
            }
        }
        "open_settings" if args["close"] == true => _ = crate::prefs::opened().map(|d| d.close()),
        "open_settings" => {
            let d = crate::prefs::open_dialog(&ui);
            if let Some(section) = args["section"].as_str() {
                d.set_visible_page_name(section);
            }
        }
        "screenshot" => {
            let png = crate::hooks::capture(&ui.window).await.map_err(|_| crate::w("noWindowToCapture"))?;
            return Ok(json!({"image_png_base64": glib::base64_encode(&png.save_to_png_bytes()).as_str()}));
        }
        "open_panel" => match panel {
            "search" => crate::toolbar::search(&ui, args["query"].as_str()),
            "settings" => crate::prefs::open(&ui),
            "financials" => crate::financials::open(&ui, args["tab"].as_str()),
            "screener" => crate::screener::open(&ui, args["query"].as_str()),
            "portfolio" => crate::portfolios::open(&ui),
            "none" => close_dialogs(&ui),
            _ => ui.actions.activate_action(panel, None),
        },
        // The options builder's commands show the Options window, as on the Mac; an open one follows what they changed.
        _ if left["open"] == true && ui.window.visible_dialog().is_none() => crate::options::open_builder(&ui),
        _ => {}
    }
    Ok(Value::Null)
}

/// Every panel over this window, and Settings. (A closing one stays the visible one until its animation ends.)
fn close_dialogs(ui: &Rc<Ui>) {
    let mut closed: Vec<adw::Dialog> = Vec::new();
    while let Some(d) = ui.window.visible_dialog().filter(|d| !closed.contains(d)) {
        d.force_close();
        closed.push(d);
    }
}
