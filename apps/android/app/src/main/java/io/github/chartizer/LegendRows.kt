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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

// The legend's rows over the chart (ChartView's legend, the core's legend_rows.rs): the moving averages, the overlay
// indicators, the volume and the compared symbols at the top of the price chart, and each indicator pane's own at the
// top of its pane. No pointer hovers here, so, as on the iPhone, a tap opens what the row shows (its settings) and a
// long press its menu: hide, move, settings, remove. The chevron folds the rows to a count, as one setting for every chart
// (prefs.json "chart.legendFolded", the Mac's).

private const val FOLDED = "chart.legendFolded"

/** Bumped when the fold changes; the file is the setting (undo, sync and Reset rewrite it). */
private val foldRevision = mutableIntStateOf(0)

private fun ChartModel.prefsFileMap(): JSONObject = readUser(prefsFile)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

private fun ChartModel.setLegendFolded(on: Boolean) {
    val file = prefsFileMap()
    if (on) file.put(FOLDED, true) else file.remove(FOLDED)
    writeUser(prefsFile, file.toString(2))
    foldRevision.intValue++
}

/** A JSON list's objects. */
fun JSONArray?.objects(): List<JSONObject> = if (this == null) emptyList() else (0 until length()).map { getJSONObject(it) }

/** Another chart's legend in a grid (the core's legendLines), painted in the chart at `f`: each line cut with an
 * ellipsis at the price axis. */
fun drawCellLegend(nc: android.graphics.Canvas, model: ChartModel, chart: com.sun.jna.Pointer, f: FloatArray, density: Float) {
    val folded = model.prefsFileMap().optBoolean(FOLDED)
    val v = commandOn(chart, JSONObject().put("cmd", "legendLines").put("x", f[0].toDouble()).put("y", f[1].toDouble()).put("folded", folded)) ?: return
    val paint = android.text.TextPaint().apply { textSize = 11 * density; isAntiAlias = true }
    val plain = if (model.dark) android.graphics.Color.LTGRAY else android.graphics.Color.DKGRAY
    for (l in v.optJSONArray("lines").objects()) {
        var x = l.optDouble("x").toFloat() * density
        val end = x + l.optDouble("width").toFloat() * density
        val runs = l.getJSONArray("runs")
        for (i in 0 until runs.length()) {
            val r = runs.getJSONArray(i)
            val text = r.optString(0)
            paint.color = if (r.isNull(1)) plain else android.graphics.Color.parseColor(r.optString(1))
            if (r.optBoolean(2)) paint.alpha = if (r.isNull(1)) 160 else 90
            val cut = android.text.TextUtils.ellipsize(text, paint, end - x, android.text.TextUtils.TruncateAt.END).toString()
            nc.drawText(cut, x, (l.optDouble("y").toFloat() + 4) * density, paint)
            if (cut != text) break
            x += paint.measureText(text) + 6 * density
        }
    }
}

/** The rows over the chart area; `onSettings` opens a row's settings by its key ("st:<id>", "ma"). */
@Composable
fun LegendRows(model: ChartModel, onSettings: (String) -> Unit) {
    // Read again once the chart has drawn: the panes' places come with its layout.
    var drawn by remember { mutableIntStateOf(0) }
    LaunchedEffect(model.version) { withFrameNanos { }; withFrameNanos { }; drawn = model.version }
    // The last answer stays while a load holds the chart (the command is refused then).
    val last = remember { arrayOfNulls<JSONObject>(1) }
    remember(model.version, drawn, model.active) { model.cmd("legendRows")?.let { runCatching { JSONObject(it) }.getOrNull() } }?.let { last[0] = it }
    val v = last[0] ?: return
    val plotTop = remember(model.version, drawn, model.active) { model.cmd("plotRect")?.let { runCatching { JSONObject(it).optDouble("y", 0.0) }.getOrNull() } ?: 0.0 }
    val stamp = model.prefsFile.lastModified()
    val foldedSetting = remember(foldRevision.intValue, stamp) { model.prefsFileMap().optBoolean(FOLDED) }
    val f = model.lastFrames.getOrNull(model.active)?.takeIf { model.cells.size > 1 }
    val (x, y) = (f?.get(0) ?: 0f) to (f?.get(1) ?: 0f)
    val most = Modifier.widthIn(max = ((f?.get(2) ?: 400f) - 90f).coerceAtLeast(60f).dp)
    val rows = v.optJSONArray("rows").objects()
    val folded = foldedSetting && rows.isNotEmpty()
    Column(Modifier.padding(start = (x + 4).dp, top = (y + plotTop.toFloat() + 2f).dp)) {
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
            Row(Modifier.clickable(onClickLabel = tip) { model.setLegendFolded(!folded) }.padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(if (folded) Icons.Filled.KeyboardArrowDown else Icons.Filled.KeyboardArrowUp, tip, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                if (folded) Text(fold.optString("count"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        for (r in v.optJSONArray("compares").objects()) LegendRow(model, r, most, onSettings)
        val events = v.optJSONArray("events") ?: JSONArray()
        for (i in 0 until events.length()) Text(events.getString(i), style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp))
    }
    for (r in v.optJSONArray("panes").objects())
        Box(Modifier.padding(start = (x + 4).dp, top = (y + r.optDouble("y", 0.0).toFloat() + 2f).coerceAtLeast(0f).dp)) { LegendRow(model, r, most, onSettings) }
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
                Modifier.padding(start = 6.dp).size(16.dp).clickable { model.runLegendMenu(key, "toggleHidden", onSettings) }, tint = quiet)
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            val items = remember(key, model.version, menu) { model.legendMenu(key) }
            CoreMenuItems(items, close = { menu = false }, run = { id -> model.runLegendMenu(key, id, onSettings) })
        }
    }
}
