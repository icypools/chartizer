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
import org.json.JSONObject

// The futures curve sheet (FuturesCurveView): summary tiles, overlay chips (1W / 1M / 3M / 1Y ago), the curve drawn
// by the core (cz_call curveView; a tap shows a contract's numbers), and the contract table.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CurveSheet(model: ChartModel, onDismiss: () -> Unit) {
    var width by remember { mutableIntStateOf(0) }
    var hoverX by remember { mutableStateOf<Double?>(null) }
    val v = remember(model.symbol, width, hoverX, model.revision("curve"), model.revision("prefs"), model.revision("theme")) {
        model.here("curveView", "w" to width, "h" to 260, "hover" to hoverX).takeIf { width > 0 }
    }
    val density = LocalDensity.current.density
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f)) {
            val m = v
            // The title switches the symbol in place (the chart follows).
            PanelSymbolSwitcher(model) {
                Text(m?.textOrNull("title") ?: w("futuresCurve"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            m?.textOrNull("subtitle")?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            Spacer(Modifier.height(12.dp))
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val w = (constraints.maxWidth / density).toInt()
                LaunchedEffect(w) { width = w }
            }
            when {
                m == null || m.on("loading") -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                m.textOrNull("empty") != null -> Text(m.text("empty"), color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
                // A tap beside the chart puts its numbers away.
                else -> Column(Modifier.verticalScroll(rememberScrollState()).pointerInput(Unit) { detectTapGestures { hoverX = null } }, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                    for (pair in m.rows("summary").chunked(2)) Row(Modifier.fillMaxWidth()) {
                        for (s in pair) Column(Modifier.weight(1f)) {
                            Text(s.text(0), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(s.text(1), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, color = s.color(2, MaterialTheme.colorScheme.onSurface))
                        }
                        if (pair.size == 1) Spacer(Modifier.weight(1f))
                    }
                    // Overlay chips that scroll sideways, as on the iPhone.
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        val today = m.getJSONObject("today")
                        Dot(today.color("color")); Text(" " + today.text("title"), fontSize = 13.sp, modifier = Modifier.padding(end = 6.dp))
                        for (o in m.list("overlays")) {
                            val on = o.on("on")
                            val col = o.color("color")
                            Row(
                                Modifier.background(if (on) col.copy(alpha = 0.18f) else MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(50))
                                    .border(1.dp, if (on) col else Color.Transparent, RoundedCornerShape(50))
                                    .clickable { core("curveToggle", "id" to o.text("id")) }
                                    .padding(horizontal = 10.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) { Dot(col); Text(" " + o.text("title"), fontSize = 13.sp) }
                        }
                    }
                    Canvas(Modifier.fillMaxWidth().height(260.dp).pointerInput(Unit) {
                        detectReading { x -> hoverX = (x / density).toDouble() }
                    }) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, Core.draw(m.text("ops")), density) } }
                    m.optJSONObject("tip")?.let { tip ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                            Column(Modifier.padding(10.dp)) {
                                Text(tip.text("title"), fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                                for (l in tip.rows("lines")) Text(l.text(0), fontSize = 12.sp, color = l.color(1, MaterialTheme.colorScheme.onSurface))
                            }
                        }
                    }
                    CurveTable(m.getJSONObject("table"))
                    Text(m.text("source"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
    val widths = listOf(64, 92, 60, 54, 54, 54, 54)
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.horizontalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row { t.texts("columns").zip(widths) { title, width -> Text(title, Modifier.width(width.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = dim) } }
        for (row in t.list("rows")) Row {
            Text(row.text("label"), Modifier.width(widths[0].dp), fontSize = 11.sp, fontWeight = FontWeight.Medium)
            Text(row.text("symbol"), Modifier.width(widths[1].dp), fontSize = 11.sp, color = dim)
            Text(row.text("last"), Modifier.width(widths[2].dp), fontSize = 11.sp)
            row.rows("vs").zip(widths.drop(3)) { x, width -> Text(x.text(0), Modifier.width(width.dp), fontSize = 11.sp, color = x.color(1, dim)) }
        }
    }
}
