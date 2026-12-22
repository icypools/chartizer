package io.github.chartizer

import com.sun.jna.Pointer
import org.json.JSONObject

// Each chart's zoom remembered as a candle width, with its hand-set price scale, so it holds across timeframes and
// restarts. Saved in chart.json's "zoom" ("<chart's id>|w" and "*|w" for charts without their own; the Mac's settings.json
// key, kept on each device by sync). The core measures and applies it ("candleWidth", "setCandleWidth").

/** Zooms chart `i` (handle `h`) to its saved candle width, after new bars. */
fun ChartModel.restoreZoom(i: Int, h: Pointer) {
    commandOn(h, JSONObject().put("cmd", "setCandleWidth").put("chart", cellId(i)).put("zoom", zoom))
}
