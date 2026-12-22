//! A chart's bars, compares, extras and events through the core's loader (chartizer_ffi::load), fetched off the main
//! thread and taken part by part as the core hands them out.

use crate::{env, legend, scale, toast, Shared, Ui};
use adw::prelude::*;
use chartizer_core::session::{demo_bars, Session};
use chartizer_ffi::load as core;
use gtk::glib;
use serde_json::json;
use std::rc::Rc;

/// Runs `f` on chart `i` of the grid (None: it is gone).
fn on<T>(state: &Shared, i: usize, f: impl FnOnce(&mut Session) -> T) -> Option<T> {
    let st = &mut *state.borrow_mut();
    if i == st.grid.active { Some(f(&mut st.s)) } else { st.grid.cells.get_mut(i).map(f) }
}

/// Loads chart `i`. `only`: "compares" or "extras", the ones not loaded yet; "due", its bars when their time has come;
/// "" everything.
pub fn chart(state: &Shared, ui: &Rc<Ui>, i: usize, only: &'static str) {
    chart_then(state, ui, i, only, || ());
}

/// `chart`, then `done`, at once when there was nothing to load.
pub fn chart_then(state: &Shared, ui: &Rc<Ui>, i: usize, only: &'static str, done: impl Fn() + 'static) {
    let demo = env("CHARTIZER_DEMO").is_some();
    let Some(plan) = on(state, i, |s| core::plan(s, &json!({"only": only, "demo": demo}))) else { return };
    if plan["empty"] == true {
        return done();
    }
    let (state, ui) = (state.clone(), ui.clone());
    // (A chart keeps its place in the grid; one swapped in meanwhile finds these are not its own and leaves them.)
    glib::spawn_future_local(async move {
        let (mut ask, mut first) = (json!({"plan": plan}), only.is_empty());
        loop {
            let Ok(got) = crate::ci::blocking(move || core::fetch(&ask)).await else { return };
            let Some(took) = on(&state, i, |s| {
                let r = core::take(s, &got);
                // Debug hook: CHARTIZER_EVENTS, and demo data, show generated events.
                if (demo || env("CHARTIZER_EVENTS").is_some()) && r["stale"] != true {
                    s.command(&json!({"cmd": "demoEvents"}));
                }
                r
            }) else {
                return;
            };
            if took["stale"] == true {
                return;
            }
            let id = state.borrow().grid.ids.get(i).cloned();
            if let Some(id) = id.filter(|_| first) {
                on(&state, i, |s| crate::zoom::restore(s, &id));
            }
            if i == state.borrow().grid.active {
                if first {
                    shown(&state, &ui, took["error"].is_string());
                }
                if let Some(e) = took.get("error") {
                    failed(&state, &ui, e.as_str());
                }
                crate::legend::speak(&state, &ui);
                crate::compare::refresh(&state, &ui);
            }
            ui.area.queue_draw();
            first = false;
            if took["more"].is_null() {
                return done();
            }
            ask = json!({"more": took["more"]});
        }
    });
}

/// What the active chart lacks of `only`.
pub fn active(state: &Shared, ui: &Rc<Ui>, only: &'static str) {
    let a = state.borrow().grid.active;
    chart(state, ui, a, only);
}

/// Bars whose time has come, on every chart of the window. Called on a chart tick, so nothing runs while prices stand
/// still.
pub fn due(state: &Shared, ui: &Rc<Ui>) {
    let n = state.borrow().grid.cells.len();
    for i in 0..n {
        chart(state, ui, i, "due");
    }
}

/// The active chart has its bars, or the load failed.
fn shown(state: &Shared, ui: &Rc<Ui>, failed: bool) {
    // Offline or blocked: generated bars, so the chart is never blank in a screenshot.
    if failed && env("CHARTIZER_SCREENSHOT").is_some() {
        let st = &mut *state.borrow_mut();
        let iv = st.s.interval;
        st.s.set_bars(demo_bars(600, 42, iv));
    }
    legend::show(ui, &state.borrow().s);
    crate::style::sync_type(state, ui);
    scale::refresh(state, ui);
    crate::debug_loaded(state, ui);
}

/// The active chart's failed load, if any, told; another chart's no longer.
pub fn show_failed(state: &Shared, ui: &Ui) {
    let e = state.borrow().s.load_error.clone();
    failed(state, ui, e.as_deref());
}

/// Why a load failed, over the bars still drawn, until a later one works (a chart without bars says it itself).
fn failed(state: &Shared, ui: &Ui, error: Option<&str>) {
    let error = error.filter(|_| !state.borrow().s.chart.bars.is_empty());
    let mut up = ui.failed.borrow_mut();
    if up.as_ref().and_then(|t| t.title()).as_deref() == error {
        return;
    }
    if let Some(old) = up.take() {
        old.dismiss();
    }
    if let Some(e) = error {
        let t = toast(e);
        t.set_timeout(0);
        ui.toast.add_toast(t.clone());
        *up = Some(t);
    }
}
