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
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException

// Settings sync through a place the devices share, picked with the Storage Access Framework: a folder, or, where a
// cloud app only offers its files, the one file in it that holds the whole sync. When to look and what to do is the
// core's (sync_call.rs, watch.rs); the files of what was picked are read and written here (DocumentsContract).
// Debug hook: popup=sync (Settings at Sync).

/** The place an ask of the core's is about (`uri`), and the name of the one file with everything ("file"). */
private fun place(ctx: Context, uri: String, ask: JSONObject) = PickedPlace(ctx, Uri.parse(uri), ask.text("file"))

/** At start: files that didn't read, brought back from the picked place's copies (userfile.rs; `ask`: the place and
 *  their names). */
fun restoreFiles(ctx: Context, ask: JSONObject) {
    val (from, files) = runCatching { place(ctx, ask.text("place"), ask).let { it to it.list() } }.getOrNull() ?: (null to emptyMap())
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
        val times = runCatching { place(ctx, ask.text("read"), ask).list() }.getOrDefault(emptyMap())
        core("syncTimes", "times" to JSONObject(times.mapValues { it.value.second }))
        return
    }
    val failed = runCatching {
        val at = place(ctx, ask.text("read"), ask)
        val files = at.list()
        val remote = JSONObject()
        for (n in if (at.fileOnly) files.keys else ask.optJSONArray("names").strings()) {
            val (doc, modified) = files[n] ?: continue
            val text = runCatching { at.read(doc) }.getOrNull()
            // There, but not to be read now: left alone, not taken for missing.
            remote.put(n, if (text == null) JSONObject().put("unread", true) else JSONObject().put("text", text).put("modified", modified))
        }
        for ((n, text) in core("syncNow", "remote" to remote, "fileOnly" to at.fileOnly).optJSONArray("writeRemote").pairs()) at.write(files[n]?.first, n, text)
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

    fun write(doc: Uri?, name: String, text: String) {
        // (A .bak isn't JSON to a file app, which would add ".json" to its name.)
        val mime = if (name.endsWith(".json")) "application/json" else "application/octet-stream"
        val target = doc ?: DocumentsContract.createDocument(ctx.contentResolver, DocumentsContract.buildDocumentUriUsingTree(picked, DocumentsContract.getTreeDocumentId(picked)), mime, name) ?: throw IOException(w("cantWrite", name))
        ctx.contentResolver.openOutputStream(target, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException(w("cantWrite", name))
    }
}

/** What the system calls a picked folder ("Documents/Chartizer") or file. */
private fun nameOf(ctx: Context, uri: Uri): String {
    if (DocumentsContract.isTreeUri(uri)) return DocumentsContract.getTreeDocumentId(uri).let { it.substringAfter(':').ifEmpty { it } }
    return ctx.contentResolver.query(uri, arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: ""
}

/** What the last settings export or import did (the Sync section shows it). */
val settingsFileStatus = mutableStateOf("")

/** The Sync section of the Settings tab. */
@Composable
fun SyncSection(model: ChartModel) {
    val ctx = LocalContext.current
    var tick by remember { mutableIntStateOf(0) }
    val s = remember(tick, model.revision("sync")) { core("syncStatus") }
    var choosing by remember { mutableStateOf(false) }
    var ask by remember { mutableStateOf<JSONObject?>(null) }
    /** Shows what changed, and what the answer asks for. */
    fun took(r: JSONObject) { tick++; ask = r.optJSONObject("ask") }
    val use = { uri: Uri? ->
        if (uri != null) {
            runCatching { ctx.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
            took(core("syncSet", "folder" to uri.toString(), "name" to runCatching { nameOf(ctx, uri) }.getOrDefault("")))
        }
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { use(it) }
    val filePicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { use(it) }
    val newFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { use(it) }
    LaunchedEffect(ask) {
        val a = ask ?: return@LaunchedEffect
        ask = null
        when (a.text("kind")) {
            "choices" -> choosing = true
            "folder" -> picker.launch(null)
            "newFile" -> newFile.launch(a.text("name"))
            else -> filePicker.launch(jsonTypes)
        }
    }
    Column {
        Text(w("sync.title"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))
        Text(
            w("sync.footer"),
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        )
        ListItem(
            headlineContent = { Text(w("sync.on")) },
            trailingContent = { Switch(s.optBoolean("enabled"), { took(core("syncSet", "enabled" to it)) }) },
        )
        if (s.optBoolean("enabled")) {
            ListItem(
                headlineContent = { Text(w("sync.folder")) },
                supportingContent = { Text(s.text("folderText")) },
                trailingContent = {
                    Box {
                        TextButton(onClick = { choosing = true }, enabled = !s.optBoolean("envFolder")) { Text(w("sync.choose")) }
                        DropdownMenu(choosing, { choosing = false }) {
                            CoreMenuItems(remember { core("syncChoices").optJSONArray("items") ?: JSONArray() }, { choosing = false }, run = { took(core("syncChoose", "id" to it)) })
                        }
                    }
                },
            )
            ListItem(
                headlineContent = { Text(w("sync.status")) },
                supportingContent = { Text(s.text("text")) },
                trailingContent = { TextButton(onClick = { core("syncNow"); tick++ }, enabled = s.optBoolean("canSync")) { Text(w("sync.now")) } },
            )
        }
        // Export and import to a file: one document with every file in it, merged in on import.
        var fileStatus by settingsFileStatus
        val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = core("syncExport").optString("text")
                ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException(w("cantWrite", w("theFile")))
                w("sync.exported")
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
            headlineContent = { Text(w("sync.file")) },
            supportingContent = {
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { exporter.launch(w("sync.fileName") + ".json") }) { Text(w("sync.export")) }
                        OutlinedButton(onClick = { importer.launch(jsonTypes) }) { Text(w("sync.import")) }
                    }
                    if (fileStatus.isNotEmpty()) Text(fileStatus)
                    Text(w("sync.fileFooter"), style = MaterialTheme.typography.bodySmall)
                }
            },
        )
    }
}
