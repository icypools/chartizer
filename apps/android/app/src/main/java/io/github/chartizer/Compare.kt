package io.github.chartizer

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
import org.json.JSONObject

private val moveColors: JSONObject by lazy { core("moveColors") }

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
val swatches: List<String> by lazy { moveColors.optJSONArray("swatches").strings() }

/** The Compare dialog: a symbol or formula field with suggestions, and the compares with remove buttons. */
@Composable
fun CompareDialog(model: ChartModel, onDismiss: () -> Unit) {
    val search = rememberSearch(model, "form", compare = true)
    var why by remember { mutableStateOf<String?>(null) }
    val list = model.compares.optJSONArray("compares").objects()
    fun add(symbol: String) { if (model.runList("compare", "symbol" to symbol, problem = { why = it })) search.text = "" }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("compare")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SymbolField(model, search, w("comparePrompt"), wrong = why != null, typed = { why = null }, pick = ::add)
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
                            c.optJSONObject("remove")?.let { r -> IconButton(onClick = { model.run(r.text("id")) }) { Icon(Icons.Filled.Close, r.text("label")) } }
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(enabled = search.text.isNotBlank(), onClick = { search.choice?.let(::add) }) { Text(w("add")) } },
        dismissButton = {
            model.compares.optJSONObject("clear")?.let { r -> TextButton(onClick = { model.run(r.text("id")) }) { Text(r.text("label")) } }
        },
    )
}
