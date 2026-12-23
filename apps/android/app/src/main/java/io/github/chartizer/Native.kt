package io.github.chartizer

import org.json.JSONArray
import org.json.JSONObject
import com.sun.jna.Library
import com.sun.jna.Native as Jna
import com.sun.jna.Pointer

/** How wide and high a text is (cz_set_text_measure): `weight` 0 regular to 3 bold, `face` 0 plain, 1 even-width digits,
 *  2 monospaced; the size goes to `out` as two doubles. */
interface TextMeasure : com.sun.jna.Callback {
    fun invoke(text: Pointer, length: com.sun.jna.NativeLong, size: Double, weight: Int, face: Int, out: Pointer)
}

/** The Rust core (core/chartizer-ffi) through its C ABI. Strings returned are UTF-8 and freed with cz_free. */
@Suppress("FunctionName")
interface CoreLib : Library {
    fun cz_free(p: Pointer?)
    fun cz_chart_new(dark: Int): Pointer
    fun cz_window(charts: Array<Pointer?>, n: com.sun.jna.ptr.IntByReference, request: String): Pointer?
    fun cz_chart_set_dark(h: Pointer, dark: Int)
    fun cz_chart_set_studies(h: Pointer, shorts: String)
    fun cz_chart_hover(h: Pointer, x: Double, y: Double)
    fun cz_chart_symbol(h: Pointer): Pointer?
    fun cz_chart_render(h: Pointer, width: Double, height: Double): Pointer?
    fun cz_watchlists(json: String, seed: String): Pointer?
    fun cz_chart_command(h: Pointer, json: String): Pointer?
    fun cz_grid_sync(charts: Array<Pointer>, n: com.sun.jna.NativeLong, active: com.sun.jna.NativeLong, crosshair: Int, time: Int): Double
    fun cz_watchlist_apply(json: String, op: String): Pointer?
    fun cz_call(json: String): Pointer?
    fun cz_set_text_measure(measure: TextMeasure)
    fun cz_control(h: Pointer?, json: String): Pointer?
}

object Core {
    /** Held here: the core calls it for as long as the app runs, from any thread. */
    private val measure = object : TextMeasure {
        private val sizes = android.util.LruCache<String, DoubleArray>(2000)
        override fun invoke(text: Pointer, length: com.sun.jna.NativeLong, size: Double, weight: Int, face: Int, out: Pointer) {
            val s = String(text.getByteArray(0, length.toInt()), Charsets.UTF_8)
            val key = "$size|$weight|$face|$s"
            val wh = sizes.get(key) ?: ChartPainter.measure(s, size, weight, face).also { sizes.put(key, it) }
            out.write(0, wh, 0, 2)
        }
    }

    val lib: CoreLib by lazy {
        System.setProperty("jna.encoding", "UTF-8")
        Jna.load("chartizer_ffi", CoreLib::class.java).also { it.cz_set_text_measure(measure) }
    }

    fun take(p: Pointer?): String? {
        if (p == null) return null
        val s = p.getString(0, "UTF-8")
        lib.cz_free(p)
        return s
    }
}

/** Seconds a timer waits when the core didn't say (a call that failed): it must not spin. No setting. */
const val PAUSE = 60.0

/** One of the core's switches that its answers leave out while it is on ("enabled" of a menu's item). */
fun JSONObject.on(key: String): Boolean = opt(key) != false
/** An answer read (null: none, or not JSON). */
fun json(t: String?): JSONObject? = t?.let { runCatching { JSONObject(it) }.getOrNull() }
fun jsonList(t: String?): JSONArray? = t?.let { runCatching { JSONArray(it) }.getOrNull() }
fun JSONArray?.objects(): List<JSONObject> = this?.let { a -> List(a.length()) { a.getJSONObject(it) } } ?: emptyList()
fun JSONArray?.strings(): List<String> = this?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList()
/** The core's choices, [[id, name], …]. */
fun JSONArray?.pairs(): List<Pair<String, String>> = this?.let { a -> List(a.length()) { a.getJSONArray(it).let { p -> p.getString(0) to p.getString(1) } } } ?: emptyList()
/** A text, or "" when the core has none (null). */
fun JSONObject.text(key: String): String = if (isNull(key)) "" else optString(key)
