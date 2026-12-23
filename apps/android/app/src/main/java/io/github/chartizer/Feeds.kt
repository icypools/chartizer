package io.github.chartizer

import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.Icons
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray

// The crypto Feed menu (CryptoFeedMenu.swift): where a crypto chart's prices come from. Default (the symbol's own
// exchange, with older daily history from the exchange that goes back furthest) or one exchange's spot market or
// perpetual (Coinbase, Kraken, Binance, OKX). Saved in prefs.json ("crypto.feeds"), as on the Mac.

/** The chart's source label, bottom left of the chart (the core's `chartSource`): what serves its history and its live
 *  price, a perpetual's funding and open interest under it; with sources to pick (a crypto coin's exchanges, an index
 *  name's) it opens their menu. */
@Composable
fun SourceLabel(model: ChartModel, modifier: Modifier = Modifier, openAtStart: Boolean = false, pickAtStart: String? = null) {
    val sym = model.symbol
    val source = model.sources.getOrNull(model.active) ?: return
    val picks = source.optBoolean("menu")
    var open by remember { mutableStateOf(openAtStart) }
    var menu by remember(sym, open) { mutableStateOf<JSONArray?>(null) }
    var failed by remember(sym, open) { mutableStateOf(false) }
    LaunchedEffect(sym, open) {
        if (open) menu = Ci.io { core("feedMenu", "symbol" to sym) }.optJSONArray("items").also { failed = it == null }
    }
    fun pick(id: String) {
        model.here("feedPick", "symbol" to sym, "id" to id)
        model.filesChanged(listOf("prefs", "watchlists"))
    }
    // Debug hook: index_feed=<perp|futures|cash|automatic> picks that source once at start.
    LaunchedEffect(Unit) { if (pickAtStart != null) pick("indexFeed:$pickAtStart") }
    source.text("label").ifEmpty { null }?.let {
        Box(modifier) {
            Surface(shape = MaterialTheme.shapes.extraLarge, tonalElevation = 3.dp, color = MaterialTheme.colorScheme.surface.copy(alpha = 0.85f),
                modifier = if (picks) Modifier.clickable { open = true } else Modifier) {
                Row(Modifier.padding(horizontal = 10.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    // A broker whose reconnect prompt was closed: the red mark, to the Data sources dialog.
                    model.brokerWarning.ifEmpty { null }?.let { w ->
                        Text("\u26A0 $w", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error, maxLines = 1,
                            modifier = Modifier.clickable { dataSourcesOpen.value = true })
                    }
                    Column(Modifier.weight(1f, fill = false)) {
                        Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1,
                            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        source.text("line").ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1) }
                    }
                    if (picks) Icon(Icons.Filled.ArrowDropDown, w("dataSource"), Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                val m = menu
                if (m == null) DropdownMenuItem(text = { Text(w(if (failed) "couldntLoad" else "feedLoading")) }, onClick = {}, enabled = false)
                else CoreMenuItems(m, close = { open = false }, run = { id -> pick(id) })
            }
        }
    }
}

/** One grid chart's source label where the single chart's sits: bottom left, above the time axis and the lowest row
 *  of event bubbles (`bottom` dp: the core's sourceLabelBottom, above indicator panes too), right of the drawing tools'
 *  edge (14 dp), as far short of the chart's right edge; a capsule like SourceLabel's. `w`, `h`: the chart's size in dp,
 *  the canvas already at its corner. */
fun drawCellSource(nc: android.graphics.Canvas, text: String, w: Float, h: Float, bottom: Float, density: Float, dark: Boolean) {
    val paint = android.text.TextPaint().apply {
        textSize = 11 * density; isAntiAlias = true
        color = if (dark) android.graphics.Color.LTGRAY else android.graphics.Color.DKGRAY
    }
    val left = 14f; val height = 20f
    val maxW = (w - 2 * left - 20f) * density
    val top = h - bottom - height
    if (maxW < 30 * density || top < 0) return
    val shown = android.text.TextUtils.ellipsize(text, paint, maxW, android.text.TextUtils.TruncateAt.END).toString()
    val tw = paint.measureText(shown) / density + 20f
    val bg = android.graphics.Paint().apply {
        isAntiAlias = true
        color = if (dark) android.graphics.Color.argb(217, 40, 40, 40) else android.graphics.Color.argb(217, 250, 250, 250)
    }
    nc.drawRoundRect(left * density, top * density, (left + tw) * density, (top + height) * density, height / 2 * density, height / 2 * density, bg)
    nc.drawText(shown, (left + 10f) * density, (top + 14f) * density, paint)
}
