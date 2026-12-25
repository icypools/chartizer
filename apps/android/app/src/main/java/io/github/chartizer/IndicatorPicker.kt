package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** The Indicators sheet's list: a search, then the core's rows (menus.rs `indicator_picker`), as the iPhone's: what is on
 *  the chart (a tap opens its settings, a swipe removes it), the built-ins to add back, and every indicator in "On the
 *  Price Chart" / "Below the Chart", each tap adding one more. */
@Composable
fun IndicatorPicker(model: ChartModel) {
    var query by remember { mutableStateOf("") }
    val answer = remember(query, model.view) { model.ask("indicatorPicker", "query" to query) ?: JSONObject() }
    val rows = answer.list("items")
    Column(Modifier.padding(bottom = 24.dp)) {
        OutlinedTextField(query, { query = it }, placeholder = { Text(w("searchIndicators")) }, singleLine = true,
            leadingIcon = { Icon(Icons.Filled.Search, null) }, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
        LazyColumn(Modifier.heightIn(max = 520.dp)) {
            for (r in rows) {
                if (r.has("section")) {
                    item {
                        Text(r.text("section"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(start = 16.dp, top = 14.dp, bottom = 2.dp))
                    }
                    for (row in r.list("items")) item(key = row.text("id") + row.text("key") + row.text("label")) { PickerRow(model, row) }
                } else item { PickerRow(model, r) }
            }
            // What's on the chart, as the line under the Mac's picker.
            answer.textOrNull("footer")?.let {
                item { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PickerRow(model: ChartModel, it: JSONObject) {
    val detail = it.text("detail")
    // (Volume and the bubbles have no settings to open.)
    val id = it.text("id")
    val remove = it.textOrNull("remove")
    val row = @Composable {
        ListItem(
            headlineContent = { Text(it.text("label")) },
            trailingContent = if (detail.isNotEmpty()) ({ Text(detail, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }) else null,
            modifier = if (id.isEmpty()) Modifier else Modifier.clickable { model.run(id, "key" to it.textOrNull("key")) },
        )
    }
    if (remove == null) { row(); return }
    val swipe = rememberSwipeToDismissBoxState(confirmValueChange = { v ->
        if (v == SwipeToDismissBoxValue.EndToStart) model.run(remove)
        // The row goes with the chart's next answer; added again, it isn't still swiped away.
        false
    })
    SwipeToDismissBox(state = swipe, enableDismissFromStartToEnd = false, backgroundContent = {
        Box(Modifier.fillMaxSize().padding(horizontal = 20.dp), contentAlignment = Alignment.CenterEnd) {
            Icon(Icons.Filled.Delete, w("remove"), tint = MaterialTheme.colorScheme.error)
        }
    }) { row() }
}
