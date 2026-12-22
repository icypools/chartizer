package io.github.chartizer

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Portfolios on the phone: the saved ones (a tap charts one, the pencil edits it) and the editor: name, start, holdings,
// rules, the weights check and what it's worth now. Its state and every rule are the core's (portfolio_desk.rs): the sheet
// sends what was done and draws the answer. portfolios.json is in the shape every platform shares.


private fun ChartModel.portfoliosFile() = File(filesDir, "portfolios.json")
private fun ChartModel.portfoliosText() = readUser(portfoliosFile()) ?: ""

/** At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes. */
fun ChartModel.initPortfolios() {
    call(JSONObject().put("fn", "portfoliosChanged").put("new", portfoliosText()))
}

/** The portfolios' new text, saved; the watchlists, the layouts and the chart follow (portfolios.rs `follow`). */
private fun ChartModel.savePortfolios(text: String, scope: CoroutineScope, demo: Boolean) {
    val r = callJson(JSONObject().put("fn", "portfoliosChanged").put("old", portfoliosText()).put("new", text).put("layouts", readUser(layoutsFile) ?: ""))
    writeUser(portfoliosFile(), text)
    if (r != null && !r.isNull("layouts")) writeUser(layoutsFile, r.getString("layouts"))
    r?.optJSONObject("listEdit")?.let { editList(it) }
    r?.optJSONObject("chart")?.let { portfolioOnChart(it, scope, demo) }
}

/** What the portfolios do to the chart (the session's "portfolio"). */
private fun ChartModel.portfolioOnChart(v: JSONObject, scope: CoroutineScope, demo: Boolean) {
    val symbol = ask("portfolio", *v.keys().asSequence().map { it to v.get(it) }.toList().toTypedArray())?.takeIf { !it.isNull("load") }?.getString("load")
    afterSettingsChange()
    scope.launch {
        if (symbol != null) load(symbol, null, demo)
        else {
            Ci.io { loadChart(handle, "", "", demo, "compares") }
            loadExtrasLater()
            afterSettingsChange()
        }
    }
}

/** The sheet's desk in the core: its last answer, and the steps on it. */
private class PortfolioDesk(val model: ChartModel, val scope: CoroutineScope, val chartScope: CoroutineScope, val demo: Boolean, val close: () -> Unit) {
    var page by mutableStateOf(JSONObject())
        private set
    private var open = true

    /** A step (portfolio_desk.rs `act`) and its answer; what it needs from the network follows in the background. */
    fun act(op: String, vararg args: Pair<String, Any?>) {
        if (!open) return
        val typing = op == "set" || op == "holding"
        val req = JSONObject().put("fn", "portfolioDo").put("op", op)
        if (!typing) {
            val lists = runCatching { JSONObject(model.watchlistJson) }.getOrNull()
            req.put("file", model.portfoliosText()).put("lists", lists?.optJSONArray("watchlists")).put("list", lists?.optString("selectedListID"))
        }
        for ((k, v) in args) req.put(k, v ?: JSONObject.NULL)
        val r = callJson(req) ?: return
        if (op == "close") { open = false; return }
        if (!r.isNull("file")) model.savePortfolios(r.getString("file"), chartScope, demo)
        r.optJSONObject("listEdit")?.let { model.editList(it); return act("") }
        r.optJSONObject("chart")?.let { model.portfolioOnChart(JSONObject().put("chart", it), chartScope, demo); return close() }
        page = r
        if (r.optBoolean("load")) scope.launch {
            Ci.io { call(JSONObject().put("fn", "portfolioRun").put("typing", typing)) }
            act("")
        }
    }

    fun set(key: String, v: Any) = act("set", key to v)
}

private fun JSONObject.text(k: String) = if (isNull(k)) "" else optString(k)

/** A field whose text goes to the core as it is typed; it starts over with each new form. */
@Composable
private fun Typed(form: Any?, value: String, label: String, modifier: Modifier = Modifier, number: Boolean = false, onChange: (String) -> Unit) {
    var text by remember(form) { mutableStateOf(value) }
    OutlinedTextField(text, { text = it; onChange(it) }, label = { Text(label) }, singleLine = true, modifier = modifier,
        keyboardOptions = KeyboardOptions(keyboardType = if (number) KeyboardType.Decimal else KeyboardType.Text))
}

/** A button with a menu of `items` (id, label), the picked one checked; `pin`: a pin before it, and what it says. */
@Composable
private fun PickMenu(label: String, items: List<Pair<String?, String>>, picked: String?, pin: String? = null, onPick: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }, contentPadding = PaddingValues(horizontal = 8.dp)) {
            if (pin != null) Icon(Icons.Filled.PushPin, pin, Modifier.size(14.dp))
            Text(label)
        }
        DropdownMenu(open, { open = false }) {
            for ((id, text) in items) DropdownMenuItem(text = { Text(text) }, leadingIcon = { CheckMark(id == picked) }, onClick = { open = false; onPick(id) })
        }
    }
}

@Composable
private fun SwitchRow(title: String, note: String?, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title)
            note?.let { Text(it, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        Switch(on, onChange)
    }
}

/** `startNew`: opens on a new portfolio. `chartScope`: outlives the sheet, for the chart it loads as it closes. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun PortfoliosSheet(model: ChartModel, chartScope: CoroutineScope, demo: Boolean, startEditing: Boolean = false, startNew: Boolean = false, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    // Debug hook popup=portfolio-edit: opens in the editor.
    var editing by remember { mutableStateOf(startEditing || startNew) }
    val desk = remember {
        PortfolioDesk(model, scope, chartScope, demo, onDismiss).apply {
            // Opened on a portfolio's chart: that one.
            val at = model.ask("portfolio")?.optJSONObject("now") ?: JSONObject()
            act("open", *at.keys().asSequence().map { it to at.get(it) }.toList().toTypedArray(), "demo" to demo)
            if (startNew) act("new")
        }
    }
    DisposableEffect(Unit) { onDispose { desk.act("close") } }
    val p = desk.page
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    // A sector basket is weighted online: the editor waits for it. One that can't be made: back to the list, which says why.
    val making = p.optBoolean("running")
    var made by remember { mutableStateOf(false) }
    LaunchedEffect(making) {
        if (made && !making && p.text("problem").isNotEmpty()) editing = false
        made = making
    }
    // A row's menu, and the question before its Delete.
    var rowMenu by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf(false) }
    fun runRow(op: String, id: String) {
        when (op) {
            "chart" -> desk.act("chart", "id" to id)
            "edit", "duplicate" -> { desk.act(op, "id" to id); editing = true }
            // The question is about the open one.
            "delete" -> { desk.act("edit", "id" to id); deleting = true }
        }
    }
    if (deleting) AlertDialog(onDismissRequest = { deleting = false },
        title = { Text(p.text("deleteTitle")) }, text = { Text(p.text("deleteText")) },
        confirmButton = { TextButton(onClick = { deleting = false; desk.act("delete"); editing = false }) { Text(w("delete")) } },
        dismissButton = { TextButton(onClick = { deleting = false }) { Text(w("cancel")) } })
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (editing) IconButton(onClick = { editing = false }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, w("portfolios")) }
                Text(if (editing && !making) p.text("title") else w("portfolios"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, modifier = Modifier.weight(1f))
                if (editing) {
                    if (p.optBoolean("dirty") && !making) TextButton(onClick = { desk.act("save") }, enabled = p.optBoolean("canSave")) { Text(p.text("saveLabel")) }
                } else {
                    // New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
                    var from by remember { mutableStateOf(false) }
                    Box {
                        IconButton(onClick = { from = true }) { Icon(Icons.AutoMirrored.Filled.List, w("newPortfolioHelp")) }
                        DropdownMenu(from, { from = false }) {
                            for (l in p.optJSONObject("from")?.optJSONArray("lists").objects())
                                DropdownMenuItem(text = { Text(l.text("label")) }, onClick = { from = false; desk.act("newFrom", "list" to l.text("id")); editing = true })
                            HorizontalDivider()
                            Text(w("sectorBaskets"), Modifier.padding(horizontal = 12.dp, vertical = 6.dp), fontSize = 12.sp, color = dim)
                            for (b in p.optJSONObject("from")?.optJSONArray("baskets").objects())
                                DropdownMenuItem(text = { Text(b.text("label")) }, onClick = { from = false; desk.act("newBasket", "id" to b.text("id")); editing = true })
                        }
                    }
                    IconButton(onClick = { desk.act("new"); editing = true }) { Icon(Icons.Filled.Add, w("newPortfolio")) }
                }
            }
            if (editing && making) {
                Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                return@Column
            }
            if (!editing) {
                p.text("problem").takeIf { it.isNotEmpty() }?.let { Text(it, fontSize = 12.sp, color = MaterialTheme.colorScheme.error) }
                for (x in p.optJSONArray("portfolios").objects()) Box {
                  DropdownMenu(rowMenu == x.text("id"), { rowMenu = null }) {
                      CoreMenuItems(x.optJSONArray("menu") ?: JSONArray(), close = { rowMenu = null }, run = { runRow(it, x.text("id")) })
                  }
                  ListItem(
                    headlineContent = { Text(x.text("name"), fontWeight = FontWeight.SemiBold) },
                    supportingContent = { Text(x.text("summary"), maxLines = 1) },
                    trailingContent = {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            x.text("gainText").takeIf { it.isNotEmpty() }?.let { Text(it, color = moveColor(if (x.optBoolean("up")) 1 else -1)) }
                            IconButton(onClick = { runRow("edit", x.text("id")) }) { Icon(Icons.Filled.Edit, x.text("editHelp")) }
                        }
                    },
                    modifier = Modifier.combinedClickable(onLongClick = { rowMenu = x.text("id") }) { runRow("chart", x.text("id")) },
                  )
                }
                p.text("draftName").takeIf { it.isNotEmpty() }?.let { d -> ListItem(headlineContent = { Text(d, color = dim) }, modifier = Modifier.clickable { editing = true }) }
                Text(w("portfoliosNote"), fontSize = 12.sp, color = dim)
                return@Column
            }
            val e = p.optJSONObject("editor") ?: return@Column
            val form = p.opt("form")
            listOf(p.text("badge"), e.text("chartsAs")).filter { it.isNotEmpty() }.joinToString("  ·  ").let { Text(it, fontSize = 12.sp, color = dim) }
            Typed(form, e.text("name"), w("name"), Modifier.fillMaxWidth()) { desk.set("name", it) }
            // The start is a calendar day (the core's startDay).
            val start = runCatching { java.time.LocalDate.parse(e.text("startDay")) }.getOrNull() ?: java.time.LocalDate.now()
            key(form) { DateField(w("startDate"), start, Modifier.fillMaxWidth(), live = true) { d, _ -> desk.set("start", d.toString()) } }
            Typed(form, e.text("startText"), w("startingValue"), Modifier.fillMaxWidth(), number = true) { desk.set("startValue", it) }
            Text(w("rebalance"), fontSize = 13.sp)
            val opts = e.optJSONArray("rebalanceOptions").objects()
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                opts.forEachIndexed { i, o ->
                    SegmentedButton(selected = e.text("rebalance") == o.text("value"), onClick = { desk.set("rebalance", o.text("value")) },
                        shape = SegmentedButtonDefaults.itemShape(i, opts.size)) { Text(o.text("title"), fontSize = 12.sp, maxLines = 1) }
                }
            }
            SwitchRow(w("reinvest"), w("reinvestHelp"), e.optBoolean("dividends")) { desk.set("dividends", it) }
            val currencies = e.optJSONArray("currencies").objects().map { it.text("id") to it.text("label") }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(w("baseCurrency"), Modifier.weight(1f))
                PickMenu(currencies.firstOrNull { it.first == e.text("base") }?.second ?: e.text("base"), currencies, e.text("base")) { desk.set("base", it ?: "") }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(w("holdings"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                IconButton(onClick = { desk.act("addHolding") }) { Icon(Icons.Filled.Add, w("addHolding")) }
            }
            e.optJSONArray("holdings").objects().forEachIndexed { i, h ->
                // What is typed as a symbol, and its suggestions while it is; a picked one fills the field in again.
                var typed by remember(form) { mutableStateOf("") }
                var picks by remember(form) { mutableIntStateOf(0) }
                val found = searchView(model, typed)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Typed(form to picks, h.text("symbol"), w("symbol"), Modifier.weight(1.3f).onFocusChanged { if (!it.isFocused) typed = "" }) { typed = it; desk.act("holding", "i" to i, "symbol" to it) }
                    Typed(form, h.text("weightText"), "%", Modifier.weight(0.8f), number = true) { desk.act("holding", "i" to i, "weight" to it) }
                    FilterChip(selected = h.optBoolean("short"), onClick = { desk.act("holding", "i" to i, "short" to !h.optBoolean("short")) },
                        label = { Text(if (h.optBoolean("short")) w("sideShort") else w("sideLong")) })
                    IconButton(onClick = { desk.act("removeHolding", "i" to i) }) { Icon(Icons.Filled.Delete, w("removeHolding")) }
                }
                if (typed.isNotBlank()) SymbolSuggestions(found) { sym -> typed = ""; desk.act("holding", "i" to i, "symbol" to sym); picks++ }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(h.text("display"), Modifier.weight(1f), fontSize = 12.sp, color = dim, maxLines = 1)
                    PickMenu(h.text("shown").ifEmpty { "…" }, listOf<Pair<String?, String>>(null to h.text("automatic")) + currencies, h.text("currency").ifEmpty { null },
                        pin = if (h.optBoolean("pinned")) h.text("currencyHelp") else null) { desk.act("holding", "i" to i, "currency" to it) }
                }
            }
            Text(e.text("weightSummary"), fontSize = 12.sp, color = if (e.optBoolean("overLong")) warnColor else dim)
            val problems = e.optJSONArray("problems") ?: JSONArray()
            for (t in (0 until problems.length()).map { problems.getString(it) }) Text(t, fontSize = 12.sp, color = MaterialTheme.colorScheme.error)
            Text(w("holdingsNote"), fontSize = 12.sp, color = dim)
            e.optJSONObject("now")?.let { now ->
                // The core's table: a row a holding (weight at the start, now, P&L), then the value line.
                Row {
                    Text(w("now"), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                    val cols = now.optJSONArray("columns") ?: JSONArray()
                    for (i in 0 until cols.length()) Text(cols.getString(i), Modifier.width(if (i == 2) 84.dp else 64.dp), color = dim, fontSize = 12.sp, textAlign = TextAlign.End)
                }
                for (r in now.optJSONArray("rows").objects()) Row {
                    Text(r.text("symbol"), Modifier.weight(1f))
                    Text(r.text("start"), Modifier.width(64.dp), color = dim, textAlign = TextAlign.End)
                    Text(r.text("now"), Modifier.width(64.dp), textAlign = TextAlign.End)
                    Text(r.text("pnl"), Modifier.width(84.dp), textAlign = TextAlign.End, color = moveColor(if (r.optBoolean("up", true)) 1 else -1))
                }
                Row {
                    Text(w("portfolioValue"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
                    Text(now.text("valueLine"), fontWeight = FontWeight.SemiBold)
                }
                Text(now.text("note"), fontSize = 12.sp, color = dim)
            }
            SwitchRow(w("compareGeo"), null, e.optBoolean("geo")) { desk.set("geo", it) }
            SwitchRow(w("showNetVolume"), null, e.optBoolean("netVolume")) { desk.set("netVolume", it) }
            Text(w("openChartNote"), fontSize = 12.sp, color = dim)
            e.text("addToList").takeIf { it.isNotEmpty() }?.let { TextButton(onClick = { desk.act("addToList") }) { Text(it) } }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(onClick = { desk.act("chart") }, enabled = p.optBoolean("canChart")) { Text(w("openChart")) }
                if (p.optBoolean("saved")) {
                    if (p.optBoolean("dirty")) OutlinedButton(onClick = { desk.act("revert") }) { Text(w("revert")) }
                    IconButton(onClick = { desk.act("duplicate") }) { Icon(Icons.Filled.ContentCopy, w("duplicate")) }
                    IconButton(onClick = { deleting = true }) { Icon(Icons.Filled.Delete, w("delete")) }
                }
            }
        }
    }
}
