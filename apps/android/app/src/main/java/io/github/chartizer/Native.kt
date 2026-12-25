package io.github.chartizer

import androidx.compose.ui.graphics.Color
import org.json.JSONArray
import org.json.JSONObject
import com.sun.jna.Library
import com.sun.jna.Native as Jna
import com.sun.jna.NativeLong
import com.sun.jna.Pointer
import com.sun.jna.ptr.NativeLongByReference

/** How wide and high a text is (cz_set_text_measure): `weight` 0 regular to 3 bold, `face` 0 plain, 1 even-width digits,
 *  2 monospaced; the size goes to `out` as two doubles. */
interface TextMeasure : com.sun.jna.Callback {
    fun invoke(text: Pointer, length: NativeLong, size: Double, weight: Int, face: Int, out: Pointer)
}

/** The Rust core (core/chartizer-ffi) through its C ABI: a chart by the number `windowView` gives it. Strings returned are
 *  UTF-8 and freed with cz_free. */
@Suppress("FunctionName")
interface CoreLib : Library {
    fun cz_free(p: Pointer?)
    fun cz_call(json: String): Pointer?
    fun cz_set_text_measure(measure: TextMeasure)
    fun cz_chart_draw(chart: NativeLong, width: Double, height: Double): Pointer?
    fun cz_drawlist_from_ops(ops: String): Pointer?
    fun cz_drawlist_nums(list: Pointer, n: NativeLongByReference): Pointer?
    fun cz_drawlist_text(list: Pointer, n: NativeLongByReference): Pointer?
    fun cz_drawlist_free(list: Pointer)
    fun cz_chart_command(chart: NativeLong, json: String): Pointer?
}

/** A draw list of the core's (draw_list.rs): its numbers, and its texts in UTF-8. */
class DrawList(val numbers: DoubleArray, val text: ByteArray)

object Core {
    /** Held here: the core calls it for as long as the app runs, from any thread. */
    private val measure = object : TextMeasure {
        private val sizes = android.util.LruCache<String, DoubleArray>(2000)
        override fun invoke(text: Pointer, length: NativeLong, size: Double, weight: Int, face: Int, out: Pointer) {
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

    /** Told each file and page a call says it changed ("turned"), on the main thread: what shows them is read again at
     *  once (`wait` tells it a moment later). */
    var turned: (String) -> Unit = {}
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    fun told(answer: JSONObject?): JSONObject? {
        val names = answer?.texts("turned") ?: emptyList()
        if (names.isNotEmpty()) { if (main.looper.isCurrentThread) names.forEach(turned) else main.post { names.forEach(turned) } }
        return answer
    }

    /** A chart as it is drawn at a size (null: it is gone), or a page's from the "ops" its call answered. */
    fun draw(chart: Long, width: Float, height: Float) = drawn(lib.cz_chart_draw(NativeLong(chart), width.toDouble(), height.toDouble()))
    fun draw(ops: String) = drawn(lib.cz_drawlist_from_ops(ops))

    private fun drawn(list: Pointer?): DrawList? {
        if (list == null) return null
        val n = NativeLongByReference()
        val numbers = lib.cz_drawlist_nums(list, n)?.getDoubleArray(0, n.value.toInt()) ?: DoubleArray(0)
        val text = lib.cz_drawlist_text(list, n)?.getByteArray(0, n.value.toInt()) ?: ByteArray(0)
        lib.cz_drawlist_free(list)
        return DrawList(numbers, text)
    }

    fun take(p: Pointer?): String? {
        if (p == null) return null
        val s = p.getString(0, "UTF-8")
        lib.cz_free(p)
        return s
    }
}

private fun request(name: String, value: String, kv: Array<out Pair<String, Any?>>) =
    JSONObject().put(name, value).apply { kv.forEach { (k, v) -> if (v != null) put(k, v) } }

/** A call to the core (an argument that is null is left out) with its answer: an object, or a list. */
fun core(fn: String, vararg kv: Pair<String, Any?>): JSONObject = Core.told(json(coreText(fn, kv))) ?: JSONObject()
fun coreList(fn: String, vararg kv: Pair<String, Any?>): List<JSONObject> = jsonList(coreText(fn, kv))
private fun coreText(fn: String, kv: Array<out Pair<String, Any?>>) = Core.take(Core.lib.cz_call(request("fn", fn, kv).toString()))

/** A command on one chart (Session::command): the answer's text, an object's or a list's. */
fun chartText(chart: Long, name: String, vararg kv: Pair<String, Any?>): String? =
    Core.take(Core.lib.cz_chart_command(NativeLong(chart), request("cmd", name, kv).toString()))

fun chartAsk(chart: Long, name: String, vararg kv: Pair<String, Any?>): JSONObject? = Core.told(json(chartText(chart, name, *kv)))

/** An answer read (null: none, or not JSON). */
fun json(t: String?): JSONObject? = t?.let { runCatching { JSONObject(it) }.getOrNull() }
fun jsonList(t: String?): List<JSONObject> = t?.let { runCatching { JSONArray(it) }.getOrNull() }.each { getJSONObject(it) }

// What is in an answer. What the core leaves out or has none of (null) reads as "", off, no items.
fun JSONObject.text(key: String): String = if (isNull(key)) "" else optString(key)
fun JSONObject.textOrNull(key: String): String? = text(key).ifEmpty { null }
fun JSONObject.on(key: String): Boolean = optBoolean(key)
/** Whether an item can be used: the core leaves "enabled" out while it can. */
val JSONObject.enabled: Boolean get() = opt("enabled") != false
/** One of the core's "#RRGGBB" colors, or `none`. */
fun JSONObject.color(key: String, none: Color = Color.Gray): Color = textOrNull(key)?.let(::hexColor) ?: none
fun JSONObject.list(key: String): List<JSONObject> = optJSONArray(key).each { getJSONObject(it) }
fun JSONObject.texts(key: String): List<String> = optJSONArray(key).each { text(it) }
fun JSONObject.rows(key: String): List<JSONArray> = optJSONArray(key).each { getJSONArray(it) }
/** The core's choices, [[id, name], …]. */
fun JSONObject.pairs(key: String): List<Pair<String, String>> = rows(key).map { it.text(0) to it.text(1) }
fun <T> JSONArray?.each(read: JSONArray.(Int) -> T): List<T> = this?.let { a -> List(a.length()) { a.read(it) } } ?: emptyList()
fun JSONArray.text(i: Int): String = if (isNull(i)) "" else optString(i)
fun JSONArray.color(i: Int, none: Color): Color = text(i).ifEmpty { null }?.let(::hexColor) ?: none

private val words by lazy { core("words") }

/** A label, tooltip or prompt from the core's table (words.rs), the same words in every app. */
fun w(key: String): String = words.text(key)

/** A text with a name in it. */
fun w(key: String, name: String): String = w(key).replace("{name}", name)
