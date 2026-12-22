package io.github.chartizer

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material3.*
import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject

// Undo / redo of your own changes (Store.undoUserChange): the chart's settings (indicators, averages, drawings,
// compares, scales, style), the watchlists, layouts, portfolios, strategies and settings. The core's edit history decides what is a step (changes within a second
// are one), what an undo or redo puts back and when a snapshot is forgotten (control's `history`); the shell hands it
// the state before each change and puts back what it returns.

private fun history(op: String, snap: JSONObject?): JSONObject? {
    val args = JSONObject().put("op", op).apply { snap?.let { put("snap", it) } }
    val r = Core.take(Core.lib.cz_control(null, JSONObject().put("command", "history").put("args", args).toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }
    return r?.optJSONObject("result")
}

fun ChartModel.snapNow(): JSONObject = JSONObject()
    .put("settings", cmd("settings")?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject())
    .put("watchlists", watchlistJson)
    .put("cell", active)
    // Layouts, portfolios, strategies and prefs.json, as on the Mac (the core's userFilesNow).
    .put("files", call(JSONObject().put("fn", "swift.userFilesNow").put("dir", filesDir.path))?.let { JSONObject(it).optJSONObject("files") } ?: JSONObject())

/** After a change of yours: the state before it goes into the history (a burst within a second is one step). */
fun ChartModel.noteEdit() {
    if (restoring) return
    val now = snapNow()
    val before = lastSnap
    lastSnap = now
    if (before == null || before.toString() == now.toString()) return
    history("note", before)?.let { canUndo = it.optBoolean("can_undo"); canRedo = it.optBoolean("can_redo") }
}

/** From now on a saved layout, portfolio, strategy or setting is a change of yours too, noted once the current event is
 *  handled. */
fun ChartModel.noteFileSaves() {
    val main = android.os.Handler(android.os.Looper.getMainLooper())
    val note = Runnable { noteEdit() }
    userFileSaved = { main.removeCallbacks(note); main.post(note) }
}

/** "undo" or "redo": puts back the state the history returns; compares not loaded yet are fetched. */
suspend fun ChartModel.undoRedo(op: String, demo: Boolean) {
    // A step of another chart of the grid: that one is shown, and puts it back.
    history("peek_$op", null)?.let { if (!it.isNull("cell")) activate(it.optInt("cell")) }
    val r = history(op, snapNow()) ?: return
    canUndo = r.optBoolean("can_undo"); canRedo = r.optBoolean("can_redo")
    val back = r.optJSONObject("restore") ?: return
    restoring = true
    try {
        back.optJSONObject("settings")?.let { cmd("applySettings", "settings" to it) }
        back.optString("watchlists").takeIf { it.isNotEmpty() && it != watchlistJson }?.let { w ->
            watchlistJson = w
            writeUser(watchlistFile, w)
            showWatchlist()
        }
        back.optJSONObject("files")?.let { files ->
            val changed = call(JSONObject().put("fn", "swift.userFilesPutBack").put("dir", filesDir.path).put("files", files))?.let { JSONObject(it).optJSONArray("changed") }
            reloadSynced((0 until (changed?.length() ?: 0)).map { changed!!.getString(it) }.toSet())
        }
        selectedSeries = null
        afterSettingsChange()
        val h = handle
        Ci.io { loadChart(h, "", "", demo, "compares") }
        afterSettingsChange()
    } finally {
        restoring = false
    }
    lastSnap = snapNow()
}

/** Undo and Redo in a menu, shown only while there is something to undo or redo (UndoRedoItems). */
@Composable
fun UndoRedoItems(model: ChartModel, onDone: () -> Unit, run: (String) -> Unit) {
    if (!model.canUndo && !model.canRedo) return
    DropdownMenuItem(text = { Text(w("undo")) }, leadingIcon = { Icon(Icons.AutoMirrored.Filled.Undo, null) }, enabled = model.canUndo, onClick = { onDone(); run("undo") })
    DropdownMenuItem(text = { Text(w("redo")) }, leadingIcon = { Icon(Icons.AutoMirrored.Filled.Redo, null) }, enabled = model.canRedo, onClick = { onDone(); run("redo") })
    HorizontalDivider()
}
