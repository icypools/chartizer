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
import org.json.JSONArray
import org.json.JSONObject

// The legend's rows over the chart (ChartView's legend, the core's legend_rows.rs): the moving averages, the overlay
// indicators, the volume and the compared symbols at the top of the price chart, and each indicator pane's own at the
// top of its pane. No pointer hovers here, so, as on the iPhone, a tap opens what the row shows (its settings) and a
// long press its menu: hide, move, settings, remove. The chevron folds the rows to a count, as one setting for every chart
// (prefs.json "chart.legendFolded", the Mac's).

private fun ChartModel.setLegendFold(on: Boolean) {
    setRawPref("chart.legendFolded", on)
    legendFolded = on
}

/** The drawing tools' box as the core's legend calls take it; null without them. */
private fun ChartModel.toolsJson(): Any = toolsBox?.let { JSONObject().put("x", it.left).put("y", it.top).put("w", it.width).put("h", it.height) } ?: JSONObject.NULL

/** Another chart's legend in a grid (the core's legendLines), painted in the chart at `f`: each line cut with an
 * ellipsis at the price axis. */
fun drawCellLegend(nc: android.graphics.Canvas, model: ChartModel, chart: com.sun.jna.Pointer, f: FloatArray, density: Float) {
    val v = commandOn(chart, JSONObject().put("cmd", "legendLines").put("x", f[0].toDouble()).put("y", f[1].toDouble()).put("tools", model.toolsJson()).put("folded", model.legendFolded)) ?: return
    val paint = android.text.TextPaint().apply { textSize = 11 * density; isAntiAlias = true }
    val boxes = mutableListOf<Rect>()
    val plain = if (model.dark) android.graphics.Color.LTGRAY else android.graphics.Color.DKGRAY
    for (l in v.optJSONArray("lines").objects()) {
        var x = l.optDouble("x").toFloat() * density
        val end = x + l.optDouble("width").toFloat() * density
        val runs = l.getJSONArray("runs")
        for (i in 0 until runs.length()) {
            val r = runs.getJSONArray(i)
            val text = r.optString(0)
            paint.color = if (r.isNull(1)) plain else hexColor(r.optString(1)).toArgb()
            if (r.optBoolean(2)) paint.alpha = if (r.isNull(1)) 160 else 90
            val cut = android.text.TextUtils.ellipsize(text, paint, end - x, android.text.TextUtils.TruncateAt.END).toString()
            nc.drawText(cut, x, (l.optDouble("y").toFloat() + 4) * density, paint)
            if (cut != text) break
            x += paint.measureText(text) + 6 * density
        }
        val (left, y) = f[0] + l.optDouble("x").toFloat() to f[1] + l.optDouble("y").toFloat()
        boxes += Rect(left, y - 8, f[0] + minOf(x, end) / density, y + 8)
    }
    // For the next time it is drawn: where the lines are is known once it has been.
    keepClear(chart, f, boxes + listOfNotNull(model.toolsBox))
}

/** The rows over the chart area; `onSettings` opens a row's settings by its key ("st:<id>", "ma"). */
@Composable
fun LegendRows(model: ChartModel, onSettings: (String) -> Unit) {
    // Read again once the chart has drawn: the panes' places come with its layout.
    var drawn by remember { mutableIntStateOf(0) }
    LaunchedEffect(model.version) { withFrameNanos { }; withFrameNanos { }; drawn = model.version }
    val v = remember(model.version, drawn, model.active) { model.ask("legendRows") } ?: return
    val plot = remember(model.version, drawn, model.active) { model.ask("plotRect") } ?: return
    val f = model.lastFrames.getOrNull(model.active)
    val (x, y) = (f?.get(0) ?: 0f) to (f?.get(1) ?: 0f)
    // How far in `lines` rows at `top` start, clear of the drawing tools, and how wide they are up to the price axis.
    fun left(top: Float, lines: Int) = model.ask("legendInset", "tools" to model.toolsJson(), "x" to x.toDouble(), "base" to 4.0, "top" to top.toDouble(), "height" to lines * 22.0)
        ?.optDouble("left")?.toFloat() ?: 4f
    fun width(left: Float) = Modifier.widthIn(max = (plot.optDouble("w").toFloat() - left - 4f).coerceAtLeast(60f).dp)
    val rows = v.optJSONArray("rows").objects()
    val folded = model.legendFolded && rows.isNotEmpty()
    val compares = v.optJSONArray("compares").objects()
    val events = v.optJSONArray("events") ?: JSONArray()
    val top = y + plot.optDouble("y").toFloat() + 2f
    val start = left(top, 1 + (if (folded) 0 else rows.size) + (if (rows.isEmpty()) 0 else 1) + compares.size + events.length())
    val most = width(start)
    val density = LocalDensity.current.density
    Column(Modifier.padding(start = (x + start).dp, top = top.dp).onGloballyPositioned { c ->
        model.legendBox = c.boundsInParent().let { Rect(it.left / density, it.top / density, it.right / density, it.bottom / density) }
    }) {
        // The first line: the prices of the bar (the symbol and timeframe too where there is room).
        val head = v.optJSONObject("head")?.optJSONArray("runs") ?: JSONArray()
        Text(buildAnnotatedString {
            for (i in 0 until head.length()) {
                val r = head.getJSONArray(i)
                val c = if (!r.isNull(1)) hexColor(r.optString(1)) else if (r.optBoolean(2)) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified
                withStyle(SpanStyle(color = c)) { append((if (i > 0) "  " else "") + r.optString(0)) }
            }
        }, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = most.padding(horizontal = 4.dp, vertical = 2.dp))
        if (!folded) for (r in rows) LegendRow(model, r, most, onSettings)
        if (rows.isNotEmpty()) {
            val fold = v.optJSONObject("fold") ?: JSONObject()
            val tip = fold.optString(if (folded) "show" else "hide")
            Row(Modifier.clickable(onClickLabel = tip) { model.setLegendFold(!folded) }.padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(if (folded) Icons.Filled.KeyboardArrowDown else Icons.Filled.KeyboardArrowUp, tip, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                if (folded) Text(fold.optString("count"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        for (r in compares) LegendRow(model, r, most, onSettings)
        for (i in 0 until events.length()) Text(events.getString(i), style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp))
    }
    for (r in v.optJSONArray("panes").objects()) {
        val at = (y + r.optDouble("y", 0.0).toFloat() + 2f).coerceAtLeast(0f)
        val paneStart = left(at, 1)
        Box(Modifier.padding(start = (x + paneStart).dp, top = at.dp)) { LegendRow(model, r, width(paneStart), onSettings) }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun LegendRow(model: ChartModel, r: JSONObject, modifier: Modifier, onSettings: (String) -> Unit) {
    val key = r.optString("key")
    val hidden = r.optBoolean("hidden")
    var menu by remember(key) { mutableStateOf(false) }
    val settings = r.optJSONArray("buttons").objects().any { it.optString("id") == "settings" }
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val shape = RoundedCornerShape(4.dp)
    Box {
        Row(
            modifier.combinedClickable(onLongClick = { menu = true }) { if (settings) onSettings(key) else menu = true }
                .then(if (r.optBoolean("selected")) Modifier.border(1.dp, MaterialTheme.colorScheme.primary, shape) else Modifier)
                .padding(horizontal = 4.dp, vertical = 3.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (!r.isNull("dot")) { Box(Modifier.size(8.dp).background(hexColor(r.optString("dot")), CircleShape)); Spacer(Modifier.width(6.dp)) }
            Text(buildAnnotatedString {
                withStyle(if (r.isNull("dot")) SpanStyle(color = quiet) else SpanStyle(fontWeight = FontWeight.SemiBold)) { append(r.optString("title")) }
                for (x in r.optJSONArray("values").objects()) {
                    val c = if (x.isNull("color")) Color.Unspecified else hexColor(x.optString("color"))
                    withStyle(SpanStyle(color = if (x.optBoolean("dim") && c != Color.Unspecified) c.copy(alpha = 0.35f) else c)) { append("  " + x.optString("text")) }
                }
                if (!r.isNull("note")) withStyle(SpanStyle(color = quiet)) { append("  " + r.optString("note")) }
            }, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false).alpha(if (hidden) 0.4f else 1f))
            // What is hidden says so, and the eye brings it back.
            if (hidden) Icon(Icons.Filled.VisibilityOff, r.optJSONArray("buttons").objects().firstOrNull()?.optString("tip"),
                Modifier.padding(start = 6.dp).size(16.dp).clickable { model.runMenu("toggleHidden", key) }, tint = quiet)
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            val items = remember(key, model.version, menu) { model.legendMenu(key) }
            CoreMenuItems(items, close = { menu = false }, run = { id -> model.runMenu(id, key)?.let(onSettings) })
        }
    }
}
