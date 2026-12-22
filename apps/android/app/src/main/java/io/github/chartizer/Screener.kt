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
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// The stock screener on the phone: the saved and built-in screens, a screen's matches (tap one to chart it, or send them
// all to a watchlist) and its editor (universe, filters, sort). Its state and every rule are the core's
// (screener_desk.rs): the sheet sends what was done and draws the answer. The saved screens are prefs.json's
// "screener.screens". Debug hook: extra popup=screener, with screener=<screen name> for the screen to open.

private val screenerWords by lazy { callJson(JSONObject().put("fn", "screenerWords"))?.optJSONObject("words") ?: JSONObject() }
private fun sw(k: String): String = screenerWords.optString(k, k)

/** The sheet's desk in the core: its last answer, and the steps on it. */
private class ScreenerDesk(val model: ChartModel, val scope: CoroutineScope) {
    var page by mutableStateOf(JSONObject())
        private set
    /** The matches (an answer leaves them out while they are the same). */
    var table by mutableStateOf<JSONObject?>(null)
        private set

    /** A step (screener_desk.rs `act`) and its answer; a run follows in the background. */
    fun act(op: String, args: JSONObject = JSONObject()) {
        args.put("fn", "screenerDo").put("op", op)
        if (op != "min" && op != "max") {
            args.put("prefs", model.prefsText())
            args.put("lists", runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull())
        }
        if (table != null) args.put("have", page.optString("tableKey"))
        val r = callJson(args) ?: return
        r.optJSONObject("prefs")?.let { model.writeKeys(it) }
        r.optJSONObject("listEdit")?.let { model.editList(it) }
        if (r.isNull("tableKey")) table = null else r.optJSONObject("table")?.let { table = it }
        page = r
        if (r.optBoolean("load")) scope.launch {
            Ci.io { call(JSONObject().put("fn", "screenerRun")) }
            act("")
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScreenerSheet(model: ChartModel, demo: Boolean, open: String? = null, onChart: (String) -> Unit, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val desk = remember { ScreenerDesk(model, scope).apply { act("open", JSONObject().put("name", open).put("list", true).put("demo", demo)) } }
    DisposableEffect(Unit) { onDispose { desk.act("close") } }
    // A picked screen shows its matches, or its editor.
    var editing by remember { mutableStateOf(false) }
    val p = desk.page
    // A screen's menu item that asks first (its name, or whether to delete it): picked for it, with the list still showing.
    var asking by remember { mutableStateOf<String?>(null) }
    val ed = p.optJSONObject("editor").takeIf { asking == null }
    // Back at the list (a screen deleted, too): the next one picked shows its matches.
    LaunchedEffect(ed == null) { if (ed == null) editing = false }
    fun runScreen(op: String, id: String) {
        desk.act("pick", JSONObject().put("id", id).put("run", op == "run"))
        if (op != "run") asking = op
    }
    fun askDone(op: String, args: JSONObject) {
        asking = null
        desk.act(op, args)
        // Refused (a name that is taken), it stays open and says why.
        if (desk.page.optString("problem").isEmpty()) desk.act("list")
    }
    fun askEnd() { if (asking != null) { asking = null; desk.act("list") } }
    when (asking) {
        "duplicate" -> NameDialog(sw("saveTitle"), p.optString("copyName"), sw("screenName"), ::askEnd) { askDone("saveAs", JSONObject().put("name", it)) }
        "rename" -> NameDialog(sw("renameTitle"), p.optString("name"), sw("screenName"), ::askEnd) { askDone("rename", JSONObject().put("name", it)) }
        "delete" -> AlertDialog(onDismissRequest = ::askEnd, title = { Text(p.optString("deleteTitle")) },
            confirmButton = { TextButton(onClick = { askDone("delete", JSONObject().put("list", true)) }) { Text(sw("deleteButton")) } },
            dismissButton = { TextButton(onClick = ::askEnd) { Text(sw("cancel")) } })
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
                                DropdownMenuItem(text = { Text(l.optString("label")) }, onClick = { listMenu = false; desk.act("addMatches", JSONObject().put("list", l.get("id"))) })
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
                ed == null -> Screens(p, desk::act, ::runScreen)
                editing -> Editor(p, ed, desk::act) { desk.act("run"); if (desk.page.optBoolean("load")) editing = false }
                else -> Matches(model, p, desk.table, desk::act, onChart, onDismiss)
            }
        }
    }
}

private typealias ScreenerAct = (op: String, args: JSONObject) -> Unit

/** A button that asks first. */
@Composable
private fun Asks(label: String, title: String, body: String?, yes: String, go: () -> Unit) {
    var confirm by remember { mutableStateOf(false) }
    OutlinedButton(onClick = { confirm = true }) { Text(label) }
    if (confirm) AlertDialog(onDismissRequest = { confirm = false },
        title = { Text(title) }, text = body?.let { { Text(it) } },
        confirmButton = { TextButton(onClick = { confirm = false; go() }) { Text(yes) } },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text(sw("cancel")) } })
}

/** The screens: yours, then the built-in ones; a long press opens one's menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ColumnScope.Screens(p: JSONObject, act: ScreenerAct, run: (op: String, id: String) -> Unit) {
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
    if (p.optBoolean("canReset")) Asks(sw("reset"), sw("resetTitle"), sw("resetBody"), sw("resetButton")) { act("reset", JSONObject().put("list", true)) }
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
private fun Editor(p: JSONObject, ed: JSONObject, act: ScreenerAct, run: () -> Unit) {
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    fun set(k: String, v: Any) = act("set", JSONObject().put(k, v))
    OutlinedTextField(p.optString("name"), { set("name", it) }, label = { Text(sw("name")) }, placeholder = { Text(p.optString("title")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    Pick(sw("universe"), ed.optJSONArray("universes").objects(), ed.optString("universe")) { set("universe", it) }
    // The bars the moving-average, RSI, ADR and ATR filters are worked out on (the 50-day average is the 50-week one on Weekly).
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        val frames = ed.optJSONArray("timeframes").objects()
        frames.forEachIndexed { i, t ->
            SegmentedButton(selected = ed.optString("timeframe") == t.optString("id"), onClick = { set("timeframe", t.optString("id")) }, shape = SegmentedButtonDefaults.itemShape(i, frames.size)) { Text(t.optString("label"), fontSize = 12.sp) }
        }
    }
    Text(sw("filters"), style = MaterialTheme.typography.titleMedium)
    val filters = ed.optJSONArray("filters").objects()
    if (filters.isEmpty()) Text(sw("noFilters"), fontSize = 13.sp, color = dim)
    filters.forEachIndexed { i, f ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(f.optString("label"), fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
            IconButton(onClick = { act("removeFilter", JSONObject().put("i", i)) }) { Icon(Icons.Filled.Close, sw("removeFilter")) }
        }
        if (f.optBoolean("choice")) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (c in f.optJSONArray("choices").objects()) {
                val on = c.optBoolean("on")
                FilterChip(selected = on, onClick = { act("choice", JSONObject().put("i", i).put("v", c.optString("label")).put("on", !on)) }, label = { Text(c.optString("label"), fontSize = 12.sp) })
            }
        }
        else Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (k in listOf("min", "max")) OutlinedTextField(f.optString(k), { act(k, JSONObject().put("i", i).put("v", it)) }, label = { Text(f.optString(k + "Label")) }, singleLine = true,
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
            else for (f in g.optJSONArray("fields").objects()) DropdownMenuItem(text = { Text(f.optString("label")) }, onClick = { addMenu = false; act("addFilter", JSONObject().put("id", f.optString("id"))) })
        }
    }
    // A flow row: a long field name pushes the order chip onto its own line instead of crushing it.
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.Center) {
        Pick(sw("sortBy"), ed.optJSONArray("sorts").objects(), ed.optString("sort")) { set("sort", it) }
        val desc = ed.optBoolean("desc")
        FilterChip(selected = desc, onClick = { set("desc", !desc) }, label = { Text(sw(if (desc) "highest" else "lowest")) })
    }
    val saved = p.optBoolean("saved")
    var naming by remember { mutableStateOf(false) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = run) { Text(sw("runShort")) }
        OutlinedButton(onClick = { act("save", JSONObject()) }, enabled = p.optBoolean("canSave")) { Text(sw(if (saved) "save" else "saveNew")) }
        if (p.optBoolean("canRevert")) OutlinedButton(onClick = { act("revert", JSONObject()) }) { Text(sw("revert")) }
        OutlinedButton(onClick = { naming = true }) { Text(sw("duplicate")) }
        if (saved) Asks(sw("delete"), p.optString("deleteTitle"), null, sw("deleteButton")) { act("delete", JSONObject().put("list", true)) }
    }
    if (naming) NameDialog(sw("saveTitle"), p.optString("copyName"), sw("screenName"), onDismiss = { naming = false }) { act("saveAs", JSONObject().put("name", it)) }
}

/** The matches: the symbol and name, then the columns the core gives a phone (a tap on a title sorts by it), the other
 *  numbers on a line under them. A long press opens a row's menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ColumnScope.Matches(model: ChartModel, p: JSONObject, table: JSONObject?, act: ScreenerAct, onChart: (String) -> Unit, onDismiss: () -> Unit) {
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
        for (c in shown) Row(Modifier.weight(1f).clickable(onClickLabel = cols[c].optString("help")) { act("sortBy", JSONObject().put("id", cols[c].optString("id"))) }.padding(vertical = 6.dp),
            horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            when (cols[c].optString("arrow")) {
                "up" -> Icon(Icons.Filled.ArrowDropUp, null, Modifier.size(14.dp), tint = dim)
                "down" -> Icon(Icons.Filled.ArrowDropDown, null, Modifier.size(14.dp), tint = dim)
            }
            Text(cols[c].optString("label"), fontSize = 11.sp, color = dim, maxLines = 1)
        }
    }
    val scope = rememberCoroutineScope()
    var menu by remember { mutableStateOf<String?>(null) }
    for (row in rows) Column(Modifier.fillMaxWidth().combinedClickable(onClickLabel = row.optString("chartHelp"), onLongClick = { menu = row.optString("symbol") }) { onChart(row.optString("symbol")) }.padding(vertical = 6.dp)) {
        val sym = row.optString("symbol")
        DropdownMenu(menu == sym, { menu = null }) {
            CoreMenuItems(remember(sym, model.listView) { model.listMenu("match", JSONObject().put("symbol", sym)) }, close = { menu = null },
                run = { id ->
                    val r = model.runListItem(id, JSONObject().put("symbol", sym), scope, onChart)
                    if (r.optBoolean("close") && !r.has("open")) onDismiss()
                })
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1.6f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TickerLogo(row.optString("symbol"), 24.dp)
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
