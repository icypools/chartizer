package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.CompareArrows
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

private fun search(q: String, wl: String, online: Boolean): List<JSONObject> =
    (Core.take(Core.lib.cz_search(q, wl, if (online) 1 else 0)) ?: "[]").let { s -> JSONArray(s).let { a -> List(a.length()) { a.getJSONObject(it) } } }

/**
 * Symbol search results under the field (Store.searchSymbols): built-in instruments and the watchlists at once, then
 * Yahoo's search. A tap opens the chart (`onDone(symbol)`); the buttons add to the watchlist or compare.
 */
@Composable
fun SearchResults(model: ChartModel, query: String, demo: Boolean, modifier: Modifier = Modifier, onFirst: (String?) -> Unit = {}, onDone: (String?) -> Unit) {
    val scope = rememberCoroutineScope()
    var hits by remember { mutableStateOf(listOf<JSONObject>()) }
    var searching by remember { mutableStateOf(true) }
    LaunchedEffect(query) {
        val wl = model.allWatchlistSymbols()
        hits = search(query, wl, false)
        searching = true
        Ci.delay(200)
        hits = Ci.io { search(query, wl, true) }
        searching = false
    }
    LaunchedEffect(hits) { onFirst(hits.firstOrNull()?.getString("symbol")) }
    // New results are read from the top (the list would otherwise stay on the row it had, with better hits above it).
    val list = androidx.compose.foundation.lazy.rememberLazyListState()
    LaunchedEffect(hits) { list.scrollToItem(0) }
    ElevatedCard(modifier.fillMaxWidth().padding(horizontal = 4.dp).heightIn(max = 480.dp)) {
        if (searching) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (hits.isEmpty() && !searching) {
            Text(w("noMatches"), Modifier.padding(16.dp), style = MaterialTheme.typography.bodyMedium)
        }
        LazyColumn(state = list) {
            items(hits, key = { it.getString("symbol") }) { h ->
                val sym = h.getString("symbol")
                val inList = model.rows.any { !it.section && it.symbol.equals(sym, ignoreCase = true) }
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { onDone(sym) },
                    headlineContent = {
                        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                            Text(h.optString("display"), fontWeight = FontWeight.SemiBold)
                            Spacer(Modifier.width(8.dp))
                            Text(h.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                        }
                    },
                    supportingContent = {
                        Text(listOf(h.optString("exchange"), h.optString("kind")).filter { it.isNotEmpty() }.joinToString(" · "), style = MaterialTheme.typography.bodySmall)
                    },
                    trailingContent = {
                        Row {
                            var added by remember { mutableStateOf(inList) }
                            IconButton(enabled = !added, onClick = { model.editList(JSONObject().put("op", "add").put("symbol", sym)); added = true }) {
                                Icon(if (added) Icons.Filled.CheckCircle else Icons.Filled.Add, if (added) w("inTheWatchlist") else w("addToTheWatchlist"))
                            }
                            IconButton(onClick = { model.addCompare(sym, demo, scope); onDone(null) }) { Icon(Icons.Filled.CompareArrows, w("compare")) }
                        }
                    },
                )
            }
        }
    }
}
