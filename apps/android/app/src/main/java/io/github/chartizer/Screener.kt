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
import org.json.JSONArray
import org.json.JSONObject

// The stock screener on the phone: the saved and built-in screens, a screen's matches (tap one to chart it, or send them
// all to a watchlist) and its editor (universe, filters, sort). Its state and every rule are the core's
// (screener_desk.rs): the sheet sends what was done and draws the answer. The saved screens are prefs.json's
// "screener.screens". Debug hook: extra popup=screener, with screener=<screen name> for the screen to open.

private val screenerWords by lazy { core("screenerWords").optJSONObject("words") ?: JSONObject() }
private fun sw(k: String): String = screenerWords.optString(k, k)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScreenerSheet(model: ChartModel, open: String? = null, onDismiss: () -> Unit) {
    val desk = remember { Desk(model, "screenerDo", "screener", listOf("prefs", "watchlists"), "tableKey", "table").apply { act("open", "name" to open, "list" to true) } }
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
            if (list && desk.page.optString("problem").isEmpty()) desk.act("list")
        }
    }
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (ed != null) IconButton(onClick = { if (editing && desk.table != null) editing = false else desk.act("list") }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, sw("back")) }
                Text(if (ed == null) sw("screener") else p.optString("title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (ed == null) IconButton(onClick = { editing = true; desk.act("new") }) { Icon(Icons.Filled.Add, sw("newScreen")) }
                else if (!editing) {
                    var listMenu by remember { mutableStateOf(false) }
                    Box {
                        IconButton(onClick = { listMenu = true }, enabled = p.optBoolean("canAdd")) { Icon(Icons.AutoMirrored.Filled.PlaylistAdd, sw("addToWatchlist")) }
                        DropdownMenu(listMenu, { listMenu = false }) {
                            for (l in p.optJSONArray("addTo").objects()) {
                                DropdownMenuItem(text = { Text(l.optString("label")) }, onClick = { listMenu = false; desk.act("addMatches", "list" to l.get("id")) })
                                if (l.isNull("id")) HorizontalDivider()
                            }
                        }
                    }
                    IconButton(onClick = { editing = true }) { Icon(Icons.Filled.Tune, sw("edit")) }
                }
            }
            val error = p.optString("problem")
            if (error.isNotEmpty()) Text(error, color = moveColor(-1), fontSize = 13.sp)
            else p.optString("note").takeIf { it.isNotEmpty() }?.let { Text(it, color = dim, fontSize = 13.sp) }
            when {
                ed == null -> Screens(p, ::runItem)
                editing -> Editor(p, ed, desk, ::runItem) { desk.act("run"); if (desk.page.optBoolean("load")) editing = false }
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
    for (g in p.optJSONArray("sections").objects()) {
        Text(g.optString("title"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        for (s in g.optJSONArray("screens").objects()) Box {
            val id = s.optString("id")
            ListItem(
                headlineContent = { Text(s.optString("name"), fontWeight = FontWeight.SemiBold) },
                supportingContent = { Text(s.optString("summary"), maxLines = 2, overflow = TextOverflow.Ellipsis) },
                modifier = Modifier.combinedClickable(onLongClick = { menu = id }) { run("run", id) },
            )
            DropdownMenu(menu == id, { menu = null }) {
                CoreMenuItems(s.optJSONArray("menu") ?: JSONArray(), close = { menu = null }, run = { run(it, id) })
            }
        }
    }
    if (p.optBoolean("canReset")) OutlinedButton(onClick = { run("reset", null) }) { Text(sw("reset")) }
}

/** One of `[{id, label}]`, as a button with a menu. */
@Composable
private fun Pick(title: String, items: List<JSONObject>, now: String, set: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { menu = true }) { Text("$title: ${items.firstOrNull { it.optString("id") == now }?.optString("label") ?: now}") }
        DropdownMenu(menu, { menu = false }) {
            for (u in items) DropdownMenuItem(text = { Text(u.optString("label")) }, leadingIcon = { CheckMark(u.optString("id") == now) }, onClick = { menu = false; set(u.optString("id")) })
        }
    }
}

/** The screen's name, universe, filters and sort; `run` shows its matches, once the filters read. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun Editor(p: JSONObject, ed: JSONObject, desk: Desk, item: (String, String?) -> Unit, run: () -> Unit) {
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    OutlinedTextField(p.optString("name"), { desk.set("name", it) }, label = { Text(sw("name")) }, placeholder = { Text(p.optString("title")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    Pick(sw("universe"), ed.optJSONArray("universes").objects(), ed.optString("universe")) { desk.set("universe", it) }
    // The bars the moving-average, RSI, ADR and ATR filters are worked out on (the 50-day average is the 50-week one on Weekly).
    val frames = ed.optJSONArray("timeframes").objects()
    Segments(frames.map { it.optString("label") }, frames.indexOfFirst { it.optString("id") == ed.optString("timeframe") }, size = 12.sp) { desk.set("timeframe", frames[it].optString("id")) }
    Text(sw("filters"), style = MaterialTheme.typography.titleMedium)
    val filters = ed.optJSONArray("filters").objects()
    if (filters.isEmpty()) Text(sw("noFilters"), fontSize = 13.sp, color = dim)
    filters.forEachIndexed { i, f ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(f.optString("label"), fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
            IconButton(onClick = { desk.act("removeFilter", "i" to i) }) { Icon(Icons.Filled.Close, sw("removeFilter")) }
        }
        if (f.optBoolean("choice")) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (c in f.optJSONArray("choices").objects()) {
                val on = c.optBoolean("on")
                FilterChip(selected = on, onClick = { desk.act("choice", "i" to i, "v" to c.optString("label"), "on" to !on) }, label = { Text(c.optString("label"), fontSize = 12.sp) })
            }
        }
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (k in listOf("min", "max")) OutlinedTextField(f.optString(k), { desk.act(k, "i" to i, "v" to it) }, label = { Text(f.optString(k + "Label")) }, singleLine = true,
                modifier = Modifier.weight(1f), keyboardActions = KeyboardActions(onDone = { run() }))
        }
    }
    var addMenu by remember { mutableStateOf(false) }
    var group by remember { mutableStateOf<String?>(null) }
    Box {
        OutlinedButton(onClick = { addMenu = true; group = null }) { Text(sw("addFilter")) }
        DropdownMenu(addMenu, { addMenu = false }) {
            val groups = ed.optJSONArray("addFilter").objects()
            val g = groups.firstOrNull { it.optString("title") == group }
            if (g == null) for (x in groups) DropdownMenuItem(text = { Text(x.optString("title")) }, onClick = { group = x.optString("title") })
            else for (f in g.optJSONArray("fields").objects()) DropdownMenuItem(text = { Text(f.optString("label")) }, onClick = { addMenu = false; desk.act("addFilter", "id" to f.optString("id")) })
        }
    }
    // A flow row: a long field name pushes the order chip onto its own line instead of crushing it.
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.Center) {
        Pick(sw("sortBy"), ed.optJSONArray("sorts").objects(), ed.optString("sort")) { desk.set("sort", it) }
        val desc = ed.optBoolean("desc")
        FilterChip(selected = desc, onClick = { desk.set("desc", !desc) }, label = { Text(sw(if (desc) "highest" else "lowest")) })
    }
    val saved = p.optBoolean("saved")
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = run) { Text(sw("runShort")) }
        OutlinedButton(onClick = { desk.act("save") }, enabled = p.optBoolean("canSave")) { Text(sw(if (saved) "save" else "saveNew")) }
        if (p.optBoolean("canRevert")) OutlinedButton(onClick = { desk.act("revert") }) { Text(sw("revert")) }
        OutlinedButton(onClick = { item("duplicate", null) }) { Text(sw("duplicate")) }
        if (saved) OutlinedButton(onClick = { item("delete", null) }) { Text(sw("delete")) }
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
        if (p.optBoolean("running")) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        Text(p.optString("status"), color = dim, fontSize = 13.sp)
    }
    if (table == null) return
    val rows = table.optJSONArray("rows").objects()
    if (rows.isEmpty()) { Text(sw("emptyBody"), color = dim); return }
    val cols = table.optJSONArray("columns").objects()
    val shown = table.optJSONArray("compact")?.let { a -> List(a.length()) { a.getInt(it) } } ?: emptyList()
    Row {
        Text(sw("symbol"), Modifier.weight(1.6f), fontSize = 11.sp, color = dim)
        for (c in shown) Row(Modifier.weight(1f).clickable(onClickLabel = cols[c].optString("help")) { desk.act("sortBy", "id" to cols[c].optString("id")) }.padding(vertical = 6.dp),
            horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            when (cols[c].optString("arrow")) {
                "up" -> Icon(Icons.Filled.ArrowDropUp, null, Modifier.size(14.dp), tint = dim)
                "down" -> Icon(Icons.Filled.ArrowDropDown, null, Modifier.size(14.dp), tint = dim)
            }
            Text(cols[c].optString("label"), fontSize = 11.sp, color = dim, maxLines = 1)
        }
    }
    var menu by remember { mutableStateOf<String?>(null) }
    for (row in rows) Column(Modifier.fillMaxWidth().combinedClickable(onClickLabel = row.optString("chartHelp"), onLongClick = { menu = row.optString("symbol") }) { model.open(row.optString("symbol")); onDismiss() }.padding(vertical = 6.dp)) {
        val sym = row.optString("symbol")
        DropdownMenu(menu == sym, { menu = null }) {
            CoreMenuItems(remember(sym, model.listView) { model.listMenu("match", "symbol" to sym) }, close = { menu = null },
                run = { id -> if (model.runListItem(id, "symbol" to sym, open = { onDismiss() }).optBoolean("close")) onDismiss() })
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1.6f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TickerLogo(model, row.optString("symbol"), 24.dp)
                Column {
                    Text(row.optString("symbol"), fontWeight = FontWeight.SemiBold)
                    Text(row.optString("name"), fontSize = 11.sp, color = dim, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            for (c in shown) Text(row.optJSONArray("cells")?.optString(c) ?: "", Modifier.weight(1f), textAlign = end, maxLines = 1, color = moveColor(row.optJSONArray("tones")?.optInt(c) ?: 0, MaterialTheme.colorScheme.onSurface))
        }
        row.optString("detail").takeIf { it.isNotEmpty() }?.let { Text(it, fontSize = 11.sp, color = dim) }
    }
    p.optString("notes").takeIf { it.isNotEmpty() }?.let { Text(it, fontSize = 11.sp, color = dim) }
}
