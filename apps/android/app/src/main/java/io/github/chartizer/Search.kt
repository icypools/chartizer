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
import org.json.JSONArray
import org.json.JSONObject

/** What a search shows (list_ui.rs `search_view`): the local matches at once, the online ones when the core has them.
 *  `panel`: a panel's symbol switcher, which lists the shown watchlist before typing. */
@Composable
fun searchView(model: ChartModel, query: String, panel: Boolean = false): JSONObject =
    remember(query, model.page("search")) { model.here("searchView", "q" to query, "panel" to panel, "platform" to "android") }

/** The symbol the keyboard's search key opens for `q`. */
fun ChartModel.searchChoice(q: String): String? = here("searchChoice", "q" to q).text("symbol").ifEmpty { null }

/**
 * Symbol search results under the field: a tap opens the chart (`onDone(symbol)`); the buttons add to a watchlist or
 * compare.
 */
@Composable
fun SearchResults(model: ChartModel, query: String, modifier: Modifier = Modifier, onDone: (String?) -> Unit) {
    val view = searchView(model, query)
    val hits = remember(view) { view.optJSONArray("hits").objects() }
    val searching = view.optBoolean("searching")
    // New results are read from the top (the list would otherwise stay on the row it had, with better hits above it).
    val list = androidx.compose.foundation.lazy.rememberLazyListState()
    LaunchedEffect(hits) { list.scrollToItem(0) }
    ElevatedCard(modifier.fillMaxWidth().padding(horizontal = 4.dp).heightIn(max = 480.dp)) {
        if (searching) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (hits.isEmpty() && !searching) {
            Text(view.optString("status"), Modifier.padding(16.dp), style = MaterialTheme.typography.bodyMedium)
        }
        LazyColumn(state = list) {
            view.optJSONObject("formula")?.let { f ->
                item {
                    ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable { onDone(f.optString("symbol")) },
                        headlineContent = { Text(f.optString("label"), fontWeight = FontWeight.SemiBold) }, supportingContent = { Text(f.optString("hint")) })
                }
            }
            items(hits, key = { it.getString("symbol") }) { h ->
                val sym = h.getString("symbol")
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { onDone(sym) },
                    leadingContent = { TickerLogo(model, sym, 24.dp) },
                    headlineContent = {
                        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                            Text(h.optString("display"), fontWeight = FontWeight.SemiBold)
                            DelayBadge(h)
                            Spacer(Modifier.width(8.dp))
                            Text(h.optString("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                        }
                    },
                    supportingContent = {
                        Column {
                            Text(h.optString("where"), style = MaterialTheme.typography.bodySmall)
                            h.optString("lists").takeIf { it.isNotEmpty() }?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
                        }
                    },
                    trailingContent = {
                        Row {
                            // The +: a place in the shown list, or another list; a check once it is in.
                            val add = remember(model.listView, sym) { core("listMenu", "menu" to "add", "symbol" to sym) }
                            var adding by remember { mutableStateOf(false) }
                            Box {
                                IconButton(enabled = !add.optBoolean("inList"), onClick = { adding = true }) {
                                    Icon(if (add.optBoolean("inList")) Icons.Filled.CheckCircle else Icons.Filled.Add, add.optString("tip"))
                                }
                                DropdownMenu(expanded = adding, onDismissRequest = { adding = false }) {
                                    CoreMenuItems(add.optJSONArray("items") ?: JSONArray(), close = { adding = false }, run = { id ->
                                        if (model.runListItem(id, "symbol" to sym).optBoolean("done")) onDone(null)
                                    })
                                }
                            }
                            IconButton(onClick = { val why = model.addCompare(sym); model.notice = why; if (why == null) onDone(null) }) { Icon(Icons.Filled.CompareArrows, w("compare")) }
                        }
                    },
                )
            }
        }
    }
}
