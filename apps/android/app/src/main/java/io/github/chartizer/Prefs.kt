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
import org.json.JSONArray
import org.json.JSONObject

// The Settings tab (SettingsView): appearance and chart themes, time zone, right margin, extended hours and the SEC
// contact, with Reset to defaults. Values live in the core (Session prefs), saved to prefs.json.

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: ChartModel, startOnZones: Boolean = false, startOnThemeEditor: Boolean = false, startOnSync: Boolean = false) {
    val p = model.prefs
    var editTheme by remember { mutableStateOf(if (startOnThemeEditor) model.themeForEditorHook() else null) }
    var picker by remember { mutableStateOf<String?>(if (startOnZones) "chart.timeZone" else null) }
    val ui = remember(model.revision("prefs"), model.revision("themes")) { core("settingsUi", "platform" to "android") }
    var confirmReset by remember { mutableStateOf(false) }
    val listState = rememberLazyListState()
    // Debug hook: popup=sync shows the Sync section (the end of the list).
    LaunchedEffect(startOnSync) {
        if (startOnSync) listState.scrollToItem(snapshotFlow { listState.layoutInfo.totalItemsCount }.first { it > 0 } - 1)
    }
    LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(bottom = 24.dp)) {
        item { Text(w("settings"), style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp)) }
        // The Mac's General, Appearance and Chart pages, from the core (settings_ui.rs): its labels, order and help.
        for (id in ui.optJSONArray("sections").objects().map { it.optString("id") }) {
            if (id == "data") item { DataSourcesEntry() }
            if (id == "sync") item { SyncSection(model) }
            val page = ui.optJSONObject("pages")?.optJSONObject(id) ?: continue
            item { SectionTitle(page.optString("title")) }
            val rows = page.optJSONArray("rows") ?: JSONArray()
            for (i in 0 until rows.length()) item { SettingsRow(model, rows.getJSONObject(i)) { picker = it } }
            if (!page.isNull("footer")) item {
                Text(page.optString("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }
            if (id == "appearance") item { CustomThemesSection(model) { editTheme = it } }
        }
        item {
            Box(Modifier.fillMaxWidth().padding(top = 24.dp), contentAlignment = Alignment.Center) {
                OutlinedButton(onClick = { confirmReset = true }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(w("resetToDefaultsMore")) }
            }
        }
    }
    // The core's question first, as on the Mac.
    if (confirmReset) ConfirmDialog(ui.optJSONObject("reset") ?: JSONObject(), { confirmReset = false }) { model.reset() }
    when (val k = picker) {
        "appearance", "lightTheme", "darkTheme" -> {
            val row = ui.optJSONObject("pages")?.optJSONObject("appearance")?.optJSONArray("rows").objects().firstOrNull { it.optString("key") == k } ?: JSONObject()
            ChoiceSheet(row.optString("label"), row.optJSONArray("choices").pairs(), p.optString(k), onDismiss = { picker = null }) {
                model.setPref(k, it); picker = null
            }
        }
        "chart.timeZone" -> ZoneSheet(model, onDismiss = { picker = null }) { model.setPref("chart.timeZone", it); picker = null }
        else -> {}
    }
    editTheme?.let { id -> key(id) { ThemeEditorSheet(model, id) { editTheme = null } } }
}

/** One of the core's rows (settings_ui.rs) as a Material list item bound to its prefs key; the help is the supporting text. */
@Composable
private fun SettingsRow(model: ChartModel, r: JSONObject, pick: (String) -> Unit) {
    val p = model.prefs
    val key = r.optString("key")
    val help: (@Composable () -> Unit)? = if (r.has("help")) ({ Text(r.optString("help")) }) else null
    val enabled = r.on("enabled")
    when (r.optString("kind")) {
        "toggle" -> ListItem(
            headlineContent = { Text(r.optString("label")) }, supportingContent = help,
            trailingContent = { Switch(p.optBoolean(key), { model.setPref(key, it) }) },
        )
        "choice" -> {
            val name = r.optJSONArray("choices").pairs().firstOrNull { it.first == p.optString(key) }?.second ?: ""
            val dim = if (enabled) 1f else 0.38f
            ListItem(headlineContent = { Text(r.optString("label"), Modifier.alpha(dim)) }, supportingContent = { Text(name, Modifier.alpha(dim)) },
                modifier = if (enabled) Modifier.clickable { pick(key) } else Modifier)
        }
        "stepper" -> {
            val m = p.optInt(key)
            ListItem(
                headlineContent = { Text(core("stepperText", "row" to r, "value" to m).text("text")) },
                supportingContent = {
                    Column {
                        help?.invoke()
                        Slider(m.toFloat(), { model.setPref(key, Math.round(it)) },
                            valueRange = r.optDouble("min").toFloat()..r.optDouble("max").toFloat())
                    }
                },
            )
        }
        "timeZone" -> ListItem(headlineContent = { Text(r.optString("label")) }, supportingContent = { Text(p.optString("timeZoneTitle")) },
            modifier = Modifier.clickable { pick(key) })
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

/** Your own zone beside the chart's, then exchange, UTC, Local, recent zones, and every zone with a search field. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ZoneSheet(model: ChartModel, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    var q by remember { mutableStateOf("") }
    val zones = remember(q) {
        model.ask("choices", "query" to q)?.optJSONArray("timeZones").objects()
    }
    val current = model.prefs.optString("chart.timeZone")
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text(w("timeZone"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        ListItem(headlineContent = { Text(w("alsoMyZone")) }, supportingContent = { Text(w("zonesNote")) },
            trailingContent = { Switch(model.prefs.optBoolean("chart.showLocalTime"), { model.setPref("chart.showLocalTime", it) }) })
        OutlinedTextField(q, { q = it }, placeholder = { Text(w("searchZones")) }, singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
        LazyColumn(Modifier.padding(bottom = 24.dp)) {
            for (part in zones) {
                if (!part.isNull("title")) item { Text(part.optString("title"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) }
                items(part.optJSONArray("rows").objects()) { z ->
                    ListItem(
                        headlineContent = { Text(z.optString("title")) },
                        trailingContent = { if (z.optString("id") == current) Icon(Icons.Filled.Check, null) },
                        modifier = Modifier.clickable { onPick(z.optString("id")) },
                    )
                }
            }
        }
    }
}
