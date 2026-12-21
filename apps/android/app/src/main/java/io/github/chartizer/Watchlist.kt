package io.github.chartizer

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

private fun op(name: String, vararg kv: Pair<String, Any?>) = JSONObject().apply {
    put("op", name)
    kv.forEach { (k, v) -> put(k, v ?: JSONObject.NULL) }
}

/** A section's name as every platform shows it ("STOCKS" → "Stocks", menus.rs `section_title`). */
private fun titlecase(s: String) = call(JSONObject().put("fn", "sectionTitle").put("name", s))?.let { JSONObject(it).optString("title") } ?: s

/** A name prompt for lists and sections. */
@Composable
fun NameDialog(title: String, initial: String = "", onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(value = text, onValueChange = { text = it }, singleLine = true) },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { onSave(text.trim()); onDismiss() }) { Text("Save") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/** Watchlist tab: the list menu in the title, + to add, long-press a row for its menu, swipe left to remove.
 *  Every edit is a JSON operation the Rust core applies (WatchlistFile::apply), as on Linux and Windows. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun WatchlistScreen(model: ChartModel, popup: String?, open: (String) -> Unit) {
    var listMenu by remember { mutableStateOf(popup == "lists") }
    val undoScope = rememberCoroutineScope()
    var adding by remember { mutableStateOf(popup == "add") }
    var naming by remember { mutableStateOf<Triple<String, String, (String) -> Unit>?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    var flagColors by remember { mutableStateOf(false) }
    // Debug hooks popup=row:<i> (a row's menu) and contract-row:<i> (that menu's Contract submenu).
    var rowMenu by remember { mutableStateOf(popup?.removePrefix("row:")?.removePrefix("contract-row:")?.toIntOrNull() ?: -1) }
    fun edit(o: JSONObject) { model.editList(o) }

    Column {
        TopAppBar(
            windowInsets = WindowInsets(0, 0, 0, 0),
            title = {
                Box {
                    TextButton(onClick = { listMenu = true }) {
                        Text(model.listName, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface)
                        Icon(Icons.Filled.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurface)
                    }
                    DropdownMenu(expanded = listMenu, onDismissRequest = { listMenu = false }) {
                        UndoRedoItems(model, onDone = { listMenu = false }) { op -> undoScope.launch { model.undoRedo(op, model.demoMode) } }
                        model.lists.forEach { (id, name) ->
                            DropdownMenuItem(
                                text = { Text(name) },
                                leadingIcon = { if (id == model.listId) Icon(Icons.Filled.Check, null) else Spacer(Modifier.size(24.dp)) },
                                onClick = { listMenu = false; edit(op("select", "id" to id)) },
                            )
                        }
                        HorizontalDivider()
                        DropdownMenuItem(text = { Text("New List…") }, onClick = {
                            listMenu = false; naming = Triple("New Watchlist", "") { n -> edit(op("newList", "name" to n, "id" to model.newId())) }
                        })
                        DropdownMenuItem(text = { Text("Rename List…") }, onClick = {
                            listMenu = false; naming = Triple("Rename Watchlist", model.listName) { n -> edit(op("renameList", "id" to model.listId, "name" to n)) }
                        })
                        DropdownMenuItem(text = { Text("Move List Up") }, onClick = { listMenu = false; edit(op("moveList", "id" to model.listId, "by" to -1)) })
                        DropdownMenuItem(text = { Text("Move List Down") }, onClick = { listMenu = false; edit(op("moveList", "id" to model.listId, "by" to 1)) })
                        DropdownMenuItem(text = { Text("Add Section…") }, onClick = {
                            listMenu = false; naming = Triple("New Section", "") { n -> edit(op("addSection", "name" to n)) }
                        })
                        HorizontalDivider()
                        DropdownMenuItem(text = { Text("Delete List", color = MaterialTheme.colorScheme.error) }, onClick = { listMenu = false; confirmDelete = true })
                    }
                }
            },
            actions = { IconButton(onClick = { adding = true }) { Icon(Icons.Filled.Add, "Add symbol") } },
        )
        // Every watchlist as a tab, like the Mac's tab strip; tap one to show it.
        if (model.lists.size > 1) {
            val sel = model.lists.indexOfFirst { it.first == model.listId }.coerceAtLeast(0)
            PrimaryScrollableTabRow(selectedTabIndex = sel, edgePadding = 8.dp) {
                model.lists.forEachIndexed { i, (id, name) ->
                    Tab(selected = i == sel, onClick = { if (id != model.listId) edit(op("select", "id" to id)) }, text = { Text(name, maxLines = 1) })
                }
            }
        }
        // Rows under a folded section are hidden (the header stays).
        val shown = run {
            var folded = false
            model.rows.withIndex().filter { (_, r) -> if (r.section) { folded = model.isCollapsed(r.name); true } else !folded }
        }
        LazyColumn(Modifier.fillMaxSize()) {
            items(shown, key = { it.value.symbol }) { (i, r) ->
                Box {
                    if (r.section) {
                        // Tap to fold it; long-press to rename or remove it.
                        Row(
                            Modifier.fillMaxWidth().combinedClickable(onClick = { model.toggleCollapsed(r.name) }, onLongClick = { rowMenu = i })
                                .padding(start = 12.dp, top = 16.dp, bottom = 4.dp, end = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(if (model.isCollapsed(r.name)) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.Filled.KeyboardArrowDown,
                                if (model.isCollapsed(r.name)) "Expand section" else "Collapse section",
                                tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp).padding(end = 2.dp))
                            Text(r.name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary, modifier = Modifier.weight(1f))
                        }
                    } else {
                        val dismiss = rememberSwipeToDismissBoxState(confirmValueChange = { v ->
                            if (v == SwipeToDismissBoxValue.EndToStart) { edit(op("remove", "symbol" to r.symbol)); true } else false
                        })
                        SwipeToDismissBox(
                            state = dismiss, enableDismissFromStartToEnd = false,
                            backgroundContent = {
                                Box(Modifier.fillMaxSize().padding(horizontal = 20.dp), contentAlignment = Alignment.CenterEnd) {
                                    Icon(Icons.Filled.Delete, "Remove", tint = MaterialTheme.colorScheme.error)
                                }
                            },
                        ) { QuoteRow(model, r, onClick = { open(r.symbol) }, onLongClick = { rowMenu = i }) }
                    }
                    DropdownMenu(expanded = rowMenu == i, onDismissRequest = { rowMenu = -1 }, offset = androidx.compose.ui.unit.DpOffset(120.dp, 0.dp)) {
                        if (r.section) CoreMenuItems(remember(r.name, model.isCollapsed(r.name)) {
                            call(JSONObject().put("fn", "sectionMenu").put("name", r.name).put("collapsed", model.isCollapsed(r.name)))?.let { JSONArray(it) } ?: JSONArray()
                        }, run = { id ->
                            rowMenu = -1
                            when (id) {
                                "toggle" -> model.toggleCollapsed(r.name)
                                "rename" -> naming = Triple("Rename Section", titlecase(r.name)) { n -> edit(op("renameSection", "old" to r.name, "name" to n)) }
                                "addSection" -> naming = Triple("New Section", "") { n -> edit(op("addSection", "name" to n)) }
                                "removeSection" -> edit(op("removeSection", "name" to r.name))
                                "deleteSection" -> edit(op("deleteSection", "name" to r.name))
                            }
                        })
                        else CoreMenuItems(remember(r.symbol, model.rows, model.flagView) { model.rowMenu(r.symbol) }, startIn = if (popup?.startsWith("contract-row:") == true) "contract" else null, run = { id ->
                            rowMenu = -1
                            val head = id.substringBefore(':'); val arg = id.substringAfter(':', "")
                            when (head) {
                                "open" -> open(r.symbol)
                                "compare" -> model.addCompare(r.symbol, model.demoMode, undoScope)
                                "flag" -> model.flagEdit(JSONObject().put("op", "set").put("symbol", r.symbol).put("color", arg))
                                "flagColors" -> flagColors = true
                                "unflag" -> model.flagEdit(JSONObject().put("op", "clear").put("symbol", r.symbol))
                                "unflagAll" -> model.flagEdit(JSONObject().put("op", "clearAll"))
                                "editPortfolio" -> { model.portfoliosRequested = true; open(r.symbol) }
                                "contract" -> if (arg != r.symbol) {
                                    val charted = Core.take(Core.lib.cz_chart_symbol(model.handle)) == r.symbol
                                    edit(op("replace", "symbol" to r.symbol, "with" to arg))
                                    if (charted) undoScope.launch { model.load(arg, null, model.demoMode) }
                                }
                                // One step past the next ticker up or down (section headers aren't steps).
                                "moveUp" -> model.rows.lastOrNull { !it.section && it.index < r.index }?.let { edit(op("move", "from" to r.index, "to" to it.index)) }
                                "moveDown" -> model.rows.firstOrNull { !it.section && it.index > r.index }?.let { edit(op("move", "from" to r.index, "to" to it.index + 1)) }
                                "section" -> edit(op("moveToSection", "symbol" to r.symbol, "section" to arg.ifEmpty { null }))
                                "addSectionAbove" -> naming = Triple("New Section", "") { n -> edit(op("addSection", "name" to n, "before" to r.symbol)) }
                                "remove" -> edit(op("remove", "symbol" to r.symbol))
                            }
                        })
                    }
                }
            }
        }
    }
    if (flagColors) FlagColorsDialog(model) { flagColors = false }
    if (adding) AddDialog(model, onDismiss = { adding = false }) { sym, sec -> edit(op("add", "symbol" to sym, "section" to sec)) }
    naming?.let { (t, init, f) -> NameDialog(t, init, onDismiss = { naming = null }, onSave = f) }
    if (confirmDelete) AlertDialog(
        onDismissRequest = { confirmDelete = false },
        title = { Text("Delete “${model.listName}”?") },
        text = { Text("Its symbols are removed with it.") },
        confirmButton = { TextButton(onClick = { confirmDelete = false; edit(op("deleteList", "id" to model.listId)) }) { Text("Delete", color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
    )
}

/** What a quote shows (the core's format.rs quote_text): price, change, direction, and the extended-hours line. */
private fun quoteText(price: Double, prev: Double, ext: Pair<Double, String>?): JSONObject {
    val q = JSONArray().put(price).put(prev)
    if (ext != null) q.put(ext.first).put(ext.second)
    val r = call(JSONObject().put("fn", "quoteText").put("quotes", JSONObject().put("q", q)))
    return r?.let { runCatching { JSONObject(it).optJSONObject("q") }.getOrNull() } ?: JSONObject()
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QuoteRow(model: ChartModel, r: Row, onClick: () -> Unit, onLongClick: () -> Unit) {
    // Each value is read through derivedStateOf: a tick replaces the whole quotes / flashes maps, and only the rows
    // whose own value changed are recomposed (not every row on every tick).
    val sym = r.symbol
    val q = remember(model, sym) { derivedStateOf { model.quotes[sym] } }.value
    val ext = remember(model, sym) { derivedStateOf { model.extQuotes[sym] } }.value
    val badge = remember(model, sym) { derivedStateOf { model.delays[sym] } }.value
    val sub = remember(model, sym) { derivedStateOf { model.subtitles[sym] } }.value
    val why = remember(model, sym) { derivedStateOf { model.missingQuotes[sym] } }.value
    // Tick flash (Stream.kt): a rounded patch behind the price, tinted up / down at full strength for one step, at `half` for the next, then fading.
    val style = model.flashStyle
    val flash = remember(model, sym) { derivedStateOf { model.flashes[sym] } }.value
    val level = remember { Animatable(0f) }
    LaunchedEffect(flash) {
        if (flash == null) return@LaunchedEffect
        val step = style.optLong("stepMs", 180)
        level.snapTo(1f)
        delay(step)
        level.snapTo(style.optDouble("half", 0.45).toFloat())
        delay(step)
        level.animateTo(0f, tween(step.toInt()))
    }
    val tint = hexColor(if (flash?.first == false) style.optString("down", "#F23645") else style.optString("up", "#089981"))
    ListItem(
        leadingContent = {
            // A flagged symbol's marker at the row's left edge (Flags.kt).
            val flag = model.flagColor(r.symbol)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (flag != null) { FlagMarker(flag); Spacer(Modifier.width(5.dp)) }
                TickerLogo(r.symbol, 28.dp)
            }
        },
        headlineContent = {
            Row(verticalAlignment = Alignment.Top) {
                Text(r.name, fontWeight = FontWeight.SemiBold, maxLines = 1)
                // Small orange superscript "D" (or grey "EOD") right of the name: a delayed feed (FeedDelay.swift).
                badge?.let { b ->
                    Text(b, fontSize = 8.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 3.dp),
                        color = if (b == "D") Color(0xFFFF9800) else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        supportingContent = if (sub != null) {
            { Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1) }
        } else null,
        trailingContent = {
            if (q != null) {
                // The core's text (format.rs quote_text), the same on every platform: "0.00%" when a move rounds to nothing.
                val t = remember(q, ext) { quoteText(q.first, q.second, ext) }
                // As on the Mac: the price (which flashes, in its pill) with "post 814.25" under it, and beside it the
                // change as plain green / red text with the after-hours move under it. Body size with even-width digits.
                val flat = MaterialTheme.colorScheme.onSurfaceVariant
                fun move(dir: Int) = when { dir > 0 -> Color(0xFF089981); dir < 0 -> Color(0xFFF23645); else -> flat }
                val digits = MaterialTheme.typography.bodyLarge.copy(fontFeatureSettings = "tnum")
                val small = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum")
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(horizontalAlignment = Alignment.End) {
                        Text(t.optString("price"), style = digits, maxLines = 1,
                            modifier = Modifier
                                .background(tint.copy(alpha = (style.optDouble("strength", 0.35).toFloat() * level.value).coerceIn(0f, 1f)), RoundedCornerShape(6.dp))
                                .padding(horizontal = 5.dp))
                        t.optString("ext").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1,
                                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 5.dp))
                        }
                    }
                    Column(horizontalAlignment = Alignment.End, modifier = Modifier.width(80.dp)) {
                        Text(t.optString("change"), style = digits, maxLines = 1, textAlign = TextAlign.End, color = move(t.optInt("dir")))
                        t.optString("extChange").takeIf { it.isNotEmpty() }?.let {
                            Text(it, style = small, maxLines = 1, textAlign = TextAlign.End, color = move(t.optInt("extDir")))
                        }
                    }
                }
            } else if (why != null) {
                // No quote, and the core says why (a FRED series without the key FRED needs here).
                Column(horizontalAlignment = Alignment.End) {
                    Text("—", fontFamily = FontFamily.Monospace)
                    Text(why, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        modifier = Modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick),
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AddDialog(model: ChartModel, onDismiss: () -> Unit, onAdd: (String, String?) -> Unit) {
    var text by remember { mutableStateOf("") }
    val secs = model.sections
    var section by remember { mutableStateOf(secs.firstOrNull()) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Add to ${model.listName}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(value = text, onValueChange = { text = it }, singleLine = true, placeholder = { Text("Symbol or Formula") })
                if (secs.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    secs.forEach { s -> FilterChip(selected = section == s, onClick = { section = s }, label = { Text(titlecase(s)) }) }
                    FilterChip(selected = section == null, onClick = { section = null }, label = { Text("At the End") })
                }
            }
        },
        confirmButton = { TextButton(enabled = text.isNotBlank(), onClick = { onAdd(text.trim(), section); onDismiss() }) { Text("Add") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
