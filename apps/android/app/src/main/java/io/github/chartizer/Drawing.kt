package io.github.chartizer

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.positionChangedIgnoreConsumed
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import org.json.JSONArray

/** A tool glyph from the core's shared path data (16 × 16), tinted like any icon. */
fun glyph(path: String): ImageVector =
    ImageVector.Builder(defaultWidth = 20.dp, defaultHeight = 20.dp, viewportWidth = 16f, viewportHeight = 16f)
        .addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.Black))
        .build()

/** Fingers on the charts: what they do is the core's (windows/pointer.rs); this passes their points on. A tap, two of
 *  them and a hold are told apart by `chartTaps`. */
suspend fun PointerInputScope.chartGestures(model: ChartModel) {
    fun at(p: Offset) = JSONArray(listOf((p.x / density).toDouble(), (p.y / density).toDouble()))
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        var last = down.position
        var pinched = false
        model.pointer("down", last, size, density)
        do {
            val event = awaitPointerEvent()
            // (Also the moves the hold took: the crosshair follows them.)
            val moved = event.changes.any { it.positionChangedIgnoreConsumed() }
            val on = event.changes.filter { it.pressed }
            on.firstOrNull()?.let { last = it.position }
            val takes = if (on.size > 1) {
                pinched = true
                moved && model.pointer("pinch", last, size, density, "fingers" to JSONArray(listOf(at(on[0].position), at(on[1].position)))).optBoolean("moved")
            } else {
                // The finger that stays goes on by itself.
                if (pinched) model.pointer("pinchEnd", last, size, density)
                pinched = false
                moved && on.isNotEmpty() && model.pointer("move", last, size, density).optBoolean("moved")
            }
            if (takes) event.changes.forEach { it.consume() }
        } while (on.isNotEmpty())
        model.pointer("cancel", last, size, density)
    }
}

/** The taps and holds on the charts. `placing`: a drawing tool is picked, and every tap is a point of it: none waits to
 *  see if a second follows. `held`: the finger shows the crosshair. */
suspend fun PointerInputScope.chartTaps(model: ChartModel, placing: Boolean, held: () -> Unit) {
    val double: (Offset) -> Unit = { model.pointer("double", it, size, density) }
    detectTapGestures(
        onDoubleTap = double.takeUnless { placing },
        onTap = { model.pointer("tap", it, size, density) },
        onLongPress = { if (model.pointer("hold", it, size, density).optBoolean("held")) held() },
    )
}

/** What to tap for the drawing tool picked, while it is. */
@Composable
fun ToolHint(model: ChartModel, modifier: Modifier = Modifier) {
    val hint = model.drawState.takeUnless { it.isNull("hint") }?.optString("hint") ?: return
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
    val ds = model.drawState
    var more by remember { mutableStateOf(moreOpen) }
    // Picked again, a tool is put down (the core's rule).
    fun setTool(name: String?) { model.edit("setTool", "tool" to name) }
    // Where they are, for the legends to keep clear of.
    val density = LocalDensity.current.density
    val placed = modifier.onGloballyPositioned { c -> model.toolsBox = c.boundsInParent().let { Rect(it.left / density, it.top / density, it.right / density, it.bottom / density) } }
    DisposableEffect(Unit) { onDispose { model.toolsBox = null } }
    // Folded to one button (the Mac's ToolRail; prefs.json "draw.railCollapsed").
    if (model.railFolded) {
        Surface(placed, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
            IconButton(onClick = { model.setPref("draw.railCollapsed", false) }) { Icon(Icons.Filled.Draw, w("showDrawingTools")) }
        }
        return
    }
    Surface(placed, shape = MaterialTheme.shapes.large, tonalElevation = 3.dp, shadowElevation = 2.dp) {
        // Scrolls when the chart is shorter than the strip (a phone held upright), so remove-all stays reachable.
        Column(Modifier.verticalScroll(rememberScrollState()).padding(2.dp)) {
            IconButton(onClick = { model.setPref("draw.railCollapsed", true) }, modifier = Modifier.height(28.dp)) {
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
            IconToggleButton(checked = ds.optBoolean("magnet"), onCheckedChange = { model.edit("magnet", "on" to it) }) {
                Icon(glyph(icons?.optString("magnet") ?: ""), ds.optString("magnetTip"))
            }
            // Lock chart in place: no moving, zooming or drawing by touch until unlocked (the core refuses the gestures).
            val locked = ds.optBoolean("locked")
            IconToggleButton(checked = locked, onCheckedChange = { model.edit("lock", "on" to it) }) {
                Icon(Icons.Filled.Lock, ds.optString("lockTip"),
                    tint = if (locked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f))
            }
            if (!ds.isNull("selected") && ds.has("selected")) {
                Box(Modifier.size(48.dp), contentAlignment = androidx.compose.ui.Alignment.Center) {
                    ColorChoice(ds.optString("color"), w("color")) { model.edit("setDrawingColor", "color" to it) }
                }
                IconButton(onClick = { model.run("deleteDrawing") }) { Icon(Icons.Filled.Delete, w("deleteDrawing")) }
            }
            IconButton(onClick = { model.edit("clearDrawings") }, enabled = ds.optBoolean("canClear")) {
                Icon(Icons.Filled.DeleteSweep, w("removeDrawings"))
            }
        }
    }
}
