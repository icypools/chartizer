package io.github.chartizer

import kotlinx.coroutines.withContext
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.MainScope
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.CandlestickChart
import androidx.compose.material.icons.filled.Functions
import androidx.compose.material.icons.filled.Draw
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material3.*
import androidx.compose.ui.focus.focusRequester
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

/** A watchlist row that shows: a ticker, or a section's header (`folded`: its tickers are hidden). */
data class Row(val symbol: String, val name: String, val section: Boolean, val index: Int, val folded: Boolean)

/** One chart (a core session handle) and the app's state around it. */
class ChartModel(dark: Boolean, val filesDir: File) {
    /** The active chart; Grid.kt holds them all in `cells`. */
    var handle: com.sun.jna.Pointer = Core.lib.cz_chart_new(if (dark) 1 else 0)
    val cells = mutableListOf(handle)
    /** The grid's shape, the active chart, what the charts follow, the dividers' places and whether the watchlist shows
     *  beside them (window.rs `Window`), as the core's last answer has it. */
    var grid by mutableStateOf(JSONObject())
    val active: Int get() = grid.optInt("active")
    val listShown: Boolean get() = grid.on("showWatchlist")
    /** The size the charts have together (dp). */
    var gridW = 0f
    var gridH = 0f
    /** Room for the watchlist beside the chart (the core's screenLayout: a tablet, a foldable open). */
    var beside by mutableStateOf(false)
    /** The frames drawn last (dp), for touches and for what sits over the active chart. */
    var lastFrames by mutableStateOf<List<FloatArray>>(emptyList())
    /** The drawing tools' box over the charts (dp) while they show: the legends keep clear of it. */
    var toolsBox by mutableStateOf<androidx.compose.ui.geometry.Rect?>(null)
    val lock = Mutex()
    /** Something to tell on whichever screen is open (a refused compare). */
    var notice by mutableStateOf<String?>(null)
    var version by mutableIntStateOf(0)
    /** Why a chart's last load failed, until one brings its bars. */
    private var failed by mutableStateOf(mapOf<com.sun.jna.Pointer, String>())
    val error: String? get() = failed[handle]
    var loading by mutableStateOf(false)
    /** Follows the system; applied on every draw so a change during a load isn't lost. */
    var dark by mutableStateOf(false)
    /** The Settings values (Prefs.kt), as the core reports them, and the appearance they pick. */
    var prefs by mutableStateOf(JSONObject())
    var appearance by mutableStateOf("system")
    var interval by mutableStateOf("")
    var quotes by mutableStateOf(mapOf<String, Pair<Double, Double>>())
    /** Live quotes (Stream.kt): each row's latest tick flash (up, when) and the flash look; names under the tickers. */
    var flashes by mutableStateOf(mapOf<String, Pair<Boolean, Long>>())
    var flashStyle by mutableStateOf(JSONObject())
    var subtitles by mutableStateOf(mapOf<String, String>())
    /** Pre / post-market or overnight price and its label ("pre", "post", "night") per symbol, and the D / EOD badge of delayed feeds. */
    var extQuotes by mutableStateOf(mapOf<String, Pair<Double, String>>())
    var delays by mutableStateOf(mapOf<String, Pair<String, String?>>())
    /** Rows with no quote and the core's reason to show instead ("FRED key needed"; streamPoll's "missing"). */
    var missingQuotes by mutableStateOf(mapOf<String, String>())
    /** The scale switches as the core reports them (Session::command "scale"), refreshed with every redraw. */
    var scale by mutableStateOf(JSONObject())
    /** Demo data (generated bars): the extras of volume profiles and net volume come from the same source. */
    var demoMode = false
    /** watchlists.json's text, and the folded sections as the Mac keeps them in prefs.json "watchlist.collapsed":
     *  "<list id>|<SECTION>". */
    var watchlistJson by mutableStateOf("")
    var collapsed by mutableStateOf(setOf<String>())
    /** The shown list as the core gives it (list_ui.rs `view`): its rows, every list's name, where a new symbol can go. */
    val listView: JSONObject by derivedStateOf { listCall("listView", JSONObject().put("collapsed", JSONArray(collapsed.toList())).put("platform", "android")) }
    val rows: List<Row> by derivedStateOf {
        listView.optJSONArray("rows").objects().map { Row(it.optString("symbol"), it.optString("section").ifEmpty { it.optString("display") }, it.has("section"), it.optInt("index"), it.optBoolean("collapsed")) }
    }
    val lists: List<Pair<String, String>> by derivedStateOf { listView.optJSONArray("lists").objects().map { it.optString("id") to it.optString("name") } }
    val listId: String get() = listView.optString("id")
    val listName: String get() = listView.optString("name")
    /** The name a watchlist menu's item asks for before its edit (`ask` to `edit`), and the flag colors' dialog (Watchlist.kt). */
    var listAsk by mutableStateOf<Pair<JSONObject, JSONObject>?>(null)
    var flagColorsShown by mutableStateOf(false)
    /** Set by a watchlist menu: the chart screen opens its portfolios sheet, as it is ("open") or on a "new" one. */
    var portfoliosRequested by mutableStateOf<String?>(null)
    val watchlistFile = File(filesDir, "watchlists.json")

    init {
        val stored = readUser(watchlistFile) ?: ""
        watchlistJson = Core.take(Core.lib.cz_watchlists(stored, UUID.randomUUID().toString().replace("-", ""))) ?: ""
        if (stored.isEmpty()) writeUser(watchlistFile, watchlistJson)
    }

    /** Symbol flags as the core reads prefs.json: {"colors", "flags": {SYM: {color, hex, name}}, "count"} (Flags.kt). */
    var flagView by mutableStateOf(JSONObject())
    /** The active chart's legend (dp, in the charts' area): the core keeps drawing labels clear of it. */
    var legendBox by mutableStateOf<androidx.compose.ui.geometry.Rect?>(null)
    /** Bumped when a sync or an undo changed what an open options sheet shows: its strategies or settings. */
    var optionsRevision by mutableIntStateOf(0)
    /** The drawing tools strip folded to one button (prefs.json "draw.railCollapsed"). */
    var railFolded by mutableStateOf(false)
    var legendFolded by mutableStateOf(false)
    /** Bumped when a crypto or index feed is picked: the source label, its menu and the funding line follow. */
    var cryptoFeedVersion by mutableStateOf(0)
    /** The line, volume, profile or pane selected by a tap ("ma:<id>", "st:<id>", "cmp:<symbol>", "volume"; Layers.kt). */
    var selectedSeries by mutableStateOf<String?>(null)
    /** Undo / redo of your own changes (Undo.kt). */
    var canUndo by mutableStateOf(false)
    var canRedo by mutableStateOf(false)

    /** One watchlist edit, applied by the core (WatchlistFile::apply) and saved. Returns whether it changed. */
    fun editList(op: JSONObject): Boolean {
        val next = Core.take(Core.lib.cz_watchlist_apply(watchlistJson, op.toString())) ?: return false
        watchlistJson = next
        writeUser(watchlistFile, next)
        noteEdit()
        return true
    }

    /** The watchlists as another device synced them. */
    fun replaceWatchlists(json: String) {
        watchlistJson = json
        writeUser(watchlistFile, json)
    }

    /** Runs `f` with the charts to itself (a handle isn't thread-safe). A load has them only for the moment it asks what
     *  to fetch and the moment it takes it, so what you do meanwhile waits for it and isn't lost. Not inside itself. */
    fun <T> locked(f: () -> T): T = kotlinx.coroutines.runBlocking { lock.withLock { f() } }

    fun refresh() {
        cmd("scale")?.let { s -> if (s != scale.toString()) runCatching { JSONObject(s) }.getOrNull()?.let { scale = it } }
        version++
    }

    /** Runs `f` on the chart, then redraws. */
    fun edit(f: (com.sun.jna.Pointer) -> Unit) {
        locked { f(handle) }
        refresh()
    }

    /** Bumped when a chart's symbol ticks (Stream.kt). */
    var chartTicks by mutableIntStateOf(0)

    /** Bars whose time has come (the core's rule, pace.rs `bars_due`), on every chart, without the loading state and
     *  keeping the view. */
    private var reloadAsked = false
    suspend fun reloadIfStale() {
        if (loading || reloadAsked) { reloadMissed = true; return }
        reloadAsked = true
        try {
            do {
                reloadMissed = false
                for (h in cells.toList()) {
                    val r = Ci.io { loadChart(h, "", "", false, "due") }
                    if (r.stale) continue
                    took(h, r)
                    refresh()
                    loadRest(h, r.more)
                }
            } while (reloadMissed)
        } finally { reloadAsked = false }
    }

    /** `reloadIfStale` was asked during a load: looked at once that is over. */
    private var reloadMissed = false
    /** Counts the symbols and timeframes picked. */
    private var picks = 0

    /** To the end also when the screen that asked has gone. */
    suspend fun load(symbol: String?, iv: String?, demo: Boolean) = withContext(NonCancellable) {
        loadActive(symbol, iv, demo)
        if (reloadMissed && !loading && !demo) MainScope().launch { reloadIfStale() }
        Unit
    }

    private suspend fun loadActive(symbol: String?, iv: String?, demo: Boolean) {
        loading = true
        val picked = symbol != null || iv != null
        val pick = if (picked) ++picks else 0
        if (symbol != null) selectedSeries = null
        if (iv != null) interval = iv
        val h = handle
        val r = Ci.io { loadChart(h, symbol ?: "", iv ?: "", demo) }
        // Another symbol or timeframe was picked for this chart meanwhile: that load finishes it.
        if (r.stale) { if (h !in cells) loading = false; return }
        took(h, r)
        val at = cells.indexOf(h)
        restoreZoom(at, h)
        // Linked charts follow the one that changed, which may no longer be the active one; a later pick wins.
        if (at >= 0 && picked && pick == picks) editWindow(JSONObject().put("op", "follow").put("cell", at))
        // Another chart was made the active one: this one is done, the header is the other's.
        if (h != handle) {
            loading = false
            refresh()
            loadRest(h, r.more)
            return
        }
        loading = false
        cmd("compares")?.let { compares = JSONObject(it) }
        refresh()
        loadRest(h, r.more)
    }

    /** What one step of a load did. Stale: the chart moved on meanwhile (or there was nothing to do) and nothing
     *  changed. `bars`: it was for the bars, and `error` is why they didn't come. `more`: a later part to run `loadRest` for. */
    class LoadResult(val stale: Boolean, val bars: Boolean = false, val error: String? = null, val more: Long? = null)

    /** Keeps or clears a chart's reason after a load for its bars. */
    fun took(h: com.sun.jna.Pointer, r: LoadResult) {
        if (r.bars) failed = if (r.error == null) failed - h else failed + (h to r.error)
    }

    /** Loads a chart in the core's three steps (load.rs): the lock is held only to ask what to fetch and to take it, never
     *  while the network answers. `only`: "compares" or "extras", the ones not loaded yet; "due", the bars when their
     *  time has come. Blocks: call it off the UI thread. */
    suspend fun loadChart(h: com.sun.jna.Pointer, symbol: String, iv: String, demo: Boolean, only: String = ""): LoadResult {
        val plan = ask(h, JSONObject().put("cmd", "loadPlan").put("symbol", symbol).put("interval", iv).put("demo", demo).put("only", only))
        if (plan == null || plan.has("error") || plan.optBoolean("empty")) return LoadResult(true)
        return loadStep(h, "plan", plan)
    }

    private suspend fun ask(h: com.sun.jna.Pointer, o: JSONObject) =
        lock.withLock { Core.take(Core.lib.cz_chart_command(h, o.toString())) }?.let { runCatching { JSONObject(it) }.getOrNull() }

    private suspend fun loadStep(h: com.sun.jna.Pointer, key: String, what: Any): LoadResult {
        val got = Core.take(Core.lib.cz_call(JSONObject().put("fn", "loadFetch").put(key, what).toString()))?.let { runCatching { JSONObject(it) }.getOrNull() }
        val r = ask(h, JSONObject().put("cmd", "loadTake").put("ticket", got?.opt("ticket"))) ?: return LoadResult(true)
        return LoadResult(r.optBoolean("stale"), r.has("error"), if (r.isNull("error")) null else r.optString("error"), if (r.isNull("more")) null else r.getLong("more"))
    }

    /** The parts of a load that come later: the bars an older copy stood in for, a new symbol's earnings and dividends. */
    suspend fun loadRest(h: com.sun.jna.Pointer, more: Long?) {
        var next = more
        while (next != null) {
            val ask = next
            val r = Ci.io { loadStep(h, "more", ask) }
            if (r.stale) return
            took(h, r)
            if (h == handle) cmd("compares")?.let { compares = JSONObject(it) }
            refresh()
            next = r.more
        }
    }

    /** `extras` false: the bars aren't loaded yet (the load fetches the extras with them). */
    fun chooseStudies(s: Set<String>, extras: Boolean = true) {
        edit { Core.lib.cz_chart_set_studies(it, s.joinToString(",")) }
        afterSettingsChange()
        if (extras) loadExtrasLater()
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
    var averages by mutableIntStateOf(0)
    /** The moving averages and the volume: on the chart or not, hidden, their titles (Session::command "builtins"). */
    var builtins by mutableStateOf(org.json.JSONArray())
    /** Drawing tool, magnet and selection (Session::command "drawState"). */
    var drawState by mutableStateOf(JSONObject())
    /** Compare symbols with colors and changes, and the scale (Session::command "compares"). */
    var compares by mutableStateOf(JSONObject())

    /** A core command (Session::command). */
    fun command(o: JSONObject): String? = locked { Core.take(Core.lib.cz_chart_command(handle, o.toString())) }

    fun cmd(name: String, vararg kv: Pair<String, Any?>): String? =
        command(JSONObject().apply { put("cmd", name); kv.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) } })

    /** The same with the answer read. */
    fun ask(name: String, vararg kv: Pair<String, Any?>): JSONObject? = cmd(name, *kv)?.let { runCatching { JSONObject(it) }.getOrNull() }

    /** Saves chart.json and refreshes what the settings sheet and the indicator chips show. */
    fun afterSettingsChange() {
        // Written over the old file: keys another device synced (the Mac's settings.json) are kept.
        cmd("settings")?.let { v ->
            val old = readUser(settingsFile) ?: ""
            val value = JSONObject(v).put("zoom", zoom)
            call(JSONObject().put("fn", "syncOverlay").put("file", old).put("value", value))?.let { writeUser(settingsFile, JSONObject(it).optString("text", v)) }
        }
        // chart.json is the active chart: the others, and what this one looks like among them, are the grid's.
        if (cells.size > 1) saveGrid()
        cmd("studies")?.let { studyInfo = org.json.JSONArray(it) }
        averages++
        cmd("builtins")?.let { builtins = org.json.JSONArray(it) }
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
                    m.loadPrefs(extra("prefs"), extra("popup")); m.initPortfolios(); m.loadCryptoFeeds(ctx.cacheDir); userFileSaved = m::noteEdit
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
        // Debug hook: compare=QQQ,AAPL/MSFT adds compares (CI screenshots); the first load fetches them.
        extra("compare")?.split(",")?.forEach { model.cmd("addCompare", "symbol" to it) }
        // The window saved last time first, then its active chart (the core's default at a first launch); the debug extras win.
        model.startWindow()
        model.load(extra("symbol"), extra("interval"), demo)
        // Debug hook: draw_demo places one of each favorite drawing tool (CI screenshots).
        if (extra("draw_demo") != null) { Ci.delay(600); model.cmd("demoDrawings"); model.afterSettingsChange() }
        if (model.error != null && extra("demo_fallback") != null) model.load(null, null, true)
        // Debug hook: ext_line=1 gives the chart an after-hours quote (the extended-hours price line, CI screenshots).
        if (extra("ext_line") != null) { model.cmd("demoExtended"); model.afterSettingsChange() }
        extra("grid")?.let { model.demoGrid(it, extra("grid_sizes")) }
        // Debug hook: scale=invert,log,percent,noauto,stretch (the price axis dragged 120 points), after the load.
        extra("scale")?.let { model.applyScaleHook(it, demo, this) }
        // Debug hooks: pan=<points> scrolls the chart as a finger dragging that far (positive shows older bars);
        // cell_tf=<k>:<interval> makes grid chart k live and gives it that timeframe (its own in a grid).
        extra("pan")?.toDoubleOrNull()?.let { dx -> Ci.delay(800); model.afterPointer(model.ask("wheel", "dx" to dx, "precise" to true)) }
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
                y = generateSequence(f[3] - 40.0) { it - 5.0 }.takeWhile { it > 0 }.firstOrNull { yy -> model.dragAxis(x, yy, 0.0) == "paneAxis" }
                if (y != null) break
            }
            val yy = y ?: return@let
            val r = model.dragAxis(x, yy, dy)
            android.util.Log.i("Chartizer", "pane_drag at $x,$yy: $r")
            model.afterSettingsChange()
        }
        // The chart has its data and the start's debug hooks have acted (Ci.kt).
        Ci.loaded = true
    }
    // Debug extra ci_ready=<tag>: "ready <tag>" in the log once settled (CI screenshots wait for it).
    extra("ci_ready")?.let { tag -> LaunchedEffect(tag) { Ci.announceWhenSettled(tag) } }
    // Live quotes and tick flashes (Stream.kt).
    // Debug hook: flash=SYMBOL keeps that watchlist row's flash lit.
    StreamEffect(model, demo, extra("flash"), extra("ext_demo"))
    // Settings sync through a picked folder (Sync.kt). Debug hook: sync_demo=1.
    SyncEffect(model, extra("sync_demo") != null)
    // Broker market-data sources (Sources.kt): stored credentials into the core. Debug hooks: popup=data-sources, popup=cache (its end).
    // Debug hook: fake_ended=<broker id> (with demo) shows the Reconnect bar for a dummy ended sign-in.
    DataSourcesEffect(model, demo, extra("popup"), extra("fake_ended"))
    val window = androidx.compose.ui.platform.LocalConfiguration.current
    val screen = remember(window.screenWidthDp, window.screenHeightDp) {
        callJson(JSONObject().put("fn", "screenLayout").put("width", window.screenWidthDp).put("height", window.screenHeightDp)) ?: JSONObject()
    }
    val beside = screen.optBoolean("beside")
    model.beside = beside
    // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
    LaunchedEffect(beside) { if (beside && tab == 0) tab = 1 }
    // The chart screen opens the portfolios.
    LaunchedEffect(model.portfoliosRequested) { if (model.portfoliosRequested != null) tab = 1 }
    val notices = remember { SnackbarHostState() }
    LaunchedEffect(model.notice) { model.notice?.let { notices.showSnackbar(it); model.notice = null } }
    Scaffold(
        snackbarHost = { SnackbarHost(notices) },
        bottomBar = {
            NavigationBar {
                // Beside the chart, the Watchlist button shows and hides it.
                NavigationBarItem(selected = if (beside) tab == 1 && model.listShown else tab == 0, onClick = {
                    zoneAsked = false
                    if (!beside) tab = 0
                    else { model.editWindow(JSONObject().put("op", "watchlist").put("shown", tab != 1 || !model.listShown), note = false); tab = 1 }
                }, icon = { Icon(Icons.AutoMirrored.Filled.List, null) }, label = { Text(w("watchlist")) })
                NavigationBarItem(selected = tab == 1, onClick = { zoneAsked = false; tab = 1 }, icon = { Icon(Icons.Filled.CandlestickChart, null) }, label = { Text(w("chart")) })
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
    // What the search shows (Search.kt): the keyboard's search key opens the core's choice of it.
    var found by remember { mutableStateOf(JSONObject()) }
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
            if (first != null && !model.loading) break
        }
        val id = first ?: return@LaunchedEffect
        model.rebaseEdits()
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
    LaunchedEffect(Unit) { if (popup == "draw-tools") model.setMagnet(true) }
    var settingsPage by remember { mutableIntStateOf(when (popup) { "studies" -> 0; "averages" -> 1; else -> -1 }) }
    var settingsOnly by remember { mutableStateOf<String?>(null) }
    /** One row's own settings, by its key ("st:<id>", "ma"). */
    fun openSettings(key: String) { settingsOnly = key; settingsPage = if (key == "ma") 1 else 0 }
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
    var layoutAsk by remember { mutableStateOf<JSONObject?>(null) }
    var moreMenu by remember { mutableStateOf(popup == "layouts" || popup == "charts") }
    var financials by remember { mutableStateOf(popup?.startsWith("financials") == true) }
    var curve by remember { mutableStateOf(popup == "curve") }
    var portfolios by remember { mutableStateOf(popup == "portfolios" || popup == "portfolio-edit") }
    var newPortfolio by remember { mutableStateOf(false) }
    // The watchlist's "Edit Portfolio…" and New Portfolio open the chart with the portfolios sheet.
    LaunchedEffect(model.portfoliosRequested) {
        val asked = model.portfoliosRequested ?: return@LaunchedEffect
        newPortfolio = asked == "new"
        portfolios = true
        model.portfoliosRequested = null
    }
    var screener by remember { mutableStateOf(popup == "screener") }
    var options by remember { mutableStateOf(popup?.startsWith("options") == true) }
    val accent = MaterialTheme.colorScheme.primary
    val density = LocalDensity.current.density
    val searchFocus = remember { androidx.compose.ui.focus.FocusRequester() }
    LaunchedEffect(searching) { if (searching) runCatching { searchFocus.requestFocus() } }
    androidx.activity.compose.BackHandler(searching) { endSearch() }
    val type = remember(model.version) { model.ask("chartType") }
    // Drawn as a line whatever the type picked: the symbol only has closes.
    val lineNote = type?.takeUnless { it.isNull("note") }?.optString("note")
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            windowInsets = WindowInsets(0, 0, 0, 0),
            title = {
                if (!searching) ChartHeader(model) { searching = true }
                else OutlinedTextField(
                    value = query, onValueChange = { query = it.uppercase() }, singleLine = true,
                    placeholder = { Text(w("searchPrompt"), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    leadingIcon = { Icon(Icons.Filled.Search, null) },
                    trailingIcon = { IconButton(onClick = { endSearch() }) { Icon(Icons.Filled.Close, w("close")) } },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { model.searchChoice(query, found)?.let { s -> endSearch(); scope.launch { model.load(s, null, demo) } } }),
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
                val contracts = remember(chartSym) { model.listMenu("contract", JSONObject().put("symbol", chartSym)) }
                if (contracts.length() > 0) {
                    Box {
                        IconButton(onClick = { contractMenu = true }) { Icon(Icons.Filled.UnfoldMore, w("switchContract")) }
                        DropdownMenu(expanded = contractMenu, onDismissRequest = { contractMenu = false }) {
                            CoreMenuItems(contracts, close = { contractMenu = false }, run = { id -> scope.launch { model.load(id.removePrefix("contract:"), null, demo) } })
                        }
                    }
                }
                Box {
                    IconButton(onClick = { typeMenu = true }) { Icon(Icons.Filled.CandlestickChart, type?.optString("tip"), Modifier.alpha(if (lineNote != null) 0.45f else 1f)) }
                    DropdownMenu(expanded = typeMenu, onDismissRequest = { typeMenu = false }) {
                        // The core's chart type menu (menus.rs `chart_type_button`): the types, then Style Settings….
                        CoreMenuItems(type?.optJSONArray("items") ?: org.json.JSONArray(), close = { typeMenu = false }, run = { id ->
                            if (id == "style") styleSheet = true
                            else model.runMenu(id)
                        })
                    }
                }
                IconButton(onClick = { studySheet = true }) { Icon(Icons.Filled.Functions, w("indicators")) }
                IconToggleButton(checked = drawing, onCheckedChange = { drawing = it; if (!it) { model.cmd("escape"); model.selectedSeries = null; model.afterSettingsChange() } }) {
                    Icon(Icons.Filled.Draw, w("drawingTools"))
                }
                // The rest in the overflow menu, so the search field keeps its room on a phone.
                Box {
                    IconButton(onClick = { moreMenu = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                    DropdownMenu(expanded = moreMenu || undoHook, onDismissRequest = { moreMenu = false; undoHook = false }) {
                        // The core's phone chart menu (menus.rs `phone_chart`), as on the iPhone: Indicators, the chart
                        // type and Invert are this toolbar's buttons and chips, the crypto source its chip.
                        val panelSym = panelSymbol(model)
                        val phoneItems = remember(moreMenu, undoHook, model.version, model.canUndo, model.canRedo) {
                            val applies = callJson(JSONObject().put("fn", "panelsFor").put("symbol", panelSym)) ?: JSONObject()
                            val view = JSONObject().put("wide", model.beside).put("panels", applies).put("undo", model.canUndo).put("redo", model.canRedo)
                                .put("platform", "android")
                            val items = model.windowCall(JSONObject().put("op", "phoneMenu").put("file", readUser(model.layoutsFile) ?: "").put("view", view)).optJSONArray("result") ?: org.json.JSONArray()
                            // Then the chart's own menu (menus.rs `chart`) at the crosshair: the Mac's right-click, touch-adapted.
                            val chart = model.chartMenu()
                            if (chart.length() > 0) items.put(JSONObject().put("separator", true))
                            for (i in 0 until chart.length()) items.put(chart.get(i))
                            items
                        }
                        CoreMenuItems(phoneItems, close = { moreMenu = false; undoHook = false }, run = { id ->
                            when {
                                id == "undo" || id == "redo" -> scope.launch { model.undoRedo(id, demo) }
                                id == "reload" -> scope.launch { model.reloadAll() }
                                id == "compare" -> compareDialog = true
                                id == "portfolios" -> portfolios = true
                                id == "screener" -> screener = true
                                id == "options" -> options = true
                                id == "curve" -> curve = true
                                id == "financials" -> financials = true
                                id == "arrange" -> arrange = true
                                else -> model.runWindowMenu(id)?.let { layoutAsk = it.optJSONObject("ask") } ?: model.runMenu(id)
                            }
                        }, startIn = popup?.takeIf { it == "layouts" || it == "charts" })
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
        if (lineNote != null) Text(lineNote, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp))
        if (compareDialog) CompareDialog(model, demo) { compareDialog = false }
        eventCard?.let { EventCard(it, remember(it) { Core.take(Core.lib.cz_chart_symbol(model.handle)) ?: "" }, demo) { eventCard = null } }
        val cellSources = rememberCellSources(model)
        // What a screen reader says of the chart: read again after a change, at most once a second.
        var spoken by remember { mutableStateOf("") }
        LaunchedEffect(Unit) {
            snapshotFlow { model.version }.collect {
                spoken = model.ask("spoken")?.optString("text") ?: ""
                delay(1000)
            }
        }
        Box(Modifier.fillMaxSize().padding(horizontal = 8.dp).padding(bottom = 8.dp)) {
            // While a drawing tool is picked every tap is a point of it: none waits to see if a second follows.
            val placing = !model.drawState.isNull("tool")
            Surface(shape = MaterialTheme.shapes.large, tonalElevation = 1.dp, modifier = Modifier.fillMaxSize()) {
                Canvas(
                    Modifier.fillMaxSize()
                        .semantics { contentDescription = spoken }
                        .pointerInput(Unit) { chartGestures(model) }
                        .pointerInput(placing) {
                            val onDoubleTap: (androidx.compose.ui.geometry.Offset) -> Unit = { p ->
                                if (!model.dividerEven(p.x / density, p.y / density)) {
                                    val (_, lx, ly) = model.cellAt(p.x / density, p.y / density)
                                    model.afterPointer(model.ask("doubleClick", "x" to lx, "y" to ly))
                                }
                            }
                            detectTapGestures(
                                onDoubleTap = onDoubleTap.takeUnless { placing },
                                onTap = { p ->
                                    val (_, lx, ly) = model.cellAt(p.x / density, p.y / density)
                                    val r = model.ask("click", "x" to lx, "y" to ly, "touch" to true)
                                    model.edit { Core.lib.cz_chart_hover(it, -1.0, -1.0) }
                                    r?.optJSONObject("event")?.let { eventCard = it }
                                    model.afterPointer(r)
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
                    // Only a change: what sits over the active chart is laid out again then.
                    if (frames.size != model.lastFrames.size || frames.indices.any { !frames[it].contentEquals(model.lastFrames[it]) }) model.lastFrames = frames
                    val nc = drawContext.canvas.nativeCanvas
                    model.locked {
                        model.syncCharts()
                        model.cells.forEachIndexed { i, hd ->
                            val f = frames.getOrNull(i) ?: return@forEachIndexed
                            Core.lib.cz_chart_set_dark(hd, if (model.dark) 1 else 0)
                            if (i == model.active) keepClear(hd, f, listOfNotNull(model.legendBox, model.toolsBox))
                            val json = Core.take(Core.lib.cz_chart_render(hd, f[2].toDouble(), f[3].toDouble())) ?: return@forEachIndexed
                            nc.save()
                            nc.translate(f[0] * density, f[1] * density)
                            nc.clipRect(0f, 0f, f[2] * density, f[3] * density)
                            ChartPainter.paint(nc, json, density)
                            // The active chart has its legend and source label as views (LegendRows, SourceLabel).
                            if (i != model.active) {
                                drawCellLegend(nc, model, hd, f, density)
                                val sym = Core.take(Core.lib.cz_chart_symbol(hd)) ?: ""
                                val bottom = commandOn(hd, JSONObject().put("cmd", "sourceLabelBottom"))?.optDouble("bottom")?.toFloat() ?: 0f
                                cellSources[sym]?.let { drawCellSource(nc, it, f[2], f[3], bottom, density, model.dark) }
                            }
                            nc.restore()
                        }
                    }
                    if (model.cells.size > 1) frames.getOrNull(model.active)?.let { f ->
                        drawRect(accent, androidx.compose.ui.geometry.Offset(f[0] * density + 1, f[1] * density + 1),
                            androidx.compose.ui.geometry.Size(f[2] * density - 2, f[3] * density - 2), style = androidx.compose.ui.graphics.drawscope.Stroke(2 * density))
                    }
                }
            }
            // The data source, bottom left of the price chart: above its indicator panes and time axis and the lowest row
            // of event bubbles (the core's sourceLabelBottom), right of the drawing tools' edge; the time zone in the
            // corner. In a grid they are the active chart's; the others draw their source themselves (drawCellSource).
            val labelBottom = remember(model.version) {
                model.ask("sourceLabelBottom")?.optDouble("bottom") ?: 0.0
            }
            val frame = model.lastFrames.getOrNull(model.active)
            Box(if (frame == null) Modifier.matchParentSize() else Modifier.offset(frame[0].dp, frame[1].dp).size(frame[2].dp, frame[3].dp)) {
                SourceLabel(model, demo, Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 96.dp, bottom = labelBottom.dp), popup == "index-feed", indexFeedHook)
                ZoneCorner(model, Modifier.align(Alignment.BottomEnd), onZone)
            }
            if (model.version >= 0) LegendRows(model, ::openSettings)
            OwnTimeframes(model)
            SelectionBar(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp), ::openSettings)
            if (drawing) {
                DrawingTools(model, Modifier.align(Alignment.CenterStart).padding(start = 6.dp), moreOpen = popup == "draw-tools")
                ToolHint(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp))
            }
            if (query.isNotBlank()) SearchResults(model, query, demo, Modifier.align(Alignment.TopCenter), onView = { found = it }) { sym ->
                endSearch()
                if (sym != null) scope.launch { model.load(sym, null, demo) }
            }
            if (model.loading) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
            // Over drawn bars only: a chart without any says it itself.
            val drawn = remember(model.version, model.active) { model.ask("candleWidth")?.isNull("width") == false }
            model.error?.takeIf { drawn }?.let { e ->
                Snackbar(Modifier.align(Alignment.BottomCenter).padding(12.dp)) { Text(e) }
            }
            FileNotices()
            // "Reconnect <broker>" when a broker has ended a sign-in (Sources.kt; the core decides when and which).
            ReconnectBar(model, Modifier.align(Alignment.TopCenter))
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
    if (portfolios) PortfoliosSheet(model, scope, demo, startEditing = popup == "portfolio-edit", startNew = newPortfolio) { portfolios = false; newPortfolio = false }
    if (curve) CurveSheet(model, demo, extraOverlays) { curve = false }
    if (financials) FinancialsSheet(model, demo, popup?.removePrefix("financials-")?.takeIf { it in listOf("overview", "estimates", "dividends", "statements") }, popup == "financials-annual") { financials = false }
    if (studySheet) {
        ModalBottomSheet(onDismissRequest = { studySheet = false }) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(w("indicators"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                TextButton(onClick = { studySheet = false; settingsPage = 0 }) { Text(w("settings")) }
            }
            IndicatorPicker(model) { id ->
                model.runMenu(id)?.let { studySheet = false; openSettings(it) }
            }
        }
    }
}
