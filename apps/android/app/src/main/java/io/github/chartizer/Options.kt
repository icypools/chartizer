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
import org.json.JSONArray
import org.json.JSONObject

// The Options sheet (OptionsView on the phone): Chain (calls | strike | puts with the phone's columns; tap a bid to
// sell, an ask to buy) and Strategy (presets, legs, the payoff chart with days and IV sliders, stats). Its state, its
// words and every step are the core's (options_desk.rs): the sheet sends what was done and draws the answer.

/** The Strategies menu, which never changes. */
private val optionPresets by lazy { core("optionsPresets").optJSONArray("presets") ?: JSONArray() }

/** A phone's columns; a window with room (a tablet, a foldable open) has the desktops'. */
private var phone by mutableStateOf(true)


private val none get() = JSONObject()

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OptionsSheet(model: ChartModel, startPreset: String?, columnsHook: Boolean = false, saveHook: String? = null, zoomHook: Double? = null, presetsHook: Boolean = false, onDismiss: () -> Unit) {
    phone = !model.beside
    // The chart's symbol; the title switches it in place (the chart follows).
    val symbol = model.symbol
    val desk = remember {
        Desk(model, "optionsDo", "options", listOf("prefs", "strategies"), "table", "chain").apply { act("open", "symbol" to symbol, "phone" to phone, "preset" to startPreset) }
    }
    LaunchedEffect(symbol) { if (!desk.page.optString("symbol").equals(symbol, ignoreCase = true)) desk.act("symbol", "symbol" to symbol) }
    LaunchedEffect(model.dark, phone) { desk.act("", "dark" to model.dark, "phone" to phone) }
    desk.Follow()
    // Debug hooks: save=<name> saves the strategy shown under that name and opens Saved; zoom=<factor> zooms the payoff once.
    var savedMenu by remember { mutableStateOf(false) }
    val built = !desk.page.isNull("payoff")
    LaunchedEffect(built) {
        if (!built) return@LaunchedEffect
        if (saveHook != null && !savedMenu) { desk.act("save", "name" to saveHook); savedMenu = true }
        if (zoomHook != null) desk.act("payoffZoom", "factor" to zoomHook)
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        sheetMaxWidth = if (phone) BottomSheetDefaults.SheetMaxWidth else Dp.Unspecified) {
        OptionsBody(desk, symbol, if (startPreset != null) 1 else 0, columnsHook, presetsHook, savedMenu) { savedMenu = it }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
private fun OptionsBody(desk: Desk, symbol: String, startTab: Int, columnsHook: Boolean, presetsHook: Boolean, savedMenu: Boolean, setSavedMenu: (Boolean) -> Unit) {
    var tab by remember { mutableIntStateOf(startTab) }
    val m = desk.page
    val c = desk.table
    val strategy = m.optJSONObject("strategy") ?: none
    val legs = strategy.optJSONArray("legs") ?: JSONArray()
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp).fillMaxHeight(0.95f)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                PanelSymbolSwitcher(desk.model, symbol, onPick = desk.model::open) {
                    TickerLogo(desk.model, symbol, 28.dp)
                    Text(m.optString("title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                }
            }
            if (m.optBoolean("load")) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            IconButton(onClick = { desk.act("reload") }) { Icon(Icons.Filled.Refresh, w("options.reload")) }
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
                FilterChip(selected = e.optBoolean("selected"), onClick = { desk.act("expiry", "t" to e.getDouble("t")) }, label = { Text(e.optString("text"), fontSize = 12.sp) },
                    modifier = if (e.optBoolean("selected")) Modifier.bringIntoViewRequester(picked) else Modifier)
            }
        }
        Segments(listOf(w("options.chain"), m.optString("strategyTab")), tab, Modifier.fillMaxWidth().padding(vertical = 6.dp)) { tab = it }
        if (tab == 0) when {
            c != null -> { ChainBar(m.optJSONObject("settings") ?: none, columnsHook, desk); Chain(c, desk) }
            m.optBoolean("load") -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            !m.isNull("note") -> Text(m.optString("note"), color = dim, modifier = Modifier.padding(24.dp))
        }
        else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                PresetsMenu(presetsHook, desk)
                Box {
                    var addMenu by remember { mutableStateOf(false) }
                    OutlinedButton(onClick = { addMenu = true }) { Text(w("options.addLeg")) }
                    DropdownMenu(addMenu, { addMenu = false }) {
                        val items = strategy.optJSONArray("addLeg") ?: JSONArray()
                        for (k in 0 until items.length()) {
                            val it = items.getJSONArray(k)
                            DropdownMenuItem(text = { Text(it.getString(1)) }, onClick = { addMenu = false; desk.act("add", "id" to it.getString(0)) })
                        }
                    }
                }
            }
            SavedStrategies(m.optJSONArray("saved") ?: JSONArray(), strategy.optString("name"), m.isNull("empty"), savedMenu, setSavedMenu, desk)
            m.text("failed").ifEmpty { null }?.let { Text(it, color = MaterialTheme.colorScheme.error, fontSize = 13.sp) }
            val pay = m.optJSONObject("payoff")
            if (!m.isNull("empty")) Text(m.text("empty"), color = dim)
            else Text(strategy.optString("title"), style = MaterialTheme.typography.titleMedium)
            for (i in 0 until legs.length()) Leg(i, legs.getJSONObject(i), desk)
            if (pay != null) Payoff(pay, desk)
        }
    }
}

/** The payoff chart, its date and volatility sliders and the numbers under them. */
@Composable
private fun Payoff(pay: JSONObject, desk: Desk) {
    val density = LocalDensity.current.density
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    // Drag to pan, pinch to zoom, drag along an axis to zoom or stretch it; a tap reads the P&L at that price, a double
    // tap fits it again. The core works them all out.
    Canvas(Modifier.fillMaxWidth().height(240.dp)
        .onSizeChanged { desk.act("", "w" to it.width / density.toDouble(), "h" to it.height / density.toDouble()) }
        .pointerInput(Unit) { payoffGestures(density, desk) }
        .pointerInput(Unit) { detectTapGestures(onDoubleTap = { desk.act("payoffReset") }) }
    ) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, pay.optString("ops"), density) } }
    if (!pay.isNull("zoomed")) Text(pay.text("zoomed"), fontSize = 11.sp, color = dim)
    Text("${w("options.date")}  ${pay.optString("dateLabel")}", fontSize = 12.sp)
    Slider(pay.optDouble("days").toFloat(), { desk.act("days", "v" to it.toDouble()) }, valueRange = 0f..pay.optDouble("maxDays", 1.0).toFloat())
    Text("${w("options.ivChange")}  ${pay.optString("ivShiftText")}", fontSize = 12.sp)
    Slider(pay.optDouble("ivPercent").toFloat(), { desk.act("ivShift", "v" to it.toDouble()) }, valueRange = pay.optDouble("ivRange").toFloat().let { -it..it })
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
private fun PresetsMenu(openAtStart: Boolean, desk: Desk) {
    var open by remember { mutableStateOf(openAtStart) }
    val groups = optionPresets
    if (openAtStart) LaunchedEffect(Unit) { android.util.Log.i("Chartizer", "strategy presets: " + (0 until groups.length()).sumOf { groups.getJSONObject(it).getJSONArray("presets").length() }) }
    Box {
        OutlinedButton(onClick = { open = true }) { Text(w("options.strategies")) }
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
                    }, onClick = { open = false; desk.act("preset", "name" to p.optString("name")) })
                }
            }
        }
    }
}

/** One leg: − quantity +, what it is, its strike and expiry (from what the chain lists), then its price and IV to type. */
@Composable
private fun Leg(i: Int, l: JSONObject, desk: Desk) {
    fun send(op: String, key: String, v: Any) { desk.act(op, "i" to i, key to v) }
    val option = l.optBoolean("option")
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { send("bump", "d", -1) }) { Icon(Icons.Filled.Remove, w("options.fewer")) }
            Text(l.optString("quantityText"), color = hexColor(l.optString("quantityColor")), fontWeight = FontWeight.SemiBold)
            IconButton(onClick = { send("bump", "d", 1) }) { Icon(Icons.Filled.Add, w("options.more")) }
            Text(l.optString("kindName"))
            Spacer(Modifier.weight(1f))
            if (option) {
                LegMenu(l, "strikes", l.optString("strikeText"), w("options.strikeHint")) { send("strike", "v", it) }
                LegMenu(l, "expiries", l.optString("expiryLabel"), w("options.expiryHint")) { send("expiryOf", "v", it) }
            }
            IconButton(onClick = { desk.act("remove", "i" to i) }) { Icon(Icons.Filled.Delete, w("options.removeLeg")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DraftField(w("options.price"), l.optString("priceText"), Modifier.weight(1f), KeyboardType.Decimal) { send("price", "v", it) }
            if (option) DraftField(w("options.iv"), l.optString("ivText"), Modifier.weight(1f), KeyboardType.Decimal, "%") { send("iv", "v", it) }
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
private fun Chain(c: JSONObject, desk: Desk) {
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
            Text(w("options.calls"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Spacer(Modifier.width(72.dp))
            Text(w("options.puts"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        }
        Row {
            Row(Modifier.weight(1f)) { for (i in 0 until n) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
            Text(w("options.strike"), Modifier.width(72.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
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
                                    .clickable(onClickLabel = cell?.optJSONArray("hint")?.optString(i)) { desk.act("quote", "kind" to kind, "strike" to row.getDouble("strike"), "quantity" to q) }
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
private fun ChainBar(set: JSONObject, openAtStart: Boolean, desk: Desk) {
    var columns by remember { mutableStateOf(openAtStart) }
    val all = set.optBoolean("allStrikes")
    val greeks = set.optBoolean("greeks")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        IconButton(enabled = set.optBoolean("canFewer"), onClick = { desk.act("strikes", "d" to -1) }) { Icon(Icons.Filled.Remove, w("options.fewer")) }
        Text(set.optString("strikesText"), fontSize = 13.sp, color = if (all) dim else MaterialTheme.colorScheme.onSurface)
        IconButton(enabled = set.optBoolean("canMore"), onClick = { desk.act("strikes", "d" to 1) }) { Icon(Icons.Filled.Add, w("options.more")) }
        FilterChip(selected = all, onClick = { desk.act("allStrikes", "on" to !all) }, label = { Text(set.optString("allStrikesText")) })
        FilterChip(selected = greeks, onClick = { desk.act("greeks", "on" to !greeks) }, label = { Text(w("options.greeks")) })
        IconButton(onClick = { columns = true }) { Icon(Icons.Filled.TableChart, w("options.columnsHint")) }
    }
    if (columns) AlertDialog(
        onDismissRequest = { columns = false },
        confirmButton = { TextButton(onClick = { columns = false }) { Text(w("done")) } },
        dismissButton = { TextButton(onClick = { desk.act("resetChain") }) { Text(w("resetToDefaults")) } },
        title = { Text(w("options.columnsTitle")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                val list = set.optJSONArray("columns") ?: JSONArray()
                for (i in 0 until list.length()) {
                    val col = list.getJSONObject(i)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = col.optBoolean("on"), enabled = col.optBoolean("enabled"), onCheckedChange = { desk.act("column", "key" to col.optString("key"), "on" to it) })
                        Text(col.optString("title"))
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = set.optBoolean("twoSided"), onCheckedChange = { desk.act("twoSided", "on" to it) })
                    Text(w("options.twoSided"))
                }
                Text(w("options.emptyColumns"), fontSize = 12.sp, color = dim)
            }
        },
    )
}

/** Saved (load or delete), Save… and Clear, as the builder's header on the Mac and iPhone. */
@Composable
private fun SavedStrategies(saved: JSONArray, current: String, hasLegs: Boolean, menu: Boolean, setMenu: (Boolean) -> Unit, desk: Desk) {
    var saving by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            OutlinedButton(onClick = { setMenu(true) }) { Text(w("options.saved")) }
            DropdownMenu(menu, { setMenu(false) }) {
                if (saved.length() == 0) DropdownMenuItem(text = { Text(w("options.noSaved")) }, onClick = {}, enabled = false)
                for (i in 0 until saved.length()) {
                    val st = saved.getJSONObject(i)
                    val id = "id" to st.optString("id")
                    DropdownMenuItem(text = { Text(st.optString("label")) }, onClick = { setMenu(false); desk.act("load", id) },
                        trailingIcon = { IconButton(onClick = { desk.act("delete", id) }) { Icon(Icons.Filled.Delete, w("delete")) } })
                }
            }
        }
        if (hasLegs) {
            Button(onClick = { name = current; saving = true }) { Text(w("options.save")) }
            OutlinedButton(onClick = { desk.act("clear") }) { Text(w("options.clear")) }
        }
    }
    if (saving) AlertDialog(
        onDismissRequest = { saving = false },
        confirmButton = { TextButton(onClick = { saving = false; desk.act("save", "name" to name) }) { Text(w("save")) } },
        dismissButton = { TextButton(onClick = { saving = false }) { Text(w("cancel")) } },
        title = { Text(w("options.saveTitle")) },
        text = {
            Column {
                OutlinedTextField(name, { name = it }, label = { Text(w("name")) }, singleLine = true)
                Text(w("options.saveNote"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    )
}

/** Fingers on the payoff chart, sent to the core as they move. */
private suspend fun PointerInputScope.payoffGestures(density: Float, desk: Desk) {
    fun at(op: String, x: Float, y: Float) = desk.act(op, "x" to x / density.toDouble(), "y" to y / density.toDouble())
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
                    if (moved) desk.act("payoffUp")
                    apart = maxOf(d, 1f)
                    middle = (ps[0].x + ps[1].x) / 2
                }
                moved = true
                desk.act("payoffPinch", "x" to middle / density.toDouble(), "m" to (d / apart).toDouble())
            } else if (apart == 0f) {
                if (!moved && (ps[0] - down).getDistance() < viewConfiguration.touchSlop) continue
                if (!moved) { desk.act("hover", "x" to null); at("payoffDown", down.x, down.y) }
                moved = true
                at("payoffDrag", ps[0].x, ps[0].y)
            }
            e.changes.forEach { it.consume() }
        }
        when { apart != 0f -> desk.act("payoffPinchEnd"); moved -> desk.act("payoffUp"); else -> at("hover", down.x, down.y) }
    }
}
