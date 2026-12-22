package io.github.chartizer

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DeleteSweep
import androidx.compose.material.icons.filled.Draw
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** A tool glyph from the core's shared path data (16 × 16), tinted like any icon. */
fun glyph(path: String): ImageVector =
    ImageVector.Builder(defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 16f, viewportHeight = 16f)
        .addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.Black))
        .build()

/**
 * One gesture on the chart: a drag that starts on the selected drawing moves it (a handle or the whole drawing);
 * otherwise one or two fingers pan and pinch-zoom the chart.
 */
suspend fun PointerInputScope.chartGestures(model: ChartModel, demo: Boolean = false) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        // A drag from a line between charts resizes them (Grid.kt).
        if (dividerDrag(model, down)) return@awaitEachGesture
        // A touch on another chart makes it active; points are then in its own coordinates.
        val (cell, x, y) = model.cellAt(down.position.x / density, down.position.y / density)
        model.activate(cell)
        val f = model.lastFrames.getOrNull(cell)
        val ox = if (model.cells.size > 1 && f != null) f[0] else 0f
        val oy = if (model.cells.size > 1 && f != null) f[1] else 0f
        // The same on an indicator pane's axis stretches that pane, saved with the indicator.
        val onPane = model.cmd("paneAxisBegin", "x" to x, "y" to y)?.let { JSONObject(it).opt("pane") } is Int
        if (onPane) {
            val y0 = down.position.y
            drag(down.id) { c ->
                model.cmd("paneAxisTo", "dy" to ((c.position.y - y0) / density).toDouble())
                model.refresh()
                c.consume()
            }
            model.cmd("paneAxisEnd")
            model.afterSettingsChange()
            return@awaitEachGesture
        }
        // A vertical drag on the price axis stretches (up) or squeezes (down) the scale; auto-fit goes off.
        val onAxis = model.cmd("scaleDragBegin", "x" to x, "y" to y)?.let { JSONObject(it).optBoolean("axis") } == true
        if (onAxis) {
            val y0 = down.position.y
            var moved = false
            drag(down.id) { c ->
                moved = true
                model.cmd("scaleDragTo", "dy" to ((c.position.y - y0) / density).toDouble())
                model.refresh()
                c.consume()
            }
            model.cmd("scaleDragEnd")
            if (moved) model.afterSettingsChange()
            return@awaitEachGesture
        }
        val onDrawing = model.cmd("dragBegin", "x" to x, "y" to y, "touch" to true)?.let { JSONObject(it).optBoolean("dragging") } == true
        if (onDrawing) {
            var moved = false
            drag(down.id) { c ->
                moved = true
                model.cmd("dragTo", "x" to (c.position.x / density - ox).toDouble(), "y" to (c.position.y / density - oy).toDouble())
                model.refresh()
                c.consume()
            }
            model.cmd("dragEnd")
            if (moved) model.afterSettingsChange()
            return@awaitEachGesture
        }
        var zoomed = false
        var panned = false
        do {
            val event = awaitPointerEvent()
            if (event.changes.any { it.positionChanged() }) {
                val pan = event.calculatePan()
                val zoom = event.calculateZoom()
                if (zoom != 1f) zoomed = true else panned = true
                model.edit {
                    Core.lib.cz_chart_pan(it, (pan.x / density).toDouble())
                    if (zoom != 1f) Core.lib.cz_chart_zoom(it, (1.0 / zoom))
                }
                event.changes.forEach { if (it.positionChanged()) it.consume() }
            }
        } while (event.changes.any { it.pressed })
        // The pinch is over: remember the zoom (Zoom.kt).
        if (zoomed) model.saveZoom() else if (panned) model.keepMargin()
    }
}

/** The pointer arrow of the strip's cursor button (16 × 16, as the tools' glyphs). */
private const val CURSOR_GLYPH = "M3,1L3,13L6.2,10.2L8.4,15L10.4,14.1L8.3,9.5L12.5,9.5Z"

/** The drawing tools over the chart's left edge: the cursor, favorites, more tools, magnet, lock, color and delete for
 *  a selection, and remove-all. */
@Composable
fun DrawingTools(model: ChartModel, modifier: Modifier = Modifier, moreOpen: Boolean = false) {
    val tools = remember { model.cmd("tools")?.let { JSONArray(it) } ?: JSONArray() }
    val magnetIcon = remember { model.cmd("icons")?.let { JSONObject(it).optString("magnet") } ?: "" }
    val ds = model.drawState
    var more by remember { mutableStateOf(moreOpen) }
    fun setTool(name: String?) { model.cmd("setTool", "tool" to name); model.afterSettingsChange() }
    // Folded to one button (the Mac's ToolRail; prefs.json "draw.railCollapsed").
    if (model.railFolded) {
        Surface(modifier, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
            IconButton(onClick = { model.setRailFolded(false) }) { Icon(Icons.Filled.Draw, w("showDrawingTools")) }
        }
        return
    }
    Surface(modifier, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
        // Scrolls when the chart is shorter than the strip (a phone held upright), so remove-all stays reachable.
        Column(Modifier.verticalScroll(rememberScrollState()).padding(2.dp)) {
            IconButton(onClick = { model.setRailFolded(true) }, modifier = Modifier.height(28.dp)) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, w("hideDrawingTools"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            // The cursor: lit while no tool is being placed; a tap puts the tool down (the Mac's).
            val noTool = !ds.has("tool") || ds.isNull("tool")
            IconToggleButton(checked = noTool, onCheckedChange = { setTool(null) }) { Icon(glyph(CURSOR_GLYPH), w("cursor")) }
            HorizontalDivider(Modifier.width(40.dp).padding(vertical = 2.dp))
            for (i in 0 until tools.length()) {
                val t = tools.getJSONObject(i)
                if (!t.optBoolean("favorite")) continue
                val name = t.getString("name")
                IconToggleButton(checked = ds.optString("tool") == name, onCheckedChange = { setTool(if (it) name else null) }) {
                    Icon(glyph(t.getString("icon")), t.optString("title"))
                }
            }
            Box {
                IconButton(onClick = { more = true }) { Icon(Icons.Filled.MoreVert, w("moreDrawingTools")) }
                DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                    for (i in 0 until tools.length()) {
                        val t = tools.getJSONObject(i)
                        if (t.optBoolean("favorite")) continue
                        DropdownMenuItem(text = { Text(t.optString("title")) }, leadingIcon = { Icon(glyph(t.getString("icon")), null) },
                            trailingIcon = { if (ds.optString("tool") == t.getString("name")) Icon(Icons.Filled.Check, "Selected") },
                            onClick = { more = false; setTool(t.getString("name")) })
                    }
                }
            }
            HorizontalDivider(Modifier.width(40.dp).padding(vertical = 2.dp))
            IconToggleButton(checked = ds.optBoolean("magnet"), onCheckedChange = { model.cmd("magnet", "on" to it); model.afterSettingsChange() }) {
                Icon(glyph(magnetIcon), w("magnet"))
            }
            // Lock chart in place: no moving, zooming or drawing by touch until unlocked (the core refuses the gestures).
            val locked = ds.optBoolean("locked")
            IconToggleButton(checked = locked, onCheckedChange = { model.cmd("lock", "on" to it); model.afterSettingsChange() }) {
                Icon(Icons.Filled.Lock, if (locked) w("unlockChart") else w("lockChart"),
                    tint = if (locked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f))
            }
            if (!ds.isNull("selected") && ds.has("selected")) {
                Box(Modifier.size(48.dp), contentAlignment = androidx.compose.ui.Alignment.Center) {
                    ColorChoicePublic(ds.optString("color")) { model.cmd("setDrawingColor", "color" to it); model.afterSettingsChange() }
                }
                IconButton(onClick = { model.cmd("deleteSelected"); model.afterSettingsChange() }) { Icon(Icons.Filled.Delete, w("deleteDrawing")) }
            }
            IconButton(onClick = { model.cmd("clearDrawings"); model.afterSettingsChange() }) {
                Icon(Icons.Filled.DeleteSweep, w("removeDrawings"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
