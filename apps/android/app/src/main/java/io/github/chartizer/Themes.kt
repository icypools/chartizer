package io.github.chartizer

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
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
    val r = callJson(JSONObject().put("fn", "themeDemo")) ?: return null
    r.optJSONObject("prefs")?.let { applyPrefsAll(it) }
    customThemesRevision.intValue++
    return r.optJSONObject("theme")
}

private fun themesList(): JSONObject = callJson(JSONObject().put("fn", "themesList")) ?: JSONObject()

/** Runs an edit: saves themes.json and redraws (a theme just made is picked, a deleted one in use falls back to
 *  Paper). The reply, which may hold "error". */
private fun ChartModel.themeEdit(req: JSONObject): JSONObject {
    val r = callJson(req) ?: JSONObject().put("error", w("noAnswer"))
    if (r.has("error")) return r
    r.optString("file").takeIf { it.isNotEmpty() }?.let { writeUser(customThemesFile, it) }
    setPref(r.optJSONObject("prefs") ?: JSONObject())
    customThemesRevision.intValue++
    return r
}

/** The theme the editor debug hook opens: the one in use if custom, else the first, else the sample theme. */
fun ChartModel.themeForEditorHook(): String {
    val themes = themesList().optJSONArray("themes") ?: JSONArray()
    val ids = (0 until themes.length()).map { themes.getJSONObject(it).optString("id") }
    val current = ask("choices")?.optJSONArray("families").objects().firstOrNull { it.optBoolean("current") }?.optString("id")
    return ids.firstOrNull { it == current } ?: ids.firstOrNull() ?: customThemeDemo()?.optString("id") ?: ""
}

private fun hsvOf(c: Color) = FloatArray(3).also { android.graphics.Color.colorToHSV(android.graphics.Color.rgb(c.red, c.green, c.blue), it) }

private fun themeHex(c: Color): String {
    val b = { x: Float -> Math.round(x.coerceIn(0f, 1f) * 255) }
    return "#%02X%02X%02X".format(b(c.red), b(c.green), b(c.blue))
}

/** A theme's small sample chart, the core's drawing. */
@Composable
private fun ThemePreview(id: String, modifier: Modifier = Modifier) {
    androidx.compose.foundation.layout.Spacer(modifier.height(44.dp).drawWithCache {
        customThemesRevision.intValue  // an edited theme draws again
        val r = call(JSONObject().put("fn", "themePreview").put("id", id).put("w", (size.width / density).toDouble()).put("h", (size.height / density).toDouble()))
        val ops = r?.let { JSONObject(it).optString("ops") } ?: "[]"
        onDrawBehind { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, ops, density) } }
    })
}

/** Exports a theme to a file the person places; `done` gets what went wrong, null when nothing. */
@Composable
private fun rememberThemeExport(done: (String?) -> Unit): (String) -> Unit {
    val ctx = LocalContext.current
    var text by remember { mutableStateOf("") }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val ok = runCatching { ctx.contentResolver.openOutputStream(uri)?.use { it.write(text.toByteArray(Charsets.UTF_8)) } != null }.getOrDefault(false)
        done(if (ok) null else tw("saveFailed"))
    }
    return { id ->
        val r = callJson(JSONObject().put("fn", "themeExport").put("id", id))
        text = r?.optString("text") ?: ""
        if (text.isNotEmpty()) launcher.launch("${r?.optString("name") ?: tw("theme")}.json")
    }
}

@Composable
private fun DeleteThemeDialog(name: String, onDismiss: () -> Unit, onDelete: () -> Unit) = AlertDialog(onDismissRequest = onDismiss,
    title = { Text(tw("deleteTitle", name)) }, text = { Text(tw("deleteBody")) },
    confirmButton = { TextButton(onDelete) { Text(tw("deleteButton"), color = MaterialTheme.colorScheme.error) } },
    dismissButton = { TextButton(onDismiss) { Text(tw("cancel")) } })

/** A theme family's menu (theme.rs `picker`), for a long press on it: edit, duplicate, export and delete one of yours,
 *  or a copy of a built-in one to change. `said`: what went wrong, "" for nothing. */
@Composable
private fun ThemeMenu(model: ChartModel, f: JSONObject, open: Boolean, close: () -> Unit, onEdit: (String) -> Unit, said: (String) -> Unit) {
    val id = f.optString("id")
    val name = f.optString("name")
    var deleting by remember { mutableStateOf(false) }
    val export = rememberThemeExport { said(it ?: "") }
    fun make(req: JSONObject) {
        val r = model.themeEdit(req)
        said(r.optString("error"))
        r.optJSONObject("theme")?.let { onEdit(it.optString("id")) }
    }
    DropdownMenu(open, close) {
        CoreMenuItems(f.optJSONArray("menu") ?: JSONArray(), close, run = { item ->
            when (item) {
                "edit" -> onEdit(id)
                "duplicate" -> make(JSONObject().put("fn", "themeDuplicate").put("id", id))
                "customize" -> make(JSONObject().put("fn", "themeCreate").put("name", tw("copyName", name)).put("from", id))
                "export" -> export(id)
                "delete" -> deleting = true
            }
        })
    }
    if (deleting) DeleteThemeDialog(name, { deleting = false }) { deleting = false; said(model.themeEdit(JSONObject().put("fn", "themeDelete").put("id", id)).optString("error")) }
}

/** The theme picker at the top of the chart style settings (the Mac's ThemePicker): the appearance, then a tile for
 *  each theme family with its light and dark charts side by side, the ones in use outlined, and the way back to the
 *  theme's own colors. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun ThemePicker(model: ChartModel) {
    var menu by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf("") }
    editing?.let { ThemeEditorSheet(model, it) { editing = null } }
    val p = model.prefs
    val choices = remember(p.toString(), customThemesRevision.intValue) { model.ask("choices") ?: JSONObject() }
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
        Text(choices.optString("note"),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        for (row in families.chunked(3)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (f in row) {
                    val (light, dark) = f.optString("light") to f.optString("dark")
                    val shape = RoundedCornerShape(6.dp)
                    val used = Modifier.border(2.dp, MaterialTheme.colorScheme.primary, shape)
                    // Both halves are in use, or one theme's light half with another's dark.
                    val both = f.optBoolean("picked")
                    fun half(key: String) = if (!both && f.optBoolean(key)) used else Modifier
                    fun pick() = model.setPref(JSONObject().put("lightTheme", light).put("darkTheme", dark))
                    Column(
                        Modifier.weight(1f).combinedClickable(onClickLabel = f.optString("tile"), onLongClick = { menu = f.optString("id") }, onClick = ::pick),
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        Row(Modifier.clip(shape).then(if (both) used else Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape))) {
                            ThemePreview(light, Modifier.weight(1f).then(half("lightPicked")))
                            ThemePreview(dark, Modifier.weight(1f).then(half("darkPicked")))
                        }
                        Text(f.optString("name"), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        // Edited, it is the one the chart shows.
                        ThemeMenu(model, f, menu == f.optString("id"), { menu = null }, { if (it == f.optString("id")) pick(); editing = it }) { error = it }
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        if (error.isNotEmpty()) Text(error, color = MaterialTheme.colorScheme.error)
        OutlinedButton(onClick = { model.cmd("resetColors"); model.afterSettingsChange() }) { Text(tw("resetToTheme")) }
        Text(tw("resetToThemeHelp"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun ThemeSwatch(bg: String?, up: String?) {
    Box(
        Modifier.size(width = 28.dp, height = 18.dp).clip(RoundedCornerShape(4.dp))
            .background(Brush.horizontalGradient(0.6f to hexColor(bg), 0.6f to hexColor(up)))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(4.dp))
    )
}

private var themeWords: JSONObject? = null
/** A word of the theme list and editor, the core's ({name} filled in). */
private fun tw(key: String, name: String = ""): String {
    val w = themeWords ?: (themesList().optJSONObject("words") ?: JSONObject()).also { themeWords = it }
    return w.optString(key).replace("{name}", name)
}

/** Settings' "Custom Themes" section: each theme (opens the editor; a long press its menu), a new one from a family, and import. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun CustomThemesSection(model: ChartModel, onEdit: (String) -> Unit) {
    val ctx = LocalContext.current
    val rev = customThemesRevision.intValue
    val list = remember(rev) { themesList() }
    val families = remember(rev) {
        model.ask("choices")?.optJSONArray("families")?.let { a -> (0 until a.length()).map { a.getJSONObject(it) } } ?: emptyList()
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
            var menu by remember { mutableStateOf(false) }
            Box {
              families.firstOrNull { it.optString("id") == t.optString("id") }?.let { f ->
                  ThemeMenu(model, f, menu, { menu = false }, onEdit) { e -> error = e.takeIf { it.isNotEmpty() } }
              }
              ListItem(
                headlineContent = { Text(t.optString("name")) },
                supportingContent = { Text(tw("customTheme")) },
                trailingContent = {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        ThemeSwatch(t.getJSONObject("light").optString("background"), t.getJSONObject("light").optString("up"))
                        ThemeSwatch(t.getJSONObject("dark").optString("background"), t.getJSONObject("dark").optString("up"))
                    }
                },
                modifier = Modifier.combinedClickable(onLongClick = { menu = true }) { onEdit(t.optString("id")) },
              )
            }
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
                        r.optJSONObject("theme")?.let { t -> onEdit(t.optString("id")) }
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
    var id by remember { mutableStateOf(themeId) }
    val savedAppearance = remember { model.prefs.optString("appearance", "system") }
    val showsDark = { when (model.appearance) { "dark" -> true; "light" -> false; else -> model.dark } }
    var dark by remember { mutableStateOf(showsDark()) }
    var error by remember { mutableStateOf<String?>(null) }
    var exported by remember { mutableStateOf(false) }
    var colorKey by remember { mutableStateOf<Pair<String, String>?>(null) }
    var confirm by remember { mutableStateOf<String?>(null) }
    val rev = customThemesRevision.intValue
    val list = remember(rev, id) { themesList() }
    val themes = list.optJSONArray("themes") ?: JSONArray()
    val t = (0 until themes.length()).map { themes.getJSONObject(it) }.firstOrNull { it.optString("id") == id }
    val close = {
        if (model.prefs.optString("appearance", "system") != savedAppearance) model.setPref(JSONObject().put("appearance", savedAppearance))
        onDismiss()
    }
    val export = rememberThemeExport { exported = it == null; error = it }
    if (t == null) { LaunchedEffect(Unit) { close() }; return }
    val v = t.getJSONObject(if (dark) "dark" else "light")
    val colors = v.optJSONObject("colors") ?: JSONObject()
    fun edit(req: JSONObject) { exported = false; error = model.themeEdit(req.put("id", id)).optString("error").takeIf { it.isNotEmpty() } }

    ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                DraftField(tw("name"), t.optString("name"), Modifier.fillMaxWidth()) { edit(JSONObject().put("fn", "themeRename").put("name", it)) }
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
                    OutlinedButton(onClick = { export(id) }) { Text(tw("export")) }
                    OutlinedButton(onClick = { confirm = "reset" }) { Text(tw("reset")) }
                    OutlinedButton(onClick = { confirm = "delete" }, colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(tw("delete")) }
                }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 4.dp)) }
                if (exported) Text(tw("exported"), color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp))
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
                if (grp.optBoolean("swatches")) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            keys.chunked(8).forEach { row ->
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    row.forEach { (k, title) ->
                                        Box(Modifier.size(32.dp).clip(CircleShape).background(hexColor(colors.optString(k)))
                                            .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape).clickable { colorKey = k to title })
                                    }
                                }
                            }
                        }
                    }
                } else {
                    for ((k, title) in keys) item {
                        ListItem(headlineContent = { Text(title) }, trailingContent = {
                            Box(Modifier.size(28.dp).clip(CircleShape).background(hexColor(colors.optString(k))).border(1.dp, MaterialTheme.colorScheme.outline, CircleShape))
                        }, modifier = Modifier.clickable { colorKey = k to title })
                    }
                }
            }
        }
    }
    colorKey?.let { (k, title) ->
        ColorSheet(title, colors.optString(k), onDismiss = { colorKey = null }) { hex ->
            edit(JSONObject().put("fn", "themeSetColor").put("dark", dark).put("key", k).put("color", hex))
        }
    }
    when (confirm) {
        "reset" -> AlertDialog(onDismissRequest = { confirm = null },
            title = { Text(tw("resetTitle")) }, text = { Text(tw("resetBody")) },
            confirmButton = { TextButton({ confirm = null; edit(JSONObject().put("fn", "themeReset")) }) { Text(tw("resetButton")) } },
            dismissButton = { TextButton({ confirm = null }) { Text(tw("cancel")) } })
        "delete" -> DeleteThemeDialog(t.optString("name"), { confirm = null }) { confirm = null; edit(JSONObject().put("fn", "themeDelete")); close() }
        else -> {}
    }
}

/** A color picker sheet (Android has no system one): the core's swatches, hue, saturation and brightness sliders, a
 *  hex field and a preview. A swatch, a slider let go or a full hex code applies. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ColorSheet(title: String, initial: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val hsv = remember { hsvOf(hexColor(initial)) }
    var h by remember { mutableFloatStateOf(hsv[0]) }
    var s by remember { mutableFloatStateOf(hsv[1]) }
    var b by remember { mutableFloatStateOf(hsv[2]) }
    val current = Color(android.graphics.Color.HSVToColor(floatArrayOf(h, s, b)))
    var text by remember { mutableStateOf(themeHex(current)) }
    fun take(hex: String) { val o = hsvOf(hexColor(hex)); h = o[0]; s = o[1]; b = o[2]; onPick(hex) }
    val picked = { text = themeHex(current); onPick(text) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(start = 24.dp, end = 24.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.size(40.dp).clip(RoundedCornerShape(8.dp)).background(current).border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(8.dp)))
                Text(title, style = MaterialTheme.typography.titleLarge)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for (c in swatches) {
                    val on = c.equals(text, ignoreCase = true)
                    Box(Modifier.size(32.dp).clip(CircleShape).background(hexColor(c))
                        .border(if (on) 3.dp else 1.dp, if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant, CircleShape)
                        .clickable { text = c; take(c) })
                }
            }
            Text(w("hue"), style = MaterialTheme.typography.labelMedium)
            Box(Modifier.fillMaxWidth().height(10.dp).clip(RoundedCornerShape(5.dp))
                .background(Brush.horizontalGradient((0..6).map { Color(android.graphics.Color.HSVToColor(floatArrayOf(it * 60f, 1f, 1f))) })))
            Slider(h, { h = it }, valueRange = 0f..360f, onValueChangeFinished = picked)
            Text(w("saturation"), style = MaterialTheme.typography.labelMedium)
            Slider(s, { s = it }, onValueChangeFinished = picked)
            Text(w("brightness"), style = MaterialTheme.typography.labelMedium)
            Slider(b, { b = it }, onValueChangeFinished = picked)
            OutlinedTextField(text, { t ->
                text = t
                val hex = "#" + t.trimStart('#')
                if (hex.length == 7 && runCatching { android.graphics.Color.parseColor(hex) }.isSuccess) take(hex)
            }, label = { Text(w("hex")) }, singleLine = true, modifier = Modifier.fillMaxWidth())
            TextButton(onClick = onDismiss, modifier = Modifier.align(Alignment.End)) { Text(w("done")) }
        }
    }
}
