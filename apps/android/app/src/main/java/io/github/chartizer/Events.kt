package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.json.JSONObject

// Earnings and dividend markers: the core draws the E / D bubbles (and loads a new symbol's events with its bars);
// a tap on one opens its card (ChartView eventCard) as a sheet.

private fun hex(h: String?): Color = runCatching { Color(android.graphics.Color.parseColor(h ?: "#787B86")) }.getOrDefault(Color.Gray)

/** The bubble under a tap of the active chart (its own coordinates), or null. */
fun ChartModel.eventAt(x: Double, y: Double): JSONObject? =
    cmd("eventAt", "x" to x, "y" to y, "touch" to true)?.let { runCatching { JSONObject(it) }.getOrNull() }

/** The bubble's card: the core's words and numbers (fin_view.rs event_card), what is known at once, then with the
 * company's financials loaded. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EventCard(spot: JSONObject, symbol: String, demo: Boolean, onDismiss: () -> Unit) {
    fun ask(load: Boolean): JSONObject? =
        call(JSONObject().put("fn", "eventDetail").put("symbol", symbol).put("spot", spot).put("demo", demo).put("load", load))?.let { runCatching { JSONObject(it) }.getOrNull() }
    var card by remember(spot) { mutableStateOf(ask(false) ?: JSONObject()) }
    LaunchedEffect(spot) { Ci.io { ask(true) }?.let { card = it } }
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(card.optString("title"), style = MaterialTheme.typography.titleLarge, color = hex(spot.optString("color")), fontWeight = FontWeight.SemiBold)
                if (!card.isNull("side")) Text(card.optString("side"), style = MaterialTheme.typography.titleLarge, color = quiet)
            }
            if (!card.isNull("subtitle")) Text(card.optString("subtitle"), style = MaterialTheme.typography.bodyMedium, color = quiet)
            val sections = card.optJSONArray("sections")
            for (i in 0 until (sections?.length() ?: 0)) {
                val s = sections!!.getJSONObject(i)
                HorizontalDivider()
                if (!s.isNull("heading")) Text(s.optString("heading"), style = MaterialTheme.typography.titleSmall)
                val rows = s.getJSONArray("rows")
                for (k in 0 until rows.length()) {
                    val r = rows.getJSONArray(k)
                    Row(Modifier.fillMaxWidth()) {
                        Text(r.optString(0), Modifier.weight(1f), color = quiet)
                        Text(r.optString(1), color = if (r.isNull(2)) MaterialTheme.colorScheme.onSurface else hex(r.optString(2)))
                    }
                }
            }
            if (card.optBoolean("loading")) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            val notes = card.optJSONArray("notes")
            for (i in 0 until (notes?.length() ?: 0)) Text(notes!!.optString(i), style = MaterialTheme.typography.bodySmall, color = quiet)
        }
    }
}
