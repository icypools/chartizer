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
import androidx.compose.foundation.lazy.items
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

// Themes of one's own: made from a theme family, every color editable, rename, duplicate, reset, delete, export to a file
// and import from one (the system's document picker). What there is and what each step does is the core's (look.rs).
// Debug hooks: popup=theme-demo (a sample custom theme, picked), tab=settings popup=theme-edit.

private fun hsvOf(c: Color) = FloatArray(3).also { android.graphics.Color.colorToHSV(android.graphics.Color.rgb(c.red, c.green, c.blue), it) }

private fun themeHex(c: Color): String {
    val b = { x: Float -> Math.round(x.coerceIn(0f, 1f) * 255) }
    return "#%02X%02X%02X".format(b(c.red), b(c.green), b(c.blue))
}

/** A theme's small sample chart, the core's drawing. */
@Composable
private fun ThemePreview(model: ChartModel, id: String, modifier: Modifier = Modifier) {
    androidx.compose.foundation.layout.Spacer(modifier.height(44.dp).drawWithCache {
        model.revision("themes")  // an edited theme draws again
        val ops = core("themePreview", "id" to id, "w" to (size.width / density).toDouble(), "h" to (size.height / density).toDouble()).optString("ops", "[]")
        onDrawBehind { drawIntoCanvas { ChartPainter.paint(it.nativeCanvas, ops, density) } }
    })
}

/** The steps of a page of themes (`themeDo`) and what they lead to: the question before one, the editor, the file an export
 *  goes to, what to say of it. */
class ThemeSteps {
    var editing by mutableStateOf<String?>(null)
    var said by mutableStateOf<Pair<String, Boolean>?>(null)
        private set
    internal var question by mutableStateOf<Pair<JSONObject, () -> Unit>?>(null)
    internal var file by mutableStateOf<JSONObject?>(null)
    fun say(text: String, bad: Boolean) { said = (text to bad).takeIf { text.isNotEmpty() } }

    fun act(op: String, vararg args: Pair<String, Any?>) {
        val r = core("themeDo", "op" to op, *args)
        r.text("edit").ifEmpty { null }?.let { editing = it }
        r.optJSONObject("ask")?.let { q -> question = q to { act(op, *args, "sure" to true) } }
        r.optJSONObject("export")?.let { file = it }
        say(r.text("error").ifEmpty { r.text("said") }, r.has("error"))
    }
}

@Composable
private fun rememberThemeSteps(): ThemeSteps {
    val ctx = LocalContext.current
    val steps = remember { ThemeSteps() }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        val text = steps.file?.text("text")
        steps.file = null
        if (uri == null || text == null) return@rememberLauncherForActivityResult
        val ok = runCatching { ctx.contentResolver.openOutputStream(uri, "wt")!!.use { it.write(text.toByteArray(Charsets.UTF_8)) } }.isSuccess
        steps.say(w(if (ok) "themes.exported" else "themes.saveFailed"), !ok)
    }
    LaunchedEffect(steps.file) { steps.file?.let { saver.launch("${it.text("name")}.json") } }
    steps.question?.let { (q, yes) -> ConfirmDialog(q, { steps.question = null }, yes) }
    return steps
}

@Composable
private fun ThemeSaid(steps: ThemeSteps, modifier: Modifier = Modifier) {
    steps.said?.let { (text, bad) -> Text(text, modifier, color = if (bad) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant) }
}

/** The picker as the core has it (`themes`), read again when a theme or the choice changes. */
@Composable
private fun themes(model: ChartModel): JSONObject = remember(model.revision("themes"), model.revision("prefs"), model.revision("theme")) { core("themes") }

/** A theme family's menu, for a long press on it: edit, duplicate, export and delete one of yours, or a copy of a built-in
 *  one to change. */
@Composable
private fun ThemeMenu(steps: ThemeSteps, f: JSONObject, open: Boolean, close: () -> Unit) {
    DropdownMenu(open, close) { CoreMenuItems(f.optJSONArray("menu") ?: JSONArray(), close, run = { steps.act(it, "id" to f.text("id")) }) }
}

/** The theme picker at the top of the chart style settings (the Mac's ThemePicker): the appearance, then a tile for
 *  each theme family with its light and dark charts side by side, the ones in use outlined, and the way back to the
 *  theme's own colors. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun ThemePicker(model: ChartModel) {
    var menu by remember { mutableStateOf<String?>(null) }
    val steps = rememberThemeSteps()
    steps.editing?.let { key(it) { ThemeEditorSheet(model, it) { steps.editing = null } } }
    val page = themes(model)
    val modes = page.optJSONArray("appearances").pairs()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(w("theme"), style = MaterialTheme.typography.titleSmall)
        // The core's full labels, as on the Mac; no check mark, so they fit a phone's width.
        Segments(modes.map { it.second }, modes.indexOfFirst { it.first == page.text("appearance") }, check = false) { steps.act("appearance", "value" to modes[it].first) }
        Text(page.text("note"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        for (row in page.optJSONArray("families").objects().chunked(3)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (f in row) {
                    val id = f.text("id")
                    val shape = RoundedCornerShape(6.dp)
                    val used = Modifier.border(2.dp, MaterialTheme.colorScheme.primary, shape)
                    // Both halves are in use, or one theme's light half with another's dark.
                    val both = f.optBoolean("picked")
                    fun half(key: String) = if (!both && f.optBoolean(key)) used else Modifier
                    Column(
                        Modifier.weight(1f).combinedClickable(onClickLabel = f.text("tile"), onLongClick = { menu = id }) { steps.act("use", "id" to id) },
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        Row(Modifier.clip(shape).then(if (both) used else Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape))) {
                            ThemePreview(model, f.text("light"), Modifier.weight(1f).then(half("lightPicked")))
                            ThemePreview(model, f.text("dark"), Modifier.weight(1f).then(half("darkPicked")))
                        }
                        Text(f.text("name"), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        ThemeMenu(steps, f, menu == id) { menu = null }
                    }
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        ThemeSaid(steps)
        OutlinedButton(onClick = { model.edit("resetColors") }) { Text(w("themes.resetToTheme")) }
        Text(w("themes.resetToThemeHelp"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun ThemeSwatch(colors: List<String>) {
    Box(
        Modifier.size(width = 28.dp, height = 18.dp).clip(RoundedCornerShape(4.dp))
            .background(Brush.horizontalGradient(0.6f to hexColor(colors[0]), 0.6f to hexColor(colors[1])))
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(4.dp))
    )
}

/** Settings' "Custom Themes" section: each theme (opens the editor; a long press its menu), a new one from a family, and
 *  import. `editAtStart`: the debug hook's editor. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun CustomThemesSection(model: ChartModel, editAtStart: Boolean) {
    val ctx = LocalContext.current
    val steps = rememberThemeSteps()
    LaunchedEffect(Unit) { if (editAtStart) steps.act("edit") }
    steps.editing?.let { key(it) { ThemeEditorSheet(model, it) { steps.editing = null } } }
    val families = themes(model).optJSONArray("families").objects()
    var newFrom by remember { mutableStateOf(false) }
    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val text = runCatching { ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) } }.getOrNull()
        if (text == null) steps.say(w("themes.readFailed"), true) else steps.act("import", "text" to text)
    }
    Column {
        Text(w("themes.customThemes"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))
        for (f in families.filter { it.optBoolean("custom") }) key(f.text("id")) {
            var menu by remember { mutableStateOf(false) }
            Box {
                ThemeMenu(steps, f, menu) { menu = false }
                ListItem(
                    headlineContent = { Text(f.text("name")) },
                    supportingContent = { Text(w("themes.customTheme")) },
                    trailingContent = {
                        val swatches = f.optJSONArray("swatches")
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { for (i in 0 until (swatches?.length() ?: 0)) ThemeSwatch(swatches!!.getJSONArray(i).strings()) }
                    },
                    modifier = Modifier.combinedClickable(onLongClick = { menu = true }) { steps.act("edit", "id" to f.text("id")) },
                )
            }
        }
        Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalButton(onClick = { newFrom = true }) { Text(w("themes.newTheme")) }
            OutlinedButton(onClick = { importer.launch(jsonTypes) }) { Text(w("themes.import")) }
        }
        ThemeSaid(steps, Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
    }
    if (newFrom) {
        ModalBottomSheet(onDismissRequest = { newFrom = false }) {
            Text(w("themes.newFrom"), style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
            LazyColumn(Modifier.padding(bottom = 24.dp)) {
                items(families) { f ->
                    ListItem(headlineContent = { Text(f.text("name")) }, modifier = Modifier.clickable { newFrom = false; steps.act("new", "from" to f.text("id")) })
                }
            }
        }
    }
}

/** The editor sheet: every change is saved and shows on the chart at once, which shows the variant being edited as long as
 *  this is open. A copy made here is edited next. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ThemeEditorSheet(model: ChartModel, themeId: String, onDismiss: () -> Unit) {
    val steps = rememberThemeSteps()
    val id = steps.editing ?: themeId
    var color by remember { mutableStateOf<JSONObject?>(null) }
    DisposableEffect(id) { onDispose { core("themeClose", "id" to id) } }
    val t = remember(id, model.revision("themes"), model.revision("prefs"), model.revision("theme")) { core("themeEditor", "id" to id) }
    if (t.has("gone")) { LaunchedEffect(Unit) { onDismiss() }; return }
    fun edit(op: String, vararg args: Pair<String, Any?>) = steps.act(op, "id" to id, *args)

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(Modifier.fillMaxWidth(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item { key(id) { DraftField(w("name"), t.text("name"), Modifier.fillMaxWidth()) { edit("rename", "name" to it) } } }
            item {
                val variants = t.optJSONArray("variants").pairs()
                Segments(variants.map { it.second }, variants.indexOfFirst { it.first == t.text("variant") }) { edit("variant", "value" to variants[it].first) }
                Text(w("themes.note"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 4.dp))
            }
            item {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (it in t.optJSONArray("menu").objects().filter { it.has("id") })
                        OutlinedButton(onClick = { edit(it.text("id")) }, colors = if (it.optBoolean("destructive")) ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error) else ButtonDefaults.outlinedButtonColors()) { Text(it.text("label")) }
                }
                ThemeSaid(steps, Modifier.padding(top = 4.dp))
            }
            item {
                ListItem(headlineContent = { Text(w("themes.monospaced")) }, trailingContent = { Switch(t.optBoolean("monospaced"), { edit("monospaced", "on" to it) }) })
            }
            for (group in t.optJSONArray("groups").objects()) {
                val keys = group.optJSONArray("keys").objects()
                item { Text(group.text("group"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 12.dp)) }
                if (group.optBoolean("swatches")) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            keys.chunked(8).forEach { row ->
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    row.forEach { k ->
                                        Box(Modifier.size(32.dp).clip(CircleShape).background(hexColor(k.text("color")))
                                            .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape).clickable(onClickLabel = k.text("title")) { color = k })
                                    }
                                }
                            }
                        }
                    }
                } else items(keys) { k ->
                    ListItem(headlineContent = { Text(k.text("title")) }, trailingContent = {
                        Box(Modifier.size(28.dp).clip(CircleShape).background(hexColor(k.text("color"))).border(1.dp, MaterialTheme.colorScheme.outline, CircleShape))
                    }, modifier = Modifier.clickable { color = k })
                }
            }
        }
    }
    color?.let { k -> ColorSheet(k.text("title"), k.text("color"), onDismiss = { color = null }) { edit("color", "key" to k.text("key"), "color" to it) } }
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
