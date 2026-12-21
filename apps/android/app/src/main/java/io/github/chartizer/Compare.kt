package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject

fun hexColor(hex: String): Color = runCatching { Color(android.graphics.Color.parseColor(hex.take(7))) }.getOrDefault(Color.Gray)

/** The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable". */
private fun changeText(c: JSONObject): String = c.optString("changeText")

/** Adds a compare symbol or formula and fetches its bars off the main thread. */
fun ChartModel.addCompare(sym: String, demo: Boolean, scope: kotlinx.coroutines.CoroutineScope): Boolean {
    val r = cmd("addCompare", "symbol" to sym)?.let { JSONObject(it) } ?: return false
    if (!r.optBoolean("added")) return false
    afterSettingsChange()
    scope.launch {
        Ci.io { lock.withLock { Core.take(Core.lib.cz_chart_command(handle, JSONObject().put("cmd", "loadCompares").put("demo", demo).toString())) } }
        afterSettingsChange()
    }
    return true
}

/** Chips under the legend: each compare's color, change over the visible bars, and remove. */
@Composable
fun CompareChips(model: ChartModel) {
    val list = model.compares.optJSONArray("compares") ?: return
    if (list.length() == 0) return
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (i in 0 until list.length()) {
            val c = list.getJSONObject(i)
            val color = hexColor(c.optString("color"))
            InputChip(
                selected = false, onClick = {},
                label = { Text(c.optString("display"), color = color, fontWeight = FontWeight.SemiBold); Spacer(Modifier.width(6.dp)); Text(changeText(c)) },
                leadingIcon = { Box(Modifier.size(8.dp).background(color, CircleShape)) },
                trailingIcon = {
                    IconButton(onClick = { model.cmd("removeCompare", "symbol" to c.getString("symbol")); model.afterSettingsChange() }, modifier = Modifier.size(20.dp)) {
                        Icon(Icons.Filled.Close, "Remove ${c.optString("display")}", Modifier.size(16.dp))
                    }
                },
                modifier = Modifier.height(30.dp),
            )
        }
    }
}

/** The Compare dialog: a symbol or formula field, and the compares with remove buttons. */
@Composable
fun CompareDialog(model: ChartModel, demo: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var text by remember { mutableStateOf("") }
    var bad by remember { mutableStateOf(false) }
    fun submit() { if (model.addCompare(text, demo, scope)) text = "" else bad = text.isNotBlank() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Compare") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = text, onValueChange = { text = it; bad = false }, singleLine = true, isError = bad,
                    label = { Text("Symbol or Formula") }, placeholder = { Text("QQQ or AAPL/MSFT") },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { submit() }),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text("Drawn in % from the first visible bar. Formulas take + − × ÷ and parentheses.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                val list = model.compares.optJSONArray("compares")
                if (list != null) for (i in 0 until list.length()) {
                    val c = list.getJSONObject(i)
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        leadingContent = { Box(Modifier.size(10.dp).background(hexColor(c.optString("color")), CircleShape)) },
                        headlineContent = { Text(c.optString("display"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = { Text(changeText(c)) },
                        trailingContent = {
                            IconButton(onClick = { model.cmd("removeCompare", "symbol" to c.getString("symbol")); model.afterSettingsChange() }) { Icon(Icons.Filled.Close, "Remove") }
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = { submit() }) { Text("Add") } },
        dismissButton = {
            TextButton(onClick = { model.cmd("clearCompares"); model.afterSettingsChange() }) { Text("Remove All") }
        },
    )
}
