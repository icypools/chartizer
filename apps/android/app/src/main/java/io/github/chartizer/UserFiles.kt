package io.github.chartizer

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable

/** What the core says about the person's files (userfile.rs: a damaged one moved aside, a save that failed), in a dialog. */
@Composable
fun FileNotices(model: ChartModel) {
    if (model.fileNotices.isEmpty()) return
    val close = { model.fileNotices = emptyList() }
    AlertDialog(
        onDismissRequest = close,
        confirmButton = { TextButton(onClick = close) { Text(w("ok")) } },
        title = { Text(w("yourFiles")) },
        text = { Text(model.fileNotices.joinToString("\n\n")) },
    )
}
