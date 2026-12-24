package io.github.chartizer

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject
import androidx.compose.ui.text.AnnotatedString

// The legend's rows over the chart (ChartView's legend, the core's legend_rows.rs): the moving averages, the overlay
// indicators, the volume and the compared symbols at the top of the price chart, and each indicator pane's own at the
// top of its pane. No pointer hovers here, so, as on the iPhone, a tap opens what the row shows (its settings) and a
// long press its menu: hide, move, settings, remove. The chevron folds the rows to a count.

/** Another chart's legend in a grid (the core's legendLines), painted in the chart at `f`: each line cut with an
 * ellipsis at the price axis. */
fun drawCellLegend(nc: android.graphics.Canvas, chart: Long, f: FloatArray, density: Float, text: Color) {
    val v = chartAsk(chart, "legendLines") ?: return
    val paint = android.text.TextPaint().apply { textSize = 11 * density; isAntiAlias = true }
    val boxes = mutableListOf<Rect>()
    for (l in v.optJSONArray("lines").objects()) {
        var x = l.optDouble("x").toFloat() * density
        val end = x + l.optDouble("width").toFloat() * density
        val runs = l.getJSONArray("runs")
        for (i in 0 until runs.length()) {
            val r = runs.getJSONArray(i)
            val run = r.optString(0)
            paint.color = (if (r.isNull(1)) text else hexColor(r.optString(1))).toArgb()
            if (r.optBoolean(2)) paint.alpha = if (r.isNull(1)) 160 else 90
            val cut = android.text.TextUtils.ellipsize(run, paint, end - x, android.text.TextUtils.TruncateAt.END).toString()
            nc.drawText(cut, x, (l.optDouble("y").toFloat() + 4) * density, paint)
            if (cut != run) break
            x += paint.measureText(run) + 6 * density
        }
        val (left, y) = f[0] + l.optDouble("x").toFloat() to f[1] + l.optDouble("y").toFloat()
        boxes += Rect(left, y - 8, f[0] + minOf(x, end) / density, y + 8)
    }
    // For the next time it is drawn: where the lines are is known once it has been.
    keepClear(chart, f, boxes)
}

/** The rows over the chart area. */
@Composable
fun LegendRows(model: ChartModel) {
    // Read again once the chart has drawn: the panes' places come with its layout.
    var drawn by remember { mutableIntStateOf(0) }
    LaunchedEffect(model.version) { withFrameNanos { }; withFrameNanos { }; drawn = model.version }
    val v = remember(model.version, drawn, model.active) { model.ask("legendRows") } ?: return
    val plot = remember(model.version, drawn, model.active) { model.ask("parts")?.optJSONArray("plot") } ?: return
    val f = model.frames.getOrNull(model.active)
    val (x, y) = (f?.get(0) ?: 0f) to (f?.get(1) ?: 0f)
    // How far in `lines` rows at `top` of the chart start, and how wide they are up to the price axis.
    fun left(top: Float, lines: Int) = besideTools(model.chart, 4f, top, lines * 22f)
    fun width(left: Float) = Modifier.widthIn(max = (plot.optDouble(2).toFloat() - left - 4f).coerceAtLeast(60f).dp)
    val rows = v.optJSONArray("rows").objects()
    val fold = v.optJSONObject("fold")
    val compares = v.optJSONArray("compares").objects()
    val events = v.optJSONArray("events").objects()
    val top = plot.optDouble(1).toFloat() + 2f
    val start = left(top, 1 + rows.size + (if (fold == null) 0 else 1) + compares.size + events.size)
    val most = width(start)
    val density = LocalDensity.current.density
    Column(Modifier.padding(start = (x + start).dp, top = (y + top).dp).onGloballyPositioned { c ->
        model.legendBox = c.boundsInParent().let { Rect(it.left / density, it.top / density, it.right / density, it.bottom / density) }
    }) {
        // The first line: the prices of the bar (the symbol and timeframe too where there is room).
        val head = v.optJSONObject("head")?.optJSONArray("runs") ?: JSONArray()
        val line = buildAnnotatedString {
            for (i in 0 until head.length()) {
                val r = head.getJSONArray(i)
                val c = if (!r.isNull(1)) hexColor(r.optString(1)) else if (r.optBoolean(2)) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified
                withStyle(SpanStyle(color = c)) { append((if (i > 0) "  " else "") + r.optString(0)) }
            }
        }
        // Down to 80% before it is cut, as the core reckons (legend_rows.rs `legend_head`).
        var small by remember(line.length, start) { mutableFloatStateOf(1f) }
        val style = MaterialTheme.typography.labelMedium
        Text(line, style = style.copy(fontSize = style.fontSize * small, letterSpacing = 0.sp), maxLines = 1, overflow = TextOverflow.Ellipsis,
            onTextLayout = { if (it.hasVisualOverflow && small > 0.8f) small -= 0.05f }, modifier = most.padding(horizontal = 4.dp, vertical = 2.dp))
        for (r in rows) LegendRow(model, r, most)
        if (fold != null) {
            val folded = fold.optBoolean("folded")
            Row(Modifier.clickable(onClickLabel = fold.text("tip")) { model.run("foldLegend") }.padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(if (folded) Icons.Filled.KeyboardArrowDown else Icons.Filled.KeyboardArrowUp, fold.text("tip"), Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                if (folded) Text(fold.text("count"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        for (r in compares) LegendRow(model, r, most)
        for (r in events) Text(buildAnnotatedString { values(r) }, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = most.padding(horizontal = 4.dp, vertical = 2.dp))
    }
    for (r in v.optJSONArray("panes").objects()) {
        val at = (r.optDouble("y", 0.0).toFloat() + 2f).coerceAtLeast(0f)
        val paneStart = left(at, 1)
        Box(Modifier.padding(start = (x + paneStart).dp, top = (y + at).dp)) { LegendRow(model, r, width(paneStart)) }
    }
}

/** A row's numbers in their colors. */
private fun AnnotatedString.Builder.values(r: JSONObject) {
    for (x in r.optJSONArray("values").objects()) {
        val c = if (x.isNull("color")) Color.Unspecified else hexColor(x.optString("color"))
        withStyle(SpanStyle(color = if (x.optBoolean("dim") && c != Color.Unspecified) c.copy(alpha = 0.35f) else c)) { append((if (length == 0) "" else "  ") + x.optString("text")) }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun LegendRow(model: ChartModel, r: JSONObject, modifier: Modifier) {
    val key = r.optString("key")
    val hidden = r.optBoolean("hidden")
    var menu by remember(key) { mutableStateOf(false) }
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val shape = RoundedCornerShape(4.dp)
    Box {
        Row(
            modifier.combinedClickable(onLongClick = { menu = true }) { r.text("tap").ifEmpty { null }?.let { model.run(it, "key" to key) } ?: run { menu = true } }
                .then(if (r.optBoolean("selected")) Modifier.border(1.dp, MaterialTheme.colorScheme.primary, shape) else Modifier)
                .padding(horizontal = 4.dp, vertical = 3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (!r.isNull("dot")) { Box(Modifier.size(8.dp).background(hexColor(r.optString("dot")), CircleShape)); Spacer(Modifier.width(6.dp)) }
            Text(buildAnnotatedString {
                withStyle(if (r.isNull("dot")) SpanStyle(color = quiet) else SpanStyle(fontWeight = FontWeight.SemiBold)) { append(r.optString("title")) }
                values(r)
                if (!r.isNull("note")) withStyle(SpanStyle(color = quiet)) { append("  " + r.optString("note")) }
            }, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false).alpha(if (hidden) 0.4f else 1f))
            // What is hidden says so, and the eye brings it back.
            r.optJSONObject("eye")?.let { eye ->
                Icon(Icons.Filled.VisibilityOff, eye.text("tip"), Modifier.padding(start = 6.dp).size(16.dp).clickable { model.run(eye.text("id"), "key" to key) }, tint = quiet)
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            val items = remember(key, model.version, menu) { model.menu("legend", "key" to key) }
            CoreMenuItems(items, close = { menu = false }, run = { id -> model.run(id, "key" to key) })
        }
    }
}
