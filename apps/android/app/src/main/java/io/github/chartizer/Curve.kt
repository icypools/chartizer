package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.Canvas
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// The futures curve sheet (FuturesCurveView): summary tiles, overlay chips (1W / 1M / 3M / 1Y ago), the curve drawn
// by the core (cz_call curveView; a tap shows a contract's numbers), and the contract table.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CurveSheet(model: ChartModel, demo: Boolean, startOverlays: String?, onDismiss: () -> Unit) {
    val symbol = remember(model.loading, model.version) { commandOn(model.handle, JSONObject().put("cmd", "layout").put("includeSymbol", true))?.optString("symbol") ?: "" }
    val scope = rememberCoroutineScope()
    var again by remember { mutableStateOf(false) }
    var overlays by remember { mutableStateOf(startOverlays ?: model.rawPref("curve.overlays") as? String ?: "") }
    var width by remember { mutableIntStateOf(0) }
    var hoverX by remember { mutableStateOf<Float?>(null) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(symbol, overlays, width, hoverX, model.dark) {
        if (width == 0) return@LaunchedEffect
        v = Ci.io {
            val o = JSONObject().put("fn", "curveView").put("symbol", symbol).put("demo", demo).put("overlays", overlays)
                .put("w", width).put("h", 260).put("dark", model.dark).put("again", again)
            hoverX?.let { o.put("hover", it.toDouble()) }
            callJson(o)
        }
        again = true
    }
    val density = LocalDensity.current.density
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f)) {
            val m = v
            // The title switches the symbol in place (the chart follows).
            PanelSymbolSwitcher(model, symbol, onPick = { s -> scope.launch { model.load(s, null, demo) } }) {
                Text(m?.optString("title")?.takeIf { it.isNotEmpty() && it != "null" } ?: w("futuresCurve"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            m?.optString("subtitle")?.takeIf { it.isNotEmpty() && it != "null" }?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            Spacer(Modifier.height(12.dp))
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val w = (constraints.maxWidth / density).toInt()
                LaunchedEffect(w) { width = w }
            }
            when {
                m == null -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                !m.isNull("empty") -> Text(m.optString("empty"), color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
                // A tap beside the chart puts its numbers away.
                else -> Column(Modifier.verticalScroll(rememberScrollState()).pointerInput(Unit) { detectTapGestures { hoverX = null } }, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    val summary = m.optJSONArray("summary") ?: JSONArray()
                    for (r in 0 until (summary.length() + 1) / 2) {
                        Row(Modifier.fillMaxWidth()) {
                            for (c in 0..1) {
                                val i = r * 2 + c
                                Column(Modifier.weight(1f)) {
                                    if (i < summary.length()) {
                                        val s = summary.getJSONArray(i)
                                        Text(s.getString(0), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        Text(s.getString(1), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                                            color = if (s.isNull(2)) MaterialTheme.colorScheme.onSurface else hexColor(s.getString(2)))
                                    }
                                }
                            }
                        }
                    }
                    // Overlay chips that scroll sideways, as on the iPhone.
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        val today = m.getJSONObject("today")
                        Dot(hexColor(today.getString("color"))); Text(" " + today.getString("title"), fontSize = 13.sp, modifier = Modifier.padding(end = 6.dp))
                        val os = m.optJSONArray("overlays") ?: JSONArray()
                        for (i in 0 until os.length()) {
                            val o = os.getJSONObject(i)
                            val on = o.optBoolean("on")
                            val col = hexColor(o.getString("color"))
                            Row(
                                Modifier.background(if (on) col.copy(alpha = 0.18f) else MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(50))
                                    .border(1.dp, if (on) col else Color.Transparent, RoundedCornerShape(50))
                                    .clickable {
                                        call(JSONObject().put("fn", "curveToggle").put("overlays", overlays).put("id", o.getString("id")))?.let { overlays = JSONObject(it).getString("overlays") }
                                        model.setRawPref("curve.overlays", overlays)
                                    }
                                    .padding(horizontal = 10.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) { Dot(col); Text(" " + o.getString("title"), fontSize = 13.sp) }
                        }
                    }
                    Canvas(Modifier.fillMaxWidth().height(260.dp).pointerInput(Unit) {
                        detectReading { x -> hoverX = x / density }
                    }) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, m.optString("ops"), density) } }
                    m.optJSONObject("tip")?.let { tip ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                            Column(Modifier.padding(10.dp)) {
                                Text(tip.optString("title"), fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                                val ls = tip.optJSONArray("lines") ?: JSONArray()
                                for (i in 0 until ls.length()) {
                                    val l = ls.getJSONArray(i)
                                    Text(l.getString(0), fontSize = 12.sp, color = if (l.isNull(1)) MaterialTheme.colorScheme.onSurface else hexColor(l.getString(1)))
                                }
                            }
                        }
                    }
                    CurveTable(m.getJSONObject("table"))
                    Text(m.optString("source"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** A finger reading a chart: where it taps or is drawn sideways (px across). Up and down still scrolls what the chart is in. */
suspend fun PointerInputScope.detectReading(on: (Float) -> Unit) = awaitEachGesture {
    val down = awaitFirstDown()
    val drag = awaitHorizontalTouchSlopOrCancellation(down.id) { c, _ -> c.consume() }
    if (drag != null) {
        on(drag.position.x)
        horizontalDrag(drag.id) { on(it.position.x); it.consume() }
    } else currentEvent.changes.firstOrNull { it.id == down.id && it.changedToUp() }?.let { it.consume(); on(it.position.x) }
}

@Composable
private fun Dot(c: Color) = Box(Modifier.size(8.dp).background(c, CircleShape))

@Composable
private fun CurveTable(t: JSONObject) {
    val cols = t.optJSONArray("columns") ?: JSONArray()
    val rows = t.optJSONArray("rows") ?: JSONArray()
    val widths = listOf(64, 92, 60, 54, 54, 54, 54)
    Column(Modifier.horizontalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row { for (c in 0 until cols.length()) Text(cols.getString(c), Modifier.width(widths[c].dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        for (r in 0 until rows.length()) {
            val row = rows.getJSONObject(r)
            Row {
                Text(row.getString("label"), Modifier.width(widths[0].dp), fontSize = 11.sp, fontWeight = FontWeight.Medium)
                Text(row.getString("symbol"), Modifier.width(widths[1].dp), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(row.getString("last"), Modifier.width(widths[2].dp), fontSize = 11.sp)
                val vs = row.getJSONArray("vs")
                for (k in 0 until vs.length()) {
                    val x = vs.getJSONArray(k)
                    Text(x.getString(0), Modifier.width(widths[3 + k].dp), fontSize = 11.sp, color = if (x.isNull(1)) MaterialTheme.colorScheme.onSurfaceVariant else hexColor(x.getString(1)))
                }
            }
        }
    }
}
