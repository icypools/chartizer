package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Portfolios (PortfolioView on the phone): the saved list with gains (tap to edit, Chart to open "PF:NAME"), and the
// editor: name, holdings (symbol, weight, long / short), start date and value, rebalance, dividends, base currency,
// the weights check, value now. portfolios.json is in the Swift shape; the core applies every edit.

private fun pfColor(h: String) = Color(android.graphics.Color.parseColor(h))

private fun ChartModel.portfoliosFile() = File(filesDir, "portfolios.json")

/** At start: the data layer learns the saved portfolios, so "PF:NAME" charts and quotes. */
fun ChartModel.initPortfolios() {
    val f = portfoliosFile()
    call(JSONObject().put("fn", "setPortfolios").put("file", readUser(f) ?: ""))
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PortfoliosSheet(model: ChartModel, onChart: (String) -> Unit, startEditing: Boolean = false, onDismiss: () -> Unit) {
    val file = remember { model.portfoliosFile() }
    var text by remember { mutableStateOf(readUser(file) ?: "") }
    var id by remember { mutableStateOf<String?>(null) }
    // Debug hook popup=portfolio-edit: the first portfolio's editor.
    var editing by remember { mutableStateOf(startEditing) }
    var error by remember { mutableStateOf<String?>(null) }
    var tick by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    fun edit(op: JSONObject) {
        val r = call(JSONObject().put("fn", "portfolioEdit").put("file", text).put("op", op).put("watchlists", model.watchlistJson))?.let { JSONObject(it) } ?: return
        error = r.optString("error").takeIf { r.has("error") && it.isNotEmpty() }
        if (r.optBoolean("changed")) { text = r.getString("file"); writeUser(file, text) }
        if (!r.isNull("id")) id = r.optString("id")
        if (r.has("watchlists") && !r.isNull("watchlists")) model.replaceWatchlists(r.getString("watchlists"))
    }
    LaunchedEffect(Unit) {
        // Currencies and the value now need the network: fetch, then show again.
        Ci.io { call(JSONObject().put("fn", "portfolioView").put("file", text).put("fetch", true)) }
        tick++
    }
    val v = remember(text, id, tick) { call(JSONObject().put("fn", "portfolioView").put("file", text).apply { id?.let { put("id", it) } })?.let { JSONObject(it) } }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(if (editing) v?.optString("name") ?: "Portfolio" else "Portfolios", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                if (editing) TextButton(onClick = { editing = false }) { Text("Done") }
                else {
                    // New from a watchlist: its symbols, equally weighted (the core resolves the list).
                    var fromMenu by remember { mutableStateOf(false) }
                    Box {
                        IconButton(onClick = { fromMenu = true }) { Icon(Icons.AutoMirrored.Filled.List, "New portfolio from a watchlist (equally weighted) or a sector basket (weighted by market cap)") }
                        DropdownMenu(fromMenu, { fromMenu = false }) {
                            val lists = runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull() ?: JSONArray()
                            for (k in 0 until lists.length()) {
                                val l = lists.getJSONObject(k)
                                val syms = l.optJSONArray("symbols") ?: JSONArray()
                                val any = (0 until syms.length()).any { val t = syms.optString(it); !t.startsWith("###") && !t.startsWith("PF:") && !t.startsWith("PFGEO:") }
                                if (any) DropdownMenuItem(text = { Text(l.optString("name")) }, onClick = { fromMenu = false; edit(JSONObject().put("op", "new").put("watchlist", l.optString("name"))); editing = true })
                            }
                            // The sector baskets: the S&P 500's stocks of one sector, weighted by market cap from their quotes.
                            HorizontalDivider()
                            val baskets = remember { call(JSONObject().put("fn", "baskets"))?.let { runCatching { JSONObject(it).optJSONArray("baskets") }.getOrNull() } ?: JSONArray() }
                            for (k in 0 until baskets.length()) {
                                val b = baskets.getJSONObject(k)
                                if (b.optBoolean("sector")) DropdownMenuItem(text = { Text(b.optString("label")) }, onClick = {
                                    fromMenu = false
                                    scope.launch {
                                        val h = Ci.io { call(JSONObject().put("fn", "basketHoldings").put("basket", b.optString("id"))) }?.let { runCatching { JSONObject(it) }.getOrNull() }
                                        if (h?.optJSONArray("holdings") != null) { edit(JSONObject().put("op", "new").put("name", h.optString("name")).put("holdings", h.getJSONArray("holdings"))); editing = true }
                                    }
                                })
                            }
                        }
                    }
                    IconButton(onClick = { edit(JSONObject().put("op", "new")); editing = true }) { Icon(Icons.Filled.Add, "New portfolio") }
                }
            }
            error?.let { Text(it, color = pfColor("#F23645"), fontSize = 13.sp) }
            if (v == null || v.has("error")) { Text("No portfolios yet. Add one with +.", color = MaterialTheme.colorScheme.onSurfaceVariant); return@Column }
            if (!editing) {
                val ps = v.optJSONArray("portfolios") ?: JSONArray()
                for (i in 0 until ps.length()) {
                    val p = ps.getJSONObject(i)
                    ListItem(
                        headlineContent = { Text(p.optString("name"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = { Text(p.optString("summary"), maxLines = 1) },
                        trailingContent = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                if (!p.isNull("gain")) { val g = p.getDouble("gain"); Text("%+.1f%%".format(g), color = pfColor(if (g >= 0) "#089981" else "#F23645")) }
                                TextButton(onClick = { onChart(p.getString("symbol")) }) { Text("Chart") }
                            }
                        },
                        modifier = Modifier.clickable { id = p.getString("id"); editing = true },
                    )
                }
                return@Column
            }
            val pid = v.optString("id")
            Text("Charts as ${v.optString("symbol")}", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            var name by remember(pid) { mutableStateOf(v.optString("name")) }
            OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, modifier = Modifier.fillMaxWidth(),
                trailingIcon = { if (name != v.optString("name")) TextButton(onClick = { edit(JSONObject().put("op", "rename").put("id", pid).put("name", name)) }) { Text("Save") } })
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Holdings", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                IconButton(onClick = { edit(JSONObject().put("op", "addHolding").put("id", pid)) }) { Icon(Icons.Filled.Add, "Add a holding") }
            }
            val hs = v.optJSONArray("holdings") ?: JSONArray()
            for (i in 0 until hs.length()) {
                val h = hs.getJSONObject(i)
                var sym by remember(pid, i, h.optString("symbol")) { mutableStateOf(h.optString("symbol")) }
                var wt by remember(pid, i, h.optDouble("weight")) { mutableStateOf(h.optDouble("weight").let { if (it % 1.0 == 0.0) it.toInt().toString() else it.toString() }) }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(sym, { sym = it.uppercase() }, singleLine = true, label = { Text("Symbol") }, modifier = Modifier.weight(1.3f),
                        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { edit(JSONObject().put("op", "setHolding").put("id", pid).put("holding", i).put("symbol", sym)) }))
                    OutlinedTextField(wt, { wt = it; it.toDoubleOrNull()?.let { w -> edit(JSONObject().put("op", "setHolding").put("id", pid).put("holding", i).put("weight", w)) } },
                        singleLine = true, label = { Text("%") }, modifier = Modifier.weight(0.8f), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal))
                    FilterChip(selected = h.optBoolean("short"), onClick = { edit(JSONObject().put("op", "setHolding").put("id", pid).put("holding", i).put("short", !h.optBoolean("short"))) },
                        label = { Text(if (h.optBoolean("short")) "Short" else "Long") })
                    IconButton(onClick = { edit(JSONObject().put("op", "removeHolding").put("id", pid).put("holding", i)) }) { Icon(Icons.Filled.Delete, "Remove this holding") }
                }
                h.optString("shown").takeIf { it.isNotEmpty() && it != "null" }?.let { Text(it, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            Text(v.optString("weightSummary"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            val probs = v.optJSONArray("problems") ?: JSONArray()
            for (i in 0 until probs.length()) Text(probs.getString(i), fontSize = 12.sp, color = pfColor("#F23645"))
            Text("Start and Rules", style = MaterialTheme.typography.titleMedium)
            // Typed, from the calendar or a quick date (Dates.kt).
            // The start is a calendar day: the core's startDay (a start at midnight UTC is that day in every zone).
            val startDate = runCatching { java.time.LocalDate.parse(v.optString("startDay")) }.getOrNull() ?: java.time.LocalDate.now().minusYears(1)
            DateField("Start Date", startDate, Modifier.fillMaxWidth()) { d, _ -> if (d.toString() != v.optString("startDay")) edit(JSONObject().put("op", "set").put("id", pid).put("start", d.toString())) }
            var sv by remember(pid, v.optDouble("startValue")) { mutableStateOf(v.optDouble("startValue").toLong().toString()) }
            OutlinedTextField(sv, { sv = it; it.toDoubleOrNull()?.takeIf { x -> x > 0 }?.let { x -> edit(JSONObject().put("op", "set").put("id", pid).put("startValue", x)) } },
                label = { Text("Starting Value") }, singleLine = true, modifier = Modifier.fillMaxWidth(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal))
            val opts = v.optJSONArray("rebalanceOptions") ?: JSONArray()
            Text("Rebalance", fontSize = 13.sp)
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                for (i in 0 until opts.length()) {
                    val o = opts.getJSONObject(i)
                    SegmentedButton(selected = v.optString("rebalance") == o.optString("value"), onClick = { edit(JSONObject().put("op", "set").put("id", pid).put("rebalance", o.optString("value"))) },
                        shape = SegmentedButtonDefaults.itemShape(i, opts.length())) { Text(o.optString("title"), fontSize = 12.sp, maxLines = 1) }
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) { Text("Reinvest Dividends"); Text("Paid into cash on the ex-date (shorts owe them)", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                Switch(v.optBoolean("dividends"), { edit(JSONObject().put("op", "set").put("id", pid).put("dividends", it)) })
            }
            var curMenu by remember { mutableStateOf(false) }
            Box {
                OutlinedButton(onClick = { curMenu = true }) { Text("Base Currency: ${v.optString("base")}") }
                DropdownMenu(curMenu, { curMenu = false }) {
                    val cs = v.optJSONArray("currencies") ?: JSONArray()
                    for (i in 0 until cs.length()) DropdownMenuItem(text = { Text(cs.getString(i)) }, leadingIcon = { CheckMark(cs.getString(i) == v.optString("base")) }, onClick = { curMenu = false; edit(JSONObject().put("op", "set").put("id", pid).put("base", cs.getString(i))) })
                }
            }
            v.optJSONObject("now")?.let { now ->
                // The core's table: a row a holding (weight at the start, now, P&L), then the value line.
                val dim = MaterialTheme.colorScheme.onSurfaceVariant
                Row {
                    Text("Now", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                    val cols = now.optJSONArray("columns") ?: JSONArray()
                    for (i in 0 until cols.length()) Text(cols.getString(i), Modifier.width(if (i == 2) 84.dp else 64.dp), color = dim, fontSize = 12.sp, textAlign = TextAlign.End)
                }
                val rows = now.optJSONArray("rows") ?: JSONArray()
                for (i in 0 until rows.length()) {
                    val r = rows.getJSONObject(i)
                    Row {
                        Text(r.optString("symbol"), Modifier.weight(1f))
                        Text(r.optString("start"), Modifier.width(64.dp), color = dim, textAlign = TextAlign.End)
                        Text(r.optString("now"), Modifier.width(64.dp), textAlign = TextAlign.End)
                        Text(r.optString("pnl"), Modifier.width(84.dp), textAlign = TextAlign.End,
                            color = if (r.optBoolean("up", true)) Color(0xFF089981) else Color(0xFFF23645))
                    }
                }
                if (now.has("valueLine")) Row {
                    Text("Value", Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
                    Text(now.optString("valueLine"), fontWeight = FontWeight.SemiBold)
                }
                if (now.has("note") && !now.isNull("note")) Text(now.optString("note"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { onChart(v.optString("symbol")) }, enabled = v.optBoolean("chartable", true)) { Text("Chart") }
                OutlinedButton(onClick = { edit(JSONObject().put("op", "duplicate").put("id", pid)) }) { Text("Duplicate") }
                var confirm by remember { mutableStateOf(false) }
                OutlinedButton(onClick = { confirm = true }) { Text("Delete") }
                if (confirm) AlertDialog(onDismissRequest = { confirm = false },
                    title = { Text("Delete “${v.optString("name")}”?") }, text = { Text("Its chart and its row in the Portfolios list go with it.") },
                    confirmButton = { TextButton(onClick = { confirm = false; edit(JSONObject().put("op", "delete").put("id", pid)); editing = false }) { Text("Delete") } },
                    dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancel") } })
            }
        }
    }
}
