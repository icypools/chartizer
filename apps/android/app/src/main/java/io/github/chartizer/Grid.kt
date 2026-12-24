package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

// The charts of the window (the core's windows.rs) on the chart tab: where each one is, their drawing, and the pins of the
// ones with a timeframe of their own.

/** Tells a chart at `f` what covers it beside the drawing tools (`boxes`, dp in the charts' area), so its drawings' labels
 *  stay clear. */
fun keepClear(chart: Long, f: FloatArray, boxes: List<Rect>) {
    chartText(chart, "keepouts", "boxes" to JSONArray(boxes.map { JSONArray(listOf((it.left - f[0]).toDouble(), (it.top - f[1]).toDouble(), it.width.toDouble(), it.height.toDouble())) }))
}

/** How far in what is `height` tall at `top` of a chart starts: `base`, or clear of the drawing tools beside it. */
fun besideTools(chart: Long, base: Float, top: Float, height: Float): Float =
    chartAsk(chart, "legendInset", "base" to base.toDouble(), "top" to top.toDouble(), "height" to height.toDouble())?.optDouble("left")?.toFloat() ?: base

/** Every chart at its frame; the active one outlined in `accent` when there are several. The core is told the charts' area
 *  and where the drawing tools are on it, which the legends keep clear of. */
fun DrawScope.drawCharts(model: ChartModel, accent: androidx.compose.ui.graphics.Color) {
    val tools = model.toolsBox?.let { JSONObject().put("x", it.left).put("y", it.top).put("w", it.width).put("h", it.height) }
    val at = model.here("windowFrames", "w" to size.width / density.toDouble(), "h" to size.height / density.toDouble(), "tools" to tools).optJSONArray("frames")
    val frames = List(at?.length() ?: 0) { i -> at!!.getJSONArray(i).let { r -> FloatArray(4) { r.getDouble(it).toFloat() } } }
    // Only a change: what sits over the active chart is laid out again then.
    if (frames.size != model.frames.size || frames.indices.any { !frames[it].contentEquals(model.frames[it]) }) model.frames = frames
    val nc = drawContext.canvas.nativeCanvas
    val text = hexColor(model.theme.text("text"))
    model.charts.forEachIndexed { i, c ->
        val f = frames.getOrNull(i) ?: return@forEachIndexed
        val chart = c.optLong("chart")
        if (i == model.active) keepClear(chart, f, listOfNotNull(model.legendBox))
        val list = Core.draw(chart, f[2], f[3]) ?: return@forEachIndexed
        nc.save()
        nc.translate(f[0] * density, f[1] * density)
        nc.clipRect(0f, 0f, f[2] * density, f[3] * density)
        ChartPainter.paint(nc, list, density)
        // The active chart has its legend and source label as views (LegendRows, SourceLabel).
        if (i != model.active) {
            drawCellLegend(nc, chart, f, density, text)
            val bottom = chartAsk(chart, "parts")?.optDouble("sourceLabelBottom")?.toFloat() ?: 0f
            model.sources.getOrNull(i)?.text("label")?.ifEmpty { null }?.let { drawCellSource(nc, it, f[2], f[3], besideTools(chart, 14f, f[3] - bottom - 20f, 20f), bottom, density, text, hexColor(model.theme.text("background"))) }
        }
        nc.restore()
    }
    if (frames.size > 1) frames.getOrNull(model.active)?.let { f ->
        drawRect(accent, androidx.compose.ui.geometry.Offset(f[0] * density + 1, f[1] * density + 1),
            androidx.compose.ui.geometry.Size(f[2] * density - 2, f[3] * density - 2), style = androidx.compose.ui.graphics.drawscope.Stroke(2 * density))
    }
}

/** A pin with its timeframe on each chart that has its own, bottom right of its prices; its menu goes back to the
 *  shared one (window.rs `marks`). */
@Composable
fun OwnTimeframes(model: ChartModel) {
    if (model.charts.size <= 1) return
    val marks = remember(model.view) { model.reads("marks").optJSONArray("result") } ?: return
    for (k in 0 until marks.length()) {
        val m = marks.optJSONObject(k) ?: continue
        val f = model.frames.getOrNull(k) ?: continue
        val chart = model.charts.getOrNull(k)?.optLong("chart") ?: continue
        val (axis, bottom) = remember(model.version, model.frames) {
            val parts = chartAsk(chart, "parts")
            (parts?.optDouble("axis")?.toFloat() ?: 0f) to (parts?.optDouble("sourceLabelBottom")?.toFloat() ?: 0f)
        }
        var menu by remember { mutableStateOf(false) }
        Box(Modifier.offset(f[0].dp, f[1].dp).size(f[2].dp, f[3].dp).padding(end = (axis + 6).coerceAtLeast(0f).dp, bottom = bottom.coerceAtLeast(0f).dp), contentAlignment = Alignment.BottomEnd) {
            Box {
                Surface(onClick = { menu = true }, shape = MaterialTheme.shapes.small, tonalElevation = 3.dp) {
                    Row(Modifier.padding(horizontal = 6.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Filled.PushPin, m.optString("tooltip"), Modifier.size(12.dp), tint = MaterialTheme.colorScheme.primary)
                        Text(m.optString("label"), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    }
                }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem(text = { Text(m.optString("item")) }, onClick = { menu = false; model.does("interval", "cell" to k) })
                }
            }
        }
    }
}

