package io.github.chartizer

import android.content.Context
import android.system.Os
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// How the core starts, with the debug extras (`am start --es <name> <value>`) that CI's captures and quick checks use. The
// ones that open a sheet are where that sheet is (popup=…).

/** Extras the core reads from the environment: a sign-in that broker ended (its Reconnect bar); a line per request in
 *  files/net.log; demo data's quote for that row has a post-market price; generated bars where the real ones didn't
 *  load; and what the window starts with in place of what was saved (docs/dev.md):
 *  `grid`=RxC, each chart another symbol of the watchlist, with `grid_sizes`="0.7,0.3;0.3,0.7" (the rows' shares, then
 *  each row's charts'). */
private val environment = mapOf(
    "fake_ended" to "CHARTIZER_FAKE_ENDED", "net_log" to "CHARTIZER_NET_LOG",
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

/** `rail_folded`: the drawing tools start folded. */
fun startFiles(extra: (String) -> String?) {
    if (extra("rail_folded") != null) core("prefsEdit", "set" to JSONObject().put("draw.railCollapsed", true))
}

/** Extras that act on the chart: at once (`collapse`=SECTION,… `hover`=x,y `compare`=A,B), and once it has its bars:
 *  `draw_demo` one of each favorite drawing; `scale`=invert,stretch; `flash`=<symbol> keeps that row's flash lit. */
fun ChartModel.chartHooks(extra: (String) -> String?) {
    extra("collapse")?.split(",")?.forEach { here("listRun", "id" to "toggle", "section" to it.trim().uppercase()) }
    extra("hover")?.split(",")?.mapNotNull { it.trim().toDoubleOrNull() }?.takeIf { it.size == 2 }?.let {
        here("windowPointer", "phase" to "move", "cell" to active, "x" to it[0], "y" to it[1])
    }
    extra("compare")?.split(",")?.forEach { runList("compare", "symbol" to it) }
    runs {
        Ci.counted { loaded() }
        if (extra("draw_demo") != null) { Ci.delay(600); edit("demoDrawings") }
        extra("scale")?.let { scaleHook(it) }
        // The chart has its data and these have acted (Ci.kt).
        Ci.loaded = true
        extra("flash")?.let { symbol ->
            Ci.delay(1500) // once the watchlist shows
            while (true) { core("streamFlash", "symbol" to symbol, "up" to true); kotlinx.coroutines.delay(300) }
        }
    }
}

private suspend fun ChartModel.scaleHook(spec: String) {
    Ci.delay(600) // a first draw gives the chart its size
    for (w in spec.split(",")) when (w) {
        "invert" -> edit("setScale", "inverted" to true)
        // A finger down the price axis.
        "stretch" -> frames.getOrNull(active)?.let { f ->
            ask("pointerDown", "x" to f[2] - 10, "y" to f[3] / 2, "touch" to true)
            ask("pointerMove", "x" to f[2] - 10, "y" to f[3] / 2 + 120)
            edit("pointerUp")
        }
    }
}
