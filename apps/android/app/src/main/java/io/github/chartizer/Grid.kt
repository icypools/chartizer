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
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Several charts on the chart tab (Grid.swift) and saved layouts (Layouts.swift). Every chart is a core session;
// `ChartModel.handle` is the active one, which the top bar, the watchlist and the drawing tools act on. A touch on
// another chart makes it active.

const val DEFAULT_LAYOUT_ID = "00000000-0000-0000-0000-000000000001"

fun call(o: JSONObject): String? = Core.take(Core.lib.cz_call(o.toString()))

fun commandOn(h: Pointer, o: JSONObject): JSONObject? = Core.take(Core.lib.cz_chart_command(h, o.toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }

/** Each row's and cell's share (the dividers' places), saved with the grid as outer / inner; and the area's size. */
private class GridExtras(var shares: JSONObject = JSONObject().put("outer", JSONArray(listOf(1.0))).put("inner", JSONArray(listOf(JSONArray(listOf(1.0))))), var w: Float = 0f, var h: Float = 0f)

private val gridExtrasByModel = java.util.WeakHashMap<ChartModel, GridExtras>()
private val ChartModel.gridExtras: GridExtras get() = gridExtrasByModel.getOrPut(this) { GridExtras() }

/** The shares for a preset: a debug hook's text ("0.7,0.3;0.4,0.6"), else `outer` / `inner` fitted (even when missing). */
private fun gridSharesFor(preset: JSONObject, outer: Any?, inner: Any?, text: String? = null): JSONObject {
    val o = JSONObject().put("fn", "gridShares").put("preset", preset).put("outer", outer ?: JSONObject.NULL).put("inner", inner ?: JSONObject.NULL).put("text", text ?: JSONObject.NULL)
    return call(o)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject().put("outer", JSONArray(listOf(1.0))).put("inner", JSONArray(listOf(JSONArray(listOf(1.0)))))
}

private fun ChartModel.gridRequest(fn: String): JSONObject = JSONObject().put("fn", fn).put("preset", preset)
    .put("w", gridExtras.w).put("h", gridExtras.h).put("gap", 4)
    .put("outer", gridExtras.shares.opt("outer")).put("inner", gridExtras.shares.opt("inner"))

/** The divider under a point (dp), with a finger-sized margin. */
fun ChartModel.dividerAt(x: Float, y: Float): JSONObject? {
    if (cells.size <= 1) return null
    return call(gridRequest("gridDivider").put("x", x).put("y", y).put("slop", 12))?.let { runCatching { JSONObject(it) }.getOrNull() }
}

/** A double tap on a divider evens out its row (or the rows). */
fun ChartModel.dividerEven(x: Float, y: Float): Boolean {
    val hit = dividerAt(x, y) ?: return false
    call(gridRequest("gridEven").put("divider", hit.getJSONObject("divider")))?.let { runCatching { JSONObject(it) }.getOrNull() }?.let { gridExtras.shares = it }
    saveGrid()
    refresh()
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
        call(model.gridRequest("gridDrag").put("divider", divider).put("delta", (d / density).toDouble()))?.let { runCatching { JSONObject(it) }.getOrNull() }?.let { model.gridExtras.shares = it }
        model.refresh()
        c.consume()
    }
    model.saveGrid()
    return true
}

/** Crosshair sync (ChartView.syncTime): the other charts show a line at the time under the finger. Call while drawing. */
fun ChartModel.syncCrosshair() {
    if (cells.size <= 1) return
    var t: Double? = null
    var src = -1
    if (gridSync.optBoolean("crosshair", true)) {
        for ((i, h) in cells.withIndex()) {
            val v = commandOn(h, JSONObject().put("cmd", "hoverTime"))
            if (v != null && !v.isNull("time")) { t = v.getDouble("time"); src = i; break }
        }
    }
    cells.forEachIndexed { i, h -> commandOn(h, JSONObject().put("cmd", "syncTime").put("time", if (i == src || t == null) JSONObject.NULL else t)) }
}

/** Each chart's frame (x, y, w, h in dp) in a `w` × `h` area. */
fun ChartModel.frames(w: Float, h: Float): List<FloatArray> {
    val n = cells.size
    gridExtras.w = w
    gridExtras.h = h
    val a = call(JSONObject().put("fn", "gridFrames").put("preset", preset).put("w", w).put("h", h).put("gap", if (n > 1) 4 else 0)
        .put("outer", gridExtras.shares.opt("outer")).put("inner", gridExtras.shares.opt("inner")))?.let { JSONArray(it) } ?: return listOf(floatArrayOf(0f, 0f, w, h))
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
    active = i
    handle = cells[i]
    interval = commandOn(handle, JSONObject().put("cmd", "layout"))?.optString("interval") ?: interval
    afterSettingsChange()
}

/** Loads chart `i`'s bars (the active one goes through `load`). */
suspend fun ChartModel.loadCell(i: Int, demo: Boolean) {
    if (i == active) { load(null, null, demo); return }
    val h = cells.getOrNull(i) ?: return
    Ci.io { lock.withLock { Core.take(Core.lib.cz_chart_load(h, "", "", if (demo) 1 else 0)) } }
    restoreZoom(i, h)
    refresh()
    loadEventsAfter(h)
}

/** Changes the grid: new charts copy the active one's setup and symbol (as setPreset). */
fun ChartModel.setPreset(p: JSONObject, demo: Boolean, scope: CoroutineScope) {
    val groups = p.getJSONArray("groups")
    val n = (0 until groups.length()).sumOf { groups.getInt(it) }
    if (n < 1 || n > 32) return
    val model = commandOn(handle, JSONObject().put("cmd", "layout").put("includeSymbol", true))
    val added = mutableListOf<Int>()
    while (cells.size < n) {
        val h = Core.lib.cz_chart_new(if (dark) 1 else 0)
        commandOn(h, JSONObject().put("cmd", "applyPrefs").put("prefs", prefs))
        commandOn(h, JSONObject().put("cmd", "applyLayout").put("layout", model))
        cells.add(h)
        added.add(cells.size - 1)
    }
    if (active >= n) { active = n - 1; handle = cells[active] }
    while (cells.size > n) Core.lib.cz_chart_free(cells.removeAt(cells.size - 1))
    preset = JSONObject(p.toString())
    gridExtras.shares = gridSharesFor(preset, null, null)
    added.forEach { i -> scope.launch { loadCell(i, demo) } }
    saveGrid()
    refresh()
}

/** Applies a symbol or timeframe change of the active chart to the others, when the grid follows it. */
fun ChartModel.followActive(demo: Boolean, scope: CoroutineScope) {
    if (cells.size <= 1) return
    val me = commandOn(handle, JSONObject().put("cmd", "layout").put("includeSymbol", true)) ?: return
    cells.forEachIndexed { i, h ->
        if (i == active) return@forEachIndexed
        val them = commandOn(h, JSONObject().put("cmd", "layout").put("includeSymbol", true)) ?: return@forEachIndexed
        val l = JSONObject()
        if (gridSync.optBoolean("symbol") && them.optString("symbol") != me.optString("symbol")) l.put("symbol", me.optString("symbol"))
        if (gridSync.optBoolean("interval") && them.optString("interval") != me.optString("interval")) l.put("interval", me.optString("interval"))
        if (l.length() == 0) return@forEachIndexed
        commandOn(h, JSONObject().put("cmd", "applyLayout").put("layout", l))
        scope.launch { loadCell(i, demo) }
    }
}

fun ChartModel.snapshot(): JSONObject {
    val shares = gridSharesFor(preset, gridExtras.shares.opt("outer"), gridExtras.shares.opt("inner"))
    return JSONObject()
        .put("preset", preset)
        .put("cells", JSONArray(cells.map { commandOn(it, JSONObject().put("cmd", "layout").put("includeSymbol", true)) }))
        .put("active", active)
        .put("outer", shares.opt("outer"))
        .put("inner", shares.opt("inner"))
        .put("sync", gridSync)
}

fun ChartModel.saveGrid() = writeUser(File(filesDir, "grid.json"), snapshot().toString())

fun ChartModel.applySnapshot(g: JSONObject, keepSymbols: Boolean, demo: Boolean, scope: CoroutineScope) {
    val p = g.optJSONObject("preset") ?: return
    setPreset(p, demo, scope)
    val ls = g.optJSONArray("cells") ?: JSONArray()
    for (i in 0 until minOf(cells.size, ls.length())) {
        val l = JSONObject(ls.getJSONObject(i).toString())
        if (keepSymbols) l.remove("symbol")
        commandOn(cells[i], JSONObject().put("cmd", "applyLayout").put("layout", l))
    }
    g.optJSONObject("sync")?.let { gridSync = JSONObject(it.toString()) }
    gridExtras.shares = gridSharesFor(preset, g.opt("outer"), g.opt("inner"))
    active = g.optInt("active", 0).coerceIn(0, cells.size - 1)
    handle = cells[active]
    cells.indices.forEach { i -> scope.launch { loadCell(i, demo) } }
    saveGrid()
    afterSettingsChange()
}

/** The grid saved last time, or the `grid` extra (RxC, a debug hook: each chart a different watchlist symbol; with
 *  `grid_sizes`, "0.7,0.3;0.3,0.7": the rows' shares, then each row's cells', as dragged dividers). */
fun ChartModel.restoreGrid(debug: String?, demo: Boolean, scope: CoroutineScope, sizes: String? = null) {
    if (debug != null) {
        val p = call(JSONObject().put("fn", "gridParse").put("text", debug))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return
        setPreset(p, demo, scope)
        val syms = rows.filter { !it.section }.map { it.symbol }
        for (i in 1 until minOf(cells.size, syms.size)) {
            commandOn(cells[i], JSONObject().put("cmd", "applyLayout").put("layout", JSONObject().put("symbol", syms[i])))
            scope.launch { loadCell(i, demo) }
        }
        if (sizes != null) { gridExtras.shares = gridSharesFor(preset, null, null, sizes); saveGrid(); refresh() }
        return
    }
    val f = File(filesDir, "grid.json")
    val g = readUser(f)?.let { runCatching { JSONObject(it) }.getOrNull() }
    if (g != null && (g.optJSONArray("cells")?.length() ?: 0) > 1) applySnapshot(g, false, demo, scope)
}

// MARK: Layouts

private val ChartModel.layoutsFile get() = File(filesDir, "layouts.json")
private fun ChartModel.layoutsText() = readUser(layoutsFile) ?: ""

fun ChartModel.editLayouts(op: JSONObject) {
    val r = call(JSONObject().put("fn", "layoutsApply").put("file", layoutsText()).put("op", op)) ?: return
    if (r != "null") writeUser(layoutsFile, JSONObject(JSONArray("[$r]").getString(0)).toString(2))
}

fun ChartModel.defaultLayout(): JSONObject {
    val h = Core.lib.cz_chart_new(0)
    val l = commandOn(h, JSONObject().put("cmd", "layout").put("name", "Default")) ?: JSONObject()
    Core.lib.cz_chart_free(h)
    return l.put("id", DEFAULT_LAYOUT_ID)
}

fun ChartModel.capture(name: String, includeSymbol: Boolean): JSONObject {
    val l = commandOn(handle, JSONObject().put("cmd", "layout").put("name", name).put("includeSymbol", includeSymbol)) ?: JSONObject()
    if (cells.size > 1) l.put("grid", snapshot())
    return l
}

fun ChartModel.applyLayout(l: JSONObject, demo: Boolean, scope: CoroutineScope) {
    l.optJSONObject("grid")?.let { applySnapshot(it, !l.has("symbol"), demo, scope) }
        ?: run { if (cells.size > 1) setPreset(JSONObject("""{"groups":[1],"columns":false}"""), demo, scope) }
    val before = commandOn(handle, JSONObject().put("cmd", "layout").put("includeSymbol", true))
    cmd("applyLayout", "layout" to l)
    val after = commandOn(handle, JSONObject().put("cmd", "layout").put("includeSymbol", true))
    afterSettingsChange()
    val missing = compares.optJSONArray("missing")?.length() ?: 0
    if (before?.optString("symbol") != after?.optString("symbol") || before?.optString("interval") != after?.optString("interval") || missing > 0) {
        after?.optString("interval")?.let { interval = it }
        scope.launch { load(null, null, demo) }
    }
}

/** The Layout menu: switch, save, save as, rename, delete, include the symbol. */
@Composable
fun LayoutMenu(model: ChartModel, demo: Boolean, expanded: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var ask by remember { mutableStateOf<Pair<String, String>?>(null) }
    val menu = remember(expanded) { call(JSONObject().put("fn", "layoutsMenu").put("file", readUser(File(model.filesDir, "layouts.json")) ?: ""))?.let { JSONObject(it) } ?: JSONObject() }
    val current = menu.optString("current", DEFAULT_LAYOUT_ID)
    val include = menu.optBoolean("includeSymbol")
    val file = readUser(File(model.filesDir, "layouts.json")) ?: ""
    fun get(id: String): JSONObject? = if (id == DEFAULT_LAYOUT_ID) model.defaultLayout() else call(JSONObject().put("fn", "layoutGet").put("file", file).put("id", id))?.let { runCatching { JSONObject(it) }.getOrNull() }
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss) {
        if (expanded) {
            val cur = get(current) ?: model.defaultLayout()
            val modified = call(JSONObject().put("fn", "sameSetup").put("a", commandOn(model.handle, JSONObject().put("cmd", "layout"))).put("b", cur)) != "true"
            val ls = menu.optJSONArray("layouts") ?: JSONArray()
            for (i in 0 until ls.length()) {
                val l = ls.getJSONObject(i)
                val id = l.getString("id")
                DropdownMenuItem(
                    text = { Text(l.getString("name") + if (id == current && modified) "  •" else "") },
                    leadingIcon = { CheckMark(id == current) },
                    onClick = { onDismiss(); model.editLayouts(JSONObject().put("op", "select").put("id", id)); get(id)?.let { model.applyLayout(it, demo, scope) } },
                )
            }
            HorizontalDivider()
            if (current != DEFAULT_LAYOUT_ID) DropdownMenuItem(text = { Text("Save") }, onClick = { onDismiss(); model.editLayouts(JSONObject().put("op", "save").put("id", current).put("layout", model.capture("", include))) })
            DropdownMenuItem(text = { Text("Save As…") }, onClick = { onDismiss(); ask = "saveAs" to "" })
            if (current != DEFAULT_LAYOUT_ID) {
                DropdownMenuItem(text = { Text("Rename…") }, onClick = { onDismiss(); ask = "rename" to cur.optString("name") })
                DropdownMenuItem(text = { Text("Delete") }, onClick = { onDismiss(); model.editLayouts(JSONObject().put("op", "delete").put("id", current)) })
            }
            DropdownMenuItem(
                text = { Text("Include Symbol") },
                trailingIcon = { Checkbox(checked = include, onCheckedChange = null) },
                onClick = { onDismiss(); model.editLayouts(JSONObject().put("op", "includeSymbol").put("on", !include)) },
            )
        }
    }
    ask?.let { (what, initial) ->
        NameDialog(if (what == "saveAs") "Save Layout As" else "Rename Layout", initial, onDismiss = { ask = null }) { name ->
            ask = null
            if (what == "saveAs") model.editLayouts(JSONObject().put("op", "saveAs").put("layout", model.capture(name, include)))
            else model.editLayouts(JSONObject().put("op", "rename").put("id", current).put("name", name))
        }
    }
}

/** The grid sheet: presets by number of charts, and what the charts follow. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun GridSheet(model: ChartModel, demo: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val groups = remember { call(JSONObject().put("fn", "gridPresets"))?.let { JSONArray(it) } ?: JSONArray() }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 28.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Charts", style = MaterialTheme.typography.titleLarge)
            for (gi in 0 until groups.length()) {
                val g = groups.getJSONObject(gi)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(g.getInt("count").toString(), Modifier.width(28.dp), style = MaterialTheme.typography.labelLarge)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        val ps = g.getJSONArray("presets")
                        for (pi in 0 until ps.length()) {
                            val p = ps.getJSONObject(pi).getJSONObject("preset")
                            val on = p.toString() == model.preset.toString()
                            OutlinedIconToggleButton(checked = on, onCheckedChange = { onDismiss(); model.setPreset(p, demo, scope) }, modifier = Modifier.size(width = 52.dp, height = 40.dp)) {
                                PresetIcon(p)
                            }
                        }
                    }
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 6.dp))
            Text("All Charts Follow", style = MaterialTheme.typography.titleSmall)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((key, label) in listOf("symbol" to "Symbol", "interval" to "Timeframe", "crosshair" to "Crosshair")) {
                    var on by remember { mutableStateOf(model.gridSync.optBoolean(key)) }
                    FilterChip(selected = on, onClick = {
                        on = !on
                        model.gridSync.put(key, on)
                        model.followActive(demo, scope)
                        model.saveGrid()
                    }, label = { Text(label) })
                }
            }
        }
    }
}

@Composable
private fun PresetIcon(p: JSONObject) {
    val color = LocalContentColor.current
    val frames = remember(p.toString()) {
        call(JSONObject().put("fn", "gridFrames").put("preset", p).put("w", 27).put("h", 19).put("gap", 2))?.let { JSONArray(it) } ?: JSONArray()
    }
    Canvas(Modifier.size(28.dp, 20.dp)) {
        val s = size.width / 28f
        for (i in 0 until frames.length()) {
            val r = frames.getJSONArray(i)
            drawRect(color, Offset((r.getDouble(0).toFloat() + 0.5f) * s, (r.getDouble(1).toFloat() + 0.5f) * s),
                Size((r.getDouble(2).toFloat() - 1f) * s, (r.getDouble(3).toFloat() - 1f) * s), style = Stroke(1.2f * s))
        }
    }
}
