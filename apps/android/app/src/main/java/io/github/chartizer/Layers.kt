package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FlipToBack
import androidx.compose.material.icons.filled.FlipToFront
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

// Lines, volume, profiles and panes can be tapped and removed, and the price chart's visual order changed (ChartView:
// a tap selects the line under it, drawn stronger; on the phone the selection gets a Remove bar; Visual order and
// Arrange all, front to back). The hit test and the order are the core's (seriesAt, paneAt, layers, moveLayer).

/** The four moves, in the Mac's words. */
val layerMoves = listOf("front" to "Bring to Front", "forward" to "Bring Forward", "backward" to "Send Backward", "back" to "Send to Back")

fun ChartModel.layers(): JSONObject = cmd("layers")?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

/** A tap that hit no drawing: the indicator pane, else the line, volume or profile under it, selected (or nothing). */
fun ChartModel.selectSeriesAt(x: Double, y: Double) {
    val pane = cmd("paneAt", "x" to x, "y" to y)?.let { JSONObject(it) }?.let { if (it.isNull("key")) null else it.optString("key") }
    val key = pane ?: cmd("seriesAt", "x" to x, "y" to y)?.let { JSONObject(it) }?.let { if (it.isNull("key")) null else it.optString("key") }
    selectSeries(key)
}

fun ChartModel.selectSeries(key: String?) {
    cmd("selectSeries", "key" to (key ?: JSONObject.NULL))
    selectedSeries = key
    refresh()
}

/** The name the legend gives it: "8 MAs", "VWAP Session", "Compare MSFT", "Volume", an indicator's name. */
fun ChartModel.seriesTitle(key: String): String {
    val items = layers().optJSONArray("items") ?: JSONArray()
    for (i in 0 until items.length()) items.getJSONObject(i).let { if (it.optString("key") == key) return it.optString("title") }
    if (key.startsWith("st:")) {
        val st = cmd("studies")?.let { runCatching { JSONArray(it) }.getOrNull() } ?: JSONArray()
        for (i in 0 until st.length()) st.getJSONObject(i).let { if (it.optString("id") == key.removePrefix("st:")) return it.optString("kind") }
    }
    if (key.startsWith("ma:")) return "Moving average"
    return key.removePrefix("cmp:")
}

/** Removes it (the volume and the moving averages are indicators: removed too), saving the chart and, when it was
 *  hidden, prefs.json. */
fun ChartModel.removeSeries(key: String) {
    val r = cmd("removeSeries", "key" to key)?.let { JSONObject(it) } ?: return
    selectedSeries = null
    if (r.optBoolean("prefs")) setPref(JSONObject().put("chart.hidden", hiddenNow()))
    afterSettingsChange()
}

private fun ChartModel.hiddenNow(): JSONArray =
    commandOn(handle, JSONObject().put("cmd", "prefs"))?.optJSONArray("chart.hidden") ?: JSONArray()

/** prefs.json "chart.hidden" from the chart's (after a built-in indicator was removed). */
fun ChartModel.syncHiddenPref() = setPref(JSONObject().put("chart.hidden", hiddenNow()))

/** Shows or hides a built-in indicator ("ma", "volume"), saved in prefs.json "chart.hidden". */
fun ChartModel.setBuiltinShown(key: String, shown: Boolean) {
    val now = hiddenNow()
    val next = JSONArray((0 until now.length()).map { now.getString(it) }.filter { it != key } + if (shown) emptyList() else listOf(key))
    setPref(JSONObject().put("chart.hidden", next))
    afterSettingsChange()
}

/** A move ("front", "forward", "backward", "back"), or Reset order; saved in prefs.json chart.layers. */
fun ChartModel.moveLayer(key: String?, move: String?) {
    val o = if (key == null) JSONObject().put("cmd", "moveLayer").put("reset", true) else JSONObject().put("cmd", "moveLayer").put("key", key).put("move", move)
    val r = commandOn(handle, o) ?: return
    if (r.optBoolean("ok")) setPref(JSONObject().put("chart.layers", r.optJSONArray("layers") ?: JSONArray()))
}

/** The chart's menu (menus.rs `chart`) at the crosshair. Arrange All is a sheet of its own here (ArrangeAllSheet):
 *  its submenu becomes an item that opens it. */
fun ChartModel.chartMenu(): JSONArray {
    val items = cmd("chartMenu")?.let { runCatching { JSONObject(it).optJSONArray("items") }.getOrNull() } ?: JSONArray()
    for (i in 0 until items.length()) items.getJSONObject(i).takeIf { it.optString("id") == "arrange" }?.apply { remove("items"); put("icon", "layers") }
    return items
}

/** Runs a chart-menu item by its id ("layer:<move>:<key>", "remove:<key>", "anchorVwap:<time>" carry their argument). */
fun ChartModel.runChartMenu(id: String) {
    val head = id.substringBefore(':')
    val arg = id.substringAfter(':', "")
    when (head) {
        "deleteDrawing" -> { cmd("deleteSelected"); afterSettingsChange() }
        "layer" -> moveLayer(arg.substringAfter(':'), arg.substringBefore(':'))
        "layerReset" -> moveLayer(null, null)
        "remove" -> removeSeries(arg)
        "resetView" -> { edit { Core.lib.cz_chart_reset_view(it) }; saveZoom() }
        "anchorVwap" -> menuTool("add_indicator", JSONObject().put("name", "VWAP").put("anchor", arg))
        "priceUp", "priceDown" -> menuTool("move_pane", JSONObject().put("id", "price").put("direction", if (head == "priceUp") "up" else "down"))
        "clearCompares" -> { cmd("clearCompares"); afterSettingsChange() }
    }
}

/** The selection's bar over the chart: its name, Visual order, Remove and Deselect. */
@Composable
fun SelectionBar(model: ChartModel, modifier: Modifier = Modifier) {
    val key = model.selectedSeries ?: return
    val title = remember(key, model.version) { model.seriesTitle(key) }
    var order by remember { mutableStateOf(false) }
    Surface(modifier, shape = MaterialTheme.shapes.extraLarge, tonalElevation = 4.dp, shadowElevation = 3.dp) {
        Row(Modifier.padding(horizontal = 12.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.widthIn(max = 160.dp))
            val inOrder = remember(key, model.version) { model.layers().optJSONArray("items")?.let { a -> (0 until a.length()).any { a.getJSONObject(it).optString("key") == key || (key.startsWith("ma:") && a.getJSONObject(it).optString("key") == "ma") } } == true }
            if (inOrder) Box {
                IconButton(onClick = { order = true }) { Icon(Icons.Filled.Layers, "Visual order") }
                VisualOrderMenu(model, if (key.startsWith("ma:")) "ma" else key, order) { order = false }
            }
            TextButton(onClick = { model.removeSeries(key) }) {
                Icon(Icons.Filled.Delete, null)
                Spacer(Modifier.width(4.dp))
                Text("Remove")
            }
            IconButton(onClick = { model.selectSeries(null) }) { Icon(Icons.Filled.Close, "Deselect") }
        }
    }
}

/** "Visual order: <item>": the four moves (those it can make), and Reset order when the order was changed. */
@Composable
fun VisualOrderMenu(model: ChartModel, key: String, open: Boolean, onDismiss: () -> Unit) {
    if (!open) return
    val l = model.layers()
    val items = l.optJSONArray("items") ?: JSONArray()
    val item = (0 until items.length()).map { items.getJSONObject(it) }.firstOrNull { it.optString("key") == key } ?: return
    DropdownMenu(expanded = true, onDismissRequest = onDismiss) {
        Text("Visual order: ${item.optString("title")}", style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
        for ((mv, name) in layerMoves) {
            DropdownMenuItem(text = { Text(name) }, leadingIcon = { Icon(moveIcon(mv), null) }, enabled = item.optJSONObject("moves")?.optBoolean(mv) == true,
                onClick = { onDismiss(); model.moveLayer(key, mv) })
        }
        if (l.optBoolean("custom")) {
            HorizontalDivider()
            DropdownMenuItem(text = { Text("Reset Order") }, onClick = { onDismiss(); model.moveLayer(null, null) })
        }
    }
}

private fun moveIcon(mv: String) = when (mv) {
    "front" -> Icons.Filled.FlipToFront
    "forward" -> Icons.Filled.KeyboardArrowUp
    "backward" -> Icons.Filled.KeyboardArrowDown
    else -> Icons.Filled.FlipToBack
}

/** "Arrange All (Front to Back)": everything on the price chart with its moves; the selected item is marked. */
@Composable
fun ArrangeAllSheet(model: ChartModel, onDismiss: () -> Unit) {
    var tick by remember { mutableIntStateOf(0) }
    val l = remember(tick, model.version) { model.layers() }
    val items = l.optJSONArray("items") ?: JSONArray()
    val marked = model.selectedSeries?.let { if (it.startsWith("ma:")) "ma" else it }
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = onDismiss) { Text("Done") } },
        dismissButton = { if (l.optBoolean("custom")) TextButton(onClick = { model.moveLayer(null, null); tick++ }) { Text("Reset Order") } },
        title = { Text("Arrange All (Front to Back)") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (i in 0 until items.length()) {
                    val it = items.getJSONObject(i)
                    val key = it.optString("key")
                    val moves = it.optJSONObject("moves") ?: JSONObject()
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text((if (key == marked) "✓ " else "") + it.optString("title"), Modifier.weight(1f), maxLines = 1)
                        for ((mv, name) in layerMoves) {
                            IconButton(enabled = moves.optBoolean(mv), onClick = { model.moveLayer(key, mv); tick++ }) { Icon(moveIcon(mv), name) }
                        }
                    }
                }
            }
        },
    )
}
