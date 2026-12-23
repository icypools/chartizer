package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FlipToBack
import androidx.compose.material.icons.filled.FlipToFront
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

// What a tap selected on the chart gets a bar with its menu and Remove; the price chart's visual order can be changed
// (Visual Order and Arrange All, front to back). The items are the core's (menus.rs, menu_run.rs).

/** The selection's bar over the chart: its name, its legend menu (menus.rs `legend`: Settings…, Hide, Visual Order,
 *  Arrange All, Remove), Remove and Deselect. */
@Composable
fun SelectionBar(model: ChartModel, modifier: Modifier = Modifier) {
    val key = model.selectedSeries ?: return
    var more by remember { mutableStateOf(false) }
    Surface(modifier, shape = MaterialTheme.shapes.extraLarge, tonalElevation = 4.dp, shadowElevation = 3.dp) {
        Row(Modifier.padding(horizontal = 12.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(model.selection.text("title"), fontWeight = FontWeight.Medium, maxLines = 1, modifier = Modifier.widthIn(max = 160.dp))
            model.selection.optJSONObject("remove")?.let { r ->
                TextButton(onClick = { model.run(r.text("id")) }) {
                    Icon(Icons.Filled.Delete, null)
                    Spacer(Modifier.width(4.dp))
                    Text(r.text("label"))
                }
            }
            Box {
                IconButton(onClick = { more = true }) { Icon(Icons.Filled.MoreVert, w("more")) }
                DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                    val items = remember(key, model.version, more) { model.menu("legend", "key" to key) }
                    CoreMenuItems(items, close = { more = false }, run = { id -> model.run(id, "key" to key) })
                }
            }
            IconButton(onClick = { model.edit("selectSeries") }) { Icon(Icons.Filled.Close, w("deselect")) }
        }
    }
}

private fun moveIcon(name: String) = when (name) {
    "front" -> Icons.Filled.FlipToFront
    "forward" -> Icons.Filled.KeyboardArrowUp
    "backward" -> Icons.Filled.KeyboardArrowDown
    else -> Icons.Filled.FlipToBack
}

/** "Arrange All (Front to Back)" as a dialog (the core's `arrangePage`): everything on the price chart with its moves. */
@Composable
fun ArrangeAllSheet(model: ChartModel, onDismiss: () -> Unit) {
    val page = remember(model.version) { model.ask("arrangePage") } ?: return
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onClick = onDismiss) { Text(w("done")) } },
        dismissButton = { page.optJSONObject("reset")?.let { r -> TextButton(onClick = { model.run(r.optString("id")) }) { Text(r.optString("label")) } } },
        title = { Text(page.optString("title")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (r in page.optJSONArray("rows").objects()) Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(r.optString("title"), Modifier.weight(1f), maxLines = 1)
                    for (m in r.optJSONArray("moves").objects())
                        IconButton(enabled = m.on("enabled"), onClick = { model.run(m.optString("id")) }) { Icon(moveIcon(m.optString("icon")), m.optString("label")) }
                }
            }
        },
    )
}
