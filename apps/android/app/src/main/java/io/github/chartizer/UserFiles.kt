package io.github.chartizer

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateOf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

// The user's own files (watchlists, layouts, chart.json, prefs.json, portfolios, strategies, themes, the grid) go
// through the core's one rule (chartizer_core::userfile): a file that doesn't read is moved aside next to itself
// (<name>-damaged-<date and time>.json), never written over, and the user is told; saves are whole (a temporary file
// renamed over the old one). A synced file that didn't read is restored from the sync folder's copy when sync is on
// and that copy reads ("restored from your sync folder"). The same rule runs on the Mac, iPhone, Linux and Windows.

/** The file's text; null when it is missing, or didn't read and was moved aside. A synced file that didn't read is
 *  restored from the picked sync folder's copy when that one reads (the core checks it and gives the notice). */
fun readUser(f: File): String? {
    val r = call(JSONObject().put("fn", "swift.userFileRead").put("path", f.path).put("shellRestore", true))
        ?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return null
    if (r.has("text")) return r.getString("text")
    val name = r.optString("restore").takeIf { it.isNotEmpty() } ?: return null
    val copy = f.absoluteFile.parentFile?.let { syncFolderCopy(it, name) }
    val back = call(JSONObject().put("fn", "swift.userFileRestore").put("path", f.path).put("text", copy ?: JSONObject.NULL))
        ?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return null
    return if (back.has("text")) back.getString("text") else null
}

/** Saves the file whole; a failure is told through the notices. */
fun writeUser(f: File, text: String) {
    call(JSONObject().put("fn", "swift.userFileSave").put("path", f.path).put("text", text))
    if (f.name in setOf("layouts.json", "portfolios.json", "strategies.json", "prefs.json")) userFileSaved?.invoke()
}

/** Set by the app: one of the files an undo puts back was saved (Undo.kt notes it as a change of yours). */
var userFileSaved: (() -> Unit)? = null

/** The notices not yet closed (a damaged file moved aside, a save that failed), as `userFileWait` takes them. */
val fileNotices = mutableStateOf(listOf<String>())

/** Waits off the main thread up to `ms` for a save or a notice after `since` (null: answers at once) and answers the
 *  core's count then (unchanged: nothing happened); the notices it takes go to [fileNotices]. Sync.kt's watcher calls
 *  it in a loop, so nothing runs while nothing is saved. */
suspend fun userFileWait(since: Long?, ms: Long): Long {
    val r = withContext(Dispatchers.IO) {
        val req = JSONObject().put("fn", "swift.userFileWait").put("ms", ms)
        if (since != null) req.put("since", since)
        call(req)?.let { runCatching { JSONObject(it) }.getOrNull() }
    }
    val a = r?.optJSONArray("notices")
    if (a != null && a.length() > 0) fileNotices.value = fileNotices.value + List(a.length()) { a.getString(it) }
    return r?.optLong("events", since ?: 0L) ?: (since ?: 0L)
}

/** Shows the notices (a damaged file moved aside, a save that failed) in a dialog. */
@Composable
fun FileNotices() {
    val shown = fileNotices.value
    if (shown.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = { fileNotices.value = emptyList() },
            confirmButton = { TextButton(onClick = { fileNotices.value = emptyList() }) { Text("OK") } },
            title = { Text(w("yourFiles")) },
            text = { Text(shown.joinToString("\n\n")) },
        )
    }
}
