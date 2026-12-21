package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

// A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher): tap it to search for
// another symbol and switch the panel to it in place, without going back to the chart. The chart follows, so closing
// the panel shows the same symbol.

/** The panel's symbol: the chart's, following it when the chart changes. */
@Composable
fun panelSymbol(model: ChartModel): String =
    remember(model.version, model.active) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }

/** Debug hook panel_search=1: the switcher opens with the panel. */
var panelSearchAtStart = false

@Composable
fun PanelSymbolSwitcher(model: ChartModel, symbol: String, onPick: (String) -> Unit, label: @Composable RowScope.() -> Unit) {
    var open by remember { mutableStateOf(panelSearchAtStart) }
    Row(Modifier.clickable { open = true }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        label()
        Icon(Icons.Filled.ArrowDropDown, "Switch to another symbol", tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (open) PanelSymbolSearch(model, symbol, onDismiss = { open = false }) { s -> open = false; if (s != symbol) onPick(s) }
}

/** Search field and results: local matches at once, online ones after a pause in typing; before typing, the shown
 *  watchlist, for one-tap hops between its companies. */
@Composable
fun PanelSymbolSearch(model: ChartModel, current: String, onDismiss: () -> Unit, pick: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    var hits by remember { mutableStateOf(listOf<Pair<String, String>>()) }
    fun search(q: String, online: Boolean): List<Pair<String, String>> =
        (Core.take(Core.lib.cz_search(q, model.allWatchlistSymbols(), if (online) 1 else 0)) ?: "[]").let { s ->
            JSONArray(s).let { a -> List(a.length()) { a.getJSONObject(it).let { h -> h.getString("symbol") to h.optString("name") } } }
        }
    LaunchedEffect(text) {
        if (text.isEmpty()) { hits = emptyList(); return@LaunchedEffect }
        val q = text
        val local = search(q, false)
        if (local.isNotEmpty()) hits = local
        Ci.delay(150)
        val r = Ci.io { search(q, true) }
        if (q == text) hits = r
    }
    val rows = if (text.isEmpty()) model.rows.filter { !it.section }.map { it.symbol to it.name } else hits
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = { if (rows.isNotEmpty()) pick(rows[0].first) else if (text.isNotBlank()) pick(text.trim()) }) { Text("Open") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
        title = { Text("Switch Symbol") },
        text = {
            Column {
                OutlinedTextField(text, { text = it.uppercase() }, placeholder = { Text("Ticker or company") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters), modifier = Modifier.fillMaxWidth())
                if (text.isEmpty()) Text(model.lists.firstOrNull { it.first == model.listId }?.second ?: "Watchlist",
                    style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp))
                LazyColumn(Modifier.heightIn(max = 320.dp)) {
                    items(rows, key = { it.first }) { (sym, name) ->
                        ListItem(
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier = Modifier.clickable { pick(sym) },
                            leadingContent = { TickerLogo(sym, 24.dp) },
                            headlineContent = {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(Core.take(Core.lib.cz_display(sym)) ?: sym, fontWeight = FontWeight.SemiBold)
                                    Spacer(Modifier.width(8.dp))
                                    Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            },
                            trailingContent = { if (sym == current) Icon(Icons.Filled.Check, "Shown") },
                        )
                    }
                }
            }
        },
    )
}

/** A menu's mark for the current choice (MenuChoice): a checkmark, or the same room left empty. */
@Composable
fun CheckMark(on: Boolean) {
    if (on) Icon(Icons.Filled.Check, "Selected") else Spacer(Modifier.size(24.dp))
}
