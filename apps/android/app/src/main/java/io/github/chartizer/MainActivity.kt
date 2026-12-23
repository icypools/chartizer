package io.github.chartizer

import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.json.JSONArray
import kotlinx.coroutines.withTimeoutOrNull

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
            val system = isSystemInDarkTheme()
            remember(system) { model.systemDark(system) }
            val dark = model.theme.optBoolean("showsDark")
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
    override fun onStart() { super.onStart(); ChartModel.now?.place("visible" to true) }
    override fun onResume() { super.onResume(); ChartModel.now?.place("front" to true) }
    override fun onPause() { super.onPause(); ChartModel.now?.place("front" to false); core("flush") }
    override fun onStop() { super.onStop(); ChartModel.now?.place("visible" to false) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun App(model: ChartModel, extra: (String) -> String?) {
    var tab by remember { mutableIntStateOf(when (extra("tab")) { "watchlist" -> 0; "settings" -> 2; else -> 1 }) }
    // The chart's zone corner was tapped: Settings opens on its zone picker.
    var zoneAsked by remember { mutableStateOf(false) }
    // Debug extra ci_ready=<tag>: "ready <tag>" in the log once settled (CI screenshots wait for it).
    extra("ci_ready")?.let { tag -> LaunchedEffect(tag) { Ci.announceWhenSettled(tag) } }
    // Debug hooks: popup=data-sources, popup=cache (its end).
    DataSourcesEffect(model, extra("popup"))
    val window = androidx.compose.ui.platform.LocalConfiguration.current
    val screen = remember(window.screenWidthDp, window.screenHeightDp) {
        model.here("screenLayout", "width" to window.screenWidthDp, "height" to window.screenHeightDp)
    }
    val beside = screen.optBoolean("beside")
    model.beside = beside
    // Opened or closed, a foldable stays on the chart: the watchlist joins it or leaves it.
    LaunchedEffect(beside) { if (beside && tab == 0) tab = 1 }
    val listOn = if (beside) tab == 1 && model.listShown else tab == 0
    LaunchedEffect(listOn) { model.place("rows" to listOn) }
    // Debug hooks: popup=<a page over the chart>.
    remember { extra("popup")?.let { sheetOf(it) }?.let { model.sheet = it } }
    // A page asked for elsewhere (the watchlist's "Edit Portfolio…") shows over the chart.
    LaunchedEffect(model.sheet) { if (model.sheet != null) tab = 1 }
    val notices = remember { SnackbarHostState() }
    // For as long as the core says, with Undo after an agent's change.
    LaunchedEffect(model.notice) {
        val n = model.notice ?: return@LaunchedEffect
        val tapped = if (!n.has("seconds")) notices.showSnackbar(n.text("text"))
            else withTimeoutOrNull(n.optLong("seconds") * 1000) { notices.showSnackbar(n.text("text"), w("undo").takeIf { n.optBoolean("undo") }, duration = SnackbarDuration.Indefinite) }
        model.notice = null
        if (tapped == SnackbarResult.ActionPerformed) model.run("undo")
    }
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
        val watchlist = @Composable { WatchlistScreen(model, extra("popup")) { tab = 1 } }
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
        // The name one asks for, and the flag colors a row's menu opens.
        model.nameAsk?.let { (q, named) -> NameDialog(q, { model.nameAsk = null }, named) }
        if (model.flagColorsShown) FlagColorsDialog(model) { model.flagColorsShown = false }
    }
}

/** The page a popup=<…> extra opens, by the core's name for it (ChartModel.sheet). */
private fun sheetOf(popup: String): String? = when (popup) {
    "averages" -> "ma"
    "portfolios", "portfolio-edit" -> "portfolio"
    "indicators", "style", "arrange", "studies", "timeframes", "compare", "curve", "screener" -> popup
    else -> listOf("financials", "options").firstOrNull { popup.startsWith(it) }
}

/** The page over the chart (ChartModel.sheet). Debug hooks: popup=options:<preset name>, then separated by "|": save=<name>
 *  (saves it and opens Saved), zoom=<factor> (the payoff zoomed around the spot), presets=1 (the Strategies menu open);
 *  popup=options-columns opens the Columns choice; `screener` opens that one of its screens. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChartSheet(model: ChartModel, popup: String?, screener: String?) {
    val close = { model.sheet = null }
    when (val sheet = model.sheet) {
        null -> {}
        "indicators" -> ModalBottomSheet(onDismissRequest = close) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(w("indicators"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                TextButton(onClick = { model.sheet = "studies" }) { Text(w("settings")) }
            }
            IndicatorPicker(model)
        }
        "studies" -> ChartSettingsSheet(model, null, close)
        "style" -> ChartStyleSheet(model, close)
        "arrange" -> ArrangeAllSheet(model, close)
        "timeframes" -> TimeframeSheet(model, onPick = { iv -> close(); model.timeframe(iv) }, onDismiss = close)
        "compare" -> CompareDialog(model, close)
        "screener" -> ScreenerSheet(model, screener, close)
        "portfolio" -> PortfoliosSheet(model, popup == "portfolio-edit", close)
        "curve" -> CurveSheet(model, close)
        "financials" -> FinancialsSheet(model, close)
        "options" -> {
            val parts = popup?.takeIf { it.startsWith("options:") }?.substringAfter(":")?.split("|")
            val hooks = parts?.drop(1)?.associate { it.substringBefore("=") to it.substringAfter("=") } ?: emptyMap()
            OptionsSheet(model, parts?.firstOrNull()?.ifEmpty { null }, popup == "options-columns", hooks["save"], hooks["zoom"]?.toDoubleOrNull(), hooks["presets"] != null, close)
        }
        // A legend line's own settings ("ma", "st:<id>").
        else -> ChartSettingsSheet(model, sheet, close)
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChartScreen(model: ChartModel, popup: String? = null, drawDemo: Boolean = false, searchDemo: String? = null, eventsHook: String? = null, indexFeedHook: String? = null, selectHook: String? = null, screenerHook: String? = null, onZone: () -> Unit = {}) {
    val search = rememberSearch(model, typed = searchDemo ?: "")
    // The header shows the chart's symbol and price (ChartHeader.kt); a tap on it turns it into the search field.
    var searching by remember { mutableStateOf(searchDemo != null) }
    fun endSearch() { search.text = ""; searching = false }
    var typeMenu by remember { mutableStateOf(popup == "type-menu") }
    var contractMenu by remember { mutableStateOf(popup == "contracts") }
    // Debug hook: popup=undo removes the first indicator (a change of yours), then opens the menu with Undo / Redo;
    // popup=undone also undoes it.
    var undoHook by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (popup != "undo" && popup != "undone") return@LaunchedEffect
        model.loaded()
        val id = model.studies.firstOrNull()?.text("id") ?: return@LaunchedEffect
        Ci.delay(1500) // past the second in which edits are one step: adding the launch's indicators is a step of its own
        model.run("remove:st:$id")
        Ci.delay(1200)
        if (popup == "undone") model.run("undo")
        Ci.delay(300) // (what can be undone now is told a moment later)
        android.util.Log.i("Chartizer", "undo hook: removed $id, can undo ${model.canUndo}, can redo ${model.canRedo}")
        undoHook = true
    }
    // Debug hook: select_series=<key | pane> selects it (pane: the first pane's indicator).
    LaunchedEffect(selectHook, model.version) {
        if (selectHook == null || model.selectedSeries != null || model.loading) return@LaunchedEffect
        Ci.delay(600)
        val key = if (selectHook == "pane") model.studies.firstOrNull { !it.optBoolean("overlay") }?.let { "st:" + it.text("id") } else selectHook
        if (key != null) model.edit("selectSeries", "key" to key)
    }
    // Debug hook: popup=draw-tools opens the drawing tools with magnet on and the more-tools menu open.
    var drawing by remember { mutableStateOf(drawDemo || popup == "draw-tools") }
    LaunchedEffect(Unit) { if (popup == "draw-tools") model.edit("magnet", "on" to true) }
    // Debug hooks: the events extra: generated events; events=card the latest earnings bubble tapped.
    val density = LocalDensity.current.density
    val drawn = model.version > 0 && !model.loading
    LaunchedEffect(drawn) {
        if (!drawn || eventsHook == null) return@LaunchedEffect
        Ci.delay(500)
        model.edit("demoEvents")
        // events=card-dividend: the latest dividend's card.
        if (eventsHook.startsWith("card")) {
            val spot = model.ask("eventSpots", "last" to if (eventsHook == "card-dividend") "dividend" else "earnings") ?: return@LaunchedEffect
            model.pointer("tap", Offset(spot.optDouble("x").toFloat(), spot.optDouble("y").toFloat()) * density, density, "cell" to model.active)
        }
    }
    // Debug hook: popup=layouts opens the menu at Layouts.
    var moreMenu by remember { mutableStateOf(popup == "layouts" || popup == "charts") }
    val accent = MaterialTheme.colorScheme.primary
    val haptic = LocalHapticFeedback.current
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
                    value = search.text, onValueChange = { search.text = it }, singleLine = true,
                    placeholder = { Text(w("searchPrompt"), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    leadingIcon = { Icon(Icons.Filled.Search, null) },
                    trailingIcon = { IconButton(onClick = { endSearch() }) { Icon(Icons.Filled.Close, w("close")) } },
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { search.choice?.let { if (model.runList("open", "symbol" to it)) endSearch() } }),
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
                        CoreMenuItems(type?.optJSONArray("items") ?: org.json.JSONArray(), close = { typeMenu = false }, run = { model.run(it) })
                    }
                }
                IconButton(onClick = { model.sheet = "indicators" }) { Icon(Icons.Filled.Functions, w("indicators")) }
                IconToggleButton(checked = drawing, onCheckedChange = { drawing = it; if (!it) model.run("stopDrawing") }) {
                    Icon(Icons.Filled.Draw, w("drawingTools"))
                }
                // The rest in the overflow menu, so the search field keeps its room on a phone.
                Box {
                    IconButton(onClick = { moreMenu = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                    DropdownMenu(expanded = moreMenu || undoHook, onDismissRequest = { moreMenu = false; undoHook = false }) {
                        // The core's menu of this screen (windows/menu.rs "phone"), as on the iPhone.
                        val items = remember(model.version, model.canUndo, model.canRedo) { model.menu("phone") }
                        CoreMenuItems(items, close = { moreMenu = false; undoHook = false }, run = { model.run(it) }, startIn = popup?.takeIf { it == "layouts" || it == "charts" })
                    }
                }
                }
            },
        )
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            // The starred timeframes, then the picker with every timeframe (Timeframes.kt).
            TimeframeChips(model, onPick = model::timeframe, onMore = { model.sheet = "timeframes" })
            VerticalDivider(Modifier.height(24.dp).padding(horizontal = 2.dp))
            // % log invert ETH auto (ScaleControls).
            ScaleChips(model)
        }
        if (lineNote != null) Text(lineNote, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 12.dp))
        EventCard(model)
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
                        .pointerInput(placing) { chartTaps(model, placing) { haptic.performHapticFeedback(HapticFeedbackType.LongPress) } }
                ) {
                    if (model.version < 0) return@Canvas // redraw when the chart changes
                    drawCharts(model, accent)
                }
            }
            // The data source, bottom left of the price chart: above its indicator panes and time axis and the lowest row
            // of event bubbles (the core's sourceLabelBottom), right of the drawing tools' edge; the time zone in the
            // corner. In a grid they are the active chart's; the others draw their source themselves (drawCellSource).
            val labelBottom = remember(model.version) { model.ask("parts")?.optDouble("sourceLabelBottom") ?: 0.0 }
            val frame = model.frames.getOrNull(model.active)
            Box(if (frame == null) Modifier.matchParentSize() else Modifier.offset(frame[0].dp, frame[1].dp).size(frame[2].dp, frame[3].dp)) {
                SourceLabel(model, Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 96.dp, bottom = labelBottom.dp), popup == "index-feed", indexFeedHook)
                ZoneCorner(model, Modifier.align(Alignment.BottomEnd), onZone)
            }
            if (model.version >= 0) LegendRows(model)
            OwnTimeframes(model)
            SelectionBar(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp))
            if (drawing) {
                DrawingTools(model, Modifier.align(Alignment.CenterStart).padding(start = 6.dp), moreOpen = popup == "draw-tools")
                ToolHint(model, Modifier.align(Alignment.BottomCenter).padding(bottom = 64.dp))
            }
            if (search.text.isNotBlank()) SearchResults(model, search, Modifier.align(Alignment.TopCenter), ::endSearch)
            if (model.loading) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
            model.failed.ifEmpty { null }?.let { Snackbar(Modifier.align(Alignment.BottomCenter).padding(12.dp)) { Text(it) } }
            FileNotices(model)
            // "Reconnect <broker>" when a broker has ended a sign-in (Sources.kt; the core decides when and which).
            ReconnectBar(model, Modifier.align(Alignment.TopCenter))
        }
    }
    ChartSheet(model, popup, screenerHook)
}
