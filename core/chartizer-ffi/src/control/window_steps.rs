//! The agent's undo of window and grid commands, for a shell whose windows the core's own undo steps don't hold
//! (Linux, Windows; the Mac's snapshots carry its windows). After a command, what it changed in the windows is one
//! step: a window it opened closes again, one it closed reopens, a grid goes back. A step remembers where the
//! core's undo stood just after it, so undo takes the latest of either kind (a command that made both is undone
//! in both).

use super::*;

struct Entry {
    /// Where the core's undo stood just after the command (`undo_mark`), and whether the command made a core step too.
    mark: usize,
    core: bool,
    steps: Vec<Value>,
}

static STEPS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// What makes a grid another one: its shape, each chart's symbol and timeframe, what they share, the watchlist shown.
/// The rest of the active chart is the core's own undo.
fn key(g: &Value) -> Value {
    let cells: Vec<Value> = g["cells"].as_array().into_iter().flatten().map(|c| json!([c["symbol"], c["interval"]])).collect();
    json!([g["preset"], g["active"], cells, g["sync"], g["sharedInterval"], g["ownInterval"], g["showWatchlist"]])
}

fn push(core: bool, steps: Vec<Value>) {
    if steps.is_empty() {
        return;
    }
    let mut l = STEPS.lock().unwrap_or_else(|e| e.into_inner());
    l.push(Entry { mark: undo_mark(), core, steps });
    // As deep as the core's stack keeps.
    if l.len() > super::UNDO_DEPTH {
        l.remove(0);
    }
}

/// After an agent's command: `before` and `after` are every window's snapshot by its id, `target` the window it was
/// for, `mark` the core's `undo_mark` before it.
pub fn note_windows(before: &Value, after: &Value, target: &str, mark: usize) {
    let none = Map::new();
    let (b, a) = (before.as_object().unwrap_or(&none), after.as_object().unwrap_or(&none));
    let mut steps: Vec<Value> = a.keys().filter(|k| !b.contains_key(*k)).map(|k| json!({"kind": "close", "id": k})).collect();
    steps.extend(b.iter().filter(|(k, _)| !a.contains_key(*k)).map(|(k, g)| json!({"kind": "reopen", "id": k, "grid": g})));
    // Opening or closing a window is that step alone: the others may move a little meanwhile.
    if steps.is_empty() {
        if let (Some(g), Some(now)) = (b.get(target), a.get(target)) {
            if key(g) != key(now) {
                steps.push(json!({"kind": "grid", "id": target, "grid": g}));
            }
        }
    }
    push(undo_mark() > mark, steps);
}

/// The zoom or price scale of a chart other than the active one changed (`before`: the core's snapshot of it, of which
/// only those are put back: the rest may have changed since, by a sync too).
pub fn note_cell(id: &str, cell: usize, before: &Value) {
    let before = json!({"options": before["options"], "view": before["view"], "range": before["range"]});
    push(false, vec![json!({"kind": "cell", "id": id, "cell": cell, "before": before})]);
}

/// The agent's undo: the window steps to put back when the latest change was one of those, and whether the core's undo
/// runs too (always, when there are none): `{"steps", "core"}`.
pub fn take_windows() -> Value {
    let mut l = STEPS.lock().unwrap_or_else(|e| e.into_inner());
    match l.pop_if(|e| e.mark == undo_mark()) {
        Some(e) => json!({"steps": e.steps, "core": e.core}),
        None => json!({"steps": [], "core": true}),
    }
}

/// How many steps undo has left, of both kinds.
pub fn steps_left() -> usize {
    undo_depth() + STEPS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|e| !e.core).count()
}
