package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** The chart screen's header, as on the iPhone: the symbol's logo and name with its price and day's change under it
 *  (the watchlist's quotes, else fetched once). A tap searches for another symbol. */
@Composable
fun ChartHeader(model: ChartModel, demo: Boolean, onSearch: () -> Unit) {
    val sym = panelSymbol(model)
    val name = remember(sym) {
        call(JSONObject().put("fn", "symbolNames").put("symbols", JSONArray(listOf(sym))))
            ?.let { runCatching { JSONObject(it).optJSONObject(sym)?.optString("display") }.getOrNull() }?.ifEmpty { null } ?: sym
    }
    LaunchedEffect(sym) {
        if (demo || sym.isEmpty() || sym in model.quotes) return@LaunchedEffect
        val q = Ci.io { Core.take(Core.lib.cz_quotes(sym)) }?.let { runCatching { JSONObject(it).optJSONArray(sym) }.getOrNull() }
        if (q != null && q.length() >= 2 && sym !in model.quotes) model.quotes = model.quotes + (sym to (q.optDouble(0) to q.optDouble(1)))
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
                val t = remember(quote) { quoteText(quote.first, quote.second, null) }
                val dir = t.optInt("dir")
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(t.optString("price"), style = small, fontWeight = FontWeight.SemiBold, maxLines = 1)
                    Text(t.optString("change"), style = small, maxLines = 1,
                        color = if (dir > 0) Color(0xFF089981) else if (dir < 0) Color(0xFFF23645) else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
