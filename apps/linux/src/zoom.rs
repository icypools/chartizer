//! Each chart's zoom, remembered as a candle width (points per bar), the same on every timeframe and across restarts
//! with its hand-set price scale: saved in zoom.json, this device's own (the core's keys, ui_state.rs `zoom_noted`: "<chart>|w", and "*|w" for a chart without one of its own),
//! once the person stops zooming; put back whenever a chart gets new bars (another symbol or timeframe, a restart).
//! The core converts (`candleWidth`, `setCandleWidth`, applied at the next render when the plot's width is known).

use crate::{config_dir, Shared, Ui};
use chartizer_core::session::Session;
use gtk::{glib, prelude::*};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// The chart window whose zoom waits to be saved.
    static PENDING: RefCell<Option<(glib::SourceId, Shared)>> = const { RefCell::new(None) };
}

fn path() -> std::path::PathBuf {
    config_dir().join("zoom.json")
}

fn read() -> Value {
    crate::user_read(path()).and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// Zooms a chart that just got bars to its saved candle width; `id`: the chart's in its window.
pub fn restore(s: &mut Session, id: &str) {
    s.command(&json!({"cmd": "setCandleWidth", "chart": id, "zoom": read()}));
}

/// Every chart back to the shipped zoom (Reset to Defaults).
pub fn forget() {
    crate::user_write(path(), "{}".to_string());
}

/// Saves the active chart's candle width now.
pub fn save_now(state: &Shared) {
    let v = {
        let mut st = state.borrow_mut();
        let id = st.grid.ids[st.grid.active].clone();
        st.s.command(&json!({"cmd": "candleWidth", "chart": id, "zoom": read()}))["zoom"].take()
    };
    if v.is_null() {
        return;
    }
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(path(), v.to_string());
}

/// What a gesture on the chart changed (the core's answer, pointer.rs): the chart's settings are saved at once, its
/// zoom and the right margin once the person has stopped for a moment.
pub fn after(state: &Shared, ui: &Rc<Ui>, r: &Value) {
    if r["save"] == true {
        crate::settings::save(state);
        crate::scale::refresh(state, ui);
    }
    if r["zoom"] == true || r["margin"] == true {
        remember(state);
    }
    ui.area.queue_draw();
}

/// The empty bars a scroll left past the newest candle are the right margin of every chart (the core's `keepMargin`),
/// saved in prefs.json. A scroll is no edit: it makes no undo step.
fn remember(state: &Shared) {
    match PENDING.with(|p| p.borrow_mut().take()) {
        Some((id, s)) if Rc::ptr_eq(&s, state) => id.remove(),
        Some(other) => save(other),
        None => {}
    }
    let id = glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
        // Its timer is over: nothing left to remove.
        if let Some((_, s)) = PENDING.with(|p| p.borrow_mut().take()) {
            save_view(&s);
        }
    });
    PENDING.with(|p| p.replace(Some((id, state.clone()))));
}

/// Saves a view still waiting now: before another chart becomes the active one.
pub fn flush() {
    if let Some(p) = PENDING.with(|p| p.borrow_mut().take()) {
        save(p);
    }
}

fn save((timer, state): (glib::SourceId, Shared)) {
    timer.remove();
    save_view(&state);
}

fn save_view(state: &Shared) {
    save_now(state);
    let r = state.borrow_mut().s.command(&json!({"cmd": "keepMargin"}));
    if r["prefs"].is_object() {
        crate::prefs::set_file_prefs(state, &r["prefs"]);
        crate::undo::rebase(state);
    }
}
