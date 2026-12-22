package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.drag
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import com.sun.jna.Pointer
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Several charts on the chart tab and saved layouts: the core's window (window.rs) drawn here. Every chart is a core session;
// `ChartModel.handle` is the active one, which the top bar, the watchlist and the drawing tools act on. A touch on
// another chart makes it active.

fun call(o: JSONObject): String? = Core.take(Core.lib.cz_call(o.toString()))

private val words by lazy { call(JSONObject().put("fn", "words").put("platform", "android"))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject() }

/** A label, tooltip or prompt from the core's table (words.rs), the same words in every app. */
fun w(key: String): String = words.optString(key)

/** A text with a name in it. */
fun w(key: String, name: String): String = w(key).replace("{name}", name)

fun commandOn(h: Pointer, o: JSONObject): JSONObject? = Core.take(Core.lib.cz_chart_command(h, o.toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }

/** A read or edit of the window in the core (window.rs `Window::call`), on its charts; `cells` comes back as the edit
 *  left it. */
fun ChartModel.windowCall(q: JSONObject): JSONObject {
    val charts = arrayOfNulls<Pointer>(32)
    val r = runBlocking {
        lock.withLock {
            cells.forEachIndexed { i, h -> charts[i] = h }
            val n = com.sun.jna.ptr.IntByReference(cells.size)
            val r = Core.take(Core.lib.cz_window(charts, n, q.put("grid", grid).toString()))
            cells.clear()
            for (i in 0 until n.value) cells.add(charts[i]!!)
            r
        }
    }
    return r?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
}

/** Runs an edit of the window, then loads, saves and shows what came of it. `note` false: no change to undo. Answers
 *  {"error"} or a name the edit asks for ("ask"). */
fun ChartModel.editWindow(op: JSONObject, note: Boolean = true): JSONObject {
    val r = windowCall(op)
    grid = r.optJSONObject("grid") ?: return r
    handle = cells[active]
    interval = commandOn(handle, JSONObject().put("cmd", "layout"))?.optString("interval") ?: interval
    r.optString("file").takeIf { it.isNotEmpty() }?.let { writeUser(layoutsFile, it) }
    // A layout was applied: what it hides and its order are saved.
    r.optJSONObject("prefs")?.let { p -> p.keys().forEach { k -> setRawPref(k, p.opt(k).takeUnless { it == JSONObject.NULL }) } }
    val was = restoring
    restoring = was || !note
    try { afterSettingsChange() } finally { restoring = was }
    if (!note) lastSnap = snapNow()
    val load = r.optJSONArray("load") ?: JSONArray()
    for (i in 0 until load.length()) MainScope().launch { loadCell(load.getInt(i)) }
    if (r.has("prefs")) loadExtrasLater()
    saveGrid()
    return r
}

private fun ChartModel.gridRequest(fn: String): JSONObject = JSONObject().put("fn", fn).put("preset", grid.opt("preset"))
    .put("w", gridW).put("h", gridH).put("gap", if (cells.size > 1) 4 else 0).put("outer", grid.opt("outer")).put("inner", grid.opt("inner"))

/** The dividers' new places, from a grid call's answer. */
private fun ChartModel.takeShares(answer: String?) {
    val s = answer?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return
    grid.put("outer", s.opt("outer")).put("inner", s.opt("inner"))
    refresh()
}

/** The divider under a point (dp), with a finger-sized margin. */
fun ChartModel.dividerAt(x: Float, y: Float): JSONObject? {
    if (cells.size <= 1) return null
    return call(gridRequest("gridDivider").put("x", x).put("y", y).put("slop", 12))?.let { runCatching { JSONObject(it) }.getOrNull() }
}

/** A double tap on a divider evens out its row (or the rows). */
fun ChartModel.dividerEven(x: Float, y: Float): Boolean {
    val hit = dividerAt(x, y) ?: return false
    takeShares(call(gridRequest("gridEven").put("divider", hit.getJSONObject("divider"))))
    saveGrid()
    return true
}

/** A drag that starts on a divider moves it (true: the gesture was the divider's). */
suspend fun AwaitPointerEventScope.dividerDrag(model: ChartModel, down: PointerInputChange): Boolean {
    val hit = model.dividerAt(down.position.x / density, down.position.y / density) ?: return false
    val divider = hit.getJSONObject("divider")
    val vertical = hit.optBoolean("vertical")
    down.consume()
    drag(down.id) { c ->
        val d = if (vertical) c.position.x - c.previousPosition.x else c.position.y - c.previousPosition.y
        model.takeShares(call(model.gridRequest("gridDrag").put("divider", divider).put("delta", (d / density).toDouble())))
        c.consume()
    }
    model.saveGrid()
    return true
}

/** Keeps the charts in step (the core's sync_grid): the others show a line at the time under the finger and, with
 *  time-range sync, the dates the active chart shows. Call while drawing. */
fun ChartModel.syncCharts() {
    if (cells.size <= 1) return
    val sync = grid.optJSONObject("sync") ?: return
    val n = { x: Int -> com.sun.jna.NativeLong(x.toLong()) }
    Core.lib.cz_grid_sync(cells.toTypedArray(), n(cells.size), n(active), if (sync.optBoolean("crosshair")) 1 else 0, if (sync.optBoolean("time")) 1 else 0)
}

/** Each chart's frame (x, y, w, h in dp) in a `w` × `h` area. */
fun ChartModel.frames(w: Float, h: Float): List<FloatArray> {
    gridW = w
    gridH = h
    val a = call(gridRequest("gridFrames"))?.let { JSONArray(it) } ?: return listOf(floatArrayOf(0f, 0f, w, h))
    return List(a.length()) { i -> a.getJSONArray(i).let { r -> FloatArray(4) { r.getDouble(it).toFloat() } } }
}

/** The chart at a point (dp) of the area, and the point in its own coordinates. */
fun ChartModel.cellAt(x: Float, y: Float): Triple<Int, Double, Double> {
    if (cells.size <= 1 || lastFrames.size != cells.size) return Triple(0, x.toDouble(), y.toDouble())
    val i = lastFrames.indexOfFirst { f -> x >= f[0] && x < f[0] + f[2] && y >= f[1] && y < f[1] + f[3] }.let { if (it < 0) active else it }
    val f = lastFrames[i]
    return Triple(i, (x - f[0]).toDouble(), (y - f[1]).toDouble())
}

fun ChartModel.activate(i: Int) {
    if (i == active || i !in cells.indices) return
    edit { Core.lib.cz_chart_hover(it, -1.0, -1.0) }
    // Looking at another chart is no change to undo.
    editWindow(JSONObject().put("op", "activate").put("cell", i), note = false)
}

/** Loads chart `i`'s bars (the active one goes through `load`). */
private suspend fun ChartModel.loadCell(i: Int) {
    if (i == active) { load(null, null, demoMode); return }
    val h = cells.getOrNull(i) ?: return
    val r = Ci.io { loadChart(h, "", "", demoMode) }
    restoreZoom(cells.indexOf(h), h)
    refresh()
    loadRest(h, r.more)
}

/** The window with every chart's setup, as it is saved. */
fun ChartModel.saveGrid() = windowCall(JSONObject().put("op", "snapshot")).optJSONObject("result")?.let { writeUser(File(filesDir, "grid.json"), it.toString()) }

/** The grid saved last time, or the `grid` extra (RxC, a debug hook: each chart a different watchlist symbol; with
 *  `grid_sizes`, "0.7,0.3;0.3,0.7": the rows' shares, then each row's cells', as dragged dividers). */
fun ChartModel.restoreGrid(debug: String?, sizes: String? = null) {
    if (debug != null) {
        editWindow(JSONObject().put("op", "demo").put("grid", debug).put("sizes", sizes).put("symbols", JSONArray(rows.filter { !it.section }.map { it.symbol })), note = false)
        return
    }
    val g = readUser(File(filesDir, "grid.json"))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    editWindow(JSONObject().put("op", "start").put("snapshot", g), note = false)
}

// MARK: Layouts

val ChartModel.layoutsFile get() = File(filesDir, "layouts.json")

/** Runs a grid, sync or layout item of the phone chart menu; null when the item isn't one. One that asks for a name
 *  ("ask") runs again with it. */
fun ChartModel.runWindowMenu(id: String, name: String? = null): JSONObject? =
    editWindow(JSONObject().put("op", "menu").put("id", id).put("name", name).put("file", readUser(layoutsFile) ?: "")).takeIf { !it.has("error") }

/** The name a layout is saved as or renamed to. */
@Composable
fun LayoutNameDialog(model: ChartModel, ask: JSONObject?, onDone: () -> Unit) {
    if (ask == null) return
    NameDialog(ask.optString("title"), ask.optString("name"), onDismiss = onDone) { name ->
        onDone()
        model.runWindowMenu(ask.optString("id"), name)
    }
}
