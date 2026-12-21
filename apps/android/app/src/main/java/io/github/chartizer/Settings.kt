package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** Swatches for indicator and moving-average colors (Android has no system color picker). */
private val PALETTE = listOf(
    "#2962FF", "#00BCD4", "#089981", "#4CAF50", "#8BC34A", "#FFEB3B", "#FF9800", "#F23645",
    "#E91E63", "#9C27B0", "#673AB7", "#795548", "#9E9E9E", "#607D8B", "#212121", "#FFFFFF",
)

private fun parse(hex: String?): Color = runCatching { Color(android.graphics.Color.parseColor((hex ?: "#000000").take(7))) }.getOrDefault(Color.Black)

@Composable
private fun ColorChoice(hex: String?, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Box(Modifier.size(28.dp).clip(CircleShape).background(parse(hex)).border(1.dp, MaterialTheme.colorScheme.outline, CircleShape).clickable { open = true })
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            PALETTE.chunked(4).forEach { row ->
                Row(Modifier.padding(horizontal = 12.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    row.forEach { c ->
                        val sel = c.equals(hex?.take(7), ignoreCase = true)
                        Box(Modifier.size(36.dp).clip(CircleShape).background(parse(c))
                            .border(if (sel) 3.dp else 1.dp, if (sel) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant, CircleShape)
                            .clickable { open = false; onPick(c) })
                    }
                }
            }
        }
    }
}

@Composable
fun ColorChoicePublic(hex: String?, onPick: (String) -> Unit) = ColorChoice(hex, onPick)

/** A number field that reports valid values as they're typed. */
@Composable
private fun NumberField(label: String, value: Double, integer: Boolean, modifier: Modifier = Modifier, allowNegative: Boolean = false, onValue: (Double) -> Unit) {
    var text by remember(value) { mutableStateOf(if (integer) value.toLong().toString() else value.toString()) }
    OutlinedTextField(
        value = text, singleLine = true, label = { Text(label) }, modifier = modifier,
        keyboardOptions = KeyboardOptions(keyboardType = if (integer) KeyboardType.Number else KeyboardType.Decimal),
        isError = text.toDoubleOrNull()?.let { !allowNegative && it <= 0 } ?: true,
        onValueChange = { t -> text = t; t.toDoubleOrNull()?.takeIf { allowNegative || it > 0 }?.let { onValue(if (integer) Math.round(it).toDouble() else it) } },
    )
}

/** Indicator settings and the moving-average editor; edits are core commands, saved to chart.json. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChartSettingsSheet(model: ChartModel, initialPage: Int, only: String? = null, onDismiss: () -> Unit) {
    var page by remember { mutableIntStateOf(initialPage) }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        // One legend row's settings alone ("st:<id>", "ma"), as the Mac's popover.
        if (only == null) PrimaryTabRow(selectedTabIndex = page) {
            Tab(selected = page == 0, onClick = { page = 0 }, text = { Text("Indicators") })
            Tab(selected = page == 1, onClick = { page = 1 }, text = { Text("Moving Averages") })
        }
        Box(Modifier.fillMaxWidth().heightIn(min = 420.dp)) {
            if (page == 0) StudiesPage(model, only?.removePrefix("st:"), onDismiss) else AveragesPage(model)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StudiesPage(model: ChartModel, only: String? = null, onDismiss: () -> Unit = {}) {
    val list = if (only == null) model.studyInfo else JSONArray((0 until model.studyInfo.length()).map { model.studyInfo.getJSONObject(it) }.filter { it.optString("id") == only })
    // Its indicator removed, the sheet has nothing left to show.
    if (only != null && list.length() == 0) { LaunchedEffect(Unit) { onDismiss() }; return }
    // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
    val builtins = (0 until model.builtins.length()).map { model.builtins.getJSONObject(it) }.filter { only == null && it.optBoolean("on") }
    if (list.length() == 0 && builtins.isEmpty()) {
        Text("No indicators on the chart. Add them with the ƒ button; their inputs, colors and sources are set here.",
            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(24.dp))
        return
    }
    LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        items(builtins, key = { "builtin:" + it.getString("key") }) { b ->
            val key = b.getString("key")
            ElevatedCard {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(b.optString("title"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        IconButton(onClick = { model.removeSeries(key) }) { Icon(Icons.Filled.Delete, "Remove Indicator") }
                    }
                    Text(if (key == "ma") "Each average is set on the Moving Averages tab." else "Volume bars at the bottom of the price chart (removed, the price uses the space).",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Shown", modifier = Modifier.weight(1f))
                        Switch(checked = !b.optBoolean("hidden"), onCheckedChange = { model.setShown(key, it) })
                    }
                }
            }
        }
        items((0 until list.length()).map { list.getJSONObject(it) }, key = { it.getString("id") }) { st ->
            val id = st.getString("id")
            // The core's page (study_ui.rs): sections and rows in the Mac's order and words.
            val pg = remember(st.toString()) { model.command(JSONObject().put("cmd", "studyPage").put("id", id))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject() }
            ElevatedCard {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(pg.optString("title"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        IconButton(onClick = { model.cmd("removeStudy", "id" to id); model.afterSettingsChange() }) { Icon(Icons.Filled.Delete, pg.optString("remove")) }
                    }
                    val d = pg.optJSONObject("defaults") ?: JSONObject()
                    DefaultButtons(id, d, !d.isNull("mine"),
                        save = { model.setStudyDefaults(model.cmd("saveStudyDefault", "id" to id)) },
                        reset = { to ->
                            val r = model.cmd("resetStudy", "id" to id, "to" to to)
                            model.setStudyDefaults(r)
                            model.afterSettingsChange()
                            r?.let { JSONObject(it).optBoolean("saved") } == true
                        })
                    val sections = pg.optJSONArray("sections") ?: JSONArray()
                    for (k in 0 until sections.length()) {
                        val sec = sections.getJSONObject(k)
                        Text(sec.optString("title"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                        when (sec.optString("panel")) {
                            "profile" -> VolumeProfileRows(model, st, id)
                            "vwap" -> VwapRows(model, st, id)
                            "netVolume" -> NetVolumeRows(model, st, id)
                        }
                        val rows = sec.optJSONArray("rows") ?: JSONArray()
                        for (i in 0 until rows.length()) PageRow(model, id, rows.getJSONObject(i))
                    }
                    Text(pg.optString("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** One row of the core's page with Material controls; an edit goes back as the core's studyEdit. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PageRow(model: ChartModel, id: String, r: JSONObject) {
    fun send(value: Any?, field: String? = null) {
        model.command(JSONObject().put("cmd", "studyEdit").put("id", id).put("row", r.optString("id")).put("value", value ?: JSONObject.NULL).put("field", field ?: JSONObject.NULL))
        model.afterSettingsChange()
    }
    val label = r.optString("label")
    when (r.optString("kind")) {
        "number", "percent", "stepper" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val integer = r.optInt("digits") == 0
            NumberField(label, r.optDouble("value"), integer, Modifier.width(150.dp), allowNegative = r.optDouble("min") < 0) { v ->
                send(v.coerceIn(r.optDouble("min"), r.optDouble("max")))
            }
            if (!r.isNull("hint")) Text(r.optString("hint"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        "choice" -> OptionChoice(label, r.optJSONArray("options"), r.opt("value"), Modifier.width(220.dp)) { send(it) }
        "line" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Switch(checked = r.optBoolean("shown", true), onCheckedChange = { send(it, "shown") })
            ColorChoice(r.optString("color")) { send(it, "color") }
            Text(label, modifier = Modifier.weight(1f))
            if (r.optBoolean("sized", true)) NumberField("Width", r.optDouble("width", 1.2), false, Modifier.width(88.dp)) { send(it.coerceIn(r.optDouble("minWidth", 0.5), r.optDouble("maxWidth", 6.0)), "width") }
            if (r.optBoolean("dashable")) FilterChip(selected = r.optBoolean("dashed"), onClick = { send(!r.optBoolean("dashed"), "dashed") }, label = { Text("Dashed") })
        }
        "levels" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Switch(checked = r.optBoolean("shown", true), onCheckedChange = { send(it) })
            var text by remember(r.toString()) { mutableStateOf(r.optString("text")) }
            OutlinedTextField(value = text, onValueChange = { text = it }, singleLine = true, label = { Text(label) },
                supportingText = { Text(r.optString("help")) },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Text, imeAction = androidx.compose.ui.text.input.ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { send(text) }), modifier = Modifier.weight(1f))
        }
        "toggle" -> Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(label, style = MaterialTheme.typography.bodyMedium)
                Text(r.optString("detail"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Switch(checked = r.optBoolean("value"), onCheckedChange = { send(it) })
        }
        "note" -> Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** "Save as My Default", and Reset to my default / to the shipped default, the same in every indicator's card and the
 *  moving averages' editor (DefaultButtons on the Mac and iPhone). `save` saves; `reset` resets "mine" or "shipped"
 *  and says whether a default of the person's own is left. */
@Composable
private fun DefaultButtons(key: String, d: JSONObject, savedAtStart: Boolean, save: () -> Unit, reset: (String) -> Boolean) {
    var hasSaved by remember(key) { mutableStateOf(savedAtStart) }
    var saved by remember(key) { mutableStateOf(false) }
    var menu by remember(key) { mutableStateOf(false) }
    fun resetTo(to: String) {
        menu = false
        hasSaved = reset(to)
        if (to == "shipped") saved = false
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        OutlinedButton(onClick = { save(); saved = true; hasSaved = true }) { Text(if (saved) d.optString("saved") else d.optString("save")) }
        Spacer(Modifier.width(8.dp))
        Box {
            TextButton(onClick = { menu = true }) { Text(d.optString("reset")) }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                if (hasSaved) DropdownMenuItem(text = { Text(d.optString("mineTitle")) }, onClick = { resetTo("mine") })
                DropdownMenuItem(text = { Text(d.optString("shipped")) }, onClick = { resetTo("shipped") })
            }
        }
    }
}

/** A switch with its title, for the volume profile and net volume options. */
@Composable
private fun OptionSwitch(title: String, on: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Switch(checked = on, onCheckedChange = onChange)
    }
}

/** Volume profiles (VolumeProfileSettings): the fixed period, the drawing options and the style. Options merge into the
 *  study (`{"vp":{key:value}}`); a new period needs other bars, fetched off the UI thread. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun VolumeProfileRows(model: ChartModel, st: JSONObject, id: String) {
    val vp = st.optJSONObject("vp") ?: return
    fun send(o: JSONObject) { o.put("cmd", "updateStudy"); o.put("id", id); model.command(o); model.afterSettingsChange(); model.loadExtrasLater() }
    fun vpSet(k: String, v: Any) = send(JSONObject().put("vp", JSONObject().put(k, v)))
    val fixed = st.optJSONArray("periods")
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (fixed != null) {
            val periods = (0 until fixed.length()).map { fixed.getJSONObject(it).let { p -> p.optString("name") to p.optString("title") } }
            val current = if (st.isNull("period")) "Automatic" else periods.firstOrNull { it.first == st.optString("period") }?.second ?: st.optString("period")
            Choice("Period", current, listOf("Automatic") + periods.map { it.second }, Modifier.width(170.dp)) { t ->
                send(JSONObject().put("period", periods.firstOrNull { it.second == t }?.first ?: ""))
            }
        }
        val styles = listOf("filled" to "Filled", "outline" to "Outline", "both" to "Both")
        val style = vp.optString("style").ifEmpty { if (vp.optBoolean("outline")) "both" else "filled" }
        Choice("Style", styles.firstOrNull { it.first == style }?.second ?: "Filled", styles.map { it.second }, Modifier.width(130.dp)) { t ->
            vpSet("style", styles.firstOrNull { it.second == t }?.first ?: "filled")
        }
        if (style != "filled") NumberField("Outline Width", vp.optDouble("outlineWidth", 1.0), false, Modifier.width(130.dp)) { vpSet("outlineWidth", it) }
    }
    val switches = buildList {
        add(Triple("split", "Up / down volume", true))
        add(Triple("poc", "Point of Control", true))
        add(Triple("valueArea", "Value area", true))
        add(Triple("extendPOC", "Extend point of control", false))
        add(Triple("extendVA", "Extend value area", false))
        add(Triple("labels", "Labels", true))
        add(Triple("left", "Place on the left", false))
        if (fixed != null) {
            add(Triple("priorLevels", "Prior period levels", false))
            add(Triple("openLines", "Period Open Lines", false))
        }
        add(Triple("stats", "Stats", false))
    }
    switches.forEach { (k, title, def) -> OptionSwitch(title, vp.optBoolean(k, def)) { vpSet(k, it) } }
}

/** A VWAP's anchor (a period, the bars in view, or a date), its ±σ bands and their fill (VWAPSettings). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun VwapRows(model: ChartModel, st: JSONObject, id: String) {
    val vw = st.optJSONObject("vwap") ?: return
    fun send(o: JSONObject) { model.command(JSONObject().put("cmd", "updateStudy").put("id", id).put("vwap", o)); model.afterSettingsChange() }
    val anchors = vw.optJSONArray("anchors") ?: JSONArray()
    val choices = (0 until anchors.length()).map { anchors.getJSONArray(it).let { a -> a.getString(0) to a.getString(1) } }
    val raw = if (vw.isNull("anchor")) "" else vw.optString("anchor")
    val current = if (raw.startsWith("t:")) "date" else raw
    Choice("Anchor", choices.firstOrNull { it.first == current }?.second ?: current, choices.map { it.second }, Modifier.width(220.dp)) { t ->
        val k = choices.firstOrNull { it.second == t }?.first ?: ""
        send(JSONObject().put("anchor", if (k.isEmpty()) JSONObject.NULL else k))
    }
    if (current == "date" && !vw.isNull("date")) {
        DateField("From", localDateOf(vw.optDouble("date")), Modifier.fillMaxWidth()) { d -> send(JSONObject().put("anchor", "t:${d.startSeconds()}")) }
    }
    val bands = vw.optJSONArray("bands") ?: JSONArray()
    val mult = vw.optJSONArray("multiples") ?: JSONArray()
    for (k in 0 until 3) {
        OptionSwitch("Band ±%sσ".format(mult.optDouble(k, (k + 1).toDouble()).let { if (it % 1 == 0.0) it.toLong().toString() else it.toString() }), bands.optBoolean(k)) { on ->
            send(JSONObject().put("bands", JSONArray((0 until 3).map { if (it == k) on else bands.optBoolean(it) })))
        }
    }
    OptionSwitch("Band Fill", vw.optBoolean("fill", true)) { send(JSONObject().put("fill", it)) }
}

/** Net dollar volume (NetVolumeSettings): mode, venues, perpetuals, outliers and the venues left out, with the venue
 *  note ("N venues · M filtered"). Option changes fetch the venue sums again off the UI thread. */
@Composable
private fun NetVolumeRows(model: ChartModel, st: JSONObject, id: String) {
    val nv = st.optJSONObject("nv") ?: return
    fun nvSet(k: String, v: Any) {
        model.command(JSONObject().put("cmd", "updateStudy").put("id", id).put("nv", JSONObject().put(k, v)))
        model.afterSettingsChange()
        model.loadExtrasLater()
    }
    val modes = st.optJSONArray("nvModes")?.let { a ->
        (0 until a.length()).mapNotNull { i -> a.optJSONArray(i)?.let { it.optString(0) to it.optString(1) } ?: a.optJSONObject(i)?.let { it.optString("name") to it.optString("title") } }
    } ?: emptyList()
    if (modes.isNotEmpty()) {
        val mode = nv.optString("mode")
        Choice("Mode", modes.firstOrNull { it.first == mode }?.second ?: mode, modes.map { it.second }, Modifier.width(220.dp)) { t ->
            modes.firstOrNull { it.second == t }?.let { nvSet("mode", it.first) }
        }
    }
    OptionSwitch("All Venues", nv.optBoolean("allVenues", true)) { nvSet("allVenues", it) }
    OptionSwitch("Include Perpetuals", nv.optBoolean("perps")) { nvSet("perps", it) }
    OptionSwitch("Drop Outliers", nv.optBoolean("dropOutliers", true)) { nvSet("dropOutliers", it) }
    val excluded = nv.optJSONArray("excluded")?.let { a -> List(a.length()) { a.getString(it) } } ?: emptyList()
    var text by remember(excluded) { mutableStateOf(excluded.joinToString(", ")) }
    OutlinedTextField(value = text, onValueChange = { text = it }, singleLine = true, label = { Text("Venues Left Out (Comma-Separated)") },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Text, imeAction = androidx.compose.ui.text.input.ImeAction.Done),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = {
            nvSet("excluded", JSONArray(text.split(',').map { it.trim() }.filter { it.isNotEmpty() }))
        }), modifier = Modifier.fillMaxWidth())
    // The venue note, once the sums are loaded (Session::command "netVolume").
    val note = remember(st.toString(), model.version) {
        model.cmd("netVolume", "id" to id)?.let { s -> runCatching { JSONObject(s) }.getOrNull() }?.let { o -> if (o.isNull("note")) null else o.optString("note") }
    }
    if (!note.isNullOrEmpty()) Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** A labelled dropdown over the core's [{value, title}] options, showing the titles; `onPick` gets the chosen value. */
@Composable
private fun OptionChoice(label: String, options: JSONArray?, current: Any?, modifier: Modifier = Modifier.width(150.dp), onPick: (Any) -> Unit) {
    val opts = options ?: JSONArray()
    val titles = List(opts.length()) { opts.getJSONObject(it).optString("title") }
    val values = List(opts.length()) { opts.getJSONObject(it).get("value") }
    val cur = values.indexOfFirst { it.toString() == current?.toString() }.coerceAtLeast(0)
    Choice(label, titles.getOrElse(cur) { "" }, titles, modifier) { t -> onPick(values[titles.indexOf(t)]) }
}

/** A labelled dropdown of `options`. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Choice(label: String, value: String, options: List<String>, modifier: Modifier = Modifier.width(150.dp), onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = open, onExpandedChange = { open = it }, modifier = modifier) {
        OutlinedTextField(value = value, onValueChange = {}, readOnly = true, singleLine = true, label = { Text(label) },
            modifier = Modifier.menuAnchor(MenuAnchorType.PrimaryNotEditable))
        ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { o -> DropdownMenuItem(text = { Text(o) }, leadingIcon = { CheckMark(o == value) }, onClick = { open = false; onPick(o) }) }
        }
    }
}

private fun JSONArray.strings() = List(length()) { getString(it) }

/** The moving averages' editor from the core (averages_ui.rs): the Mac's rows, words and rules; each change goes back
 *  as a command and the page is read again. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun AveragesPage(model: ChartModel) {
    var tick by remember { mutableIntStateOf(0) }
    val pg = remember(tick, model.averages) { model.cmd("averagesPage")?.let { JSONObject(it) } ?: JSONObject() }
    fun run(cmd: String, vararg args: Pair<String, Any?>): JSONObject? {
        val r = model.cmd(cmd, *args)?.let { runCatching { JSONObject(it) }.getOrNull() }
        r?.optJSONObject("prefs")?.let { model.setFilePrefs(it) }
        model.afterSettingsChange()
        tick++
        return r
    }
    val w = pg.optJSONObject("words") ?: JSONObject()
    val ranges = pg.optJSONObject("ranges") ?: JSONObject()
    fun range(k: String) = ranges.optJSONArray(k) ?: JSONArray()
    val d = pg.optJSONObject("defaults") ?: JSONObject()
    Column {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(pg.optString(if (pg.isNull("empty")) "help" else "empty"), style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
            FilledTonalButton(onClick = { run("averageAdd") }) {
                Icon(Icons.Filled.Add, null); Spacer(Modifier.width(4.dp)); Text(pg.optString("add"))
            }
        }
        Row(Modifier.padding(start = 16.dp, top = 4.dp)) {
            DefaultButtons("averages", d, !d.isNull("mine"),
                save = { run("saveAveragesDefault") },
                reset = { to -> run("resetAverages", "to" to to); to == "mine" && !d.isNull("mine") })
        }
        val rows = pg.optJSONArray("rows") ?: JSONArray()
        LazyColumn(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            items(List(rows.length()) { rows.getJSONObject(it) }, key = { it.optString("id") }) { ma ->
                val id = ma.optString("id")
                fun set(field: String, v: Any) { run("averagesEdit", "id" to id, "field" to field, "value" to v) }
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Switch(checked = ma.optBoolean("shown", true), onCheckedChange = { set("shown", it) })
                            ColorChoice(ma.optString("color")) { set("color", it) }
                            Text(ma.optString("title"), style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                            IconButton(onClick = { run("averageRemove", "id" to id) }) { Icon(Icons.Filled.Delete, w.optString("remove")) }
                        }
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            OptionChoice(w.optString("type"), pg.optJSONArray("kinds"), ma.opt("kind"), Modifier.width(200.dp)) { set("kind", it) }
                            NumberField(w.optString("length"), ma.optDouble("length"), true, Modifier.width(96.dp)) {
                                set("length", it.coerceIn(range("length").optDouble(0), range("length").optDouble(1)))
                            }
                            OptionChoice(w.optString("source"), pg.optJSONArray("sources"), ma.opt("source"), Modifier.width(160.dp)) { set("source", it) }
                            NumberField(w.optString("offset"), ma.optDouble("offset", 0.0), true, Modifier.width(96.dp), allowNegative = true) {
                                set("offset", it.coerceIn(range("offset").optDouble(0), range("offset").optDouble(1)))
                            }
                            NumberField(w.optString("width"), ma.optDouble("width", 1.2), false, Modifier.width(88.dp)) {
                                set("width", it.coerceIn(range("width").optDouble(0), range("width").optDouble(1)))
                            }
                            FilterChip(selected = ma.optBoolean("dashed"), onClick = { set("dashed", !ma.optBoolean("dashed")) }, label = { Text(w.optString("dashed")) })
                        }
                    }
                }
            }
        }
    }
}
