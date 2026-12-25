package io.github.chartizer

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.ArrowDropUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

// The stock screener on the phone: the saved and built-in screens, a screen's matches (tap one to chart it, or send them
// all to a watchlist) and its editor (universe, filters, sort). Its state and every rule are the core's
// (screener_desk.rs): the sheet sends what was done and draws the answer. The saved screens are prefs.json's
// "screener.screens". Debug hook: extra popup=screener, with screener=<screen name> for the screen to open.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScreenerSheet(model: ChartModel, onDismiss: () -> Unit) {
    val desk = remember { Desk(model, "screenerDo", "screener", "tableKey", "table").apply { act("open", "list" to true) } }
    desk.Follow()
    // A picked screen shows its matches, or its editor.
    var editing by remember { mutableStateOf(false) }
    val p = desk.page
    // The core's question before a menu's item (a name, or whether to delete), and whether the list of screens asked it:
    // the list keeps showing.
    var asking by remember { mutableStateOf<Pair<JSONObject, Boolean>?>(null) }
    val ed = p.optJSONObject("editor").takeIf { asking?.second != true }
    // Back at the list (a screen deleted, too): the next one picked shows its matches.
    LaunchedEffect(ed == null) { if (ed == null) editing = false }
    fun runItem(item: String, id: String?) {
        val list = ed == null
        desk.act("menu", "item" to item, "id" to id)
        if (desk.page.asks) asking = desk.page to list
    }
    asking?.let { (r, list) ->
        StepQuestion(r, close = { if (asking != null) { asking = null; if (list) desk.act("list") } }) { op, args ->
            asking = null
            desk.act(op, *args, "list" to true)
            // Refused (a name that is taken), it stays open and says why.
            if (list && desk.page.text("problem").isEmpty()) desk.act("list")
        }
    }
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (ed != null) IconButton(onClick = { if (editing && desk.table != null) editing = false else desk.act("list") }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, w("back")) }
                Text(if (ed == null) w("screener") else p.text("title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (ed == null) IconButton(onClick = { editing = true; desk.act("new") }) { Icon(Icons.Filled.Add, w("newScreen")) }
                else if (!editing) {
                    var listMenu by remember { mutableStateOf(false) }
                    Box {
                        val to = p.list("addTo")
                        IconButton(onClick = { listMenu = true }, enabled = to.isNotEmpty()) { Icon(Icons.AutoMirrored.Filled.PlaylistAdd, w("addToWatchlist")) }
                        DropdownMenu(listMenu, { listMenu = false }) { CoreMenuItems(to, close = { listMenu = false }, run = { runItem(it, null) }) }
                    }
                    IconButton(onClick = { editing = true }) { Icon(Icons.Filled.Tune, w("screener.edit")) }
                }
            }
            val error = p.text("problem")
            if (error.isNotEmpty()) Text(error, color = moveColor(-1), fontSize = 13.sp)
            else p.textOrNull("note")?.let { Text(it, color = dim, fontSize = 13.sp) }
            when {
                ed == null -> Screens(p, ::runItem)
                editing -> Editor(p, ed, desk, ::runItem) { desk.act("run"); if (desk.page.on("load")) editing = false }
                else -> Matches(desk, onDismiss)
            }
        }
    }
}

/** The screens: yours, then the built-in ones; a long press opens one's menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ColumnScope.Screens(p: JSONObject, run: (item: String, id: String?) -> Unit) {
    var menu by remember { mutableStateOf<String?>(null) }
    for (g in p.list("sections")) {
        Text(g.text("title"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        for (s in g.list("screens")) Box {
            val id = s.text("id")
            ListItem(
                headlineContent = { Text(s.text("name"), fontWeight = FontWeight.SemiBold) },
                supportingContent = { Text(s.text("summary"), maxLines = 2, overflow = TextOverflow.Ellipsis) },
                modifier = Modifier.combinedClickable(onLongClick = { menu = id }) { run("run", id) },
            )
            DropdownMenu(menu == id, { menu = null }) {
                CoreMenuItems(s.list("menu"), close = { menu = null }, run = { run(it, id) })
            }
        }
    }
    p.list("actions").firstOrNull { it.text("id") == "reset" }?.let { OutlinedButton(onClick = { run("reset", null) }) { Text(it.text("label")) } }
}

/** One of `[{id, label}]`, as a button with a menu. */
@Composable
private fun Pick(title: String, items: List<JSONObject>, now: String, set: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { menu = true }) {
            Text(title, Modifier.padding(end = 6.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(items.firstOrNull { it.text("id") == now }?.text("label") ?: "")
        }
        DropdownMenu(menu, { menu = false }) {
            for (u in items) DropdownMenuItem(text = { Text(u.text("label")) }, leadingIcon = { CheckMark(u.text("id") == now) }, onClick = { menu = false; set(u.text("id")) })
        }
    }
}

/** The screen's name, universe, filters and sort; `run` shows its matches, once the filters read. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun Editor(p: JSONObject, ed: JSONObject, desk: Desk, item: (String, String?) -> Unit, run: () -> Unit) {
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    OutlinedTextField(p.text("name"), { desk.set("name", it) }, label = { Text(w("name")) }, placeholder = { Text(p.text("title")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    Pick(w("screener.universe"), ed.list("universes"), ed.text("universe")) { desk.set("universe", it) }
    // The bars the moving-average, RSI, ADR and ATR filters are worked out on (the 50-day average is the 50-week one on Weekly).
    val frames = ed.list("timeframes")
    Segments(frames.map { it.text("label") }, frames.indexOfFirst { it.text("id") == ed.text("timeframe") }, size = 12.sp) { desk.set("timeframe", frames[it].text("id")) }
    Text(w("screener.filters"), style = MaterialTheme.typography.titleMedium)
    val filters = ed.list("filters")
    if (filters.isEmpty()) Text(w("screener.noFilters"), fontSize = 13.sp, color = dim)
    filters.forEachIndexed { i, f ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(f.text("label"), fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
            IconButton(onClick = { desk.act("removeFilter", "i" to i) }) { Icon(Icons.Filled.Close, w("screener.removeFilter")) }
        }
        if (f.on("choice")) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (c in f.list("choices")) {
                val on = c.on("on")
                FilterChip(selected = on, onClick = { desk.act("choice", "i" to i, "v" to c.text("label"), "on" to !on) }, label = { Text(c.text("label"), fontSize = 12.sp) })
            }
        }
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (k in listOf("min", "max")) OutlinedTextField(f.text(k), { desk.act(k, "i" to i, "v" to it) }, label = { Text(f.text(k + "Label")) }, singleLine = true,
                modifier = Modifier.weight(1f), keyboardActions = KeyboardActions(onDone = { run() }))
        }
    }
    var addMenu by remember { mutableStateOf(false) }
    var group by remember { mutableStateOf<String?>(null) }
    Box {
        OutlinedButton(onClick = { addMenu = true; group = null }) { Text(w("screener.addFilter")) }
        DropdownMenu(addMenu, { addMenu = false }) {
            val groups = ed.list("addFilter")
            val g = groups.firstOrNull { it.text("title") == group }
            if (g == null) for (x in groups) DropdownMenuItem(text = { Text(x.text("title")) }, onClick = { group = x.text("title") })
            else for (f in g.list("fields")) DropdownMenuItem(text = { Text(f.text("label")) }, onClick = { addMenu = false; desk.act("addFilter", "id" to f.text("id")) })
        }
    }
    // A flow row: a long field name pushes the order chip onto its own line instead of crushing it.
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.Center) {
        Pick(w("screener.sortBy"), ed.list("sorts"), ed.text("sort")) { desk.set("sort", it) }
        val desc = ed.on("desc")
        FilterChip(selected = desc, onClick = { desk.set("desc", !desc) }, label = { Text(w(if (desc) "screener.highest" else "screener.lowest")) })
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = run) { Text(w("screener.runShort")) }
        OpenItemActions(p.list("actions")) { item(it, null) }
    }
}

/** The matches: the symbol and name, then the columns the core gives a phone (a tap on a title sorts by it), the other
 *  numbers on a line under them. A long press opens a row's menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ColumnScope.Matches(desk: Desk, onDismiss: () -> Unit) {
    val (model, p, table) = Triple(desk.model, desk.page, desk.table)
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    val end = androidx.compose.ui.text.style.TextAlign.End
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        if (p.on("running")) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        Text(p.text("status"), color = dim, fontSize = 13.sp)
    }
    p.optJSONObject("empty")?.let {
        Text(it.text("title"), style = MaterialTheme.typography.titleMedium)
        Text(it.text("text"), color = dim)
        return
    }
    if (table == null) return
    val rows = table.list("rows")
    val cols = table.list("columns")
    val shown = table.optJSONArray("compact").each { getInt(it) }
    Row {
        Text(w("symbol"), Modifier.weight(1.6f), fontSize = 11.sp, color = dim)
        for (c in shown) Row(Modifier.weight(1f).clickable(onClickLabel = cols[c].text("help")) { desk.act("sortBy", "id" to cols[c].text("id")) }.padding(vertical = 6.dp),
            horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            when (cols[c].text("arrow")) {
                "up" -> Icon(Icons.Filled.ArrowDropUp, null, Modifier.size(14.dp), tint = dim)
                "down" -> Icon(Icons.Filled.ArrowDropDown, null, Modifier.size(14.dp), tint = dim)
            }
            Text(cols[c].text("label"), fontSize = 11.sp, color = dim, maxLines = 1)
        }
    }
    var menu by remember { mutableStateOf<String?>(null) }
    for (row in rows) Column(Modifier.fillMaxWidth().combinedClickable(onClickLabel = row.text("chartHelp"), onLongClick = { menu = row.text("symbol") }) { model.runList("open", "symbol" to row.text("symbol"), open = onDismiss) }.padding(vertical = 6.dp)) {
        val sym = row.text("symbol")
        DropdownMenu(menu == sym, { menu = null }) {
            CoreMenuItems(remember(sym, model.listView) { model.listMenu("match", "symbol" to sym) }, close = { menu = null },
                run = { model.runList(it, "symbol" to sym, open = onDismiss) })
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1.6f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TickerLogo(model, row.text("symbol"), 24.dp)
                Column {
                    Text(row.text("symbol"), fontWeight = FontWeight.SemiBold)
                    Text(row.text("name"), fontSize = 11.sp, color = dim, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            for (c in shown) Text(row.optJSONArray("cells")?.text(c) ?: "", Modifier.weight(1f), textAlign = end, maxLines = 1, color = moveColor(row.optJSONArray("tones")?.optInt(c) ?: 0, MaterialTheme.colorScheme.onSurface))
        }
        row.textOrNull("detail")?.let { Text(it, fontSize = 11.sp, color = dim) }
    }
    p.textOrNull("notes")?.let { Text(it, fontSize = 11.sp, color = dim) }
}
