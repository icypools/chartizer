package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** The Indicators sheet's list: a search, then the core's rows (menus.rs `indicator_picker`), as the Mac's picker:
 *  the averages' editor while they're on, built-ins switched on or off, and every indicator in "On the Price Chart" /
 *  "Below the Chart", each tap adding one more. */
@Composable
fun IndicatorPicker(model: ChartModel, run: (String) -> Unit) {
    var query by remember { mutableStateOf("") }
    // Reading version and prefs recomposes after each change ("added", the switched built-ins).
    val answer = remember(query, model.version, model.prefs.toString(), model.studyInfo.toString(), model.builtins.toString()) {
        model.command(JSONObject().put("cmd", "indicatorPicker").put("query", query).put("touch", true))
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
                    val items = r.optJSONArray("items") ?: JSONArray()
                    for (j in 0 until items.length()) item { PickerRow(items.getJSONObject(j), run) }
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

@Composable
private fun PickerRow(it: JSONObject, run: (String) -> Unit) {
    val detail = it.optString("detail")
    ListItem(
        headlineContent = { Text(it.optString("label")) },
        trailingContent = if (detail.isNotEmpty()) ({ Text(detail, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }) else null,
        modifier = Modifier.clickable { run(it.optString("id")) },
    )
}
