package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject

// The Financials sheet (FinancialsView): Overview (valuation, revenue and EPS by quarter, next report's consensus),
// Earnings (EPS adjusted or GAAP, revenue; quarterly or annual, earlier / later, reported vs estimate with surprises),
// Estimates (actuals and the consensus fan), Dividends (per share by quarter or year, recent payments) and the income
// statement. The core fetches the data and draws the charts (cz_call finView).

/// A phone's short names and fewer periods; a window with room (a tablet, a foldable open) has the desktops'.
private var phone by mutableStateOf(true)

/// The group whose numbers show, by touch: its chart, as each card names it, and its place in it.
private var reading by mutableStateOf<Pair<String, Int>?>(null)
private fun reading(chart: String): Int? = reading?.takeIf { it.first == chart }?.second

/// The window's words and tabs, the core's (fin_view.rs `words`); "tab" is the one to open on.
private fun finWords(tab: String?): JSONObject = core("finWords", "phone" to phone, "tab" to tab)
private val words by derivedStateOf { finWords(null) }
private fun finWord(key: String): String = words.optString(key, key)

/** What the sheet's views are of; another one once the core has something newer. */
private class FinSource(private val symbol: String, private val dark: Boolean) {
    suspend fun view(tab: String, vararg kv: Pair<String, Any?>): JSONObject =
        Ci.io { core("finView", "symbol" to symbol, "tab" to tab, "phone" to phone, "dark" to dark, *kv) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FinancialsSheet(model: ChartModel, startTab: String?, startAnnual: Boolean, onDismiss: () -> Unit) {
    phone = !model.beside
    DisposableEffect(Unit) { onDispose { reading = null } }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = if (phone) BottomSheetDefaults.SheetMaxWidth else Dp.Unspecified) {
        // The chart's symbol; the title switches it in place (the chart follows).
        key(model.symbol) { FinancialsBody(model, model.symbol, startTab, startAnnual) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FinancialsBody(model: ChartModel, symbol: String, startTab: String?, startAnnual: Boolean) {
    val base = remember(phone, model.dark, model.revision("financials")) { FinSource(symbol, model.dark) }
    // The tab asked for, else the one last used ("fin.tab").
    val tabs = remember(phone) { words.optJSONArray("tabs").let { a -> List(a?.length() ?: 0) { a!!.getJSONArray(it).let { t -> Triple(t.getString(0), t.getString(1), t.getString(2)) } } } }
    var tab by remember { mutableStateOf(finWords(startTab).optString("tab")) }
    var overview by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(base) { overview = base.view("overview", "w" to 360) }
    run {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f)) {
            val ov = overview
            PanelSymbolSwitcher(model, symbol, onPick = model::open) {
                TickerLogo(model, symbol, 28.dp)
                Text(ov?.optString("name")?.takeIf { it.isNotEmpty() && it != "null" } ?: symbol, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(finWord("title"), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (ov?.optBoolean("refreshing") == true) CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp)
            }
            Spacer(Modifier.height(12.dp))
            when {
                ov == null || ov.optBoolean("loading") -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                ov.has("error") -> Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(ov.optString("heading"), style = MaterialTheme.typography.titleMedium)
                    Text(ov.optString("error"), color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                }
                else -> {
                    // Five tabs with the phone's short names; scrollable so none is cut off on a narrow screen.
                    PrimaryScrollableTabRow(selectedTabIndex = maxOf(0, tabs.indexOfFirst { it.first == tab }), edgePadding = 0.dp) {
                        tabs.forEach { (id, t, _) -> Tab(selected = tab == id, onClick = { tab = id; finWords(id) }, text = { Text(t, maxLines = 1) }) }
                    }
                    Spacer(Modifier.height(12.dp))
                    // A tap beside a chart puts its numbers away.
                    Column(Modifier.verticalScroll(rememberScrollState()).pointerInput(Unit) { detectTapGestures { reading = null } }, verticalArrangement = Arrangement.spacedBy(16.dp)) {
                        when (tab) {
                            "overview" -> Overview(ov, base)
                            "estimates" -> EstimatesCard(base, startAnnual)
                            "dividends" -> DividendsTab(base, startAnnual)
                            "statements" -> StatementsCard(base, startAnnual)
                            else -> {
                                MetricCard(base, "eps", startAnnual)
                                MetricCard(base, "revenue", startAnnual)
                            }
                        }
                        if (tabs.any { it.first == tab && it.third == "source" }) Text(ov.optString("source"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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

/// The core's chart `ops` for `c` (its height and axis); a tap or a finger drawn sideways shades a column of `items` (a
/// card's groups, the estimates' points) and shows its "tip" in a bubble.
@Composable
private fun FinChart(name: String, ops: String, c: JSONObject, items: JSONArray?) {
    val density = LocalDensity.current.density
    val n = items?.length() ?: 0
    BoxWithConstraints(Modifier.fillMaxWidth().height(c.optInt("height").dp)) {
        val plot = (maxWidth.value - c.optInt("axisWidth")).coerceAtLeast(10f)
        val slot = plot / maxOf(n, 1)
        Canvas(Modifier.fillMaxSize().pointerInput(name, n, plot) {
            detectReading { x ->
                val at = core("finColumn", "x" to (x / density).toDouble(), "w" to (plot + c.optInt("axisWidth")).toDouble(), "axis" to c.optInt("axisWidth"), "n" to n)
                reading = at.takeUnless { it.isNull("i") }?.let { name to it.getInt("i") }
            }
        }) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, ops, density) } }
        val i = reading(name) ?: return@BoxWithConstraints
        val tip = items?.optJSONObject(i)?.optJSONArray("tip") ?: return@BoxWithConstraints
        Surface(Modifier.offset((slot * (i + 0.5f) + 8f).coerceIn(0f, (plot - 130f).coerceAtLeast(0f)).dp, 20.dp),
            shape = RoundedCornerShape(6.dp), color = MaterialTheme.colorScheme.surfaceContainerHighest, shadowElevation = 2.dp) {
            Column(Modifier.padding(6.dp)) {
                for (k in 0 until tip.length()) {
                    val (text, tone) = tip.getJSONArray(k).let { it.getString(0) to it.getString(1) }
                    Text(text, fontSize = 12.sp, fontWeight = if (tone == "title") FontWeight.SemiBold else FontWeight.Normal, color = toneColor(tone))
                }
            }
        }
    }
}

@Composable
private fun Overview(ov: JSONObject, base: FinSource) {
    FinStats(ov.optJSONArray("stats") ?: JSONArray())
    var width by remember { mutableIntStateOf(0) }
    var drawn by remember { mutableStateOf<JSONArray?>(null) }
    val charts = ov.optJSONArray("charts") ?: JSONArray()
    val touched = (0 until charts.length()).firstOrNull { reading("overview$it") != null }
    LaunchedEffect(width, base, touched, reading) {
        if (width > 0) drawn = base.view("overview", "w" to width, "chart" to touched, "hover" to touched?.let { reading("overview$it") }).optJSONArray("charts")
    }
    for (i in 0 until charts.length()) {
        val c = charts.getJSONObject(i)
        FinCard {
            Text(c.optString("title"), style = MaterialTheme.typography.titleSmall)
            if (!c.isNull("empty")) Text(c.optString("empty"), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else ChartBox({ width = it }, c.optInt("height")) { drawn?.optJSONObject(i)?.let { d -> FinChart("overview$i", d.optString("ops"), d, d.optJSONArray("groups")) } }
        }
    }
    ov.optJSONObject("next")?.let { n ->
        FinCard {
            Text(n.optString("title"), style = MaterialTheme.typography.titleSmall)
            val lines = n.optJSONArray("lines") ?: JSONArray()
            for (i in 0 until lines.length()) Text(lines.getString(i), style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/// A chart's place in its card; tells its width in dp, which the core draws for.
@Composable
private fun ChartBox(onWidth: (Int) -> Unit, height: Int, content: @Composable () -> Unit) {
    val density = LocalDensity.current.density
    BoxWithConstraints(Modifier.fillMaxWidth().heightIn(min = height.dp)) {
        val w = (constraints.maxWidth / density).toInt()
        LaunchedEffect(w) { onWidth(w) }
        content()
    }
}

/// A text's color by its tone (fin_view.rs: "title", "value", "secondary", "up", "down").
@Composable
private fun toneColor(tone: String): Color = when (tone) {
    "up" -> moveColor(1)
    "down" -> moveColor(-1)
    "secondary" -> MaterialTheme.colorScheme.onSurfaceVariant
    else -> MaterialTheme.colorScheme.onSurface
}

private fun cellText(cell: JSONObject): String = if (cell.isNull("text")) "—" else cell.getString("text")

/// The core's rows under a chart, each value under its column; the row titles in the axis gutter.
@Composable
private fun FinRows(m: JSONObject) {
    val rows = m.optJSONArray("rows") ?: JSONArray()
    for (r in 0 until rows.length()) {
        val row = rows.getJSONObject(r)
        val cells = row.optJSONArray("cells") ?: JSONArray()
        Row(Modifier.fillMaxWidth()) {
            for (i in 0 until cells.length()) {
                val cell = cells.getJSONObject(i)
                Text(cellText(cell), Modifier.weight(1f), color = toneColor(cell.optString("tone")), fontSize = 11.sp, textAlign = TextAlign.Center, maxLines = 1)
            }
            Text(row.optString("title"), Modifier.width(m.optInt("axisWidth").dp).padding(start = 4.dp), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
        }
    }
}

/// The core's legend ([[title, color, dashed]]); `mark` for a plain entry.
@Composable
private fun FinLegend(m: JSONObject, mark: String) {
    val legend = m.optJSONArray("legend") ?: JSONArray()
    if (legend.length() > 0) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        for (i in 0 until legend.length()) {
            val l = legend.getJSONArray(i)
            Text((if (l.optBoolean(2)) "╍ " else mark) + l.getString(0), color = hexColor(l.getString(1)), style = MaterialTheme.typography.labelSmall, maxLines = 1)
        }
    }
}

@Composable
private fun MetricCard(base: FinSource, which: String, startAnnual: Boolean) {
    var annual by remember { mutableStateOf(startAnnual) }
    var basis by remember { mutableIntStateOf(0) }
    var shift by remember { mutableIntStateOf(0) }
    var width by remember { mutableIntStateOf(0) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    val name = "$which $annual $basis $shift"
    LaunchedEffect(annual, basis, shift, width, base, reading(name)) {
        if (width > 0) v = base.view(which, "annual" to annual, "basis" to basis, "shift" to shift, "w" to width, "hover" to reading(name))
    }
    FinCard {
        val m = v
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(m?.optString("title") ?: "", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            IconButton(onClick = { m?.let { shift = it.optInt("earlier") } }, enabled = m != null && !m.isNull("earlier")) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, finWord("earlier")) }
            IconButton(onClick = { m?.let { shift = it.optInt("later") } }, enabled = m != null && !m.isNull("later")) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, finWord("later")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Periods(annual, Modifier.weight(1f)) { annual = it; shift = 0 }
            val bases = m?.optJSONArray("bases").strings()
            if (bases.size > 1) Segments(bases, m?.optInt("basis") ?: 0, Modifier.weight(1f), 13.sp) { basis = it; shift = 0 }
        }
        if (m != null) FinLegend(m, "■ ")
        ChartBox({ width = it }, m?.optInt("height") ?: 0) {
            if (m != null && !m.isNull("empty")) Text(m.optString("empty"), color = MaterialTheme.colorScheme.onSurfaceVariant) else if (m != null) FinChart(name, m.optString("ops"), m, m.optJSONArray("groups"))
        }
        if (m != null) {
            FinRows(m)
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
private fun Periods(annual: Boolean, modifier: Modifier, onChange: (Boolean) -> Unit) =
    Segments(listOf(finWord("quarterly"), finWord("annual")), if (annual) 1 else 0, modifier, 13.sp) { onChange(it == 1) }

/// Estimates: EPS or revenue, quarterly or annual; the actual line and the consensus fan, then Actual / Average / High /
/// Low / # est. under each point.
@Composable
private fun EstimatesCard(base: FinSource, startAnnual: Boolean) {
    var revenue by remember { mutableStateOf(false) }
    var annual by remember { mutableStateOf(startAnnual) }
    var width by remember { mutableIntStateOf(0) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    val name = "estimates $revenue $annual"
    LaunchedEffect(revenue, annual, width, base, reading(name)) {
        if (width > 0) v = base.view("estimates", "metric" to if (revenue) "revenue" else "eps", "annual" to annual, "w" to width, "hover" to reading(name))
    }
    FinCard {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Segments(listOf(finWord("eps"), finWord("revenue")), if (revenue) 1 else 0, Modifier.weight(1f), 13.sp) { revenue = it == 1 }
            Periods(annual, Modifier.weight(1f)) { annual = it }
        }
        val m = v
        val empty = m != null && !m.isNull("empty")
        if (m != null && !empty) FinLegend(m, "━ ")
        ChartBox({ width = it }, if (empty) 0 else m?.optInt("height") ?: 0) {
            if (m != null && empty) Text(m.optString("empty"), Modifier.padding(vertical = 40.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            else if (m != null) FinChart(name, m.optString("ops"), m, m.optJSONArray("points"))
        }
        if (m != null && !empty) {
            FinRows(m)
            Text(m.optString("footnote"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/// Dividends: yield, annual amount, payout ratio and the next dates; dividends per share (adjusted or as paid); the
/// last eight payments, specials marked.
@Composable
private fun DividendsTab(base: FinSource, startAnnual: Boolean) {
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(base) { v = base.view("dividends", "w" to 360) }
    val m = v
    when {
        m == null -> Box(Modifier.fillMaxWidth().height(120.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
        !m.isNull("empty") -> Text(m.optString("empty"), Modifier.fillMaxWidth().padding(vertical = 48.dp), textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
        else -> {
            FinStats(m.optJSONArray("stats") ?: JSONArray())
            MetricCard(base, "dividends", startAnnual)
            FinCard {
                Text(finWord("recent"), style = MaterialTheme.typography.titleSmall)
                Row {
                    Text(finWord("exDate"), Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(finWord("amount"), Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                val recent = m.optJSONArray("recent") ?: JSONArray()
                for (i in 0 until recent.length()) {
                    val d = recent.getJSONObject(i)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(d.optString("date"), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(d.optString("amount"), style = MaterialTheme.typography.bodyMedium)
                            if (d.optBoolean("special")) {
                                Surface(shape = RoundedCornerShape(50), color = markColor.copy(alpha = 0.15f)) {
                                    Text(finWord("special"), Modifier.padding(horizontal = 6.dp, vertical = 1.dp), color = markColor, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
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
private fun StatementsCard(base: FinSource, startAnnual: Boolean) {
    var annual by remember { mutableStateOf(startAnnual) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(annual, base) { v = base.view("statements", "annual" to annual) }
    val rowH = 24.dp
    FinCard {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(v?.optString("title") ?: "", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Periods(annual, Modifier.width(200.dp)) { annual = it }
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
                                    Box(Modifier.height(rowH), contentAlignment = Alignment.CenterEnd) {
                                        Text(cellText(cell), fontSize = 12.sp, color = toneColor(cell.optString("tone")), maxLines = 1)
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
