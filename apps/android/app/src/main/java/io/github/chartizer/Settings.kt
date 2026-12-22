package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** A color's dot: opens the picker (Themes.kt `ColorSheet`). */
@Composable
fun ColorChoice(hex: String?, title: String, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box(Modifier.size(28.dp).clip(CircleShape).background(hexColor(hex)).border(1.dp, MaterialTheme.colorScheme.outline, CircleShape).clickable { open = true })
    if (open) ColorSheet(title, hex ?: "", onDismiss = { open = false }, onPick = onPick)
}

/** A text field that keeps what is typed to itself until Done or until you leave it, then sends it if it changed. */
@Composable
fun DraftField(label: String, value: String, modifier: Modifier = Modifier, keyboard: KeyboardType = KeyboardType.Text, unit: String = "", help: String? = null, set: (String) -> Unit) {
    var draft by remember(value) { mutableStateOf<String?>(null) }
    val focus = LocalFocusManager.current
    fun commit() {
        val typed = draft ?: return
        draft = null
        if (typed != value) set(typed)
    }
    val leave by rememberUpdatedState(::commit)
    // Closed or scrolled away while it is typed in.
    DisposableEffect(Unit) { onDispose { leave() } }
    OutlinedTextField(draft ?: value, { draft = it }, modifier.onFocusChanged { if (!it.isFocused) commit() }, label = { Text(label) }, singleLine = true,
        suffix = if (unit.isEmpty()) null else ({ Text(unit) }), supportingText = help?.let { { Text(it) } },
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }))
}

/** A number field that reports the values the core's `range` allows as they're typed; what is typed stays as it is until
 *  you leave the field. */
@Composable
private fun NumberField(label: String, value: Double, integer: Boolean, range: ClosedFloatingPointRange<Double>, modifier: Modifier = Modifier, onValue: (Double) -> Unit) {
    var draft by remember { mutableStateOf<String?>(null) }
    val text = draft ?: if (integer || value % 1.0 == 0.0) value.toLong().toString() else value.toString()
    OutlinedTextField(
        value = text, singleLine = true, label = { Text(label) }, modifier = modifier.onFocusChanged { if (!it.isFocused) draft = null },
        keyboardOptions = KeyboardOptions(keyboardType = if (integer) KeyboardType.Number else KeyboardType.Decimal),
        isError = text.toDoubleOrNull()?.let { it !in range } ?: true,
        onValueChange = { t -> draft = t; t.toDoubleOrNull()?.takeIf { it in range }?.let(onValue) },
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
            Tab(selected = page == 0, onClick = { page = 0 }, text = { Text(w("indicators")) })
            Tab(selected = page == 1, onClick = { page = 1 }, text = { Text(w("movingAverages")) })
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
        Text(w("noIndicators"),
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
                        IconButton(onClick = { model.runMenu("remove:$key") }) { Icon(Icons.Filled.Delete, w("removeIndicator")) }
                    }
                    Text(b.optString("detail"),
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(w("shown"), modifier = Modifier.weight(1f))
                        Switch(checked = !b.optBoolean("hidden"), onCheckedChange = { model.runMenu("toggleHidden", key) })
                    }
                }
            }
        }
        items((0 until list.length()).map { list.getJSONObject(it) }, key = { it.getString("id") }) { st ->
            val id = st.getString("id")
            // The core's page (study_ui.rs): sections and rows in the Mac's order and words.
            val pg = remember(st.toString(), model.version) { model.command(JSONObject().put("cmd", "studyPage").put("id", id))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject() }
            ElevatedCard {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(pg.optString("title"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                        IconButton(onClick = { model.runMenu("remove:st:$id") }) { Icon(Icons.Filled.Delete, pg.optString("remove")) }
                    }
                    val d = pg.optJSONObject("defaults") ?: JSONObject()
                    DefaultButtons(id, d,
                        save = { model.setStudyDefaults(model.cmd("saveStudyDefault", "id" to id)); model.refresh() },
                        reset = { to -> model.setStudyDefaults(model.cmd("resetStudy", "id" to id, "to" to to)); model.afterSettingsChange() })
                    val sections = pg.optJSONArray("sections") ?: JSONArray()
                    for (k in 0 until sections.length()) {
                        val sec = sections.getJSONObject(k)
                        Text(sec.optString("title"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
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
    fun send(value: Any?, field: String? = null, row: String = r.optString("id")) {
        model.command(JSONObject().put("cmd", "studyEdit").put("id", id).put("row", row).put("value", value ?: JSONObject.NULL).put("field", field ?: JSONObject.NULL))
        model.afterSettingsChange()
        if (r.optBoolean("loads")) model.loadExtrasLater()
    }
    val label = r.optString("label")
    when (r.optString("kind")) {
        "number", "percent", "stepper" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val integer = r.optInt("digits") == 0
            NumberField(label, r.optDouble("value"), integer, r.optDouble("min")..r.optDouble("max"), Modifier.width(150.dp)) { send(it) }
            if (!r.isNull("hint")) Text(r.optString("hint"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        "choice" -> OptionChoice(label, r.optJSONArray("options"), r.opt("value"), Modifier.width(220.dp)) { send(it) }
        "line" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Switch(checked = r.optBoolean("shown", true), onCheckedChange = { send(it, "shown") })
            ColorChoice(r.optString("color"), label) { send(it, "color") }
            Text(label, modifier = Modifier.weight(1f))
            if (r.optBoolean("sized", true)) NumberField(w("width"), r.optDouble("width"), false, r.optDouble("minWidth")..r.optDouble("maxWidth"), Modifier.width(88.dp)) { send(it, "width") }
            if (r.optBoolean("dashable")) FilterChip(selected = r.optBoolean("dashed"), onClick = { send(!r.optBoolean("dashed"), "dashed") }, label = { Text(w("dashed")) })
        }
        "levels" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Switch(checked = r.optBoolean("shown", true), onCheckedChange = { send(it) })
            DraftField(label, r.optString("text"), Modifier.weight(1f), help = r.optString("help")) { send(it) }
        }
        "toggle" -> OptionSwitch(label, r.optBoolean("value"), r.optString("detail")) { send(it) }
        "toggles" -> r.optJSONArray("items")?.let { items ->
            for (k in 0 until items.length()) items.getJSONObject(k).let { it2 -> OptionSwitch(it2.optString("long"), it2.optBoolean("value")) { send(it, row = it2.optString("id")) } }
        }
        "date" -> DateField(label, localDateOf(r.optDouble("value")), Modifier.fillMaxWidth(),
            min = localDateOf(r.optDouble("min")), max = localDateOf(r.optDouble("max")), at = if (r.optBoolean("time")) minutesOf(r.optDouble("value")) else null) { d, minutes ->
            send(d.startSeconds() + minutes * 60L)
        }
        "heading" -> Text(label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        "caption" -> if (!r.optBoolean("pointer")) Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        "note" -> Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** "Save as My Default", and Reset to my default (once there is one) / to the shipped default, the same in every
 *  indicator's card and the moving averages' editor (DefaultButtons on the Mac and iPhone); `d`: the core's words. */
@Composable
private fun DefaultButtons(key: String, d: JSONObject, save: () -> Unit, reset: (String) -> Unit) {
    var saved by remember(key) { mutableStateOf(false) }
    var menu by remember(key) { mutableStateOf(false) }
    val mine = !d.isNull("mine")
    fun resetTo(to: String) { menu = false; reset(to); saved = false }
    Row(verticalAlignment = Alignment.CenterVertically) {
        OutlinedButton(onClick = { save(); saved = true }) { Text(d.optString(if (saved) "saved" else "save")) }
        Spacer(Modifier.width(8.dp))
        Box {
            TextButton(onClick = { menu = true }) { Text(d.optString("reset")) }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                if (mine) DropdownMenuItem(text = { Text(d.optString("mineTitle")) }, onClick = { resetTo("mine") })
                DropdownMenuItem(text = { Text(d.optString("shipped")) }, onClick = { resetTo("shipped") })
            }
        }
    }
}

/** A switch with its title, and a small line under it. */
@Composable
private fun OptionSwitch(title: String, on: Boolean, detail: String = "", onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyMedium)
            if (detail.isNotEmpty()) Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = on, onCheckedChange = onChange)
    }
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

/** The moving averages' editor from the core (averages_ui.rs): the Mac's rows, words and rules; each change goes back
 *  as a command and the page is read again. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun AveragesPage(model: ChartModel) {
    var tick by remember { mutableIntStateOf(0) }
    val pg = remember(tick, model.averages) { model.ask("averagesPage") ?: JSONObject() }
    fun run(cmd: String, vararg args: Pair<String, Any?>): JSONObject? {
        val r = model.ask(cmd, *args)
        r?.optJSONObject("prefs")?.let { model.setFilePrefs(it) }
        model.afterSettingsChange()
        tick++
        return r
    }
    val words = pg.optJSONObject("words") ?: JSONObject()
    val ranges = pg.optJSONObject("ranges") ?: JSONObject()
    fun range(k: String) = (ranges.optJSONArray(k) ?: JSONArray()).let { it.optDouble(0)..it.optDouble(1) }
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
            DefaultButtons("averages", d, save = { run("saveAveragesDefault") }, reset = { to -> run("resetAverages", "to" to to) })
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
                            ColorChoice(ma.optString("color"), ma.optString("title")) { set("color", it) }
                            Text(ma.optString("title"), style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                            IconButton(onClick = { run("averageRemove", "id" to id) }) { Icon(Icons.Filled.Delete, words.optString("remove")) }
                        }
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            OptionChoice(words.optString("type"), pg.optJSONArray("kinds"), ma.opt("kind"), Modifier.width(200.dp)) { set("kind", it) }
                            NumberField(words.optString("length"), ma.optDouble("length"), true, range("length"), Modifier.width(96.dp)) { set("length", it) }
                            OptionChoice(words.optString("source"), pg.optJSONArray("sources"), ma.opt("source"), Modifier.width(160.dp)) { set("source", it) }
                            NumberField(words.optString("offset"), ma.optDouble("offset"), true, range("offset"), Modifier.width(96.dp)) { set("offset", it) }
                            NumberField(words.optString("width"), ma.optDouble("width"), false, range("width"), Modifier.width(88.dp)) { set("width", it) }
                            FilterChip(selected = ma.optBoolean("dashed"), onClick = { set("dashed", !ma.optBoolean("dashed")) }, label = { Text(words.optString("dashed")) })
                        }
                    }
                }
            }
        }
    }
}
