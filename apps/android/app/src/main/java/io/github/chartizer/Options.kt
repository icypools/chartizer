package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

// The Options sheet (OptionsView on the phone): Chain (calls | strike | puts with the phone's columns; tap a bid to
// sell, an ask to buy) and Strategy (presets, legs, the payoff chart with days and IV sliders, stats). What it shows, its
// words and every edit come from the core's optionsView call.

private fun optColor(h: String) = Color(android.graphics.Color.parseColor(h))

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OptionsSheet(model: ChartModel, demo: Boolean, startPreset: String?, columnsHook: Boolean = false, saveHook: String? = null, zoomHook: Double? = null, presetsHook: Boolean = false, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    // The chart's symbol; the title switches it in place (the chart follows), and a saved strategy of another
    // symbol switches to it and opens there.
    val symbol = panelSymbol(model)
    var carry by remember { mutableStateOf<JSONObject?>(startPreset?.let { JSONObject().put("preset", it) }) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        key(symbol) {
            OptionsBody(model, demo, symbol, carry, columnsHook, saveHook, zoomHook, presetsHook) { sym, st ->
                carry = st
                scope.launch { model.load(sym, null, demo) }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OptionsBody(model: ChartModel, demo: Boolean, symbol: String, startStrategy: JSONObject?, columnsHook: Boolean, saveHook: String?, zoomHook: Double?, presetsHook: Boolean, switchTo: (String, JSONObject?) -> Unit) {
    var expiry by remember { mutableStateOf<Double?>(null) }
    var strategy by remember { mutableStateOf<JSONObject?>(startStrategy) }
    var days by remember { mutableFloatStateOf(0f) }
    var ivShift by remember { mutableFloatStateOf(0f) }
    var hoverX by remember { mutableStateOf<Float?>(null) }
    var width by remember { mutableIntStateOf(0) }
    var tab by remember { mutableIntStateOf(if (startStrategy != null) 1 else 0) }
    var v by remember { mutableStateOf<JSONObject?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var presetMenu by remember { mutableStateOf(presetsHook) }
    // Changes to the legs the core hasn't answered yet, and whether to ask the source again (Reload).
    var edits by remember { mutableStateOf(listOf<JSONObject>()) }
    var reload by remember { mutableIntStateOf(0) }
    var reloaded by remember { mutableIntStateOf(0) }
    fun edit(o: JSONObject) { edits = edits + o }
    fun show(st: JSONObject?) { edits = emptyList(); strategy = st }
    // The chain's columns, strikes and two-sided filter (prefs.json, the phone's keys); Greeks swaps the columns for
    // the greeks while on (not saved), as on the iPhone.
    var prefsTick by remember { mutableIntStateOf(0) }
    var greeks by remember { mutableStateOf(false) }
    val chainOpts = remember(prefsTick, greeks) { chainOptions(model, greeks) }
    LaunchedEffect(expiry, strategy, days, ivShift, hoverX, width, chainOpts.toString(), edits, reload) {
        if (width == 0) return@LaunchedEffect
        val sent = edits
        val again = reload
        val r = Ci.io {
            val o = JSONObject().put("fn", "optionsView").put("phone", true).put("edits", JSONArray(sent)).put("reload", again != reloaded).put("symbol", symbol).put("demo", demo).put("dark", model.dark)
                .put("w", width).put("h", 240).put("daysForward", days.toDouble()).put("ivShift", ivShift / 100.0)
                .put("columns", chainOpts.getJSONArray("columns")).put("strikes", chainOpts.getInt("strikes"))
                .put("allStrikes", chainOpts.getBoolean("allStrikes")).put("twoSidedOnly", chainOpts.getBoolean("twoSidedOnly"))
            expiry?.let { o.put("expiry", it) }
            strategy?.let { o.put("strategy", it) }
            hoverX?.let { o.put("hover", it.toDouble()) }
            call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }
        }
        reloaded = again
        if (r == null || r.has("error")) { v = r; error = r?.optString("error") ?: "" }
        else {
            v = r
            error = null
            // The core's strategy, edited: a preset becomes its legs.
            val next = r.optJSONObject("state")
            if (next?.toString() != strategy?.toString()) strategy = next
            if (sent.isNotEmpty()) edits = edits.drop(sent.size)
            // The builder AI control and Saved / Save… see is the one shown here.
            val set = r.optJSONObject("strategy")?.takeIf { next != null }?.let {
                JSONObject().put("strategy", JSONObject(it.toString()).put("view", next?.opt("view") ?: JSONObject.NULL))
                    .put("spot", r.optDouble("underlying")).put("daysForward", days.toDouble()).put("ivShift", ivShift / 100.0)
            }
            call(JSONObject().put("fn", "optionsBuilder").put("set", set ?: JSONObject.NULL))
        }
    }
    val density = LocalDensity.current.density
    run {
        Column(Modifier.padding(horizontal = 12.dp).padding(bottom = 16.dp).fillMaxHeight(0.95f)) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val w = (constraints.maxWidth / density).toInt()
                LaunchedEffect(w) { width = w }
            }
            val m = v
            val c = m?.optJSONObject("chain")
            val words = m?.optJSONObject("words") ?: JSONObject()
            fun w(k: String) = words.optString(k)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) {
                    PanelSymbolSwitcher(model, symbol, onPick = { switchTo(it, null) }) {
                        TickerLogo(symbol, 28.dp)
                        Text(m?.optString("title")?.ifEmpty { null } ?: Core.take(Core.lib.cz_display(symbol)) ?: symbol, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                    }
                }
                IconButton(onClick = { reload++ }) { Icon(Icons.Filled.Refresh, w("reload")) }
            }
            m?.optString("subtitle")?.takeIf { it.isNotEmpty() }?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 13.sp) }
            Spacer(Modifier.height(8.dp))
            when {
                error != null -> Text(error ?: "", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
                m == null -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                else -> {
                    // Expiry chips (none for a future, which has no chain).
                    val exps = c?.optJSONArray("expiries") ?: JSONArray()
                    if (exps.length() > 0) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (i in 0 until exps.length()) {
                            val e = exps.getJSONObject(i)
                            FilterChip(selected = e.optBoolean("selected"), onClick = { expiry = e.getDouble("t") },
                                label = { Text("${e.optString("label")} · ${e.optString("dteText")}", fontSize = 12.sp) })
                        }
                    }
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
                        listOf(w("chain"), "${w("strategy")} (${m.optJSONObject("strategy")?.optJSONArray("legs")?.length() ?: 0})").forEachIndexed { i, t ->
                            SegmentedButton(selected = tab == i, onClick = { tab = i }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(t) }
                        }
                    }
                    if (tab == 0 && c == null) Text(m.optString("note"), color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
                    else if (tab == 0 && c != null) {
                        ChainBar(model, words, m.optJSONObject("columnsCatalog") ?: JSONObject(), chainOpts, greeks, { greeks = it }, columnsHook) { prefsTick++ }
                        Chain(c, words, dark = model.dark, all = chainOpts.getBoolean("allStrikes"), ::edit)
                    }
                    else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box {
                            OutlinedButton(onClick = { presetMenu = true }) { Text(w("strategies")) }
                            DropdownMenu(presetMenu, { presetMenu = false }) {
                                val groups = m.optJSONArray("presets") ?: JSONArray()
                                if (presetsHook) LaunchedEffect(Unit) { android.util.Log.i("Chartizer", "strategy presets: " + (0 until groups.length()).sumOf { groups.getJSONObject(it).getJSONArray("presets").length() }) }
                                for (g in 0 until groups.length()) {
                                    val grp = groups.getJSONObject(g)
                                    Text(grp.optString("group"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                                    val ps = grp.getJSONArray("presets")
                                    for (k in 0 until ps.length()) {
                                        val name = ps.getJSONObject(k).optString("name")
                                        DropdownMenuItem(text = {
                                            Column {
                                                Text(name)
                                                Text(ps.getJSONObject(k).optString("blurb"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                            }
                                        }, onClick = { presetMenu = false; days = 0f; show(JSONObject().put("preset", name)) })
                                    }
                                }
                            }
                        }
                        Box {
                            var addMenu by remember { mutableStateOf(false) }
                            OutlinedButton(onClick = { addMenu = true }) { Text(w("addLeg")) }
                            DropdownMenu(addMenu, { addMenu = false }) {
                                val items = words.optJSONArray("addLegItems") ?: JSONArray()
                                for (k in 0 until items.length()) {
                                    val it = items.getJSONArray(k)
                                    DropdownMenuItem(text = { Text(it.getString(1)) }, onClick = { addMenu = false; edit(JSONObject().put("op", "add").put("id", it.getString(0))) })
                                }
                            }
                        }
                        }
                        SavedStrategies(model, words, demo, m.optJSONObject("strategy"), saveHook,
                            onLoad = { sym, st -> days = 0f; if (sym.isEmpty() || sym.equals(symbol, ignoreCase = true)) show(st) else switchTo(sym, st) },
                            onClear = { edit(JSONObject().put("op", "clear")) })
                        val pay = m.optJSONObject("payoff")
                        val legs = m.optJSONObject("strategy")?.optJSONArray("legs") ?: JSONArray()
                        if (pay == null) Text(w("empty"), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        else Text(m.optJSONObject("strategy")?.optString("title") ?: "", style = MaterialTheme.typography.titleMedium)
                        for (i in 0 until legs.length()) Leg(i, legs.getJSONObject(i), words, ::edit)
                        if (pay != null) {
                            // Drag to pan, pinch to zoom, drag along the price axis (below) to zoom or the P&L axis (left)
                            // to stretch; a tap reads the P&L at that price, a double tap fits it again (PayoffChart).
                            // The zoom is the strategy's ("view"), saved with it.
                            val payNow by rememberUpdatedState(pay)
                            val strategyNow by rememberUpdatedState(strategy)
                            fun setView(v: JSONObject?) {
                                val s = strategyNow ?: return
                                strategy = JSONObject(s.toString()).apply { if (v == null) remove("view") else put("view", v) }
                            }
                            Canvas(Modifier.fillMaxWidth().height(240.dp)
                                .pointerInput(Unit) { payoffGestures(density, { payNow }, { strategyNow?.optJSONObject("view") }, { hoverX = it }, ::setView) }
                                .pointerInput(Unit) { detectTapGestures(onDoubleTap = { setView(null) }) }
                            ) { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, pay.optString("ops"), density) } }
                            // Debug hook: zoom=<factor> zooms the payoff around the spot once.
                            var zoomed by remember { mutableStateOf(false) }
                            LaunchedEffect(pay.optDouble("spot")) {
                                if (zoomHook == null || zoomed) return@LaunchedEffect
                                zoomed = true
                                val pr = pay.optJSONArray("priceRange") ?: return@LaunchedEffect
                                payoffOp(JSONObject().put("op", "zoom").put("factor", zoomHook).put("price", pay.optDouble("spot")),
                                    JSONObject().put("lo", pr.optDouble(0)).put("hi", pr.optDouble(1)), pay.optDouble("spot"))?.let { setView(it) }
                            }
                            if (strategy?.has("view") == true) Text("Zoomed: double tap to fit", fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text("${w("date")}  ${pay.optString("dateLabel")}", fontSize = 12.sp)
                            Slider(days, { days = Math.round(it).toFloat() }, valueRange = 0f..maxOf(1f, pay.optDouble("maxDays", 30.0).toFloat()))
                            Text("${w("ivChange")}  ${pay.optString("ivShiftText")}", fontSize = 12.sp)
                            Slider(ivShift, { ivShift = Math.round(it).toFloat() }, valueRange = -50f..50f)
                            val rows = pay.optJSONArray("rows") ?: JSONArray()
                            for (r in 0 until (rows.length() + 2) / 3) {
                                Row(Modifier.fillMaxWidth()) {
                                    for (k in 0..2) {
                                        val i = r * 3 + k
                                        Column(Modifier.weight(1f)) {
                                            if (i < rows.length()) {
                                                Text(rows.getJSONArray(i).getString(0), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                                Text(rows.getJSONArray(i).getString(1), fontWeight = FontWeight.SemiBold,
                                                    color = if (rows.getJSONArray(i).isNull(2)) Color.Unspecified else optColor(rows.getJSONArray(i).getString(2)))
                                            }
                                        }
                                    }
                                }
                            }
                            Text(pay.optString("note"), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
    }
}

/** One leg: − quantity +, what it is, its strike and expiry (from what the chain lists), then its price and IV to type. */
@Composable
private fun Leg(i: Int, l: JSONObject, words: JSONObject, edit: (JSONObject) -> Unit) {
    fun send(op: String, key: String, v: Any) = edit(JSONObject().put("op", op).put("i", i).put(key, v))
    val option = l.optString("kind") != "U"
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { send("bump", "d", -1) }) { Icon(Icons.Filled.Remove, words.optString("fewer")) }
            Text(l.optString("quantityText"), color = optColor(l.optString("quantityColor")), fontWeight = FontWeight.SemiBold)
            IconButton(onClick = { send("bump", "d", 1) }) { Icon(Icons.Filled.Add, words.optString("more")) }
            Text(l.optString("kindName"))
            Spacer(Modifier.weight(1f))
            if (option) {
                LegMenu(l, "strikes", l.optString("strikeText"), words.optString("strikeHint")) { send("strike", "v", it) }
                LegMenu(l, "expiries", l.optString("expiryLabel"), words.optString("expiryHint")) { send("expiry", "v", it) }
            }
            IconButton(onClick = { edit(JSONObject().put("op", "remove").put("i", i)) }) { Icon(Icons.Filled.Delete, words.optString("removeLeg")) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            LegField(words.optString("price"), "%.2f".format(java.util.Locale.US, l.optDouble("price")), "", Modifier.weight(1f)) { send("price", "v", it) }
            if (option) LegField(words.optString("iv"), "%.1f".format(java.util.Locale.US, l.optDouble("iv") * 100), "%", Modifier.weight(1f)) { send("iv", "v", it) }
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

/** A number to type in: applied with Done or on leaving the field. */
@Composable
private fun LegField(title: String, value: String, unit: String, modifier: Modifier, set: (Double) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    var had by remember { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    fun commit() {
        if (text == value) return
        val v = text.trim().replace(',', '.').toDoubleOrNull()
        if (v == null) text = value else set(v)
    }
    OutlinedTextField(text, { text = it }, modifier.onFocusChanged { if (had && !it.isFocused) commit(); had = it.isFocused }, label = { Text(title) }, singleLine = true,
        suffix = if (unit.isEmpty()) null else ({ Text(unit) }),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }))
}

@Composable
private fun Chain(c: JSONObject, words: JSONObject, dark: Boolean, all: Boolean, edit: (JSONObject) -> Unit) {
    val cols = c.optJSONArray("columns") ?: JSONArray()
    val n = cols.length()
    val tint = optColor(c.optString(if (dark) "itmTintDark" else "itmTint"))
    val held = optColor(c.optString("accent")).copy(alpha = 0.22f)
    val accent = optColor(c.optString("accent"))
    val rows = c.optJSONArray("rows") ?: JSONArray()
    val spot = c.optInt("spotIndex")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    // Opens at the money, again on another expiry or with all strikes.
    val scroll = rememberScrollState()
    LaunchedEffect(c.optJSONObject("expiry")?.optDouble("t"), all, scroll.maxValue > 0) {
        val max = scroll.maxValue
        if (rows.length() > 0 && max > 0 && max < Int.MAX_VALUE) {
            val total = max + scroll.viewportSize
            scroll.scrollTo((total * (spot + 2) / (rows.length() + 3) - scroll.viewportSize / 2).coerceIn(0, max))
        }
    }
    Column(Modifier.verticalScroll(scroll)) {
        Row {
            Text(words.optString("calls"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Spacer(Modifier.width(72.dp))
            Text(words.optString("puts"), Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        }
        Row {
            Row(Modifier.weight(1f)) { for (i in 0 until n) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
            Text(words.optString("strike"), Modifier.width(72.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Row(Modifier.weight(1f)) { for (i in n - 1 downTo 0) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
        }
        for (k in 0 until rows.length()) {
            val row = rows.getJSONObject(k)
            if (k == spot) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 2.dp)) {
                    HorizontalDivider(Modifier.weight(1f), color = accent)
                    Text("  ${c.optString("spotText")}  ", fontSize = 11.sp, color = accent)
                    HorizontalDivider(Modifier.weight(1f), color = accent)
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                for ((side, kind) in listOf("call" to "C", "put" to "P")) {
                    if (side == "put") Text(row.optString("strikeText"), Modifier.width(72.dp), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center, color = if (row.optBoolean("atm")) accent else MaterialTheme.colorScheme.onSurface)
                    val cell = row.optJSONObject(side)
                    val itm = row.optBoolean(if (side == "call") "callItm" else "putItm")
                    val bg = when { cell?.optBoolean("inStrategy") == true -> held; itm -> tint; else -> Color.Transparent }
                    val order = if (side == "call") (0 until n) else (n - 1 downTo 0)
                    Row(
                        Modifier.weight(1f).background(bg),
                    ) {
                        for (i in order) {
                            val col = cols.getJSONObject(i)
                            val key = col.optString("key")
                            // A bid sells one, an ask buys one.
                            val q = if (cell == null || col.isNull("tap")) 0 else col.optInt("tap")
                            val color = optColor(col.optString("tapColor", "#089981"))
                            val tap = if (q == 0) Modifier.padding(vertical = 5.dp) else Modifier.padding(horizontal = 1.dp).background(color.copy(alpha = 0.08f), RoundedCornerShape(3.dp))
                                .clickable(onClickLabel = cell?.optString(if (q > 0) "buyHint" else "sellHint")) { edit(JSONObject().put("op", "quote").put("kind", kind).put("strike", row.getDouble("strike")).put("quantity", q)) }
                                .padding(horizontal = 2.dp, vertical = 5.dp)
                            Text(cell?.optJSONObject("text")?.optString(key) ?: "", Modifier.weight(1f).then(tap), fontSize = 12.sp, textAlign = TextAlign.End,
                                color = when { q != 0 -> color; key == "change" && cell != null -> optColor(cell.optString("changeColor")); else -> MaterialTheme.colorScheme.onSurface })
                        }
                    }
                }
            }
        }
        Text(c.optString("sourceLine"), fontSize = 11.sp, color = dim, modifier = Modifier.padding(top = 8.dp))
    }
}

// MARK: - Chain options (OptionsState: columns, strikes, all strikes, two-sided only; prefs.json, the phone's keys)

private fun prefStrings(v: Any?): List<String>? = (v as? JSONArray)?.let { a -> List(a.length()) { a.optString(it) } }?.takeIf { it.isNotEmpty() }

/** `{columns, strikes, allStrikes, twoSidedOnly}` for optionsView, from prefs.json over the shipped defaults. */
private fun chainOptions(model: ChartModel, greeks: Boolean): JSONObject {
    val cols = if (greeks) prefStrings(shipped("optionColumnsPhoneGreeks")) else prefStrings(model.rawPref("options.columns.phone")) ?: prefStrings(shipped("optionColumnsPhone"))
    return JSONObject().put("columns", JSONArray(cols ?: listOf("delta", "bid", "ask")))
        .put("strikes", (model.rawPref("options.strikes") as? Number)?.toInt() ?: (shipped("optionStrikes") as? Number)?.toInt() ?: 15)
        .put("allStrikes", model.rawPref("options.allStrikes") as? Boolean ?: shipped("optionAllStrikes") as? Boolean ?: false)
        .put("twoSidedOnly", model.rawPref("options.twoSided") as? Boolean ?: shipped("optionTwoSidedOnly") as? Boolean ?: false)
}

/** ± strikes, All, Greeks and the Columns choice above the chain. */
@Composable
private fun ChainBar(model: ChartModel, words: JSONObject, catalog: JSONObject, opts: JSONObject, greeks: Boolean, setGreeks: (Boolean) -> Unit, openAtStart: Boolean, changed: () -> Unit) {
    var columns by remember { mutableStateOf(openAtStart) }
    val n = opts.getInt("strikes")
    val all = opts.getBoolean("allStrikes")
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        IconButton(enabled = !all && n > 3, onClick = { model.setRawPref("options.strikes", maxOf(3, n - 1)); changed() }) { Icon(Icons.Filled.Remove, words.optString("fewer")) }
        Text(words.optString("strikesShown"), fontSize = 13.sp, color = if (all) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
        IconButton(enabled = !all && n < 60, onClick = { model.setRawPref("options.strikes", minOf(60, n + 1)); changed() }) { Icon(Icons.Filled.Add, words.optString("more")) }
        FilterChip(selected = all, onClick = { model.setRawPref("options.allStrikes", !all); changed() }, label = { Text(words.optString("allStrikes")) })
        FilterChip(selected = greeks, onClick = { setGreeks(!greeks) }, label = { Text(words.optString("greeks")) })
        IconButton(onClick = { columns = true }) { Icon(Icons.Filled.TableChart, words.optString("columnsHint")) }
    }
    if (columns) {
        val list = catalog.optJSONArray("all") ?: JSONArray()
        val shown = prefStrings(model.rawPref("options.columns.phone")) ?: prefStrings(catalog.opt("defaultsPhone")) ?: emptyList()
        AlertDialog(
            onDismissRequest = { columns = false },
            confirmButton = { TextButton(onClick = { columns = false }) { Text(words.optString("done")) } },
            dismissButton = {
                TextButton(onClick = {
                    for (k in listOf("options.columns.phone", "options.strikes", "options.allStrikes", "options.twoSided", "options.strategyWidth")) model.setRawPref(k, null)
                    changed()
                }) { Text(words.optString("reset")) }
            },
            title = { Text(words.optString("columnsTitle")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    val keys = List(list.length()) { list.getJSONObject(it).optString("key") }
                    for (i in 0 until list.length()) {
                        val col = list.getJSONObject(i)
                        val key = col.optString("key")
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(checked = key in shown, onCheckedChange = { on ->
                                val next = keys.filter { k -> if (k == key) on else k in shown }
                                if (next.isNotEmpty()) { model.setRawPref("options.columns.phone", JSONArray(next)); changed() }
                            })
                            Text(col.optString("title"))
                        }
                    }
                    HorizontalDivider(Modifier.padding(vertical = 6.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(checked = opts.getBoolean("twoSidedOnly"), onCheckedChange = { model.setRawPref("options.twoSided", it); changed() })
                        Text(words.optString("twoSided"))
                    }
                    Text(words.optString("emptyColumns"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }
}

// MARK: - Saved strategies (strategies.json, synced; StrategiesFile)

private fun ChartModel.strategiesFile() = java.io.File(filesDir, "strategies.json")

/** The Saved menu's rows: `{name, id, label}` each. */
private fun ChartModel.savedStrategies(): JSONArray =
    call(JSONObject().put("fn", "savedStrategies").put("text", strategiesFile().takeIf { it.exists() }?.let(::readUser) ?: ""))
        ?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONArray("items") ?: JSONArray()

/** save_strategy, load_strategy or delete_strategy on strategies.json (AI control's commands, the same on every app). */
private fun ChartModel.strategyCommand(command: String, name: String, demo: Boolean): Boolean {
    val state = JSONObject().put("strategies", strategiesFile().takeIf { it.exists() }?.let(::readUser) ?: "").put("demo", demo).put("shellUndo", true)
    val r = Core.take(Core.lib.cz_control(null, JSONObject().put("command", command).put("args", JSONObject().put("name", name)).put("state", state).toString()))
        ?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return false
    r.optJSONObject("changes")?.optString("strategies")?.takeIf { it.isNotEmpty() }?.let { writeUser(strategiesFile(), it) }
    return r.optBoolean("ok")
}

/** The strategy the builder holds after load_strategy, as optionsView takes one, with its symbol. */
private fun builderStrategy(): Pair<String, JSONObject>? {
    val st = call(JSONObject().put("fn", "optionsBuilder"))?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONObject("strategy") ?: return null
    return st.optString("symbol") to JSONObject().put("name", st.optString("name")).put("legs", st.optJSONArray("legs") ?: JSONArray()).put("view", st.opt("view") ?: JSONObject.NULL)
}

/** Saved (load or delete), Save… and Clear, as the builder's header on the Mac and iPhone. */
@Composable
private fun SavedStrategies(model: ChartModel, words: JSONObject, demo: Boolean, shown: JSONObject?, saveHook: String?, onLoad: (String, JSONObject) -> Unit, onClear: () -> Unit) {
    val scope = rememberCoroutineScope()
    var menu by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var name by remember { mutableStateOf("") }
    var tick by remember { mutableIntStateOf(0) }
    val saved = remember(tick, menu) { model.savedStrategies() }
    val hasLegs = (shown?.optJSONArray("legs")?.length() ?: 0) > 0
    // Debug hook: save=<name> saves the strategy shown under that name, then opens Saved.
    var hookDone by remember { mutableStateOf(false) }
    LaunchedEffect(hasLegs) {
        if (saveHook == null || hookDone || !hasLegs || shown == null) return@LaunchedEffect
        hookDone = true
        model.strategyCommand("save_strategy", saveHook, demo)
        tick++
        menu = true
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            OutlinedButton(onClick = { menu = true }) { Text(words.optString("saved")) }
            DropdownMenu(menu, { menu = false }) {
                if (saved.length() == 0) DropdownMenuItem(text = { Text(words.optString("noSaved")) }, onClick = {}, enabled = false)
                for (i in 0 until saved.length()) {
                    val st = saved.getJSONObject(i)
                    val saved1 = st.optString("name")
                    DropdownMenuItem(text = { Text(st.optString("label")) }, onClick = {
                        menu = false
                        // Its chain may have to be fetched.
                        scope.launch { if (Ci.io { model.strategyCommand("load_strategy", saved1, demo) }) builderStrategy()?.let { (sym, s) -> onLoad(sym, s) } }
                    },
                        trailingIcon = {
                            IconButton(onClick = {
                                model.strategyCommand("delete_strategy", saved1, demo)
                                tick++
                            }) { Icon(Icons.Filled.Delete, words.optString("delete")) }
                        })
                }
            }
        }
        if (hasLegs) {
            Button(onClick = { name = shown?.optString("name") ?: ""; saving = true }) { Text(words.optString("save")) }
            OutlinedButton(onClick = onClear) { Text(words.optString("clear")) }
        }
    }
    if (saving && shown != null) AlertDialog(
        onDismissRequest = { saving = false },
        confirmButton = {
            TextButton(enabled = name.isNotBlank(), onClick = {
                saving = false
                model.strategyCommand("save_strategy", name.trim(), demo)
                tick++
            }) { Text(words.optString("saveOk")) }
        },
        dismissButton = { TextButton(onClick = { saving = false }) { Text(words.optString("cancel")) } },
        title = { Text(words.optString("saveTitle")) },
        text = {
            Column {
                OutlinedTextField(name, { name = it }, label = { Text(words.optString("saveName")) }, singleLine = true)
                Text(words.optString("saveNote"), fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    )
}

// MARK: - Payoff zoom (PayoffChart's gestures; the core's PayoffMath through swift.optPayoff)

private fun unhex(v: Any?): Double? = when (v) {
    is String -> if (v.length == 16) java.lang.Double.longBitsToDouble(java.lang.Long.parseUnsignedLong(v, 16)) else null
    is Number -> v.toDouble()
    else -> null
}

/** One gesture step: `{op, ...}` → the zoom as the strategy keeps it (`{lo, hi, pnlLo?, pnlHi?}`). */
private fun payoffOp(o: JSONObject, view: JSONObject, spot: Double): JSONObject? {
    val v = JSONObject().put("lo", view.getDouble("lo")).put("hi", view.getDouble("hi"))
        .put("pl", if (view.has("pnlLo")) view.getDouble("pnlLo") else JSONObject.NULL).put("ph", if (view.has("pnlHi")) view.getDouble("pnlHi") else JSONObject.NULL)
    val r = call(o.put("fn", "swift.optPayoff").put("view", v).put("spot", spot))?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONObject("view") ?: return null
    return JSONObject().put("lo", unhex(r.opt("lo")) ?: return null).put("hi", unhex(r.opt("hi")) ?: return null).apply {
        unhex(r.opt("pl"))?.let { put("pnlLo", it) }
        unhex(r.opt("ph"))?.let { put("pnlHi", it) }
    }
}

private suspend fun PointerInputScope.payoffGestures(density: Float, pay: () -> JSONObject?, saved: () -> JSONObject?, hover: (Float?) -> Unit, setView: (JSONObject?) -> Unit) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val p = pay() ?: return@awaitEachGesture
        val rect = p.optJSONArray("rect") ?: return@awaitEachGesture
        val (rx, ry, rw, rh) = List(4) { rect.optDouble(it) }
        val pr = p.optJSONArray("priceRange") ?: return@awaitEachGesture
        val start = saved() ?: JSONObject().put("lo", pr.optDouble(0)).put("hi", pr.optDouble(1))
        val spot = p.optDouble("spot")
        val pnl = p.optJSONArray("pnlRange")
        val x0 = down.position.x / density
        val y0 = down.position.y / density
        val mode = when { x0 < rx -> "pnlAxis"; y0 > ry + rh -> "priceAxis"; else -> "pan" }
        var moved = false
        var pinch0: Float? = null
        var fraction = 0.0
        while (true) {
            val e = awaitPointerEvent()
            val ps = e.changes.filter { it.pressed }
            if (ps.isEmpty()) break
            if (ps.size >= 2 || pinch0 != null) {
                if (ps.size < 2) continue
                val dist = (ps[0].position - ps[1].position).getDistance()
                if (pinch0 == null) {
                    pinch0 = dist
                    fraction = (((ps[0].position.x + ps[1].position.x) / 2 / density - rx) / maxOf(rw, 1.0)).coerceIn(0.0, 1.0)
                }
                moved = true
                payoffOp(JSONObject().put("op", "pinch").put("m", (dist / maxOf(pinch0, 1f)).toDouble()).put("fraction", fraction), start, spot)?.let(setView)
            } else {
                val d: Offset = ps[0].position - down.position
                if (!moved && d.getDistance() < viewConfiguration.touchSlop) continue
                if (!moved) hover(null)
                moved = true
                val dx = d.x / density.toDouble()
                val dy = d.y / density.toDouble()
                val o = when (mode) {
                    "pan" -> JSONObject().put("op", "drag").put("dx", dx / maxOf(rw, 1.0)).put("dy", dy / maxOf(rh, 1.0))
                    "priceAxis" -> JSONObject().put("op", "priceAxis").put("dx", dx)
                    else -> JSONObject().put("op", "pnlAxis").put("dy", dy).put("lo", pnl?.optDouble(0) ?: 0.0).put("hi", pnl?.optDouble(1) ?: 0.0)
                }
                payoffOp(o, start, spot)?.let(setView)
            }
            e.changes.forEach { it.consume() }
        }
        if (!moved) hover(down.position.x / density)
    }
}
