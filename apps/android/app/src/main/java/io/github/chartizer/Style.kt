package io.github.chartizer

import androidx.compose.material.icons.filled.Check
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import org.json.JSONObject

// Chart style settings (ChartTypes.swift ChartStyleSettings), from the chart type menu's "Style Settings…": the
// theme picker (Themes.kt), the chart type, candle parts and their colors, bars / baseline colors, black and white, line color and width, bar
// thickness, area fill, baseline level (the core's "chartStyle" / "setChartStyle", saved in chart.json as the Mac's
// chartStyle), and the extended-hours shading's color and opacity (prefs.json "chart.extHoursColor",
// "chart.extHoursOpacity", "chart.overnightOpacity"; an empty color is the theme's), with Reset to defaults.

/** A shipped default (Defaults.swift's value, from the core's prefs::shipped), found by its key at any depth. */
fun shipped(key: String): Any? {
    fun find(o: Any?): Any? = when (o) {
        is JSONObject -> if (o.has(key)) o.get(key) else o.keys().asSequence().firstNotNullOfOrNull { find(o.get(it)) }
        is org.json.JSONArray -> null
        else -> null
    }
    return find(call(JSONObject().put("fn", "swift.prefsDefaults"))?.let { runCatching { JSONObject(it) }.getOrNull() })
}

@Composable
private fun PercentSlider(title: String, value: Float, range: ClosedFloatingPointRange<Float>, steps: Int = 0, text: String, onValue: (Float) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(title, maxLines = 1, modifier = Modifier.widthIn(min = 110.dp))
        Slider(value, onValue, valueRange = range, steps = steps, modifier = Modifier.weight(1f).padding(horizontal = 8.dp))
        Text(text, fontFamily = FontFamily.Monospace, modifier = Modifier.width(48.dp))
    }
}

/** Color of the pre/post-market and overnight shading, the pre/post-market opacity and the overnight one (ExtendedHoursSettings). */
@Composable
fun ExtendedHoursSettings(model: ChartModel) {
    val p = model.prefs
    val color = p.optString("chart.extHoursColor")
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Extended Hours", modifier = Modifier.weight(1f))
        if (color.isNotEmpty()) TextButton(onClick = { model.setPref(JSONObject().put("chart.extHoursColor", "")) }) { Text("Theme Color") }
        else Text("Theme Color", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(end = 10.dp))
        ColorChoicePublic(color.ifEmpty { null }) { model.setPref(JSONObject().put("chart.extHoursColor", it)) }
    }
    val o = p.optDouble("chart.extHoursOpacity", 8.0).toFloat()
    PercentSlider("Opacity", o, 0f..40f, steps = 39, text = "${o.toInt()}%") { model.setPref(JSONObject().put("chart.extHoursOpacity", Math.round(it))) }
    val n = p.optDouble("chart.overnightOpacity", (shipped("overnightOpacity") as? Number)?.toDouble() ?: 12.0).toFloat()
    PercentSlider("Overnight", n, 0f..40f, steps = 39, text = "${n.toInt()}%") { model.setPref(JSONObject().put("chart.overnightOpacity", Math.round(it))) }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChartStyleSheet(model: ChartModel, onDismiss: () -> Unit) {
    // The core's chart style: `style` as saved, `applied` with the theme's colors (what the swatches show).
    var info by remember { mutableStateOf(model.cmd("chartStyle")?.let { JSONObject(it) } ?: JSONObject()) }
    fun set(o: JSONObject) {
        model.cmd("setChartStyle", "style" to o)?.let { info = JSONObject(it) }
        model.afterSettingsChange()
    }
    val st = info.optJSONObject("style") ?: JSONObject()
    val ap = info.optJSONObject("applied") ?: st
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("Chart Style", style = MaterialTheme.typography.titleLarge)
            ThemePicker(model)
            HorizontalDivider()
            // Type
            var typeMenu by remember { mutableStateOf(false) }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Type", modifier = Modifier.weight(1f))
                Box {
                    OutlinedButton(onClick = { typeMenu = true }) { Text(model.typeLabels.getOrNull(model.types.indexOf(st.optString("type", "Candles"))) ?: st.optString("type")) }
                    DropdownMenu(expanded = typeMenu, onDismissRequest = { typeMenu = false }) {
                        model.types.forEachIndexed { i, t ->
                            DropdownMenuItem(text = { Text(model.typeLabels[i]) }, trailingIcon = { if (t == st.optString("type")) Icon(androidx.compose.material.icons.Icons.Filled.Check, null) },
                                onClick = { typeMenu = false; set(JSONObject().put("type", t)) })
                        }
                    }
                }
            }
            // Candle parts: on / off with their up and down colors.
            Row(verticalAlignment = Alignment.CenterVertically) {
                Spacer(Modifier.weight(1f))
                Text("Up", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(44.dp))
                Text("Down", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(44.dp))
            }
            for ((title, show, up, down) in listOf(
                listOf("Body", "showBody", "upBody", "downBody"), listOf("Border", "showBorder", "upBorder", "downBorder"), listOf("Wick", "showWick", "upWick", "downWick"),
            )) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(title, modifier = Modifier.weight(1f))
                    Switch(st.optBoolean(show, true), { set(JSONObject().put(show, it)) }, modifier = Modifier.padding(end = 12.dp))
                    Box(Modifier.width(44.dp)) { ColorChoicePublic(ap.optString(up)) { set(JSONObject().put(up, it)) } }
                    Box(Modifier.width(44.dp)) { ColorChoicePublic(ap.optString(down)) { set(JSONObject().put(down, it)) } }
                }
            }
            val mono = st.optBoolean("monoBars", true)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Bars, Baseline", modifier = Modifier.weight(1f))
                Box(Modifier.width(44.dp)) { if (!mono) ColorChoicePublic(ap.optString("upColor")) { set(JSONObject().put("upColor", it)) } }
                Box(Modifier.width(44.dp)) { if (!mono) ColorChoicePublic(ap.optString("downColor")) { set(JSONObject().put("downColor", it)) } }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Black and White", modifier = Modifier.weight(1f))
                Switch(mono, { set(JSONObject().put("monoBars", it)) })
            }
            val lw = st.optDouble("lineWidth", 1.5)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Line", modifier = Modifier.weight(1f))
                ColorChoicePublic(ap.optString("lineColor")) { set(JSONObject().put("lineColor", it)) }
                TextButton(onClick = { set(JSONObject().put("lineWidth", (lw - 0.5).coerceAtLeast(0.5))) }, enabled = lw > 0.5) { Text("−") }
                Text("%.1f pt".format(lw), fontFamily = FontFamily.Monospace)
                TextButton(onClick = { set(JSONObject().put("lineWidth", (lw + 0.5).coerceAtMost(5.0))) }, enabled = lw < 5.0) { Text("+") }
            }
            for ((title, key, max) in listOf(Triple("Bar Thickness", "thickness", 1f), Triple("Area Fill", "areaOpacity", 0.6f), Triple("Baseline Level", "baselineLevel", 1f))) {
                val v = st.optDouble(key, 0.5).toFloat()
                PercentSlider(title, v, (if (key == "thickness") 0.1f else 0f)..max, text = "${Math.round(v * 100)}%") { set(JSONObject().put(key, it.toDouble())) }
            }
            HorizontalDivider()
            ExtendedHoursSettings(model)
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                TextButton(onClick = {
                    model.cmd("setChartStyle", "reset" to true)?.let { info = JSONObject(it) }
                    model.afterSettingsChange()
                    model.setPref(JSONObject().put("chart.extHoursColor", shipped("extHoursColor") ?: "").put("chart.extHoursOpacity", shipped("extHoursOpacity") ?: 8.0)
                        .put("chart.overnightOpacity", shipped("overnightOpacity") ?: 12.0))
                }) { Text("Reset to Defaults") }
            }
        }
    }
}
