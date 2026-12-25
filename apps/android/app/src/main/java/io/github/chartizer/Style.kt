package io.github.chartizer

import androidx.compose.material.icons.filled.Check
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
        Text(text)
        TextButton(onClick = { set(value + step) }, enabled = value < range.endInclusive) { Text("+") }
    }
}

@Composable
private fun PercentSlider(title: String, value: Float, range: ClosedFloatingPointRange<Float>, text: String, onValue: (Float) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(title, maxLines = 1, modifier = Modifier.widthIn(min = 110.dp))
        Slider(value, onValue, valueRange = range, modifier = Modifier.weight(1f).padding(horizontal = 8.dp))
        Text(text, modifier = Modifier.width(48.dp))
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
            Text(page.text("title"), style = MaterialTheme.typography.titleLarge)
            ThemePicker(model)
            HorizontalDivider()
            for (r in page.list("rows")) StyleRow(r, ::edit)
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                TextButton(onClick = { edit("reset", null) }) { Text(page.text("reset")) }
            }
        }
    }
}

@Composable
private fun StyleRow(r: JSONObject, edit: (String, Any?) -> Unit) {
    val id = r.text("id")
    val label = r.text("label")
    @Composable
    fun Swatch(c: JSONObject?) = Box(Modifier.width(44.dp)) { if (c != null) ColorChoice(c.text("color"), label) { edit(c.text("id"), it) } }
    when (r.text("kind")) {
        "choice" -> {
            var menu by remember { mutableStateOf(false) }
            val options = r.list("options")
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(label, modifier = Modifier.weight(1f))
                Box {
                    OutlinedButton(onClick = { menu = true }) { Text(options.firstOrNull { it.text("value") == r.text("value") }?.text("title") ?: "") }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        options.forEach { o ->
                            DropdownMenuItem(text = { Text(o.text("title")) }, onClick = { menu = false; edit(id, o.opt("value")) },
                                trailingIcon = { if (o.text("value") == r.text("value")) Icon(androidx.compose.material.icons.Icons.Filled.Check, null) })
                        }
                    }
                }
            }
        }
        "columns" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.weight(1f))
            for (k in listOf("up", "down")) Text(r.text(k), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.width(44.dp))
        }
        "part" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Switch(r.on("shown"), { edit(id, it) }, modifier = Modifier.padding(end = 12.dp))
            Swatch(r.optJSONObject("up"))
            Swatch(r.optJSONObject("down"))
        }
        "colors" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Swatch(r.optJSONObject("up").takeIf { r.on("enabled") })
            Swatch(r.optJSONObject("down").takeIf { r.on("enabled") })
        }
        "toggle" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            Switch(r.on("value"), { edit(id, it) })
        }
        "line" -> r.optJSONObject("width")?.let { w ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(label, modifier = Modifier.weight(1f))
                ColorChoice(r.text("color"), label) { edit(id, it) }
                Steps(w.text("text"), w.optDouble("value"), w.optDouble("min")..w.optDouble("max"), w.optDouble("step")) { edit(w.text("id"), it) }
            }
        }
        "percent" -> PercentSlider(label, r.optDouble("value").toFloat(), r.optDouble("min").toFloat()..r.optDouble("max").toFloat(), text = r.text("text")) { edit(id, it.toDouble()) }
        "tint" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, modifier = Modifier.weight(1f))
            if (r.on("custom")) TextButton(onClick = { edit(id, "") }) { Text(r.text("reset")) }
            ColorChoice(r.text("color"), label) { edit(id, it) }
        }
        "divider" -> HorizontalDivider()
    }
}
