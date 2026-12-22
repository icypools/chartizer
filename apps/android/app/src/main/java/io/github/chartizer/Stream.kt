package io.github.chartizer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

// Watchlist live quotes and tick flashes (CryptoStream.swift): the core streams crypto over venue websockets and polls
// the rest at the core's pace (pace.rs); the app waits on it (streamWait returns when a quote or a flash changed) and
// flashes rows that ticked.

/** Whether the app is in front (MainActivity's onResume / onPause): the core polls quotes faster then. */
val appForeground = mutableStateOf(true)

private fun streamCall(o: JSONObject): JSONObject? = call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }

/** The watchlist's names under the tickers ("Corn · Dec 2026" for futures; the legend label with the setting off). */
fun ChartModel.refreshNames() {
    val syms = rows.filter { !it.section }.map { it.symbol }
    val r = streamCall(
        JSONObject().put("fn", "symbolNames").put("symbols", JSONArray(syms))
            .put("futuresNames", prefs.optBoolean("watchlist.futuresNames", true)).put("full", true)
    ) ?: return
    val m = HashMap<String, String>()
    val d = HashMap<String, String>()
    r.keys().forEach { k ->
        val o = r.optJSONObject(k) ?: return@forEach
        if (!o.isNull("subtitle")) o.optString("subtitle").takeIf { it.isNotEmpty() }?.let { m[k] = it }
        o.optJSONObject("delay")?.optString("badge")?.takeIf { it.isNotEmpty() }?.let { d[k] = it }
    }
    if (m != subtitles) subtitles = m
    if (d != delays) delays = d
}

/** One poll's quotes and flashes into the model (quotes merged: the one-shot fetch fills in the rest). */
private fun ChartModel.applyStream(r: JSONObject) {
    r.optJSONObject("quotes")?.let { q ->
        val next = HashMap(quotes)
        val ext = HashMap(extQuotes)
        q.keys().forEach { k ->
            q.optJSONArray(k)?.takeIf { it.length() >= 2 }?.let { a ->
                next[k] = a.optDouble(0) to a.optDouble(1)
                // [price, previousClose, ext, extLabel]: the pre / post-market price, when there is one.
                if (a.length() >= 4 && !a.isNull(2) && !a.isNull(3)) ext[k] = a.optDouble(2) to a.optString(3) else ext.remove(k)
            }
        }
        if (next != quotes) quotes = next
        if (ext != extQuotes) extQuotes = ext
    }
    r.optJSONObject("missing")?.let { m ->
        val next = HashMap<String, String>()
        m.keys().forEach { k -> next[k] = m.optString(k) }
        if (next != missingQuotes) missingQuotes = next
    }
    r.optJSONObject("flash")?.takeIf { it.length() > 0 }?.let { f ->
        val now = System.currentTimeMillis()
        val next = HashMap(flashes)
        f.keys().forEach { k -> next[k] = (f.optString(k) == "up") to now }
        flashes = next
    }
    r.optJSONObject("style")?.let { s -> if (s.toString() != flashStyle.toString()) flashStyle = s }
    // A chart's symbol ticked: the charts redraw (the core moves the newest bar or starts the next).
    if ((r.optJSONArray("charts")?.length() ?: 0) > 0) chartTicks++
}

/**
 * Keeps the core streaming the shown watchlist's symbols (again when the list, the app's focus or the "Flash price
 * changes" setting changes), reads it whenever it changes, and refreshes the names under the tickers. In the
 * background nothing is asked or streamed (`visible` false); back in front, what is due is asked at once.
 * Debug hook `flashHook` (extra flash=SYMBOL): that row flashes up again every 300 ms, so a screenshot catches it lit.
 */
@Composable
fun StreamEffect(model: ChartModel, demo: Boolean, flashHook: String?, extHook: String? = null) {
    // The list with its headers and the collapsed sections' names: the core leaves their rows out (nothing is asked
    // or streamed for a collapsed section until it is expanded).
    val symbols = model.rows.map { it.symbol }
    val collapsed = model.sections.filter { model.isCollapsed(it) }
    // The charts' symbols: kept live at the chart's pace whether or not a row shows them.
    val charts = remember(model.version, model.active, model.cells.size) {
        if (!model.lock.tryLock()) null else try { model.cells.mapNotNull { Core.take(Core.lib.cz_chart_symbol(it)) }.filter { it.isNotEmpty() }.distinct() } finally { model.lock.unlock() }
    } ?: model.chartSymbols
    model.chartSymbols = charts
    val flashOn = model.prefs.optBoolean("flashTicks", true)
    val active = appForeground.value
    LaunchedEffect(symbols, collapsed, charts, flashOn, active) {
        withContext(Dispatchers.IO) {
            call(JSONObject().put("fn", "streamSet").put("symbols", JSONArray(symbols)).put("collapsed", JSONArray(collapsed)).put("charts", JSONArray(charts))
                .put("active", active).put("visible", active).put("demo", demo).put("flash", flashOn))
        }
    }
    // A chart tick redraws the charts, and an intraday chart whose bars are a minute old reloads them quietly
    // (volumes, corrections), keeping the view: only on a tick, so nothing runs while prices stand still.
    LaunchedEffect(model.chartTicks) {
        if (model.chartTicks == 0) return@LaunchedEffect
        model.refresh()
        if (!demo) model.reloadIfStale()
    }
    // Read only while the app is in front: the core keeps the latest quotes, so the first read on return has them
    // all; the ticks seen while away don't flash then.
    LaunchedEffect(active) {
        if (!active) return@LaunchedEffect
        withContext(Dispatchers.IO) { streamCall(JSONObject().put("fn", "streamPoll")) }?.let {
            it.remove("flash")
            model.applyStream(it)
        }
        while (true) {
            withContext(Dispatchers.IO) { streamCall(JSONObject().put("fn", "streamWait").put("ms", 30_000)) }?.let { model.applyStream(it) }
        }
    }
    val futuresNames = model.prefs.optBoolean("watchlist.futuresNames", true)
    // (The count through derivedStateOf: a tick that only moves prices doesn't recompose this.)
    val quoted = remember(model) { derivedStateOf { model.quotes.size } }.value
    LaunchedEffect(symbols, futuresNames, quoted) { model.refreshNames() }
    // Debug hook ext_demo=SYMBOL: a quote with a post-market price on that row (demo data has no quotes).
    if (extHook != null) LaunchedEffect(extHook) {
        Ci.delay(2000)
        call(JSONObject().put("fn", "streamInject").put("symbol", extHook).put("price", 187.42).put("previousClose", 185.1).put("ext", 188.05).put("extLabel", "post"))
    }
    if (flashHook != null) LaunchedEffect(flashHook) {
        Ci.delay(1500) // once the watchlist shows
        // Demo data has no quotes: one tick so the row shows a price beside its flash.
        if (demo && flashHook !in model.quotes) call(JSONObject().put("fn", "streamInject").put("symbol", flashHook).put("price", 101.25).put("previousClose", 100.0))
        while (true) {
            call(JSONObject().put("fn", "streamFlash").put("symbol", flashHook).put("up", true))
            delay(300)
        }
    }
}
