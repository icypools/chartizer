package io.github.chartizer

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject

// The stock screener on the phone (the core's screener.rs): the saved and built-in screens, a screen's matches (tap
// one to chart it, or send them all to a watchlist) and its editor (universe, filters, sort). The saved screens are
// prefs.json's "screener.screens" (screenerEdit); a run is the core's screenerRun (Yahoo's screener and quotes).
// Debug hook: extra popup=screener, with screener=<screen name> for the screen to open.

private fun JSONArray?.objects(): List<JSONObject> = this?.let { a -> (0 until a.length()).mapNotNull { a.optJSONObject(it) } } ?: emptyList()
private fun JSONArray?.strings(): List<String> = this?.let { a -> (0 until a.length()).map { a.optString(it) } } ?: emptyList()

/** One filter as typed: bounds as text ("1.5B", "20"), or the choices picked. */
private data class DraftFilter(val field: String, val min: String = "", val max: String = "", val values: List<String> = emptyList())

private data class Draft(
    val id: String? = null, val name: String = "New Screen", val builtin: Boolean = false, val universe: String = "us_stocks",
    val sort: String? = null, val desc: Boolean = true, val filters: List<DraftFilter> = emptyList(),
    /** The bars the technical filters are worked out on: "1h", "1d", "1w", "1q" or "1y". */
    val timeframe: String = "1d",
) {
    /** What the core takes: empty bounds left out. */
    fun json(): JSONObject {
        val o = JSONObject().put("name", name.trim()).put("universe", universe).put("timeframe", timeframe).put("desc", desc)
        if (id != null && !builtin) o.put("id", id)
        if (sort != null) o.put("sort", sort)
        val fs = JSONArray()
        for (f in filters) {
            val x = JSONObject().put("field", f.field)
            if (f.min.isNotBlank()) x.put("min", f.min.trim())
            if (f.max.isNotBlank()) x.put("max", f.max.trim())
            if (f.values.isNotEmpty()) x.put("values", JSONArray(f.values))
            fs.put(x)
        }
        return o.put("filters", fs)
    }

    companion object {
        fun of(s: JSONObject) = Draft(
            id = s.optString("id").takeIf { it.isNotEmpty() }, name = s.optString("name"), builtin = s.optBoolean("builtin"),
            universe = s.optString("universe", "us_stocks"), sort = s.optString("sort").takeIf { it.isNotEmpty() }, desc = s.optBoolean("desc", true),
            timeframe = s.optString("timeframe", "1d"),
            filters = s.optJSONArray("filters").objects().map { DraftFilter(it.optString("field"), it.optString("minText"), it.optString("maxText"), it.optJSONArray("values").strings()) },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ScreenerSheet(model: ChartModel, demo: Boolean, open: String? = null, onChart: (String) -> Unit, onDismiss: () -> Unit) {
    var tick by remember { mutableIntStateOf(0) }
    val cat = remember(tick, model.watchlistJson) {
        val names = runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull().objects().map { it.optString("name") }
        call(JSONObject().put("fn", "screener").put("prefs", model.screenPrefsText()).put("watchlists", JSONArray(names)))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
    }
    val fields = remember(cat) { cat.optJSONArray("fields").objects() }
    fun field(id: String) = fields.firstOrNull { it.optString("id") == id }
    val saved = cat.optJSONArray("saved").objects()
    val builtin = cat.optJSONArray("builtin").objects()

    // null: the list of screens; else the screen shown (its matches, or its editor).
    var draft by remember { mutableStateOf((saved + builtin).firstOrNull { open != null && it.optString("name").equals(open, true) }?.let { Draft.of(it) }) }
    var editing by remember { mutableStateOf(false) }
    var results by remember { mutableStateOf<JSONObject?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var running by remember { mutableStateOf(false) }
    var runs by remember { mutableIntStateOf(0) }
    val red = hexColor("#F23645")
    val green = hexColor("#089981")
    val dim = MaterialTheme.colorScheme.onSurfaceVariant

    // The matches follow the screen: a run per change of what is shown (not while its filters are being typed).
    LaunchedEffect(runs, draft?.id, draft == null) {
        val d = draft ?: return@LaunchedEffect
        if (editing) return@LaunchedEffect
        running = true; message = null
        val req = JSONObject().put("fn", "screenerRun").put("screen", d.json()).put("limit", 100).put("demo", demo)
        if (d.universe.startsWith("watchlist:", true)) {
            val name = d.universe.substring("watchlist:".length).trim()
            val list = runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull().objects().firstOrNull { it.optString("name").equals(name, true) }
            req.put("symbols", list?.optJSONArray("symbols") ?: JSONArray())
        }
        val r = Ci.io { call(req) }?.let { runCatching { JSONObject(it) }.getOrNull() }
        running = false
        if (r?.optJSONArray("rows") != null) results = r
        else { results = null; message = r?.optString("error")?.takeIf { it.isNotEmpty() } ?: "The screen couldn't be run. Check the connection and try again." }
    }

    fun save(d: Draft) {
        var name = d.name.trim()
        // A built-in screen saved as yours keeps the built-in one apart.
        if (d.builtin && builtin.any { it.optString("name").equals(name, true) }) name += " copy"
        val err = model.screenEdit(JSONObject().put("op", "save").put("screen", d.copy(name = name).json()))
        if (err != null) { message = err; return }
        message = null
        tick++
        // The saved one, with the id the core gave it.
        val now = call(JSONObject().put("fn", "screener").put("prefs", model.screenPrefsText()).put("watchlists", JSONArray()))?.let { runCatching { JSONObject(it) }.getOrNull() }
        draft = now?.optJSONArray("saved").objects().firstOrNull { it.optString("name").equals(name, true) }?.let { Draft.of(it) } ?: d.copy(name = name, builtin = false)
        editing = false
        runs++
    }

    /** The matches into a list (a new one named after the screen without `id`), which then shows. */
    fun addMatches(id: String?) {
        val syms = results?.optJSONArray("symbols").strings()
        if (syms.isEmpty()) return
        val lists = runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull().objects()
        var target = id
        if (target == null) {
            val taken = lists.map { it.optString("name").lowercase() }
            val base = draft?.name?.trim()?.takeIf { it.isNotEmpty() } ?: "Screen"
            var name = base
            var k = 2
            while (name.lowercase() in taken) { name = "$base $k"; k++ }
            target = model.newId()
            model.editList(JSONObject().put("op", "newList").put("name", name).put("id", target))
        }
        val have = lists.firstOrNull { it.optString("id") == target }?.optJSONArray("symbols").strings()
        val fresh = syms.filter { it !in have }
        for (s in fresh) model.editList(JSONObject().put("op", "add").put("symbol", s).put("list", target))
        model.editList(JSONObject().put("op", "select").put("id", target))
        message = if (fresh.isEmpty()) "Already in that list." else "Added ${fresh.size} to the list."
    }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 24.dp).fillMaxHeight(0.92f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val d = draft
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (d != null) IconButton(onClick = { if (editing && results != null) { editing = false; runs++ } else { draft = null; editing = false; results = null; message = null } }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
                Text(if (d == null) "Screener" else d.name, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (d == null) IconButton(onClick = { draft = Draft(); editing = true; results = null; message = null }) { Icon(Icons.Filled.Add, "New Screen") }
                else if (!editing) {
                    var listMenu by remember { mutableStateOf(false) }
                    Box {
                        IconButton(onClick = { listMenu = true }, enabled = (results?.optInt("count") ?: 0) > 0) { Icon(Icons.AutoMirrored.Filled.PlaylistAdd, "Add the matches to a watchlist") }
                        DropdownMenu(listMenu, { listMenu = false }) {
                            DropdownMenuItem(text = { Text("New Watchlist from the Matches") }, onClick = { listMenu = false; addMatches(null) })
                            HorizontalDivider()
                            for (l in runCatching { JSONObject(model.watchlistJson).optJSONArray("watchlists") }.getOrNull().objects()) {
                                if (l.optString("name").equals("Portfolios", true)) continue
                                DropdownMenuItem(text = { Text(l.optString("name")) }, onClick = { listMenu = false; addMatches(l.optString("id")) })
                            }
                        }
                    }
                    IconButton(onClick = { editing = true }) { Icon(Icons.Filled.Tune, "Edit the filters") }
                }
            }
            message?.let { Text(it, color = if (results == null) red else dim, fontSize = 13.sp) }

            if (d == null) {
                // The screens: yours, then the built-in ones.
                for ((title, list) in listOf("My Screens" to saved, "Built In" to builtin)) {
                    if (list.isEmpty()) continue
                    Text(title, style = MaterialTheme.typography.titleSmall, color = dim)
                    for (s in list) ListItem(
                        headlineContent = { Text(s.optString("name"), fontWeight = FontWeight.SemiBold) },
                        supportingContent = { Text(s.optString("summary"), maxLines = 2, overflow = TextOverflow.Ellipsis) },
                        modifier = Modifier.clickable { draft = Draft.of(s); editing = false; results = null; message = null; runs++ },
                    )
                }
                if (saved.isNotEmpty()) {
                    var confirm by remember { mutableStateOf(false) }
                    TextButton(onClick = { confirm = true }) { Text("Reset to Defaults") }
                    if (confirm) AlertDialog(onDismissRequest = { confirm = false },
                        title = { Text("Delete every saved screen?") }, text = { Text("The built-in screens stay.") },
                        confirmButton = { TextButton(onClick = { confirm = false; message = model.screenEdit(JSONObject().put("op", "reset")); tick++ }) { Text("Delete Them") } },
                        dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancel") } })
                }
                return@Column
            }

            if (editing) {
                // A field's name follows the screen's timeframe ("50-week average" on a weekly screen).
                fun name(f: JSONObject): String = f.optJSONObject("labels")?.optString(d.timeframe)?.ifEmpty { null } ?: f.optString("label")
                OutlinedTextField(d.name, { draft = d.copy(name = it) }, label = { Text("Name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                val universes = cat.optJSONArray("universes").objects()
                var uniMenu by remember { mutableStateOf(false) }
                Box {
                    OutlinedButton(onClick = { uniMenu = true }) { Text("Universe: ${universes.firstOrNull { it.optString("id").equals(d.universe, true) }?.optString("label") ?: d.universe}") }
                    DropdownMenu(uniMenu, { uniMenu = false }) {
                        for (u in universes) DropdownMenuItem(text = { Text(u.optString("label")) }, leadingIcon = { CheckMark(u.optString("id").equals(d.universe, true)) }, onClick = { uniMenu = false; draft = d.copy(universe = u.optString("id")) })
                    }
                }
                // The bars the moving-average, RSI, ADR and ATR filters are worked out on (the 50-day average is the 50-week one on Weekly).
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    val frames = listOf("1h" to "Hourly", "1d" to "Daily", "1w" to "Weekly", "1q" to "Quarterly", "1y" to "Yearly")
                    frames.forEachIndexed { i, (id, title) ->
                        SegmentedButton(selected = d.timeframe == id, onClick = { draft = d.copy(timeframe = id) }, shape = SegmentedButtonDefaults.itemShape(i, frames.size)) { Text(title, fontSize = 12.sp) }
                    }
                }
                Text("Filters", style = MaterialTheme.typography.titleMedium)
                if (d.filters.isEmpty()) Text("No filters: every symbol of the universe matches.", fontSize = 13.sp, color = dim)
                d.filters.forEachIndexed { i, f ->
                    val fd = field(f.field)
                    fun set(n: DraftFilter) { draft = d.copy(filters = d.filters.toMutableList().also { it[i] = n }) }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(fd?.let { name(it) } ?: f.field, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                        IconButton(onClick = { draft = d.copy(filters = d.filters.filterIndexed { k, _ -> k != i }) }) { Icon(Icons.Filled.Close, "Remove this filter") }
                    }
                    if (fd?.optString("unit") == "choice") {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            for (c in fd?.optJSONArray("choices").strings())
                                FilterChip(selected = c in f.values, onClick = { set(f.copy(values = if (c in f.values) f.values - c else f.values + c)) }, label = { Text(c, fontSize = 12.sp) })
                        }
                    } else {
                        val hint = when (fd?.optString("unit")) { "percent" -> " (%)"; "amount" -> " (e.g. 1.5B)"; else -> "" }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(f.min, { set(f.copy(min = it)) }, label = { Text("Min$hint") }, singleLine = true, modifier = Modifier.weight(1f))
                            OutlinedTextField(f.max, { set(f.copy(max = it)) }, label = { Text("Max$hint") }, singleLine = true, modifier = Modifier.weight(1f),
                                keyboardActions = KeyboardActions(onDone = { editing = false; runs++ }))
                        }
                    }
                }
                var addMenu by remember { mutableStateOf(false) }
                var group by remember { mutableStateOf<String?>(null) }
                Box {
                    OutlinedButton(onClick = { addMenu = true; group = null }) { Text("Add Filter") }
                    DropdownMenu(addMenu, { addMenu = false }) {
                        val used = d.filters.map { it.field }
                        val g = group
                        if (g == null) for (name in cat.optJSONArray("groups").strings()) {
                            if (fields.none { it.optString("group") == name && it.optString("id") !in used }) continue
                            DropdownMenuItem(text = { Text(name) }, onClick = { group = name })
                        } else for (f in fields.filter { it.optString("group") == g && it.optString("id") !in used })
                            DropdownMenuItem(text = { Text(name(f)) }, onClick = { addMenu = false; draft = d.copy(filters = d.filters + DraftFilter(f.optString("id"))) })
                    }
                }
                val sortable = fields.filter { it.optBoolean("sortable") }
                var sortMenu by remember { mutableStateOf(false) }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box {
                        OutlinedButton(onClick = { sortMenu = true }) { Text("Sort by: ${sortable.firstOrNull { it.optString("id") == d.sort }?.let { name(it) } ?: "the first filter"}") }
                        DropdownMenu(sortMenu, { sortMenu = false }) {
                            for (f in sortable) DropdownMenuItem(text = { Text(name(f)) }, leadingIcon = { CheckMark(f.optString("id") == d.sort) }, onClick = { sortMenu = false; draft = d.copy(sort = f.optString("id")) })
                        }
                    }
                    FilterChip(selected = d.desc, onClick = { draft = d.copy(desc = !d.desc) }, label = { Text(if (d.desc) "Highest First" else "Lowest first") })
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { editing = false; runs++ }) { Text("Run") }
                    OutlinedButton(onClick = { save(d) }) { Text(if (d.id != null && !d.builtin) "Save" else "Save as new") }
                    if (d.id != null && !d.builtin) {
                        var confirm by remember { mutableStateOf(false) }
                        OutlinedButton(onClick = { confirm = true }) { Text("Delete") }
                        if (confirm) AlertDialog(onDismissRequest = { confirm = false },
                            title = { Text("Delete the screen “${d.name}”?") },
                            confirmButton = { TextButton(onClick = {
                                confirm = false
                                message = model.screenEdit(JSONObject().put("op", "delete").put("id", d.id))
                                tick++; draft = null; editing = false; results = null
                            }) { Text("Delete") } },
                            dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancel") } })
                    }
                }
                return@Column
            }

            // The matches: the symbol and name, then the screen's first columns (the sort column among them).
            val r = results
            if (running) { Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) { CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp); Text("Running…", color = dim) }; return@Column }
            if (r == null) return@Column
            val cols = r.optJSONArray("columns").objects()
            val sortAt = cols.indexOfFirst { it.optString("id") == r.optString("sort") }
            val shown = (listOf(0, 1) + listOfNotNull(sortAt.takeIf { it > 1 })).filter { it < cols.size }.distinct().take(3)
            val rows = r.optJSONArray("rows").objects()
            val matched = r.optInt("matched", rows.size)
            val notes = r.optJSONArray("notes").strings().joinToString("  ")
            Text((if (rows.isEmpty()) "No matches." else if (matched > rows.size) "${rows.size} of $matched matches." else "${rows.size} matches.") + if (notes.isNotEmpty()) "  $notes" else "", fontSize = 12.sp, color = dim)
            Row {
                Text("Symbol", Modifier.weight(1.6f), fontSize = 11.sp, color = dim)
                for (c in shown) Text(cols[c].optString("label"), Modifier.weight(1f), fontSize = 11.sp, color = dim, textAlign = androidx.compose.ui.text.style.TextAlign.End, maxLines = 1)
            }
            for (row in rows) {
                val cells = row.optJSONArray("cells").strings()
                val tones = row.optJSONArray("tones")
                Row(Modifier.fillMaxWidth().clickable { onChart(row.optString("symbol")) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1.6f)) {
                        Text(row.optString("symbol"), fontWeight = FontWeight.SemiBold)
                        Text(row.optString("name"), fontSize = 11.sp, color = dim, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    for (c in shown) {
                        val tone = tones?.optInt(c) ?: 0
                        Text(cells.getOrElse(c) { "" }, Modifier.weight(1f), textAlign = androidx.compose.ui.text.style.TextAlign.End, maxLines = 1,
                            color = if (tone > 0) green else if (tone < 0) red else MaterialTheme.colorScheme.onSurface)
                    }
                }
            }
        }
    }
}
