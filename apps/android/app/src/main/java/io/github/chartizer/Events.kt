package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EventCard(spot: JSONObject, onDismiss: () -> Unit) {
    val kind = spot.optString("kind")
    val date = spot.optString("date")
    val value = if (spot.isNull("value")) null else spot.optDouble("value")
    val est = if (spot.isNull("estimate")) null else spot.optDouble("estimate")
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                when { kind == "dividend" && spot.optBoolean("ahead") -> "Upcoming dividend"; kind == "dividend" -> "Dividend"; kind == "upcoming" -> "Next earnings"; else -> "Earnings" },
                style = MaterialTheme.typography.titleLarge, color = hex(spot.optString("color")), fontWeight = FontWeight.SemiBold,
            )
            Text(
                when (kind) { "dividend" -> "Ex-dividend $date"; "upcoming" -> "Expected $date"; else -> "Reported $date" },
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            val rows = mutableListOf<Triple<String, String, Color?>>()
            fun money(v: Double?) = v?.let { String.format("%.2f", it) } ?: "n/a"
            when (kind) {
                "dividend" -> rows += Triple("Amount per Share", value?.let { "%.4f".format(it).trimEnd('0').trimEnd('.') } ?: "n/a", null)
                "upcoming" -> {}
                else -> {
                    rows += Triple("EPS Reported", money(value), null)
                    rows += Triple("EPS Estimate", money(est), null)
                    if (value != null && est != null && est != 0.0) {
                        val d = value - est
                        rows += Triple("Surprise", "%+.2f (%+.1f%%)".format(d, d / kotlin.math.abs(est) * 100), hex(if (d >= 0) "#089981" else "#F23645"))
                    }
                }
            }
            if (rows.isNotEmpty()) HorizontalDivider()
            for ((name, v, c) in rows) {
                Row(Modifier.fillMaxWidth()) {
                    Text(name, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(v, color = c ?: MaterialTheme.colorScheme.onSurface)
                }
            }
        }
    }
}
