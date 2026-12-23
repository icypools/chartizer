package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.CompareArrows
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** What a search field shows as it is typed (pages.rs `searchView`): what the core knows at once and what it finds online
 *  when it comes. `field`: "panel", a panel's switcher, which lists the shown watchlist before anything is typed;
 *  "form", a form's; null, the chart's. `compare`: what is picked joins the chart. */
class SymbolSearch(private val model: ChartModel, typed: String, private val field: String?, private val compare: Boolean) {
    private val desk = java.util.UUID.randomUUID().toString()
    var text by mutableStateOf(typed)
    private fun ask(q: String) = core("searchView", "desk" to desk, "q" to q, "field" to field, "compare" to compare)
    val view: JSONObject by derivedStateOf { model.revision("search/$desk"); ask(text) }
    val hits: List<JSONObject> by derivedStateOf { view.optJSONArray("hits").objects() }
    /** What the keyboard's key takes for what is typed. */
    val choice: String? get() = core("searchChoice", "desk" to desk, "q" to text).text("symbol").ifEmpty { null }
    fun end() { ask("") }
}

@Composable
fun rememberSearch(model: ChartModel, field: String? = null, compare: Boolean = false, typed: String = ""): SymbolSearch {
    val search = remember { SymbolSearch(model, typed, field, compare) }
    DisposableEffect(search) { onDispose { search.end() } }
    return search
}

/** A result: its logo, symbol and name. */
@Composable
private fun HitRow(model: ChartModel, hit: JSONObject, pick: () -> Unit, under: @Composable (() -> Unit)? = null, trailing: @Composable () -> Unit) {
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = pick),
        leadingContent = { TickerLogo(model, hit.text("symbol"), 24.dp) },
        headlineContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(hit.text("display"), fontWeight = FontWeight.SemiBold)
                DelayBadge(hit)
                Spacer(Modifier.width(8.dp))
                Text(hit.text("name"), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        supportingContent = under,
        trailingContent = trailing,
    )
}

/** What the core says of the results: what a formula is, the list's name, that there are none. */
@Composable
private fun SearchNote(search: SymbolSearch, modifier: Modifier) {
    search.view.text("note").ifEmpty { null }?.let { Text(it, modifier, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
}

/** The chart's search results under its field: a tap opens one, the buttons add it to a watchlist or compare it; `close`
 *  once that is done. */
@Composable
fun SearchResults(model: ChartModel, search: SymbolSearch, modifier: Modifier = Modifier, close: () -> Unit) {
    fun run(item: String, symbol: String) { if (model.runList(item, "symbol" to symbol)) close() }
    // New results are read from the top (the list would otherwise stay on the row it had, with better hits above it).
    val list = rememberLazyListState()
    LaunchedEffect(search.hits) { list.scrollToItem(0) }
    ElevatedCard(modifier.fillMaxWidth().padding(horizontal = 4.dp).heightIn(max = 480.dp)) {
        if (search.view.optBoolean("searching")) LinearProgressIndicator(Modifier.fillMaxWidth())
        SearchNote(search, Modifier.padding(horizontal = 16.dp, vertical = 10.dp))
        LazyColumn(state = list) {
            search.view.optJSONObject("formula")?.let { f ->
                item {
                    ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable { run("open", f.text("symbol")) },
                        headlineContent = { Text(f.text("label"), fontWeight = FontWeight.SemiBold) })
                }
            }
            items(search.hits, key = { it.text("symbol") }) { h ->
                val sym = h.text("symbol")
                HitRow(model, h, pick = { run("open", sym) }, under = {
                    Column {
                        for (line in listOf("where", "lists")) h.text(line).ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
                    }
                }) {
                    Row {
                        // The +: a place in the shown list, or another list; a check once it is in.
                        val listed = h.optBoolean("inList")
                        var adding by remember { mutableStateOf(false) }
                        Box {
                            IconButton(enabled = !listed, onClick = { adding = true }) { Icon(if (listed) Icons.Filled.CheckCircle else Icons.Filled.Add, h.text("addTip")) }
                            DropdownMenu(expanded = adding, onDismissRequest = { adding = false }) {
                                CoreMenuItems(remember(sym, adding) { model.listMenu("add", "symbol" to sym) }, close = { adding = false }, run = { run(it, sym) })
                            }
                        }
                        IconButton(onClick = { run("compare", sym) }) { Icon(Icons.Filled.CompareArrows, w("compare")) }
                    }
                }
            }
        }
    }
}

/** A field for a symbol with its results under it. The keyboard's Done picks the core's choice of what is typed, a tap a
 *  row; `current` is checked. */
@Composable
fun SymbolField(model: ChartModel, search: SymbolSearch, prompt: String, current: String? = null, wrong: Boolean = false, typed: () -> Unit = {}, pick: (String) -> Unit) {
    OutlinedTextField(search.text, { search.text = it; typed() }, placeholder = { Text(prompt) }, singleLine = true, isError = wrong,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { search.choice?.let(pick) }), modifier = Modifier.fillMaxWidth())
    SymbolSuggestions(model, search, current, pick)
}

/** A form's or a panel's results, one tap each. */
@Composable
fun SymbolSuggestions(model: ChartModel, search: SymbolSearch, current: String? = null, pick: (String) -> Unit) {
    SearchNote(search, Modifier.padding(top = 8.dp))
    LazyColumn(Modifier.heightIn(max = 320.dp)) {
        items(search.hits, key = { it.text("symbol") }) { h ->
            HitRow(model, h, pick = { pick(h.text("symbol")) }) { if (h.text("symbol") == current) Icon(Icons.Filled.Check, w("shown")) }
        }
    }
}
