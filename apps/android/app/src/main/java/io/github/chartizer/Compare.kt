package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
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

private val moveColors: JSONObject by lazy { call(JSONObject().put("fn", "moveColors"))?.let { JSONObject(it) } ?: JSONObject() }

/** The orange of small marks (a special dividend). */
val markColor: Color by lazy { hexColor(moveColors.optString("mark")) }

/** A move's green or red, the core's (format.rs `move_colors`); `flat` when it is neither. */
fun moveColor(dir: Int, flat: Color = Color.Gray): Color =
    if (dir > 0) hexColor(moveColors.optString("up")) else if (dir < 0) hexColor(moveColors.optString("down")) else flat

fun hexColor(hex: String): Color = runCatching { Color(android.graphics.Color.parseColor(hex.take(7))) }.getOrDefault(Color.Gray)

/** The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable". */
private fun changeText(c: JSONObject): String = c.optString("changeText")

/** Adds a compare symbol or formula and fetches its bars off the main thread. */
fun ChartModel.addCompare(sym: String, demo: Boolean, scope: kotlinx.coroutines.CoroutineScope): Boolean {
    val r = cmd("addCompare", "symbol" to sym)?.let { JSONObject(it) } ?: return false
    if (!r.optBoolean("added")) return false
    afterSettingsChange()
    scope.launch {
        Ci.io { loadChart(handle, "", "", demo, "compares") }
        afterSettingsChange()
    }
    return true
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
        title = { Text(w("compare")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = text, onValueChange = { text = it; bad = false }, singleLine = true, isError = bad,
                    label = { Text(w("symbolOrFormula")) }, placeholder = { Text(w("comparePrompt")) },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { submit() }),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(w("compareAbout"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                val list = model.compares.optJSONArray("compares")
                if (list != null) for (i in 0 until list.length()) {
                    val c = list.getJSONObject(i)
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        leadingContent = { Box(Modifier.size(10.dp).background(hexColor(c.optString("color")), CircleShape)) },
                        headlineContent = { Text(c.optString("display"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = { Text(changeText(c)) },
                        trailingContent = {
                            IconButton(onClick = { model.runMenu("remove:cmp:" + c.getString("symbol")) }) { Icon(Icons.Filled.Close, w("remove")) }
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = { submit() }) { Text(w("add")) } },
        dismissButton = {
            TextButton(onClick = { model.runMenu("clearCompares") }) { Text(w("removeAll")) }
        },
    )
}
