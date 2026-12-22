package io.github.chartizer

import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.Functions
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.automirrored.filled.CompareArrows
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.filled.ShowChart
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Work
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

// Menus the core defines (menus.rs): the items, their order, labels, checks and when they show are the same on every
// platform. Material menus have no side submenus, so a submenu opens in the menu's place with a way back at its top.

/** A menu from the core: `close()` then `run(id)` for the item picked (after its question, for one that asks first).
 *  `startIn` opens that submenu first (a debug hook's). */
@Composable
fun CoreMenuItems(items: JSONArray, close: () -> Unit, run: (String) -> Unit, startIn: String? = null) {
    var path by remember(items.toString()) { mutableStateOf(listOfNotNull(startIn)) }
    var level = items
    var title: String? = null
    for (id in path) {
        val sub = (0 until level.length()).map { level.getJSONObject(it) }.firstOrNull { it.optString("id") == id } ?: break
        title = sub.optString("label")
        level = sub.optJSONArray("items") ?: JSONArray()
    }
    title?.let { t ->
        DropdownMenuItem(text = { Text(t, style = MaterialTheme.typography.titleSmall) },
            leadingIcon = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, "Back") }, onClick = { path = path.dropLast(1) })
        HorizontalDivider()
    }
    // A titled group (a section): a dividing line, its title, then its items.
    level = JSONArray().also { flat ->
        for (i in 0 until level.length()) {
            val it = level.getJSONObject(i)
            val t = it.optString("section")
            if (t.isEmpty()) { flat.put(it); continue }
            if (flat.length() > 0) flat.put(JSONObject().put("separator", true))
            flat.put(JSONObject().put("header", t))
            val sub = it.optJSONArray("items") ?: JSONArray()
            for (j in 0 until sub.length()) flat.put(sub.get(j))
        }
    }
    // Where some items have a leading icon, the others keep its space, so the labels line up.
    val indent = title != null || (0 until level.length()).map { level.getJSONObject(it) }.any { it.has("swatch") || it.has("checked") || coreIcon(it.optString("icon")) != null }
    for (i in 0 until level.length()) {
        val it = level.getJSONObject(i)
        if (it.optBoolean("separator")) { HorizontalDivider(); continue }
        if (it.has("header")) {
            Text(it.optString("header"), style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
            continue
        }
        val id = it.optString("id")
        val sub = it.optJSONArray("items")
        val swatch = it.optString("swatch").takeIf { s -> s.isNotEmpty() }
        val icon = coreIcon(it.optString("icon"))
        DropdownMenuItem(
            text = {
                Text(it.optString("label"), color = if (it.optBoolean("destructive") && it.optBoolean("enabled", true)) MaterialTheme.colorScheme.error else androidx.compose.ui.graphics.Color.Unspecified)
            },
            enabled = it.optBoolean("enabled", true),
            leadingIcon = when {
                swatch != null -> { { Box(Modifier.size(14.dp).background(hexColor(swatch), CircleShape)) } }
                it.has("checked") -> { { CheckMark(it.optBoolean("checked")) } }
                icon != null -> { { Icon(icon, null) } }
                indent -> { { androidx.compose.foundation.layout.Spacer(Modifier.size(24.dp)) } }
                else -> null
            },
            trailingIcon = if (sub != null) { { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null) } } else if (swatch != null && it.optBoolean("checked")) { { CheckMark(true) } } else null,
            onClick = {
                val c = it.optJSONObject("confirm")
                when {
                    sub != null -> path = path + id
                    c != null -> { close(); CoreMenuConfirm.pending = c to { run(id) } }
                    else -> { close(); run(id) }
                }
            },
        )
    }
}

/** An item the core marks "confirm" asks first: [CoreMenuConfirmDialog] shows the question. */
object CoreMenuConfirm {
    var pending by mutableStateOf<Pair<JSONObject, () -> Unit>?>(null)
}

@Composable
fun CoreMenuConfirmDialog() {
    val (c, run) = CoreMenuConfirm.pending ?: return
    androidx.compose.material3.AlertDialog(
        onDismissRequest = { CoreMenuConfirm.pending = null },
        title = { Text(c.optString("title")) },
        text = { Text(c.optString("message")) },
        confirmButton = {
            androidx.compose.material3.TextButton(onClick = { CoreMenuConfirm.pending = null; run() }) {
                Text(c.optString("button", "OK"), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { androidx.compose.material3.TextButton(onClick = { CoreMenuConfirm.pending = null }) { Text(w("cancel")) } },
    )
}

/** The watchlists menu (menus.rs `watchlists`), the watchlists to pick from included. */
fun ChartModel.watchlistsMenu(): JSONArray {
    val req = JSONObject().put("fn", "watchlistsMenu").put("lists", listsJson()).put("current", listId).put("choices", true)
    return call(req)?.let { runCatching { JSONArray(it) }.getOrNull() } ?: JSONArray()
}

/** A watchlist tab's menu (menus.rs `list_tab`). */
fun ChartModel.listTabMenu(id: String): JSONArray =
    call(JSONObject().put("fn", "listTabMenu").put("lists", listsJson()).put("id", id))?.let { runCatching { JSONArray(it) }.getOrNull() } ?: JSONArray()

private fun ChartModel.listsJson() = JSONArray().apply { lists.forEach { (id, name) -> put(JSONObject().put("id", id).put("name", name)) } }

/** The core's icon names as Material icons; the ones a Material menu shows no icon for are left out. */
private fun coreIcon(name: String) = when (name) {
    "chart" -> Icons.AutoMirrored.Filled.ShowChart
    "flag" -> Icons.Filled.Flag
    "portfolio" -> Icons.Filled.Work
    "trash" -> Icons.Filled.Delete
    "layers" -> Icons.Filled.Layers
    "compare" -> Icons.AutoMirrored.Filled.CompareArrows
    "charts" -> Icons.Filled.GridView
    "layouts" -> Icons.Filled.Dashboard
    "screener" -> Icons.Filled.FilterList
    "options", "indicators" -> Icons.Filled.Functions
    "curve" -> Icons.AutoMirrored.Filled.ShowChart
    "financials" -> Icons.Filled.BarChart
    else -> null
}

/** A watchlist row's menu (menus.rs `row`): rows move with Move Up / Move Down here, and the menu opens the chart. */
fun ChartModel.rowMenu(symbol: String): JSONArray {
    val list = JSONObject(watchlistJson).getJSONArray("watchlists").let { a -> (0 until a.length()).map { a.getJSONObject(it) } }
        .firstOrNull { it.getString("id") == listId }
    val req = JSONObject().put("fn", "rowMenu").put("symbol", symbol).put("drag", false).put("open", true).put("flags", flagView)
        .put("list", JSONObject().put("id", listId).put("symbols", list?.optJSONArray("symbols") ?: JSONArray()))
    return call(req)?.let { runCatching { JSONArray(it) }.getOrNull() } ?: JSONArray()
}
