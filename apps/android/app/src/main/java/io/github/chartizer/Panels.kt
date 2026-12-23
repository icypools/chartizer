package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

// A panel's title (Financials, Options, futures curve) as a button (PanelSymbolSwitcher): tap it to search for
// another symbol and switch the panel to it in place, without going back to the chart. The chart follows, so closing
// the panel shows the same symbol.

/** Debug hook panel_search=1: the switcher opens with the panel. */
var panelSearchAtStart = false

@Composable
fun PanelSymbolSwitcher(model: ChartModel, label: @Composable RowScope.() -> Unit) {
    var open by remember { mutableStateOf(panelSearchAtStart) }
    Row(Modifier.clickable { open = true }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        label()
        Icon(Icons.Filled.ArrowDropDown, w("switchSymbol"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (open) PanelSymbolSearch(model, onDismiss = { open = false }) { s -> open = false; if (s != model.symbol) model.open(s) }
}

/** The switcher's search; before typing, the shown watchlist, for one-tap hops between its companies. */
@Composable
private fun PanelSymbolSearch(model: ChartModel, onDismiss: () -> Unit, pick: (String) -> Unit) {
    val search = rememberSearch(model, "panel")
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = { search.choice?.let(pick) }) { Text(w("open")) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(w("cancel")) } },
        title = { Text(w("switchSymbol")) },
        text = { Column { SymbolField(model, search, w("switchPrompt"), model.symbol, pick = pick) } },
    )
}

/** A menu's mark for the current choice (MenuChoice): a checkmark, or the same room left empty. */
@Composable
fun CheckMark(on: Boolean) {
    if (on) Icon(Icons.Filled.Check, w("selected")) else Spacer(Modifier.size(24.dp))
}
