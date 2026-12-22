package io.github.chartizer

import androidx.compose.foundation.gestures.drag
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import com.sun.jna.Pointer
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Several charts on the chart tab and saved layouts: the core's window (window.rs) drawn here. Every chart is a core session;
// `ChartModel.handle` is the active one, which the top bar, the watchlist and the drawing tools act on. A touch on
// another chart makes it active.

fun call(o: JSONObject): String? = Core.take(Core.lib.cz_call(o.toString()))

/** The same with the answer read. */
fun callJson(o: JSONObject): JSONObject? = call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }

private val words by lazy { callJson(JSONObject().put("fn", "words").put("platform", "android")) ?: JSONObject() }

/** A label, tooltip or prompt from the core's table (words.rs), the same words in every app. */
fun w(key: String): String = words.optString(key)

/** A text with a name in it. */
fun w(key: String, name: String): String = w(key).replace("{name}", name)

fun commandOn(h: Pointer, o: JSONObject): JSONObject? = Core.take(Core.lib.cz_chart_command(h, o.toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }

/** A read or edit of the window in the core (window.rs `Window::call`), on its charts; `cells` comes back as the edit
 *  left it. */
fun ChartModel.windowCall(q: JSONObject): JSONObject {
    val charts = arrayOfNulls<Pointer>(32)
    val r = locked {
        cells.forEachIndexed { i, h -> charts[i] = h }
        val n = com.sun.jna.ptr.IntByReference(cells.size)
        val r = Core.take(Core.lib.cz_window(charts, n, q.put("grid", grid).toString()))
        cells.clear()
        for (i in 0 until n.value) cells.add(charts[i]!!)
        r
    }
    return r?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
}

/** Runs an edit of the window, then loads, saves and shows what came of it. `note` false: no change to undo; `loadActive`
 *  false: the caller loads the active chart. Answers {"error"} or a name the edit asks for ("ask"). */
fun ChartModel.editWindow(op: JSONObject, note: Boolean = true, loadActive: Boolean = true): JSONObject {
    val r = windowCall(op)
    grid = r.optJSONObject("grid") ?: return r
    handle = cells[active]
    interval = commandOn(handle, JSONObject().put("cmd", "layout"))?.optString("interval") ?: interval
    r.optString("file").takeIf { it.isNotEmpty() }?.let { writeUser(layoutsFile, it) }
    // A layout was applied: what it hides and its order are saved.
    r.optJSONObject("prefs")?.let { writeKeys(it) }
    afterSettingsChange()
    if (!note) rebaseEdits()
    val load = r.optJSONArray("load") ?: JSONArray()
    for (i in (0 until load.length()).map { load.getInt(it) }) if (loadActive || i != active) MainScope().launch { loadCell(i) }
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
    return callJson(gridRequest("gridDivider").put("x", x).put("y", y).put("slop", 12))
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

/** Loads every chart of `symbol` again (its source changed). */
fun ChartModel.reloadSymbol(symbol: String) {
    for (i in cells.indices) if (Core.take(Core.lib.cz_chart_symbol(cells[i])) == symbol) MainScope().launch { loadCell(i) }
}

/** Reload: the quotes and every chart's bars again. */
suspend fun ChartModel.reloadAll() {
    Ci.io { callJson(JSONObject().put("fn", "streamRefresh")) }
    for (i in cells.indices) MainScope().launch { loadCell(i) }
}

/** Chart `i`'s id, which its saved zoom goes by. */
fun ChartModel.cellId(i: Int): String = grid.optJSONArray("cellIDs")?.optString(i) ?: "$i"

/** Loads chart `i`'s bars (the active one goes through `load`). */
private suspend fun ChartModel.loadCell(i: Int) {
    if (i == active) { load(null, null, demoMode); return }
    val h = cells.getOrNull(i) ?: return
    val r = Ci.io { loadChart(h, "", "", demoMode) }
    if (r.stale) return
    took(h, r)
    restoreZoom(cells.indexOf(h), h)
    refresh()
    loadRest(h, r.more)
}

/** The window with every chart's setup, as it is saved. */
fun ChartModel.saveGrid() = windowCall(JSONObject().put("op", "snapshot")).optJSONObject("result")?.let { writeUser(File(filesDir, "grid.json"), it.toString()) }

/** The window saved last time, before anything is loaded or saved; its active chart is left to load. */
fun ChartModel.startWindow() {
    val g = readUser(File(filesDir, "grid.json"))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    editWindow(JSONObject().put("op", "start").put("snapshot", g), note = false, loadActive = false)
}

/** The `grid` extra (RxC, a debug hook): each chart a different watchlist symbol; with `grid_sizes`, "0.7,0.3;0.3,0.7":
 *  the rows' shares, then each row's cells', as dragged dividers. */
fun ChartModel.demoGrid(grid: String, sizes: String?) {
    editWindow(JSONObject().put("op", "demo").put("grid", grid).put("sizes", sizes).put("symbols", JSONArray(rows.filter { !it.section }.map { it.symbol })), note = false)
}

/** Tells a chart at `f` what covers it (`boxes`, dp in the charts' area), so its drawings' labels stay clear. */
fun keepClear(chart: Pointer, f: FloatArray, boxes: List<Rect>) {
    val a = JSONArray()
    for (b in boxes) a.put(JSONArray(listOf((b.left - f[0]).toDouble(), (b.top - f[1]).toDouble(), b.width.toDouble(), b.height.toDouble())))
    commandOn(chart, JSONObject().put("cmd", "keepouts").put("boxes", a))
}

/** A pin with its timeframe on each chart that has its own, bottom right of its prices; its menu goes back to the
 *  shared one (window.rs `marks`). */
@Composable
fun OwnTimeframes(model: ChartModel) {
    if (model.cells.size <= 1) return
    val marks = remember(model.version, model.active, model.lastFrames) { model.windowCall(JSONObject().put("op", "marks")).optJSONArray("result") } ?: return
    for (k in 0 until marks.length()) {
        val m = marks.optJSONObject(k) ?: continue
        val f = model.lastFrames.getOrNull(k) ?: continue
        val (axis, bottom) = remember(model.version, model.lastFrames) {
            model.locked {
                val plot = commandOn(model.cells[k], JSONObject().put("cmd", "plotRect"))
                val low = commandOn(model.cells[k], JSONObject().put("cmd", "sourceLabelBottom"))
                f[2] - (plot?.let { it.optDouble("x") + it.optDouble("w") }?.toFloat() ?: f[2]) to (low?.optDouble("bottom")?.toFloat() ?: 0f)
            }
        }
        var menu by remember { mutableStateOf(false) }
        Box(Modifier.offset(f[0].dp, f[1].dp).size(f[2].dp, f[3].dp).padding(end = (axis + 6).coerceAtLeast(0f).dp, bottom = bottom.coerceAtLeast(0f).dp), contentAlignment = Alignment.BottomEnd) {
            Box {
                Surface(onClick = { menu = true }, shape = MaterialTheme.shapes.small, tonalElevation = 3.dp) {
                    Row(Modifier.padding(horizontal = 6.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Filled.PushPin, m.optString("tooltip"), Modifier.size(12.dp), tint = MaterialTheme.colorScheme.primary)
                        Text(m.optString("label"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    }
                }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem(text = { Text(m.optString("item")) }, onClick = { menu = false; model.editWindow(JSONObject().put("op", "interval").put("cell", k)) })
                }
            }
        }
    }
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
    NameDialog(ask.optString("title"), ask.optString("name"), ask.optString("placeholder"), onDismiss = onDone) { name ->
        onDone()
        model.runWindowMenu(ask.optString("id"), name)
    }
}
