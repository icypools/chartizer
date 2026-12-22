package io.github.chartizer

import com.sun.jna.Pointer
import org.json.JSONObject

// Each chart's zoom remembered as a candle width (Store.zoomWidth / setZoomWidth): points per bar, so it holds across
// timeframes and restarts. Saved in chart.json's "zoom" ("<chart>|w" and "*|w" for charts without their own; the
// Mac's settings.json key, kept on each device by sync). The core measures and applies it ("candleWidth",
// "setCandleWidth", applied at the next draw).

/** Zooms chart `i` (handle `h`) to its saved candle width, after new bars. */
fun ChartModel.restoreZoom(i: Int, h: Pointer) {
    commandOn(h, JSONObject().put("cmd", "setCandleWidth").put("chart", i).put("zoom", zoom))
}

/** A scroll is over: the empty bars it left past the newest candle are the right margin of every chart (the core's
 *  keepMargin), saved in prefs.json. A scroll is no edit: it makes no undo step. */
fun ChartModel.keepMargin() {
    val p = cmd("keepMargin")?.let { JSONObject(it).optJSONObject("prefs") } ?: return
    setFilePrefs(p)
    lastSnap = snapNow()
}

/** Saves the active chart's zoom once a pinch or a reset is over (not restores of a saved one). */
fun ChartModel.saveZoom() {
    zoom = cmd("candleWidth", "chart" to active, "zoom" to zoom)?.let { JSONObject(it).optJSONObject("zoom") } ?: return
    afterSettingsChange()
}
