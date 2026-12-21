package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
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

/** The row menu's entries: one per color (the current one ticked), Flag colors…, Unflag, Unflag all. */
@Composable
fun FlagMenuItems(model: ChartModel, symbol: String, close: () -> Unit, manage: () -> Unit) {
    val view = model.flagView
    val cur = view.optJSONObject("flags")?.optJSONObject(symbol.uppercase())?.optString("color")
    var open by remember { mutableStateOf(false) }
    DropdownMenuItem(text = { Text(if (open) "Flag" else "Flag…") }, onClick = { open = !open })
    if (open) {
        colorsOf(view).forEach { c ->
            val id = c.optString("id")
            DropdownMenuItem(
                text = { Text(c.optString("name")) },
                leadingIcon = { Box(Modifier.size(14.dp).background(hexColor(c.optString("hex")), CircleShape)) },
                trailingIcon = { if (id == cur) Icon(Icons.Filled.Check, contentDescription = "Current flag") },
                onClick = { close(); model.flagEdit(JSONObject().put("op", "set").put("symbol", symbol).put("color", id)) },
            )
        }
        DropdownMenuItem(text = { Text("Flag Colors…") }, onClick = { close(); manage() })
    }
    if (cur != null) DropdownMenuItem(text = { Text("Unflag") }, onClick = { close(); model.flagEdit(JSONObject().put("op", "clear").put("symbol", symbol)) })
    if (view.optInt("count") > 0) DropdownMenuItem(text = { Text("Unflag All") }, onClick = { close(); model.flagEdit(JSONObject().put("op", "clearAll")) })
}

/** The flag colors: the seven built in, the ones added (with Remove), a new one by its hex value, Reset to defaults. */
@Composable
fun FlagColorsDialog(model: ChartModel, onDismiss: () -> Unit) {
    var hex by remember { mutableStateOf("#FFD600") }
    var error by remember { mutableStateOf<String?>(null) }
    val colors = colorsOf(model.flagView)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Flag Colors") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                colors.forEach { c ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(Modifier.size(16.dp).background(hexColor(c.optString("hex")), CircleShape))
                        Text(c.optString("name"), Modifier.weight(1f))
                        if (c.optBoolean("custom")) {
                            IconButton(onClick = { error = model.flagEdit(JSONObject().put("op", "removeColor").put("color", c.optString("id"))) }) {
                                Icon(Icons.Filled.Delete, contentDescription = "Remove ${c.optString("name")} and its flags")
                            }
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.size(16.dp).background(runCatching { hexColor(hex) }.getOrDefault(Color.Gray), CircleShape))
                    OutlinedTextField(hex, { hex = it }, label = { Text("New color (#RRGGBB)") }, singleLine = true, modifier = Modifier.weight(1f))
                    TextButton(onClick = { error = model.flagEdit(JSONObject().put("op", "addColor").put("color", hex)) }) { Text("Add") }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Done") } },
        dismissButton = {
            TextButton(
                enabled = colors.any { it.optBoolean("custom") },
                onClick = {
                    colors.filter { it.optBoolean("custom") }.forEach { model.flagEdit(JSONObject().put("op", "removeColor").put("color", it.optString("id"))) }
                    error = null
                },
            ) { Text("Reset to Defaults") }
        },
    )
}
