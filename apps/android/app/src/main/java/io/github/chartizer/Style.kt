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
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** A choice of a few, side by side; `check` false leaves the check mark out, for long names. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Segments(names: List<String>, picked: Int, modifier: Modifier = Modifier.fillMaxWidth(), size: TextUnit = TextUnit.Unspecified, check: Boolean = true, onPick: (Int) -> Unit) {
    SingleChoiceSegmentedButtonRow(modifier) {
        names.forEachIndexed { i, name ->
            SegmentedButton(i == picked, { onPick(i) }, SegmentedButtonDefaults.itemShape(i, names.size), icon = { if (check) SegmentedButtonDefaults.Icon(i == picked) }) {
                Text(name, fontSize = size, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A number stepped by two buttons around its text. */
@Composable
fun Steps(text: String, value: Double, range: ClosedFloatingPointRange<Double>, step: Double, set: (Double) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        TextButton(onClick = { set(value - step) }, enabled = value > range.start) { Text("−") }
        Text(text, fontFamily = FontFamily.Monospace)
        TextButton(onClick = { set(value + step) }, enabled = value < range.endInclusive) { Text("+") }
    }
}

@Composable
private fun PercentSlider(title: String, value: Float, range: ClosedFloatingPointRange<Float>, text: String, onValue: (Float) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(title, maxLines = 1, modifier = Modifier.widthIn(min = 110.dp))
        Slider(value, onValue, valueRange = range, modifier = Modifier.weight(1f).padding(horizontal = 8.dp))
        Text(text, fontFamily = FontFamily.Monospace, modifier = Modifier.width(48.dp))
    }
}

/** The chart style sheet: the theme picker, then the core's rows (style_ui.rs) with Material controls. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChartStyleSheet(model: ChartModel, onDismiss: () -> Unit) {
    val page = remember(model.version) { model.ask("stylePage") ?: JSONObject() }
    fun edit(row: String, value: Any?) { model.edit("styleEdit", "row" to row, "value" to value) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(page.optString("title"), style = MaterialTheme.typography.titleLarge)
            ThemePicker(model)
            HorizontalDivider()
            val rows = page.optJSONArray("rows") ?: org.json.JSONArray()
            for (i in 0 until rows.length()) StyleRow(rows.getJSONObject(i), ::edit)
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                TextButton(onClick = { edit("reset", null) }) { Text(page.optString("reset")) }
            }
        }
    }
}

@Composable
private fun StyleRow(r: JSONObject, edit: (String, Any?) -> Unit) {
    val id = r.optString("id")
    val label = r.optString("label")
    @Composable
    fun Swatch(c: JSONObject?) = Box(Modifier.width(44.dp)) { if (c != null) ColorChoice(c.optString("color"), label) { edit(c.optString("id"), it) } }
    when (r.optString("kind")) {
        "choice" -> {
            var menu by remember { mutableStateOf(false) }
            val options = r.optJSONArray("options").let { a -> List(a?.length() ?: 0) { a!!.getJSONObject(it) } }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(label, modifier = Modifier.weight(1f))
                Box {
                    OutlinedButton(onClick = { menu = true }) { Text(options.firstOrNull { it.optString("value") == r.optString("value") }?.optString("title") ?: "") }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        options.forEach { o ->
                            DropdownMenuItem(text = { Text(o.optString("title")) }, onClick = { menu = false; edit(id, o.opt("value")) },
                                trailingIcon = { if (o.optString("value") == r.optString("value")) Icon(androidx.compose.material.icons.Icons.Filled.Check, null) })
                        }
                    }
                }
            }
        }
        "columns" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.weight(1f))
            for (k in listOf("up", "down")) Text(r.optString(k), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(44.dp))
        }
        "part" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Switch(r.optBoolean("shown"), { edit(id, it) }, modifier = Modifier.padding(end = 12.dp))
            Swatch(r.optJSONObject("up"))
            Swatch(r.optJSONObject("down"))
        }
        "colors" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Swatch(r.optJSONObject("up").takeIf { r.optBoolean("enabled") })
            Swatch(r.optJSONObject("down").takeIf { r.optBoolean("enabled") })
        }
        "toggle" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Switch(r.optBoolean("value"), { edit(id, it) })
        }
        "line" -> r.optJSONObject("width")?.let { w ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(label, modifier = Modifier.weight(1f))
                ColorChoice(r.optString("color"), label) { edit(id, it) }
                Steps(w.optString("text"), w.optDouble("value"), w.optDouble("min")..w.optDouble("max"), w.optDouble("step")) { edit(w.optString("id"), it) }
            }
        }
        "percent" -> PercentSlider(label, r.optDouble("value").toFloat(), r.optDouble("min").toFloat()..r.optDouble("max").toFloat(), text = r.optString("text")) { edit(id, it.toDouble()) }
        "tint" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            if (r.optBoolean("custom")) TextButton(onClick = { edit(id, "") }) { Text(r.optString("reset")) }
            ColorChoice(r.optString("color"), label) { edit(id, it) }
        }
        "divider" -> HorizontalDivider()
    }
}
