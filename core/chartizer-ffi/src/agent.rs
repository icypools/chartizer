//! AI control and undo on the open windows (windows.rs): a command goes to the window and chart it is for, what it
//! changed is shown, loaded, saved and one step to undo, and only what needs a native window or dialog is left to the app.
//!
//! - `control` {"command","args"} → {"ok","result" | "error","app"?}: a line of the control channel (serve.rs), which has
//!   the app do what is left to it ("app") before it answers. Blocks.
//! - `{"fn":"reset","window"}`: Settings' Reset to Defaults, once the person said yes (one step to undo). AI control goes
//!   back to off with it.

use crate::charts::{hold, with};
use crate::control as c;
use crate::windows as w;
use chartizer_core::words::w as word;
use serde_json::{json, Value};

fn fail(e: &str) -> Value {
    json!({"ok": false, "error": e})
}

fn ok(result: Value) -> Value {
    json!({"ok": true, "result": result})
}

/// What the app does natively (serve.rs "asks"), with the text to answer when that worked.
fn app(mut ask: Value, window: &str, result: Value) -> Value {
    ask["window"] = json!(window);
    json!({"ok": true, "result": result, "app": ask})
}

fn tell(name: &str) {
    w::notice(chartizer_core::words::agent_note(name));
}

pub fn control(v: &Value) -> Value {
    let Some(name) = v["command"].as_str() else { return fail(word("badRequest")) };
    let args = if v["args"].is_object() { v["args"].clone() } else { json!({}) };
    if name == "list" {
        return c::run(None, &json!({"command": "list"}));
    }
    let Some(window) = w::target(&args) else { return fail(word("appNotReady")) };
    w::note_all();
    let info = c::info(name);
    if name == "watchlist_set_contract" && !crate::demo() {
        chartizer_data::contracts::know(args["symbol"].as_str().unwrap_or(""));
    }
    let args = match c::basket(name, &args, crate::demo()) {
        Some(Err(e)) => return fail(&e),
        Some(Ok(a)) => a,
        None => args,
    };
    if name == "undo" {
        return undo(&window, &args);
    }
    let window = if info["peek"] == true { step_window(&window, name) } else { window };
    let before = (info["windowStep"] == true).then(|| (w::snapshots(), c::steps_made()));
    let r = match info["kind"].as_str().unwrap_or("") {
        "data" => data(&window, name, &args),
        "shell" => shell(&window, name, &args),
        "session" => match w::chart_state(&window).and_then(|(_, s)| c::other_chart(name, &args, s["grid"]["active"].as_u64()? as usize, s["grid"]["cells"].as_u64()? as usize)) {
            Some(k) => on_other_chart(&window, k, name, &args),
            None => on_chart(&window, name, &args, true),
        },
        _ => c::run(None, v),
    };
    if let Some((was, made)) = before {
        if c::note_windows(&was, &w::snapshots(), &window, made) {
            tell(name);
        }
    }
    r
}

/// Reads from the network, which nothing waits for; what it changed is taken after.
fn data(window: &str, name: &str, args: &Value) -> Value {
    let state = w::chart_state(window).map(|s| s.1);
    let mut r = c::run(None, &json!({"command": name, "args": args, "state": state}));
    take(window, &mut r);
    if r["mutates"] == true {
        w::history(window, false);
        tell(name);
    }
    answer(r)
}

/// A command on a chart itself.
fn run_on(chart: usize, name: &str, args: &Value, state: &Value) -> Option<Value> {
    let turn = chartizer_core::docs::prefs_turn();
    let r = with(chart, |s| c::run(Some(s), &json!({"command": name, "args": args, "state": state})));
    crate::docs_call::kept(turn);
    r
}

/// A command on the window's active chart. `told`: the person sees that an agent did it.
fn on_chart(window: &str, name: &str, args: &Value, told: bool) -> Value {
    let _held = hold();
    let info = c::info(name);
    let Some((chart, mut state)) = w::chart_state(window) else { return fail(word("appNotReady")) };
    for part in chartizer_core::texts(&info["wants"]) {
        let x = match part.as_str() {
            "shell" => json!({"grid": w::info(window), "event_card": w::card_name(window), "windows": w::count_open()}),
            "window" => w::snapshots()[window].clone(),
            _ => w::capture(window),
        };
        state[part.as_str()] = x;
    }
    let shown = |s: &chartizer_core::session::Session| (s.symbol.clone(), s.interval);
    let was = with(chart, |s| shown(s));
    let Some(mut r) = run_on(chart, name, args, &state) else { return fail(word("noAnswer")) };
    if r["mutates"] == true || r["changes"].as_object().is_some_and(|c| !c.is_empty()) {
        w::touched(chart, with(chart, |s| shown(s)) != was, true);
        take(window, &mut r);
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
    state["ownStep"] = json!(true);
    let Some(r) = run_on(chart, name, args, &state) else { return fail(word("noAnswer")) };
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
            let v = w::open(&json!({"from": window, "tab": name == "new_tab", "symbol": args["symbol"]}));
            ok(json!({"window": v["number"]}))
        }
        "select_tab" => {
            w::show(window);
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
        "open_settings" if args["close"] == true => app(json!({"do": "close", "page": "settings"}), window, Value::Null),
        // (Without a section: where it was last.)
        "open_settings" => app(json!({"do": "open", "page": args["section"].as_str().map_or("settings", w::settings)}), window, Value::Null),
        "open_panel" => {
            // The chart shows the symbol first: the panel opens for it.
            if let (Some(s), Some((_, state))) = (args["symbol"].as_str(), w::chart_state(window)) {
                if state["symbol"] != s {
                    w::edit(window, &json!({"op": "symbol", "cell": state["grid"]["active"], "symbol": s}));
                }
            }
            if let Some(tab) = args["tab"].as_str() {
                crate::docs_call::set_prefs(&json!({"fin.tab": chartizer_core::fin_desk::tab_id(tab)}));
            }
            let ask = if args["panel"] == "none" { json!({"do": "close"}) } else { json!({"do": "open", "page": args["panel"], "name": args["query"]}) };
            app(ask, window, args["panel"].clone())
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
            w::card(window, pick["spot"].is_object().then_some(&pick["spot"]));
            ok(pick["shown"].clone())
        }
        _ => app(json!({"do": "screenshot"}), window, Value::Null),
    }
}

/// The window the step is of that an undo or redo (`name`) takes, with the chart it is of in front.
fn step_window(window: &str, name: &str) -> String {
    let of = w::chart_state(window)
        .and_then(|(chart, state)| with(chart, |s| c::run(Some(s), &json!({"command": "edit_peek", "args": {"of": name}, "state": state}))))
        .map(|r| r["result"].clone())
        .unwrap_or_default();
    let Some(window) = of["desk"].as_str().filter(|d| w::number(d) > 0) else { return window.into() };
    if of["cell"].is_u64() {
        w::edit(window, &json!({"op": "activate", "cell": of["cell"]}));
    }
    window.into()
}

/// What a command changed beside the chart it ran on: `changes` is left with what only the app can do.
fn take(window: &str, r: &mut Value) {
    let mut left = Value::Null;
    let ch = r["changes"].take();
    if ch["applyLayout"].is_object() {
        w::edit(window, &json!({"op": "layout", "layout": ch["applyLayout"]}));
    }
    // (An applied layout undone: the window and every chart as they were.)
    if ch["window"].is_object() {
        w::edit(window, &json!({"op": "restore", "snapshot": ch["window"]}));
    }
    if ch["panel"].is_string() || ch["options"] == true {
        // (An open one follows what the command changed.)
        if ch["panel"] == "options" {
            left = json!({"do": "open", "page": "options", "builder": true, "over": false, "window": window});
        }
        w::tell_page(format!("options/{window}"));
    }
    r["changes"] = left;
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
    if t["core"] == true {
        return on_chart(&step_window(window, "undo"), "undo", args, false);
    }
    ok(json!({"undone": true, "remaining": c::steps_left()}))
}

/// The person's own undo, in the window and on the chart the step is of.
pub(crate) fn step(window: &str, redo: bool) -> Value {
    let _held = hold();
    w::note_all();
    let name = if redo { "redo_edit" } else { "undo_edit" };
    let window = step_window(window, name);
    let r = on_chart(&window, name, &json!({}), false);
    if r["ok"] == true {
        return json!({"window": window});
    }
    w::say(word(if redo { "nothingToRedo" } else { "nothingToUndo" }));
    json!({})
}

fn reset(window: &str) -> Value {
    let _held = hold();
    w::note_all();
    on_chart(window, "reset_settings", &json!({}), false);
    crate::docs_call::set_settings(&json!({"zoom": {}, "watchlistWidth": null}));
    crate::serve::reset();
    let r = w::edit(window, &json!({"op": "defaults"}));
    w::history(window, false);
    chartizer_data::stream::poke();
    r
}

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    Some(match v["fn"].as_str().unwrap_or("") {
        "reset" => reset(v["window"].as_str().unwrap_or("")),
        _ => return None,
    })
}
