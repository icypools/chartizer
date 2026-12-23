package io.github.chartizer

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
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material3.*
import androidx.compose.ui.focus.focusRequester
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.Modifier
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
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val extra = { k: String -> intent.getStringExtra(k)?.takeIf { it.isNotEmpty() } }
        // Debug hook: panel_search=1 opens a panel's symbol switcher (the others: Hooks.kt).
        panelSearchAtStart = extra("panel_search") != null
        val model = ChartModel.of(this, extra)
        setContent {
            val ctx = LocalContext.current
            model.systemDark = isSystemInDarkTheme()
            val dark = model.dark
            val scheme = when {
                Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(ctx) else dynamicLightColorScheme(ctx)
                dark -> darkColorScheme()
                else -> lightColorScheme()
            }
            MaterialTheme(colorScheme = scheme) {
                LaunchedEffect(dark) { android.util.Log.i("Chartizer", "dark mode: $dark") }
                App(model, extra)
            }
        }
    }

    // The core polls fast while the app is in front, slowly behind.
    override fun onResume() { super.onResume(); ChartModel.now?.place("front" to true, "visible" to true) }
    override fun onPause() { super.onPause(); ChartModel.now?.place("front" to false, "visible" to false); core("flush") }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun App(model: ChartModel, extra: (String) -> String?) {
    var tab by remember { mutableIntStateOf(when (extra("tab")) { "watchlist" -> 0; "settings" -> 2; else -> 1 }) }
    // The chart's zone corner was tapped: Settings opens on its zone picker.
    var zoneAsked by remember { mutableStateOf(false) }
    // Debug extra ci_ready=<tag>: "ready <tag>" in the log once settled (CI screenshots wait for it).
    extra("ci_ready")?.let { tag -> LaunchedEffect(tag) { Ci.announceWhenSettled(tag) } }
    // Debug hooks: popup=data-sources, popup=cache (its end); fake_ended=<broker id> (with demo) shows the Reconnect bar.
    DataSourcesEffect(model, extra("popup"), extra("demo") != null, extra("fake_ended"))
    val window = androidx.compose.ui.platform.LocalConfiguration.current
    val screen = remember(window.screenWidthDp, window.screenHeightDp) {
        core("screenLayout", "width" to window.screenWidthDp, "height" to window.screenHeightDp)
    }
    val beside = screen.optBoolean("beside")
    model.beside = beside
    // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
    LaunchedEffect(beside) { if (beside && tab == 0) tab = 1 }
    val listOn = if (beside) tab == 1 && model.listShown else tab == 0
    LaunchedEffect(listOn) { model.place("rows" to listOn) }
    // The chart screen opens the portfolios.
    LaunchedEffect(model.portfoliosAsked) { if (model.portfoliosAsked != null) tab = 1 }
    val notices = remember { SnackbarHostState() }
    LaunchedEffect(model.notice) { model.notice?.let { notices.showSnackbar(it); model.notice = null } }
    Scaffold(
        snackbarHost = { SnackbarHost(notices) },
        bottomBar = {
            NavigationBar {
                // Beside the chart, the Watchlist button shows and hides it.
                NavigationBarItem(selected = listOn, onClick = {
                    zoneAsked = false
                    if (!beside) tab = 0
                    else { model.does("watchlist", "shown" to !listOn); tab = 1 }
                }, icon = { Icon(Icons.AutoMirrored.Filled.List, null) }, label = { Text(w("watchlist")) })
                NavigationBarItem(selected = tab == 1, onClick = { zoneAsked = false; tab = 1 }, icon = { Icon(Icons.Filled.CandlestickChart, null) }, label = { Text(w("chart")) })
                NavigationBarItem(selected = tab == 2, onClick = { zoneAsked = false; tab = 2 }, icon = { Icon(Icons.Filled.Settings, null) }, label = { Text(w("settings")) })
            }
        },
    ) { pad ->
        val watchlist = @Composable { WatchlistScreen(model, extra("popup")) { sym -> tab = 1; model.open(sym) } }
        Row(Modifier.padding(pad).fillMaxSize()) {
          Box(Modifier.weight(1f)) {
            if (tab == 0) watchlist()
            else if (tab == 2) SettingsScreen(model, extra("popup") == "zones" || zoneAsked, extra("popup") == "theme-edit", extra("popup") == "sync")
            else ChartScreen(model, extra("popup"), extra("draw_demo") != null, extra("search"), extra("events"), extra("index_feed"), extra("select_series"), extra("screener"),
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
fun ChartScreen(model: ChartModel, popup: String? = null, drawDemo: Boolean = false, searchDemo: String? = null, eventsHook: String? = null, indexFeedHook: String? = null, selectHook: String? = null, screenerHook: String? = null, onZone: () -> Unit = {}) {
    var query by remember { mutableStateOf(searchDemo ?: "") }
    // The header shows the chart's symbol and price (ChartHeader.kt); a tap on it turns it into the search field.
    var searching by remember { mutableStateOf(searchDemo != null) }
    fun endSearch() { query = ""; searching = false }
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
        model.loaded()
        val id = model.studies.firstOrNull()?.text("id") ?: return@LaunchedEffect
        Ci.delay(1500) // past the second in which edits are one step: adding the launch's indicators is a step of its own
        model.edit("removeStudy", "id" to id)
        Ci.delay(1200)
        if (popup == "undone") model.undo()
        Ci.delay(300) // (what can be undone now is told a moment later)
        android.util.Log.i("Chartizer", "undo hook: removed $id, can undo ${model.canUndo}, can redo ${model.canRedo}")
        undoHook = true
    }
    LaunchedEffect(selectHook, model.version) {
        if (selectHook == null || model.selectedSeries != null || model.loading) return@LaunchedEffect
        Ci.delay(600)
        val key = if (selectHook == "pane") model.studies.firstOrNull { !it.optBoolean("overlay") }?.let { "st:" + it.text("id") } else selectHook
        if (key != null) model.edit("selectSeries", "key" to key)
    }
    // Debug hook: popup=draw-tools opens the drawing tools with magnet on and the more-tools menu open.
    var drawing by remember { mutableStateOf(drawDemo || popup == "draw-tools") }
    LaunchedEffect(Unit) { if (popup == "draw-tools") model.edit("magnet", "on" to true) }
    var settingsPage by remember { mutableIntStateOf(when (popup) { "studies" -> 0; "averages" -> 1; else -> -1 }) }
    var settingsOnly by remember { mutableStateOf<String?>(null) }
    /** One row's own settings, by its key ("st:<id>", "ma"). */
    fun openSettings(key: String) { settingsOnly = key; settingsPage = if (key == "ma") 1 else 0 }
    // Debug hook: popup=timeframes opens the timeframe picker.
    var tfPicker by remember { mutableStateOf(popup == "timeframes") }
    var compareDialog by remember { mutableStateOf(popup == "compare") }
    var eventCard by remember { mutableStateOf<JSONObject?>(null) }
    // Debug hooks: the events extra: generated events; events=card the latest earnings card.
    val drawn = model.version > 0 && !model.loading
    LaunchedEffect(drawn) {
        if (!drawn || eventsHook == null) return@LaunchedEffect
        Ci.delay(500)
        model.edit("demoEvents")
        // events=card-dividend: the latest dividend's card.
        if (eventsHook.startsWith("card")) {
            eventCard = model.ask("eventSpots", "last" to if (eventsHook == "card-dividend") "dividend" else "earnings")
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
    LaunchedEffect(model.portfoliosAsked) {
        newPortfolio = model.portfoliosAsked ?: return@LaunchedEffect
        portfolios = true
        model.portfoliosAsked = null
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
                    value = query, onValueChange = { query = it }, singleLine = true,
                    placeholder = { Text(w("searchPrompt"), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    leadingIcon = { Icon(Icons.Filled.Search, null) },
                    trailingIcon = { IconButton(onClick = { endSearch() }) { Icon(Icons.Filled.Close, w("close")) } },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { model.searchChoice(query)?.let { s -> endSearch(); model.open(s) } }),
                    shape = MaterialTheme.shapes.extraLarge,
                    modifier = Modifier.fillMaxWidth().padding(end = 8.dp).focusRequester(searchFocus),
                    // The bar's title style is too tall for the field.
                    textStyle = MaterialTheme.typography.bodyLarge,
                )
            },
            actions = {
                if (!searching) {
                // A future: its other contracts (front, next, third month and the dated ones).
                val contracts = remember(model.symbol) { model.listMenu("contract", "symbol" to model.symbol) }
                if (contracts.length() > 0) {
                    Box {
                        IconButton(onClick = { contractMenu = true }) { Icon(Icons.Filled.UnfoldMore, w("switchContract")) }
                        DropdownMenu(expanded = contractMenu, onDismissRequest = { contractMenu = false }) {
                            CoreMenuItems(contracts, close = { contractMenu = false }, run = model::open)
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
                IconToggleButton(checked = drawing, onCheckedChange = { drawing = it; if (!it) model.edit("escape") }) {
                    Icon(Icons.Filled.Draw, w("drawingTools"))
                }
                // The rest in the overflow menu, so the search field keeps its room on a phone.
                Box {
                    IconButton(onClick = { moreMenu = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                    DropdownMenu(expanded = moreMenu || undoHook, onDismissRequest = { moreMenu = false; undoHook = false }) {
                        // The core's phone chart menu (menus.rs `phone_chart`), as on the iPhone: Indicators, the chart
                        // type and Invert are this toolbar's buttons and chips, the crypto source its chip.
                        val phoneItems = remember(moreMenu, undoHook, model.version, model.canUndo, model.canRedo) {
                            val view = JSONObject().put("wide", model.beside).put("panels", core("panelsFor", "symbol" to model.symbol)).put("undo", model.canUndo).put("redo", model.canRedo)
                                .put("platform", "android")
                            val items = model.reads("phoneMenu", "view" to view).optJSONArray("result") ?: org.json.JSONArray()
                            // Then the chart's own menu (menus.rs `chart`) at the crosshair: the Mac's right-click, touch-adapted.
                            val chart = model.chartMenu()
                            if (chart.length() > 0) items.put(JSONObject().put("separator", true))
                            for (i in 0 until chart.length()) items.put(chart.get(i))
                            items
                        }
                        CoreMenuItems(phoneItems, close = { moreMenu = false; undoHook = false }, run = { id ->
                            when {
                                id == "undo" || id == "redo" -> model.undo(id == "redo")
                                id == "reload" -> model.does("reload")
                                id == "compare" -> compareDialog = true
                                id == "portfolios" -> portfolios = true
                                id == "screener" -> screener = true
                                id == "options" -> options = true
                                id == "curve" -> curve = true
                                id == "financials" -> financials = true
                                id == "arrange" -> arrange = true
                                // The window's (layouts, the grid), else the chart's.
                                else -> model.does("menu", "id" to id).let { r -> if (r.has("error")) model.runMenu(id) else layoutAsk = r.optJSONObject("ask") }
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
            TimeframeChips(model, onPick = model::timeframe, onMore = { tfPicker = true })
            VerticalDivider(Modifier.height(24.dp).padding(horizontal = 2.dp))
            // % log invert ETH auto (ScaleControls).
            ScaleChips(model)
        }
        if (lineNote != null) Text(lineNote, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp))
        if (compareDialog) CompareDialog(model) { compareDialog = false }
        eventCard?.let { EventCard(model, it) { eventCard = null } }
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
                                if (!model.dividerEven(p.x, p.y, size, density)) {
                                    val (_, lx, ly) = model.cellAt(p.x / density, p.y / density)
                                    model.edit("doubleClick", "x" to lx, "y" to ly)
                                }
                            }
                            detectTapGestures(
                                onDoubleTap = onDoubleTap.takeUnless { placing },
                                onTap = { p ->
                                    val (_, lx, ly) = model.cellAt(p.x / density, p.y / density)
                                    val r = model.ask("click", "x" to lx, "y" to ly, "touch" to true)
                                    model.hover(model.chart, -1.0, -1.0)
                                    r?.optJSONObject("event")?.let { eventCard = it }
                                    model.refresh()
                                },
                                onLongPress = { p -> val (_, lx, ly) = model.cellAt(p.x / density, p.y / density); model.hover(model.chart, lx, ly) },
                            )
                        }
                        .pointerInput(Unit) {
                            detectDragGesturesAfterLongPress { change, _ ->
                                val (_, lx, ly) = model.cellAt(change.position.x / density, change.position.y / density)
                                model.hover(model.chart, lx, ly)
                            }
                        }
                ) {
                    if (model.version < 0) return@Canvas // redraw when the chart changes
                    drawCharts(model, accent)
                }
            }
            // The data source, bottom left of the price chart: above its indicator panes and time axis and the lowest row
            // of event bubbles (the core's sourceLabelBottom), right of the drawing tools' edge; the time zone in the
            // corner. In a grid they are the active chart's; the others draw their source themselves (drawCellSource).
            val labelBottom = remember(model.version) {
                model.ask("sourceLabelBottom")?.optDouble("bottom") ?: 0.0
            }
            val frame = model.frames.getOrNull(model.active)
            Box(if (frame == null) Modifier.matchParentSize() else Modifier.offset(frame[0].dp, frame[1].dp).size(frame[2].dp, frame[3].dp)) {
                SourceLabel(model, Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 96.dp, bottom = labelBottom.dp), popup == "index-feed", indexFeedHook)
                ZoneCorner(model, Modifier.align(Alignment.BottomEnd), onZone)
            }
            if (model.version >= 0) LegendRows(model, ::openSettings)
            OwnTimeframes(model)
            SelectionBar(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp), ::openSettings)
            if (drawing) {
                DrawingTools(model, Modifier.align(Alignment.CenterStart).padding(start = 6.dp), moreOpen = popup == "draw-tools")
                ToolHint(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp))
            }
            if (query.isNotBlank()) SearchResults(model, query, Modifier.align(Alignment.TopCenter)) { sym ->
                endSearch()
                sym?.let(model::open)
            }
            if (model.loading) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
            model.failed.ifEmpty { null }?.let { Snackbar(Modifier.align(Alignment.BottomCenter).padding(12.dp)) { Text(it) } }
            FileNotices(model)
            // "Reconnect <broker>" when a broker has ended a sign-in (Sources.kt; the core decides when and which).
            ReconnectBar(model, Modifier.align(Alignment.TopCenter))
        }
    }
    if (arrange) ArrangeAllSheet(model) { arrange = false }
    if (styleSheet) ChartStyleSheet(model) { styleSheet = false }
    if (settingsPage >= 0) ChartSettingsSheet(model, settingsPage, settingsOnly) { settingsPage = -1; settingsOnly = null }
    if (tfPicker) TimeframeSheet(model, onPick = { iv -> tfPicker = false; model.timeframe(iv) }) { tfPicker = false }
    // Debug hook: popup=financials, financials-overview | -estimates | -dividends | -statements, financials-annual.
    // Debug hook: popup=options, or options:<preset name>.
    // Hooks after the preset, separated by "|": save=<name> (saves it and opens Saved), zoom=<factor> (the payoff
    // zoomed around the spot), presets=1 (the Strategies menu open); popup=options-columns opens the Columns choice.
    if (options) {
        val parts = popup?.takeIf { it.startsWith("options:") }?.substringAfter(":")?.split("|")
        val hooks = parts?.drop(1)?.associate { it.substringBefore("=") to it.substringAfter("=") } ?: emptyMap()
        OptionsSheet(model, parts?.firstOrNull()?.ifEmpty { null }, popup == "options-columns", hooks["save"], hooks["zoom"]?.toDoubleOrNull(), hooks["presets"] != null) { options = false }
    }
    if (screener) ScreenerSheet(model, open = screenerHook) { screener = false }
    if (portfolios) PortfoliosSheet(model, startEditing = popup == "portfolio-edit", startNew = newPortfolio) { portfolios = false; newPortfolio = false }
    if (curve) CurveSheet(model) { curve = false }
    if (financials) FinancialsSheet(model, popup?.removePrefix("financials-")?.takeIf { it in listOf("overview", "estimates", "dividends", "statements") }, popup == "financials-annual") { financials = false }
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
