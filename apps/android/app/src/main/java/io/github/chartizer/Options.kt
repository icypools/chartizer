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
import androidx.compose.ui.geometry.Offset

// The Options sheet (OptionsView on the phone): Chain (calls | strike | puts with the phone's columns; tap a bid to
// sell, an ask to buy) and Strategy (presets, legs, the payoff chart with days and IV sliders, stats). Its state, its
// words and every step are the core's (options_desk.rs): the sheet sends what was done and draws the answer.

/** The Strategies menu, which never changes. */
private val optionPresets by lazy { core("optionsPresets").list("presets") }

private val none get() = JSONObject()

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OptionsSheet(model: ChartModel, startPreset: String?, columnsHook: Boolean = false, saveHook: String? = null, presetsHook: Boolean = false, onDismiss: () -> Unit) {
    // A phone's columns; a window with room (a tablet, a foldable open) has the desktops'.
    val phone = !model.beside
    // The chart's symbol; the title switches it in place (the chart follows).
    val symbol = model.symbol
    val desk = remember {
        Desk(model, "optionsDo", "options", "table", "chain").apply { act("open", "symbol" to symbol, "preset" to startPreset) }
    }
    LaunchedEffect(symbol) { if (!desk.page.text("symbol").equals(symbol, ignoreCase = true)) desk.act("symbol", "symbol" to symbol) }
    LaunchedEffect(phone) { desk.act("") }
    desk.Follow()
    // Debug hook: save=<name> saves the strategy shown under that name and opens Saved.
    var savedMenu by remember { mutableStateOf(false) }
    val built = !desk.page.isNull("payoff")
    LaunchedEffect(built) {
        if (!built) return@LaunchedEffect
        if (saveHook != null && !savedMenu) { desk.act("save", "name" to saveHook); savedMenu = true }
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
    val legs = strategy.list("legs")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp).fillMaxHeight(0.95f)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                PanelSymbolSwitcher(desk.model) {
                    TickerLogo(desk.model, symbol, 28.dp)
                    Text(m.text("title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                }
            }
            if (m.on("load")) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            IconButton(onClick = { desk.act("reload") }) { Icon(Icons.Filled.Refresh, w("options.reload")) }
        }
        m.textOrNull("subtitle")?.let { Text(it, color = dim, fontSize = 13.sp) }
        Spacer(Modifier.height(8.dp))
        // Expiry chips (none for a future, which has no chain).
        val exps = c?.list("expiries") ?: emptyList()
        // The picked one in view.
        val picked = remember { BringIntoViewRequester() }
        LaunchedEffect(exps.indexOfFirst { it.on("selected") }, exps.size) { runCatching { picked.bringIntoView() } }
        if (exps.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (e in exps) {
                FilterChip(selected = e.on("selected"), onClick = { desk.act("expiry", "t" to e.getDouble("t")) }, label = { Text(e.text("text"), fontSize = 12.sp) },
                    modifier = if (e.on("selected")) Modifier.bringIntoViewRequester(picked) else Modifier)
            }
        }
        Segments(listOf(w("options.chain"), m.text("strategyTab")), tab, Modifier.fillMaxWidth().padding(vertical = 6.dp)) { tab = it }
        if (tab == 0) when {
            c != null -> { ChainBar(m.optJSONObject("settings") ?: none, columnsHook, desk); Chain(c, desk) }
            m.on("load") -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            else -> Text(m.text("note"), color = dim, modifier = Modifier.padding(24.dp))
        }
        else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                PresetsMenu(presetsHook, desk)
                Box {
                    var addMenu by remember { mutableStateOf(false) }
                    OutlinedButton(onClick = { addMenu = true }) { Text(w("options.addLeg")) }
                    DropdownMenu(addMenu, { addMenu = false }) {
                        CoreMenuItems(strategy.list("addLeg"), close = { addMenu = false }, run = { desk.act("add", "id" to it) })
                    }
                }
            }
            SavedStrategies(m.list("saved"), m.optJSONObject("save"), savedMenu, setSavedMenu, desk)
            m.textOrNull("failed")?.let { Text(it, color = MaterialTheme.colorScheme.error, fontSize = 13.sp) }
            val pay = m.optJSONObject("payoff")
            m.textOrNull("empty")?.let { Text(it, color = dim) } ?: Text(strategy.text("title"), style = MaterialTheme.typography.titleMedium)
            legs.forEachIndexed { i, l -> Leg(i, l, desk) }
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
        .pointerInput(Unit) { detectTapGestures(onDoubleTap = { desk.act("pointer", "phase" to "double") }) }
    ) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, Core.draw(pay.text("ops")), density) } }
    pay.textOrNull("zoomed")?.let { Text(it, fontSize = 11.sp, color = dim) }
    Labeled("options.date", pay.text("dateLabel"))
    Slider(pay.optDouble("days").toFloat(), { desk.act("days", "v" to it.toDouble()) }, valueRange = 0f..pay.optDouble("maxDays", 1.0).toFloat())
    Labeled("options.ivChange", pay.text("ivShiftText"))
    Slider(pay.optDouble("ivPercent").toFloat(), { desk.act("ivShift", "v" to it.toDouble()) }, valueRange = pay.optDouble("ivRange").toFloat().let { -it..it })
    // The core's groups of [title, value, color?]: a new line for each, three across.
    for (group in pay.rows("groups")) {
        for (line in group.each { getJSONArray(it) }.chunked(3)) Row(Modifier.fillMaxWidth()) {
            for (row in line) Column(Modifier.weight(1f)) {
                Text(row.text(0), fontSize = 11.sp, color = dim)
                Text(row.text(1), fontWeight = FontWeight.SemiBold, color = row.color(2, Color.Unspecified))
            }
            repeat(3 - line.size) { Spacer(Modifier.weight(1f)) }
        }
    }
    Text(pay.text("note"), fontSize = 11.sp, color = dim)
}

@Composable
private fun Labeled(word: String, value: String) = Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Text(w(word), fontSize = 12.sp); Text(value, fontSize = 12.sp) }

/** The ready-made strategies by group, each with what it is for. */
@Composable
private fun PresetsMenu(openAtStart: Boolean, desk: Desk) {
    var open by remember { mutableStateOf(openAtStart) }
    val groups = optionPresets
    if (openAtStart) LaunchedEffect(Unit) { android.util.Log.i("Chartizer", "strategy presets: " + groups.sumOf { it.list("presets").size }) }
    Box {
        OutlinedButton(onClick = { open = true }) { Text(w("options.strategies")) }
        DropdownMenu(open, { open = false }) {
            for (grp in groups) {
                Text(grp.text("group"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                for (p in grp.list("presets")) {
                    DropdownMenuItem(text = {
                        Column {
                            Text(p.text("name"))
                            Text(p.text("blurb"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }, onClick = { open = false; desk.act("preset", "name" to p.text("name")) })
                }
            }
        }
    }
}

/** One leg: − quantity +, what it is, its strike and expiry (from what the chain lists), then its price and IV to type. */
@Composable
private fun Leg(i: Int, l: JSONObject, desk: Desk) {
    fun send(op: String, key: String, v: Any) { desk.act(op, "i" to i, key to v) }
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { send("bump", "d", -1) }) { Icon(Icons.Filled.Remove, w("options.fewer")) }
            Text(l.text("quantityText"), color = l.color("quantityColor"), fontWeight = FontWeight.SemiBold)
            IconButton(onClick = { send("bump", "d", 1) }) { Icon(Icons.Filled.Add, w("options.more")) }
            Text(l.text("kindName"))
            Spacer(Modifier.weight(1f))
            for (p in l.list("picks")) LegMenu(p) { send(p.text("op"), "v", it) }
            IconButton(onClick = { desk.act("remove", "i" to i) }) { Icon(Icons.Filled.Delete, w("options.removeLeg")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val fields = l.list("fields")
            for (f in fields) DraftField(f.text("label"), f.text("text"), Modifier.weight(1f), KeyboardType.Decimal, f.text("unit")) { send(f.text("op"), "v", it) }
            if (fields.size == 1) Spacer(Modifier.weight(1f))
        }
    }
}

/** A leg's strike or expiry as a menu of the core's `[value, text]` choices; plain text without any. */
@Composable
private fun LegMenu(p: JSONObject, pick: (Double) -> Unit) {
    val (text, hint) = p.text("text") to p.text("tip")
    val items = p.rows("items")
    if (items.isEmpty()) { Text(text, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 6.dp)); return }
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }, contentPadding = PaddingValues(horizontal = 6.dp), modifier = Modifier.semantics { contentDescription = "$hint: $text" }) { Text(text, fontSize = 13.sp) }
        DropdownMenu(open, { open = false }) {
            for (it in items) {
                DropdownMenuItem(text = { Text(it.text(1)) }, leadingIcon = { CheckMark(it.opt(0) == p.opt("picked")) }, onClick = { open = false; pick(it.getDouble(0)) })
            }
        }
    }
}

@Composable
private fun Chain(c: JSONObject, desk: Desk) {
    val cols = c.list("columns")
    val n = cols.size
    val tint = c.color("itmTint")
    val held = c.color("accent").copy(alpha = 0.22f)
    val accent = c.color("accent")
    val rows = c.list("rows")
    val spot = c.optInt("spotIndex")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    @Composable
    fun SpotLine() = Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 2.dp)) {
        HorizontalDivider(Modifier.weight(1f), color = accent)
        Text("  ${c.text("spotText")}  ", fontSize = 11.sp, color = accent)
        HorizontalDivider(Modifier.weight(1f), color = accent)
    }
    // Opens at the money, again on another expiry or with all strikes.
    val scroll = rememberScrollState()
    LaunchedEffect(c.text("center"), scroll.maxValue > 0) {
        val max = scroll.maxValue
        if (rows.size > 0 && max > 0 && max < Int.MAX_VALUE) {
            val total = max + scroll.viewportSize
            scroll.scrollTo((total * spot / (rows.size + 1) - scroll.viewportSize / 2).coerceIn(0, max))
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
            Row(Modifier.weight(1f)) { for (col in cols) Text(col.text("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
            Text(w("options.strike"), Modifier.width(72.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Row(Modifier.weight(1f)) { for (col in cols.asReversed()) Text(col.text("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
        }
        Column(Modifier.verticalScroll(scroll)) {
            rows.forEachIndexed { k, row ->
                if (k == spot) SpotLine()
                Row(verticalAlignment = Alignment.CenterVertically) {
                    for ((side, kind) in listOf("call" to "C", "put" to "P")) {
                        if (side == "put") Text(row.text("strikeText"), Modifier.width(72.dp), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, color = if (row.on("atm")) accent else MaterialTheme.colorScheme.onSurface)
                        val cell = row.optJSONObject(side)
                        val bg = when { cell?.on("held") == true -> held; cell?.on("itm") == true -> tint; else -> Color.Transparent }
                        val order = if (side == "call") (0 until n) else (n - 1 downTo 0)
                        Row(
                            Modifier.weight(1f).background(bg),
                        ) {
                            for (i in order) {
                                val hex = cell?.optJSONArray("color")?.text(i)?.takeIf { it.startsWith("#") }
                                val color = hex?.let(::hexColor) ?: MaterialTheme.colorScheme.onSurface
                                // A bid sells one, an ask buys one.
                                val q = if (hex == null) 0 else cols[i].optInt("tap")
                                val tap = if (q == 0) Modifier.padding(vertical = 5.dp) else Modifier.padding(horizontal = 1.dp).background(color.copy(alpha = 0.08f), RoundedCornerShape(3.dp))
                                    .clickable(onClickLabel = cell?.optJSONArray("hint")?.text(i)) { desk.act("quote", "kind" to kind, "strike" to row.getDouble("strike"), "quantity" to q) }
                                    .padding(horizontal = 2.dp, vertical = 5.dp)
                                Text(cell?.optJSONArray("text")?.text(i) ?: "", Modifier.weight(1f).then(tap), fontSize = 12.sp, textAlign = TextAlign.End,
                                    color = color)
                            }
                        }
                    }
                }
            }
            if (spot >= rows.size) SpotLine()
            Text(c.text("sourceLine"), fontSize = 11.sp, color = dim, modifier = Modifier.padding(top = 8.dp))
        }
    }
}

/** ± strikes, All, Greeks and the Columns choice above the chain. */
@Composable
private fun ChainBar(set: JSONObject, openAtStart: Boolean, desk: Desk) {
    var columns by remember { mutableStateOf(openAtStart) }
    val all = set.on("allStrikes")
    val greeks = set.on("greeks")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        IconButton(enabled = set.on("canFewer"), onClick = { desk.act("strikes", "d" to -1) }) { Icon(Icons.Filled.Remove, w("options.fewer")) }
        Text(set.text("strikesText"), fontSize = 13.sp, color = if (all) dim else MaterialTheme.colorScheme.onSurface)
        IconButton(enabled = set.on("canMore"), onClick = { desk.act("strikes", "d" to 1) }) { Icon(Icons.Filled.Add, w("options.more")) }
        FilterChip(selected = all, onClick = { desk.act("allStrikes", "on" to !all) }, label = { Text(set.text("allStrikesText")) })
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
                for (col in set.list("columns")) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = col.on("on"), enabled = col.enabled, onCheckedChange = { desk.act("column", "key" to col.text("key"), "on" to it) })
                        Text(col.text("title"))
                    }
                }
                HorizontalDivider(Modifier.padding(vertical = 6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(checked = set.on("twoSided"), onCheckedChange = { desk.act("twoSided", "on" to it) })
                    Text(w("options.twoSided"))
                }
                Text(w("options.emptyColumns"), fontSize = 12.sp, color = dim)
            }
        },
    )
}

/** Saved (load or delete), and with legs Save… (`save`: what it asks) and Clear, as the builder's header on the Mac and iPhone. */
@Composable
private fun SavedStrategies(saved: List<JSONObject>, save: JSONObject?, menu: Boolean, setMenu: (Boolean) -> Unit, desk: Desk) {
    var saving by remember { mutableStateOf<JSONObject?>(null) }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            OutlinedButton(onClick = { setMenu(true) }) { Text(w("options.saved")) }
            DropdownMenu(menu, { setMenu(false) }) {
                if (saved.isEmpty()) DropdownMenuItem(text = { Text(w("options.noSaved")) }, onClick = {}, enabled = false)
                for (st in saved) {
                    val id = "id" to st.text("id")
                    DropdownMenuItem(text = { Text(st.text("label")) }, onClick = { setMenu(false); desk.act("load", id) },
                        trailingIcon = { IconButton(onClick = { desk.act("delete", id) }) { Icon(Icons.Filled.Delete, w("delete")) } })
                }
            }
        }
        if (save != null) {
            Button(onClick = { saving = save }) { Text(w("options.save")) }
            OutlinedButton(onClick = { desk.act("clear") }) { Text(w("options.clear")) }
        }
    }
    saving?.let { q -> NameDialog(q, { saving = null }) { desk.act(q.text("op"), "name" to it) } }
}

/** Fingers on the payoff chart, sent to the core as they move. Moves short of the system's own slop are left for the double tap. */
private suspend fun PointerInputScope.payoffGestures(density: Float, desk: Desk) {
    fun dp(px: Float) = (px / density).toDouble()
    fun send(phase: String, at: Offset, vararg more: Pair<String, Any?>) { desk.act("pointer", "phase" to phase, "x" to dp(at.x), "y" to dp(at.y), "touch" to true, *more) }
    awaitEachGesture {
        // (The double tap has taken it already.)
        val down = awaitFirstDown(requireUnconsumed = false).position
        var last = down
        var moved = false
        var pinched = false
        send("down", down)
        do {
            val e = awaitPointerEvent()
            val on = e.changes.filter { it.pressed }.map { it.position }
            on.firstOrNull()?.let { last = it }
            moved = moved || on.size > 1 || (last - down).getDistance() >= viewConfiguration.touchSlop
            if (on.size > 1) send("pinch", last, "fingers" to JSONArray(on.take(2).map { JSONArray(listOf(dp(it.x), dp(it.y))) }))
            else {
                if (pinched) send("pinchEnd", last)
                if (on.isNotEmpty() && moved) send("move", last)
            }
            pinched = on.size > 1
            if (moved) e.changes.forEach { it.consume() }
        } while (on.isNotEmpty())
        send("up", last)
    }
}
