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
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

// What a tap selected on the chart gets a bar with its menu and Remove; the price chart's visual order can be changed
// (Visual Order and Arrange All, front to back). The items are the core's (menus.rs, menu_run.rs).

fun ChartModel.selectSeries(key: String?) {
    cmd("selectSeries", "key" to (key ?: JSONObject.NULL))
    selectedSeries = key
    refresh()
}

/** The name the legend gives it: "8 MAs", "VWAP Session", "Compare MSFT", "Volume", an indicator's name. */
fun ChartModel.seriesTitle(key: String): String = cmd("seriesTitle", "key" to key)?.let { JSONObject(it).optString("title") } ?: key

/** A legend line's menu (menus.rs `legend`). */
fun ChartModel.legendMenu(key: String): JSONArray =
    ask("legendMenu", "key" to key)?.optJSONArray("items") ?: JSONArray()

/** The chart's menu (menus.rs `chart`) at the crosshair. Arrange All is a sheet of its own here (ArrangeAllSheet):
 *  its submenu becomes an item that opens it. */
fun ChartModel.chartMenu(): JSONArray {
    val items = ask("chartMenu")?.optJSONArray("items") ?: JSONArray()
    for (i in 0 until items.length()) items.getJSONObject(i).takeIf { it.optString("id") == "arrange" }?.apply { remove("items"); put("icon", "layers") }
    return items
}

/** Runs an item of the chart's menu, a legend line's (`key`) or the indicator picker by its id (the core's
 *  menu_run.rs), and saves, loads and shows what it changed. The answer: the settings to open ("ma", "st:<id>"). */
fun ChartModel.runMenu(id: String, key: String = ""): String? {
    val r = ask("runMenu", "id" to id, "key" to key) ?: return null
    if (!r.isNull("open")) return r.optString("open")
    r.optJSONObject("view")?.let { afterPointer(it); return null }
    r.optJSONObject("prefs")?.let { setPref(it) }
    selectedSeries = ask("selection")?.let { if (it.isNull("series")) null else it.optString("series") }
    afterSettingsChange()
    if (r.optBoolean("extras")) loadExtrasLater()
    return null
}

/** The selection's bar over the chart: its name, its legend menu (menus.rs `legend`: Settings…, Hide, Visual Order,
 *  Arrange All, Remove), Remove and Deselect. `onSettings(key)` opens its settings. */
@Composable
fun SelectionBar(model: ChartModel, modifier: Modifier = Modifier, onSettings: (String) -> Unit) {
    val key = model.selectedSeries ?: return
    val title = remember(key, model.version) { model.seriesTitle(key) }
    var more by remember { mutableStateOf(false) }
    Surface(modifier, shape = MaterialTheme.shapes.extraLarge, tonalElevation = 4.dp, shadowElevation = 3.dp) {
        Row(Modifier.padding(horizontal = 12.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.widthIn(max = 160.dp))
            TextButton(onClick = { model.runMenu("remove:$key") }) {
                Icon(Icons.Filled.Delete, null)
                Spacer(Modifier.width(4.dp))
                Text(w("remove"))
            }
            Box {
                IconButton(onClick = { more = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                    val items = remember(key, model.version, more) { model.legendMenu(key) }
                    CoreMenuItems(items, close = { more = false }, run = { id -> model.runMenu(id, key)?.let(onSettings) })
                }
            }
            IconButton(onClick = { model.selectSeries(null) }) { Icon(Icons.Filled.Close, w("deselect")) }
        }
    }
}

private fun moveIcon(mv: String) = when (mv) {
    "front" -> Icons.Filled.FlipToFront
    "forward" -> Icons.Filled.KeyboardArrowUp
    "backward" -> Icons.Filled.KeyboardArrowDown
    else -> Icons.Filled.FlipToBack
}

/** The chart menu's "Arrange All (Front to Back)" as a dialog: everything on the price chart with its moves. */
@Composable
fun ArrangeAllSheet(model: ChartModel, onDismiss: () -> Unit) {
    var tick by remember { mutableIntStateOf(0) }
    val rows = remember(tick, model.version) {
        model.ask("chartMenu")?.optJSONArray("items").objects().firstOrNull { it.optString("id") == "arrange" }?.optJSONArray("items").objects()
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = onDismiss) { Text(w("done")) } },
        dismissButton = {
            rows.firstOrNull { it.optString("id") == "layerReset" }?.let { r ->
                TextButton(onClick = { model.runMenu("layerReset"); tick++ }) { Text(r.optString("label")) }
            }
        },
        title = { Text(w("arrangeAll")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (r in rows.filter { it.has("items") }) Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(r.optString("label"), Modifier.weight(1f), maxLines = 1)
                    for (m in r.optJSONArray("items").objects()) {
                        val id = m.optString("id")
                        IconButton(enabled = m.optBoolean("enabled"), onClick = { model.runMenu(id); tick++ }) { Icon(moveIcon(id.split(":")[1]), m.optString("label")) }
                    }
                }
            }
        },
    )
}
