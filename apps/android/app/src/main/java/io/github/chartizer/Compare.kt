package io.github.chartizer

import kotlinx.coroutines.MainScope
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject

private val moveColors: JSONObject by lazy { callJson(JSONObject().put("fn", "moveColors")) ?: JSONObject() }

/** The orange of small marks (a special dividend). */
val markColor: Color by lazy { hexColor(moveColors.optString("mark")) }

/** The orange of something that needs a look. */
val warnColor: Color by lazy { hexColor(moveColors.optString("warn")) }

/** A move's green or red, the core's (format.rs `move_colors`); `flat` when it is neither (the text's own when not given). */
fun moveColor(dir: Int, flat: Color = Color.Unspecified): Color =
    if (dir > 0) hexColor(moveColors.optString("up")) else if (dir < 0) hexColor(moveColors.optString("down")) else flat

/** One of the core's "#RRGGBB" colors; gray when there is none. */
fun hexColor(hex: String?): Color = runCatching { Color(android.graphics.Color.parseColor(hex!!.take(7))) }.getOrDefault(Color.Gray)

/** The colors offered first where one is picked. */
val swatches: List<String> by lazy { moveColors.optJSONArray("swatches")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList() }

/** Adds a compare symbol or formula and fetches its bars off the main thread; the reason when the core refuses it. */
fun ChartModel.addCompare(sym: String, demo: Boolean): String? {
    val r = ask("addCompare", "symbol" to sym) ?: return null
    if (!r.optBoolean("added")) return if (r.isNull("problem")) null else r.optString("problem")
    afterSettingsChange()
    val h = handle
    // (The screen it was picked on may close.)
    MainScope().launch {
        Ci.io { loadChart(h, "", "", demo, "compares") }
        afterSettingsChange()
    }
    return null
}

/** The Compare dialog: a symbol or formula field with suggestions, and the compares with remove buttons. */
@Composable
fun CompareDialog(model: ChartModel, demo: Boolean, onDismiss: () -> Unit) {
    var text by remember { mutableStateOf("") }
    var why by remember { mutableStateOf<String?>(null) }
    val view = searchView(model, text)
    val list = model.compares.optJSONArray("compares").objects()
    fun add(sym: String) { why = model.addCompare(sym, demo); if (why == null) text = "" }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("compare")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SymbolField(model, text, { text = it; why = null }, view, w("comparePrompt"), wrong = why != null, pick = ::add)
                Text(why ?: w("compareAbout"), style = MaterialTheme.typography.bodySmall, color = if (why == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error)
                for (c in list) {
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        leadingContent = { Box(Modifier.size(10.dp).background(hexColor(c.optString("color")), CircleShape)) },
                        headlineContent = { Text(c.optString("display"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = {
                            Column {
                                Text(c.optString("changeText"))
                                // Why there is no line for it.
                                if (!c.isNull("error")) Text(c.optString("error"), color = MaterialTheme.colorScheme.error)
                            }
                        },
                        trailingContent = {
                            IconButton(onClick = { model.runMenu("remove:cmp:" + c.getString("symbol")) }) { Icon(Icons.Filled.Close, w("remove")) }
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { model.searchChoice(text, view)?.let(::add) }) { Text(w("add")) } },
        dismissButton = {
            if (list.isNotEmpty()) TextButton(onClick = { model.runMenu("clearCompares") }) { Text(w("removeAll")) }
        },
    )
}
