package io.github.chartizer

import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// Timeframes (TimeframePicker): the starred ones as chips, every timeframe in a sheet grouped Minutes … Months with a
// star each (prefs.json "tf.favorites"). A group's heading folds it ("tf.collapsed"); "Add Timeframe" at the end adds
// one of the person's own (any whole number of minutes, hours, days, weeks or months; "tf.custom"), removable. Scale switches (ScaleControls): % log invert ETH auto, saved with the chart.

/** The picker's groups, stars and current timeframe (Session::command "timeframes"); the last answer while a load holds the chart. */
@Composable
private fun rememberTimeframes(model: ChartModel): JSONObject {
    var tf by remember { mutableStateOf(JSONObject()) }
    LaunchedEffect(model.interval, model.prefs, model.active, model.loading) {
        model.cmd("timeframes")?.let { s -> runCatching { JSONObject(s) }.getOrNull()?.let { tf = it } }
    }
    return tf
}

/** Stars or unstars a timeframe and saves the favorites (every chart takes them). */
private fun ChartModel.toggleFavoriteTimeframe(name: String) {
    val r = cmd("toggleFavorite", "interval" to name)?.let { s -> runCatching { JSONObject(s) }.getOrNull() } ?: return
    if (r.optBoolean("changed")) setPref(JSONObject().put("tf.favorites", r.optJSONArray("favorites") ?: JSONArray()))
}

/** A picker edit (addTimeframe, removeTimeframe, toggleTimeframeGroup): saves the lists it answers; its error or null. */
private fun ChartModel.editTimeframes(name: String, vararg args: Pair<String, Any?>): String? {
    val r = cmd(name, *args)?.let { s -> runCatching { JSONObject(s) }.getOrNull() } ?: return w("timeframesFailed")
    if (r.has("error")) return r.optString("error")
    if (r.has("added") || r.optBoolean("changed")) {
        setPref(JSONObject().put("tf.favorites", r.optJSONArray("favorites") ?: JSONArray())
            .put("tf.custom", r.optJSONArray("custom") ?: JSONArray())
            .put("tf.collapsed", r.optJSONArray("collapsed") ?: JSONArray()))
    }
    return null
}

/** The core's chips (the starred timeframes and the current one), then the button opening the picker. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun TimeframeChips(model: ChartModel, onPick: (String) -> Unit, onMore: () -> Unit) {
    val tf = rememberTimeframes(model)
    // The core's chips: the starred timeframes and the current one, in order (the same on every platform).
    val shown = tf.optJSONArray("chips")?.let { a -> List(a.length()) { a.getJSONObject(it).optString("name") } } ?: emptyList()
    // The current timeframe's chip scrolled into view, as on the iPhone (a timeframe from the sheet is the last chip).
    val current = remember { androidx.compose.foundation.relocation.BringIntoViewRequester() }
    LaunchedEffect(model.interval, shown.size) { runCatching { current.bringIntoView() } }
    shown.forEach { iv ->
        val on = model.interval == iv
        FilterChip(selected = on, onClick = { if (iv != model.interval) onPick(iv) }, label = { Text(iv) },
            modifier = if (on) Modifier.bringIntoViewRequester(current) else Modifier)
    }
    AssistChip(onClick = onMore, label = { Text(w("more")) }, trailingIcon = { Icon(Icons.Filled.ArrowDropDown, w("allTimeframes"), Modifier.size(18.dp)) })
}

/** Every timeframe by group; a row switches the chart to it, its star adds it to the chips or takes it away. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimeframeSheet(model: ChartModel, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    val tf = rememberTimeframes(model)
    val groups = tf.optJSONArray("groups") ?: JSONArray()
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(w("timeframes"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        LazyColumn(Modifier.padding(bottom = 24.dp)) {
            for (g in 0 until groups.length()) {
                val group = groups.getJSONObject(g)
                val title = group.optString("title")
                val folded = group.optBoolean("collapsed")
                val ivs = group.optJSONArray("intervals") ?: JSONArray()
                val inside = (0 until ivs.length()).any { ivs.getJSONObject(it).optString("name") == model.interval }
                item(key = "h$title") {
                    // The heading folds its group; folded, it names the current timeframe when that is inside.
                    Row(
                        Modifier.fillMaxWidth().clickable(onClickLabel = w(if (folded) "showNamed" else "hideNamed", title)) { model.editTimeframes("toggleTimeframeGroup", "title" to title) }
                            .padding(start = 16.dp, top = 14.dp, bottom = 6.dp, end = 24.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(if (folded) Icons.Filled.KeyboardArrowRight else Icons.Filled.KeyboardArrowDown, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.primary)
                        Text(if (folded && inside) "$title · ${model.interval}" else title, style = MaterialTheme.typography.titleSmall,
                            color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 4.dp))
                    }
                }
                if (folded) continue
                for (i in 0 until ivs.length()) {
                    val iv = ivs.getJSONObject(i)
                    val name = iv.optString("name")
                    val starred = iv.optBoolean("starred")
                    item(key = "i$name") {
                        ListItem(
                            headlineContent = {
                                Text(iv.optString("long"), fontWeight = if (name == model.interval) FontWeight.SemiBold else FontWeight.Normal,
                                    color = if (name == model.interval) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
                            },
                            leadingContent = { Text(name, style = MaterialTheme.typography.labelLarge, modifier = Modifier.width(36.dp)) },
                            trailingContent = {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    if (iv.optBoolean("custom")) {
                                        IconButton(onClick = { model.editTimeframes("removeTimeframe", "interval" to name) }) { Icon(Icons.Filled.Delete, w("removeNamed", name)) }
                                    }
                                    IconButton(onClick = { model.toggleFavoriteTimeframe(name) }) {
                                        if (starred) Icon(Icons.Filled.Star, w("removeFromFavorites"), tint = MaterialTheme.colorScheme.primary)
                                        else Icon(Icons.Filled.StarBorder, w("addToFavorites"))
                                    }
                                }
                            },
                            modifier = Modifier.clickable { onPick(name) },
                        )
                    }
                }
            }
            item(key = "add") { AddTimeframeRow(model, tf.optJSONArray("units") ?: JSONArray()) }
        }
    }
}

/** "Add Timeframe": a count and a unit (minutes … months); the core says why when it refuses. */
@Composable
private fun AddTimeframeRow(model: ChartModel, units: JSONArray) {
    var count by remember { mutableStateOf("") }
    var unit by remember { mutableIntStateOf(0) }
    var error by remember { mutableStateOf<String?>(null) }
    val names = List(units.length()) { units.getJSONObject(it).optString("name") }
    val suffixes = List(units.length()) { units.getJSONObject(it).optString("suffix") }
    Column(Modifier.padding(horizontal = 24.dp, vertical = 12.dp)) {
        HorizontalDivider(Modifier.padding(bottom = 12.dp))
        Text(w("addTimeframe"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = count, onValueChange = { v -> count = v.filter { it.isDigit() }.take(4); error = null }, singleLine = true,
                label = { Text(w("timeframeCount")) }, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number), modifier = Modifier.width(120.dp),
            )
            Button(onClick = {
                error = model.editTimeframes("addTimeframe", "interval" to (count.ifEmpty { "0" } + suffixes.getOrElse(unit) { "m" }))
                if (error == null) count = ""
            }) { Text(w("add")) }
        }
        Row(Modifier.padding(top = 4.dp).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            names.forEachIndexed { k, n -> FilterChip(selected = unit == k, onClick = { unit = k; error = null }, label = { Text(n) }) }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 6.dp)) }
    }
}

/** One scale switch (`log`, `percent`, `inverted`, `autoScale`, `eth`); ETH saves prefs and reloads intraday bars. */
fun ChartModel.setScaleOption(key: String, on: Boolean, demo: Boolean, scope: CoroutineScope) {
    val r = cmd("setScale", key to on)?.let { s -> runCatching { JSONObject(s) }.getOrNull() } ?: return
    if (r.optBoolean("prefs")) setPref(JSONObject().put("chart.eth", r.optBoolean("eth")))
    afterSettingsChange() // saves chart.json (logScale, percentScale, inverted, autoScale) and redraws
    if (r.optBoolean("reload")) scope.launch { load(null, null, demo) }
}

/** % log invert ETH (when the symbol has extended hours) auto, as toggle chips; selected = on. */
@Composable
fun ScaleChips(model: ChartModel, demo: Boolean) {
    val scope = rememberCoroutineScope()
    val s = model.scale
    val items = buildList {
        add(Triple("percent", "%", s.optBoolean("percent")))
        add(Triple("log", "log", s.optBoolean("log")))
        add(Triple("inverted", "invert", s.optBoolean("inverted")))
        if (s.optBoolean("ethApplies")) add(Triple("eth", "ETH", s.optBoolean("eth")))
        add(Triple("autoScale", "auto", s.optBoolean("autoScale", true)))
    }
    items.forEach { (key, label, on) ->
        FilterChip(selected = on, onClick = { model.setScaleOption(key, !on, demo, scope) }, label = { Text(label) })
    }
}

/** Debug hooks: a finger down at (x, y) moved `dy` points; what it held. */
fun ChartModel.dragAxis(x: Double, y: Double, dy: Double): String? {
    val on = ask("pointerDown", "x" to x, "y" to y, "touch" to true)?.optString("on")
    ask("pointerMove", "x" to x, "y" to y + dy)
    ask("pointerUp")
    return on
}

/** Debug hook `scale=invert,log,percent,noauto,stretch` (after the load; stretch drags the price axis by 120 points). */
suspend fun ChartModel.applyScaleHook(spec: String, demo: Boolean, scope: CoroutineScope) {
    Ci.delay(600) // a first draw gives the chart its size
    for (w in spec.split(",").map { it.trim().lowercase() }) {
        when (w) {
            "invert", "inverted" -> setScaleOption("inverted", true, demo, scope)
            "log" -> setScaleOption("log", true, demo, scope)
            "percent", "pct" -> setScaleOption("percent", true, demo, scope)
            "noauto" -> setScaleOption("autoScale", false, demo, scope)
            "stretch" -> {
                val f = lastFrames.getOrNull(active) ?: continue
                dragAxis((f[2] - 10f).toDouble(), (f[3] / 2f).toDouble(), 120.0)
                afterSettingsChange()
            }
        }
    }
}
