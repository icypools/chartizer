package io.github.chartizer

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
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// The crypto Feed menu (CryptoFeedMenu.swift): where a crypto chart's prices come from. Default (the symbol's own
// exchange, with older daily history from the exchange that goes back furthest) or one exchange's spot market or
// perpetual (Coinbase, Kraken, Binance, OKX). Saved in prefs.json ("crypto.feeds"), as on the Mac.

private val ChartModel.feedPrefsFile get() = File(filesDir, "prefs.json")

/** The saved feed choices, and where to cache the exchanges' market lists. Call at start, before the first load. */
fun ChartModel.loadCryptoFeeds(cacheDir: File) {
    val prefs = readUser(feedPrefsFile) ?: ""
    call(JSONObject().put("fn", "cryptoFeedsLoad").put("prefs", prefs).put("cacheDir", cacheDir.absolutePath))
}

private fun ChartModel.setCryptoFeed(symbol: String, feed: String?) {
    val prefs = readUser(feedPrefsFile) ?: ""
    val r = call(JSONObject().put("fn", "cryptoFeedSet").put("prefs", prefs).put("symbol", symbol).put("feed", feed ?: JSONObject.NULL)) ?: return
    runCatching { JSONArray("[$r]").getString(0) }.getOrNull()?.let { writeUser(feedPrefsFile, it) }
}

/** A crypto symbol as the core reads one (COINBASE:BTCUSD, KRAKEN:KASUSD, BTC-USD, OKX:BTCUSDT.P; symbols::crypto_product),
 * with no network. */
fun isCryptoSymbol(raw: String): Boolean =
    call(JSONObject().put("fn", "swift.symbol").put("op", "cryptoProduct").put("raw", raw))
        ?.let { runCatching { !JSONObject(it).isNull("r") }.getOrNull() } ?: false

/** The Feed chip under the legend, for crypto charts only. */
@Composable
fun FeedChip(model: ChartModel, demo: Boolean) {
    val scope = rememberCoroutineScope()
    val version = model.version
    val sym = remember(version, model.active) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }
    if (!isCryptoSymbol(sym)) return
    var open by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }
    var menu by remember(sym) { mutableStateOf<JSONObject?>(null) }
    LaunchedEffect(open, sym) {
        if (open && menu == null) menu = Ci.io { call(JSONObject().put("fn", "cryptoFeeds").put("symbol", sym))?.let { runCatching { JSONObject(it) }.getOrNull() } }
    }
    fun choose(feed: String?) {
        open = false
        model.setCryptoFeed(sym, feed)
        model.cryptoFeedVersion++
        menu = null
        scope.launch { model.load(null, null, demo) }
    }
    // A perpetual's funding and open interest under the source (CryptoFeedLabel), refreshed every 30 s.
    val perpLine = perpLine(model, sym, demo, model.cryptoFeedVersion)
    Box(Modifier.padding(horizontal = 12.dp)) {
        val source = menu?.let { if (it.isNull("source")) null else it.getString("source") }
        AssistChip(onClick = { open = true }, label = {
            Column {
                Text(source ?: "Feed")
                if (perpLine != null) Text(perpLine, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
        })
        DropdownMenu(expanded = open, onDismissRequest = { open = false; adding = false }) {
            val m = menu
            if (m == null) {
                DropdownMenuItem(text = { Text("Loading the exchanges' markets…") }, onClick = {}, enabled = false)
            } else if (adding) {
                // One exchange's market as a row of its own (the index chip's step, the Mac's submenu).
                for (key in listOf("spot", "perp")) {
                    val items = m.optJSONArray(key) ?: continue
                    for (i in 0 until items.length()) {
                        val item = items.getJSONObject(i)
                        val s = item.getString("symbol")
                        DropdownMenuItem(text = { Text(item.getString("label")) },
                            onClick = { model.editList(JSONObject().put("op", "add").put("symbol", s)); open = false; adding = false })
                    }
                }
            } else {
                val current = if (m.isNull("current")) null else m.getString("current")
                val def = if (m.isNull("default")) "first exchange that lists it" else m.getString("default")
                DropdownMenuItem(text = { Text("Default: $def, longest history") }, leadingIcon = { CheckMark(current == null) }, onClick = { choose(null) })
                for ((key, title) in listOf("spot" to "Spot", "perp" to "Perpetual Futures")) {
                    val items = m.optJSONArray(key) ?: continue
                    if (items.length() == 0) continue
                    HorizontalDivider()
                    Text(title, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
                    for (i in 0 until items.length()) {
                        val item = items.getJSONObject(i)
                        val feed = item.getString("symbol")
                        DropdownMenuItem(text = { Text(item.getString("label")) }, leadingIcon = { CheckMark(current == feed) }, onClick = { choose(feed) })
                    }
                }
                // In every source menu, whenever the symbol has more than one source (the index chip too).
                if ((m.optJSONArray("spot")?.length() ?: 0) + (m.optJSONArray("perp")?.length() ?: 0) > 1) {
                    HorizontalDivider()
                    DropdownMenuItem(text = { Text("Add one source as its own watchlist row…") }, onClick = { adding = true })
                }
            }
        }
    }
}

/** "funding 0.0013%/1h · OI $1.24B" for a perpetual, or an index name showing its perpetual, or a crypto symbol whose
 *  picked feed is one (the core's perpStats; demo: canned stats); null otherwise. Every 30 s, as on the Mac. */
@Composable
private fun perpLine(model: ChartModel, sym: String, demo: Boolean, version: Int): String? {
    var line by remember(sym, version) { mutableStateOf<String?>(null) }
    // Asked only while the app is in front (again at once when it comes back).
    val front = appForeground.value
    LaunchedEffect(sym, version, front) {
        if (!front) return@LaunchedEffect
        val target = Ci.io {
            if (!isCryptoSymbol(sym)) sym
            else call(JSONObject().put("fn", "cryptoFeeds").put("symbol", sym))?.let { runCatching { JSONObject(it) }.getOrNull() }
                ?.let { if (it.isNull("current")) null else it.optString("current") } ?: sym
        }
        while (true) {
            val r = Ci.io { call(JSONObject().put("fn", "perpStats").put("symbol", target).put("demo", demo))?.let { runCatching { JSONObject(it) }.getOrNull() } }
            if (r == null || r.has("error")) { line = null; return@LaunchedEffect }
            line = r.optString("line").ifEmpty { null }
            delay(30_000)
        }
    }
    return line
}

private val ChartModel.prefsText get() = readUser(feedPrefsFile) ?: ""

/** The index Feed chip (IndexFeedLabel): NAS100 / US500 / US30 / US2000 shown from the Hyperliquid perpetual, CME
 *  futures or the cash index; "source · freshness" (with the perpetual's funding line), and a menu to pick one or
 *  Automatic, or to add one source as its own watchlist row. Saved in prefs.json ("index.feeds"), as on the Mac. */
@Composable
fun IndexFeedChip(model: ChartModel, demo: Boolean, openAtStart: Boolean = false, pickAtStart: String? = null) {
    val scope = rememberCoroutineScope()
    val sym = remember(model.version, model.active) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }
    val info = remember(sym, model.cryptoFeedVersion) { call(JSONObject().put("fn", "indexFeeds").put("symbol", sym))?.let { runCatching { JSONObject(it) }.getOrNull() } } ?: return
    val perpLine = perpLine(model, sym, demo, model.cryptoFeedVersion)
    var open by remember { mutableStateOf(openAtStart) }
    var adding by remember { mutableStateOf(false) }
    fun choose(feed: String) {
        open = false
        val r = call(JSONObject().put("fn", "indexFeedSet").put("prefs", model.prefsText).put("symbol", sym).put("feed", feed))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return
        if (r.has("prefs")) writeUser(model.feedPrefsFile, r.getString("prefs"))
        model.cryptoFeedVersion++
        scope.launch { model.load(null, null, demo) }
    }
    // Debug hook: index_feed=<perp|futures|cash|automatic> picks that source once at start.
    LaunchedEffect(Unit) { if (pickAtStart != null) choose(pickAtStart) }
    val feeds = info.optJSONArray("feeds") ?: JSONArray()
    Box(Modifier.padding(horizontal = 12.dp)) {
        AssistChip(onClick = { open = true }, label = {
            Column {
                Text("${info.optString("in_use_source")} · ${info.optString("in_use_freshness")}", maxLines = 1)
                if (perpLine != null) Text(perpLine, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
        })
        DropdownMenu(expanded = open, onDismissRequest = { open = false; adding = false }) {
            val choice = info.optString("choice")
            if (!adding) {
                DropdownMenuItem(text = { Text("Automatic: ${info.optString("automatic_source")}") },
                    leadingIcon = { CheckMark(choice == "automatic") }, onClick = { choose("automatic") })
                HorizontalDivider()
                for (i in 0 until feeds.length()) {
                    val f = feeds.getJSONObject(i)
                    DropdownMenuItem(text = { Text("${f.optString("source")} · ${f.optString("freshness")}") },
                        leadingIcon = { CheckMark(choice == f.optString("feed")) }, onClick = { choose(f.optString("feed")) })
                }
                if ((0 until feeds.length()).count { feeds.getJSONObject(it).optString("row").isNotEmpty() } > 1) {
                    HorizontalDivider()
                    DropdownMenuItem(text = { Text("Add one source as its own watchlist row…") }, onClick = { adding = true })
                }
            } else {
                for (i in 0 until feeds.length()) {
                    val f = feeds.getJSONObject(i)
                    val s = f.optString("row")
                    if (s.isEmpty()) continue
                    DropdownMenuItem(text = { Text(f.optString("source", s)) },
                        onClick = { model.editList(JSONObject().put("op", "add").put("symbol", s)); open = false; adding = false })
                }
            }
        }
    }
}

/** The chart's source label, bottom left of the chart, always shown (the Mac's SourceLabel): one rule for every symbol,
 *  the core's source::label: "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history" (the live quote's source,
 *  the freshest, and the session that source reports; the history's source when it differs), a crypto symbol's
 *  exchange market, an index name's market in use. Nothing for a formula or a portfolio. Refreshed with no network
 *  (the core keeps what served the last poll) when the chart changes or the stream brings its symbol a quote, at most
 *  once a second: never on a timer. */
@Composable
fun SourceLabel(model: ChartModel, modifier: Modifier = Modifier) {
    val sym = remember(model.version, model.active) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }
    var label by remember(sym) { mutableStateOf<String?>(null) }
    LaunchedEffect(sym) {
        // (snapshotFlow hands a slow collector only the latest change.)
        snapshotFlow { model.version to model.quotes[sym] }.collect {
            label = Ci.io {
                call(JSONObject().put("fn", "sourceLabel").put("symbol", sym))?.let { runCatching { JSONObject(it) }.getOrNull() }
                    ?.let { if (it.isNull("label")) null else it.optString("label") }
            }
            delay(1_000)
        }
    }
    label?.let {
        Surface(shape = MaterialTheme.shapes.extraLarge, tonalElevation = 3.dp, color = MaterialTheme.colorScheme.surface.copy(alpha = 0.85f), modifier = modifier) {
            Row(Modifier.padding(horizontal = 10.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                // A broker whose reconnect prompt was closed: the red mark, to the Data sources dialog.
                brokerWarning.value?.let { w ->
                    Text("\u26A0 $w", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.error, maxLines = 1,
                        modifier = Modifier.clickable { dataSourcesOpen.value = true })
                }
                Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
            }
        }
    }
}

/** A grid's charts' source labels by symbol: the core's source::label for each chart's own symbol (no network: what
 *  served its last poll), read when the charts change or quotes come, at most once a second. Each chart draws its own
 *  (drawCellSource); a single chart keeps SourceLabel. */
@Composable
fun rememberCellSources(model: ChartModel): Map<String, String> {
    var labels by remember { mutableStateOf(mapOf<String, String>()) }
    LaunchedEffect(model) {
        snapshotFlow { Triple(model.version, model.active, model.quotes) }.collect {
            if (model.cells.size > 1) {
                val syms = model.cells.toList().map { Core.take(Core.lib.cz_chart_symbol(it)) ?: "" }.filter { it.isNotEmpty() }.distinct()
                labels = Ci.io {
                    syms.mapNotNull { s ->
                        call(JSONObject().put("fn", "sourceLabel").put("symbol", s))?.let { runCatching { JSONObject(it) }.getOrNull() }
                            ?.takeUnless { it.isNull("label") }?.let { s to it.optString("label") }
                    }.toMap()
                }
            } else if (labels.isNotEmpty()) labels = emptyMap()
            delay(1_000)
        }
    }
    return labels
}

/** One grid chart's source label where the single chart's sits: bottom left, above the time axis and the lowest row
 *  of event bubbles (`bottom` dp: the core's sourceLabelBottom, above indicator panes too), right of the drawing tools' edge (14 dp), `end` dp short of the chart's right edge (the
 *  single chart's 96 on the last chart, bottom right, under the window's controls); a capsule like SourceLabel's. `w`,
 *  `h`: the chart's size in dp, the canvas already at its corner. */
fun drawCellSource(nc: android.graphics.Canvas, text: String, w: Float, h: Float, end: Float, bottom: Float, density: Float, dark: Boolean) {
    val paint = android.text.TextPaint().apply {
        textSize = 11 * density; isAntiAlias = true
        color = if (dark) android.graphics.Color.LTGRAY else android.graphics.Color.DKGRAY
    }
    val left = 14f; val height = 20f
    val maxW = (w - left - end - 20f) * density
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
