package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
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

// The Financials sheet: Overview, Earnings, Estimates, Dividends and the income statement. The core has the data, the
// words, what is picked and the charts (fin_desk.rs, the "finView" and "finCard" calls every app makes); this lays it out.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FinancialsSheet(model: ChartModel, onDismiss: () -> Unit) {
    // A phone's short names and fewer periods; a window with room (a tablet, a foldable open) has the desktops'.
    val phone = !model.beside
    DisposableEffect(Unit) { onDispose { model.here("finClose") } }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = if (phone) BottomSheetDefaults.SheetMaxWidth else Dp.Unspecified) {
        // The chart's symbol; the title switches it in place (the chart follows).
        key(model.symbol) { FinancialsBody(model, model.symbol, phone) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FinancialsBody(model: ChartModel, symbol: String, phone: Boolean) {
    fun ask(tab: String?) = core("finView", "symbol" to symbol, "tab" to tab, "phone" to phone)
    // Moves when something was picked: the core keeps what (the tab too).
    var turn by remember { mutableIntStateOf(0) }
    val page = remember(phone, turn, model.revision("financials"), model.revision("prefs"), model.revision("theme")) { ask(null) }
    fun pick(card: String, vararg what: Pair<String, Any?>) { model.here("finCard", "symbol" to symbol, "card" to card, "phone" to phone, *what); turn++ }
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f)) {
        PanelSymbolSwitcher(model) {
            TickerLogo(model, symbol, 28.dp)
            Text(page.text("name"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(w("financials"), style = MaterialTheme.typography.bodyMedium, color = dim)
            if (page.optBoolean("refreshing")) CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp)
        }
        Spacer(Modifier.height(12.dp))
        when {
            page.optBoolean("loading") -> Waiting()
            page.has("error") -> Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(page.text("heading"), style = MaterialTheme.typography.titleMedium)
                Text(page.text("error"), color = dim, textAlign = TextAlign.Center)
            }
            else -> {
                val tabs = page.optJSONArray("tabs").pairs()
                // Scrollable so none is cut off on a narrow screen.
                PrimaryScrollableTabRow(selectedTabIndex = maxOf(0, tabs.indexOfFirst { it.first == page.text("tab") }), edgePadding = 0.dp) {
                    for ((id, name) in tabs) Tab(selected = id == page.text("tab"), onClick = { ask(id); turn++ }, text = { Text(name, maxLines = 1) })
                }
                Spacer(Modifier.height(12.dp))
                val cards = page.optJSONArray("cards").strings()
                // A tap beside a chart puts its numbers away.
                Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).pointerInput(cards) { detectTapGestures { cards.firstOrNull()?.let { pick(it, "x" to JSONObject.NULL) } } },
                    verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    if (page.optBoolean("waiting")) Waiting()
                    page.text("empty").ifEmpty { null }?.let { Text(it, Modifier.fillMaxWidth().padding(vertical = 48.dp), textAlign = TextAlign.Center, color = dim) }
                    FinStats(page.optJSONArray("stats"), phone)
                    @Composable
                    fun Card(id: String, modifier: Modifier = Modifier) = key(id) {
                        FinCard(modifier, turn, model, { width -> model.here("finCard", "symbol" to symbol, "card" to id, "w" to width, "phone" to phone) }) { pick(id, it) }
                    }
                    // The overview's two side by side, or one above the other on a phone.
                    if (page.text("tab") == "overview" && !phone) Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) { for (id in cards) Card(id, Modifier.weight(1f)) }
                    else for (id in cards) Card(id)
                    page.optJSONObject("next")?.let { n -> FinBox(n.text("title")) { for (line in n.optJSONArray("lines").strings()) Text(line, style = MaterialTheme.typography.bodyMedium) } }
                    page.optJSONObject("recent")?.let { RecentDividends(it) }
                    page.text("source").ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = dim) }
                }
            }
        }
    }
}

@Composable
private fun Waiting() = Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }

@Composable
private fun FinBox(title: String?, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Card(modifier, colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
        Column(Modifier.padding(12.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            title?.let { Text(it, style = MaterialTheme.typography.titleSmall) }
            content()
        }
    }
}

/** Title / value pairs, two to a row on a phone, four elsewhere. */
@Composable
private fun FinStats(stats: JSONArray?, phone: Boolean) {
    val across = if (phone) 2 else 4
    val all = stats.pairs()
    if (all.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (row in all.chunked(across)) Row(Modifier.fillMaxWidth()) {
            for ((title, value) in row) Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(value, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            }
            repeat(across - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }
}

/** The last payments, specials marked. */
@Composable
private fun RecentDividends(r: JSONObject) = FinBox(r.text("title")) {
    Row { for (c in r.optJSONArray("columns").strings()) Text(c, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
    val rows = r.optJSONArray("rows")
    for (i in 0 until (rows?.length() ?: 0)) {
        val row = rows!!.getJSONArray(i)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(row.optString(0), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(row.optString(1), style = MaterialTheme.typography.bodyMedium)
                if (!row.isNull(2)) Surface(shape = RoundedCornerShape(50), color = markColor.copy(alpha = 0.15f)) {
                    Text(row.optString(2), Modifier.padding(horizontal = 6.dp, vertical = 1.dp), color = markColor, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

/** A text's color by its tone (fin_view.rs: "title", "value", "secondary", "up", "down"). */
@Composable
private fun toneColor(tone: String): Color = when (tone) {
    "up" -> moveColor(1)
    "down" -> moveColor(-1)
    "secondary" -> MaterialTheme.colorScheme.onSurfaceVariant
    else -> MaterialTheme.colorScheme.onSurface
}

/** A card (`ask` for its width in dp; again when `turn` moves): what can be picked on it, its chart with the rows under it, or the
 *  statement, and its note. */
@Composable
private fun FinCard(modifier: Modifier, turn: Int, model: ChartModel, ask: (Double) -> JSONObject, pick: (Pair<String, Any>) -> Unit) {
    val density = LocalDensity.current.density
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    BoxWithConstraints(modifier) {
        // (Inside the box's padding.)
        val width = constraints.maxWidth / density.toDouble() - 24
        val c = remember(width, turn, model.revision("financials"), model.revision("theme")) { ask(width) }
        FinBox(null) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(c.text("title"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                c.optJSONObject("steps")?.let { s ->
                    IconButton(onClick = { pick("step" to "earlier") }, enabled = s.optBoolean("earlier")) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, w("fin.earlier")) }
                    IconButton(onClick = { pick("step" to "later") }, enabled = s.optBoolean("later")) { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, w("fin.later")) }
                }
            }
            val choices = listOf("period" to c.optJSONObject("periods"), "choice" to c.optJSONObject("choice")).filter { it.second != null }
            if (choices.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((op, choice) in choices) Segments(choice!!.optJSONArray("names").strings(), choice.optInt("picked"), Modifier.weight(1f), 13.sp) { pick(op to it) }
            }
            when {
                !c.isNull("empty") -> Text(c.text("empty"), Modifier.padding(vertical = 40.dp), color = dim)
                c.has("columns") -> Statement(c)
                else -> {
                    FinLegend(c.optJSONArray("legend"))
                    FinChart(c) { pick("x" to it.toDouble()) }
                    FinRows(c)
                }
            }
            c.text("note").ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = dim) }
        }
    }
}

/** The core's chart; a tap or a finger drawn sideways shades a column and shows its numbers in a bubble. */
@Composable
private fun FinChart(c: JSONObject, read: (Float) -> Unit) {
    val density = LocalDensity.current.density
    val at by rememberUpdatedState(read)
    Box(Modifier.fillMaxWidth().height(c.optInt("height").dp)) {
        Canvas(Modifier.fillMaxSize().pointerInput(Unit) { detectReading { x -> at(x / density) } }) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, c.text("ops"), density) } }
        val tip = c.optJSONArray("tip").pairs()
        if (tip.isNotEmpty()) Surface(Modifier.offset(c.optDouble("tipX").dp, 20.dp),
            shape = RoundedCornerShape(6.dp), color = MaterialTheme.colorScheme.surfaceContainerHighest, shadowElevation = 2.dp) {
            Column(Modifier.padding(6.dp)) {
                for ((text, tone) in tip) Text(text, fontSize = 12.sp, fontWeight = if (tone == "title") FontWeight.SemiBold else FontWeight.Normal, color = toneColor(tone))
            }
        }
    }
}

/** The core's rows under a chart, each value under its column; the row titles in the axis gutter. */
@Composable
private fun FinRows(c: JSONObject) {
    for (row in c.optJSONArray("rows").objects()) Row(Modifier.fillMaxWidth()) {
        for (cell in row.optJSONArray("cells").objects())
            Text(cell.text("text"), Modifier.weight(1f), color = toneColor(cell.text("tone")), fontSize = 11.sp, textAlign = TextAlign.Center, maxLines = 1)
        Text(row.text("title"), Modifier.width(c.optInt("axisWidth").dp).padding(start = 4.dp), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}

/** The core's legend: [[title, color, "square" | "line" | "dashed"]]. */
@Composable
private fun FinLegend(legend: JSONArray?) {
    val n = legend?.length() ?: 0
    if (n > 0) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        for (l in List(n) { legend!!.getJSONArray(it) }) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            val (color, look) = hexColor(l.optString(1)) to l.optString(2)
            if (look == "square") Box(Modifier.size(10.dp).background(color, RoundedCornerShape(2.dp)))
            else Canvas(Modifier.size(14.dp, 10.dp)) {
                drawLine(color, Offset(0f, center.y), Offset(size.width, center.y), 2.dp.toPx(), pathEffect = if (look == "dashed") PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 2.dp.toPx())) else null)
            }
            Text(l.optString(0), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall, maxLines = 1)
        }
    }
}

/** The income statement: line titles fixed on the left, periods scrolling sideways (latest in view). */
@Composable
private fun Statement(c: JSONObject) {
    val rowH = 24.dp
    val rows = c.optJSONArray("rows").objects()
    @Composable
    fun Line(at: Alignment, content: @Composable () -> Unit) = Box(Modifier.height(rowH), contentAlignment = at) { content() }
    Row {
        Column(Modifier.width(124.dp)) {
            Spacer(Modifier.height(rowH))
            HorizontalDivider()
            for (row in rows) Line(Alignment.CenterStart) {
                val strong = row.optBoolean("strong")
                Text(row.text("title"), fontSize = 12.sp, maxLines = 1, fontWeight = if (strong) FontWeight.Medium else FontWeight.Normal,
                    color = if (strong) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        Row(Modifier.horizontalScroll(rememberScrollState(), reverseScrolling = true)) {
            c.optJSONArray("columns").strings().forEachIndexed { i, title ->
                Column(Modifier.width(64.dp), horizontalAlignment = Alignment.End) {
                    Line(Alignment.CenterEnd) { Text(title, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1) }
                    HorizontalDivider()
                    for (row in rows) Line(Alignment.CenterEnd) {
                        row.optJSONArray("cells")?.optJSONObject(i)?.let { Text(it.text("text"), fontSize = 12.sp, color = toneColor(it.text("tone")), maxLines = 1) }
                    }
                }
            }
        }
    }
}
