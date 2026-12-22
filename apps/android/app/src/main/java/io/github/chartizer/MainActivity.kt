package io.github.chartizer

import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.ShowChart
import androidx.compose.material.icons.filled.Work
import androidx.compose.material.icons.filled.CandlestickChart
import androidx.compose.material.icons.filled.Functions
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.Draw
import androidx.compose.material.icons.filled.CompareArrows
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material3.*
import androidx.compose.ui.focus.focusRequester
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

data class Row(val symbol: String, val name: String, val section: Boolean, val index: Int = 0)

/** One chart (a core session handle) and the app's state around it. */
class ChartModel(dark: Boolean, val filesDir: File) {
    /** The active chart; Grid.kt holds them all in `cells`. */
    var handle: com.sun.jna.Pointer = Core.lib.cz_chart_new(if (dark) 1 else 0)
    val cells = mutableListOf(handle)
    var active by mutableIntStateOf(0)
    var preset by mutableStateOf(JSONObject("""{"groups":[1],"columns":false}"""))
    /** Room for the watchlist beside the chart (the core's screenLayout: a tablet, a foldable open), and whether it's shown. */
    var beside by mutableStateOf(false)
    var listShown by mutableStateOf(true)
    var gridSync = JSONObject("""{"symbol":false,"interval":false,"crosshair":true,"time":false}""")
    /** The frames drawn last (dp), for touches. */
    var lastFrames: List<FloatArray> = emptyList()
    val lock = Mutex()
    var version by mutableIntStateOf(0)
    var error by mutableStateOf<String?>(null)
    var loading by mutableStateOf(false)
    /** Follows the system; applied on every draw so a change during a load isn't lost. */
    var dark by mutableStateOf(false)
    /** The Settings values (Prefs.kt), as the core reports them, and the appearance they pick. */
    var prefs by mutableStateOf(JSONObject())
    var appearance by mutableStateOf("system")
    var interval by mutableStateOf("W")
    var studies by mutableStateOf(setOf<String>())
    var quotes by mutableStateOf(mapOf<String, Pair<Double, Double>>())
    /** Live quotes (Stream.kt): each row's latest tick flash (up, when) and the flash look; names under the tickers. */
    var flashes by mutableStateOf(mapOf<String, Pair<Boolean, Long>>())
    var flashStyle by mutableStateOf(JSONObject())
    var subtitles by mutableStateOf(mapOf<String, String>())
    /** Pre / post-market or overnight price and its label ("pre", "post", "night") per symbol, and the D / EOD badge of delayed feeds. */
    var extQuotes by mutableStateOf(mapOf<String, Pair<Double, String>>())
    var delays by mutableStateOf(mapOf<String, String>())
    /** Rows with no quote and the core's reason to show instead ("FRED key needed"; streamPoll's "missing"). */
    var missingQuotes by mutableStateOf(mapOf<String, String>())
    /** The scale switches as the core reports them (Session::command "scale"), refreshed with every redraw. */
    var scale by mutableStateOf(JSONObject())
    /** Demo data (generated bars): the extras of volume profiles and net volume come from the same source. */
    var demoMode = false
    val intervals: List<String>
    val types: List<String>
    /** The types' names as shown ("Hollow Candles"), in `types`' order. */
    val typeLabels: List<String>
    var rows by mutableStateOf(listOf<Row>())
    var lists by mutableStateOf(listOf<Pair<String, String>>())
    var listId by mutableStateOf("")
    var listName by mutableStateOf("")
    /** Set by a Portfolios-list row's "Edit Portfolio…": the chart screen opens its portfolios sheet. */
    var portfoliosRequested by mutableStateOf(false)
    var watchlistJson = ""

    /** Every watchlist's symbols, for search (a JSON array). */
    fun allWatchlistSymbols(): String {
        val all = JSONObject(watchlistJson).getJSONArray("watchlists")
        val out = org.json.JSONArray()
        val seen = HashSet<String>()
        for (i in 0 until all.length()) all.getJSONObject(i).getJSONArray("symbols").let { a -> for (j in 0 until a.length()) if (seen.add(a.getString(j))) out.put(a.getString(j)) }
        return out.toString()
    }
    val watchlistFile = File(filesDir, "watchlists.json")

    init {
        val cat = JSONObject(Core.take(Core.lib.cz_catalog()) ?: "{}")
        intervals = cat.getJSONArray("intervals").let { a -> List(a.length()) { a.getString(it) } }
        types = cat.getJSONArray("types").let { a -> List(a.length()) { a.getString(it) } }
        typeLabels = cat.getJSONArray("typeLabels").let { a -> List(a.length()) { a.getString(it) } }
        val stored = readUser(watchlistFile) ?: ""
        watchlistJson = Core.take(Core.lib.cz_watchlists(stored, UUID.randomUUID().toString().replace("-", ""))) ?: ""
        if (stored.isEmpty()) writeUser(watchlistFile, watchlistJson)
        showWatchlist()
    }

    fun showWatchlist() {
        val doc = JSONObject(watchlistJson)
        val all = doc.getJSONArray("watchlists")
        val sel = doc.optString("selectedListID")
        var list = all.getJSONObject(0)
        for (i in 0 until all.length()) if (all.getJSONObject(i).getString("id") == sel) list = all.getJSONObject(i)
        lists = List(all.length()) { all.getJSONObject(it).let { w -> w.getString("id") to w.getString("name") } }
        listId = list.getString("id")
        listName = list.getString("name")
        val syms = list.getJSONArray("symbols")
        rows = List(syms.length()) { i ->
            val s = syms.getString(i)
            if (s.startsWith("###")) Row(s, s.drop(3), true, i) else Row(s, Core.take(Core.lib.cz_display(s)) ?: s, false, i)
        }
    }

    val sections: List<String> get() = rows.filter { it.section }.map { it.name }

    /** Folded watchlist sections, as the Mac keeps them in prefs.json "watchlist.collapsed": "<list id>|<SECTION>". */
    var collapsed by mutableStateOf(setOf<String>())
    /** Symbol flags as the core reads prefs.json: {"colors", "flags": {SYM: {color, hex, name}}, "count"} (Flags.kt). */
    var flagView by mutableStateOf(JSONObject())
    /** The rows that show (watchlist.rs `shown_rows`), as positions in `rows`; the folded sections' names in `folded`. */
    private fun watchRows(): List<JSONObject> {
        val r = call(JSONObject().put("fn", "watchRows").put("symbols", JSONArray(rows.map { it.symbol })).put("list", listId).put("collapsed", JSONArray(collapsed.toList())))
        val a = r?.let { JSONObject(it).optJSONArray("rows") } ?: return emptyList()
        return List(a.length()) { a.getJSONObject(it) }
    }
    fun shownRows(): List<Int> = watchRows().map { it.getInt("index") }
    /** The folded sections of the shown list. */
    val foldedSections: Set<String> by derivedStateOf { watchRows().filter { it.optBoolean("collapsed") }.map { it.getString("section") }.toSet() }
    fun isCollapsed(section: String) = section in foldedSections
    /** The drawing tools strip folded to one button (prefs.json "draw.railCollapsed"). */
    var railFolded by mutableStateOf(false)
    /** Bumped when a crypto or index feed is picked: the source label, its menu and the funding line follow. */
    var cryptoFeedVersion by mutableStateOf(0)
    /** The line, volume, profile or pane selected by a tap ("ma:<id>", "st:<id>", "cmp:<symbol>", "volume"; Layers.kt). */
    var selectedSeries by mutableStateOf<String?>(null)
    /** Undo / redo of your own changes (Undo.kt). */
    var canUndo by mutableStateOf(false)
    var canRedo by mutableStateOf(false)
    var lastSnap: JSONObject? = null
    var restoring = false

    /** One watchlist edit, applied by the core (WatchlistFile::apply) and saved. Returns whether it changed. */
    fun editList(op: JSONObject): Boolean {
        val next = Core.take(Core.lib.cz_watchlist_apply(watchlistJson, op.toString())) ?: return false
        watchlistJson = next
        writeUser(watchlistFile, next)
        showWatchlist()
        noteEdit()
        return true
    }

    /** The watchlists after a portfolio edit kept the Portfolios list in step. */
    fun replaceWatchlists(json: String) {
        watchlistJson = json
        writeUser(watchlistFile, json)
        showWatchlist()
    }

    fun newId(): String = Core.take(Core.lib.cz_uuid(UUID.randomUUID().toString().replace("-", ""))) ?: UUID.randomUUID().toString().uppercase()

    fun refresh() {
        if (!lock.tryLock()) return
        try {
            Core.take(Core.lib.cz_chart_command(handle, """{"cmd":"scale"}"""))?.let { s -> if (s != scale.toString()) runCatching { JSONObject(s) }.getOrNull()?.let { scale = it } }
        } finally { lock.unlock() }
        version++
    }

    /** Runs `f` on the chart unless a load is using it (the handle isn't thread-safe), then redraws. */
    fun edit(f: (com.sun.jna.Pointer) -> Unit) {
        if (!lock.tryLock()) return
        try { f(handle) } finally { lock.unlock() }
        refresh()
    }

    /** Bumped when a chart's symbol ticks (Stream.kt), the symbols the charts show, and when the chart last took a
     *  full set of bars. */
    var chartTicks by mutableIntStateOf(0)
    var chartSymbols = listOf<String>()
    private var barsLoadedAt = System.currentTimeMillis()

    /** An intraday chart whose market is open takes fresh bars a minute after its last load, without the loading
     *  state and keeping the view. */
    private var reloadAsked = false
    suspend fun reloadIfStale() {
        if (loading || reloadAsked) return
        val age = (System.currentTimeMillis() - barsLoadedAt) / 1000.0
        val h = handle
        val iv = interval
        reloadAsked = true
        Ci.io {
            val sym = lock.withLock { Core.take(Core.lib.cz_chart_symbol(h)) ?: "" }
            // The core's rule (pace.rs `bars_due`): an intraday chart in an open market, a minute after its last load.
            val due = call(JSONObject().put("fn", "swift.barsDue").put("symbol", sym).put("interval", iv).put("age", age))?.let { JSONObject(it) }
            if (due != null && !due.isNull("in") && due.optDouble("in") == 0.0 && h == handle && !loading) {
                barsLoadedAt = System.currentTimeMillis()
                loadChart(h, "", "", false)
            }
        }
        reloadAsked = false
        refresh()
    }

    suspend fun load(symbol: String?, iv: String?, demo: Boolean) {
        loading = true
        barsLoadedAt = System.currentTimeMillis()
        if (symbol != null) selectedSeries = null
        if (iv != null) interval = iv
        val h = handle
        val r = Ci.io { loadChart(h, symbol ?: "", iv ?: "", demo) }
        // Another symbol or timeframe was picked for this chart meanwhile: that load finishes it.
        if (r.stale) return
        restoreZoom(cells.indexOf(h), h)
        // Another chart was made the active one: this one is done, the header is the other's.
        if (h != handle) {
            loading = false
            refresh()
            loadEventsAfter(h)
            return
        }
        error = r.error
        loading = false
        cmd("compares")?.let { compares = JSONObject(it) }
        refresh()
        if (symbol != null || iv != null) followActive(demo, kotlinx.coroutines.MainScope())
        loadEventsAfter(h)
    }

    class LoadResult(val stale: Boolean, val error: String?)

    /** Loads a chart in the core's three steps (load.rs): the lock is held only to ask what to fetch and to take it, never
     *  while the network answers. `only`: "compares" or "extras", the ones not loaded yet. Stale: the chart moved on
     *  meanwhile and nothing changed. Blocks: call it off the UI thread. */
    suspend fun loadChart(h: com.sun.jna.Pointer, symbol: String, iv: String, demo: Boolean, only: String = ""): LoadResult {
        suspend fun ask(o: JSONObject) = lock.withLock { Core.take(Core.lib.cz_chart_command(h, o.toString())) }?.let { runCatching { JSONObject(it) }.getOrNull() }
        val plan = ask(JSONObject().put("cmd", "loadPlan").put("symbol", symbol).put("interval", iv).put("demo", demo).put("only", only))
        if (plan == null || plan.has("error") || plan.optBoolean("empty")) return LoadResult(true, null)
        val got = Core.take(Core.lib.cz_call(JSONObject().put("fn", "loadFetch").put("plan", plan).toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }
        val r = ask(JSONObject().put("cmd", "loadTake").put("ticket", got?.opt("ticket"))) ?: return LoadResult(true, null)
        return LoadResult(r.optBoolean("stale"), if (r.isNull("error")) null else r.optString("error"))
    }

    /** A new symbol's earnings and dividends arrive after its bars (they never hold the chart back): waited for off
     *  the lock, shown under it, then redrawn. */
    suspend fun loadEventsAfter(h: com.sun.jna.Pointer) {
        val changed = Ci.io {
            Core.lib.cz_chart_events_wait(h) != 0 && lock.withLock { Core.lib.cz_chart_events_apply(h) != 0 }
        }
        if (changed) refresh()
    }

    /** Fallback for rows the live stream (Stream.kt) has no quote for yet: fetched once, merged in. True while some
     *  row still has none. */
    suspend fun refreshQuotes(): Boolean {
        val syms = rows.filter { !it.section && it.symbol !in quotes }.joinToString(",") { it.symbol }
        if (syms.isEmpty()) return false
        val json = Ci.io { Core.take(Core.lib.cz_quotes(syms)) } ?: return true
        val o = JSONObject(json)
        quotes = quotes + o.keys().asSequence().associateWith { k -> o.getJSONArray(k).let { it.getDouble(0) to it.getDouble(1) } }
        return rows.any { !it.section && it.symbol !in quotes }
    }

    /** `extras` false: the bars aren't loaded yet (cz_chart_load fetches the extras with them). */
    fun chooseStudies(s: Set<String>, extras: Boolean = true) {
        edit { Core.lib.cz_chart_set_studies(it, s.joinToString(",")) }
        afterSettingsChange()
        if (extras) loadExtrasLater()
    }

    /** An indicator picker row (menus.rs `indicator_picker`): a built-in switched on or off, or one more indicator. */
    fun runIndicatorRow(id: String) {
        val arg = id.substringAfter(":", "")
        when {
            id.startsWith("builtin:") -> {
                val b = cmd("builtins")?.let { org.json.JSONArray(it) } ?: org.json.JSONArray()
                val on = (0 until b.length()).any { b.getJSONObject(it).optString("id") == arg && b.getJSONObject(it).optBoolean("on") }
                edit { commandOn(it, if (on) JSONObject().put("cmd", "removeStudy").put("id", arg) else JSONObject().put("cmd", "addStudy").put("kind", arg)) }
                // The moving averages and the volume (built in): removing one forgets that it was hidden.
                syncHiddenPref()
            }
            id.startsWith("study:") -> edit { commandOn(it, JSONObject().put("cmd", "addStudy").put("kind", arg)) }
            else -> return
        }
        afterSettingsChange()
        loadExtrasLater()
    }

    /** What volume profiles and net dollar volume need beside the bars (finer bars, venue sums), fetched off the UI
     *  thread when something is missing (after adding one or changing its options), then redrawn. */
    fun loadExtrasLater() {
        val needs = cmd("needsExtras")?.let { s -> runCatching { JSONObject(s).optBoolean("needs") }.getOrElse { s.trim() == "true" } } ?: return
        if (!needs || loading) return
        val demo = demoMode
        val h = handle
        kotlinx.coroutines.MainScope().launch {
            Ci.io { loadChart(h, "", "", demo, "extras") }
            afterSettingsChange()
        }
    }

    private val settingsFile = File(filesDir, "chart.json")
    /** Saved zooms as candle widths (Zoom.kt): chart.json "zoom". */
    var zoom = JSONObject()
    /** The indicators on the chart as the core describes them (Session::command "studies"). */
    var studyInfo by mutableStateOf(org.json.JSONArray())
    var averages by mutableStateOf(org.json.JSONArray())
    /** The moving averages and the volume: on the chart or not, hidden, their titles (Session::command "builtins"). */
    var builtins by mutableStateOf(org.json.JSONArray())
    /** Drawing tool, magnet and selection (Session::command "drawState"). */
    var drawState by mutableStateOf(JSONObject())
    /** Compare symbols with colors and changes, and the scale (Session::command "compares"). */
    var compares by mutableStateOf(JSONObject())

    /** A core command (Session::command); null while a load holds the chart. */
    fun command(o: JSONObject): String? {
        if (!lock.tryLock()) return null
        return try { Core.take(Core.lib.cz_chart_command(handle, o.toString())) } finally { lock.unlock() }
    }

    fun cmd(name: String, vararg kv: Pair<String, Any?>): String? =
        command(JSONObject().apply { put("cmd", name); kv.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) } })

    /** One of the core's tools on this chart, as a change of the person's (`shellUndo`: not an agent's step); saved
     *  and noted for undo unless it only reads. */
    fun menuTool(name: String, args: JSONObject, save: Boolean = true): JSONObject? {
        val q = JSONObject().put("command", name).put("args", args).put("state", JSONObject().put("shellUndo", true))
        if (!lock.tryLock()) return null
        val r = try { Core.take(Core.lib.cz_control(handle, q.toString())) } finally { lock.unlock() }
        if (save) afterSettingsChange()
        return r?.let { runCatching { JSONObject(it) }.getOrNull() }
    }

    /** Saves chart.json and refreshes what the settings sheet and the indicator chips show. */
    fun afterSettingsChange() {
        // Written over the old file: keys another device synced (the Mac's settings.json) are kept.
        cmd("settings")?.let { v ->
            val old = readUser(settingsFile) ?: ""
            val value = JSONObject(v).apply { if (zoom.length() > 0) put("zoom", zoom) }
            call(JSONObject().put("fn", "syncOverlay").put("file", old).put("value", value))?.let { writeUser(settingsFile, JSONObject(it).optString("text", v)) }
        }
        cmd("studies")?.let { studyInfo = org.json.JSONArray(it) }
        cmd("averages")?.let { averages = org.json.JSONArray(it) }
        cmd("builtins")?.let { builtins = org.json.JSONArray(it) }
        studies = (0 until studyInfo.length()).map { studyInfo.getJSONObject(it).getString("short").uppercase() }.toSet() +
            (0 until builtins.length()).map { builtins.getJSONObject(it) }.filter { it.optBoolean("on") }.map { it.getString("short").uppercase() }
        cmd("drawState")?.let { drawState = JSONObject(it) }
        cmd("compares")?.let { compares = JSONObject(it) }
        refresh()
        noteEdit()
    }

    fun loadSettings(extra: String?) {
        val saved = readUser(settingsFile)
        listOfNotNull(saved, extra).forEach { t -> runCatching { JSONObject(t) }.getOrNull()?.optJSONObject("zoom")?.let { zoom = it } }
        listOfNotNull(saved, extra).forEach { s -> runCatching { JSONObject(s) }.getOrNull()?.let { cmd("applySettings", "settings" to it) } }
        afterSettingsChange()
    }
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val extra = { k: String -> intent.getStringExtra(k)?.takeIf { it.isNotEmpty() } }
        // Debug hooks read by the core from the environment (CI captures): offline=1 (CHARTIZER_OFFLINE: no network,
        // the cache's last copy), fake_fresh=<broker id>[:stale] (CHARTIZER_FAKE_FRESH: a made-up broker quote for the
        // freshest-quote rule). Set before the core's first request.
        extra("offline")?.let { runCatching { android.system.Os.setenv("CHARTIZER_OFFLINE", it, true) } }
        extra("fake_fresh")?.let { runCatching { android.system.Os.setenv("CHARTIZER_FAKE_FRESH", it, true) } }
        // net_log=1: CHARTIZER_NET_LOG, a line per request the core sends, in files/net.log (quiet-when-idle checks).
        extra("net_log")?.let { runCatching { android.system.Os.setenv("CHARTIZER_NET_LOG", java.io.File(filesDir, "net.log").path, true) } }
        setContent {
            val ctx = LocalContext.current
            // Debug hooks: raw_prefs=<json> writes those keys into prefs.json first; panel_search=1 opens a panel's
            // symbol switcher.
            panelSearchAtStart = extra("panel_search") != null
            val model = remember {
                appContext = ctx.applicationContext
                ChartModel(false, ctx.filesDir).also { m ->
                    extra("raw_prefs")?.let { runCatching { JSONObject(it) }.getOrNull() }?.let { o -> o.keys().forEach { k -> m.setRawPref(k, o.get(k)) } }
                    m.loadPrefs(extra("prefs"), extra("popup")); m.initPortfolios(); m.loadCryptoFeeds(ctx.cacheDir); m.noteFileSaves()
                }
            }
            val system = isSystemInDarkTheme()
            val dark = when (model.appearance) { "light" -> false; "dark" -> true; else -> system }
            val scheme = when {
                Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(ctx) else dynamicLightColorScheme(ctx)
                dark -> darkColorScheme()
                else -> lightColorScheme()
            }
            MaterialTheme(colorScheme = scheme) {
                model.dark = dark
                LaunchedEffect(dark) { android.util.Log.i("Chartizer", "dark mode: $dark") }
                App(model, extra)
            }
        }
    }

    // The live quotes poll fast while the app is in front, slowly behind (Stream.kt).
    override fun onResume() { super.onResume(); appForeground.value = true }
    override fun onPause() { super.onPause(); appForeground.value = false }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun App(model: ChartModel, extra: (String) -> String?) {
    val scope = rememberCoroutineScope()
    var tab by remember { mutableIntStateOf(when (extra("tab")) { "watchlist" -> 0; "settings" -> 2; else -> 1 }) }
    // The chart's zone corner was tapped: Settings opens on its zone picker.
    var zoneAsked by remember { mutableStateOf(false) }
    val demo = extra("demo") != null
    model.demoMode = demo
    LaunchedEffect(Unit) {
        // Debug hook: watchlist_ops, a JSON array of watchlist edits applied at start (CI screenshots).
        extra("watchlist_ops")?.let { ops -> val a = org.json.JSONArray(ops); for (i in 0 until a.length()) model.editList(a.getJSONObject(i)) }
        // Debug hook: rail_folded=1 folds the drawing tools strip.
        if (extra("rail_folded") != null) model.setRailFolded(true)
        // Debug hook: collapse=SECTION,… folds those sections of the shown list.
        extra("collapse")?.split(",")?.forEach { model.toggleCollapsed(it.trim().uppercase()) }
        model.loadSettings(extra("settings"))
        // Debug hook: settings_io=1 exports and imports a settings file (Sync.kt).
        if (extra("settings_io") != null) model.settingsFileDemo(java.io.File(model.filesDir.parentFile, "cache"))
        extra("studies")?.let { s -> model.chooseStudies(s.split(",").map { it.trim().uppercase() }.toSet(), extras = false) }
        extra("hover")?.split(",")?.mapNotNull { it.trim().toDoubleOrNull() }?.takeIf { it.size == 2 }?.let {
            Core.lib.cz_chart_hover(model.handle, it[0], it[1])
        }
        // Debug hook: compare=QQQ,AAPL/MSFT adds compares (CI screenshots); cz_chart_load fetches them.
        extra("compare")?.split(",")?.forEach { model.cmd("addCompare", "symbol" to it) }
        model.load(extra("symbol") ?: "SPY", extra("interval") ?: "W", demo)
        // Debug hook: draw_demo places one of each favorite drawing tool (CI screenshots).
        if (extra("draw_demo") != null) { Ci.delay(600); model.cmd("demoDrawings"); model.afterSettingsChange() }
        if (model.error != null && extra("demo_fallback") != null) model.load(null, null, true)
        // Debug hook: ext_line=1 gives the chart an after-hours quote (the extended-hours price line, CI screenshots).
        if (extra("ext_line") != null) { model.cmd("demoExtended"); model.afterSettingsChange() }
        model.restoreGrid(extra("grid"), demo, this, extra("grid_sizes"))
        // Debug hook: scale=invert,log,percent,noauto,stretch (the price axis dragged 120 points), after the load.
        extra("scale")?.let { model.applyScaleHook(it, demo, this) }
        // Debug hooks: pan=<points> scrolls the chart as a finger dragging that far (positive shows older bars);
        // cell_tf=<k>:<interval> makes grid chart k live and gives it that timeframe (its own in a grid).
        extra("pan")?.toDoubleOrNull()?.let { dx -> Ci.delay(800); model.edit { Core.lib.cz_chart_pan(it, dx) }; model.saveZoom() }
        extra("cell_tf")?.split(":")?.takeIf { it.size == 2 }?.let { (k, iv) -> Ci.delay(1500); k.toIntOrNull()?.let { model.activate(it) }; model.load(null, iv, demo) }
        // Debug hook: pane_drag=<dy> drags the first indicator pane's price axis by dy points (down squeezes), as a
        // finger would, once the chart is drawn.
        extra("pane_drag")?.toDoubleOrNull()?.let { dy ->
            // Once the bars are in and the chart has been drawn (its size known to the session).
            var y: Double? = null
            var x = 0.0
            for (attempt in 0 until 40) {
                Ci.delay(500)
                val f = model.lastFrames.getOrNull(model.active) ?: continue
                if (model.loading) continue
                x = f[2] - 20.0
                y = generateSequence(f[3] - 40.0) { it - 5.0 }.takeWhile { it > 0 }
                    .firstOrNull { yy -> model.cmd("paneAxisBegin", "x" to x, "y" to yy)?.let { JSONObject(it).opt("pane") }.let { it is Number } }
                if (y != null) break
            }
            val yy = y ?: return@let
            model.cmd("paneAxisBegin", "x" to x, "y" to yy)
            val r = model.cmd("paneAxisTo", "dy" to dy)
            model.cmd("paneAxisEnd")
            android.util.Log.i("Chartizer", "pane_drag at $x,$yy: $r")
            model.afterSettingsChange()
        }
        // The chart has its data and the start's debug hooks have acted (Ci.kt).
        Ci.loaded = true
    }
    // Debug extra ci_ready=<tag>: "ready <tag>" in the log once settled (CI screenshots wait for it).
    extra("ci_ready")?.let { tag -> LaunchedEffect(tag) { Ci.announceWhenSettled(tag) } }
    // Live quotes and tick flashes (Stream.kt); the one-shot fetch fills in rows the stream hasn't quoted yet.
    // Debug hook: flash=SYMBOL keeps that watchlist row's flash lit.
    StreamEffect(model, demo, extra("flash"), extra("ext_demo"))
    // After the list changes or the app comes back to the front, and again every minute only while a row is still
    // unquoted; nothing in the background.
    val front = appForeground.value
    LaunchedEffect(model.rows, front) {
        if (demo || !front) return@LaunchedEffect
        delay(15_000)
        while (model.refreshQuotes()) delay(60_000)
    }
    // Settings sync through a picked folder (Sync.kt). Debug hook: sync_demo=1.
    SyncEffect(model, extra("sync_demo") != null)
    // Broker market-data sources (Sources.kt): stored credentials into the core. Debug hook: popup=data-sources.
    // Debug hook: fake_ended=<broker id> (with demo) shows the Reconnect bar for a dummy ended sign-in.
    DataSourcesEffect(model, demo, extra("popup") == "data-sources", extra("fake_ended"))
    val window = androidx.compose.ui.platform.LocalConfiguration.current
    val screen = remember(window.screenWidthDp, window.screenHeightDp) {
        call(JSONObject().put("fn", "screenLayout").put("width", window.screenWidthDp).put("height", window.screenHeightDp))?.let { JSONObject(it) } ?: JSONObject()
    }
    val beside = screen.optBoolean("beside")
    model.beside = beside
    // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
    LaunchedEffect(beside) { if (beside && tab == 0) tab = 1 }
    Scaffold(
        bottomBar = {
            NavigationBar {
                // Beside the chart, the Watchlist button shows and hides it.
                NavigationBarItem(selected = if (beside) tab == 1 && model.listShown else tab == 0, onClick = {
                    zoneAsked = false
                    if (!beside) tab = 0
                    else { model.listShown = tab != 1 || !model.listShown; tab = 1; model.saveGrid() }
                }, icon = { Icon(Icons.AutoMirrored.Filled.List, null) }, label = { Text(w("watchlist")) })
                NavigationBarItem(selected = tab == 1, onClick = { zoneAsked = false; tab = 1 }, icon = { Icon(Icons.Filled.CandlestickChart, null) }, label = { Text("Chart") })
                NavigationBarItem(selected = tab == 2, onClick = { zoneAsked = false; tab = 2 }, icon = { Icon(Icons.Filled.Settings, null) }, label = { Text(w("settings")) })
            }
        },
    ) { pad ->
        val watchlist = @Composable { WatchlistScreen(model, extra("popup")) { sym -> tab = 1; scope.launch { model.load(sym, null, demo) } } }
        Row(Modifier.padding(pad).fillMaxSize()) {
          Box(Modifier.weight(1f)) {
            if (tab == 0) watchlist()
            else if (tab == 2) SettingsScreen(model, demo, extra("popup") == "zones" || zoneAsked, extra("popup") == "theme-edit", extra("popup") == "sync")
            else ChartScreen(model, demo, extra("popup"), extra("draw_demo") != null, extra("search"), extra("events"), extra("overlays"), extra("index_feed"), extra("select_series"), extra("screener"),
                onZone = { zoneAsked = true; tab = 2 })
          }
          if (beside && tab == 1 && model.listShown) {
              VerticalDivider()
              Box(Modifier.width(screen.optDouble("listWidth").dp)) { watchlist() }
          }
        }
        // The question a core menu's "confirm" item asks, whichever screen's menu it came from.
        CoreMenuConfirmDialog()
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChartScreen(model: ChartModel, demo: Boolean, popup: String? = null, drawDemo: Boolean = false, searchDemo: String? = null, eventsHook: String? = null, extraOverlays: String? = null, indexFeedHook: String? = null, selectHook: String? = null, screenerHook: String? = null, onZone: () -> Unit = {}) {
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf(searchDemo ?: "") }
    // The header shows the chart's symbol and price (ChartHeader.kt); a tap on it turns it into the search field.
    var searching by remember { mutableStateOf(searchDemo != null) }
    fun endSearch() { query = ""; searching = false }
    // The first search hit, which the keyboard's search key opens (else the text as typed).
    var firstHit by remember { mutableStateOf<String?>(null) }
    var typeMenu by remember { mutableStateOf(popup == "type-menu") }
    var contractMenu by remember { mutableStateOf(popup == "contracts") }
    var studySheet by remember { mutableStateOf(popup == "indicators") }
    // Debug hook: popup=style opens the chart style settings.
    var styleSheet by remember { mutableStateOf(popup == "style") }
    // Debug hooks: popup=arrange opens Arrange all; select_series=<key | pane> selects it (pane: the first pane's indicator).
    var arrange by remember { mutableStateOf(popup == "arrange") }
    // Debug hook: popup=undo removes the first indicator (a change of yours), then opens the menu with Undo / Redo;
    // popup=undone also undoes it.
    var undoHook by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (popup != "undo" && popup != "undone") return@LaunchedEffect
        var first: String? = null
        for (attempt in 0 until 30) {
            Ci.delay(500)
            model.cmd("studies")?.let { runCatching { org.json.JSONArray(it) }.getOrNull() }?.optJSONObject(0)?.optString("id")?.let { first = it }
            if (first != null && model.lastSnap != null && !model.loading) break
        }
        android.util.Log.i("Chartizer", "undo hook: first study $first, snapshot ${model.lastSnap != null}")
        val id = first ?: return@LaunchedEffect
        if (model.lastSnap == null) model.lastSnap = model.snapNow()
        Ci.delay(1500) // past the second in which edits are one step: adding the launch's indicators is a step of its own
        model.cmd("removeStudy", "id" to id)
        model.afterSettingsChange()
        Ci.delay(1200)
        if (popup == "undone") model.undoRedo("undo", demo)
        android.util.Log.i("Chartizer", "undo hook: removed $id, can undo ${model.canUndo}, can redo ${model.canRedo}")
        undoHook = true
    }
    LaunchedEffect(selectHook, model.version) {
        if (selectHook == null || model.selectedSeries != null || model.loading) return@LaunchedEffect
        Ci.delay(600)
        val key = if (selectHook == "pane") model.cmd("studies")?.let { runCatching { org.json.JSONArray(it) }.getOrNull() }?.let { a ->
            (0 until a.length()).map { a.getJSONObject(it) }.firstOrNull { !it.optBoolean("overlay") }?.optString("id")?.let { "st:$it" } } else selectHook
        if (key != null) model.selectSeries(key)
    }
    // Debug hook: popup=draw-tools opens the drawing tools with magnet on and the more-tools menu open.
    var drawing by remember { mutableStateOf(drawDemo || popup == "draw-tools") }
    LaunchedEffect(Unit) { if (popup == "draw-tools") { model.cmd("magnet", "on" to true); model.afterSettingsChange() } }
    var settingsPage by remember { mutableIntStateOf(when (popup) { "studies" -> 0; "averages" -> 1; else -> -1 }) }
    var settingsOnly by remember { mutableStateOf<String?>(null) }
    // Debug hook: popup=timeframes opens the timeframe picker.
    var tfPicker by remember { mutableStateOf(popup == "timeframes") }
    var compareDialog by remember { mutableStateOf(popup == "compare") }
    var eventCard by remember { mutableStateOf<JSONObject?>(null) }
    // Debug hooks: demo (or the events extra) generated events; events=card the latest earnings card.
    LaunchedEffect(model.version > 0) {
        if (model.version <= 0 || (!demo && eventsHook == null)) return@LaunchedEffect
        Ci.delay(500)
        model.cmd("demoEvents")
        model.refresh()
        // events=card-dividend: the latest dividend's card.
        if (eventsHook?.startsWith("card") == true) {
            val kind = if (eventsHook == "card-dividend") "dividend" else "earnings"
            val spots = model.cmd("eventSpots")?.let { org.json.JSONArray(it) } ?: return@LaunchedEffect
            eventCard = (spots.length() - 1 downTo 0).map { spots.getJSONObject(it) }.firstOrNull { it.optString("kind") == kind }
        }
    }
    // Debug hook: popup=layouts opens the menu at Layouts.
    var layoutAsk by remember { mutableStateOf<Pair<String, String>?>(null) }
    var moreMenu by remember { mutableStateOf(popup == "layouts") }
    var financials by remember { mutableStateOf(popup?.startsWith("financials") == true) }
    var curve by remember { mutableStateOf(popup == "curve") }
    var portfolios by remember { mutableStateOf(popup == "portfolios" || popup == "portfolio-edit") }
    // A Portfolios-list row's "Edit Portfolio…" opens the chart with the portfolios sheet.
    LaunchedEffect(model.portfoliosRequested) { if (model.portfoliosRequested) { portfolios = true; model.portfoliosRequested = false } }
    var screener by remember { mutableStateOf(popup == "screener") }
    var options by remember { mutableStateOf(popup?.startsWith("options") == true) }
    val accent = MaterialTheme.colorScheme.primary
    val density = LocalDensity.current.density
    val searchFocus = remember { androidx.compose.ui.focus.FocusRequester() }
    LaunchedEffect(searching) { if (searching) runCatching { searchFocus.requestFocus() } }
    androidx.activity.compose.BackHandler(searching) { endSearch() }
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            windowInsets = WindowInsets(0, 0, 0, 0),
            title = {
                if (!searching) ChartHeader(model, demo) { searching = true }
                else OutlinedTextField(
                    value = query, onValueChange = { query = it.uppercase() }, singleLine = true,
                    placeholder = { Text(w("searchPrompt"), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    leadingIcon = { Icon(Icons.Filled.Search, null) },
                    trailingIcon = { IconButton(onClick = { endSearch() }) { Icon(Icons.Filled.Close, w("close")) } },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { val s = firstHit ?: query.trim(); if (s.isNotEmpty()) { endSearch(); scope.launch { model.load(s, null, demo) } } }),
                    shape = MaterialTheme.shapes.extraLarge,
                    modifier = Modifier.fillMaxWidth().padding(end = 8.dp).focusRequester(searchFocus),
                    // The bar's title style is too tall for the field.
                    textStyle = MaterialTheme.typography.bodyLarge,
                )
            },
            actions = {
                if (!searching) {
                // A future: its other contracts (front, next, third month and the dated ones).
                val chartSym = panelSymbol(model)
                val contracts = remember(chartSym) { contractChoices(chartSym) }
                if (contracts.isNotEmpty()) {
                    Box {
                        IconButton(onClick = { contractMenu = true }) { Icon(Icons.Filled.UnfoldMore, w("switchContract")) }
                        DropdownMenu(expanded = contractMenu, onDismissRequest = { contractMenu = false }) {
                            ContractMenuItems(contracts) { s -> contractMenu = false; scope.launch { model.load(s, null, demo) } }
                        }
                    }
                }
                Box {
                    IconButton(onClick = { typeMenu = true }) { Icon(Icons.Filled.CandlestickChart, w("chartType")) }
                    DropdownMenu(expanded = typeMenu, onDismissRequest = { typeMenu = false }) {
                        // The core's chart type menu (menus.rs `chart_type`): the types, then Style Settings….
                        val items = remember(model.version, typeMenu) {
                            val cur = model.cmd("chartStyle")?.let { JSONObject(it).optJSONObject("style")?.optString("type") } ?: ""
                            call(JSONObject().put("fn", "chartTypeMenu").put("type", cur))?.let { runCatching { JSONObject(it).optJSONArray("items") }.getOrNull() } ?: org.json.JSONArray()
                        }
                        CoreMenuItems(items, close = { typeMenu = false }, run = { id ->
                            if (id == "style") styleSheet = true
                            else model.types.indexOf(id.removePrefix("type:")).takeIf { it >= 0 }?.let { i -> model.edit { Core.lib.cz_chart_set_type(it, i) }; model.afterSettingsChange() }
                        })
                    }
                }
                IconButton(onClick = { studySheet = true }) { Icon(Icons.Filled.Functions, w("indicators")) }
                IconToggleButton(checked = drawing, onCheckedChange = { drawing = it; if (!it) { model.cmd("setTool", "tool" to null); model.afterSettingsChange() } }) {
                    Icon(Icons.Filled.Draw, w("drawingTools"))
                }
                // The rest in the overflow menu, so the search field keeps its room on a phone.
                Box {
                    IconButton(onClick = { moreMenu = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                    DropdownMenu(expanded = moreMenu || undoHook, onDismissRequest = { moreMenu = false; undoHook = false }) {
                        // Undo / Redo of your own changes, while there is something to undo or redo (Undo.kt).
                        UndoRedoItems(model, onDone = { moreMenu = false; undoHook = false }) { op -> scope.launch { model.undoRedo(op, demo) } }
                        // The core's phone chart menu (menus.rs `phone_chart`), as on the iPhone: Indicators, the chart
                        // type and Invert are this toolbar's buttons and chips, the crypto source its chip.
                        val panelSym = panelSymbol(model)
                        val phoneItems = remember(moreMenu, undoHook, model.version) {
                            val applies = call(JSONObject().put("fn", "panelsFor").put("symbol", panelSym))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
                            val layoutFile = readUser(java.io.File(model.filesDir, "layouts.json")) ?: ""
                            val cur = call(JSONObject().put("fn", "layoutsMenu").put("file", layoutFile))?.let { JSONObject(it) }
                            val curId = cur?.optString("current") ?: DEFAULT_LAYOUT_ID
                            val curLayout = if (curId == DEFAULT_LAYOUT_ID) model.defaultLayout() else call(JSONObject().put("fn", "layoutGet").put("file", layoutFile).put("id", curId))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: model.defaultLayout()
                            val modified = call(JSONObject().put("fn", "sameSetup").put("a", commandOn(model.handle, JSONObject().put("cmd", "layout"))).put("b", curLayout)) != "true"
                            val v = JSONObject()
                                .put("file", layoutFile)
                                .put("grid", JSONObject().put("groups", model.preset.getJSONArray("groups")).put("wide", model.beside).put("sync", model.gridSync))
                                .put("layout", JSONObject().put("name", curLayout.optString("name", w("defaultLayout"))).put("modified", modified))
                                .put("panels", applies)
                                .put("compares", model.compares.optJSONArray("compares")?.length() ?: 0)
                                .put("omit", org.json.JSONArray(listOf("indicators", "chartType", "invert", "dataSource", "clearCompares")))
                            val items = call(v.put("fn", "phoneChartMenu"))?.let { runCatching { JSONObject(it).optJSONArray("items") }.getOrNull() } ?: org.json.JSONArray()
                            // Then the chart's own menu (menus.rs `chart`) at the crosshair: the Mac's right-click, touch-adapted.
                            val chart = model.chartMenu()
                            if (chart.length() > 0) items.put(JSONObject().put("separator", true))
                            for (i in 0 until chart.length()) items.put(chart.get(i))
                            items
                        }
                        // The Layouts submenu's own items (the rest are the chart menu's).
                        val phoneIds = setOf("save", "saveAs", "rename", "revert", "delete", "includeSymbol")
                        CoreMenuItems(phoneItems, close = { moreMenu = false; undoHook = false }, run = { id ->
                            when {
                                id == "compare" -> compareDialog = true
                                id == "portfolios" -> portfolios = true
                                id == "screener" -> screener = true
                                id == "options" -> options = true
                                id == "curve" -> curve = true
                                id == "financials" -> financials = true
                                id.startsWith("grid:") -> model.setPreset(JSONObject().put("groups", org.json.JSONArray(id.removePrefix("grid:").split(",").map { it.toInt() })).put("columns", false), demo, scope)
                                id.startsWith("sync:") -> {
                                    val k = id.removePrefix("sync:")
                                    model.gridSync.put(k, !model.gridSync.optBoolean(k))
                                    model.followActive(demo, scope)
                                    model.saveGrid()
                                    model.refresh()
                                }
                                phoneIds.contains(id.substringBefore(":")) || id.startsWith("layout:") -> model.runLayoutMenu(id, demo, scope) { what, name -> layoutAsk = what to name }
                                id == "arrange" -> arrange = true
                                else -> model.runChartMenu(id)
                            }
                        }, startIn = if (popup == "layouts") "layouts" else null)
                    }
                    LayoutNameDialog(model, layoutAsk) { layoutAsk = null }
                }
                }
            },
        )
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            // The starred timeframes, then the picker with every timeframe (Timeframes.kt).
            TimeframeChips(model, onPick = { iv -> scope.launch { model.load(null, iv, demo) } }, onMore = { tfPicker = true })
            VerticalDivider(Modifier.height(24.dp).padding(horizontal = 2.dp))
            // % log invert ETH auto (ScaleControls).
            ScaleChips(model, demo)
        }
        // In a grid each chart draws its source (drawCellSource): the active one's, with its menu, under the legend.
        if (model.cells.size > 1) SourceLabel(model, demo, Modifier.padding(horizontal = 12.dp))
        if (compareDialog) CompareDialog(model, demo) { compareDialog = false }
        eventCard?.let { EventCard(it, remember(it) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }, demo) { eventCard = null } }
        val cellSources = rememberCellSources(model)
        Box(Modifier.fillMaxSize().padding(horizontal = 8.dp).padding(bottom = 8.dp)) {
            Surface(shape = MaterialTheme.shapes.large, tonalElevation = 1.dp, modifier = Modifier.fillMaxSize()) {
                Canvas(
                    Modifier.fillMaxSize()
                        .pointerInput(Unit) { chartGestures(model, demo) }
                        .pointerInput(Unit) {
                            detectTapGestures(
                                onDoubleTap = { p ->
                                    if (model.dividerEven(p.x / density, p.y / density)) return@detectTapGestures
                                    // On the price axis: back to auto-fit (an indicator pane's: fitted again).
                                    val (_, ax, ay) = model.cellAt(p.x / density, p.y / density)
                                    if (model.cmd("paneAxisReset", "x" to ax, "y" to ay)?.let { JSONObject(it).opt("pane") } is Int) {
                                        model.afterSettingsChange()
                                        return@detectTapGestures
                                    }
                                    if (model.cmd("scaleDragBegin", "x" to ax, "y" to ay)?.let { JSONObject(it).optBoolean("axis") } == true) {
                                        model.cmd("scaleDragEnd"); model.cmd("resetScale"); model.afterSettingsChange()
                                        return@detectTapGestures
                                    }
                                    if (model.drawState.isNull("tool") || !model.drawState.has("tool")) { model.edit { Core.lib.cz_chart_reset_view(it) }; model.saveZoom() } },
                                onTap = { p ->
                                    val (_, lx, ly) = model.cellAt(p.x / density, p.y / density)
                                    if (!model.drawState.has("tool") || model.drawState.isNull("tool")) {
                                        model.eventAt(lx, ly)?.let { eventCard = it; return@detectTapGestures }
                                    }
                                    val r = model.cmd("tap", "x" to lx, "y" to ly, "touch" to true)?.let { JSONObject(it) }
                                    if (r?.optBoolean("consumed") != true) model.edit { Core.lib.cz_chart_hover(it, -1.0, -1.0) }
                                    // No drawing hit (and no tool): the pane, line, volume or profile under the tap.
                                    if (r?.optBoolean("consumed") != true && (!model.drawState.has("tool") || model.drawState.isNull("tool"))) model.selectSeriesAt(lx, ly)
                                    else if (r?.optBoolean("consumed") == true && model.selectedSeries != null) model.selectSeries(null)
                                    model.afterSettingsChange()
                                },
                                onLongPress = { p -> val (_, lx, ly) = model.cellAt(p.x / density, p.y / density); model.edit { Core.lib.cz_chart_hover(it, lx, ly) } },
                            )
                        }
                        .pointerInput(Unit) {
                            detectDragGesturesAfterLongPress { change, _ ->
                                val (_, lx, ly) = model.cellAt(change.position.x / density, change.position.y / density)
                                model.edit { Core.lib.cz_chart_hover(it, lx, ly) }
                            }
                        }
                ) {
                    if (model.version < 0) return@Canvas // redraw when the chart changes
                    val w = size.width / density
                    val h = size.height / density
                    // Every chart at its frame; the active one outlined when there are several.
                    val frames = model.frames(w, h)
                    model.lastFrames = frames
                    val nc = drawContext.canvas.nativeCanvas
                    if (model.lock.tryLock()) {
                        try {
                            model.syncCharts()
                            model.cells.forEachIndexed { i, hd ->
                                val f = frames.getOrNull(i) ?: return@forEachIndexed
                                Core.lib.cz_chart_set_dark(hd, if (model.dark) 1 else 0)
                                val json = Core.take(Core.lib.cz_chart_render(hd, f[2].toDouble(), f[3].toDouble())) ?: return@forEachIndexed
                                nc.save()
                                nc.translate(f[0] * density, f[1] * density)
                                nc.clipRect(0f, 0f, f[2] * density, f[3] * density)
                                ChartPainter.paint(nc, json, density)
                                if (i != model.active) drawCellLegend(nc, model, hd, f, density)
                                // A grid: every chart its own source label (a single chart has SourceLabel below).
                                if (model.cells.size > 1) {
                                    val sym = Core.take(Core.lib.cz_chart_symbol(hd)) ?: ""
                                    val bottom = commandOn(hd, JSONObject().put("cmd", "sourceLabelBottom"))?.optDouble("bottom", 46.0)?.toFloat() ?: 46f
                                    cellSources[sym]?.let { drawCellSource(nc, it, f[2], f[3], if (i == model.cells.size - 1) 96f else 14f, bottom, density, model.dark) }
                                }
                                nc.restore()
                            }
                        } finally { model.lock.unlock() }
                    }
                    if (model.cells.size > 1) frames.getOrNull(model.active)?.let { f ->
                        drawRect(accent, androidx.compose.ui.geometry.Offset(f[0] * density + 1, f[1] * density + 1),
                            androidx.compose.ui.geometry.Size(f[2] * density - 2, f[3] * density - 2), style = androidx.compose.ui.graphics.drawscope.Stroke(2 * density))
                    }
                }
            }
            // The data source, bottom left of the price chart: above its indicator panes and time axis and the lowest row
            // of event bubbles (the core's sourceLabelBottom; 46 dp while a load holds the chart), right of the drawing
            // tools' edge. In a grid each chart draws its own (drawCellSource; reading version recomposes when the grid changes).
            val labelBottom = remember(model.version) {
                model.cmd("sourceLabelBottom")?.let { runCatching { JSONObject(it).optDouble("bottom", 46.0) }.getOrNull() } ?: 46.0
            }
            if (model.version >= 0 && model.cells.size <= 1) SourceLabel(model, demo, Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 96.dp, bottom = labelBottom.dp), popup == "index-feed", indexFeedHook)
            if (model.cells.size <= 1) ZoneCorner(model, Modifier.align(Alignment.BottomEnd), onZone)
            if (model.version >= 0) LegendRows(model) { key -> settingsOnly = key; settingsPage = if (key == "ma") 1 else 0 }
            SelectionBar(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp)) { key -> settingsOnly = key; settingsPage = if (key == "ma") 1 else 0 }
            if (drawing) DrawingTools(model, Modifier.align(Alignment.CenterStart).padding(start = 6.dp), moreOpen = popup == "draw-tools")
            if (query.isNotBlank()) SearchResults(model, query, demo, Modifier.align(Alignment.TopCenter), onFirst = { firstHit = it }) { sym ->
                endSearch()
                if (sym != null) scope.launch { model.load(sym, null, demo) }
            }
            if (model.loading) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
            model.error?.let { e ->
                Snackbar(Modifier.align(Alignment.BottomCenter).padding(12.dp)) { Text(e) }
            }
            FileNotices()
            // "Reconnect <broker>" when a broker has ended a sign-in (Sources.kt; the core decides when and which).
            ReconnectBar(model, demo, Modifier.align(Alignment.TopCenter))
        }
    }
    if (arrange) ArrangeAllSheet(model) { arrange = false }
    if (styleSheet) ChartStyleSheet(model) { styleSheet = false }
    if (settingsPage >= 0) ChartSettingsSheet(model, settingsPage, settingsOnly) { settingsPage = -1; settingsOnly = null }
    if (tfPicker) TimeframeSheet(model, onPick = { iv -> tfPicker = false; scope.launch { model.load(null, iv, demo) } }) { tfPicker = false }
    // Debug hook: popup=financials, financials-overview | -estimates | -dividends | -statements, financials-annual.
    // Debug hook: popup=options, or options:<preset name>.
    // Hooks after the preset, separated by "|": save=<name> (saves it and opens Saved), zoom=<factor> (the payoff
    // zoomed around the spot), presets=1 (the Strategies menu open); popup=options-columns opens the Columns choice.
    if (options) {
        val parts = popup?.takeIf { it.startsWith("options:") }?.substringAfter(":")?.split("|")
        val hooks = parts?.drop(1)?.associate { it.substringBefore("=") to it.substringAfter("=") } ?: emptyMap()
        OptionsSheet(model, demo, parts?.firstOrNull()?.ifEmpty { null }, popup == "options-columns", hooks["save"], hooks["zoom"]?.toDoubleOrNull(), hooks["presets"] != null) { options = false }
    }
    if (screener) ScreenerSheet(model, demo, open = screenerHook, onChart = { sym -> screener = false; scope.launch { model.load(sym, null, false) } }) { screener = false }
    if (portfolios) PortfoliosSheet(model, onChart = { sym -> portfolios = false; scope.launch { model.load(sym, null, false) } }, startEditing = popup == "portfolio-edit") { portfolios = false }
    if (curve) CurveSheet(model, demo, extraOverlays) { curve = false }
    if (financials) FinancialsSheet(model, demo, popup?.removePrefix("financials-")?.takeIf { it in listOf("overview", "estimates", "dividends", "statements") }, popup == "financials-annual") { financials = false }
    if (studySheet) {
        ModalBottomSheet(onDismissRequest = { studySheet = false }) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(w("indicators"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                TextButton(onClick = { studySheet = false; settingsPage = 0 }) { Text(w("settings")) }
            }
            IndicatorPicker(model) { id ->
                when {
                    id == "editMAs" -> { studySheet = false; settingsPage = 1 }
                    id == "builtin:events" -> model.setPref(JSONObject().put("chart.events", !model.prefs.optBoolean("chart.events", true)))
                    else -> model.runIndicatorRow(id)
                }
            }
        }
    }
}
