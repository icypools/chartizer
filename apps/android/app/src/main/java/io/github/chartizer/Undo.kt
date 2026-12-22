package io.github.chartizer

import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import org.json.JSONObject

// Undo / redo of your own changes, on the core's edit history (control/more.rs). The app says when something was saved
// ("edit_changed") and what is no edit ("edit_base"); the core tells what changed, what is one step (changes within a
// second are one), and puts it back: the chart in its session, the files in the app's folder.

/** One command on that history: its whole answer. */
private fun ChartModel.edit(command: String, redo: Boolean = false): JSONObject? {
    val state = JSONObject().put("localDir", filesDir.path).put("writeFiles", true).put("watchlists", watchlistJson)
        .put("grid", JSONObject().put("active", active).put("cells", cells.size))
    if (command == "undo_edit" || command == "redo_edit") state.put("window", windowCall(JSONObject().put("op", "snapshot")).opt("result"))
    val q = JSONObject().put("command", command).put("args", JSONObject().put("redo", redo)).put("state", state)
    val r = locked { Core.take(Core.lib.cz_control(handle, q.toString())) }?.let { runCatching { JSONObject(it) }.getOrNull() }
    r?.optJSONObject("result")?.takeIf { it.has("can_undo") }?.let { canUndo = it.optBoolean("can_undo"); canRedo = it.optBoolean("can_redo") }
    return r
}

/** The state as it is now is where the next change starts from: no step. */
fun ChartModel.rebaseEdits() { edit("edit_base") }

private val main = android.os.Handler(android.os.Looper.getMainLooper())

/** Something was saved: once the current event is handled, what changed is a step of yours. */
fun ChartModel.noteEdit() {
    main.removeCallbacksAndMessages(this)
    main.postAtTime({ edit("edit_changed") }, this, android.os.SystemClock.uptimeMillis())
}

/** "undo" or "redo", on the chart of the grid the step is of. */
suspend fun ChartModel.undoRedo(op: String, demo: Boolean) = withContext(NonCancellable) {
    edit("edit_peek", op == "redo")?.optJSONObject("result")?.let { if (!it.isNull("cell")) activate(it.optInt("cell")) }
    takeChanges(edit("${op}_edit"), demo)
}

/** Settings' Reset to Defaults, once you said yes (the core's reset_settings, one step to undo). */
suspend fun ChartModel.resetSettings(demo: Boolean) = withContext(NonCancellable) {
    zoom = JSONObject()
    takeChanges(edit("reset_settings"), demo)
    editWindow(JSONObject().put("op", "defaults"), note = false)
    folderSyncState.value = syncCall(JSONObject().put("fn", "syncStatus"))
    dataSourcesRevision.intValue++
}

/** What the core changed: the files it wrote are read again, the chart is saved, loaded and drawn. */
private suspend fun ChartModel.takeChanges(answer: JSONObject?, demo: Boolean) {
    val changes = answer?.optJSONObject("changes") ?: return
    val files = changes.optJSONArray("files")
    reloadSynced((0 until (files?.length() ?: 0)).map { files!!.getString(it) }.toSet())
    selectedSeries = null
    // An applied layout undone: the grid and every chart as they were.
    changes.optJSONObject("window")?.let { editWindow(JSONObject().put("op", "restore").put("snapshot", it), note = false) }
    afterSettingsChange()
    if (changes.optBoolean("reload")) load(null, null, demo)
    else if (changes.optBoolean("extras")) { val h = handle; Ci.io { loadChart(h, "", "", demo, "extras") }; afterSettingsChange() }
    rebaseEdits()
}
