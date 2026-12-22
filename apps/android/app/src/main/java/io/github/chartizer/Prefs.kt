package io.github.chartizer

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.TextButton
import androidx.compose.material3.AlertDialog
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
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// The Settings tab (SettingsView): appearance and chart themes, time zone, right margin, extended hours and the SEC
// contact, with Reset to defaults. Values live in the core (Session prefs), saved to prefs.json under the Mac's keys.

val ChartModel.prefsFile get() = File(filesDir, "prefs.json")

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
    val r = call(JSONObject().put("fn", "toggleSection").put("list", listId).put("name", section).put("collapsed", JSONArray(collapsed.toList()))) ?: return
    val a = JSONObject(r).optJSONArray("collapsed") ?: return
    setCollapsed((0 until a.length()).map { a.getString(it) }.toSet())
}

/** prefs.json "indicator.defaults" (the saved default per indicator kind, "Save as My Default") into every chart; none
 *  when the file has no such key. At start and after a sync. */
fun ChartModel.loadStudyDefaults() {
    applyPrefsAll(JSONObject().put("indicator.defaults", (rawPref("indicator.defaults") as? JSONObject) ?: JSONObject.NULL)
        .put("indicator.movingAverages", (rawPref("indicator.movingAverages") as? String) ?: JSONObject.NULL))
}

/** Writes the saved defaults a saveStudyDefault / resetStudy answer gives (none removes the key, as the Mac does) and
 *  gives them to every chart, so new indicators there start from them too. */
fun ChartModel.setStudyDefaults(answer: String?) {
    val d = answer?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONObject("defaults")
    setFilePrefs(JSONObject().put("indicator.defaults", d ?: JSONObject.NULL))
}

/** Writes the prefs.json keys a command's answer gives ("prefs": key → value, null removes the key) and gives them to
 *  every chart: the saved moving-average set of saveAveragesDefault / resetAverages. */
fun ChartModel.setFilePrefs(prefs: JSONObject) {
    prefs.keys().forEach { k -> setRawPref(k, prefs.opt(k).takeUnless { it == JSONObject.NULL }) }
    applyPrefsAll(prefs)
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
    refresh()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(model: ChartModel, demo: Boolean, startOnZones: Boolean = false, startOnThemeEditor: Boolean = false, startOnSync: Boolean = false) {
    val scope = rememberCoroutineScope()
    val p = model.prefs
    var editTheme by remember { mutableStateOf(if (startOnThemeEditor) model.themeForEditorHook() else null) }
    val choices = remember(p.toString(), customThemesRevision.intValue) { model.cmd("choices")?.let { JSONObject(it) } ?: JSONObject() }
    var picker by remember { mutableStateOf<String?>(if (startOnZones) "chart.timeZone" else null) }
    val ui = remember(p.optString("appearance")) {
        call(JSONObject().put("fn", "settingsUi").put("platform", "android").put("prefs", JSONObject().put("appearance", p.optString("appearance"))))
            ?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    }
    var confirmReset by remember { mutableStateOf(false) }
    val listState = rememberLazyListState()
    // Debug hook: popup=sync shows the Sync section (the end of the list).
    LaunchedEffect(startOnSync) {
        if (startOnSync) listState.scrollToItem(snapshotFlow { listState.layoutInfo.totalItemsCount }.first { it > 0 } - 1)
    }
    LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = PaddingValues(bottom = 24.dp)) {
        item { Text(w("settings"), style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp)) }
        // The Mac's General, Appearance and Chart pages, from the core (settings_ui.rs): its labels, order and help.
        for (id in listOf("general", "appearance", "chart")) {
            val page = ui.optJSONObject("pages")?.optJSONObject(id) ?: continue
            item { SectionTitle(page.optString("title")) }
            val rows = page.optJSONArray("rows") ?: JSONArray()
            for (i in 0 until rows.length()) item { SettingsRow(model, rows.getJSONObject(i), choices) { picker = it } }
            if (!page.isNull("footer")) item {
                Text(page.optString("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }
            if (id == "appearance") item { CustomThemesSection(model) { editTheme = it } }
        }
        item { SyncSection(model) }
        item { DataSourcesEntry(model) }
        item { CacheEntry() }
        item { DamagedFilesEntry(model) }
        item {
            Box(Modifier.fillMaxWidth().padding(top = 24.dp), contentAlignment = Alignment.Center) {
                OutlinedButton(onClick = { confirmReset = true }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(w("resetToDefaultsMore")) }
            }
        }
    }
    // The core's question first, as on the Mac.
    if (confirmReset) {
        val q = ui.optJSONObject("reset") ?: JSONObject()
        AlertDialog(
            onDismissRequest = { confirmReset = false },
            title = { Text(q.optString("title")) },
            text = { Text(q.optString("message")) },
            confirmButton = {
                TextButton(onClick = {
                    confirmReset = false
                    model.cmd("resetPrefs")?.let { JSONObject(it) }?.let { p ->
                        model.applyPrefsAll(p)
                        // The prefs.json keys the app keeps itself go too (the core's list).
                        p.optJSONObject("file")?.let { model.setFilePrefs(it) }
                    }
                    model.loadCollapsed()
                    model.showWatchlist()
                    model.resetSync()
                    model.resetDataSources()
                    model.setPref(JSONObject())
                    scope.launch { model.load(null, null, demo) }
                }) { Text(q.optString("button"), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirmReset = false }) { Text(w("cancel")) } },
        )
    }
    when (val k = picker) {
        "appearance" -> {
            val row = ui.optJSONObject("pages")?.optJSONObject("appearance")?.optJSONArray("rows")?.optJSONObject(0) ?: JSONObject()
            val cs = row.optJSONArray("choices") ?: JSONArray()
            ChoiceSheet(row.optString("label"), (0 until cs.length()).map { cs.getJSONArray(it).getString(0) to cs.getJSONArray(it).getString(1) }, p.optString(k), onDismiss = { picker = null }) {
                model.setPref(JSONObject().put(k, it)); picker = null
            }
        }
        "lightTheme", "darkTheme" -> {
            val themes = choices.optJSONArray("themes") ?: JSONArray()
            val list = (0 until themes.length()).map { themes.getJSONObject(it) }.filter { it.optBoolean("dark") == (k == "darkTheme") }
            val rows = ui.optJSONObject("pages")?.optJSONObject("appearance")?.optJSONArray("rows") ?: JSONArray()
            val title = (0 until rows.length()).map { rows.getJSONObject(it) }.firstOrNull { it.optString("key") == k }?.optString("label") ?: ""
            ChoiceSheet(title, list.map { it.optString("id") to it.optString("name") }, p.optString(k), onDismiss = { picker = null }) {
                model.setPref(JSONObject().put(k, it)); picker = null
            }
        }
        "chart.timeZone" -> ZoneSheet(model, onDismiss = { picker = null }) { model.setPref(JSONObject().put("chart.timeZone", it)); picker = null }
        else -> {}
    }
    editTheme?.let { id -> key(id) { ThemeEditorSheet(model, id) { editTheme = null } } }
}

/** One of the core's rows (settings_ui.rs) as a Material list item bound to its prefs key; the help is the supporting text. */
@Composable
private fun SettingsRow(model: ChartModel, r: JSONObject, choices: JSONObject, pick: (String) -> Unit) {
    val p = model.prefs
    val key = r.optString("key")
    val help: (@Composable () -> Unit)? = if (r.has("help")) ({ Text(r.optString("help")) }) else null
    val enabled = r.optBoolean("enabled", true)
    when (r.optString("kind")) {
        "toggle" -> ListItem(
            headlineContent = { Text(r.optString("label")) }, supportingContent = help,
            trailingContent = { Switch(p.optBoolean(key, true), { model.setPref(JSONObject().put(key, it)) }) },
        )
        "choice" -> {
            val cs = r.optJSONArray("choices") ?: JSONArray()
            val name = (0 until cs.length()).map { cs.getJSONArray(it) }.firstOrNull { it.getString(0) == p.optString(key) }?.getString(1) ?: ""
            ListItem(headlineContent = { Text(r.optString("label")) }, supportingContent = { Text(name) }, modifier = Modifier.clickable { pick(key) })
        }
        "theme" -> {
            val themes = choices.optJSONArray("themes") ?: JSONArray()
            val name = (0 until themes.length()).map { themes.getJSONObject(it) }.firstOrNull { it.optString("id") == p.optString(key) }?.optString("name") ?: ""
            val dim = if (enabled) 1f else 0.38f
            ListItem(headlineContent = { Text(r.optString("label"), Modifier.alpha(dim)) }, supportingContent = { Text(name, Modifier.alpha(dim)) },
                modifier = if (enabled) Modifier.clickable { pick(key) } else Modifier)
        }
        "stepper" -> {
            val m = p.optInt(key, 6)
            ListItem(
                headlineContent = { Text(call(JSONObject().put("fn", "stepperText").put("row", r).put("value", m))?.let { JSONObject(it).optString("text") } ?: r.optString("label")) },
                supportingContent = {
                    Column {
                        help?.invoke()
                        Slider(m.toFloat(), { model.setPref(JSONObject().put(key, Math.round(it))) },
                            valueRange = r.optDouble("min", 0.0).toFloat()..r.optDouble("max", 50.0).toFloat())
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
        Text(w("timeZone"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        OutlinedTextField(q, { q = it }, placeholder = { Text(w("searchZones")) }, singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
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
    val text = r?.optString("prefs")?.takeIf { it.isNotEmpty() } ?: return r?.optString("error")?.takeIf { it.isNotEmpty() } ?: w("flagFailed")
    writeUser(prefsFile, text)
    loadFlags()
    return null
}

/** prefs.json as the screener reads it (Screener.kt): the saved screens are its "screener.screens". */
fun ChartModel.screenPrefsText(): String = readUser(prefsFile) ?: "{}"

/** One edit of the saved screens (screener.rs `edit`), saved. The core's message when it is refused. */
fun ChartModel.screenEdit(op: JSONObject): String? {
    val r = call(JSONObject().put("fn", "screenerEdit").put("prefs", screenPrefsText()).put("op", op))?.let { runCatching { JSONObject(it) }.getOrNull() }
    val text = r?.optString("prefs")?.takeIf { r.has("prefs") && it.isNotEmpty() } ?: return r?.optString("error")?.takeIf { it.isNotEmpty() } ?: w("screenSaveFailed")
    writeUser(prefsFile, text)
    return null
}
