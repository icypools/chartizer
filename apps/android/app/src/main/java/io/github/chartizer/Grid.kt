package io.github.chartizer

import androidx.compose.foundation.gestures.drag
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
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.sun.jna.NativeLong
import org.json.JSONArray
import org.json.JSONObject

// The charts of the window (the core's windows.rs) on the chart tab: where each one is, a finger on the lines between them,
// their drawing, and the pins of the ones with a timeframe of their own.

/** The charts' area (dp), as the core's calls about it take it. */
private fun area(size: IntSize, density: Float) = arrayOf<Pair<String, Any?>>("w" to size.width / density.toDouble(), "h" to size.height / density.toDouble(), "gap" to 4, "touch" to true)

private fun ChartModel.finger(phase: String, x: Float, y: Float, size: IntSize, density: Float): JSONObject =
    here("windowPointer", "phase" to phase, "x" to (x / density).toDouble(), "y" to (y / density).toDouble(), *area(size, density))

/** A double tap on a line between charts evens them out (true: there is one). */
fun ChartModel.dividerEven(x: Float, y: Float, size: IntSize, density: Float): Boolean =
    (!finger("double", x, y, size, density).isNull("divider")).also { if (it) redraw() }

/** A drag that starts on a line between charts moves it (true: the gesture was the line's). */
suspend fun AwaitPointerEventScope.dividerDrag(model: ChartModel, down: PointerInputChange): Boolean {
    if (model.finger("down", down.position.x, down.position.y, size, density).isNull("divider")) return false
    down.consume()
    var at = down.position
    drag(down.id) { c -> at = c.position; model.finger("move", at.x, at.y, size, density); model.redraw(); c.consume() }
    model.finger("up", at.x, at.y, size, density)
    return true
}

/** The chart at a point (dp) of the area, and the point in its own coordinates. */
fun ChartModel.cellAt(x: Float, y: Float): Triple<Int, Double, Double> {
    val i = frames.indexOfFirst { f -> x >= f[0] && x < f[0] + f[2] && y >= f[1] && y < f[1] + f[3] }.let { if (it < 0) active else it }
    val f = frames.getOrNull(i) ?: return Triple(active, x.toDouble(), y.toDouble())
    return Triple(i, (x - f[0]).toDouble(), (y - f[1]).toDouble())
}

fun ChartModel.activate(i: Int) {
    if (i == active) return
    hover(chart, -1.0, -1.0)
    does("activate", "cell" to i)
}

/** Tells a chart at `f` what covers it (`boxes`, dp in the charts' area), so its drawings' labels stay clear. */
fun keepClear(chart: Long, f: FloatArray, boxes: List<Rect>) {
    chartText(chart, "keepouts", "boxes" to JSONArray(boxes.map { JSONArray(listOf((it.left - f[0]).toDouble(), (it.top - f[1]).toDouble(), it.width.toDouble(), it.height.toDouble())) }))
}

/** Every chart at its frame; the active one outlined in `accent` when there are several. */
fun DrawScope.drawCharts(model: ChartModel, accent: androidx.compose.ui.graphics.Color) {
    val at = model.here("windowFrames", *area(IntSize(size.width.toInt(), size.height.toInt()), density)).optJSONArray("frames")
    val frames = List(at?.length() ?: 0) { i -> at!!.getJSONArray(i).let { r -> FloatArray(4) { r.getDouble(it).toFloat() } } }
    // Only a change: what sits over the active chart is laid out again then.
    if (frames.size != model.frames.size || frames.indices.any { !frames[it].contentEquals(model.frames[it]) }) model.frames = frames
    val nc = drawContext.canvas.nativeCanvas
    model.here("windowSync")
    model.charts.forEachIndexed { i, c ->
        val f = frames.getOrNull(i) ?: return@forEachIndexed
        val chart = c.optLong("chart")
        Core.lib.cz_chart_set_dark(NativeLong(chart), if (model.dark) 1 else 0)
        if (i == model.active) keepClear(chart, f, listOfNotNull(model.legendBox, model.toolsBox))
        val ops = Core.take(Core.lib.cz_chart_render(NativeLong(chart), f[2].toDouble(), f[3].toDouble())) ?: return@forEachIndexed
        nc.save()
        nc.translate(f[0] * density, f[1] * density)
        nc.clipRect(0f, 0f, f[2] * density, f[3] * density)
        ChartPainter.paint(nc, ops, density)
        // The active chart has its legend and source label as views (LegendRows, SourceLabel).
        if (i != model.active) {
            drawCellLegend(nc, model, chart, f, density)
            val bottom = chartAsk(chart, "sourceLabelBottom")?.optDouble("bottom")?.toFloat() ?: 0f
            model.sources.getOrNull(i)?.text("label")?.ifEmpty { null }?.let { drawCellSource(nc, it, f[2], f[3], bottom, density, model.dark) }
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
            val plot = chartAsk(chart, "plotRect")
            f[2] - (plot?.let { it.optDouble("x") + it.optDouble("w") }?.toFloat() ?: f[2]) to (chartAsk(chart, "sourceLabelBottom")?.optDouble("bottom")?.toFloat() ?: 0f)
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

/** The name a layout is saved as or renamed to: the menu's item again, with it. */
@Composable
fun LayoutNameDialog(model: ChartModel, ask: JSONObject?, onDone: () -> Unit) {
    if (ask == null) return
    NameDialog(ask.optString("title"), ask.optString("name"), ask.optString("placeholder"), onDismiss = onDone) { name ->
        onDone()
        model.does("menu", "id" to ask.optString("id"), "name" to name)
    }
}
