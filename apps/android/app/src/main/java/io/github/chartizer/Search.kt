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

/** What a search shows (list_ui.rs `search_view`), with its text as "q": the local matches at once, the online ones after
 *  a pause in typing ("done"). `panel`: a panel's symbol switcher, which lists the shown watchlist before typing. */
@Composable
fun searchView(model: ChartModel, query: String, panel: Boolean = false): JSONObject {
    var view by remember { mutableStateOf(JSONObject()) }
    LaunchedEffect(query) {
        fun ask(online: Boolean) = model.listCall("searchView", JSONObject().put("q", query).put("panel", panel).put("online", online).put("platform", "android")).put("q", query)
        val local = ask(false)
        view = local
        if (query.isBlank()) return@LaunchedEffect
        Ci.delay(local.optLong("pauseMs"))
        view = Ci.io { ask(true) }.put("done", true)
    }
    return view
}

/** The symbol the keyboard's search key opens for `q`; the first row of `view` counts when it is for that very text. */
fun ChartModel.searchChoice(q: String, view: JSONObject): String? {
    val picked = view.optJSONArray("hits")?.optJSONObject(view.optInt("pick"))?.takeIf { view.optString("q") == q }?.optString("symbol")
    return listCall("searchChoice", JSONObject().put("q", q).put("picked", picked)).optString("symbol").takeIf { it.isNotEmpty() && it != "null" }
}

/**
 * Symbol search results under the field: a tap opens the chart (`onDone(symbol)`); the buttons add to a watchlist or
 * compare. `onView`: what shows, for the search key.
 */
@Composable
fun SearchResults(model: ChartModel, query: String, demo: Boolean, modifier: Modifier = Modifier, onView: (JSONObject) -> Unit, onDone: (String?) -> Unit) {
    val scope = rememberCoroutineScope()
    val view = searchView(model, query)
    val hits = remember(view) { view.optJSONArray("hits").objects() }
    val searching = !view.optBoolean("done")
    LaunchedEffect(view) { onView(view) }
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
                    leadingContent = { TickerLogo(sym, 24.dp) },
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
                            val add = remember(model.listView, sym) { model.listCall("listMenu", JSONObject().put("menu", "add").put("symbol", sym)) }
                            var adding by remember { mutableStateOf(false) }
                            Box {
                                IconButton(enabled = !add.optBoolean("inList"), onClick = { adding = true }) {
                                    Icon(if (add.optBoolean("inList")) Icons.Filled.CheckCircle else Icons.Filled.Add, add.optString("tip"))
                                }
                                DropdownMenu(expanded = adding, onDismissRequest = { adding = false }) {
                                    CoreMenuItems(add.optJSONArray("items") ?: JSONArray(), close = { adding = false }, run = { id ->
                                        if (model.runListItem(id, JSONObject().put("symbol", sym), scope, open = {}).optBoolean("done")) onDone(null)
                                    })
                                }
                            }
                            IconButton(onClick = { model.notice = model.addCompare(sym, demo, scope); onDone(null) }) { Icon(Icons.Filled.CompareArrows, w("compare")) }
                        }
                    },
                )
            }
        }
    }
}
