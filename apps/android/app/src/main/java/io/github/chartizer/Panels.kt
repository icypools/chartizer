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
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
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
        Icon(Icons.Filled.ArrowDropDown, w("switchSymbol"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (open) PanelSymbolSearch(model, symbol, onDismiss = { open = false }) { s -> open = false; if (s != symbol) onPick(s) }
}

/** A field for a symbol with its suggestions under it: local matches at once, online ones after a pause in typing.
 *  `view` is what `searchView` shows for `text`. The keyboard's Done picks the core's choice of it, a tap a row. */
@Composable
fun SymbolField(model: ChartModel, text: String, onText: (String) -> Unit, view: JSONObject, prompt: String, current: String? = null, wrong: Boolean = false, pick: (String) -> Unit) {
    OutlinedTextField(text, { onText(it.uppercase()) }, placeholder = { Text(prompt) }, singleLine = true, isError = wrong,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { model.searchChoice(text, view)?.let(pick) }), modifier = Modifier.fillMaxWidth())
    view.optString("caption").takeIf { it.isNotEmpty() }?.let { Text(it,
        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 8.dp)) }
    SymbolSuggestions(view, current, pick)
}

/** A search's rows (`searchView`), one tap each; `current` is checked. */
@Composable
fun SymbolSuggestions(view: JSONObject, current: String? = null, pick: (String) -> Unit) {
    val rows = remember(view) { view.optJSONArray("hits").objects() }
    LazyColumn(Modifier.heightIn(max = 320.dp)) {
        items(rows, key = { it.optString("symbol") }) { r ->
            val sym = r.optString("symbol")
            ListItem(
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                modifier = Modifier.clickable { pick(sym) },
                leadingContent = { TickerLogo(sym, 24.dp) },
                headlineContent = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(r.optString("display"), fontWeight = FontWeight.SemiBold)
                        DelayBadge(r)
                        Spacer(Modifier.width(8.dp))
                        Text(r.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                },
                trailingContent = { if (sym == current) Icon(Icons.Filled.Check, w("shown")) },
            )
        }
    }
}

/** The switcher's search; before typing, the shown watchlist, for one-tap hops between its companies. */
@Composable
fun PanelSymbolSearch(model: ChartModel, current: String, onDismiss: () -> Unit, pick: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    val view = searchView(model, text, panel = true)
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = { model.searchChoice(text, view)?.let(pick) }) { Text(w("open")) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(w("cancel")) } },
        title = { Text(w("switchSymbol")) },
        text = {
            Column { SymbolField(model, text, { text = it }, view, w("switchPrompt"), current, pick = pick) }
        },
    )
}

/** A menu's mark for the current choice (MenuChoice): a checkmark, or the same room left empty. */
@Composable
fun CheckMark(on: Boolean) {
    if (on) Icon(Icons.Filled.Check, w("selected")) else Spacer(Modifier.size(24.dp))
}
