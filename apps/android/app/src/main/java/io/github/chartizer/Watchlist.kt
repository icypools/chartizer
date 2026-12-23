package io.github.chartizer

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** A watchlist menu's items (list_ui.rs `menu`), the same on every platform. */
fun ChartModel.listMenu(menu: String, vararg about: Pair<String, Any?>): JSONArray = core("listMenu", "menu" to menu, *about).optJSONArray("items") ?: JSONArray()

/** Runs a watchlist menu's item for the `about` row, section or list (list_ui.rs `run`); the answer holds what the
 *  caller shows ("panel": "search", "done"). `open` shows the chart's screen. */
fun ChartModel.runListItem(id: String, vararg about: Pair<String, Any?>, open: (String) -> Unit = {}): JSONObject {
    val r = here("listRun", "id" to id, *about)
    filesChanged(listOf("watchlists", "prefs"))
    r.text("problem").ifEmpty { null }?.let { notice = it }
    r.optJSONObject("ask")?.let { ask -> listAsk = ask to { name -> runListItem(id, *about, "name" to name, open = open) } }
    r.text("open").ifEmpty { null }?.let(open)
    when (r.text("panel")) {
        "portfolio" -> portfoliosAsked = r.optBoolean("new")
        "flagColors" -> flagColorsShown = true
    }
    return r
}

private fun ChartModel.listEdit(op: String, key: String, value: String) {
    core("listApply", "op" to JSONObject().put("op", op).put(key, value))
    filesChanged(listOf("watchlists"))
}

/** A name prompt for lists and sections. */
@Composable
fun NameDialog(title: String, initial: String, placeholder: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(value = text, onValueChange = { text = it }, placeholder = { Text(placeholder) }, singleLine = true) },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { onSave(text.trim()); onDismiss() }) { Text(w("save")) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(w("cancel")) } },
    )
}

/** Watchlist tab: the list menu in the title, + to add, long-press a row for its menu, swipe left to remove.
 *  Its rows, menus and edits are the core's (list_ui.rs). */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun WatchlistScreen(model: ChartModel, popup: String?, open: (String) -> Unit) {
    var listMenu by remember { mutableStateOf(popup == "lists") }
    val undoScope = rememberCoroutineScope()
    var adding by remember { mutableStateOf(popup == "add") }
    // Debug hooks popup=row:<i> (a row's menu) and contract-row:<i> (that menu's Contract submenu).
    var rowMenu by remember { mutableStateOf(popup?.removePrefix("row:")?.removePrefix("contract-row:")?.toIntOrNull() ?: -1) }
    val lists = model.listView.optJSONArray("lists").objects().map { it.text("id") to it.text("name") }
    val listId = model.listView.text("id")
    var tabMenu by remember { mutableStateOf<String?>(null) }
    /** The item picked in the menu of the `about` row, section or list. */
    fun run(id: String, vararg about: Pair<String, String>) {
        if (model.runListItem(id, *about, open = open).text("panel") == "search") adding = true
    }

    Column {
        TopAppBar(
            windowInsets = WindowInsets(0, 0, 0, 0),
            title = {
                Box {
                    TextButton(onClick = { listMenu = true }) {
                        Text(model.listView.text("name"), style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface)
                        Icon(Icons.Filled.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurface)
                    }
                    DropdownMenu(expanded = listMenu, onDismissRequest = { listMenu = false }) {
                        // The core's watchlists menu (menus.rs), the same items on every platform.
                        CoreMenuItems(
                            remember(model.listView, model.canUndo, model.canRedo) { model.listMenu("lists", "choices" to true, "undo" to model.canUndo, "redo" to model.canRedo) },
                            close = { listMenu = false },
                            run = { id -> if (id == "undo" || id == "redo") model.undo(id == "redo") else run(id) },
                        )
                    }
                }
            },
            // A symbol, or on the Portfolios list a new portfolio.
            actions = {
                val add = model.listView.optJSONObject("add") ?: JSONObject()
                IconButton(onClick = { run(add.optString("id")) }) { Icon(Icons.Filled.Add, add.optString("label")) }
            },
        )
        // Every watchlist as a tab, like the Mac's tab strip; tap one to show it.
        if (lists.size > 1) {
            val sel = lists.indexOfFirst { it.first == listId }.coerceAtLeast(0)
            PrimaryScrollableTabRow(selectedTabIndex = sel, edgePadding = 8.dp) {
                lists.forEachIndexed { i, (id, name) ->
                    // Long-press: the tab's menu (the core's, as on the Mac's strip).
                    Box {
                        Tab(selected = i == sel, onClick = { if (id != listId) model.listEdit("select", "id", id) }, text = {
                            Text(name, maxLines = 1, modifier = Modifier.combinedClickable(onClick = { if (id != listId) model.listEdit("select", "id", id) }, onLongClick = { tabMenu = id }))
                        })
                        DropdownMenu(expanded = tabMenu == id, onDismissRequest = { tabMenu = null }) {
                            CoreMenuItems(remember(model.listView) { model.listMenu("tab", "list" to id) }, close = { tabMenu = null }, run = { item -> run(item, "list" to id) })
                        }
                    }
                }
            }
        }
        if (model.listView.optInt("count") == 0) Column(
            Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(model.listView.optString("emptyTitle"), style = MaterialTheme.typography.titleMedium)
            Text(model.listView.optString("emptyText"), color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        // Pulled down, every quote is asked for again.
        var pulled by remember { mutableStateOf(false) }
        PullToRefreshBox(pulled, onRefresh = { pulled = true; undoScope.launch { Ci.io { core("streamRefresh") }; pulled = false } }, Modifier.fillMaxSize()) {
            LazyColumn(Modifier.fillMaxSize()) {
                items(model.listView.optJSONArray("rows").objects(), key = { it.text("symbol") }) { r ->
                    val i = r.optInt("index")
                    val (symbol, section) = r.text("symbol") to r.text("section")
                    val folded = r.optBoolean("collapsed")
                    Box {
                        if (section.isNotEmpty()) {
                            // Tap to fold it; long-press to rename or remove it.
                            Row(
                                Modifier.fillMaxWidth().combinedClickable(onClick = { run("toggle", "section" to section) }, onLongClick = { rowMenu = i })
                                    .padding(start = 12.dp, top = 16.dp, bottom = 4.dp, end = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(if (folded) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.Filled.KeyboardArrowDown,
                                    if (folded) w("expandSection") else w("collapseSection"),
                                    tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp).padding(end = 2.dp))
                                Text(r.text("title"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.weight(1f))
                            }
                        } else {
                            val dismiss = rememberSwipeToDismissBoxState(confirmValueChange = { v ->
                                if (v == SwipeToDismissBoxValue.EndToStart) { model.listEdit("remove", "symbol", symbol); true } else false
                            })
                            SwipeToDismissBox(
                                state = dismiss, enableDismissFromStartToEnd = false, gesturesEnabled = !model.listView.optBoolean("readOnly"),
                                backgroundContent = {
                                    Box(Modifier.fillMaxSize().padding(horizontal = 20.dp), contentAlignment = Alignment.CenterEnd) {
                                        Icon(Icons.Filled.Delete, w("remove"), tint = MaterialTheme.colorScheme.error)
                                    }
                                },
                            ) { QuoteRow(model, r, onClick = { open(symbol) }, onLongClick = { rowMenu = i }) }
                        }
                        DropdownMenu(expanded = rowMenu == i, onDismissRequest = { rowMenu = -1 }, offset = androidx.compose.ui.unit.DpOffset(120.dp, 0.dp)) {
                            if (section.isNotEmpty()) CoreMenuItems(
                                remember(model.listView) { model.listMenu("section", "section" to section) },
                                close = { rowMenu = -1 }, run = { id -> run(id, "section" to section) },
                            )
                            // Rows move with Move Up / Move Down here, and the menu opens the chart.
                            else CoreMenuItems(
                                remember(symbol, model.listView, model.flagView) { model.listMenu("row", "symbol" to symbol, "drag" to false, "open" to true) },
                                startIn = if (popup?.startsWith("contract-row:") == true) "contract" else null,
                                close = { rowMenu = -1 }, run = { id -> run(id, "symbol" to symbol) },
                            )
                        }
                    }
                }
            }
        }
    }
    if (model.flagColorsShown) FlagColorsDialog(model) { model.flagColorsShown = false }
    if (adding) AddDialog(model, onDismiss = { adding = false }) { sym, place -> run(place, "symbol" to sym) }
    model.listAsk?.let { (ask, answer) ->
        NameDialog(ask.optString("title"), ask.optString("name"), ask.optString("placeholder"), onDismiss = { model.listAsk = null }, onSave = answer)
    }
}

/** A delayed feed's small superscript right of a symbol: an orange "D", a grey "EOD" (`color` null). */
@Composable
internal fun DelayBadge(text: String, color: String?) =
    Text(text, fontSize = 8.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 3.dp),
        color = color?.let { hexColor(it) } ?: MaterialTheme.colorScheme.onSurfaceVariant)

/** The same from a search row's "delay". */
@Composable
internal fun DelayBadge(row: JSONObject) {
    row.optJSONObject("delay")?.let { DelayBadge(it.optString("badge"), if (it.isNull("color")) null else it.optString("color")) }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QuoteRow(model: ChartModel, r: JSONObject, onClick: () -> Unit, onLongClick: () -> Unit) {
    // Read through derivedStateOf: a tick replaces the whole quotes / flashes maps, and only the rows
    // whose own value changed are recomposed (not every row on every tick).
    val sym = r.text("symbol")
    val q = remember(model, sym) { derivedStateOf { model.quotes[sym] } }.value ?: JSONObject()
    // Tick flash: a rounded patch behind the price, tinted up / down at full strength for one step, at `half` for the next, then fading.
    val style = model.flashStyle
    val flash = remember(model, sym) { derivedStateOf { model.flashes[sym] } }.value
    val level = remember { Animatable(0f) }
    LaunchedEffect(flash) {
        if (flash == null) return@LaunchedEffect
        val step = style.optLong("stepMs")
        level.snapTo(1f)
        delay(step)
        level.snapTo(style.optDouble("half").toFloat())
        delay(step)
        level.animateTo(0f, tween(step.toInt()))
    }
    val up = flash?.first != false
    val tint = style.optString(if (up) "up" else "down").takeIf { it.isNotEmpty() }?.let { hexColor(it) } ?: moveColor(if (up) 1 else -1)
    ListItem(
        leadingContent = {
            // A flagged symbol's marker at the row's left edge (Flags.kt).
            val flag = model.flagColor(sym)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (flag != null) { FlagMarker(flag); Spacer(Modifier.width(5.dp)) }
                TickerLogo(model, sym, 28.dp)
            }
        },
        headlineContent = {
            Row(verticalAlignment = Alignment.Top) {
                Text(r.text("display"), fontWeight = FontWeight.SemiBold, maxLines = 1)
                DelayBadge(q)
            }
        },
        supportingContent = q.text("name").ifEmpty { null }?.let {
            { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) }
        },
        trailingContent = {
            if (q.has("price")) {
                // As on the Mac: the price (which flashes, in its pill) with "post 814.25" under it, and beside it the
                // change as plain green / red text with the after-hours move under it. Body size with even-width digits.
                val flat = MaterialTheme.colorScheme.onSurfaceVariant
                fun move(dir: Int) = moveColor(dir, flat)
                val digits = MaterialTheme.typography.bodyLarge.copy(fontFeatureSettings = "tnum")
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(horizontalAlignment = Alignment.End) {
                        Text(q.text("price"), style = digits, maxLines = 1,
                            modifier = Modifier
                                .background(tint.copy(alpha = (style.optDouble("strength", 0.0).toFloat() * level.value).coerceIn(0f, 1f)), RoundedCornerShape(6.dp))
                                .padding(horizontal = 5.dp))
                        q.text("ext").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1,
                                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 5.dp))
                        }
                    }
                    Column(horizontalAlignment = Alignment.End, modifier = Modifier.width(80.dp)) {
                        Text(q.text("change"), style = digits, maxLines = 1, textAlign = TextAlign.End, color = move(q.optInt("dir")))
                        q.text("extChange").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1, textAlign = TextAlign.End, color = move(q.optInt("extDir")))
                        }
                    }
                }
            } else {
                // No quote, with the reason when the core has one (a FRED series without the key FRED needs here).
                Column(horizontalAlignment = Alignment.End) {
                    Text("—", fontFamily = FontFamily.Monospace)
                    q.text("missing").ifEmpty { null }?.let { Text(it, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                }
            }
        },
        // Beside the chart (a tablet, an open foldable), the charted symbol's row is marked, as on the desktops.
        colors = ListItemDefaults.colors(
            containerColor = if (model.beside && model.symbol == sym) MaterialTheme.colorScheme.secondaryContainer else ListItemDefaults.containerColor),
        modifier = Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick),
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddDialog(model: ChartModel, onDismiss: () -> Unit, onAdd: (symbol: String, place: String) -> Unit) {
    var text by remember { mutableStateOf("") }
    // Where it goes: the core's places, the sections and then the end.
    val places = model.listView.optJSONArray("places").objects()
    var place by remember { mutableIntStateOf(0) }
    val view = searchView(model, text)
    fun add(sym: String) { places.getOrNull(place)?.let { onAdd(sym, it.optString("id")) }; onDismiss() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("addToNamed", model.listView.text("name"))) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (places.size > 1) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    places.forEachIndexed { i, p -> FilterChip(selected = place == i, onClick = { place = i }, label = { Text(p.optString("label")) }) }
                }
                SymbolField(model, text, { text = it }, view, w("symbolOrFormula"), pick = ::add)
            }
        },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { model.searchChoice(text)?.let(::add) }) { Text(w("add")) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(w("cancel")) } },
    )
}
