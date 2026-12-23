package io.github.chartizer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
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

/** The settings of a legend line (`only`: "ma" or "st:<id>"), or of everything on the chart one after the other. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChartSettingsSheet(model: ChartModel, only: String?, onDismiss: () -> Unit) {
    val pages = remember(only, model.version) {
        (only?.let(::listOf) ?: (listOf("ma") + model.studies.map { it.text("id") })).mapNotNull { id -> model.ask("studyPage", "id" to id)?.takeIf { !it.has("error") }?.let { id to it } }
    }
    // Its indicator removed, the sheet has nothing left to show.
    if (pages.isEmpty()) { LaunchedEffect(Unit) { onDismiss() }; return }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().heightIn(min = 420.dp).verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            for ((id, page) in pages) key(id) { StudyPage(model, id, page) }
        }
    }
}

/** The core's page of an indicator (study_ui.rs: sections of rows) or of the moving averages (averages_ui.rs: the rows of
 *  each); an edit goes back as `studyEdit`, and the page is read again. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StudyPage(model: ChartModel, id: String, page: JSONObject) {
    fun send(row: String, value: Any?, field: String? = null) { model.edit("studyEdit", "id" to id, "row" to row, "value" to value, "field" to field) }
    @Composable
    fun Small(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    @Composable
    fun Remove(it: JSONObject) = IconButton(onClick = { model.run(it.text("id")) }) { Icon(Icons.Filled.Delete, it.text("label")) }
    ElevatedCard {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(page.text("title"), style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                page.optJSONObject("remove")?.let { Remove(it) }
            }
            for (line in listOf("help", "empty")) page.text(line).ifEmpty { null }?.let { Small(it) }
            DefaultButtons(id, page.optJSONObject("defaults") ?: JSONObject(),
                save = { model.edit("saveStudyDefault", "id" to id) },
                reset = { to -> model.edit("resetStudy", "id" to id, "to" to to) })
            for (m in page.optJSONArray("items").objects()) key(m.text("id")) {
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Switch(checked = m.optBoolean("shown"), onCheckedChange = { send(m.text("id"), it, "shown") })
                            ColorChoice(m.text("color"), m.text("title")) { send(m.text("id"), it, "color") }
                            Text(m.text("title"), style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                            m.optJSONObject("remove")?.let { Remove(it) }
                        }
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            for (r in m.optJSONArray("rows").objects()) PageRow(r, narrow = true, send = ::send)
                        }
                    }
                }
            }
            page.text("add").ifEmpty { null }?.let { add ->
                FilledTonalButton(onClick = { model.edit("averageAdd") }) { Icon(Icons.Filled.Add, null); Spacer(Modifier.width(4.dp)); Text(add) }
            }
            for (section in page.optJSONArray("sections").objects()) {
                Text(section.text("title"), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                for (r in section.optJSONArray("rows").objects()) key(r.text("id")) { PageRow(r, send = ::send) }
            }
            Small(page.text("footer"))
        }
    }
}

/** One row of the core's page with Material controls. `narrow`: beside others on a line. */
@Composable
private fun PageRow(r: JSONObject, narrow: Boolean = false, send: (row: String, value: Any?, field: String?) -> Unit) {
    val id = r.text("id")
    val label = r.text("label")
    fun set(value: Any?, field: String? = null) = send(id, value, field)
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    when (r.text("kind")) {
        "number", "percent" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            DraftField(label, r.text("text"), Modifier.width(if (narrow) 104.dp else 150.dp), if (r.optInt("digits") == 0) KeyboardType.Number else KeyboardType.Decimal) { set(it) }
            r.text("hint").ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = quiet) }
        }
        "stepper" -> Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Steps(r.text("text"), r.optDouble("value"), r.optDouble("min")..r.optDouble("max"), r.optDouble("step", 1.0)) { set(it) }
        }
        "choice" -> OptionChoice(label, r.optJSONArray("options").objects(), r.text("value"), Modifier.width(if (narrow) 180.dp else 220.dp)) { set(it) }
        "line" -> Column {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Switch(checked = r.optBoolean("shown"), onCheckedChange = { set(it, "shown") })
                ColorChoice(r.text("color"), label) { set(it, "color") }
                Text(label, modifier = Modifier.weight(1f))
                if (r.optBoolean("dashable")) FilterChip(selected = r.optBoolean("dashed"), onClick = { set(!r.optBoolean("dashed"), "dashed") }, label = { Text(w("dashed")) })
            }
            if (r.on("sized")) Steps(r.text("widthText"), r.optDouble("width"), r.optDouble("minWidth")..r.optDouble("maxWidth"), r.optDouble("widthStep")) { set(it, "width") }
        }
        "levels" -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Switch(checked = r.optBoolean("shown"), onCheckedChange = { set(it) })
            DraftField(label, r.text("text"), Modifier.weight(1f), help = r.text("help")) { set(it) }
        }
        "toggle" -> if (narrow) FilterChip(selected = r.optBoolean("value"), onClick = { set(!r.optBoolean("value")) }, label = { Text(label) })
            else OptionSwitch(label, r.optBoolean("value"), r.text("detail")) { set(it) }
        "toggles" -> Column { for (it in r.optJSONArray("items").objects()) OptionSwitch(it.text("long"), it.optBoolean("value")) { on -> send(it.text("id"), on, null) } }
        "date" -> DateField(r, Modifier.fillMaxWidth()) { set(it) }
        "heading" -> Text(label, style = MaterialTheme.typography.labelLarge, color = quiet)
        "caption" -> if (!r.optBoolean("pointer")) Text(label, style = MaterialTheme.typography.bodySmall, color = quiet)
        "note" -> Text(label, style = MaterialTheme.typography.bodyMedium, color = quiet)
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

/** A labelled dropdown over the core's [{value, title}]; `pick` gets the chosen value. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OptionChoice(label: String, options: List<JSONObject>, value: String, modifier: Modifier, pick: (Any) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val now = options.firstOrNull { it.text("value") == value }
    ExposedDropdownMenuBox(expanded = open, onExpandedChange = { open = it }, modifier = modifier) {
        OutlinedTextField(value = now?.text("title") ?: "", onValueChange = {}, readOnly = true, singleLine = true, label = { Text(label) },
            modifier = Modifier.menuAnchor(MenuAnchorType.PrimaryNotEditable))
        ExposedDropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            for (o in options) DropdownMenuItem(text = { Text(o.text("title")) }, leadingIcon = { CheckMark(o === now) }, onClick = { open = false; pick(o.get("value")) })
        }
    }
}
