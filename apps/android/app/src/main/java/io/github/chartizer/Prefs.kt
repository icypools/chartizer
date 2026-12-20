package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// The Settings tab (SettingsView): appearance and chart themes, time zone, right margin, extended hours and the SEC
// contact, with Reset to defaults. Values live in the core (Session prefs), saved to prefs.json under the Mac's keys.

private val ChartModel.prefsFile get() = File(filesDir, "prefs.json")

/** Every chart (the grid's too) takes the same prefs. */
fun ChartModel.applyPrefsAll(p: JSONObject) {
    cells.forEach { commandOn(it, JSONObject().put("cmd", "applyPrefs").put("prefs", p)) }
    prefs = commandOn(handle, JSONObject().put("cmd", "prefs")) ?: prefs
    appearance = prefs.optString("appearance", "system")
}

/** themes.json and prefs.json at start, then the `prefs` extra (a debug hook for CI screenshots; not saved).
 *  Debug hook: popup=theme-demo or theme-edit adds a sample custom theme and picks it (Themes.kt). */
fun ChartModel.loadPrefs(extra: String?, popup: String? = null) {
    loadCustomThemes()
    readUser(prefsFile)?.let { runCatching { JSONObject(it) }.getOrNull() }?.let { applyPrefsAll(it) }
    extra?.let { e -> runCatching { JSONObject(e) }.getOrNull()?.let { applyPrefsAll(it) } }
    loadStudyDefaults()
    if (popup == "theme-demo" || popup == "theme-edit") customThemeDemo()
    applyPrefsAll(JSONObject())
    loadCollapsed()
    call(JSONObject().put("fn", "setSecContact").put("contact", prefs.optString("secContact")))
}

/** A prefs.json key the shell keeps itself (the core's session doesn't read it), e.g. "watchlist.collapsed". */
fun ChartModel.rawPref(key: String): Any? =
    readUser(prefsFile)?.let { runCatching { JSONObject(it) }.getOrNull() }?.opt(key)

fun ChartModel.setRailFolded(on: Boolean) {
    railFolded = on
    setRawPref("draw.railCollapsed", on)
}

fun ChartModel.loadCollapsed() {
    railFolded = rawPref("draw.railCollapsed") == true
    loadFlags()
    collapsed = (rawPref("watchlist.collapsed") as? JSONArray)?.let { a -> (0 until a.length()).map { a.getString(it) }.toSet() } ?: emptySet()
}

fun ChartModel.setCollapsed(next: Set<String>) {
    collapsed = next
    setRawPref("watchlist.collapsed", JSONArray(next.sorted()))
}

fun ChartModel.toggleCollapsed(section: String) {
    val k = "$listId|$section"
    setCollapsed(if (k in collapsed) collapsed - k else collapsed + k)
}

/** prefs.json "indicator.defaults" (the saved default per indicator kind, "Save as my default") into every chart; none
 *  when the file has no such key. At start and after a sync. */
fun ChartModel.loadStudyDefaults() {
    applyPrefsAll(JSONObject().put("indicator.defaults", (rawPref("indicator.defaults") as? JSONObject) ?: JSONObject.NULL))
}

/** Writes the saved defaults a saveStudyDefault / resetStudy answer gives (none removes the key, as the Mac does) and
 *  gives them to every chart, so new indicators there start from them too. */
fun ChartModel.setStudyDefaults(answer: String?) {
    val d = answer?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONObject("defaults")
    setRawPref("indicator.defaults", d)
    applyPrefsAll(JSONObject().put("indicator.defaults", d ?: JSONObject.NULL))
}

/** Writes such a key (null removes it), keeping the rest of the file. */
fun ChartModel.setRawPref(key: String, value: Any?) {
    val file = readUser(prefsFile)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    if (value == null) file.remove(key) else file.put(key, value)
    writeUser(prefsFile, file.toString(2))
}

fun ChartModel.setPref(change: JSONObject) {
    applyPrefsAll(change)
    val file = readUser(prefsFile)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    prefs.keys().forEach { k -> if (k != "dark" && k != "timeZoneTitle") file.put(k, prefs.get(k)) }
    writeUser(prefsFile, file.toString(2))
    call(JSONObject().put("fn", "setSecContact").put("contact", prefs.optString("secContact")))
    refresh()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: ChartModel, demo: Boolean, startOnZones: Boolean = false, startOnThemeEditor: Boolean = false, startOnSync: Boolean = false) {
    val scope = rememberCoroutineScope()
    val p = model.prefs
    var editTheme by remember { mutableStateOf(if (startOnThemeEditor) model.themeForEditorHook() else null) }
    val choices = remember(p.toString(), customThemesRevision.intValue) { model.cmd("choices")?.let { JSONObject(it) } ?: JSONObject() }
    var picker by remember { mutableStateOf<String?>(if (startOnZones) "zone" else null) }
    val listState = rememberLazyListState()
    // Debug hook: popup=sync shows the Sync section (the end of the list).
    LaunchedEffect(startOnSync) {
        if (startOnSync) listState.scrollToItem(snapshotFlow { listState.layoutInfo.totalItemsCount }.first { it > 0 } - 1)
    }
    LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(bottom = 24.dp)) {
        item { Text("Settings", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp)) }
        item { SectionTitle("Appearance") }
        item {
            val modes = choices.optJSONArray("appearances") ?: JSONArray()
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                for (i in 0 until modes.length()) {
                    val m = modes.getJSONArray(i)
                    SegmentedButton(
                        selected = p.optString("appearance") == m.getString(0),
                        onClick = { model.setPref(JSONObject().put("appearance", m.getString(0))) },
                        shape = SegmentedButtonDefaults.itemShape(i, modes.length()),
                    ) { Text(m.getString(1).replace("Always ", "").replace("Match ", "").replaceFirstChar { it.uppercase() }) }
                }
            }
        }
        for ((key, title) in listOf("lightTheme" to "Light theme", "darkTheme" to "Dark theme")) {
            item {
                val themes = choices.optJSONArray("themes") ?: JSONArray()
                val name = (0 until themes.length()).map { themes.getJSONObject(it) }.firstOrNull { it.optString("id") == p.optString(key) }?.optString("name") ?: ""
                ListItem(headlineContent = { Text(title) }, supportingContent = { Text(name) }, modifier = Modifier.clickable { picker = key })
            }
        }
        item { CustomThemesSection(model) { editTheme = it } }
        item { SectionTitle("Time") }
        item { ListItem(headlineContent = { Text("Time zone") }, supportingContent = { Text(p.optString("timeZoneTitle")) }, modifier = Modifier.clickable { picker = "zone" }) }
        item {
            ListItem(
                headlineContent = { Text("Also show my time zone") },
                supportingContent = { Text("Intraday charts, when it differs from the chart's") },
                trailingContent = { Switch(p.optBoolean("chart.showLocalTime", true), { model.setPref(JSONObject().put("chart.showLocalTime", it)) }) },
            )
        }
        item {
            ListItem(
                headlineContent = { Text("Extended hours") },
                supportingContent = { Text("Pre- and post-market bars on intraday stock charts") },
                trailingContent = {
                    Switch(p.optBoolean("chart.eth", true), {
                        model.setPref(JSONObject().put("chart.eth", it))
                        scope.launch { model.load(null, null, demo) }
                    })
                },
            )
        }
        item {
            ListItem(
                headlineContent = { Text("Earnings and dividend bubbles") },
                supportingContent = { Text("The E and D bubbles along the bottom of the chart (also in Indicators)") },
                trailingContent = { Switch(p.optBoolean("chart.events", true), { model.setPref(JSONObject().put("chart.events", it)) }) },
            )
        }
        item {
            ListItem(
                headlineContent = { Text("Extended-hours price line") },
                supportingContent = { Text("Daily and longer charts: the pre-market / after-hours price as a dotted line with its own tag") },
                trailingContent = { Switch(p.optBoolean("chart.extPriceLine", true), { model.setPref(JSONObject().put("chart.extPriceLine", it)) }) },
            )
        }
        item {
            val m = p.optInt("chart.rightMargin", 6)
            ListItem(
                headlineContent = { Text("Right margin: $m bars") },
                supportingContent = {
                    Slider(m.toFloat(), { model.setPref(JSONObject().put("chart.rightMargin", Math.round(it))) }, valueRange = 0f..50f)
                },
            )
        }
        item { SectionTitle("Watchlist") }
        item {
            ListItem(
                headlineContent = { Text("Show futures names") },
                supportingContent = { Text("Contract and month under futures tickers, e.g. Corn · Dec 2026") },
                trailingContent = { Switch(p.optBoolean("watchlist.futuresNames", true), { model.setPref(JSONObject().put("watchlist.futuresNames", it)) }) },
            )
        }
        item {
            ListItem(
                headlineContent = { Text("Flash price changes") },
                supportingContent = { Text("Tint a row green or red when its price ticks up or down") },
                trailingContent = { Switch(p.optBoolean("flashTicks", true), { model.setPref(JSONObject().put("flashTicks", it)) }) },
            )
        }
        item { SectionTitle("Data") }
        item {
            var email by remember(p.optString("secContact")) { mutableStateOf(p.optString("secContact")) }
            OutlinedTextField(
                email, { email = it },
                label = { Text("Contact email for SEC") },
                supportingText = { Text("SEC EDGAR serves earnings dates and filings only to clients that give a contact email. It is sent to SEC only.") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Email, imeAction = ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { model.setPref(JSONObject().put("secContact", email.trim())) }),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            )
        }
        item { SyncSection(model) }
        item { DataSourcesEntry(model) }
        item { CacheEntry() }
        item { DamagedFilesEntry(model) }
        item {
            Box(Modifier.fillMaxWidth().padding(top = 24.dp), contentAlignment = Alignment.Center) {
                OutlinedButton(onClick = {
                    model.cmd("resetPrefs")?.let { model.applyPrefsAll(JSONObject(it)) }
                    // The saved indicator defaults go too (IndicatorDefaults.clearAll).
                    model.setStudyDefaults(null)
                    model.setCollapsed(emptySet())
                    model.setRailFolded(false)
                    model.resetSync()
                    model.resetDataSources()
                    model.setPref(JSONObject())
                    scope.launch { model.load(null, null, demo) }
                }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text("Reset to defaults") }
            }
        }
    }
    when (val k = picker) {
        "lightTheme", "darkTheme" -> {
            val themes = choices.optJSONArray("themes") ?: JSONArray()
            val list = (0 until themes.length()).map { themes.getJSONObject(it) }.filter { it.optBoolean("dark") == (k == "darkTheme") }
            ChoiceSheet(if (k == "lightTheme") "Light theme" else "Dark theme", list.map { it.optString("id") to it.optString("name") }, p.optString(k), onDismiss = { picker = null }) {
                model.setPref(JSONObject().put(k, it)); picker = null
            }
        }
        "zone" -> ZoneSheet(model, onDismiss = { picker = null }) { model.setPref(JSONObject().put("chart.timeZone", it)); picker = null }
        else -> {}
    }
    editTheme?.let { id -> key(id) { ThemeEditorSheet(model, id) { editTheme = null } } }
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

/** Exchange, UTC, Local, recent zones, and every zone with a search field. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ZoneSheet(model: ChartModel, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    var q by remember { mutableStateOf("") }
    val zones = remember(q) {
        model.cmd("choices", "query" to q)?.let { JSONObject(it).optJSONArray("timeZones") }?.let { a -> (0 until minOf(a.length(), 300)).map { a.getJSONObject(it) } } ?: emptyList()
    }
    val current = model.prefs.optString("chart.timeZone")
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Text("Time zone", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        OutlinedTextField(q, { q = it }, placeholder = { Text("Search zones, cities or UTC+9") }, singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
        LazyColumn(Modifier.padding(bottom = 24.dp)) {
            items(zones) { z ->
                ListItem(
                    headlineContent = { Text(z.optString("title")) },
                    trailingContent = { if (z.optString("id") == current) Icon(Icons.Filled.Check, null) },
                    modifier = Modifier.clickable { onPick(z.optString("id")) },
                )
            }
        }
    }
}

// Symbol flags (the core's flags.rs): prefs.json "watchlist.flags" / "watchlist.flagColors", the Mac's keys.

/** The flag colors and each flagged symbol's color, read from prefs.json: at start, after an edit or a sync. */
fun ChartModel.loadFlags() {
    val req = JSONObject().put("fn", "flags").put("prefs", readUser(prefsFile) ?: "{}")
    flagView = call(req)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
}

/** One edit (flags.rs `edit`), saved; the core's message when it is refused. */
fun ChartModel.flagEdit(op: JSONObject): String? {
    val r = call(JSONObject().put("fn", "flagEdit").put("prefs", readUser(prefsFile) ?: "{}").put("op", op))?.let { runCatching { JSONObject(it) }.getOrNull() }
    val text = r?.optString("prefs")?.takeIf { it.isNotEmpty() } ?: return r?.optString("error")?.takeIf { it.isNotEmpty() } ?: "Couldn't change the flag"
    writeUser(prefsFile, text)
    loadFlags()
    return null
}

/** prefs.json as the screener reads it (Screener.kt): the saved screens are its "screener.screens". */
fun ChartModel.screenPrefsText(): String = readUser(prefsFile) ?: "{}"

/** One edit of the saved screens (screener.rs `edit`), saved. The core's message when it is refused. */
fun ChartModel.screenEdit(op: JSONObject): String? {
    val r = call(JSONObject().put("fn", "screenerEdit").put("prefs", screenPrefsText()).put("op", op))?.let { runCatching { JSONObject(it) }.getOrNull() }
    val text = r?.optString("prefs")?.takeIf { r.has("prefs") && it.isNotEmpty() } ?: return r?.optString("error")?.takeIf { it.isNotEmpty() } ?: "Couldn't save the screen"
    writeUser(prefsFile, text)
    return null
}
