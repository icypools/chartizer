//! AI control (MCP): serves the core's command layer (`chartizer_ffi::control`) to the `chartizer-mcp` bridge over a
//! Unix socket, only while Settings > "Allow AI Control (MCP)" is on (off by default; saved as "aiControl" in
//! prefs.json). The socket (mode 0600, in a 0700 folder) is `$XDG_RUNTIME_DIR/chartizer/control.sock`, else
//! `<config dir>/chartizer/control.sock`; `CHARTIZER_SOCKET` overrides it. Commands that touch the chart run on the GTK
//! main thread; network reads run on the connection's thread. Each change an agent makes shows a toast with Undo.
//! Debug hook: CHARTIZER_MCP=1 turns the server on at start without saving the setting (CI).

use crate::{config_dir, env, Shared, Ui};
use adw::prelude::*;
use chartizer_core::layouts::{GridPreset, GridSync, LayoutFile};
use chartizer_core::watchlist::WatchlistFile;
use chartizer_ffi::control;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

thread_local! {
    /// The window's state, for requests handed to the main thread.
    static CTX: RefCell<Option<(Shared, Rc<Ui>)>> = const { RefCell::new(None) };
    /// The Settings dialog while it is open (open_settings closes it).
    static SETTINGS: RefCell<Option<glib::WeakRef<adw::PreferencesDialog>>> = const { RefCell::new(None) };
}

struct Server {
    path: PathBuf,
    running: Arc<AtomicBool>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

const PREF_KEY: &str = "aiControl";

fn prefs_path() -> PathBuf {
    config_dir().join("prefs.json")
}

/// The saved switch (off unless the person turned it on).
pub fn saved() -> bool {
    crate::user_read(prefs_path()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v[PREF_KEY].as_bool()).unwrap_or(false)
}

fn save(on: bool) {
    let mut v: Value = crate::user_read(prefs_path()).and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    v[PREF_KEY] = json!(on);
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(prefs_path(), serde_json::to_string_pretty(&v).unwrap_or_default());
}

pub fn running() -> bool {
    SERVER.lock().map(|s| s.is_some()).unwrap_or(false)
}

/// At start: remembers the window for requests and starts the server when the setting (or CHARTIZER_MCP) is on.
pub fn init(state: &Shared, ui: &Rc<Ui>) {
    set_ctx(state, ui);
    if saved() || env("CHARTIZER_MCP").is_some() {
        start();
    }
}

/// The window AI control acts on (the one in front: crate::windows).
pub fn set_ctx(state: &Shared, ui: &Rc<Ui>) {
    CTX.with(|c| *c.borrow_mut() = Some((state.clone(), ui.clone())));
    PAINTABLE.with(|p| *p.borrow_mut() = Some(gtk::WidgetPaintable::new(Some(&ui.window))));
}

/// The Settings switch: saves it and starts or stops the server.
pub fn set_enabled(on: bool) {
    save(on);
    if on {
        start();
    } else {
        stop();
    }
}

/// The settings group with the switch, for the Settings window.
pub fn settings_group() -> adw::PreferencesGroup {
    let words = chartizer_core::settings_ui::ai_words("linux");
    let group = adw::PreferencesGroup::builder()
        .description(crate::esc(words["footer"].as_str().unwrap_or("")))
        .build();
    let row = adw::SwitchRow::builder().use_markup(false).title(words["on"].as_str().unwrap_or("")).active(running()).build();
    row.connect_active_notify(|r| set_enabled(r.is_active()));
    group.add(&row);
    group
}

fn start() {
    let Ok(mut guard) = SERVER.lock() else { return };
    if guard.is_some() {
        return;
    }
    let path = control::socket_path();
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
    control::clear_undo();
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
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(req) if req["command"].is_string() => dispatch(req),
            _ => json!({"ok": false, "error": crate::w("badRequest")}),
        };
        let out = if answer["ok"] == true { json!({"ok": true, "result": answer["result"]}) } else { json!({"ok": false, "error": answer["error"]}) };
        if writeln!(w, "{out}").is_err() {
            break;
        }
    }
}

enum Step {
    Done(Value),
    /// A data command with the chart's defaults filled in: run here, off the main thread.
    Offload(Value),
}

fn dispatch(req: Value) -> Value {
    let (tx, rx) = std::sync::mpsc::channel::<Step>();
    glib::MainContext::default().invoke(move || {
        // Taken out first: a command may change the window in front (new_window, select_tab).
        let ctx = CTX.with(|c| c.borrow().clone());
        let step = ctx.map(|(state, ui)| handle(&state, &ui, &req));
        let _ = tx.send(step.unwrap_or_else(|| Step::Done(json!({"ok": false, "error": crate::w("appNotReady")}))));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(Step::Done(v)) => v,
        Ok(Step::Offload(q)) => {
            let r = control::run(None, &q);
            if r["mutates"] == true {
                glib::MainContext::default().invoke(|| CORE_STEPS.with(|c| c.set(c.get() + 1)));
            }
            // disconnect_broker: the core forgot the sign-in; the secure-store item goes here.
            if let Some(id) = r["changes"]["deleteCredential"]["account"].as_str().and_then(|a| a.strip_prefix("broker.")) {
                crate::sources::store_delete(id);
            }
            // What a data command changed (saved strategies, the options panel, settings files) is applied on the
            // main thread, with the notice when it changed something.
            let has_changes = r["changes"].as_object().is_some_and(|c| c.keys().any(|k| k != "deleteCredential"));
            if has_changes || r["mutates"] == true {
                let (changes, mutates, name) = (r["changes"].clone(), r["mutates"] == true, q["command"].as_str().unwrap_or("").to_string());
                glib::MainContext::default().invoke(move || {
                    if let Some((state, ui)) = CTX.with(|c| c.borrow().clone()) {
                        apply(&state, &ui, &changes);
                        crate::undo::rebase(&state);
                        if mutates {
                            show_toast(&state, &ui, &name);
                        }
                    }
                });
            }
            r
        }
        Err(_) => json!({"ok": false, "error": crate::w("timedOut")}),
    }
}

/// What the core needs from the shell: the files it edits and the chart's defaults.
pub(crate) fn state_json(state: &Shared) -> Value {
    let st = state.borrow();
    json!({
        "watchlists": st.lists.to_json(),
        "layouts": st.grid.layouts.to_json().to_string(),
        "portfolios": crate::portfolios::read(),
        "strategies": crate::user_read(config_dir().join("strategies.json")).unwrap_or_default(),
        "demo": env("CHARTIZER_DEMO").is_some(),
        "symbol": st.s.symbol,
        "interval": st.s.interval.name(),
        // Where prefs.json and the other files live (sync tools), and the window's grid (grid tools).
        "localDir": config_dir().display().to_string(),
        "grid": {"preset": st.grid.preset.to_json(), "sync": st.grid.sync.to_json(), "active": st.grid.active, "cells": st.grid.preset.count()},
    })
}

/// An agent's window or grid change, for its undo: the core's undo stack holds the chart's state, this one what the
/// shell keeps (each window's grid, the windows themselves). `depth`: the core's undo depth just after the change (it
/// is the latest step while the depth is still that); `core`: the change also pushed a core step, undone with it.
enum WindowStep {
    Grid { window: usize, grid: Value },
    Opened { window: usize },
    Closed { grid: Value },
    /// The zoom or price scale of a chart other than the active one (`run_on_cell`), as the core snapshots it.
    Cell { window: usize, cell: usize, before: Value },
}

thread_local! {
    /// (core depth after, also a core step, command number, what to put back).
    static WINDOW_UNDO: RefCell<Vec<(usize, bool, u64, WindowStep)>> = const { RefCell::new(Vec::new()) };
    static COMMAND_NO: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The agent's chart steps on the core's undo stack (up on a change, down on its undo): a window step is the
    /// latest while this is what it was just after it.
    static CORE_STEPS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn core_steps() -> usize {
    CORE_STEPS.with(|c| c.get().max(0) as usize)
}

/// What an agent's command did to the core's undo stack.
fn count_core(r: &Value, undo: bool) {
    if undo && r["ok"] == true {
        CORE_STEPS.with(|c| c.set(c.get() - 1));
    } else if !undo && r["mutates"] == true {
        CORE_STEPS.with(|c| c.set(c.get() + 1));
    }
}

/// Every window's grid, by window key.
fn grids() -> Vec<(usize, Value)> {
    crate::windows::all().iter().map(|(s, _)| (crate::windows::key(s), crate::grid::snapshot(&s.borrow()))).collect()
}

/// After an agent's command: what it changed in the windows and grids, as one undo step.
fn note_window_step(before: &[(usize, Value)], depth0: usize, name: &str, target: usize) {
    // Opening or closing a window or tab is that step alone (the grids around it may move a little meanwhile).
    let opens_or_closes = matches!(name, "new_window" | "new_tab" | "close_window" | "close_tab");
    let after = grids();
    let depth = core_steps();
    let core = depth > depth0;
    let mut steps = vec![];
    for (k, g) in before {
        match after.iter().find(|(k2, _)| k2 == k) {
            None => steps.push(WindowStep::Closed { grid: g.clone() }),
            Some((_, g2)) if g2 != g && !opens_or_closes && *k == target => steps.push(WindowStep::Grid { window: *k, grid: g.clone() }),
            _ => {}
        }
    }
    for (k, _) in &after {
        if !before.iter().any(|(k0, _)| k0 == k) {
            steps.push(WindowStep::Opened { window: *k });
        }
    }
    let no = COMMAND_NO.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    WINDOW_UNDO.with(|u| {
        let mut u = u.borrow_mut();
        for s in steps {
            u.push((depth, core, no, s));
        }
        if u.len() > 50 {
            u.remove(0);
        }
    });
}

/// The agent's undo (the undo tool and the toast's Undo): its latest window or grid change, else the core's.
fn agent_undo(state: &Shared, ui: &Rc<Ui>, q: Value) -> Value {
    let depth = core_steps();
    let step = WINDOW_UNDO.with(|u| {
        let mut u = u.borrow_mut();
        if u.last().is_some_and(|(d, _, _, _)| *d == depth) {
            u.pop()
        } else {
            None
        }
    });
    eprintln!("agent undo: {}", match &step { Some((_, _, _, WindowStep::Grid { .. })) => "grid", Some((_, _, _, WindowStep::Opened { .. })) => "opened", Some((_, _, _, WindowStep::Closed { .. })) => "closed", Some((_, _, _, WindowStep::Cell { .. })) => "cell", None => "chart" });
    let Some((_, core, no, step)) = step else {
        let r = run_session(state, ui, q, false);
        count_core(&r, true);
        return r;
    };
    let find = |k: usize| crate::windows::all().into_iter().find(|(s, _)| crate::windows::key(s) == k);
    match step {
        WindowStep::Grid { window, grid } => {
            if let Some((s, u)) = find(window) {
                crate::grid::apply_snapshot(&s, &u, &grid, false);
                crate::grid::save_window(&s);
            }
        }
        WindowStep::Opened { window } => {
            if let Some((_, u)) = find(window) {
                crate::windows::close(&u);
            }
        }
        WindowStep::Cell { window, cell, before } => {
            if let Some((s, u)) = find(window) {
                if let Some(c) = s.borrow_mut().grid.cells.get_mut(cell) {
                    control::restore(c, &before);
                }
                u.area.queue_draw();
            }
        }
        WindowStep::Closed { grid } => {
            let (s, u) = crate::windows::open(state);
            crate::grid::apply_snapshot(&s, &u, &grid, false);
            u.window.present();
            // The window the agent works in stays the one in front for AI control.
            crate::windows::focus_now(state, ui);
        }
    }
    // More of the same step (one command can change several windows).
    let more = WINDOW_UNDO.with(|u| u.borrow().last().is_some_and(|(d, _, n, _)| *d == depth && *n == no));
    if more {
        return agent_undo(state, ui, q);
    }
    if core {
        let r = run_session(state, ui, q, false);
        count_core(&r, true);
        return r;
    }
    json!({"ok": true, "result": {"undone": true, "remaining": control::undo_depth() + WINDOW_UNDO.with(|u| u.borrow().len())}, "mutates": false, "changes": {}})
}

fn handle(state: &Shared, ui: &Rc<Ui>, req: &Value) -> Step {
    let name = req["command"].as_str().unwrap_or("");
    if name == "undo" {
        return Step::Done(agent_undo(state, ui, req.clone()));
    }
    let info = control::info(name);
    // Window and grid commands (the shell's own, and the chart commands that change a grid or load a layout) are
    // undone here; the chart's own changes are the core's steps.
    let window_cmd = info["kind"] == "shell" || matches!(name, "set_grid" | "set_chart_sync" | "load_layout");
    if info["mutates"] == true && window_cmd {
        let (before, depth0) = (grids(), core_steps());
        let step = handle_one(state, ui, req, name, &info);
        let target = req["args"]["window"].as_i64().and_then(|n| crate::windows::get(n.max(0) as usize)).map(|(s, _)| crate::windows::key(&s)).unwrap_or_else(|| crate::windows::key(state));
        note_window_step(&before, depth0, name, target);
        return step;
    }
    handle_one(state, ui, req, name, &info)
}

fn handle_one(state: &Shared, ui: &Rc<Ui>, req: &Value, name: &str, info: &Value) -> Step {
    let mut q = req.clone();
    match info["kind"].as_str().unwrap_or("") {
        "data" => {
            q["state"] = state_json(state);
            Step::Offload(q)
        }
        // The core checks the arguments (the Mac's rules); the shell answers.
        "shell" => Step::Done(match control::validate(name, &req["args"]) {
            Ok(args) => shell(state, ui, name, &args),
            Err(e) => json!({"ok": false, "error": e}),
        }),
        "session" if cell_command(state, name, &req["args"]).is_some() => Step::Done(run_on_cell(state, ui, q, name)),
        // A chart or grid command for another window (`window`) runs on that window's chart.
        "session" => match req["args"]["window"].as_i64() {
            Some(n) => match crate::windows::get(n.max(0) as usize) {
                Some((s, u)) => {
                    let r = run_session(&s, &u, q, true);
                    count_core(&r, false);
                    Step::Done(r)
                }
                None => Step::Done(json!({"ok": false, "error": chartizer_core::words::counted("noWindowN", n, crate::windows::all().len())})),
            },
            None => {
                let r = run_session(state, ui, q, true);
                count_core(&r, false);
                Step::Done(r)
            }
        },
        _ => Step::Done(control::run(None, req)),
    }
}

/// Runs a chart command on the main thread and applies what it changed.
pub(crate) fn run_session(state: &Shared, ui: &Rc<Ui>, mut q: Value, toast: bool) -> Value {
    // An undo or redo of another chart of the grid: that one is shown, and puts it back.
    if let Some(redo) = match q["command"].as_str() { Some("undo_edit") => Some(false), Some("redo_edit") => Some(true), _ => None } {
        let of = control::run(None, &json!({"command": "edit_peek", "args": {"redo": redo}}));
        if let Some(i) = of["result"]["cell"].as_u64() {
            crate::grid::activate(state, ui, i as usize);
        }
    }
    q["state"] = state_json(state);
    if q["command"] == "save_layout" {
        q["state"]["grid"]["snapshot"] = crate::grid::for_layout(&state.borrow());
    }
    let r = {
        let mut st = state.borrow_mut();
        control::run(Some(&mut st.s), &q)
    };
    apply(state, ui, &r["changes"]);
    // The history already holds this change (or put it back): the next change of the person's starts from here.
    crate::undo::rebase(state);
    if toast && r["mutates"] == true {
        show_toast(state, ui, q["command"].as_str().unwrap_or(""));
    }
    r
}

/// One of the core's tools run for a menu item of the person's (not an agent's): applied and saved the same way,
/// an undo step of their own (`shellUndo` keeps it out of the agent's history).
pub(crate) fn run_own(state: &Shared, ui: &Rc<Ui>, mut q: Value) -> Value {
    q["state"] = state_json(state);
    q["state"]["shellUndo"] = json!(true);
    let r = {
        let mut st = state.borrow_mut();
        control::run(Some(&mut st.s), &q)
    };
    apply(state, ui, &r["changes"]);
    crate::undo::changed();
    r
}

/// The chart (0-based) a zoom or price-scale command names with `chart`, when it is in the grid and isn't the active
/// one (the active one is the window's session: `run_session`; a number outside the grid is the core's error).
fn cell_command(state: &Shared, name: &str, args: &Value) -> Option<usize> {
    if !matches!(name, "get_zoom" | "set_zoom" | "get_price_scale" | "set_price_scale") {
        return None;
    }
    let k = (args["chart"].as_f64()? as usize).checked_sub(1)?;
    let st = state.borrow();
    (k != st.grid.active && k < st.grid.cells.len().min(st.grid.preset.count())).then_some(k)
}

/// A zoom or price-scale command on a chart of the grid other than the active one: it runs on that chart's own
/// session, and its change is a step of the agent's undo here (the core's undo stack is the active chart's).
fn run_on_cell(state: &Shared, ui: &Rc<Ui>, mut q: Value, name: &str) -> Value {
    let Some(k) = cell_command(state, name, &q["args"]) else { return json!({"ok": false, "error": crate::w("noSuchChart")}) };
    q["state"] = state_json(state);
    q["state"]["grid"]["active"] = json!(k);
    q["state"]["shellUndo"] = json!(true);
    q["state"]["withSnapshot"] = json!(true);
    let mut r = control::run(state.borrow_mut().grid.cells.get_mut(k), &q);
    let before = r["before"].take();
    if let Some(o) = r.as_object_mut() {
        o.remove("before");
        o.remove("snapshot");
    }
    if r["mutates"] == true {
        let no = COMMAND_NO.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        WINDOW_UNDO.with(|u| u.borrow_mut().push((core_steps(), false, no, WindowStep::Cell { window: crate::windows::key(state), cell: k, before })));
        ui.area.queue_draw();
        show_toast(state, ui, name);
    }
    r
}

fn show_toast(state: &Shared, ui: &Rc<Ui>, name: &str) {
    let t = adw::Toast::builder().title(chartizer_core::words::named("changedByAgent", &name.replace('_', " "))).use_markup(false).button_label(crate::w("undo")).timeout(6).build();
    let (state, ui2) = (state.clone(), ui.clone());
    t.connect_button_clicked(move |_| {
        agent_undo(&state, &ui2, json!({"command": "undo"}));
    });
    ui.toast.add_toast(t);
}

fn apply(state: &Shared, ui: &Rc<Ui>, ch: &Value) {
    if let Some(text) = ch["watchlists"].as_str() {
        if let Some(f) = WatchlistFile::parse(text) {
            state.borrow_mut().lists = f;
            crate::save_lists(&state.borrow().lists);
            crate::windows::lists_changed(state);
            crate::fill_list(state, ui);
            crate::lists::rebuild_menu(state, ui);
            crate::refresh_quotes(state, ui);
        }
    }
    if let Some(text) = ch["layouts"].as_str() {
        let f = LayoutFile::parse(text);
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(config_dir().join("layouts.json"), serde_json::to_string_pretty(&f.to_json()).unwrap_or_default());
        state.borrow_mut().grid.layouts = f;
        crate::windows::layouts_changed(state);
    }
    if let Some(text) = ch["portfolios"].as_str() {
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(config_dir().join("portfolios.json"), text);
        chartizer_ffi::call(&json!({"fn": "setPortfolios", "file": text}));
    }
    if let Some(text) = ch["strategies"].as_str() {
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(config_dir().join("strategies.json"), text);
    }
    if let Some(text) = ch["themes"].as_str() {
        // The core holds the custom themes already; themes.json keeps them.
        let _ = std::fs::create_dir_all(config_dir());
        crate::user_write(config_dir().join("themes.json"), text);
    }
    // A prefs.json edit by a command (collapse_section and the others the core writes itself).
    if let Some(on) = ch["toolRailCollapsed"].as_bool() {
        crate::draw_tools::set_folded(on);
    }
    if let Some(on) = ch["legendFolded"].as_bool() {
        crate::legend::set_folded(on);
    }
    if ch["prefsFile"].is_string() {
        // update_indicator's save_as_default / reset write the saved indicator defaults there.
        crate::prefs::load_study_defaults(state);
        crate::fill_list(state, ui);
    }
    if ch["prefs"] == true || ch["themes"].is_string() {
        let p = state.borrow().s.prefs.to_json();
        crate::prefs::apply_all(state, &p);
        crate::prefs::save(state);
        crate::prefs::apply_appearance(state);
        let dark = adw::StyleManager::default().is_dark();
        {
            let mut st = state.borrow_mut();
            let st = &mut *st;
            st.s.set_dark(dark);
            for c in &mut st.grid.cells {
                c.set_dark(dark);
            }
        }
        // Futures names, the flash switch, timeframe stars, ETH.
        crate::prefs::refresh_dependents(state, ui);
    }
    let g = &ch["grid"];
    if let Some(p) = GridPreset::from_json(&g["preset"]) {
        crate::grid::set_preset(state, ui, p);
    }
    if let Some(i) = g["select"].as_u64() {
        crate::grid::activate(state, ui, i as usize);
        crate::grid::save_window(state);
    }
    if g["sync"].is_object() {
        state.borrow_mut().grid.sync = GridSync::from_json(&g["sync"]);
        crate::grid::follow(state, ui);
        crate::grid::save_window(state);
    }
    let sync = &ch["sync"];
    if sync["enabled"] == true {
        crate::sync::run(state, ui);
    }
    if let Some(files) = sync["reload"].as_array() {
        let names: Vec<String> = files.iter().filter_map(|f| f.as_str().map(String::from)).collect();
        crate::sync::reload(state, ui, &names);
    }
    if ch["applyLayout"].is_object() {
        crate::grid::apply_layout(state, ui, &ch["applyLayout"]);
    }
    // The options builder's commands show the Options window, as on the Mac.
    if ch["panel"] == "options" {
        crate::options::show_builder(ui);
    }
    if ch["chart"] == true {
        crate::settings::save(state);
        // set_zoom (and undo of it): remembered like a zoom by hand.
        crate::zoom::save_now(state);
        crate::grid::sync_ui(state, ui);
    }
    if ch["reload"] == true && !ch["applyLayout"].is_object() {
        crate::load(state, ui);
    } else if ch["extras"] == true {
        // A volume profile or net volume was added or changed (a reload fetches them after the bars anyway).
        crate::load::active(state, ui, "extras");
    }
}

/// The window's grid in the Mac's shape (gridInfo): one window here.
fn window_info(state: &Shared) -> Value {
    let iv = crate::grid::interval_state(&state.borrow());
    let st = state.borrow();
    let g = &st.grid;
    let own: Vec<u64> = iv["own"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    let charts: Vec<Value> = (0..g.preset.count())
        .map(|k| {
            let c = if k == g.active { &st.s } else { g.cells.get(k).unwrap_or(&st.s) };
            json!({"chart": k + 1, "symbol": c.symbol, "timeframe": c.interval.name(), "own_timeframe": own.contains(&(k as u64)),
                   "chart_type": c.chart.style.kind.name(), "indicators": c.studies.iter().map(|r| r.study.kind.short()).collect::<Vec<_>>()})
        })
        .collect();
    let p = g.preset.to_json();
    json!({"window": crate::windows::number(state), "layout": g.preset.name(), "rows_or_columns": p["groups"], "columns": p["columns"], "active_chart": g.active + 1,
           "shared_timeframe": iv["shared"], "charts": charts,
           "sync": {"symbol": g.sync.symbol, "timeframe": g.sync.interval, "crosshair": g.sync.crosshair, "time": g.sync.time},
           "watchlist_shown": g.show_watchlist})
}

fn ok(v: Value) -> Value {
    json!({"ok": true, "result": v})
}

fn err(e: impl Into<String>) -> Value {
    json!({"ok": false, "error": e.into()})
}

/// Reloads the charts whose timeframe or symbol changed (the active one through `load`) and saves the grid.
fn reload_cells(state: &Shared, ui: &Rc<Ui>, cells: &[usize]) {
    let a = state.borrow().grid.active;
    for &i in cells {
        if i == a {
            crate::settings::save(state);
            crate::grid::sync_ui(state, ui);
            crate::load(state, ui);
        } else {
            crate::grid::load_cell(state, ui, i);
        }
    }
    crate::grid::save_window(state);
}

/// A chart number of the window (validated as ≥ 1 by the core), 0-based.
fn chart_index(state: &Shared, args: &Value) -> Result<usize, String> {
    let n = state.borrow().grid.preset.count();
    let k = args["chart"].as_i64().unwrap_or(1);
    if k as usize > n {
        return Err(chartizer_core::words::counted("noChartN", k, n));
    }
    Ok(k as usize - 1)
}

/// Commands the shell runs itself (the core checked their arguments: `control::validate`). Several windows
/// (crate::windows), numbered in the order they opened, and no window tabs: list_tabs shows each window as its own
/// group, select_tab brings one to the front, new_tab isn't available (`control::SHELL_SUPPORT`). Without `window`,
/// a command acts on the window in front.
fn shell(front: &Shared, front_ui: &Rc<Ui>, name: &str, args: &Value) -> Value {
    if !control::shell_supports(name, "linux") {
        return err(control::unavailable(name, "Linux"));
    }
    let all = crate::windows::all();
    let (state, ui) = match args["window"].as_i64() {
        None => (front.clone(), front_ui.clone()),
        Some(n) => match crate::windows::get(n.max(0) as usize) {
            Some(w) => w,
            None => return err(chartizer_core::words::counted("noWindowN", n, all.len())),
        },
    };
    let (state, ui) = (&state, &ui);
    match name {
        "list_windows" => return ok(json!(all.iter().map(|(s, _)| window_info(s)).collect::<Vec<_>>())),
        "list_tabs" => {
            // One group per window: its tabs in tab-bar order, and the one it shows.
            let mut groups: Vec<Value> = vec![];
            let mut seen: Vec<adw::TabView> = vec![];
            for (_, u) in &all {
                if seen.contains(&u.tabs) {
                    continue;
                }
                seen.push(u.tabs.clone());
                let mates = crate::windows::tabs_of(u);
                let tabs: Vec<Value> = mates
                    .iter()
                    .map(|(s, m)| json!({"window": crate::windows::number(s), "title": m.page().title().to_string(), "key": m.window.is_active() && crate::windows::is_shown(m)}))
                    .collect();
                let showing = mates.iter().find(|(_, m)| crate::windows::is_shown(m)).map(|(s, _)| crate::windows::number(s));
                groups.push(json!({"tabs": tabs, "showing": showing}));
            }
            return ok(json!(groups));
        }
        "new_window" => {
            let (_, u2) = crate::windows::open(front);
            u2.window.present();
            return ok(json!({"window": crate::windows::all().len()}));
        }
        "new_tab" => {
            let (s2, u2) = crate::windows::open_tab(state, ui);
            if let Some(sym) = args["symbol"].as_str().filter(|s| !s.is_empty()) {
                s2.borrow_mut().s.symbol = sym.to_uppercase();
                crate::load(&s2, &u2);
            }
            crate::windows::focus_now(&s2, &u2);
            return ok(json!({"window": crate::windows::number(&s2)}));
        }
        "select_tab" => {
            crate::windows::select(ui);
            crate::windows::focus_now(state, ui);
            return ok(json!({"window": crate::windows::number(state)}));
        }
        // close_window / close_tab: window 1 is refused by the core ("The main window stays open").
        "close_window" | "close_tab" => {
            crate::windows::close(ui);
            return ok(json!({"closed": args["window"], "windows": crate::windows::all().len()}));
        }
        _ => {}
    }
    let changed = |r: Result<Vec<usize>, String>| match r {
        Ok(cells) => {
            reload_cells(state, ui, &cells);
            ok(window_info(state))
        }
        Err(e) => err(e),
    };
    match name {
        "show_watchlist" => {
            let shown = args["shown"].as_bool().unwrap_or(true);
            state.borrow_mut().grid.show_watchlist = shown;
            ui.split.set_show_sidebar(shown);
            crate::grid::save_window(state);
            ok(window_info(state))
        }
        "set_pane_symbol" => {
            let k = match chart_index(state, args) {
                Ok(k) => k,
                Err(e) => return err(e),
            };
            let sym = args["symbol"].as_str().unwrap_or("").to_string();
            {
                let mut st = state.borrow_mut();
                let st = &mut *st;
                if k == st.grid.active {
                    st.s.symbol = sym;
                } else {
                    st.grid.cells[k].symbol = sym;
                }
            }
            reload_cells(state, ui, &[k]);
            crate::refresh_quotes(state, ui);
            ok(window_info(state))
        }
        "set_pane_interval" => match chart_index(state, args) {
            Ok(k) => changed(crate::grid::try_plan_intervals(state, json!({"op": "set", "cell": k, "interval": args["timeframe"]}))),
            Err(e) => err(e),
        },
        "clear_pane_interval" => {
            let cell = if args["chart"].is_null() {
                Value::Null
            } else {
                match chart_index(state, args) {
                    Ok(k) => json!(k),
                    Err(e) => return err(e),
                }
            };
            changed(crate::grid::try_plan_intervals(state, json!({"op": "clear", "cell": cell})))
        }
        "set_shared_timeframe" => changed(crate::grid::try_plan_intervals(state, json!({"op": "shared", "interval": args["timeframe"]}))),
        "show_event_card" => {
            EVENT_CARD.with(|c| {
                if let Some(p) = c.borrow_mut().take().and_then(|w| w.upgrade()) {
                    p.popdown();
                }
            });
            if args["hide"] == true {
                return ok(json!("closed"));
            }
            let spots = state.borrow_mut().s.command(&json!({"cmd": "eventSpots"}));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let pick = control::event_card(&spots, args, now);
            if pick["spot"].is_object() {
                // The bubble's place in the area: the active chart's frame plus its place in that chart.
                let (fx, fy) = {
                    let st = state.borrow();
                    st.grid.frames.get(st.grid.active).filter(|_| st.grid.frames.len() > 1).map(|f| (f.0, f.1)).unwrap_or((0.0, 0.0))
                };
                let sp = &pick["spot"];
                let symbol = state.borrow().s.symbol.clone();
                let pop = crate::events::card(ui, &symbol, sp, fx + sp["x"].as_f64().unwrap_or(0.0), fy + sp["y"].as_f64().unwrap_or(0.0));
                EVENT_CARD.with(|c| *c.borrow_mut() = Some(pop.downgrade()));
            }
            // None meant: the core says why and which bubbles are in view.
            match pick["missing"].as_str() {
                Some(why) => err(why),
                None => ok(pick["shown"].clone()),
            }
        }
        "open_settings" => {
            let open = SETTINGS.with(|s| s.borrow().as_ref().and_then(|w| w.upgrade()));
            if args["close"] == true {
                if let Some(d) = open {
                    d.close();
                }
                return ok(json!({"closed": true}));
            }
            let d = open.unwrap_or_else(|| {
                let d = crate::prefs::open_dialog(state, ui);
                SETTINGS.with(|s| *s.borrow_mut() = Some(d.downgrade()));
                d
            });
            let section = args["section"].as_str();
            if let Some(page) = section.map(|s| match s {
                "data" => "data-sources",
                "appearance" | "chart" | "sync" | "ai" => s,
                _ => "general",
            }) {
                d.set_visible_page_name(page);
            }
            ok(json!({"section": section.unwrap_or("general"), "sections": control::SECTIONS}))
        }
        "screenshot" => match window_png(ui) {
            Some(png) => ok(json!({"image_png_base64": base64(&png)})),
            None => err(crate::w("noWindowToCapture")),
        },
        "open_panel" => {
            let panel = args["panel"].as_str().unwrap_or("");
            // A symbol: the chart shows it first (the panel opens for it).
            if let Some(sym) = args["symbol"].as_str().map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty() && panel != "none") {
                if state.borrow().s.symbol != sym {
                    state.borrow_mut().s.symbol = sym;
                    let a = state.borrow().grid.active;
                    reload_cells(state, ui, &[a]);
                }
            }
            match panel {
                "financials" => crate::financials::open_on(state, ui, args["tab"].as_str().map(str::to_lowercase)),
                "curve" | "options" | "portfolio" => {
                    let action = if panel == "portfolio" { "portfolios" } else { panel };
                    let _ = WidgetExt::activate_action(&ui.split, &format!("win.{action}"), None);
                }
                "screener" => crate::screener::open_on(state, ui, args["query"].as_str().map(String::from)),
                "settings" => {
                    return shell(state, ui, "open_settings", &json!({}));
                }
                "search" => {
                    crate::toolbar::search(ui, None);
                    if let Some(q) = args["query"].as_str() {
                        ui.search.set_text(&q.to_uppercase());
                        ui.search.set_position(-1);
                    }
                }
                "none" => {
                    // Every panel dialog over this window (financials, curve, options, portfolios, screener) and Settings.
                    // A closing dialog stays the visible one until its animation ends: stop at one already closed.
                    let mut closed: Vec<adw::Dialog> = Vec::new();
                    while let Some(d) = ui.window.visible_dialog().filter(|d| !closed.contains(d)) {
                        d.force_close();
                        closed.push(d);
                    }
                }
                p => return err(chartizer_core::words::named("noPanel", p)),
            }
            ok(json!({"opened": panel}))
        }
        _ => err(control::unavailable(name, "Linux")),
    }
}

thread_local! {
    /// The event card show_event_card opened (closed by the next one, or by hide).
    static EVENT_CARD: RefCell<Option<glib::WeakRef<gtk::Popover>>> = const { RefCell::new(None) };
}

thread_local! {
    /// Made once and kept: a WidgetPaintable only has content after the window has drawn a frame while it watched.
    static PAINTABLE: std::cell::RefCell<Option<gtk::WidgetPaintable>> = const { std::cell::RefCell::new(None) };
}

fn window_png(ui: &Ui) -> Option<Vec<u8>> {
    let w = &ui.window;
    let (width, height) = (w.width() as f64, w.height() as f64);
    let paintable = PAINTABLE.with(|p| p.borrow_mut().get_or_insert_with(|| gtk::WidgetPaintable::new(Some(w))).clone());
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, width, height);
    let node = snap.to_node()?;
    let tex = w.renderer()?.render_texture(&node, None);
    Some(tex.save_to_png_bytes().to_vec())
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
    }
}
