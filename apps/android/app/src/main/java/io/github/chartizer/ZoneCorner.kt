package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/**
 * The chart zone's short name ("ET", "UTC+9") in the corner under the price axis, your own zone after it when the
 * time axis shows both (TimeZoneCornerButton); a tap opens the zone picker in Settings. The texts are the core's
 * (`legendRows`: zone, zone2, zoneTitle); the corner is the axes' own size (76 × 24).
 */
@Composable
fun ZoneCorner(model: ChartModel, modifier: Modifier = Modifier, onZone: () -> Unit) {
    // The last answer stays while a load holds the chart (the command is refused then).
    val last = remember { arrayOfNulls<JSONObject>(1) }
    remember(model.version, model.prefs.toString()) { model.cmd("legendRows")?.let { runCatching { JSONObject(it) }.getOrNull() } }?.let { last[0] = it }
    val z = last[0] ?: return
    val second = if (z.isNull("zone2")) "" else z.optString("zone2")
    val text = z.optString("zone") + if (second.isNotEmpty()) " · $second" else ""
    if (text.isEmpty()) return
    Box(modifier.size(width = 76.dp, height = 24.dp).clickable(onClickLabel = "Time zone: ${z.optString("zoneTitle")}", onClick = onZone), contentAlignment = Alignment.Center) {
        Text(text, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}
