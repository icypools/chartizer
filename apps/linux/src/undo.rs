//! Undo / redo of the person's own changes (Ctrl+Z, Ctrl+Shift+Z, and Undo / Redo in the main menu), on the core's
//! edit history (control/more.rs), the same one an AI agent's changes and the undo_edit / redo_edit tools use. The app
//! says when something was saved (`edit_changed`) and what is no edit (`edit_base`); the core tells what changed, what is
//! one step, and what an undo puts back, through the same path as an agent's change.

use crate::{Shared, Ui};
use adw::prelude::*;
use chartizer_ffi::control;
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    static APP: RefCell<Option<(Shared, Rc<Ui>)>> = const { RefCell::new(None) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
}

pub fn call(state: &Shared, command: &str, args: Value) -> Value {
    let q = json!({"command": command, "args": args, "state": crate::control::state_json(state)});
    control::run(Some(&mut state.borrow_mut().s), &q)["result"].take()
}

/// The state now is where the next change starts from (at start, and after an agent's change or an undo, which the
/// history already holds).
pub fn rebase(state: &Shared) {
    call(state, "edit_base", json!({}));
}

/// Something was saved: once the current event is handled, what changed is an undo step.
pub fn changed() {
    if PENDING.with(|p| p.replace(true)) {
        return;
    }
    glib::idle_add_local_once(|| {
        PENDING.with(|p| p.set(false));
        if let Some((state, _)) = APP.with(|a| a.borrow().clone()) {
            call(&state, "edit_changed", json!({}));
        }
    });
}

fn step(redo: bool) {
    let Some((mut state, mut ui)) = APP.with(|a| a.borrow().clone()) else { return };
    // A step of another window: that one is shown, and puts it back.
    let of = call(&state, "edit_peek", json!({"redo": redo}))["desk"].take();
    if let Some((s, u)) = crate::windows::all().into_iter().find(|(s, _)| of == crate::windows::key(s).to_string().as_str()) {
        if !Rc::ptr_eq(&s, &state) {
            crate::windows::select(&u);
            u.window.present();
            (state, ui) = (s, u);
        }
    }
    let r = crate::control::run_session(&state, &ui, json!({"command": if redo { "redo_edit" } else { "undo_edit" }}), false);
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
    for (name, redo) in [("undo", false), ("redo", true)] {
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
        ui.accel(&format!("win.{name}"), name);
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
