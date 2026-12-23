package io.github.chartizer

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.draw.alpha
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.first
import org.json.JSONObject

// The Settings tab: the core's sections and rows (settings_ui.rs), with the themes of one's own, the data sources and sync.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: ChartModel, startOnZones: Boolean = false, startOnThemeEditor: Boolean = false, startOnSync: Boolean = false) {
    var zones by remember { mutableStateOf(startOnZones) }
    val ui = remember(model.revision("prefs"), model.revision("themes")) { core("settingsUi") }
    var confirmReset by remember { mutableStateOf(false) }
    val listState = rememberLazyListState()
    // Debug hook: popup=sync shows the Sync section (the end of the list).
    LaunchedEffect(startOnSync) {
        if (startOnSync) listState.scrollToItem(snapshotFlow { listState.layoutInfo.totalItemsCount }.first { it > 0 } - 1)
    }
    LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(bottom = 24.dp)) {
        item { Text(w("settings"), style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp)) }
        for (page in ui.optJSONArray("sections").objects()) {
            val id = page.text("id")
            if (id == "data") item { DataSourcesEntry(page.text("title")) }
            if (id == "sync") item { SyncSection(model) }
            val rows = page.optJSONArray("rows").objects()
            if (rows.isEmpty()) continue
            item { SectionTitle(page.text("title")) }
            items(rows, key = { it.text("key") }) { SettingsRow(model, it) { zones = true } }
            page.text("footer").ifEmpty { null }?.let {
                item { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) }
            }
            if (id == "appearance") item { CustomThemesSection(model, startOnThemeEditor) }
        }
        item {
            Box(Modifier.fillMaxWidth().padding(top = 24.dp), contentAlignment = Alignment.Center) {
                OutlinedButton(onClick = { confirmReset = true }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(w("resetToDefaultsMore")) }
            }
        }
    }
    // The core's question first, as on the Mac.
    if (confirmReset) ConfirmDialog(ui.optJSONObject("reset") ?: JSONObject(), { confirmReset = false }) { model.reset() }
    if (zones) ZoneSheet(model) { zones = false }
}

/** One of the core's rows as a Material list item; the help is the supporting text. */
@Composable
private fun SettingsRow(model: ChartModel, r: JSONObject, pickZone: () -> Unit) {
    val help: (@Composable () -> Unit)? = r.text("help").ifEmpty { null }?.let { { Text(it) } }
    fun set(value: Any) = model.setPref(r.text("key"), value)
    val dim = Modifier.alpha(if (r.on("enabled")) 1f else 0.38f)
    @Composable
    fun Opens(open: () -> Unit) = ListItem(headlineContent = { Text(r.text("label"), dim) }, supportingContent = { Text(r.text("text"), dim) },
        modifier = Modifier.clickable(enabled = r.on("enabled"), onClick = open))
    when (r.text("kind")) {
        "toggle" -> ListItem(
            headlineContent = { Text(r.text("label")) }, supportingContent = help,
            trailingContent = { Switch(r.optBoolean("value"), ::set, enabled = r.on("enabled")) },
        )
        "choice" -> {
            var picking by remember { mutableStateOf(false) }
            Opens { picking = true }
            if (picking) ChoiceSheet(r.text("label"), r.optJSONArray("choices").pairs(), r.text("value"), onDismiss = { picking = false }) { picking = false; set(it) }
        }
        "stepper" -> {
            // Saved when the finger lets go.
            var at by remember(r.optInt("value")) { mutableIntStateOf(r.optInt("value")) }
            val low = r.optInt("min")
            ListItem(
                headlineContent = { Text(r.optJSONArray("texts").strings().getOrElse(at - low) { r.text("label") }) },
                supportingContent = {
                    Column {
                        help?.invoke()
                        Slider(at.toFloat(), { at = Math.round(it) }, onValueChangeFinished = { set(at) }, valueRange = low.toFloat()..r.optInt("max").toFloat())
                    }
                },
            )
        }
        "timeZone" -> Opens(pickZone)
    }
}

@Composable
private fun SectionTitle(t: String) =
    Text(t, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ChoiceSheet(title: String, items: List<Pair<String, String>>, current: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        LazyColumn(Modifier.padding(bottom = 24.dp)) {
            items(items) { (id, name) ->
                ListItem(
                    headlineContent = { Text(name) },
                    trailingContent = { if (id == current) Icon(Icons.Filled.Check, null) },
                    modifier = Modifier.clickable { onPick(id) },
                )
            }
        }
    }
}

/** Your own zone beside the chart's, then exchange, UTC, Local, recent zones, and every zone with a search field
 *  (timezones.rs `picker`). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ZoneSheet(model: ChartModel, onDismiss: () -> Unit) {
    var q by remember { mutableStateOf("") }
    val page = remember(q, model.revision("prefs")) { model.ask("timeZones", "query" to q) ?: JSONObject() }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text(w("timeZone"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        ListItem(headlineContent = { Text(page.text("also")) }, supportingContent = { Text(w("zonesNote")) },
            trailingContent = { Switch(page.optBoolean("showsLocal"), { model.setPref("chart.showLocalTime", it) }) })
        OutlinedTextField(q, { q = it }, placeholder = { Text(w("searchZones")) }, singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
        LazyColumn(Modifier.padding(bottom = 24.dp)) {
            for (part in page.optJSONArray("sections").objects()) {
                part.text("title").ifEmpty { null }?.let { item { Text(it, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) } }
                items(part.optJSONArray("rows").objects()) { z ->
                    ListItem(
                        headlineContent = { Text(z.text("title")) },
                        trailingContent = { if (z.optBoolean("on")) Icon(Icons.Filled.Check, null) },
                        modifier = Modifier.clickable { model.setPref("chart.timeZone", z.text("id")); onDismiss() },
                    )
                }
            }
        }
    }
}
