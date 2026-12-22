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
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject

private val moveColors: JSONObject by lazy { callJson(JSONObject().put("fn", "moveColors")) ?: JSONObject() }

/** The orange of small marks (a special dividend). */
val markColor: Color by lazy { hexColor(moveColors.optString("mark")) }

/** A move's green or red, the core's (format.rs `move_colors`); `flat` when it is neither. */
fun moveColor(dir: Int, flat: Color = Color.Gray): Color =
    if (dir > 0) hexColor(moveColors.optString("up")) else if (dir < 0) hexColor(moveColors.optString("down")) else flat

/** One of the core's "#RRGGBB" colors; gray when there is none. */
fun hexColor(hex: String?): Color = runCatching { Color(android.graphics.Color.parseColor(hex!!.take(7))) }.getOrDefault(Color.Gray)

/** The colors offered first where one is picked. */
val swatches: List<String> by lazy { moveColors.optJSONArray("swatches")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList() }

/** Adds a compare symbol or formula and fetches its bars off the main thread; the reason when the core refuses it. */
fun ChartModel.addCompare(sym: String, demo: Boolean, scope: kotlinx.coroutines.CoroutineScope): String? {
    val r = ask("addCompare", "symbol" to sym) ?: return null
    if (!r.optBoolean("added")) return if (r.isNull("problem")) null else r.optString("problem")
    afterSettingsChange()
    scope.launch {
        Ci.io { loadChart(handle, "", "", demo, "compares") }
        afterSettingsChange()
    }
    return null
}

/** The Compare dialog: a symbol or formula field, and the compares with remove buttons. */
@Composable
fun CompareDialog(model: ChartModel, demo: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var text by remember { mutableStateOf("") }
    var why by remember { mutableStateOf<String?>(null) }
    fun submit() { why = model.addCompare(text, demo, scope); if (why == null) text = "" }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("compare")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = text, onValueChange = { text = it; why = null }, singleLine = true, isError = why != null,
                    label = { Text(w("symbolOrFormula")) }, placeholder = { Text(w("comparePrompt")) },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { submit() }),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(why ?: w("compareAbout"), style = MaterialTheme.typography.bodySmall, color = if (why == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
                val list = model.compares.optJSONArray("compares")
                if (list != null) for (i in 0 until list.length()) {
                    val c = list.getJSONObject(i)
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        leadingContent = { Box(Modifier.size(10.dp).background(hexColor(c.optString("color")), CircleShape)) },
                        headlineContent = { Text(c.optString("display"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = { Text(c.optString("changeText")) },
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
