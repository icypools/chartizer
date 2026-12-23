//! AI control and undo on the open windows (windows.rs): a command goes to the window and chart it is for, what it
//! changed is shown, loaded, saved and one step to undo, and only what needs a native window or dialog is left to the app.
//!
//! - `{"fn":"control","command","args"}` → {"ok","result" | "error","app"?}: one line of the control socket. `app` is what
//!   the app does then, before it answers: {"command","args","window"} (open_settings, open_panel, show_event_card with the
//!   bubble's "spot" or null to close it, screenshot, whose picture replaces "result") or {"panel": "options"}. Blocks.
//! - `{"fn":"undo","window","redo"?}` → {"window"} to bring to the front, or {"text"}: nothing to undo.
//! - `{"fn":"reset","window"}`: Settings' Reset to Defaults, once the person said yes (one step to undo). AI control is the
//!   app's to switch off.

use crate::charts::{hold, with};
use crate::control as c;
use crate::windows as w;
use chartizer_core::words::w as word;
use serde_json::{json, Map, Value};

fn fail(e: &str) -> Value {
    json!({"ok": false, "error": e})
}

fn ok(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

/// What the app does natively, with the text to answer when that worked.
fn app(name: &str, args: &Value, window: &str, result: Value) -> Value {
    json!({"ok": true, "result": result, "app": {"command": name, "args": args, "window": window}})
}

fn tell(name: &str) {
    w::notice(chartizer_core::words::agent_note(name));
}

fn control(v: &Value) -> Value {
    let Some(name) = v["command"].as_str() else { return fail(word("badRequest")) };
    let args = if v["args"].is_object() { v["args"].clone() } else { json!({}) };
    if name == "list" {
        return c::run(None, &json!({"command": "list"}));
    }
    let Some(window) = w::target(&args) else { return fail(word("appNotReady")) };
    w::note_all();
    let info = c::info(name);
    if name == "undo" {
        return undo(&window, &args);
    }
    let before = (info["windowStep"] == true).then(|| (w::snapshots(), c::undo_mark(), c::steps_left()));
    let r = match info["kind"].as_str().unwrap_or("") {
        "data" => data(&window, name, &args),
        "shell" => shell(&window, name, &args),
        "session" => match w::chart_state(&window).and_then(|(_, s)| c::other_chart(name, &args, s["grid"]["active"].as_u64()? as usize, s["grid"]["cells"].as_u64()? as usize)) {
            Some(k) => on_other_chart(&window, k, name, &args),
            None => on_chart(&window, name, &args, true),
        },
        _ => c::run(None, v),
    };
    if let Some((was, mark, left)) = before {
        c::note_windows(&was, &w::snapshots(), &window, mark);
        if info["kind"] == "shell" && c::steps_left() > left {
            tell(name);
        }
    }
    r
}

/// Reads from the network, which nothing waits for; what it changed is taken after.
fn data(window: &str, name: &str, args: &Value) -> Value {
    let state = w::chart_state(window).map(|s| s.1);
    let mut r = c::run(None, &json!({"command": name, "args": args, "state": state}));
    take(window, name, &mut r);
    if r["mutates"] == true {
        tell(name);
    }
    answer(r)
}

/// A command on the window's active chart. `told`: the person sees that an agent did it.
fn on_chart(window: &str, name: &str, args: &Value, told: bool) -> Value {
    let _held = hold();
    let info = c::info(name);
    // The step of another chart of the window: that one is shown, and puts it back.
    if let Some(redo) = info["peek"].as_bool() {
        let of = peek(window, redo);
        if of["desk"] == window && of["cell"].is_u64() {
            w::edit(window, &json!({"op": "activate", "cell": of["cell"]}));
        }
    }
    let Some((chart, mut state)) = w::chart_state(window) else { return fail(word("appNotReady")) };
    for part in chartizer_core::texts(&info["wants"]) {
        let x = match part.as_str() {
            "shell" => json!({"grid": w::info(window), "event_card": w::card(window), "windows": w::count_open()}),
            "window" => w::snapshots()[window].clone(),
            _ => w::capture(window),
        };
        state[part.as_str()] = x;
    }
    let shown = |s: &chartizer_core::session::Session| (s.symbol.clone(), s.interval);
    let was = with(chart, |s| shown(s));
    let Some(mut r) = with(chart, |s| c::run(Some(s), &json!({"command": name, "args": args, "state": state}))) else { return fail(word("noAnswer")) };
    if r["mutates"] == true || r["changes"].as_object().is_some_and(|c| !c.is_empty()) {
        w::touched(chart, with(chart, |s| shown(s)) != was, true);
        take(window, name, &mut r);
        w::loaded(chart);
        // The history has this change (or put it back): the person's next one starts from here.
        w::history(window, false);
        if told && r["mutates"] == true {
            tell(name);
        }
    }
    answer(r)
}

/// The zoom or price scale of a chart other than the active one; its step is a window's (window_steps.rs).
fn on_other_chart(window: &str, k: usize, name: &str, args: &Value) -> Value {
    let _held = hold();
    let (Some(chart), Some((_, mut state))) = (w::chart_at(window, k), w::chart_state(window)) else { return fail(word("appNotReady")) };
    state["grid"]["active"] = json!(k);
    (state["shellUndo"], state["withSnapshot"]) = (json!(true), json!(true));
    let Some(r) = with(chart, |s| c::run(Some(s), &json!({"command": name, "args": args, "state": state}))) else { return fail(word("noAnswer")) };
    if r["mutates"] == true {
        c::note_cell(window, k, &r["before"]);
        w::touched(chart, false, true);
        w::loaded(chart);
        tell(name);
    }
    answer(r)
}

fn shell(window: &str, name: &str, args: &Value) -> Value {
    let n = w::count_open();
    let symbol = w::chart_state(window).map(|s| s.1["symbol"].clone());
    let r = c::run(None, &json!({"command": name, "args": args, "state": {"windows": n, "symbol": symbol}}));
    if r["shell"] != true {
        return answer(r);
    }
    let args = &r["args"];
    // (Checked, so the window it names is there.)
    let window = &w::target(args).unwrap_or_else(|| window.to_string());
    match name {
        "list_windows" => ok(w::infos()),
        "list_tabs" => ok(w::tabs()),
        "new_window" | "new_tab" => {
            let v = w::open(&json!({"from": window, "tab": name == "new_tab", "symbol": args["symbol"], "dark": w::dark(window)}));
            ok(json!({"window": v["number"]}))
        }
        "select_tab" => {
            w::show_tab(window);
            ok(json!({"window": w::number(window)}))
        }
        "close_window" | "close_tab" if n < 2 => fail(word("lastWindow")),
        "close_window" | "close_tab" => {
            w::close(window);
            ok(json!({"windows": w::count_open()}))
        }
        _ if chartizer_core::window::COMMANDS.contains(&name) => {
            let r = w::edit(window, &json!({"op": "command", "name": name, "args": args}));
            r["error"].as_str().map(fail).unwrap_or_else(|| ok(r["result"].clone()))
        }
        "open_panel" => {
            // The chart shows the symbol first: the panel opens for it.
            if let (Some(s), Some((_, state))) = (args["symbol"].as_str(), w::chart_state(window)) {
                if state["symbol"] != s {
                    w::edit(window, &json!({"op": "symbol", "cell": state["grid"]["active"], "symbol": s}));
                }
            }
            app(name, args, window, args["panel"].clone())
        }
        "show_event_card" => {
            let pick = match w::chart_state(window) {
                _ if args["hide"] == true => json!({"shown": "closed"}),
                Some((chart, _)) => c::event_card(&with(chart, |s| s.command(&json!({"cmd": "eventSpots"}))).unwrap_or_default(), args, chartizer_core::unix_now()),
                None => Value::Null,
            };
            // None meant: why, and which bubbles are in view.
            if let Some(why) = pick["missing"].as_str() {
                return fail(why);
            }
            app(name, &json!({"spot": pick["spot"]}), window, pick["shown"].clone())
        }
        _ => app(name, args, window, Value::Null),
    }
}

/// Which window and chart the next step to undo (`redo`: to do again) is of.
fn peek(window: &str, redo: bool) -> Value {
    w::chart_state(window)
        .and_then(|(chart, state)| with(chart, |s| c::run(Some(s), &json!({"command": "edit_peek", "args": {"redo": redo}, "state": state}))))
        .map(|r| r["result"].clone())
        .unwrap_or_default()
}

/// What a command changed beside the chart it ran on: `changes` is left with what only the app can do.
fn take(window: &str, name: &str, r: &mut Value) {
    let mut left = Map::new();
    let ch = r["changes"].take();
    if ch["applyLayout"].is_object() {
        w::edit(window, &json!({"op": "layout", "layout": ch["applyLayout"]}));
    }
    // (An applied layout undone: the window and every chart as they were.)
    if ch["window"].is_object() {
        w::edit(window, &json!({"op": "restore", "snapshot": ch["window"]}));
    }
    crate::watch::keep(ch["hub"]["saves"].as_array().cloned().unwrap_or_default());
    if ch["panel"].is_string() || ch["options"] == true {
        left.insert("panel".into(), json!("options"));
        left.insert("open".into(), json!(ch["panel"] == "options"));
        w::tell(|n| _ = n.pages.insert(format!("options/{window}")));
    }
    if ch["files"].is_array() || ch["sync"].is_object() {
        w::streams();
        chartizer_data::stream::poke();
    }
    let _ = name;
    r["changes"] = Value::Object(left);
}

/// The answer as the socket gives it.
fn answer(r: Value) -> Value {
    let mut o = if r["ok"] == true { ok(r["result"].clone()) } else { fail(r["error"].as_str().unwrap_or(word("failed"))) };
    if r["changes"].as_object().is_some_and(|c| !c.is_empty()) {
        o["app"] = r["changes"].clone();
    }
    o
}

/// The agent's undo: its latest window or grid change first, else the chart's step.
fn undo(window: &str, args: &Value) -> Value {
    let _held = hold();
    let t = c::take_windows();
    for s in t["steps"].as_array().into_iter().flatten() {
        let id = s["id"].as_str().unwrap_or("");
        match s["kind"].as_str().unwrap_or("") {
            "close" if w::count_open() > 1 => _ = w::close(id),
            "reopen" => w::reopen(id, &s["grid"]),
            "cell" => {
                if let Some(chart) = s["cell"].as_u64().and_then(|k| w::chart_at(id, k as usize)) {
                    with(chart, |x| c::restore(x, &s["before"]));
                    w::touched(chart, false, true);
                    w::loaded(chart);
                }
            }
            "grid" => _ = w::edit(id, &json!({"op": "restore", "snapshot": s["grid"]})),
            _ => {}
        }
    }
    let mut r = if t["core"] == true { on_chart(window, "undo", args, false) } else { ok(json!({"undone": true})) };
    if r["result"].is_object() {
        r["result"]["remaining"] = json!(c::steps_left());
    }
    r
}

/// The person's own undo, in the window and on the chart the step is of.
fn step(window: &str, redo: bool) -> Value {
    let _held = hold();
    w::note_all();
    let of = peek(window, redo);
    let window = of["desk"].as_str().filter(|d| w::number(d) > 0).unwrap_or(window).to_string();
    let r = on_chart(&window, if redo { "redo_edit" } else { "undo_edit" }, &json!({}), false);
    if r["ok"] == true {
        return json!({"window": window});
    }
    json!({"text": word(if redo { "nothingToRedo" } else { "nothingToUndo" })})
}

fn reset(window: &str) -> Value {
    use chartizer_core::docs::{edit, Doc};
    let _held = hold();
    w::note_all();
    on_chart(window, "reset_settings", &json!({}), false);
    edit(Doc::Settings, |t| (Some(chartizer_core::sync::overlay(t, &json!({"zoom": {}, "watchlistWidth": null}))), ()));
    let r = w::edit(window, &json!({"op": "defaults"}));
    w::history(window, false);
    chartizer_data::stream::poke();
    r
}

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    Some(match v["fn"].as_str().unwrap_or("").trim_start_matches("swift.") {
        "control" => control(v),
        "undo" => step(v["window"].as_str().unwrap_or(""), v["redo"] == true),
        "reset" => reset(v["window"].as_str().unwrap_or("")),
        _ => return None,
    })
}
