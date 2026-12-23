package io.github.chartizer

import android.content.Context
import android.system.Os
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// How the core starts, with the debug extras (`am start --es <name> <value>`) that CI's captures and quick checks use. The
// ones that open a sheet are where that sheet is (popup=…).

/** Extras the core reads from the environment: no network but the cache's last copy; a made-up broker quote (<broker
 *  id>[:stale]); a sign-in that broker ended (its Reconnect bar); a line per request in files/net.log; demo data's quote for that row has a post-market price; generated
 *  bars where the real ones didn't load; and what the window starts with in place of what was saved (docs/dev.md):
 *  `grid`=RxC, each chart another symbol of the watchlist, with `grid_sizes`="0.7,0.3;0.3,0.7" (the rows' shares, then
 *  each row's charts'). */
private val environment = mapOf(
    "offline" to "CHARTIZER_OFFLINE", "fake_fresh" to "CHARTIZER_FAKE_FRESH", "fake_ended" to "CHARTIZER_FAKE_ENDED",
    "net_log" to "CHARTIZER_NET_LOG",
    "ext_demo" to "CHARTIZER_DEMO_EXT", "demo_fallback" to "CHARTIZER_DEMO_FALLBACK",
    "symbol" to "CHARTIZER_SYMBOL", "interval" to "CHARTIZER_INTERVAL", "grid" to "CHARTIZER_GRID", "grid_sizes" to "CHARTIZER_GRID_SIZES",
    "studies" to "CHARTIZER_STUDIES", "settings" to "CHARTIZER_SETTINGS",
    "prefs" to "CHARTIZER_PREFS", "watchlist_ops" to "CHARTIZER_WATCHLIST_OPS", "overlays" to "CHARTIZER_CURVE_OVERLAYS",
)

/** Opens the core on the app's folder, before anything else. */
fun openCore(ctx: Context, extra: (String) -> String?, demo: Boolean) {
    for ((k, name) in environment) extra(k)?.let { Os.setenv(name, if (k == "net_log") File(ctx.filesDir, "net.log").path else it, true) }
    // popup=theme-demo or theme-edit: a sample theme of one's own, picked.
    val popup = extra("popup") ?: ""
    if (popup.startsWith("theme-")) Os.setenv("CHARTIZER_THEME_DEMO", "1", true)
    // popup=financials-<tab>, or financials-annual: its cards by year.
    popup.removePrefix("financials-").takeIf { it != popup }?.let { Os.setenv(if (it == "annual") "CHARTIZER_FIN_ANNUAL" else "CHARTIZER_FIN_TAB", it, true) }
    // sync_demo=1: the settings sync on, with a plain folder in the app's cache.
    val syncDemo = extra("sync_demo") != null
    val r = core("open", "dir" to ctx.filesDir.path, "cacheDir" to ctx.cacheDir.path, "demo" to demo, "readsPlace" to true, "phone" to true,
        "clock12" to !android.text.format.DateFormat.is24HourFormat(ctx), "syncDemo" to true.takeIf { syncDemo })
    r.optJSONObject("restore")?.let { restoreFiles(ctx, it) }
    if (syncDemo) core("syncSet", "enabled" to true, "folder" to File(ctx.cacheDir, "sync-demo").apply { mkdirs() }.path)
}

/** Extras that change the person's files first: `raw_prefs` {key: value} of prefs.json, `rail_folded` (the drawing
 *  tools), settings_io (exports the settings, then imports a file with a watchlist "Imported" and a right margin of 20 bars). */
fun startFiles(extra: (String) -> String?) {
    json(extra("raw_prefs"))?.let { core("prefsEdit", "set" to it) }
    if (extra("rail_folded") != null) core("prefsEdit", "set" to JSONObject().put("draw.railCollapsed", true))
    if (extra("settings_io") != null) {
        settingsFileStatus.value = w("sync.exported")
        val lists = json(core("syncExport").optString("text"))?.optJSONObject("files")?.optJSONObject("watchlists.json") ?: JSONObject()
        lists.optJSONArray("watchlists")?.put(JSONObject().put("id", "B0000000-0000-4000-8000-0000000000AA").put("name", "Imported").put("symbols", JSONArray()))
        val files = JSONObject().put("watchlists.json", lists).put("prefs.json", JSONObject().put("chart.rightMargin", 20))
        val r = core("syncImport", "text" to JSONObject().put("chartizer", 1).put("files", files).toString())
        settingsFileStatus.value += " · " + r.optString("error").ifEmpty { r.optString("text") }
    }
}

/** Extras that act on the chart: at once (`collapse`=SECTION,… `hover`=x,y `compare`=A,B), and once it has its bars:
 *  `cell_tf`=<k>:<interval> makes the grid's chart k active with a timeframe of its own; `draw_demo` one of each favorite
 *  drawing; `ext_line` an after-hours quote; `scale`=invert,log,percent,noauto,stretch; `pan`=<points> as a finger drags;
 *  `pane_drag`=<points> the first pane's price axis; `flash`=<symbol> keeps that row's flash lit. */
fun ChartModel.chartHooks(extra: (String) -> String?) {
    extra("collapse")?.split(",")?.forEach { here("listRun", "id" to "toggle", "section" to it.trim().uppercase()) }
    extra("hover")?.split(",")?.mapNotNull { it.trim().toDoubleOrNull() }?.takeIf { it.size == 2 }?.let {
        here("windowPointer", "phase" to "move", "cell" to active, "x" to it[0], "y" to it[1])
    }
    extra("compare")?.split(",")?.forEach { runList("compare", "symbol" to it) }
    runs {
        Ci.counted { loaded() }
        extra("cell_tf")?.split(":")?.takeIf { it.size == 2 }?.let { (k, iv) ->
            does("activate", "cell" to k.toInt()); timeframe(iv); Ci.counted { loaded() }
        }
        if (extra("draw_demo") != null) { Ci.delay(600); edit("demoDrawings") }
        if (extra("ext_line") != null) edit("demoExtended")
        extra("scale")?.let { scaleHook(it) }
        extra("pan")?.toDoubleOrNull()?.let { dx -> Ci.delay(800); edit("wheel", "dx" to dx, "precise" to true) }
        extra("pane_drag")?.toDoubleOrNull()?.let { paneDragHook(it) }
        // The chart has its data and these have acted (Ci.kt).
        Ci.loaded = true
        extra("flash")?.let { symbol ->
            Ci.delay(1500) // once the watchlist shows
            while (true) { core("streamFlash", "symbol" to symbol, "up" to true); kotlinx.coroutines.delay(300) }
        }
    }
}

/** A finger down at (x, y) moved `dy` points; what it held. */
private fun ChartModel.dragAxis(x: Double, y: Double, dy: Double): String? {
    val on = ask("pointerDown", "x" to x, "y" to y, "touch" to true)?.optString("on")
    ask("pointerMove", "x" to x, "y" to y + dy)
    edit("pointerUp")
    return on
}

private suspend fun ChartModel.scaleHook(spec: String) {
    Ci.delay(600) // a first draw gives the chart its size
    for (w in spec.split(",").map { it.trim().lowercase() }) when (w) {
        "invert" -> edit("setScale", "inverted" to true)
        "noauto" -> edit("setScale", "autoScale" to false)
        "stretch" -> frames.getOrNull(active)?.let { f -> dragAxis(f[2] - 10.0, f[3] / 2.0, 120.0) }
        else -> edit("setScale", w to true)
    }
}

private suspend fun ChartModel.paneDragHook(dy: Double) {
    for (attempt in 0 until 40) {
        Ci.delay(500)
        // Once the chart has been drawn: the first place up its right edge that holds a pane's axis.
        val f = frames.getOrNull(active) ?: continue
        val x = f[2] - 20.0
        val y = generateSequence(f[3] - 40.0) { it - 5.0 }.takeWhile { it > 0 }.firstOrNull { dragAxis(x, it, 0.0) == "paneAxis" } ?: continue
        android.util.Log.i("Chartizer", "pane_drag at $x,$y: ${dragAxis(x, y, dy)}")
        return
    }
}
