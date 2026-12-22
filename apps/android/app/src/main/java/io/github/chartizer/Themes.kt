package io.github.chartizer

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// Custom themes (Theme.swift CustomThemes, ThemeEditor.swift): made from a theme family, every color editable, rename,
// duplicate, reset, delete, export to a file and import from one (the system's document picker). The themes live in
// the core (cz_call theme* functions), saved to themes.json beside prefs.json in the Mac app's shape.
// Debug hooks: popup=theme-demo (a sample custom theme, picked, not saved), tab=settings popup=theme-edit.

private val ChartModel.customThemesFile get() = File(filesDir, "themes.json")

/** Bumped by every theme edit, so lists of themes recompose. */
val customThemesRevision = mutableIntStateOf(0)

/** themes.json at start (before prefs.json, so prefs naming a custom theme keep it). */
fun ChartModel.loadCustomThemes() {
    val file = readUser(customThemesFile) ?: "[]"
    call(JSONObject().put("fn", "themesLoad").put("file", file))
}

/** Debug hook: a sample custom theme, picked (CI screenshots; not saved). */
fun ChartModel.customThemeDemo(): JSONObject? {
    val t = call(JSONObject().put("fn", "themeDemo"))?.let { JSONObject(it) }?.optJSONObject("theme") ?: return null
    applyPrefsAll(JSONObject().put("lightTheme", t.getJSONObject("light").getString("id")).put("darkTheme", t.getJSONObject("dark").getString("id")))
    customThemesRevision.intValue++
    return t
}

private fun themesList(): JSONObject = call(JSONObject().put("fn", "themesList"))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

/** Runs an edit: saves themes.json and redraws (a deleted theme in use falls back to Paper). The reply, which may
 *  hold "error". */
private fun ChartModel.themeEdit(req: JSONObject): JSONObject {
    val r = call(req)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject().put("error", "No answer from the core.")
    if (r.has("error")) return r
    r.optString("file").takeIf { it.isNotEmpty() }?.let { writeUser(customThemesFile, it) }
    setPref(JSONObject())
    customThemesRevision.intValue++
    return r
}

/** The theme the editor debug hook opens: the one in use if custom, else the first, else the sample theme. */
fun ChartModel.themeForEditorHook(): String {
    val themes = themesList().optJSONArray("themes") ?: JSONArray()
    val ids = (0 until themes.length()).map { themes.getJSONObject(it).optString("id") }
    val current = prefs.optString(if (dark) "darkTheme" else "lightTheme")
    return ids.firstOrNull { current.startsWith("$it-") } ?: ids.firstOrNull() ?: customThemeDemo()?.optString("id") ?: ""
}

private fun themeColor(hex: String?): Color = runCatching { Color(android.graphics.Color.parseColor((hex ?: "#888888").take(7))) }.getOrDefault(Color.Gray)

private fun themeHex(c: Color): String {
    val b = { x: Float -> Math.round(x.coerceIn(0f, 1f) * 255) }
    return "#%02X%02X%02X".format(b(c.red), b(c.green), b(c.blue))
}

/** A few candles and an average in a theme's colors (the Mac's ThemePreview). */
@Composable
private fun ThemePreview(theme: JSONObject?, modifier: Modifier = Modifier) {
    val bg = themeColor(theme?.optString("background")?.ifEmpty { null } ?: "#FFFFFF")
    val up = themeColor(theme?.optString("up")?.ifEmpty { null } ?: "#089981")
    val down = themeColor(theme?.optString("down")?.ifEmpty { null } ?: "#F23645")
    val line = themeColor(theme?.optString("line")?.ifEmpty { null } ?: "#2962FF")
    androidx.compose.foundation.Canvas(modifier.height(44.dp).background(bg)) {
        val closes = floatArrayOf(10f, 11f, 10.4f, 12f, 13f, 12.3f, 14f, 13.2f)
        val (w, h) = size.width to size.height
        fun y(v: Float) = h * 0.8f * (1 - (v - 8.5f) / 7f) + 4.dp.toPx()
        val step = w / (closes.size + 1)
        val path = androidx.compose.ui.graphics.Path()
        closes.forEachIndexed { i, close ->
            val open = if (i > 0) closes[i - 1] else close - 0.5f
            val x = step * (i + 1)
            val top = y(maxOf(open, close))
            val bottom = y(minOf(open, close))
            val c = if (close >= open) up else down
            drawRect(c, androidx.compose.ui.geometry.Offset(x - 0.5.dp.toPx(), top - 3.dp.toPx()), androidx.compose.ui.geometry.Size(1.dp.toPx(), bottom - top + 6.dp.toPx()))
            drawRect(c, androidx.compose.ui.geometry.Offset(x - step * 0.3f, top), androidx.compose.ui.geometry.Size(step * 0.6f, maxOf(bottom - top, 1.dp.toPx())))
            val from = maxOf(i - 2, 0)
            val avg = (from..i).map { closes[it] }.average().toFloat()
            if (i == 0) path.moveTo(x, y(avg) + 5.dp.toPx()) else path.lineTo(x, y(avg) + 5.dp.toPx())
        }
        drawPath(path, line, style = androidx.compose.ui.graphics.drawscope.Stroke(1.2.dp.toPx()))
    }
}

/** The theme picker at the top of the chart style settings (the Mac's ThemePicker): the appearance, then a tile for
 *  each theme family with its light and dark charts side by side; the one in use is outlined. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ThemePicker(model: ChartModel) {
    val p = model.prefs
    val choices = remember(p.toString(), customThemesRevision.intValue) { model.cmd("choices")?.let { JSONObject(it) } ?: JSONObject() }
    val themes = choices.optJSONArray("themes") ?: JSONArray()
    fun theme(id: String) = (0 until themes.length()).map { themes.getJSONObject(it) }.firstOrNull { it.optString("id") == id }
    val families = choices.optJSONArray("families")?.let { a -> (0 until a.length()).map { a.getJSONObject(it) } } ?: emptyList()
    val modes = choices.optJSONArray("appearances") ?: JSONArray()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(tw("theme"), style = MaterialTheme.typography.titleSmall)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            for (i in 0 until modes.length()) {
                val m = modes.getJSONArray(i)
                SegmentedButton(
                    selected = p.optString("appearance") == m.getString(0),
                    onClick = { model.setPref(JSONObject().put("appearance", m.getString(0))) },
                    shape = SegmentedButtonDefaults.itemShape(i, modes.length()),
                    // The core's full labels, as on the Mac; no check mark, so they fit a phone's width.
                    icon = {},
                ) { Text(m.getString(1), maxLines = 1, softWrap = false) }
            }
        }
        for (row in families.chunked(3)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (f in row) {
                    val (light, dark) = f.optString("light") to f.optString("dark")
                    val picked = p.optString("lightTheme") == light && p.optString("darkTheme") == dark
                    val shape = RoundedCornerShape(6.dp)
                    Column(
                        Modifier.weight(1f).clickable(onClickLabel = "${f.optString("name")} theme") { model.setPref(JSONObject().put("lightTheme", light).put("darkTheme", dark)) },
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        Row(Modifier.clip(shape).border(if (picked) 2.dp else 1.dp, if (picked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant, shape)) {
                            ThemePreview(theme(light), Modifier.weight(1f))
                            ThemePreview(theme(dark), Modifier.weight(1f))
                        }
                        Text(f.optString("name"), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun ThemeSwatch(bg: String?, up: String?) {
    Box(
        Modifier.size(width = 28.dp, height = 18.dp).clip(RoundedCornerShape(4.dp))
            .background(Brush.horizontalGradient(0.6f to themeColor(bg), 0.6f to themeColor(up)))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(4.dp))
    )
}

private var themeWords: JSONObject? = null
/** A word of the theme list and editor, the core's ({name} filled in). */
private fun tw(key: String, name: String = ""): String {
    val w = themeWords ?: (themesList().optJSONObject("words") ?: JSONObject()).also { themeWords = it }
    return w.optString(key).replace("{name}", name)
}

/** Settings' "Custom Themes" section: each theme (opens the editor), a new one from a family, and import. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CustomThemesSection(model: ChartModel, onEdit: (String) -> Unit) {
    val ctx = LocalContext.current
    val rev = customThemesRevision.intValue
    val list = remember(rev) { themesList() }
    val families = remember(rev) {
        model.cmd("choices")?.let { JSONObject(it).optJSONArray("families") }?.let { a -> (0 until a.length()).map { a.getJSONObject(it) } } ?: emptyList()
    }
    var newFrom by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val text = runCatching { ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) } }.getOrNull()
        if (text == null) { error = tw("readFailed"); return@rememberLauncherForActivityResult }
        val r = model.themeEdit(JSONObject().put("fn", "themeImport").put("text", text))
        error = r.optString("error").takeIf { it.isNotEmpty() }
        r.optJSONObject("theme")?.let { onEdit(it.optString("id")) }
    }
    Column {
        Text(tw("customThemes"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))
        val themes = list.optJSONArray("themes") ?: JSONArray()
        for (i in 0 until themes.length()) {
            val t = themes.getJSONObject(i)
            ListItem(
                headlineContent = { Text(t.optString("name")) },
                supportingContent = { Text(tw("customTheme")) },
                trailingContent = {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ThemeSwatch(t.getJSONObject("light").optString("background"), t.getJSONObject("light").optString("up"))
                        ThemeSwatch(t.getJSONObject("dark").optString("background"), t.getJSONObject("dark").optString("up"))
                    }
                },
                modifier = Modifier.clickable { onEdit(t.optString("id")) },
            )
        }
        Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalButton(onClick = { newFrom = true }) { Text(tw("newTheme")) }
            OutlinedButton(onClick = { importer.launch(arrayOf("application/json", "text/plain", "application/octet-stream")) }) { Text(tw("import")) }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) }
    }
    if (newFrom) {
        ModalBottomSheet(onDismissRequest = { newFrom = false }) {
            Text(tw("newFrom"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
            LazyColumn(Modifier.padding(bottom = 24.dp)) {
                items(families.size) { k ->
                    val f = families[k]
                    ListItem(headlineContent = { Text(f.optString("name")) }, modifier = Modifier.clickable {
                        newFrom = false
                        val r = model.themeEdit(JSONObject().put("fn", "themeCreate").put("name", tw("defaultName")).put("from", f.optString("id")))
                        error = r.optString("error").takeIf { it.isNotEmpty() }
                        r.optJSONObject("theme")?.let { t ->
                            // A new theme is picked at once (as on the Mac).
                            model.setPref(JSONObject().put("lightTheme", t.getJSONObject("light").getString("id")).put("darkTheme", t.getJSONObject("dark").getString("id")))
                            onEdit(t.optString("id"))
                        }
                    })
                }
            }
        }
    }
}

/** The editor sheet. Changes save as they're made; editing a variant shows it on the chart (the appearance switches
 *  while editing and goes back when the editor closes). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ThemeEditorSheet(model: ChartModel, themeId: String, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    var id by remember { mutableStateOf(themeId) }
    val savedAppearance = remember { model.prefs.optString("appearance", "system") }
    val showsDark = { when (model.appearance) { "dark" -> true; "light" -> false; else -> model.dark } }
    var dark by remember { mutableStateOf(showsDark()) }
    var error by remember { mutableStateOf<String?>(null) }
    var colorKey by remember { mutableStateOf<Pair<String, String>?>(null) }
    var confirm by remember { mutableStateOf<String?>(null) }
    var exportText by remember { mutableStateOf("") }
    val rev = customThemesRevision.intValue
    val list = remember(rev, id) { themesList() }
    val themes = list.optJSONArray("themes") ?: JSONArray()
    val t = (0 until themes.length()).map { themes.getJSONObject(it) }.firstOrNull { it.optString("id") == id }
    val close = {
        if (model.prefs.optString("appearance", "system") != savedAppearance) model.setPref(JSONObject().put("appearance", savedAppearance))
        onDismiss()
    }
    val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val ok = runCatching { ctx.contentResolver.openOutputStream(uri)?.use { it.write(exportText.toByteArray(Charsets.UTF_8)) } != null }.getOrDefault(false)
        error = if (ok) tw("exported") else tw("saveFailed")
    }
    if (t == null) { LaunchedEffect(Unit) { close() }; return }
    val v = t.getJSONObject(if (dark) "dark" else "light")
    val colors = v.optJSONObject("colors") ?: JSONObject()
    fun edit(req: JSONObject) { error = model.themeEdit(req.put("id", id)).optString("error").takeIf { it.isNotEmpty() } }

    ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                var name by remember(t.optString("name")) { mutableStateOf(t.optString("name")) }
                OutlinedTextField(name, { name = it }, label = { Text(tw("name")) }, singleLine = true, modifier = Modifier.fillMaxWidth(),
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { edit(JSONObject().put("fn", "themeRename").put("name", name)) }),
                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Done))
            }
            item {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    listOf(false to tw("light"), true to tw("dark")).forEachIndexed { i, (d, label) ->
                        SegmentedButton(selected = dark == d, onClick = {
                            dark = d
                            if (showsDark() != d) model.setPref(JSONObject().put("appearance", if (d) "dark" else "light"))
                        }, shape = SegmentedButtonDefaults.itemShape(i, 2)) { Text(label) }
                    }
                }
                Text(tw("note"),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp))
            }
            item {
                val lightId = t.getJSONObject("light").optString("id")
                val darkId = t.getJSONObject("dark").optString("id")
                val inUse = model.prefs.optString("lightTheme") == lightId && model.prefs.optString("darkTheme") == darkId
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(enabled = !inUse, onClick = { model.setPref(JSONObject().put("lightTheme", lightId).put("darkTheme", darkId)) }) { Text(if (inUse) tw("inUse") else tw("useButton")) }
                    OutlinedButton(onClick = {
                        val r = model.themeEdit(JSONObject().put("fn", "themeDuplicate").put("id", id))
                        error = r.optString("error").takeIf { it.isNotEmpty() }
                        r.optJSONObject("theme")?.let { id = it.optString("id") }
                    }) { Text(tw("duplicate")) }
                    OutlinedButton(onClick = {
                        val r = call(JSONObject().put("fn", "themeExport").put("id", id))?.let { JSONObject(it) }
                        exportText = r?.optString("text") ?: ""
                        if (exportText.isNotEmpty()) exporter.launch("${r?.optString("name") ?: tw("theme")}.json")
                    }) { Text(tw("export")) }
                    OutlinedButton(onClick = { confirm = "reset" }) { Text(tw("reset")) }
                    OutlinedButton(onClick = { confirm = "delete" }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(tw("delete")) }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 4.dp)) }
            }
            item {
                ListItem(headlineContent = { Text(tw("monospaced")) }, trailingContent = {
                    Switch(v.optBoolean("monospaced"), { edit(JSONObject().put("fn", "themeSetMonospaced").put("dark", dark).put("on", it)) })
                })
            }
            val groups = list.optJSONArray("colorKeys") ?: JSONArray()
            for (g in 0 until groups.length()) {
                val grp = groups.getJSONObject(g)
                val keys = grp.getJSONArray("keys").let { a -> (0 until a.length()).map { a.getJSONObject(it).optString("key") to a.getJSONObject(it).optString("title") } }
                item { Text(grp.optString("group"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 12.dp)) }
                if (keys.firstOrNull()?.first?.let { it.startsWith("ma") || it.startsWith("series") } == true) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            keys.chunked(8).forEach { row ->
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    row.forEach { (k, title) ->
                                        Box(Modifier.size(32.dp).clip(CircleShape).background(themeColor(colors.optString(k)))
                                            .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape).clickable { colorKey = k to title })
                                    }
                                }
                            }
                        }
                    }
                } else {
                    for ((k, title) in keys) item {
                        ListItem(headlineContent = { Text(title) }, trailingContent = {
                            Box(Modifier.size(28.dp).clip(CircleShape).background(themeColor(colors.optString(k))).border(1.dp, MaterialTheme.colorScheme.outline, CircleShape))
                        }, modifier = Modifier.clickable { colorKey = k to title })
                    }
                }
            }
        }
    }
    colorKey?.let { (k, title) ->
        ThemeColorSheet(title, colors.optString(k), onDismiss = { colorKey = null }) { hex ->
            edit(JSONObject().put("fn", "themeSetColor").put("dark", dark).put("key", k).put("color", hex))
        }
    }
    when (confirm) {
        "reset" -> AlertDialog(onDismissRequest = { confirm = null },
            title = { Text(tw("resetTitle")) }, text = { Text(tw("resetBody")) },
            confirmButton = { TextButton({ confirm = null; edit(JSONObject().put("fn", "themeReset")) }) { Text(tw("resetButton")) } },
            dismissButton = { TextButton({ confirm = null }) { Text(tw("cancel")) } })
        "delete" -> AlertDialog(onDismissRequest = { confirm = null },
            title = { Text(tw("deleteTitle", t.optString("name"))) }, text = { Text(tw("deleteBody")) },
            confirmButton = { TextButton({ confirm = null; edit(JSONObject().put("fn", "themeDelete")); close() }) { Text(tw("deleteButton"), color = MaterialTheme.colorScheme.error) } },
            dismissButton = { TextButton({ confirm = null }) { Text(tw("cancel")) } })
        else -> {}
    }
}

/** A color picker sheet (Android has no system one): hue, saturation and brightness sliders, a hex field and a
 *  preview. Each change applies as it's made. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ThemeColorSheet(title: String, initial: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val hsv = remember { FloatArray(3).also { android.graphics.Color.colorToHSV(android.graphics.Color.parseColor(runCatching { android.graphics.Color.parseColor(initial.take(7)); initial.take(7) }.getOrDefault("#888888")), it) } }
    var h by remember { mutableFloatStateOf(hsv[0]) }
    var s by remember { mutableFloatStateOf(hsv[1]) }
    var b by remember { mutableFloatStateOf(hsv[2]) }
    val current = Color(android.graphics.Color.HSVToColor(floatArrayOf(h, s, b)))
    var text by remember { mutableStateOf(themeHex(current)) }
    fun changed() { val hex = themeHex(Color(android.graphics.Color.HSVToColor(floatArrayOf(h, s, b)))); text = hex; onPick(hex) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(start = 24.dp, end = 24.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.size(40.dp).clip(RoundedCornerShape(8.dp)).background(current).border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(8.dp)))
                Text(title, style = MaterialTheme.typography.titleLarge)
            }
            Text("Hue", style = MaterialTheme.typography.labelMedium)
            Box(Modifier.fillMaxWidth().height(10.dp).clip(RoundedCornerShape(5.dp))
                .background(Brush.horizontalGradient((0..6).map { Color(android.graphics.Color.HSVToColor(floatArrayOf(it * 60f, 1f, 1f))) })))
            Slider(h, { h = it; changed() }, valueRange = 0f..360f)
            Text("Saturation", style = MaterialTheme.typography.labelMedium)
            Slider(s, { s = it; changed() }, valueRange = 0f..1f)
            Text("Brightness", style = MaterialTheme.typography.labelMedium)
            Slider(b, { b = it; changed() }, valueRange = 0f..1f)
            OutlinedTextField(text, { t ->
                text = t
                val c = runCatching { android.graphics.Color.parseColor(if (t.startsWith("#")) t else "#$t") }.getOrNull()
                if (c != null && t.trimStart('#').length == 6) {
                    val o = FloatArray(3); android.graphics.Color.colorToHSV(c, o); h = o[0]; s = o[1]; b = o[2]
                    onPick(themeHex(Color(c)))
                }
            }, label = { Text("Hex") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            TextButton(onClick = onDismiss, modifier = Modifier.align(Alignment.End)) { Text(w("done")) }
        }
    }
}
