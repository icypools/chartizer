package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Remove
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.material.icons.filled.TableChart
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

// The Options sheet (OptionsView on the phone): Chain (calls | strike | puts with the phone's columns; tap a bid to
// sell, an ask to buy) and Strategy (presets, legs, the payoff chart with days and IV sliders, stats). Its state, its
// words and every step are the core's (options_desk.rs): the sheet sends what was done and draws the answer.

/** A phone's words and columns; a window with room (a tablet, a foldable open) has the desktops'. */
private var phone by mutableStateOf(true)

/** The sheet's words and its Strategies menu. */
private val optionWords by derivedStateOf { callJson(JSONObject().put("fn", "optionsWords").put("phone", phone)) ?: JSONObject() }
private fun ow(k: String) = optionWords.optJSONObject("words")?.optString(k) ?: k

private typealias Act = (op: String, args: JSONObject) -> Unit

private val none get() = JSONObject()

/** The sheet's desk in the core: its last answer, and the steps on it. */
private class OptionsDesk(val model: ChartModel, val demo: Boolean, val scope: CoroutineScope) {
    var page by mutableStateOf(JSONObject())
        private set
    /** The table as last sent (an answer leaves it out while it is the same). */
    var chain by mutableStateOf<JSONObject?>(null)
        private set
    private var loading = false
    /** Why the last step wasn't done (a strategy that couldn't be saved). */
    var failed by mutableStateOf("")
        private set
    private val file = java.io.File(model.filesDir, "strategies.json")
    private fun strategies() = file.takeIf { it.exists() }?.let(::readUser) ?: ""

    /** The files changed under the sheet: the core takes them again. */
    fun reread() = act("", JSONObject().put("prefs", model.prefsText()).put("strategies", strategies()))

    /** A step (options_desk.rs `act`) and its answer; what must be fetched follows in the background. */
    fun act(op: String, args: JSONObject = none) {
        args.put("fn", "optionsDo").put("op", op)
        if (op in listOf("open", "save", "load", "delete", "close")) args.put("strategies", strategies())
        if (!page.isNull("table")) args.put("have", page.getString("table"))
        val r = callJson(args) ?: return
        r.optJSONObject("prefs")?.let { model.writeKeys(it) }
        if (r.has("strategies")) writeUser(file, r.getString("strategies"))
        if (r.has("was")) model.noteEdit()
        if (r.isNull("table")) chain = null else r.optJSONObject("chain")?.let { chain = it }
        failed = r.optString("failed")
        page = r
        if (r.optBoolean("load")) load()
        val sym = r.optString("chartSymbol")
        if (sym.isNotEmpty()) scope.launch { model.load(sym, null, demo) }
    }

    fun open(symbol: String, preset: String?) {
        act("open", JSONObject().put("symbol", symbol).put("demo", demo).put("phone", phone).put("prefs", model.prefsText()).put("preset", preset ?: JSONObject.NULL))
    }

    private fun load() {
        if (loading) return
        loading = true
        scope.launch {
            Ci.io { call(JSONObject().put("fn", "optionsLoad")) }
            loading = false
            act("")
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OptionsSheet(model: ChartModel, demo: Boolean, startPreset: String?, columnsHook: Boolean = false, saveHook: String? = null, zoomHook: Double? = null, presetsHook: Boolean = false, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    phone = !model.beside
    // The chart's symbol; the title switches it in place (the chart follows).
    val symbol = panelSymbol(model)
    val desk = remember { OptionsDesk(model, demo, scope).apply { open(symbol, startPreset) } }
    LaunchedEffect(symbol) { if (!desk.page.optString("symbol").equals(symbol, ignoreCase = true)) desk.act("symbol", JSONObject().put("symbol", symbol)) }
    LaunchedEffect(model.dark, phone) { desk.act("", JSONObject().put("dark", model.dark).put("phone", phone)) }
    // Another device's strategies or settings came in.
    LaunchedEffect(model.optionsRevision) { if (model.optionsRevision > 0) desk.reread() }
    DisposableEffect(Unit) { onDispose { desk.act("close") } }
    // Debug hooks: save=<name> saves the strategy shown under that name and opens Saved; zoom=<factor> zooms the payoff once.
    var savedMenu by remember { mutableStateOf(false) }
    val built = !desk.page.isNull("payoff")
    LaunchedEffect(built) {
        if (!built) return@LaunchedEffect
        if (saveHook != null && !savedMenu) { desk.act("save", JSONObject().put("name", saveHook)); savedMenu = true }
        if (zoomHook != null) desk.act("payoffZoom", JSONObject().put("factor", zoomHook))
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = if (phone) BottomSheetDefaults.SheetMaxWidth else Dp.Unspecified) {
        OptionsBody(model, desk, symbol, if (startPreset != null) 1 else 0, columnsHook, presetsHook, savedMenu) { savedMenu = it }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
private fun OptionsBody(model: ChartModel, desk: OptionsDesk, symbol: String, startTab: Int, columnsHook: Boolean, presetsHook: Boolean, savedMenu: Boolean, setSavedMenu: (Boolean) -> Unit) {
    var tab by remember { mutableIntStateOf(startTab) }
    val m = desk.page
    val c = desk.chain
    val strategy = m.optJSONObject("strategy") ?: none
    val legs = strategy.optJSONArray("legs") ?: JSONArray()
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp).fillMaxHeight(0.95f)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                PanelSymbolSwitcher(model, symbol, onPick = { desk.act("symbol", JSONObject().put("symbol", it)); desk.scope.launch { model.load(it, null, desk.demo) } }) {
                    TickerLogo(symbol, 28.dp)
                    Text(m.optString("title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                }
            }
            if (m.optBoolean("load")) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            IconButton(onClick = { desk.act("reload") }) { Icon(Icons.Filled.Refresh, ow("reload")) }
        }
        m.optString("subtitle").takeIf { it.isNotEmpty() }?.let { Text(it, color = dim, fontSize = 13.sp) }
        Spacer(Modifier.height(8.dp))
        // Expiry chips (none for a future, which has no chain).
        val exps = c?.optJSONArray("expiries") ?: JSONArray()
        // The picked one in view.
        val picked = remember { BringIntoViewRequester() }
        LaunchedEffect(exps.objects().indexOfFirst { it.optBoolean("selected") }, exps.length()) { runCatching { picked.bringIntoView() } }
        if (exps.length() > 0) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (i in 0 until exps.length()) {
                val e = exps.getJSONObject(i)
                FilterChip(selected = e.optBoolean("selected"), onClick = { desk.act("expiry", JSONObject().put("t", e.getDouble("t"))) }, label = { Text(e.optString("text"), fontSize = 12.sp) },
                    modifier = if (e.optBoolean("selected")) Modifier.bringIntoViewRequester(picked) else Modifier)
            }
        }
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
            listOf(ow("chain"), m.optString("strategyTab")).forEachIndexed { i, t ->
                SegmentedButton(selected = tab == i, onClick = { tab = i }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(t) }
            }
        }
        if (tab == 0) when {
            c != null -> { ChainBar(m.optJSONObject("settings") ?: none, columnsHook, desk::act); Chain(c, desk::act) }
            m.optBoolean("load") -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            !m.isNull("note") -> Text(m.optString("note"), color = dim, modifier = Modifier.padding(24.dp))
        }
        else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                PresetsMenu(presetsHook, desk::act)
                Box {
                    var addMenu by remember { mutableStateOf(false) }
                    OutlinedButton(onClick = { addMenu = true }) { Text(ow("addLeg")) }
                    DropdownMenu(addMenu, { addMenu = false }) {
                        val items = strategy.optJSONArray("addLeg") ?: JSONArray()
                        for (k in 0 until items.length()) {
                            val it = items.getJSONArray(k)
                            DropdownMenuItem(text = { Text(it.getString(1)) }, onClick = { addMenu = false; desk.act("add", JSONObject().put("id", it.getString(0))) })
                        }
                    }
                }
            }
            SavedStrategies(m.optJSONArray("saved") ?: JSONArray(), strategy.optString("name"), !m.optBoolean("empty"), savedMenu, setSavedMenu, desk::act)
            if (desk.failed.isNotEmpty()) Text(desk.failed, color = MaterialTheme.colorScheme.error, fontSize = 13.sp)
            val pay = m.optJSONObject("payoff")
            if (m.optBoolean("empty")) Text(ow("empty"), color = dim)
            else Text(strategy.optString("title"), style = MaterialTheme.typography.titleMedium)
            for (i in 0 until legs.length()) Leg(i, legs.getJSONObject(i), desk::act)
            if (pay != null) Payoff(pay, desk::act)
        }
    }
}

/** The payoff chart, its date and volatility sliders and the numbers under them. */
@Composable
private fun Payoff(pay: JSONObject, act: Act) {
    val density = LocalDensity.current.density
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    // Drag to pan, pinch to zoom, drag along an axis to zoom or stretch it; a tap reads the P&L at that price, a double
    // tap fits it again. The core works them all out.
    Canvas(Modifier.fillMaxWidth().height(240.dp)
        .onSizeChanged { act("", JSONObject().put("w", it.width / density.toDouble()).put("h", it.height / density.toDouble())) }
        .pointerInput(Unit) { payoffGestures(density, act) }
        .pointerInput(Unit) { detectTapGestures(onDoubleTap = { act("payoffReset", none) }) }
    ) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, pay.optString("ops"), density) } }
    if (pay.optBoolean("zoomed")) Text(ow("zoomedHint"), fontSize = 11.sp, color = dim)
    Text("${ow("date")}  ${pay.optString("dateLabel")}", fontSize = 12.sp)
    Slider(pay.optDouble("days").toFloat(), { act("days", JSONObject().put("v", it.toDouble())) }, valueRange = 0f..maxOf(1f, pay.optDouble("maxDays", 1.0).toFloat()))
    Text("${ow("ivChange")}  ${pay.optString("ivShiftText")}", fontSize = 12.sp)
    Slider(pay.optDouble("ivPercent").toFloat(), { act("ivShift", JSONObject().put("v", it.toDouble())) }, valueRange = pay.optDouble("ivRange").toFloat().let { -it..it })
    val rows = pay.optJSONArray("rows") ?: JSONArray()
    for (r in 0 until (rows.length() + 2) / 3) {
        Row(Modifier.fillMaxWidth()) {
            for (i in r * 3 until r * 3 + 3) {
                Column(Modifier.weight(1f)) {
                    val row = rows.optJSONArray(i) ?: return@Column
                    Text(row.getString(0), fontSize = 11.sp, color = dim)
                    Text(row.getString(1), fontWeight = FontWeight.SemiBold, color = if (row.isNull(2)) Color.Unspecified else hexColor(row.getString(2)))
                }
            }
        }
    }
    Text(pay.optString("note"), fontSize = 11.sp, color = dim)
}

/** The ready-made strategies by group, each with what it is for. */
@Composable
private fun PresetsMenu(openAtStart: Boolean, act: Act) {
    var open by remember { mutableStateOf(openAtStart) }
    val groups = optionWords.optJSONArray("presets") ?: JSONArray()
    if (openAtStart) LaunchedEffect(Unit) { android.util.Log.i("Chartizer", "strategy presets: " + (0 until groups.length()).sumOf { groups.getJSONObject(it).getJSONArray("presets").length() }) }
    Box {
        OutlinedButton(onClick = { open = true }) { Text(ow("strategies")) }
        DropdownMenu(open, { open = false }) {
            for (g in 0 until groups.length()) {
                val grp = groups.getJSONObject(g)
                Text(grp.optString("group"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                val ps = grp.getJSONArray("presets")
                for (k in 0 until ps.length()) {
                    val p = ps.getJSONObject(k)
                    DropdownMenuItem(text = {
                        Column {
                            Text(p.optString("name"))
                            Text(p.optString("blurb"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }, onClick = { open = false; act("preset", JSONObject().put("name", p.optString("name"))) })
                }
            }
        }
    }
}

/** One leg: − quantity +, what it is, its strike and expiry (from what the chain lists), then its price and IV to type. */
@Composable
private fun Leg(i: Int, l: JSONObject, act: Act) {
    fun send(op: String, key: String, v: Any) = act(op, JSONObject().put("i", i).put(key, v))
    val option = l.optBoolean("option")
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { send("bump", "d", -1) }) { Icon(Icons.Filled.Remove, ow("fewer")) }
            Text(l.optString("quantityText"), color = hexColor(l.optString("quantityColor")), fontWeight = FontWeight.SemiBold)
            IconButton(onClick = { send("bump", "d", 1) }) { Icon(Icons.Filled.Add, ow("more")) }
            Text(l.optString("kindName"))
            Spacer(Modifier.weight(1f))
            if (option) {
                LegMenu(l, "strikes", l.optString("strikeText"), ow("strikeHint")) { send("strike", "v", it) }
                LegMenu(l, "expiries", l.optString("expiryLabel"), ow("expiryHint")) { send("expiryOf", "v", it) }
            }
            IconButton(onClick = { act("remove", JSONObject().put("i", i)) }) { Icon(Icons.Filled.Delete, ow("removeLeg")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DraftField(ow("price"), l.optString("priceText"), Modifier.weight(1f), KeyboardType.Decimal) { send("price", "v", it) }
            if (option) DraftField(ow("iv"), l.optString("ivText"), Modifier.weight(1f), KeyboardType.Decimal, "%") { send("iv", "v", it) }
            else Spacer(Modifier.weight(1f))
        }
    }
}

/** A leg's strike or expiry as a menu of the core's `[value, text]` choices; plain text without any. */
@Composable
private fun LegMenu(l: JSONObject, list: String, text: String, hint: String, pick: (Double) -> Unit) {
    val items = l.optJSONArray(list) ?: JSONArray()
    if (items.length() == 0) { Text(text, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 6.dp)); return }
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }, contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.semantics { contentDescription = "$hint: $text" }) { Text(text, fontSize = 13.sp) }
        DropdownMenu(open, { open = false }) {
            for (k in 0 until items.length()) {
                val it = items.getJSONArray(k)
                DropdownMenuItem(text = { Text(it.getString(1)) }, onClick = { open = false; pick(it.getDouble(0)) })
            }
        }
    }
}

@Composable
private fun Chain(c: JSONObject, act: Act) {
    val cols = c.optJSONArray("columns") ?: JSONArray()
    val n = cols.length()
    val tint = hexColor(c.optString("itmTint"))
    val held = hexColor(c.optString("accent")).copy(alpha = 0.22f)
    val accent = hexColor(c.optString("accent"))
    val rows = c.optJSONArray("rows") ?: JSONArray()
    val spot = c.optInt("spotIndex")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    @Composable
    fun SpotLine() = Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 2.dp)) {
        HorizontalDivider(Modifier.weight(1f), color = accent)
        Text("  ${c.optString("spotText")}  ", fontSize = 11.sp, color = accent)
        HorizontalDivider(Modifier.weight(1f), color = accent)
    }
    // Opens at the money, again on another expiry or with all strikes.
    val scroll = rememberScrollState()
    LaunchedEffect(c.optString("center"), scroll.maxValue > 0) {
        val max = scroll.maxValue
        if (rows.length() > 0 && max > 0 && max < Int.MAX_VALUE) {
            val total = max + scroll.viewportSize
            scroll.scrollTo((total * spot / (rows.length() + 1) - scroll.viewportSize / 2).coerceIn(0, max))
        }
    }
    Column {
        // The titles stay while the strikes scroll.
        Row {
            Text(ow("calls"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Spacer(Modifier.width(72.dp))
            Text(ow("puts"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        }
        Row {
            Row(Modifier.weight(1f)) { for (i in 0 until n) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
            Text(ow("strike"), Modifier.width(72.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Row(Modifier.weight(1f)) { for (i in n - 1 downTo 0) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
        }
        Column(Modifier.verticalScroll(scroll)) {
            for (k in 0 until rows.length()) {
                val row = rows.getJSONObject(k)
                if (k == spot) SpotLine()
                Row(verticalAlignment = Alignment.CenterVertically) {
                    for ((side, kind) in listOf("call" to "C", "put" to "P")) {
                        if (side == "put") Text(row.optString("strikeText"), Modifier.width(72.dp), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, color = if (row.optBoolean("atm")) accent else MaterialTheme.colorScheme.onSurface)
                        val cell = row.optJSONObject(side)
                        val bg = when { cell?.optBoolean("held") == true -> held; cell?.optBoolean("itm") == true -> tint; else -> Color.Transparent }
                        val order = if (side == "call") (0 until n) else (n - 1 downTo 0)
                        Row(
                            Modifier.weight(1f).background(bg),
                        ) {
                            for (i in order) {
                                val hex = cell?.optJSONArray("color")?.optString(i)?.takeIf { it.startsWith("#") }
                                val color = hex?.let(::hexColor) ?: MaterialTheme.colorScheme.onSurface
                                // A bid sells one, an ask buys one.
                                val q = if (hex == null) 0 else cols.getJSONObject(i).optInt("tap")
                                val tap = if (q == 0) Modifier.padding(vertical = 5.dp) else Modifier.padding(horizontal = 1.dp).background(color.copy(alpha = 0.08f), RoundedCornerShape(3.dp))
                                    .clickable(onClickLabel = cell?.optJSONArray("hint")?.optString(i)) { act("quote", JSONObject().put("kind", kind).put("strike", row.getDouble("strike")).put("quantity", q)) }
                                    .padding(horizontal = 2.dp, vertical = 5.dp)
                                Text(cell?.optJSONArray("text")?.optString(i) ?: "", Modifier.weight(1f).then(tap), fontSize = 12.sp, textAlign = TextAlign.End,
                                    color = color)
                            }
                        }
                    }
                }
            }
            if (spot >= rows.length()) SpotLine()
            Text(c.optString("sourceLine"), fontSize = 11.sp, color = dim, modifier = Modifier.padding(top = 8.dp))
        }
    }
}

/** ± strikes, All, Greeks and the Columns choice above the chain. */
@Composable
private fun ChainBar(set: JSONObject, openAtStart: Boolean, act: Act) {
    var columns by remember { mutableStateOf(openAtStart) }
    val all = set.optBoolean("allStrikes")
    val greeks = set.optBoolean("greeks")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        IconButton(enabled = set.optBoolean("canFewer"), onClick = { act("strikes", JSONObject().put("d", -1)) }) { Icon(Icons.Filled.Remove, ow("fewer")) }
        Text(set.optString("strikesText"), fontSize = 13.sp, color = if (all) dim else MaterialTheme.colorScheme.onSurface)
        IconButton(enabled = set.optBoolean("canMore"), onClick = { act("strikes", JSONObject().put("d", 1)) }) { Icon(Icons.Filled.Add, ow("more")) }
        FilterChip(selected = all, onClick = { act("allStrikes", JSONObject().put("on", !all)) }, label = { Text(ow("allStrikes")) })
        FilterChip(selected = greeks, onClick = { act("greeks", JSONObject().put("on", !greeks)) }, label = { Text(ow("greeks")) })
        IconButton(onClick = { columns = true }) { Icon(Icons.Filled.TableChart, ow("columnsHint")) }
    }
    if (columns) AlertDialog(
        onDismissRequest = { columns = false },
        confirmButton = { TextButton(onClick = { columns = false }) { Text(ow("done")) } },
        dismissButton = { TextButton(onClick = { act("resetChain", none) }) { Text(ow("reset")) } },
        title = { Text(ow("columnsTitle")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                val list = set.optJSONArray("columns") ?: JSONArray()
                for (i in 0 until list.length()) {
                    val col = list.getJSONObject(i)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = col.optBoolean("on"), enabled = col.optBoolean("enabled"), onCheckedChange = { act("column", JSONObject().put("key", col.optString("key")).put("on", it)) })
                        Text(col.optString("title"))
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = set.optBoolean("twoSided"), onCheckedChange = { act("twoSided", JSONObject().put("on", it)) })
                    Text(ow("twoSided"))
                }
                Text(ow("emptyColumns"), fontSize = 12.sp, color = dim)
            }
        },
    )
}

/** Saved (load or delete), Save… and Clear, as the builder's header on the Mac and iPhone. */
@Composable
private fun SavedStrategies(saved: JSONArray, current: String, hasLegs: Boolean, menu: Boolean, setMenu: (Boolean) -> Unit, act: Act) {
    var saving by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            OutlinedButton(onClick = { setMenu(true) }) { Text(ow("saved")) }
            DropdownMenu(menu, { setMenu(false) }) {
                if (saved.length() == 0) DropdownMenuItem(text = { Text(ow("noSaved")) }, onClick = {}, enabled = false)
                for (i in 0 until saved.length()) {
                    val st = saved.getJSONObject(i)
                    fun id() = JSONObject().put("id", st.optString("id"))
                    DropdownMenuItem(text = { Text(st.optString("label")) }, onClick = { setMenu(false); act("load", id()) },
                        trailingIcon = { IconButton(onClick = { act("delete", id()) }) { Icon(Icons.Filled.Delete, ow("delete")) } })
                }
            }
        }
        if (hasLegs) {
            Button(onClick = { name = current; saving = true }) { Text(ow("save")) }
            OutlinedButton(onClick = { act("clear", none) }) { Text(ow("clear")) }
        }
    }
    if (saving) AlertDialog(
        onDismissRequest = { saving = false },
        confirmButton = { TextButton(onClick = { saving = false; act("save", JSONObject().put("name", name)) }) { Text(ow("saveOk")) } },
        dismissButton = { TextButton(onClick = { saving = false }) { Text(ow("cancel")) } },
        title = { Text(ow("saveTitle")) },
        text = {
            Column {
                OutlinedTextField(name, { name = it }, label = { Text(ow("saveName")) }, singleLine = true)
                Text(ow("saveNote"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    )
}

/** Fingers on the payoff chart, sent to the core as they move. */
private suspend fun PointerInputScope.payoffGestures(density: Float, act: Act) {
    fun at(x: Float, y: Float) = JSONObject().put("x", x / density.toDouble()).put("y", y / density.toDouble())
    awaitEachGesture {
        val down = awaitFirstDown().position
        var moved = false
        var apart = 0f
        var middle = 0f
        while (true) {
            val e = awaitPointerEvent()
            val ps = e.changes.filter { it.pressed }.map { it.position }
            if (ps.isEmpty()) break
            if (ps.size >= 2) {
                val d = (ps[0] - ps[1]).getDistance()
                if (apart == 0f) {
                    if (moved) act("payoffUp", none)
                    apart = maxOf(d, 1f)
                    middle = (ps[0].x + ps[1].x) / 2
                }
                moved = true
                act("payoffPinch", at(middle, 0f).put("m", (d / apart).toDouble()))
            } else if (apart == 0f) {
                if (!moved && (ps[0] - down).getDistance() < viewConfiguration.touchSlop) continue
                if (!moved) { act("hover", JSONObject().put("x", JSONObject.NULL)); act("payoffDown", at(down.x, down.y)) }
                moved = true
                act("payoffDrag", at(ps[0].x, ps[0].y))
            }
            e.changes.forEach { it.consume() }
        }
        when { apart != 0f -> act("payoffPinchEnd", none); moved -> act("payoffUp", none); else -> act("hover", at(down.x, down.y)) }
    }
}
