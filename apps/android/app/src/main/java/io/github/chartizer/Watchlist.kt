package io.github.chartizer

import kotlinx.coroutines.MainScope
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
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private fun op(name: String, vararg kv: Pair<String, Any?>) = JSONObject().apply {
    put("op", name)
    kv.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) }
}

/** The objects of a JSON list; none without one. */
fun JSONArray?.objects(): List<JSONObject> = this?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()

/** A watchlist or search question to the core (list_ui.rs) about the saved lists. "searchView" with "online" blocks. */
fun ChartModel.listCall(fn: String, about: JSONObject): JSONObject =
    callJson(about.put("fn", fn).put("file", watchlistJson)) ?: JSONObject()

/** A watchlist menu's items (list_ui.rs `menu`), the same on every platform. */
fun ChartModel.listMenu(menu: String, about: JSONObject = JSONObject()): JSONArray = listCall("listMenu", about.put("menu", menu)).optJSONArray("items") ?: JSONArray()

/** Runs a watchlist menu's item for the `about` row, section or list: what it does is the core's answer (list_ui.rs
 *  `run`), given back for what only the caller can do ("panel": "search", "done"). `open` shows a symbol on the
 *  chart's screen. */
fun ChartModel.runListItem(id: String, about: JSONObject, open: (String) -> Unit): JSONObject {
    val r = listCall("listRun", about.put("id", id).put("charted", Core.take(Core.lib.cz_chart_symbol(handle))))
    r.optString("problem").takeIf { it.isNotEmpty() }?.let { notice = it }
    r.optJSONObject("edit")?.let { e -> r.optJSONObject("ask")?.let { listAsk = it to e } ?: editList(e) }
    r.optJSONObject("flag")?.let { flagEdit(it) }
    r.optString("toggle").takeIf { it.isNotEmpty() }?.let { toggleCollapsed(it) }
    r.optString("compare").takeIf { it.isNotEmpty() }?.let { notice = addCompare(it, demoMode) }
    r.optString("open").takeIf { it.isNotEmpty() }?.let(open)
    val show = r.optString("show").takeIf { it.isNotEmpty() }
    when (r.optString("panel")) {
        "portfolio" -> { portfoliosRequested = if (show == null) "new" else "open"; show?.let(open) }
        "flagColors" -> flagColorsShown = true
        else -> if (show != null) MainScope().launch { load(show, null, demoMode) }   // (The screen it was picked on may close.)
    }
    return r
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
 *  Every edit is a JSON operation the Rust core applies (WatchlistFile::apply), as on Linux and Windows. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun WatchlistScreen(model: ChartModel, popup: String?, open: (String) -> Unit) {
    var listMenu by remember { mutableStateOf(popup == "lists") }
    val undoScope = rememberCoroutineScope()
    var adding by remember { mutableStateOf(popup == "add") }
    // Debug hooks popup=row:<i> (a row's menu) and contract-row:<i> (that menu's Contract submenu).
    var rowMenu by remember { mutableStateOf(popup?.removePrefix("row:")?.removePrefix("contract-row:")?.toIntOrNull() ?: -1) }
    fun edit(o: JSONObject) { model.editList(o) }
    var tabMenu by remember { mutableStateOf<String?>(null) }
    /** The item picked in the menu of the `about` row, section or list. */
    fun run(id: String, vararg about: Pair<String, String>) {
        val r = model.runListItem(id, JSONObject().apply { about.forEach { (k, v) -> put(k, v) } }, open)
        if (r.optString("panel") == "search") adding = true
    }

    Column {
        TopAppBar(
            windowInsets = WindowInsets(0, 0, 0, 0),
            title = {
                Box {
                    TextButton(onClick = { listMenu = true }) {
                        Text(model.listName, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface)
                        Icon(Icons.Filled.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurface)
                    }
                    DropdownMenu(expanded = listMenu, onDismissRequest = { listMenu = false }) {
                        // The core's watchlists menu (menus.rs), the same items on every platform.
                        CoreMenuItems(
                            remember(model.listView, model.canUndo, model.canRedo) { model.listMenu("lists", JSONObject().put("choices", true).put("undo", model.canUndo).put("redo", model.canRedo)) },
                            close = { listMenu = false },
                            run = { id -> if (id == "undo" || id == "redo") MainScope().launch { model.undoRedo(id, model.demoMode) } else run(id) },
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
        if (model.lists.size > 1) {
            val sel = model.lists.indexOfFirst { it.first == model.listId }.coerceAtLeast(0)
            PrimaryScrollableTabRow(selectedTabIndex = sel, edgePadding = 8.dp) {
                model.lists.forEachIndexed { i, (id, name) ->
                    // Long-press: the tab's menu (the core's, as on the Mac's strip).
                    Box {
                        Tab(selected = i == sel, onClick = { if (id != model.listId) edit(op("select", "id" to id)) }, text = {
                            Text(name, maxLines = 1, modifier = Modifier.combinedClickable(onClick = { if (id != model.listId) edit(op("select", "id" to id)) }, onLongClick = { tabMenu = id }))
                        })
                        DropdownMenu(expanded = tabMenu == id, onDismissRequest = { tabMenu = null }) {
                            CoreMenuItems(remember(model.lists) { model.listMenu("tab", JSONObject().put("list", id)) }, close = { tabMenu = null }, run = { item -> run(item, "list" to id) })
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
        PullToRefreshBox(pulled, onRefresh = { pulled = true; undoScope.launch { Ci.io { callJson(JSONObject().put("fn", "streamRefresh")) }; pulled = false } }, Modifier.fillMaxSize()) {
            LazyColumn(Modifier.fillMaxSize()) {
                items(model.rows, key = { it.symbol }) { r ->
                    val i = r.index
                    Box {
                        if (r.section) {
                            // Tap to fold it; long-press to rename or remove it.
                            Row(
                                Modifier.fillMaxWidth().combinedClickable(onClick = { model.toggleCollapsed(r.name) }, onLongClick = { rowMenu = i })
                                    .padding(start = 12.dp, top = 16.dp, bottom = 4.dp, end = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(if (r.folded) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.Filled.KeyboardArrowDown,
                                    if (r.folded) w("expandSection") else w("collapseSection"),
                                    tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp).padding(end = 2.dp))
                                Text(r.name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.weight(1f))
                            }
                        } else {
                            val dismiss = rememberSwipeToDismissBoxState(confirmValueChange = { v ->
                                if (v == SwipeToDismissBoxValue.EndToStart) { edit(op("remove", "symbol" to r.symbol)); true } else false
                            })
                            SwipeToDismissBox(
                                state = dismiss, enableDismissFromStartToEnd = false, gesturesEnabled = !model.listView.optBoolean("readOnly"),
                                backgroundContent = {
                                    Box(Modifier.fillMaxSize().padding(horizontal = 20.dp), contentAlignment = Alignment.CenterEnd) {
                                        Icon(Icons.Filled.Delete, w("remove"), tint = MaterialTheme.colorScheme.error)
                                    }
                                },
                            ) { QuoteRow(model, r, onClick = { open(r.symbol) }, onLongClick = { rowMenu = i }) }
                        }
                        DropdownMenu(expanded = rowMenu == i, onDismissRequest = { rowMenu = -1 }, offset = androidx.compose.ui.unit.DpOffset(120.dp, 0.dp)) {
                            if (r.section) CoreMenuItems(
                                remember(r) { model.listMenu("section", JSONObject().put("section", r.name).put("collapsed", JSONArray(model.collapsed.toList()))) },
                                close = { rowMenu = -1 }, run = { id -> run(id, "section" to r.name) },
                            )
                            // Rows move with Move Up / Move Down here, and the menu opens the chart.
                            else CoreMenuItems(
                                remember(r.symbol, model.rows, model.flagView) { model.listMenu("row", JSONObject().put("symbol", r.symbol).put("drag", false).put("open", true).put("prefs", model.prefsText())) },
                                startIn = if (popup?.startsWith("contract-row:") == true) "contract" else null,
                                close = { rowMenu = -1 }, run = { id -> run(id, "symbol" to r.symbol) },
                            )
                        }
                    }
                }
            }
        }
    }
    if (model.flagColorsShown) FlagColorsDialog(model) { model.flagColorsShown = false }
    if (adding) AddDialog(model, onDismiss = { adding = false }) { sym, sec -> model.runListItem("add:${model.listId}|${sec ?: ""}", JSONObject().put("symbol", sym), open) }
    model.listAsk?.let { (ask, edit) ->
        NameDialog(ask.optString("title"), ask.optString("name"), ask.optString("placeholder"), onDismiss = { model.listAsk = null }) { name -> model.editList(edit.put("name", name)) }
    }
}

/** What a quote shows (the core's format.rs quote_text): price, change, direction, and the extended-hours line. */
internal fun quoteText(symbol: String, price: Double, prev: Double, ext: Pair<Double, String>?): JSONObject {
    val q = JSONArray().put(price).put(prev)
    if (ext != null) q.put(ext.first).put(ext.second)
    val r = call(JSONObject().put("fn", "quoteText").put("quotes", JSONObject().put(symbol, q)))
    return r?.let { runCatching { JSONObject(it).optJSONObject(symbol) }.getOrNull() } ?: JSONObject()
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
private fun QuoteRow(model: ChartModel, r: Row, onClick: () -> Unit, onLongClick: () -> Unit) {
    // Each value is read through derivedStateOf: a tick replaces the whole quotes / flashes maps, and only the rows
    // whose own value changed are recomposed (not every row on every tick).
    val sym = r.symbol
    val q = remember(model, sym) { derivedStateOf { model.quotes[sym] } }.value
    val ext = remember(model, sym) { derivedStateOf { model.extQuotes[sym] } }.value
    val badge = remember(model, sym) { derivedStateOf { model.delays[sym] } }.value
    val sub = remember(model, sym) { derivedStateOf { model.subtitles[sym] } }.value
    val why = remember(model, sym) { derivedStateOf { model.missingQuotes[sym] } }.value
    // Tick flash (Stream.kt): a rounded patch behind the price, tinted up / down at full strength for one step, at `half` for the next, then fading.
    val style = model.flashStyle
    val flash = remember(model, sym) { derivedStateOf { model.flashes[sym] } }.value
    val level = remember { Animatable(0f) }
    LaunchedEffect(flash) {
        if (flash == null) return@LaunchedEffect
        val step = style.optLong("stepMs", 180)
        level.snapTo(1f)
        delay(step)
        level.snapTo(style.optDouble("half", 0.45).toFloat())
        delay(step)
        level.animateTo(0f, tween(step.toInt()))
    }
    val up = flash?.first != false
    val tint = style.optString(if (up) "up" else "down").takeIf { it.isNotEmpty() }?.let { hexColor(it) } ?: moveColor(if (up) 1 else -1)
    ListItem(
        leadingContent = {
            // A flagged symbol's marker at the row's left edge (Flags.kt).
            val flag = model.flagColor(r.symbol)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (flag != null) { FlagMarker(flag); Spacer(Modifier.width(5.dp)) }
                TickerLogo(r.symbol, 28.dp)
            }
        },
        headlineContent = {
            Row(verticalAlignment = Alignment.Top) {
                Text(r.name, fontWeight = FontWeight.SemiBold, maxLines = 1)
                badge?.let { (b, late) -> DelayBadge(b, late) }
            }
        },
        supportingContent = if (sub != null) {
            { Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) }
        } else null,
        trailingContent = {
            if (q != null) {
                // The core's text (format.rs quote_text), the same on every platform: "0.00%" when a move rounds to nothing.
                val t = remember(q, ext) { quoteText(sym, q.first, q.second, ext) }
                // As on the Mac: the price (which flashes, in its pill) with "post 814.25" under it, and beside it the
                // change as plain green / red text with the after-hours move under it. Body size with even-width digits.
                val flat = MaterialTheme.colorScheme.onSurfaceVariant
                fun move(dir: Int) = moveColor(dir, flat)
                val digits = MaterialTheme.typography.bodyLarge.copy(fontFeatureSettings = "tnum")
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(horizontalAlignment = Alignment.End) {
                        Text(t.optString("price"), style = digits, maxLines = 1,
                            modifier = Modifier
                                .background(tint.copy(alpha = (style.optDouble("strength", 0.35).toFloat() * level.value).coerceIn(0f, 1f)), RoundedCornerShape(6.dp))
                                .padding(horizontal = 5.dp))
                        t.optString("ext").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1,
                                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 5.dp))
                        }
                    }
                    Column(horizontalAlignment = Alignment.End, modifier = Modifier.width(80.dp)) {
                        Text(t.optString("change"), style = digits, maxLines = 1, textAlign = TextAlign.End, color = move(t.optInt("dir")))
                        t.optString("extChange").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1, textAlign = TextAlign.End, color = move(t.optInt("extDir")))
                        }
                    }
                }
            } else {
                // No quote, with the reason when the core has one (a FRED series without the key FRED needs here).
                Column(horizontalAlignment = Alignment.End) {
                    Text("—", fontFamily = FontFamily.Monospace)
                    if (why != null) Text(why, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        // Beside the chart (a tablet, an open foldable), the charted symbol's row is marked, as on the desktops.
        colors = ListItemDefaults.colors(
            containerColor = if (model.beside && panelSymbol(model) == sym) MaterialTheme.colorScheme.secondaryContainer else ListItemDefaults.containerColor),
        modifier = Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick),
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddDialog(model: ChartModel, onDismiss: () -> Unit, onAdd: (String, String?) -> Unit) {
    var text by remember { mutableStateOf("") }
    // Where it goes: the core's places, the sections and then the end.
    val places = model.listView.optJSONArray("places").objects()
    var place by remember { mutableIntStateOf(0) }
    val view = searchView(model, text)
    fun add(sym: String) { onAdd(sym, places.getOrNull(place)?.takeUnless { it.isNull("section") }?.optString("section")); onDismiss() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(w("addToNamed", model.listName)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (places.size > 1) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    places.forEachIndexed { i, p -> FilterChip(selected = place == i, onClick = { place = i }, label = { Text(p.optString("label")) }) }
                }
                SymbolField(model, text, { text = it }, view, w("symbolOrFormula"), pick = ::add)
            }
        },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { model.searchChoice(text, view)?.let(::add) }) { Text(w("add")) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(w("cancel")) } },
    )
}
