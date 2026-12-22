//! Undo / redo of the person's own changes (Ctrl+Z, Ctrl+Shift+Z, and Undo / Redo in the main menu), on the core's
//! edit history, the same one an AI agent's changes and the undo_edit / redo_edit tools use. The shell notes a change
//! when it saves one: the state from before it (`edit_snapshot`, kept since the last change) goes to `note_edit`; a
//! burst within a second is one step. An undo puts back the chart and the files (watchlists, layouts, portfolios,
//! strategies, prefs.json) through the same path as an agent's change.

use crate::{Shared, Ui};
use adw::prelude::*;
use chartizer_ffi::control;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static APP: RefCell<Option<(Shared, Rc<Ui>)>> = const { RefCell::new(None) };
    /// The state since the last change (what an undo of the next one puts back).
    static BASE: RefCell<Value> = const { RefCell::new(Value::Null) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
}

fn snapshot(state: &Shared) -> Value {
    let q = json!({"command": "edit_snapshot", "state": crate::control::state_json(state)});
    let mut st = state.borrow_mut();
    control::run(Some(&mut st.s), &q)["result"].clone()
}

/// The state now is the base (at start, and after an agent's change or an undo, which the history already holds).
pub fn rebase(state: &Shared) {
    let s = snapshot(state);
    BASE.with(|b| *b.borrow_mut() = s);
}

/// Something was saved: once the current event is handled, a change from the base becomes an undo step.
pub fn changed() {
    if PENDING.with(|p| p.replace(true)) {
        return;
    }
    glib::idle_add_local_once(|| {
        PENDING.with(|p| p.set(false));
        let Some((state, _)) = APP.with(|a| a.borrow().clone()) else { return };
        let now = snapshot(&state);
        let before = BASE.with(|b| b.replace(now.clone()));
        if before.is_null() || before == now {
            return;
        }
        let q = json!({"command": "note_edit", "args": {"before": before}, "state": crate::control::state_json(&state)});
        let mut st = state.borrow_mut();
        control::run(Some(&mut st.s), &q);
    });
}

fn step(redo: bool) {
    let Some((state, ui)) = APP.with(|a| a.borrow().clone()) else { return };
    // A change still waiting to be noted is noted first, so it is the one undone.
    if PENDING.with(|p| p.get()) {
        PENDING.with(|p| p.set(false));
        let now = snapshot(&state);
        let before = BASE.with(|b| b.replace(now.clone()));
        if !before.is_null() && before != now {
            let q = json!({"command": "note_edit", "args": {"before": before}, "state": crate::control::state_json(&state)});
            control::run(Some(&mut state.borrow_mut().s), &q);
        }
    }
    let r = crate::control::run_session(&state, &ui, json!({"command": if redo { "redo_edit" } else { "undo_edit" }}), false);
    rebase(&state);
    if r["ok"] != true {
        ui.toast.add_toast(adw::Toast::builder().title(crate::w(if redo { "nothingToRedo" } else { "nothingToUndo" })).timeout(2).build());
    }
}

/// The window in front (crate::windows): Ctrl+Z undoes there.
pub fn set_app(state: &Shared, ui: &Rc<Ui>) {
    let same = APP.with(|a| a.borrow().as_ref().is_some_and(|(s, _)| Rc::ptr_eq(s, state)));
    APP.with(|a| *a.borrow_mut() = Some((state.clone(), ui.clone())));
    if !same {
        let state = state.clone();
        glib::idle_add_local_once(move || rebase(&state));
    }
}

/// The window's undo and redo actions and their shortcuts; the base taken once the app has loaded.
pub fn install(state: &Shared, ui: &Rc<Ui>) {
    let first = APP.with(|a| a.borrow().is_none());
    set_app(state, ui);
    for (name, redo, keys) in [("undo", false, ["<Control>z"].as_slice()), ("redo", true, ["<Control><Shift>z", "<Control>y"].as_slice())] {
        let act = gio::SimpleAction::new(name, None);
        let ui2 = ui.clone();
        act.connect_activate(move |_, _| {
            // A text field keeps its own undo.
            if gtk::prelude::GtkWindowExt::focus(&ui2.window).is_some_and(|w| w.is::<gtk::Text>() || w.is::<gtk::TextView>()) {
                return;
            }
            step(redo);
        });
        ui.actions.add_action(&act);
        ui.accel(&format!("win.{name}"), keys);
    }
    let state = state.clone();
    crate::ci::after(std::time::Duration::from_millis(1500), move || {
        rebase(&state);
        // Debug hook CHARTIZER_UNDO_DEMO=1 (CI): RSI added, then MACD two seconds later, then one undo (RSI stays).
        if first && crate::env("CHARTIZER_UNDO_DEMO").is_some() {
            let add = |state: &Shared, kind: &str| {
                state.borrow_mut().s.command(&json!({"cmd":"addStudy","kind":kind}));
                crate::settings::save(state);
            };
            add(&state, "RSI");
            let s2 = state.clone();
            crate::ci::after(std::time::Duration::from_millis(2000), move || {
                add(&s2, "MACD");
                crate::ci::after(std::time::Duration::from_millis(500), || step(false));
            });
        }
    });
}
