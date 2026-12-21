package io.github.chartizer

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

// The Options sheet (OptionsView on the phone): Chain (calls | strike | puts with the phone's columns; tap a side to
// buy, long-press to sell) and Strategy (presets, legs, the payoff chart with days and IV sliders, stats). Everything
// comes from the core's optionsView call.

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

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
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
    // The chain's columns, strikes and two-sided filter (prefs.json, the phone's keys); Greeks swaps the columns for
    // the greeks while on (not saved), as on the iPhone.
    var prefsTick by remember { mutableIntStateOf(0) }
    var greeks by remember { mutableStateOf(false) }
    val chainOpts = remember(prefsTick, greeks) { chainOptions(model, greeks) }
    LaunchedEffect(expiry, strategy, days, ivShift, hoverX, width, chainOpts.toString()) {
        if (width == 0) return@LaunchedEffect
        val r = Ci.io {
            val o = JSONObject().put("fn", "optionsView").put("symbol", symbol).put("demo", demo).put("dark", model.dark)
                .put("w", width).put("h", 240).put("daysForward", days.toDouble()).put("ivShift", ivShift / 100.0)
                .put("columns", chainOpts.getJSONArray("columns")).put("strikes", chainOpts.getInt("strikes"))
                .put("allStrikes", chainOpts.getBoolean("allStrikes")).put("twoSidedOnly", chainOpts.getBoolean("twoSidedOnly"))
            expiry?.let { o.put("expiry", it) }
            strategy?.let { o.put("strategy", it) }
            hoverX?.let { o.put("hover", it.toDouble()) }
            call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }
        }
        if (r == null || r.has("error")) { if (v == null) error = r?.optString("error") ?: "No data" }
        else {
            v = r
            // A preset becomes its legs, so later edits keep them.
            r.optJSONObject("strategy")?.optJSONArray("legs")?.let { legs ->
                val out = JSONArray()
                for (i in 0 until legs.length()) {
                    val l = legs.getJSONObject(i)
                    out.put(JSONObject().put("kind", l.get("kind")).put("quantity", l.get("quantity")).put("strike", l.get("strike"))
                        .put("expiry", l.get("expiry")).put("price", l.get("price")).put("iv", l.get("iv")))
                }
                val next = JSONObject().put("name", r.getJSONObject("strategy").optString("name")).put("legs", out)
                strategy?.optJSONObject("view")?.let { next.put("view", it) }
                if (next.toString() != strategy?.toString()) strategy = next
            }
        }
    }
    fun addLeg(kind: String, q: Int, strike: Double, exp: Double?) {
        val s = strategy?.takeIf { it.has("legs") } ?: JSONObject().put("name", "Custom").put("legs", JSONArray())
        val legs = s.getJSONArray("legs")
        val out = JSONArray()
        var found = false
        for (i in 0 until legs.length()) {
            val l = legs.getJSONObject(i)
            if (l.optString("kind") == kind && l.optDouble("strike") == strike && (exp == null || l.optDouble("expiry") == exp)) {
                found = true
                val nq = l.optInt("quantity") + q
                if (nq != 0) out.put(JSONObject(l.toString()).put("quantity", nq))
            } else out.put(l)
        }
        if (!found) out.put(JSONObject().put("kind", kind).put("quantity", q).put("strike", strike).apply { exp?.let { put("expiry", it) } })
        strategy = JSONObject().put("name", s.optString("name", "Custom")).put("legs", out)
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
            PanelSymbolSwitcher(model, symbol, onPick = { switchTo(it, null) }) {
                TickerLogo(symbol, 28.dp)
                Text(c?.optString("title") ?: "Options", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            }
            if (c != null) Text("${c.optString("underlyingText")}  ·  ${c.optString("atmIvText")}", color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 13.sp)
            Spacer(Modifier.height(8.dp))
            when {
                m == null && error != null -> Text("No options for $symbol.\n$error", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
                m == null || c == null -> Box(Modifier.fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                else -> {
                    // Expiry chips.
                    val exps = c.optJSONArray("expiries") ?: JSONArray()
                    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (i in 0 until exps.length()) {
                            val e = exps.getJSONObject(i)
                            FilterChip(selected = e.optBoolean("selected"), onClick = { expiry = e.getDouble("t") },
                                label = { Text("${e.optString("label")} · ${e.optString("dteText")}", fontSize = 12.sp) })
                        }
                    }
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
                        listOf("Chain", "Strategy").forEachIndexed { i, t ->
                            SegmentedButton(selected = tab == i, onClick = { tab = i }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(t) }
                        }
                    }
                    if (tab == 0) {
                        ChainBar(model, m.optJSONObject("columnsCatalog") ?: JSONObject(), chainOpts, greeks, { greeks = it }, columnsHook) { prefsTick++ }
                        Chain(c, dark = model.dark) { kind, q, strike -> addLeg(kind, q, strike, c.optJSONObject("expiry")?.optDouble("t")) }
                    }
                    else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box {
                            OutlinedButton(onClick = { presetMenu = true }) { Text("Strategies") }
                            DropdownMenu(presetMenu, { presetMenu = false }) {
                                val groups = m.optJSONArray("presets") ?: JSONArray()
                                if (presetsHook) LaunchedEffect(Unit) { android.util.Log.i("Chartizer", "strategy presets: " + (0 until groups.length()).sumOf { groups.getJSONObject(it).getJSONArray("presets").length() }) }
                                for (g in 0 until groups.length()) {
                                    val grp = groups.getJSONObject(g)
                                    Text(grp.optString("group"), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp))
                                    val ps = grp.getJSONArray("presets")
                                    for (k in 0 until ps.length()) {
                                        val name = ps.getJSONObject(k).optString("name")
                                        DropdownMenuItem(text = { Text(name) }, onClick = { presetMenu = false; days = 0f; strategy = JSONObject().put("preset", name) })
                                    }
                                }
                            }
                        }
                        SavedStrategies(model, symbol, m.optJSONObject("strategy"), strategy?.optJSONObject("view"), saveHook,
                            onLoad = { sym, st -> days = 0f; if (sym.isEmpty() || sym.equals(symbol, ignoreCase = true)) strategy = st else switchTo(sym, st) },
                            onClear = { strategy = JSONObject().put("name", "Custom").put("legs", JSONArray()) })
                        val pay = m.optJSONObject("payoff")
                        val legs = m.optJSONObject("strategy")?.optJSONArray("legs") ?: JSONArray()
                        if (pay == null) Text("No strategy yet. Pick one from Strategies, or tap a call or put in the chain to buy it (long-press to sell).", color = MaterialTheme.colorScheme.onSurfaceVariant)
                        for (i in 0 until legs.length()) {
                            val l = legs.getJSONObject(i)
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(l.optString("quantityText"), Modifier.width(36.dp), color = optColor(l.optString("quantityColor")), fontWeight = FontWeight.SemiBold)
                                Column(Modifier.weight(1f)) {
                                    // Tap the strike or the expiry to move the leg: the strikes the chain shows, the
                                    // chain's expiries. The core prices the leg again (no price or IV sent).
                                    val opt = l.optString("kind") != "U"
                                    var pick by remember(i, legs.length()) { mutableStateOf("") }
                                    fun setLeg(key: String, v: Double) {
                                        val out = JSONArray()
                                        for (k in 0 until legs.length()) {
                                            val from = legs.getJSONObject(k)
                                            val o = JSONObject().put("kind", from.opt("kind")).put("quantity", from.opt("quantity")).put("strike", from.opt("strike")).put("expiry", from.opt("expiry"))
                                            if (k == i) o.put(key, v) else o.put("price", from.opt("price")).put("iv", from.opt("iv"))
                                            out.put(o)
                                        }
                                        strategy = JSONObject().put("name", m.optJSONObject("strategy")?.optString("name") ?: "Custom").put("legs", out)
                                    }
                                    Box {
                                        TextButton(onClick = { pick = "strike" }, enabled = opt, contentPadding = PaddingValues(0.dp)) {
                                            Text("${l.optString("kindName")} ${l.optString("strikeText")}", color = MaterialTheme.colorScheme.onSurface)
                                        }
                                        DropdownMenu(pick == "strike", { pick = "" }) {
                                            val rows = c.optJSONArray("rows") ?: JSONArray()
                                            for (k in 0 until rows.length()) {
                                                val r = rows.getJSONObject(k)
                                                DropdownMenuItem(text = { Text(r.optString("strikeText")) }, onClick = { pick = ""; setLeg("strike", r.optDouble("strike")) })
                                            }
                                        }
                                    }
                                    Box {
                                        TextButton(onClick = { pick = "expiry" }, enabled = opt, contentPadding = PaddingValues(0.dp)) {
                                            Text("${l.optString("expiryLabel")} · ${l.optString("priceText")}", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                        }
                                        DropdownMenu(pick == "expiry", { pick = "" }) {
                                            val es = c.optJSONArray("expiries") ?: JSONArray()
                                            for (k in 0 until es.length()) {
                                                val e = es.getJSONObject(k)
                                                DropdownMenuItem(text = { Text("${e.optString("label")} (${e.optString("dteText")})") }, onClick = { pick = ""; setLeg("expiry", e.optDouble("t")) })
                                            }
                                        }
                                    }
                                }
                                IconButton(onClick = {
                                    val s = strategy ?: return@IconButton
                                    val a = s.getJSONArray("legs"); val out = JSONArray()
                                    for (k in 0 until a.length()) if (k != i) out.put(a.get(k))
                                    strategy = JSONObject().put("name", s.optString("name")).put("legs", out)
                                }) { Icon(Icons.Filled.Delete, "Remove this leg") }
                            }
                        }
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
                            Text("P&L on ${pay.optString("dateLabel")} (orange)", fontSize = 12.sp)
                            Slider(days, { days = Math.round(it).toFloat() }, valueRange = 0f..maxOf(1f, pay.optDouble("maxDays", 30.0).toFloat()))
                            Text("IV shift ${pay.optString("ivShiftText")}", fontSize = 12.sp)
                            Slider(ivShift, { ivShift = Math.round(it).toFloat() }, valueRange = -50f..50f)
                            val rows = pay.optJSONArray("rows") ?: JSONArray()
                            for (r in 0 until (rows.length() + 2) / 3) {
                                Row(Modifier.fillMaxWidth()) {
                                    for (k in 0..2) {
                                        val i = r * 3 + k
                                        Column(Modifier.weight(1f)) {
                                            if (i < rows.length()) {
                                                Text(rows.getJSONArray(i).getString(0), fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                                Text(rows.getJSONArray(i).getString(1), fontWeight = FontWeight.SemiBold)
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

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Chain(c: JSONObject, dark: Boolean, add: (String, Int, Double) -> Unit) {
    val cols = c.optJSONArray("columns") ?: JSONArray()
    val n = cols.length()
    val tint = optColor(c.optString(if (dark) "itmTintDark" else "itmTint"))
    val held = optColor(c.optString("accent")).copy(alpha = 0.22f)
    val accent = optColor(c.optString("accent"))
    val rows = c.optJSONArray("rows") ?: JSONArray()
    val spot = c.optInt("spotIndex")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.verticalScroll(rememberScrollState())) {
        Row {
            Text("Calls", Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
            Spacer(Modifier.width(72.dp))
            Text("Puts", Modifier.weight(1f), fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        }
        Row {
            Row(Modifier.weight(1f)) { for (i in 0 until n) Text(cols.getJSONObject(i).optString("title"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = TextAlign.End) }
            Text("Strike", Modifier.width(72.dp), fontSize = 11.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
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
                        Modifier.weight(1f).background(bg).padding(vertical = 5.dp)
                            .then(if (cell != null) Modifier.combinedClickable(onClick = { add(kind, 1, row.getDouble("strike")) }, onLongClick = { add(kind, -1, row.getDouble("strike")) }) else Modifier),
                    ) {
                        for (i in order) {
                            val key = cols.getJSONObject(i).optString("key")
                            Text(cell?.optJSONObject("text")?.optString(key) ?: "", Modifier.weight(1f), fontSize = 12.sp, textAlign = TextAlign.End,
                                color = if (key == "delta") dim else MaterialTheme.colorScheme.onSurface)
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
private fun ChainBar(model: ChartModel, catalog: JSONObject, opts: JSONObject, greeks: Boolean, setGreeks: (Boolean) -> Unit, openAtStart: Boolean, changed: () -> Unit) {
    var columns by remember { mutableStateOf(openAtStart) }
    val n = opts.getInt("strikes")
    val all = opts.getBoolean("allStrikes")
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        TextButton(enabled = !all && n > 3, onClick = { model.setRawPref("options.strikes", maxOf(3, n - 1)); changed() }) { Text("−") }
        Text("±$n strikes", fontSize = 13.sp, color = if (all) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
        TextButton(enabled = !all && n < 60, onClick = { model.setRawPref("options.strikes", minOf(60, n + 1)); changed() }) { Text("+") }
        FilterChip(selected = all, onClick = { model.setRawPref("options.allStrikes", !all); changed() }, label = { Text("All") })
        FilterChip(selected = greeks, onClick = { setGreeks(!greeks) }, label = { Text("Greeks") })
        IconButton(onClick = { columns = true }) { Icon(Icons.Filled.TableChart, "Choose the columns, greeks included") }
    }
    if (columns) {
        val list = catalog.optJSONArray("all") ?: JSONArray()
        val shown = prefStrings(model.rawPref("options.columns.phone")) ?: prefStrings(catalog.opt("defaultsPhone")) ?: emptyList()
        AlertDialog(
            onDismissRequest = { columns = false },
            confirmButton = { TextButton(onClick = { columns = false }) { Text("Done") } },
            dismissButton = {
                TextButton(onClick = {
                    for (k in listOf("options.columns.phone", "options.strikes", "options.allStrikes", "options.twoSided", "options.strategyWidth")) model.setRawPref(k, null)
                    changed()
                }) { Text("Reset to Defaults") }
            },
            title = { Text("Columns (Each Side)") },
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
                        Text("Only strikes with both a call and a put")
                    }
                    Text("Empty columns (no volume or open interest from the source) are hidden.", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
        )
    }
}

// MARK: - Saved strategies (strategies.json, synced; StrategiesFile)

private fun ChartModel.strategiesFile() = java.io.File(filesDir, "strategies.json")

private fun ChartModel.savedStrategies(): JSONArray {
    val f = strategiesFile()
    if (!f.exists()) return JSONArray()
    val r = call(JSONObject().put("fn", "swift.strategiesLoad").put("text", readUser(f) ?: ""))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return JSONArray()
    return r.optString("text").takeIf { it.isNotEmpty() && it != "null" }?.let { runCatching { JSONArray(it) }.getOrNull() } ?: JSONArray()
}

private fun ChartModel.writeStrategies(list: JSONArray) {
    val r = call(JSONObject().put("fn", "swift.strategiesText").put("list", list))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return
    r.optString("text").takeIf { it.isNotEmpty() }?.let { writeUser(strategiesFile(), it) }
}

private fun isoNow(t: Long = System.currentTimeMillis() / 1000): String = java.time.Instant.ofEpochSecond(t).toString()

/** The strategy shown (optionsView's "strategy") as strategies.json keeps one, with its payoff zoom. */
private fun ChartModel.toSaved(st: JSONObject, view: JSONObject?): JSONObject {
    val legs = st.optJSONArray("legs") ?: JSONArray()
    val out = JSONArray()
    for (i in 0 until legs.length()) {
        val l = legs.getJSONObject(i)
        out.put(JSONObject().put("id", newId()).put("kind", l.optString("kind")).put("quantity", l.optInt("quantity")).put("strike", l.optDouble("strike"))
            .put("expiry", isoNow(l.optDouble("expiry").toLong())).put("price", l.optDouble("price")).put("iv", l.optDouble("iv")))
    }
    return JSONObject().put("id", newId()).put("name", st.optString("name")).put("symbol", st.optString("symbol")).put("legs", out)
        .put("multiplier", st.optDouble("multiplier", 100.0)).put("model", st.optString("model", "bsm")).put("rate", st.optDouble("rate"))
        .put("yield", st.optDouble("yield")).put("created", isoNow()).apply { view?.let { put("view", it) } }
}

/** A saved strategy as optionsView takes one: `{name, legs:[{kind, quantity, strike, expiry, price, iv}], view?}`. */
private fun fromSaved(s: JSONObject): JSONObject {
    val legs = s.optJSONArray("legs") ?: JSONArray()
    val out = JSONArray()
    for (i in 0 until legs.length()) {
        val l = legs.getJSONObject(i)
        val t = runCatching { java.time.Instant.parse(l.optString("expiry")).epochSecond.toDouble() }.getOrDefault(0.0)
        out.put(JSONObject().put("kind", l.optString("kind")).put("quantity", l.optInt("quantity")).put("strike", l.optDouble("strike"))
            .put("expiry", t).put("price", l.optDouble("price")).put("iv", l.optDouble("iv")))
    }
    return JSONObject().put("name", s.optString("name")).put("legs", out).apply { s.optJSONObject("view")?.let { put("view", it) } }
}

/** Saves under `name` (replacing the one with that name and symbol), as Store.saveStrategy. */
private fun save(model: ChartModel, shown: JSONObject, view: JSONObject?, name: String) {
    val r = call(JSONObject().put("fn", "swift.strategySave").put("list", model.savedStrategies()).put("strategy", model.toSaved(shown, view).toString())
        .put("name", name).put("created", isoNow()).put("id", model.newId()))?.let { runCatching { JSONObject(it) }.getOrNull() }
    r?.optString("list")?.let { runCatching { JSONArray(it) }.getOrNull() }?.let { model.writeStrategies(it) }
}

/** Saved (load or delete), Save… and Clear, as the builder's header on the Mac and iPhone. */
@Composable
private fun SavedStrategies(model: ChartModel, symbol: String, shown: JSONObject?, view: JSONObject?, saveHook: String?, onLoad: (String, JSONObject) -> Unit, onClear: () -> Unit) {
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
        save(model, shown, view, saveHook)
        tick++
        menu = true
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box {
            OutlinedButton(onClick = { menu = true }) { Text("Saved") }
            DropdownMenu(menu, { menu = false }) {
                if (saved.length() == 0) DropdownMenuItem(text = { Text("No saved strategies") }, onClick = {}, enabled = false)
                for (i in 0 until saved.length()) {
                    val st = saved.getJSONObject(i)
                    val sym = st.optString("symbol")
                    val first = fromSaved(st).optJSONArray("legs")?.let { l -> (0 until l.length()).map { l.getJSONObject(it).optDouble("expiry") }.filter { it > 0 }.minOrNull() }
                    val label = listOfNotNull(st.optString("name"), Core.take(Core.lib.cz_display(sym)) ?: sym,
                        first?.let { java.time.Instant.ofEpochSecond(it.toLong()).atZone(java.time.ZoneOffset.UTC).toLocalDate().let { d -> formatDate(d) } }).joinToString(" · ")
                    DropdownMenuItem(text = { Text(label) }, onClick = { menu = false; onLoad(sym, fromSaved(st)) },
                        trailingIcon = {
                            IconButton(onClick = {
                                val r = call(JSONObject().put("fn", "swift.strategyDelete").put("list", saved).put("id", st.optString("id")))?.let { runCatching { JSONObject(it) }.getOrNull() }
                                r?.optString("list")?.let { runCatching { JSONArray(it) }.getOrNull() }?.let { model.writeStrategies(it) }
                                tick++
                            }) { Icon(Icons.Filled.Delete, "Delete") }
                        })
                }
            }
        }
        if (hasLegs) {
            Button(onClick = { name = shown?.optString("name") ?: ""; saving = true }) { Text("Save…") }
            OutlinedButton(onClick = onClear) { Text("Clear") }
        }
    }
    if (saving && shown != null) AlertDialog(
        onDismissRequest = { saving = false },
        confirmButton = {
            TextButton(enabled = name.isNotBlank(), onClick = {
                saving = false
                save(model, shown, view, name.trim())
                tick++
            }) { Text("Save") }
        },
        dismissButton = { TextButton(onClick = { saving = false }) { Text("Cancel") } },
        title = { Text("Save Strategy") },
        text = {
            Column {
                OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true)
                Text("Saved on this device, in strategies.json (synced).", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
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
