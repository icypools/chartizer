package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** The chart screen's header, as on the iPhone: the symbol's logo and name with its price and day's change under it
 *  (the live stream's quote). A tap searches for another symbol. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ChartHeader(model: ChartModel, onSearch: () -> Unit) {
    val head = model.head
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).clickable(onClickLabel = w("symbolSearch"), role = Role.Button, onClick = onSearch).padding(vertical = 4.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TickerLogo(model, model.symbol, 28.dp)
        Column {
            Row {
                Text(head.text("display"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1)
                DelayBadge(head)
            }
            if (head.has("price")) head.let { t ->
                val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                // One line: the extended-hours price is left out where it doesn't fit, then the change.
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), maxLines = 1) {
                    Text(t.optString("price"), style = small, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    Text(t.optString("change"), style = small, maxLines = 1, color = moveColor(t.optInt("dir"), quiet))
                    if (t.text("ext").isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(t.optString("ext"), style = small, maxLines = 1, color = quiet)
                        Text(t.optString("extChange"), style = small, maxLines = 1, color = moveColor(t.optInt("extDir"), quiet))
                    }
                }
            }
        }
    }
}
