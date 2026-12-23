package io.github.chartizer

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.IOException

// Settings sync through a place the devices share, picked with the Storage Access Framework: a folder, or, where a
// cloud app only offers its files, the one file in it that holds the whole sync. When to look and what to do is the
// core's (sync_call.rs, watch.rs); the files of what was picked are read and written here (DocumentsContract).
// Debug hook: popup=sync (Settings at Sync).

private fun place(ctx: Context, uri: String) = PickedPlace(ctx, Uri.parse(uri), core("syncStatus").text("bundle"))

/** At start: files that didn't read, brought back from the picked place's copies (userfile.rs; `ask`: the place and
 *  their names). */
fun restoreFiles(ctx: Context, ask: JSONObject) {
    val (from, files) = runCatching { place(ctx, ask.text("place")).let { it to it.list() } }.getOrNull() ?: (null to emptyMap())
    for (name in ask.optJSONArray("names").strings()) {
        val text = runCatching {
            if (from?.fileOnly != true) files[name]?.let { from!!.read(it.first) }
            else files.values.first().let { from.read(it.first) }?.let { core("syncFromFile", "text" to it, "name" to name).text("text").ifEmpty { null } }
        }.getOrNull()
        core("restore", "name" to name, "text" to text)
    }
}

/** What the core wants to know of the picked place: when its files changed ("times"), else what is in them, for a pass
 *  whose changes are then written here. */
fun syncPlace(ctx: Context, ask: JSONObject) {
    if (ask.optBoolean("times")) {
        val times = runCatching { place(ctx, ask.text("read")).list() }.getOrDefault(emptyMap())
        core("syncTimes", "times" to JSONObject(times.mapValues { it.value.second }))
        return
    }
    val failed = runCatching {
        val at = place(ctx, ask.text("read"))
        val files = at.list()
        val remote = JSONObject()
        for (n in if (at.fileOnly) files.keys else ask.optJSONArray("names").strings()) {
            val e = files[n]
            val text = e?.let { runCatching { at.read(it.first) }.getOrNull() }
            // There, but not to be read now: left alone, not taken for missing.
            remote.put(n, JSONObject().put("text", text ?: JSONObject.NULL).put("modified", e?.second ?: 0L).put("unread", e != null && text == null))
        }
        val writes = core("syncNow", "remote" to remote, "fileOnly" to at.fileOnly).optJSONObject("writeRemote") ?: JSONObject()
        for (n in writes.keys()) at.write(files, n, writes.getString(n))
    }.exceptionOrNull()   // (The permission was revoked, the provider is gone…)
    core("syncCommit", "error" to failed?.let { it.message ?: it.toString() })
}

/** What a file picker offers for a JSON file: services name its type differently. */
val jsonTypes = arrayOf("application/json", "application/octet-stream", "text/plain")

/** What the person picked: a folder (OpenDocumentTree), or the one file with the whole sync in it, `bundle`, for the
 *  cloud apps that only let files be picked. Its files by name, read and written through DocumentsContract. */
private class PickedPlace(private val ctx: Context, private val picked: Uri, private val bundle: String) {
    val fileOnly = !DocumentsContract.isTreeUri(picked)

    /** Name → (document, modified in ms). */
    fun list(): Map<String, Pair<Uri, Long>> {
        if (fileOnly) {
            val at = ctx.contentResolver.query(picked, arrayOf(DocumentsContract.Document.COLUMN_LAST_MODIFIED), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getLong(0) else 0L
            } ?: throw IOException(w("cantRead", w("theFile")))
            return mapOf(bundle to (picked to at))
        }
        val tree = picked
        val treeId = DocumentsContract.getTreeDocumentId(tree)
        val out = HashMap<String, Pair<Uri, Long>>()
        val cols = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_LAST_MODIFIED)
        ctx.contentResolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, treeId), cols, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val name = c.getString(1) ?: continue
                out[name] = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0)) to (if (c.isNull(2)) 0L else c.getLong(2))
            }
        } ?: throw IOException(w("cantRead", w("syncFolder")))
        return out
    }

    fun read(doc: Uri): String? = ctx.contentResolver.openInputStream(doc)?.use { it.readBytes().toString(Charsets.UTF_8) }

    /** Writes a file, keeping the folder's previous copy as <name>.bak (as the Mac does). */
    fun write(files: Map<String, Pair<Uri, Long>>, name: String, text: String) {
        val doc = files[name]?.first
        if (doc != null && !fileOnly) read(doc)?.let { old -> put(files["$name.bak"]?.first, "$name.bak", old, "application/octet-stream") }
        put(doc, name, text, "application/json")
    }

    private fun put(doc: Uri?, name: String, text: String, mime: String) {
        val target = doc ?: DocumentsContract.createDocument(ctx.contentResolver, DocumentsContract.buildDocumentUriUsingTree(picked, DocumentsContract.getTreeDocumentId(picked)), mime, name) ?: throw IOException(w("cantWrite", name))
        ctx.contentResolver.openOutputStream(target, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException(w("cantWrite", name))
    }
}

private fun folderLabel(s: JSONObject): String {
    val f = s.optString("folderText")
    if (!f.startsWith("content://")) return f
    if (!DocumentsContract.isTreeUri(Uri.parse(f))) return s.optString("bundle")
    // "primary:Documents/Chartizer" → "Documents/Chartizer"
    val id = runCatching { DocumentsContract.getTreeDocumentId(Uri.parse(f)) }.getOrNull() ?: return f
    return id.substringAfter(':').ifEmpty { id }
}

private fun syncWord(key: String) = settingsWord("sync", key)

/** The core's status line with the time as this device writes it. */
private fun describeFolderSync(s: JSONObject): String {
    val t = if (s.isNull("lastSync")) "" else java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(java.util.Date((s.optDouble("lastSync") * 1000).toLong()))
    return s.optString("text").replace("{time}", t)
}

/** What the last settings export or import did (the Sync section shows it). */
val settingsFileStatus = mutableStateOf("")

/** The Sync section of the Settings tab. */
@Composable
fun SyncSection(model: ChartModel) {
    val ctx = LocalContext.current
    var tick by remember { mutableIntStateOf(0) }
    val s = remember(tick, model.revision("sync")) { core("syncStatus") }
    val on = s.optBoolean("enabled")
    val use = { uri: Uri? ->
        if (uri != null) {
            runCatching { ctx.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
            core("syncSet", "folder" to uri.toString())
            tick++
        }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { use(it) }
    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { use(it) }
    val newFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { use(it) }
    var choosing by remember { mutableStateOf(false) }
    Column {
        Text(syncWord("title"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))
        Text(
            syncWord("footer"),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        )
        ListItem(
            headlineContent = { Text(syncWord("on")) },
            trailingContent = {
                Switch(on, { v ->
                    choosing = !core("syncSet", "enabled" to v).optBoolean("canSync") && v
                    tick++
                })
            },
        )
        ListItem(
            headlineContent = { Text(syncWord("folder")) },
            supportingContent = { Text(folderLabel(s)) },
            trailingContent = {
                Box {
                    TextButton(onClick = { choosing = true }, enabled = !s.optBoolean("envFolder")) { Text(syncWord("choose")) }
                    DropdownMenu(choosing, { choosing = false }) {
                        DropdownMenuItem({ Text(syncWord("chooseFolder")) }, { choosing = false; picker.launch(null) })
                        DropdownMenuItem({ Text(syncWord("chooseFile")) }, { choosing = false; filePicker.launch(jsonTypes) })
                        DropdownMenuItem({ Text(syncWord("newFile")) }, { choosing = false; newFile.launch(syncWord("bundle")) })
                    }
                }
            },
        )
        // Export and import to a file: one document with every file in it, merged in on import.
        var fileStatus by settingsFileStatus
        val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = core("syncExport").optString("text")
                ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException(w("cantWrite", w("theFile")))
                syncWord("exported")
            }.getOrElse { it.message ?: it.toString() }
        }
        val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) } ?: throw IOException(w("cantRead", w("theFile")))
                val r = core("syncImport", "text" to text)
                r.text("error").ifEmpty { r.text("text") }
            }.getOrElse { it.message ?: it.toString() }
        }
        ListItem(
            headlineContent = { Text(syncWord("file")) },
            supportingContent = {
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { exporter.launch(syncWord("fileName") + ".json") }) { Text(syncWord("export")) }
                        OutlinedButton(onClick = { importer.launch(jsonTypes) }) { Text(syncWord("import")) }
                    }
                    if (fileStatus.isNotEmpty()) Text(fileStatus)
                    Text(syncWord("fileFooter"), style = MaterialTheme.typography.bodySmall)
                }
            },
        )
        ListItem(
            headlineContent = { Text(syncWord("status")) },
            supportingContent = { Text(describeFolderSync(s)) },
            trailingContent = { TextButton(onClick = { core("syncNow"); tick++ }, enabled = s.optBoolean("canSync")) { Text(syncWord("now")) } },
        )
    }
}
