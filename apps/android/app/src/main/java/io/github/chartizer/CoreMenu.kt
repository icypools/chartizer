package io.github.chartizer

import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.Functions
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Dashboard
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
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
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Work
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject

// Menus the core defines (menus.rs): the items, their order, labels, checks and when they show are the same on every
// platform. Material menus have no side submenus, so a submenu opens in the menu's place with a way back at its top.

/** A menu from the core: `close()` then `run(id)` for the item picked (after its question, for one that asks first).
 *  `startIn` opens that submenu first (a debug hook's). */
@Composable
fun CoreMenuItems(items: List<JSONObject>, close: () -> Unit, run: (String) -> Unit, startIn: String? = null) {
    var path by remember(items.toString()) { mutableStateOf(listOfNotNull(startIn)) }
    var level = items
    var title: String? = null
    for (id in path) {
        val sub = level.firstOrNull { it.text("id") == id } ?: break
        title = sub.text("label")
        level = sub.list("items")
    }
    title?.let { t ->
        DropdownMenuItem(text = { Text(t, style = MaterialTheme.typography.titleSmall) },
            leadingIcon = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, w("back")) }, onClick = { path = path.dropLast(1) })
        HorizontalDivider()
    }
    // A titled group (a section): a dividing line, its title, then its items.
    level = buildList {
        for (it in level) {
            val t = it.textOrNull("section")
            if (t == null) { add(it); continue }
            if (isNotEmpty()) add(JSONObject().put("separator", true))
            add(JSONObject().put("header", t))
            addAll(it.list("items"))
        }
    }
    // Where some items have a leading icon, the others keep its space, so the labels line up.
    val indent = title != null || level.any { it.has("swatch") || it.has("checked") || coreIcon(it.text("icon")) != null }
    for (it in level) {
        if (it.on("separator")) { HorizontalDivider(); continue }
        if (it.has("header")) {
            Text(it.text("header"), style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp))
            continue
        }
        val id = it.text("id")
        val opens = it.has("items")
        val swatch = it.textOrNull("swatch")
        val icon = coreIcon(it.text("icon"))
        DropdownMenuItem(
            text = {
                Text(it.text("label"), color = if (it.on("destructive") && it.enabled) MaterialTheme.colorScheme.error else androidx.compose.ui.graphics.Color.Unspecified)
            },
            enabled = it.enabled,
            leadingIcon = when {
                swatch != null -> { { Box(Modifier.size(14.dp).background(it.color("swatch"), CircleShape)) } }
                it.has("checked") -> { { CheckMark(it.on("checked")) } }
                icon != null -> { { Icon(icon, null) } }
                indent -> { { androidx.compose.foundation.layout.Spacer(Modifier.size(24.dp)) } }
                else -> null
            },
            trailingIcon = if (opens) { { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null) } } else if (swatch != null && it.on("checked")) { { CheckMark(true) } } else null,
            onClick = {
                val c = it.optJSONObject("confirm")
                when {
                    opens -> path = path + id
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
    ConfirmDialog(c, { CoreMenuConfirm.pending = null }, run)
}

/** What can be done with a panel's open screen or portfolio (menus.rs `open_item`): Save and Revert as buttons, the rest in a menu. */
@Composable
fun OpenItemActions(items: List<JSONObject>, run: (String) -> Unit) {
    val (buttons, others) = items.partition { it.text("id") == "save" || it.text("id") == "revert" }
    for (b in buttons) androidx.compose.material3.OutlinedButton(onClick = { run(b.text("id")) }, enabled = b.enabled) { Text(b.text("label")) }
    var open by remember { mutableStateOf(false) }
    Box {
        androidx.compose.material3.IconButton(onClick = { open = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
        androidx.compose.material3.DropdownMenu(open, { open = false }) { CoreMenuItems(others, close = { open = false }, run = run) }
    }
}

/** The question a desk's answer asks before a step ("ask" for a name, "confirm"), then that step (`act`: its op and arguments). */
@Composable
fun StepQuestion(r: JSONObject, close: () -> Unit, act: (String, Array<Pair<String, Any?>>) -> Unit) {
    r.optJSONObject("ask")?.let { q -> NameDialog(q, close) { act(q.text("op"), arrayOf("name" to it)) } }
    r.optJSONObject("confirm")?.let { c -> ConfirmDialog(c, close) { act(c.text("op"), emptyArray()) } }
}

/** Whether a desk's answer asks something first. */
val JSONObject.asks get() = has("ask") || has("confirm")

/** A question from the core, {title, message, button}: `run`, then `close`, on a yes. */
@Composable
fun ConfirmDialog(c: JSONObject, close: () -> Unit, run: () -> Unit) {
    androidx.compose.material3.AlertDialog(
        onDismissRequest = close,
        title = { Text(c.text("title")) },
        text = c.textOrNull("message")?.let { { Text(it) } },
        confirmButton = {
            androidx.compose.material3.TextButton(onClick = { run(); close() }) {
                Text(c.text("button"), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { androidx.compose.material3.TextButton(onClick = close) { Text(w("cancel")) } },
    )
}

/** The core's icon names as Material icons; the ones a Material menu shows no icon for are left out. */
private fun coreIcon(name: String) = when (name) {
    "chart" -> Icons.AutoMirrored.Filled.ShowChart
    "flag" -> Icons.Filled.Flag
    "portfolio" -> Icons.Filled.Work
    "trash" -> Icons.Filled.Delete
    "rename" -> Icons.Filled.Edit
    "duplicate" -> Icons.Filled.ContentCopy
    "undo" -> Icons.AutoMirrored.Filled.Undo
    "redo" -> Icons.AutoMirrored.Filled.Redo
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
