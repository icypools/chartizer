//! Each chart's zoom, remembered as a candle width (points per bar), the same on every timeframe and across restarts
//! (Store.zoomWidth): saved in zoom.json, this device's own (the core's keys, ui_state.rs `zoom_noted`: "<chart>|w", and "*|w" for a chart without one of its own),
//! once the person stops zooming; put back whenever a chart gets new bars (another symbol or timeframe, a restart).
//! The core converts (`candleWidth`, `setCandleWidth`, applied at the next render when the plot's width is known).

use crate::{config_dir, Shared};
use chartizer_core::session::Session;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::RefCell;

thread_local! {
    static PENDING: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
    static MARGIN: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
}

fn path() -> std::path::PathBuf {
    config_dir().join("zoom.json")
}

fn read() -> Value {
    crate::user_read(path()).and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// Zooms a chart that just got bars to its saved candle width.
pub fn restore(s: &mut Session, i: usize) {
    s.command(&json!({"cmd": "setCandleWidth", "chart": i, "zoom": read()}));
}

/// Saves the active chart's candle width now.
pub fn save_now(state: &Shared) {
    let v = {
        let mut st = state.borrow_mut();
        let i = st.grid.active;
        st.s.command(&json!({"cmd": "candleWidth", "chart": i, "zoom": read()}))["zoom"].take()
    };
    if v.is_null() {
        return;
    }
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(path(), v.to_string());
}

/// Saves the zoom once the person has stopped zooming for a moment.
pub fn remember(state: &Shared) {
    PENDING.with(|p| {
        if let Some(id) = p.borrow_mut().take() {
            id.remove();
        }
        let state = state.clone();
        *p.borrow_mut() = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            PENDING.with(|p| p.borrow_mut().take());
            save_now(&state);
        }));
    });
}

/// Once a scroll has ended, the empty bars it left past the newest candle are the right margin of every chart (the
/// core's `keepMargin`), saved in prefs.json. A scroll is no edit: it makes no undo step.
pub fn remember_margin(state: &Shared) {
    MARGIN.with(|p| {
        if let Some(id) = p.borrow_mut().take() {
            id.remove();
        }
        let state = state.clone();
        *p.borrow_mut() = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            MARGIN.with(|p| p.borrow_mut().take());
            let r = state.borrow_mut().s.command(&json!({"cmd": "keepMargin"}));
            if r["prefs"].is_object() {
                crate::prefs::set_file_prefs(&state, &r["prefs"]);
                crate::undo::rebase(&state);
            }
        }));
    });
}
