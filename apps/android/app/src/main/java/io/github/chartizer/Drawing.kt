package io.github.chartizer

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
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
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** A tool glyph from the core's shared path data (16 × 16), tinted like any icon. */
fun glyph(path: String): ImageVector =
    ImageVector.Builder(defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 16f, viewportHeight = 16f)
        .addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.Black))
        .build()

/** One gesture on the chart: what the fingers do is the core's (pointer.rs); this passes their points on. */
suspend fun PointerInputScope.chartGestures(model: ChartModel) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        // A drag from a line between charts resizes them (Grid.kt).
        if (dividerDrag(model, down)) return@awaitEachGesture
        // A touch on another chart makes it active; points are then in its own coordinates.
        val (cell, x, y) = model.cellAt(down.position.x / density, down.position.y / density)
        model.activate(cell)
        model.ask("pointerDown", "x" to x, "y" to y, "touch" to true)
        var (dx, dy) = 0.0 to 0.0
        var magnification = 1.0
        var pinch: Pair<Double, Double>? = null
        do {
            val event = awaitPointerEvent()
            // (Not the moves the crosshair's long press took.)
            if (event.changes.any { it.positionChanged() }) {
                val pan = event.calculatePan()
                dx += pan.x / density
                dy += pan.y / density
                if (event.changes.count { it.pressed && it.previousPressed } > 1) {
                    val at = pinch ?: event.calculateCentroid(useCurrent = false).let { c -> model.cellAt(c.x / density, c.y / density).let { it.second to it.third } }
                    pinch = at
                    magnification *= event.calculateZoom()
                    model.ask("pinch", "x" to at.first, "y" to at.second, "magnification" to magnification)
                }
                val moved = model.ask("pointerMove", "x" to x + dx, "y" to y + dy)?.optBoolean("moved") == true
                model.refresh()
                if (moved || pinch != null) event.changes.forEach { if (it.positionChanged()) it.consume() }
            }
        } while (event.changes.any { it.pressed })
        if (pinch != null) model.afterPointer(model.ask("pinchEnd"))
        model.afterPointer(model.ask("pointerUp"))
    }
}

/** What a gesture on the chart changed (the core's answer, pointer.rs), saved. */
fun ChartModel.afterPointer(r: JSONObject?) {
    if (r == null) return
    selectedSeries = if (r.isNull("series")) null else r.optString("series")
    if (r.optBoolean("zoom")) ask("candleWidth", "chart" to cellId(active), "zoom" to zoom)?.optJSONObject("zoom")?.let { zoom = it }
    if (r.optBoolean("save") || r.optBoolean("zoom")) afterSettingsChange()
    // The empty bars a scroll left past the newest candle are the right margin of every chart, saved in prefs.json. A
    // scroll is no edit: it makes no undo step.
    if (r.optBoolean("margin")) ask("keepMargin")?.optJSONObject("prefs")?.let {
        setFilePrefs(it)
        rebaseEdits()
    }
    ask("drawState")?.let { drawState = it }
    refresh()
}

fun ChartModel.setMagnet(on: Boolean) {
    ask("magnet", "on" to on)?.optJSONObject("prefs")?.let { setFilePrefs(it) }
    afterSettingsChange()
}

/** What to tap for the drawing tool picked, while it is. */
@Composable
fun ToolHint(model: ChartModel, modifier: Modifier = Modifier) {
    val tool = model.drawState.takeUnless { it.isNull("tool") }?.optString("tool") ?: return
    val hint = remember(tool) { model.cmd("tools")?.let { JSONArray(it) }.objects().firstOrNull { it.optString("name") == tool }?.optString("hint") } ?: return
    Surface(modifier, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
        Text(hint, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
    }
}

/** The drawing tools over the chart's left edge: the cursor, favorites, more tools, magnet, lock, color and delete for
 *  a selection, and remove-all. */
@Composable
fun DrawingTools(model: ChartModel, modifier: Modifier = Modifier, moreOpen: Boolean = false) {
    val tools = remember { model.cmd("tools")?.let { JSONArray(it) } ?: JSONArray() }
    val icons = remember { model.ask("icons") }
    val magnetIcon = icons?.optString("magnet") ?: ""
    val ds = model.drawState
    var more by remember { mutableStateOf(moreOpen) }
    // Picked again, a tool is put down (the core's rule).
    fun setTool(name: String?) { model.cmd("setTool", "tool" to name); model.afterSettingsChange() }
    // Where they are, for the legends to keep clear of.
    val density = LocalDensity.current.density
    val placed = modifier.onGloballyPositioned { c -> model.toolsBox = c.boundsInParent().let { Rect(it.left / density, it.top / density, it.right / density, it.bottom / density) } }
    DisposableEffect(Unit) { onDispose { model.toolsBox = null } }
    // Folded to one button (the Mac's ToolRail; prefs.json "draw.railCollapsed").
    if (model.railFolded) {
        Surface(placed, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
            IconButton(onClick = { model.setRailFolded(false) }) { Icon(Icons.Filled.Draw, w("showDrawingTools")) }
        }
        return
    }
    Surface(placed, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
        // Scrolls when the chart is shorter than the strip (a phone held upright), so remove-all stays reachable.
        Column(Modifier.verticalScroll(rememberScrollState()).padding(2.dp)) {
            IconButton(onClick = { model.setRailFolded(true) }, modifier = Modifier.height(28.dp)) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, w("hideDrawingTools"), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            // The cursor: lit while no tool is being placed; a tap puts the tool down (the Mac's).
            val noTool = !ds.has("tool") || ds.isNull("tool")
            IconToggleButton(checked = noTool, onCheckedChange = { setTool(null) }) { Icon(glyph(icons?.optString("cursor") ?: ""), w("cursor")) }
            HorizontalDivider(Modifier.width(40.dp).padding(vertical = 2.dp))
            for (i in 0 until tools.length()) {
                val t = tools.getJSONObject(i)
                if (!t.optBoolean("favorite")) continue
                val name = t.getString("name")
                IconToggleButton(checked = ds.optString("tool") == name, onCheckedChange = { setTool(name) }) {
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
                            trailingIcon = { if (ds.optString("tool") == t.getString("name")) Icon(Icons.Filled.Check, w("selected")) },
                            onClick = { more = false; setTool(t.getString("name")) })
                    }
                }
            }
            HorizontalDivider(Modifier.width(40.dp).padding(vertical = 2.dp))
            IconToggleButton(checked = ds.optBoolean("magnet"), onCheckedChange = { model.setMagnet(it) }) {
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
                    ColorChoice(ds.optString("color"), w("color")) { model.cmd("setDrawingColor", "color" to it); model.afterSettingsChange() }
                }
                IconButton(onClick = { model.runMenu("deleteDrawing") }) { Icon(Icons.Filled.Delete, w("deleteDrawing")) }
            }
            IconButton(onClick = { model.cmd("clearDrawings"); model.afterSettingsChange() }, enabled = ds.optInt("count") > 0) {
                Icon(Icons.Filled.DeleteSweep, w("removeDrawings"))
            }
        }
    }
}
