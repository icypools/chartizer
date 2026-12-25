package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

// Earnings and dividend markers: the core draws the E / D bubbles (and loads a new symbol's events with its bars);
// a tap on one opens its card (ChartView eventCard) as a sheet.

/** The open bubble's card (pages.rs `eventCard`): what is known at once, then with the company's financials loaded. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EventCard(model: ChartModel) {
    val open = model.view.optJSONObject("card") ?: return
    val card = remember(open.toString(), model.revision("event")) { model.here("eventCard") }
    if (!card.has("title")) return
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    ModalBottomSheet(onDismissRequest = { model.place("cardClosed" to open) }) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(card.text("title"), style = MaterialTheme.typography.titleLarge, color = card.color("color"), fontWeight = FontWeight.SemiBold)
                card.textOrNull("side")?.let { Text(it, style = MaterialTheme.typography.titleLarge, color = quiet) }
            }
            card.textOrNull("subtitle")?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = quiet) }
            for (s in card.list("sections")) {
                HorizontalDivider()
                s.textOrNull("heading")?.let { Text(it, style = MaterialTheme.typography.titleSmall) }
                for (r in s.rows("rows")) {
                    Row(Modifier.fillMaxWidth()) {
                        Text(r.text(0), Modifier.weight(1f), color = quiet)
                        Text(r.text(1), color = r.color(2, MaterialTheme.colorScheme.onSurface))
                    }
                }
            }
            if (card.on("loading")) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            for (note in card.texts("notes")) Text(note, style = MaterialTheme.typography.bodySmall, color = quiet)
        }
    }
}
