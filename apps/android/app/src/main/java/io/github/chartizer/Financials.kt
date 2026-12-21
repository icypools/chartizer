package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// The Financials sheet (FinancialsView): Overview (valuation, revenue and EPS by quarter, next report's consensus),
// Earnings (EPS adjusted or GAAP, revenue; quarterly or annual, earlier / later, reported vs estimate with surprises),
// Estimates (actuals and the consensus fan), Dividends (per share by quarter or year, recent payments) and the income
// statement. The core fetches the data and draws the charts (cz_call finView).

private val finTabs = listOf("overview" to "Overview", "earnings" to "EPS", "estimates" to "Estimates", "dividends" to "Dividends", "statements" to "Income")

private fun finColor(h: String) = Color(android.graphics.Color.parseColor(h))

private suspend fun finView(base: JSONObject, extra: JSONObject.() -> Unit): JSONObject? = Ci.io {
    val o = JSONObject(base.toString()).apply(extra)
    call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FinancialsSheet(model: ChartModel, demo: Boolean, startTab: String?, startAnnual: Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    // The chart's symbol; the title switches it in place (the chart follows).
    val symbol = panelSymbol(model)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        key(symbol) { FinancialsBody(model, demo, symbol, startTab, startAnnual) { s -> scope.launch { model.load(s, null, demo) } } }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FinancialsBody(model: ChartModel, demo: Boolean, symbol: String, startTab: String?, startAnnual: Boolean, switchTo: (String) -> Unit) {
    val base = remember { JSONObject().put("fn", "finView").put("symbol", symbol).put("demo", demo).put("dark", model.dark).put("phone", true) }
    var tab by remember { mutableIntStateOf(finTabs.indexOfFirst { it.first == startTab }.takeIf { it >= 0 } ?: 1) }
    var overview by remember { mutableStateOf<JSONObject?>(null) }
    var refreshing by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        // The copy kept from the last time shows at once, with a small spinner while the fresh one loads; a failed
        // refresh keeps it.
        val cached = if (demo) null else finView(base) { put("tab", "overview").put("w", 360).put("cached", true) }?.takeIf { !it.has("error") }
        if (cached != null) { overview = cached; refreshing = true }
        val fresh = finView(base) { put("tab", "overview").put("w", 360) }
        refreshing = false
        if (cached == null || (fresh != null && !fresh.has("error"))) overview = fresh
    }
    run {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f)) {
            val ov = overview
            PanelSymbolSwitcher(model, symbol, onPick = switchTo) {
                TickerLogo(symbol, 28.dp)
                Text(ov?.optString("name")?.takeIf { it.isNotEmpty() && it != "null" } ?: symbol, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Financials", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (refreshing) CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp)
            }
            Spacer(Modifier.height(12.dp))
            when {
                ov == null -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                ov.has("error") -> Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("No financials available for $symbol", style = MaterialTheme.typography.titleMedium)
                    Text(ov.optString("error"), color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                }
                else -> {
                    // Five tabs with the phone's short names; scrollable so none is cut off on a narrow screen.
                    PrimaryScrollableTabRow(selectedTabIndex = tab, edgePadding = 0.dp) {
                        finTabs.forEachIndexed { i, (_, t) -> Tab(selected = tab == i, onClick = { tab = i }, text = { Text(t, maxLines = 1) }) }
                    }
                    Spacer(Modifier.height(12.dp))
                    Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        when (tab) {
                            0 -> Overview(ov)
                            2 -> EstimatesCard(base, startAnnual)
                            3 -> DividendsTab(base, startAnnual)
                            4 -> StatementsCard(base, startAnnual)
                            else -> {
                                MetricCard(base, "eps", startAnnual)
                                MetricCard(base, "revenue", startAnnual)
                            }
                        }
                        if (tab != 4) Text(ov.optString("source"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

@Composable
private fun FinCard(content: @Composable ColumnScope.() -> Unit) {
    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
        Column(Modifier.padding(12.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
    }
}

@Composable
private fun Ops(ops: String, heightDp: Int) {
    val density = LocalDensity.current.density
    Canvas(Modifier.fillMaxWidth().height(heightDp.dp)) {
        drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, ops, density) }
    }
}

@Composable
private fun Overview(ov: JSONObject) {
    FinStats(ov.optJSONArray("stats") ?: JSONArray())
    ov.optJSONObject("next")?.let { n ->
        FinCard {
            Text(n.optString("title"), style = MaterialTheme.typography.titleSmall)
            val lines = n.optJSONArray("lines") ?: JSONArray()
            for (i in 0 until lines.length()) Text(lines.getString(i), style = MaterialTheme.typography.bodyMedium)
        }
    }
    val charts = ov.optJSONArray("charts") ?: JSONArray()
    for (i in 0 until charts.length()) {
        val c = charts.getJSONObject(i)
        FinCard {
            Text(c.optString("title"), style = MaterialTheme.typography.titleSmall)
            val ops = c.optString("ops")
            if (ops.isEmpty()) Text("No data", color = MaterialTheme.colorScheme.onSurfaceVariant) else Ops(ops, 170)
        }
    }
}

@Composable
private fun MetricCard(base: JSONObject, which: String, startAnnual: Boolean) {
    var annual by remember { mutableStateOf(startAnnual) }
    var basis by remember { mutableIntStateOf(0) }
    var shift by remember { mutableIntStateOf(0) }
    var width by remember { mutableIntStateOf(0) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    val window = 6
    LaunchedEffect(annual, basis, shift, width) {
        if (width > 0) v = finView(base) { put("tab", which).put("annual", annual).put("basis", basis).put("shift", shift).put("window", window).put("w", width) }
    }
    val density = LocalDensity.current.density
    FinCard {
        val m = v
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(m?.optString("title")?.takeIf { it.isNotEmpty() } ?: if (which == "eps") "EPS" else "Revenue", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            IconButton(onClick = { shift += window / 2 }, enabled = m != null && m.optInt("shift") < m.optInt("maxShift")) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, "Earlier periods") }
            IconButton(onClick = { shift = maxOf(0, shift - window / 2) }, enabled = m != null && m.optInt("shift") > 0) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "Later periods") }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            SingleChoiceSegmentedButtonRow(Modifier.weight(1f)) {
                listOf("Quarterly", "Annual").forEachIndexed { i, t ->
                    SegmentedButton(selected = annual == (i == 1), onClick = { annual = i == 1; shift = 0 }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(t, fontSize = 13.sp) }
                }
            }
            val bases = m?.optJSONArray("bases") ?: JSONArray()
            if (bases.length() > 1) {
                SingleChoiceSegmentedButtonRow(Modifier.weight(1f)) {
                    for (i in 0 until bases.length()) {
                        SegmentedButton(selected = m?.optInt("basis") == i, onClick = { basis = i; shift = 0 }, shape = SegmentedButtonDefaults.itemShape(i, bases.length())) { Text(bases.getString(i), fontSize = 13.sp) }
                    }
                }
            }
        }
        if (m != null && m.optBoolean("showEstimate")) {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Text("■ Reported", color = finColor("#2962FF"), style = MaterialTheme.typography.labelSmall)
                Text("■ Estimate", color = finColor("#B2B5BE"), style = MaterialTheme.typography.labelSmall)
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val w = (constraints.maxWidth / density).toInt()
            LaunchedEffect(w) { width = w }
            if (m != null) Ops(m.optString("ops"), 210) else Spacer(Modifier.height(210.dp))
        }
        if (m != null) {
            val groups = m.optJSONArray("groups") ?: JSONArray()
            val rows = mutableListOf("Reported" to "reportedText")
            if (m.optBoolean("showEstimate")) rows += "Estimate" to "estimateText"
            if (m.optBoolean("showSurprise")) rows += "Surprise" to "surpriseText"
            for ((title, key) in rows) {
                Row(Modifier.fillMaxWidth()) {
                    for (i in 0 until groups.length()) {
                        val g = groups.getJSONObject(i)
                        val t = if (g.isNull(key)) "—" else g.getString(key)
                        val c = when {
                            key == "surpriseText" && !g.isNull("surprise") -> finColor(if (g.getDouble("surprise") >= 0) "#089981" else "#F23645")
                            key == "reportedText" && !g.isNull(key) -> MaterialTheme.colorScheme.onSurface
                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                        }
                        Text(t, Modifier.weight(1f), color = c, fontSize = 11.sp, textAlign = TextAlign.Center, maxLines = 1)
                    }
                    Text(title, Modifier.width(58.dp).padding(start = 4.dp), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
            if (!m.isNull("note")) Text(m.optString("note"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/// Title / value pairs, two to a row.
@Composable
private fun FinStats(stats: JSONArray) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (r in 0 until (stats.length() + 1) / 2) {
            Row(Modifier.fillMaxWidth()) {
                for (c in 0..1) {
                    val i = r * 2 + c
                    Column(Modifier.weight(1f)) {
                        if (i < stats.length()) {
                            val s = stats.getJSONArray(i)
                            Text(s.getString(0), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(s.getString(1), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Toggle(a: String, b: String, second: Boolean, modifier: Modifier, onChange: (Boolean) -> Unit) {
    SingleChoiceSegmentedButtonRow(modifier) {
        listOf(a, b).forEachIndexed { i, t ->
            SegmentedButton(selected = second == (i == 1), onClick = { onChange(i == 1) }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(t, fontSize = 13.sp) }
        }
    }
}

/// Estimates: EPS or revenue, quarterly or annual; the actual line and the consensus fan, then Actual / Average / High /
/// Low / # est. under each point.
@Composable
private fun EstimatesCard(base: JSONObject, startAnnual: Boolean) {
    var revenue by remember { mutableStateOf(false) }
    var annual by remember { mutableStateOf(startAnnual) }
    var width by remember { mutableIntStateOf(0) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(revenue, annual, width) {
        if (width > 0) v = finView(base) { put("tab", "estimates").put("metric", if (revenue) "revenue" else "eps").put("annual", annual).put("w", width) }
    }
    val density = LocalDensity.current.density
    FinCard {
        Text("Estimates", style = MaterialTheme.typography.titleMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Toggle("EPS", "Revenue", revenue, Modifier.weight(1f)) { revenue = it }
            Toggle("Quarterly", "Annual", annual, Modifier.weight(1f)) { annual = it }
        }
        val m = v
        val empty = m != null && !m.isNull("empty")
        if (m != null && !empty) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                val legend = m.optJSONArray("legend") ?: JSONArray()
                for (i in 0 until legend.length()) {
                    val l = legend.getJSONArray(i)
                    Text((if (l.getBoolean(2)) "╍ " else "━ ") + l.getString(0), color = finColor(l.getString(1)), style = MaterialTheme.typography.labelSmall, maxLines = 1)
                }
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val w = (constraints.maxWidth / density).toInt()
            LaunchedEffect(w) { width = w }
            when {
                m == null -> Spacer(Modifier.height(260.dp))
                empty -> Text(m.optString("empty"), Modifier.padding(vertical = 40.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                else -> Ops(m.optString("ops"), 260)
            }
        }
        if (m != null && !empty) {
            val rows = m.optJSONArray("rows") ?: JSONArray()
            for (r in 0 until rows.length()) {
                val row = rows.getJSONObject(r)
                val cells = row.optJSONArray("cells") ?: JSONArray()
                Row(Modifier.fillMaxWidth()) {
                    for (i in 0 until cells.length()) {
                        val none = cells.isNull(i)
                        Text(if (none) "—" else cells.getString(i), Modifier.weight(1f), fontSize = 11.sp, textAlign = TextAlign.Center, maxLines = 1,
                            color = if (none) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
                    }
                    Text(row.optString("title"), Modifier.width(58.dp).padding(start = 4.dp), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
            Text(m.optString("footnote"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/// Dividends: yield, annual amount, payout ratio and the next dates; dividends per share (adjusted or as paid); the
/// last eight payments, specials marked.
@Composable
private fun DividendsTab(base: JSONObject, startAnnual: Boolean) {
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(Unit) { v = finView(base) { put("tab", "dividends").put("w", 360) } }
    val m = v
    when {
        m == null -> Box(Modifier.fillMaxWidth().height(120.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
        !m.isNull("empty") -> Text(m.optString("empty"), Modifier.fillMaxWidth().padding(vertical = 48.dp), textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
        else -> {
            FinStats(m.optJSONArray("stats") ?: JSONArray())
            MetricCard(base, "dividends", startAnnual)
            FinCard {
                Text("Recent dividends", style = MaterialTheme.typography.titleSmall)
                Row {
                    Text("Ex-Date", Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text("Amount", Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                val recent = m.optJSONArray("recent") ?: JSONArray()
                for (i in 0 until recent.length()) {
                    val d = recent.getJSONObject(i)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(d.optString("date"), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(d.optString("amount"), style = MaterialTheme.typography.bodyMedium)
                            if (d.optBoolean("special")) {
                                Surface(shape = RoundedCornerShape(50), color = finColor("#FF9800").copy(alpha = 0.15f)) {
                                    Text("Special", Modifier.padding(horizontal = 6.dp, vertical = 1.dp), color = finColor("#FF9800"), style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The income statement by quarter or year: line titles fixed on the left, periods scrolling sideways (latest in
/// view), margins dimmed under their lines, losses in red.
@Composable
private fun StatementsCard(base: JSONObject, startAnnual: Boolean) {
    var annual by remember { mutableStateOf(startAnnual) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(annual) { v = finView(base) { put("tab", "statements").put("annual", annual) } }
    val rowH = 24.dp
    FinCard {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Income Statement", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Toggle("Quarterly", "Annual", annual, Modifier.width(200.dp)) { annual = it }
        }
        val m = v
        when {
            m == null -> Box(Modifier.fillMaxWidth().height(120.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            !m.isNull("empty") -> Text(m.optString("empty"), Modifier.padding(vertical = 40.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else -> {
                val cols = m.optJSONArray("columns") ?: JSONArray()
                val rows = m.optJSONArray("rows") ?: JSONArray()
                Row {
                    Column(Modifier.width(124.dp)) {
                        Spacer(Modifier.height(rowH))
                        HorizontalDivider()
                        for (r in 0 until rows.length()) {
                            val row = rows.getJSONObject(r)
                            val strong = row.optBoolean("strong")
                            Box(Modifier.height(rowH), contentAlignment = Alignment.CenterStart) {
                                Text(row.optString("title"), fontSize = 12.sp, maxLines = 1, fontWeight = if (strong) FontWeight.Medium else FontWeight.Normal,
                                    color = if (strong) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                    Row(Modifier.horizontalScroll(rememberScrollState(), reverseScrolling = true)) {
                        for (c in 0 until cols.length()) {
                            Column(Modifier.width(64.dp), horizontalAlignment = Alignment.End) {
                                Box(Modifier.height(rowH), contentAlignment = Alignment.CenterEnd) {
                                    Text(cols.getString(c), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                                }
                                HorizontalDivider()
                                for (r in 0 until rows.length()) {
                                    val row = rows.getJSONObject(r)
                                    val cell = row.getJSONArray("cells").getJSONObject(c)
                                    val none = cell.isNull("text")
                                    val color = when {
                                        none -> MaterialTheme.colorScheme.onSurfaceVariant
                                        cell.optBoolean("negative") -> finColor("#F23645")
                                        row.optBoolean("strong") -> MaterialTheme.colorScheme.onSurface
                                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                                    }
                                    Box(Modifier.height(rowH), contentAlignment = Alignment.CenterEnd) {
                                        Text(if (none) "—" else cell.getString("text"), fontSize = 12.sp, color = color, maxLines = 1)
                                    }
                                }
                            }
                        }
                    }
                }
                Text(m.optString("footnote"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
