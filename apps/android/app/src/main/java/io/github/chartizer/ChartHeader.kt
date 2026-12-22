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
import org.json.JSONArray
import org.json.JSONObject

/** The chart screen's header, as on the iPhone: the symbol's logo and name with its price and day's change under it
 *  (the live stream's quote). A tap searches for another symbol. */
@Composable
fun ChartHeader(model: ChartModel, onSearch: () -> Unit) {
    val sym = panelSymbol(model)
    val name = remember(sym) {
        callJson(JSONObject().put("fn", "symbolNames").put("symbols", JSONArray(listOf(sym))))?.optJSONObject(sym)?.optString("display")?.ifEmpty { null } ?: sym
    }
    val quote = remember(model, sym) { derivedStateOf { model.quotes[sym] } }.value
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).clickable(onClickLabel = w("symbolSearch"), role = Role.Button, onClick = onSearch).padding(vertical = 4.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TickerLogo(sym, 28.dp)
        Column {
            Text(name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 1)
            if (quote != null) {
                val t = remember(sym, quote) { quoteText(sym, quote.first, quote.second, null) }
                val dir = t.optInt("dir")
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(t.optString("price"), style = small, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    Text(t.optString("change"), style = small, maxLines = 1,
                        color = moveColor(dir, MaterialTheme.colorScheme.onSurfaceVariant))
                }
            }
        }
    }
}
