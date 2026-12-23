//! What an agent's command did to the windows and the grid, as part of its step in the edit history (more.rs `HISTORY`):
//! a window it opened closes again, one it closed reopens, a grid goes back.

use super::more::{steps, Step};
use super::*;

/// What makes a grid another one: its shape, each chart's symbol and timeframe, what they share, the watchlist shown.
/// The rest of the active chart is the core's own undo.
fn key(g: &Value) -> Value {
    let cells: Vec<Value> = g["cells"].as_array().into_iter().flatten().map(|c| json!([c["symbol"], c["interval"]])).collect();
    json!([g["preset"], g["active"], cells, g["sync"], g["sharedInterval"], g["ownInterval"], g["showWatchlist"]])
}

/// After an agent's command: `before` and `after` are every window's snapshot by its id, `target` the window it was
/// for, `made` the steps there were before it (`steps_made`): one it made for the chart or the files takes these too.
/// Whether it did anything to the windows.
pub fn note_windows(before: &Value, after: &Value, target: &str, made: usize) -> bool {
    let none = Map::new();
    let (b, a) = (before.as_object().unwrap_or(&none), after.as_object().unwrap_or(&none));
    let mut windows: Vec<Value> = a.keys().filter(|k| !b.contains_key(*k)).map(|k| json!({"kind": "close", "id": k})).collect();
    windows.extend(b.iter().filter(|(k, _)| !a.contains_key(*k)).map(|(k, g)| json!({"kind": "reopen", "id": k, "grid": g})));
    // Opening or closing a window is that step alone: the others may move a little meanwhile.
    if windows.is_empty() {
        if let (Some(g), Some(now)) = (b.get(target), a.get(target)) {
            if key(g) != key(now) {
                windows.push(json!({"kind": "grid", "id": target, "grid": g}));
            }
        }
    }
    if windows.is_empty() {
        return false;
    }
    let h = &mut *steps();
    match h.undo.last_mut().filter(|s| s.agent && h.made > made) {
        Some(s) => s.windows = windows,
        None => h.push(Step { agent: true, windows, ..Step::default() }),
    }
    true
}

/// The zoom or price scale of a chart other than the active one changed (`before`: the core's snapshot of it, of which
/// only those are put back: the rest may have changed since, by a sync too).
pub fn note_cell(id: &str, cell: usize, before: &Value) {
    let before = json!({"options": before["options"], "view": before["view"], "range": before["range"]});
    steps().push(Step { agent: true, windows: vec![json!({"kind": "cell", "id": id, "cell": cell, "before": before})], ..Step::default() });
}

/// The agent's undo: what to put back in the windows when its latest change was there, and whether the chart and the files
/// go back too (always, when there is none): `{"steps", "core"}`.
pub fn take_windows() -> Value {
    let mut h = steps();
    let Some(i) = h.undo.iter().rposition(|s| s.agent) else { return json!({"steps": [], "core": true}) };
    let (windows, core) = (std::mem::take(&mut h.undo[i].windows), h.undo[i].was.is_some());
    if !core {
        h.undo.remove(i);
    }
    json!({"steps": windows, "core": core})
}

/// How many steps an agent's undo has left.
pub fn steps_left() -> usize {
    steps().undo.iter().filter(|s| s.agent).count()
}

/// How many an agent ever made.
pub fn steps_made() -> usize {
    steps().made
}
