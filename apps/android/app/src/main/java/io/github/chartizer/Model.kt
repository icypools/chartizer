package io.github.chartizer

import android.content.Context
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * The app's window in the core (chartizer-ffi/src/windows.rs) as the screens read it: `view` is the core's last word on the
 * window and its charts, everything else is asked for when it shows and asked again when the core says it changed
 * (`listen`). What the person does goes to the core with `edit`, `does` or a call, which saves, loads and notes it.
 */
class ChartModel(private val ctx: Context, extra: (String) -> String?) {
    private val scope = MainScope()
    /** Debug extra `demo`: generated bars and prices. */
    private val demo = extra("demo") != null

    init {
        openCore(ctx, extra, demo)
        startFiles(extra)
    }

    private val window: String = core("windowSaved").text("front")
    var view: JSONObject by mutableStateOf(core("windowOpen", "window" to window))
        private set
    val charts: List<JSONObject> by derivedStateOf { view.optJSONArray("charts").objects() }
    val active: Int get() = view.optInt("active")
    private val front: JSONObject get() = charts.getOrNull(active) ?: JSONObject()
    /** The active chart: its number in the core, what it shows, whether that is on its way. */
    val chart: Long get() = front.optLong("chart")
    val symbol: String get() = front.text("symbol")
    val interval: String get() = front.text("interval")
    val loading: Boolean get() = front.optBoolean("loading")
    /** Why its bars didn't load ("": they did). */
    val failed: String get() = front.text("failed")
    /** Whether the watchlist shows beside the charts. */
    val listShown: Boolean get() = view.on("showWatchlist")

    /** Moves when a chart is to be drawn again, and what is read off it with it. */
    var version by mutableIntStateOf(0)
        private set
    /** Moves when something about the charts was changed, not only a price or their view. */
    private var edits by mutableIntStateOf(0)
    /** Moves when the core says a chart reads otherwise. */
    private var heard by mutableIntStateOf(0)
    /** How often each of the person's files ("prefs", "watchlists", …) and each page of the core's has changed. */
    private val revisions = HashMap<String, MutableIntState>()
    private fun turn(name: String) = revisions.getOrPut(name) { mutableIntStateOf(0) }
    fun revision(name: String): Int = turn(name).intValue
    /** `name` reads otherwise. (The core says so by itself; here where what the person did has to show at once.) */
    private fun turned(name: String) { turn(name).intValue++ }

    /** The watchlist's rows by symbol as they read now, their latest flashes (up, when) and the flash's look. */
    var quotes by mutableStateOf(mapOf<String, JSONObject>())
        private set
    var flashes by mutableStateOf(mapOf<String, Pair<Boolean, Long>>())
        private set
    var flashStyle by mutableStateOf(JSONObject())
        private set
    var canUndo by mutableStateOf(false)
        private set
    var canRedo by mutableStateOf(false)
        private set
    /** Something to tell on whichever screen is open (a refused compare). */
    var notice by mutableStateOf<String?>(null)
    /** Texts about the person's files (a damaged one moved aside, a save that failed), until they are closed. */
    var fileNotices by mutableStateOf(listOf<String>())
    /** "Reconnect <broker>" to show over the chart; once closed, the mark beside the source label (Sources.kt). */
    var brokerPrompt by mutableStateOf<JSONObject?>(null)
    var brokerWarning by mutableStateOf("")

    /** The theme in use (look.rs `themeNow`). */
    val theme: JSONObject by derivedStateOf { revision("theme"); core("themeNow") }
    fun systemDark(on: Boolean) { core("systemDark", "on" to on); turned("theme") }

    // The screen's own: what has room, where things are drawn (dp), what is asked for.
    var beside by mutableStateOf(false)
    var frames by mutableStateOf<List<FloatArray>>(emptyList())
    var toolsBox by mutableStateOf<Rect?>(null)
    var legendBox by mutableStateOf<Rect?>(null)
    /** The name a menu's item asks for: the question, and the item to run again with the answer. */
    var nameAsk by mutableStateOf<Pair<JSONObject, (String) -> Unit>?>(null)
    var flagColorsShown by mutableStateOf(false)
    /** The watchlist's "Add Symbol" dialog. */
    var adding by mutableStateOf(false)
    /** The page over the chart by the core's name for it (windows/menu.rs "open": "indicators", "ma", "options", …), or
     *  "timeframes"; null: none. */
    var sheet by mutableStateOf<String?>(null)

    /** What a command reads off the active chart, asked again after a change (`live`: with every price too). */
    private fun <T> told(name: String, live: Boolean = false, read: (String) -> T): State<T> {
        val text = derivedStateOf(structuralEqualityPolicy()) { if (live) version else edits; chartText(chart, name) ?: "" }
        return derivedStateOf { read(text.value) }
    }
    private fun told(name: String, live: Boolean = false) = told(name, live) { json(it) ?: JSONObject() }

    /** The scale switches, the drawing tool, magnet and selection, the compares with their changes. */
    val scale by told("scale")
    val drawState by told("drawState")
    val compares by told("compares", live = true)
    /** The indicators on the chart. */
    val studies by told("studies") { jsonList(it).objects() }
    /** The line, volume, profile or pane selected by a tap ("ma:<id>", "st:<id>", "cmp:<symbol>", "volume"; Layers.kt). */
    val selection by told("selection")
    val selectedSeries get() = selection.text("series").ifEmpty { null }

    /** Each chart's source label with the line under it (`chartSource`), and the active one's name and price. */
    val sources: List<JSONObject> by derivedStateOf { heard; charts.map { core("chartSource", "chart" to it.optLong("chart")) } }
    val head: JSONObject by derivedStateOf { heard; quotes; core("chartQuote", "chart" to chart) }

    /** The shown watchlist (list_ui.rs `view`): its rows, every list's name, where a new symbol can go. */
    val listView: JSONObject by derivedStateOf { revision("watchlists"); revision("prefs"); core("listView") }
    val railFolded: Boolean by derivedStateOf { pref("draw.railCollapsed") == true }
    /** The flag colors: {"colors", "canReset", "newColor"} (Flags.kt). */
    val flagView: JSONObject by derivedStateOf { revision("prefs"); core("flags") }

    init {
        chartHooks(extra)
        scope.launch { listen() }
    }

    fun cmd(name: String, vararg kv: Pair<String, Any?>): String? = chartText(chart, name, *kv)
    fun ask(name: String, vararg kv: Pair<String, Any?>): JSONObject? = chartAsk(chart, name, *kv)
    /** The charts were moved, not changed: they are drawn again, in step with each other. */
    fun redraw() {
        if (charts.size > 1 && here("windowSync").optBoolean("again")) scope.launch { redraw() }
        version++
    }
    private fun refresh() { edits++; redraw() }
    /** A command that changes the chart. */
    fun edit(name: String, vararg kv: Pair<String, Any?>): JSONObject? = ask(name, *kv).also { refresh() }

    /** An edit of the window (windows.rs `windowDo`); the answer is the new view, with "ask" or "result", or an "error". */
    fun does(op: String, vararg kv: Pair<String, Any?>): JSONObject {
        val r = core("windowDo", "window" to window, "op" to op, *kv)
        if (!r.has("error")) { view = r; refresh() }
        return r
    }
    fun reads(op: String, vararg kv: Pair<String, Any?>): JSONObject = core("windowRead", "window" to window, "op" to op, *kv)
    /** Any call about this window: where its core page's "desk" or a menu's symbol belongs. */
    fun here(fn: String, vararg kv: Pair<String, Any?>): JSONObject = core(fn, "window" to window, "desk" to window, *kv)
    fun page(name: String): Int = revision("$name/$window")

    /** A menu of the window's (windows/menu.rs): "legend", "phone". */
    fun menu(name: String, vararg about: Pair<String, Any?>): JSONArray = here("windowMenu", "menu" to name, *about).optJSONArray("items") ?: JSONArray()
    /** Runs an item of one of them, a legend line's (`key`) or its button, or of the indicator picker: a name it asks for
     *  is asked for (`nameAsk`), a page it names is shown (`sheet`). */
    fun run(item: String, vararg about: Pair<String, Any?>) {
        val r = here("windowRun", "id" to item, *about)
        again()
        r.optJSONObject("ask")?.let { q -> nameAsk = q to { name -> run(item, *about, "name" to name) } }
        r.text("open").ifEmpty { null }?.let { sheet = it }
    }
    /** Fingers on the charts' area (windows/pointer.rs), `at` in its pixels; drawn again when that moved something. */
    fun pointer(phase: String, at: Offset, size: IntSize, density: Float, vararg more: Pair<String, Any?>): JSONObject =
        here("windowPointer", "phase" to phase, "x" to (at.x / density).toDouble(), "y" to (at.y / density).toDouble(), "touch" to true, *area(size, density), *more)
            .also { if (it.optBoolean("moved")) redraw() }

    fun open(symbol: String) { does("symbol", "symbol" to symbol) }
    fun timeframe(interval: String) { does("interval", "interval" to interval) }

    /** Keys of prefs.json (null: back to the default). */
    fun setPref(key: String, value: Any?) = setPrefs(JSONObject().put(key, value ?: JSONObject.NULL))
    fun setPrefs(set: JSONObject) { core("prefsEdit", "set" to set); turned("prefs") }
    fun pref(key: String): Any? { revision("prefs"); return core("prefsValues", "keys" to JSONArray(listOf(key))).opt(key).takeUnless { it == JSONObject.NULL } }

    fun reset() { here("reset"); again() }
    private fun again() { view = core("windowView", "window" to window); refresh() }

    /** Runs a watchlist menu's item, a row's swipe or a search result's button for the `about` row, section, list or
     *  symbol (list_ui.rs `run`), after the name it asks for; `open`: it leaves for the chart; `problem`: why nothing is
     *  done. True: done, so the search it came from closes. */
    fun runList(item: String, vararg about: Pair<String, Any?>, problem: (String) -> Unit = { notice = it }, open: () -> Unit = {}): Boolean {
        val r = here("listRun", "id" to item, *about)
        // (At once: a swiped row would jump back until the core's news came.)
        turned("watchlists")
        r.optJSONObject("ask")?.let { q -> nameAsk = q to { name -> runList(item, *about, "name" to name, problem = problem, open = open) } }
        if (r.has("problem")) problem(r.text("problem")) else if (r.optBoolean("close")) open()
        when (val panel = r.text("panel")) {
            "" -> {}
            "search" -> adding = true
            "flagColors" -> flagColorsShown = true
            else -> sheet = panel
        }
        return r.optBoolean("done")
    }
    /** A watchlist menu's items (list_ui.rs `menu`), the same on every platform. */
    fun listMenu(menu: String, vararg about: Pair<String, Any?>): JSONArray = here("listMenu", "menu" to menu, *about).optJSONArray("items") ?: JSONArray()

    /** What the app knows of its window: whether it is in front, and its watchlist on the screen. */
    fun place(vararg kv: Pair<String, Any?>) { core("windowPlace", "window" to window, *kv) }

    /** Until the charts have what they show (or it failed). */
    suspend fun loaded() { snapshotFlow { charts.none { it.optBoolean("loading") } }.first { it } }

    fun runs(block: suspend kotlinx.coroutines.CoroutineScope.() -> Unit) { scope.launch(block = block) }

    /** Waits for what changes by itself, for as long as the app runs. */
    private suspend fun listen() {
        var first = true
        while (true) {
            val r = withContext(Dispatchers.IO) { core("wait", "ms" to 30_000, "anew" to first) }
            first = false
            take(r)
        }
    }

    private fun take(r: JSONObject) {
        if (r.optJSONArray("windows").strings().isNotEmpty()) again()
        else if ((r.optJSONArray("charts")?.length() ?: 0) > 0) { heard++; redraw() }
        r.optJSONObject("rows")?.takeIf { it.length() > 0 }?.let { m -> quotes = quotes + m.keys().asSequence().associateWith { m.getJSONObject(it) } }
        r.optJSONObject("style")?.let { if (it.toString() != flashStyle.toString()) flashStyle = it }
        r.optJSONObject("flash")?.takeIf { it.length() > 0 }?.let { f ->
            val now = System.currentTimeMillis()
            flashes = flashes + f.keys().asSequence().associateWith { (f.getString(it) == "up") to now }
        }
        val files = r.optJSONArray("files").strings()
        (files + r.optJSONArray("pages").strings() + r.optJSONArray("logos").strings().map { "logo/$it" }).forEach(::turned)
        if (files.isNotEmpty()) refresh()
        r.optJSONObject("undo")?.let { canUndo = it.optBoolean("can_undo"); canRedo = it.optBoolean("can_redo") }
        r.optJSONObject("notice")?.let { notice = it.text("text") }
        fileNotices = fileNotices + r.optJSONArray("notices").strings()
        r.optJSONObject("brokers")?.let { brokerPrompt = it.optJSONObject("prompt"); brokerWarning = it.text("warning") }
        // What only the app can do: decode images, keep secrets, reach a picked folder.
        r.optJSONArray("images").objects().let { a -> if (a.isNotEmpty()) scope.launch(Dispatchers.IO) { a.forEach(::keepLogo) } }
        r.optJSONArray("secrets").objects().let { a -> if (a.isNotEmpty() && !demo) scope.launch(Dispatchers.IO) { keepSecrets(ctx, a) } }
        r.optJSONObject("sync")?.let { s -> scope.launch(Dispatchers.IO) { syncPlace(ctx, s) } }
    }

    companion object {
        /** The one window's model: it outlives an activity the system makes again. */
        var now: ChartModel? = null
            private set
        fun of(ctx: Context, extra: (String) -> String?): ChartModel = now ?: ChartModel(ctx.applicationContext, extra).also { now = it }
    }
}
