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
import org.json.JSONArray
import org.json.JSONObject

/** The Indicators sheet's list: a search, then the core's rows (menus.rs `indicator_picker`), as the iPhone's: what is on
 *  the chart (a tap opens its settings, a swipe removes it), the built-ins to add back, and every indicator in "On the
 *  Price Chart" / "Below the Chart", each tap adding one more. */
@Composable
fun IndicatorPicker(model: ChartModel, run: (String) -> Unit) {
    var query by remember { mutableStateOf("") }
    // Reading version and prefs recomposes after each change ("added", the switched built-ins).
    val answer = remember(query, model.version, model.prefs.toString(), model.studyInfo.toString(), model.builtins.toString()) {
        model.command(JSONObject().put("cmd", "indicatorPicker").put("query", query).put("phone", true))
            ?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    }
    val rows = answer.optJSONArray("items") ?: JSONArray()
    Column(Modifier.padding(bottom = 24.dp)) {
        OutlinedTextField(query, { query = it }, placeholder = { Text(w("searchIndicators")) }, singleLine = true,
            leadingIcon = { Icon(Icons.Filled.Search, null) }, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
        LazyColumn(Modifier.heightIn(max = 520.dp)) {
            for (i in 0 until rows.length()) {
                val r = rows.getJSONObject(i)
                if (r.has("section")) {
                    item {
                        Text(r.optString("section"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(start = 16.dp, top = 14.dp, bottom = 2.dp))
                    }
                    val items = r.optJSONArray("items")
                    for (row in items.objects()) item(key = row.optString("id")) { PickerRow(row, run) }
                } else item { PickerRow(r, run) }
            }
            // What's on the chart, as the line under the Mac's picker.
            if (!answer.isNull("footer")) item {
                Text(answer.optString("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PickerRow(it: JSONObject, run: (String) -> Unit) {
    val detail = it.optString("detail")
    val id = it.optString("id")
    // One on the chart: what a swipe removes. Volume and the bubbles have no settings to open.
    val remove = when {
        id.startsWith("remove:") -> id
        id == "edit:ma" -> "remove:ma"
        id.startsWith("edit:") -> "remove:st:" + id.removePrefix("edit:")
        else -> null
    }
    val row = @Composable {
        ListItem(
            headlineContent = { Text(it.optString("label")) },
            trailingContent = if (detail.isNotEmpty()) ({ Text(detail, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }) else null,
            modifier = if (remove == id) Modifier else Modifier.clickable { run(id) },
        )
    }
    if (remove == null) { row(); return }
    val swipe = rememberSwipeToDismissBoxState(confirmValueChange = { v ->
        if (v == SwipeToDismissBoxValue.EndToStart) run(remove)
        // The row goes with the chart's next answer; added again, it isn't still swiped away.
        false
    })
    SwipeToDismissBox(state = swipe, enableDismissFromStartToEnd = false, backgroundContent = {
        Box(Modifier.fillMaxSize().padding(horizontal = 20.dp), contentAlignment = Alignment.CenterEnd) {
            Icon(Icons.Filled.Delete, w("remove"), tint = MaterialTheme.colorScheme.error)
        }
    }) { row() }
}
