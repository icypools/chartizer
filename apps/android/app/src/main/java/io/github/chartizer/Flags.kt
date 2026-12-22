package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import org.json.JSONObject

// Symbol flags: a colored marker at the left edge of a symbol's row in every watchlist, set from the row's long-press
// menu (the core's flags.rs; Prefs.kt reads and saves them).

private fun colorsOf(view: JSONObject): List<JSONObject> = view.optJSONArray("colors")?.let { a -> (0 until a.length()).map { a.getJSONObject(it) } } ?: emptyList()

/** The color of a symbol's flag, null without one. */
fun ChartModel.flagColor(symbol: String): Color? =
    flagView.optJSONObject("flags")?.optJSONObject(symbol.uppercase())?.optString("hex")?.takeIf { it.isNotEmpty() }?.let { hexColor(it) }

/** The marker a flagged row starts with. */
@Composable
fun FlagMarker(color: Color) {
    Box(Modifier.width(3.dp).height(22.dp).background(color, RoundedCornerShape(1.5.dp)))
}

/** The flag colors: the seven built in, the ones added (with Remove), a new one by its hex value, Reset to defaults. */
@Composable
fun FlagColorsDialog(model: ChartModel, onDismiss: () -> Unit) {
    var hex by remember { mutableStateOf("#FFD600") }
    var error by remember { mutableStateOf<String?>(null) }
    val colors = colorsOf(model.flagView)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("flagColors")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                colors.forEach { c ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(Modifier.size(16.dp).background(hexColor(c.optString("hex")), CircleShape))
                        Text(c.optString("name"), Modifier.weight(1f))
                        if (c.optBoolean("custom")) {
                            IconButton(onClick = { error = model.flagEdit(JSONObject().put("op", "removeColor").put("color", c.optString("id"))) }) {
                                Icon(Icons.Filled.Delete, contentDescription = w("removeFlagNamed", c.optString("name")))
                            }
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.size(16.dp).background(runCatching { hexColor(hex) }.getOrDefault(Color.Gray), CircleShape))
                    OutlinedTextField(hex, { hex = it }, label = { Text(w("newColorHex")) }, singleLine = true, modifier = Modifier.weight(1f))
                    TextButton(onClick = { error = model.flagEdit(JSONObject().put("op", "addColor").put("color", hex)) }) { Text(w("add")) }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(w("done")) } },
        dismissButton = {
            TextButton(
                enabled = colors.any { it.optBoolean("custom") },
                onClick = {
                    colors.filter { it.optBoolean("custom") }.forEach { model.flagEdit(JSONObject().put("op", "removeColor").put("color", it.optString("id"))) }
                    error = null
                },
            ) { Text(w("resetToDefaults")) }
        },
    )
}
