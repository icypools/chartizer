package io.github.chartizer

import org.json.JSONArray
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
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException

// Settings sync through a place the devices share, picked with the Storage Access Framework: a folder, or, where a
// cloud app only offers its files, the one file in it that holds the whole sync. The same format on every platform. The engine is the core's (cz_call sync*, chartizer-ffi/src/sync_call.rs); a picked
// folder's files are read and written here (DocumentsContract) and handed to it as `remote`. Runs on start,
// when the core says a pass is due and on Sync now, then reads back what changed.
// Debug hook: sync_demo=1 (on, with a plain folder in the app's cache; CI screenshots), popup=sync (Settings at Sync).

/** What the Settings tab's Sync section shows (cz_call syncStatus / syncNow / syncCommit). */
val folderSyncState = mutableStateOf(JSONObject())
private val folderSyncMutex = Mutex()
fun ChartModel.syncCall(o: JSONObject): JSONObject =
    callJson(o.put("localDir", filesDir.absolutePath)) ?: JSONObject()

/** For reading the picked sync folder outside a composable (readUser's restore). */
internal var appContext: Context? = null

/** The picked sync folder's copy of `name`, when sync is on with a picked folder (userfile.rs restores a damaged
 *  local file from it; a plain folder path the core reads itself). */
fun syncFolderCopy(localDir: File, name: String): String? {
    val ctx = appContext ?: return null
    val st = callJson(JSONObject().put("fn", "syncStatus").put("localDir", localDir.absolutePath)) ?: return null
    if (!st.optBoolean("enabled")) return null
    val folder = st.optString("folder").takeIf { it.startsWith("content://") } ?: return null
    return runCatching {
        val pf = PickedPlace(ctx, Uri.parse(folder), st.optString("bundle"))
        val files = pf.list()
        if (!pf.fileOnly) return@runCatching files[name]?.let { pf.read(it.first) }
        val text = files.values.first().let { pf.read(it.first) } ?: return@runCatching null
        val r = JSONObject(call(JSONObject().put("fn", "syncFromFile").put("text", text).put("name", name)) ?: "{}")
        if (r.isNull("text")) null else r.optString("text")
    }.getOrNull()
}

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

/** When the picked folder's files were changed; empty for no picked folder, or one that can't be read now. */
fun ChartModel.pickedTimes(ctx: Context): Map<String, Long> {
    val st = syncCall(JSONObject().put("fn", "syncStatus"))
    val folder = st.optString("folder")
    if (!st.optBoolean("enabled") || !folder.startsWith("content://")) return emptyMap()
    return runCatching { PickedPlace(ctx, Uri.parse(folder), st.optString("bundle")).list().mapValues { it.value.second } }.getOrDefault(emptyMap())
}

/** One pass (off the main thread), then the changed files read back in: to the end also when the screen that asked has gone. */
suspend fun ChartModel.runSync(ctx: Context) = withContext(NonCancellable) {
    if (!folderSyncMutex.tryLock()) return@withContext
    try {
        val r = Ci.io {
            val st = syncCall(JSONObject().put("fn", "syncStatus"))
            val folder = if (st.isNull("folder")) null else st.optString("folder").takeIf { it.isNotEmpty() }
            if (!st.optBoolean("enabled") || folder == null || !folder.startsWith("content://")) {
                // Off, no folder yet, or a plain path (CHARTIZER_SYNC_DIR, the debug folder): the core does it all.
                return@io syncCall(JSONObject().put("fn", "syncNow"))
            }
            try {
                val bundle = st.optString("bundle")
                val pf = PickedPlace(ctx, Uri.parse(folder), bundle)
                val files = pf.list()
                val all = st.optJSONArray("files")
                val names = if (pf.fileOnly) listOf(bundle) else (0 until (all?.length() ?: 0)).map { all!!.getString(it) } + bundle
                val remote = JSONObject()
                for (n in names) {
                    val e = files[n]
                    val text = e?.let { runCatching { pf.read(it.first) }.getOrNull() }
                    // There, but not to be read now: left alone, not taken for missing.
                    remote.put(n, JSONObject().put("text", text ?: JSONObject.NULL).put("modified", e?.second ?: 0L).put("unread", e != null && text == null))
                }
                val res = syncCall(JSONObject().put("fn", "syncNow").put("remote", remote).put("fileOnly", pf.fileOnly))
                val writes = res.optJSONObject("writeRemote") ?: JSONObject()
                var err: String? = null
                try {
                    for (n in writes.keys()) pf.write(files, n, writes.getString(n))
                } catch (e: Exception) {
                    err = e.message ?: e.toString()
                }
                val commit = JSONObject().put("fn", "syncCommit")
                if (err != null) commit.put("error", err)
                syncCall(commit).put("reload", res.optJSONArray("reload"))
            } catch (e: Exception) {
                // The permission was revoked, the provider is gone…
                syncCall(JSONObject().put("fn", "syncCommit").put("error", e.message ?: e.toString()))
            }
        }
        val reload = r.optJSONArray("reload")
        reloadSynced((0 until (reload?.length() ?: 0)).map { reload!!.getString(it) }.toSet())
        r.remove("reload")
        if (r.has("state")) folderSyncState.value = r
    } finally {
        folderSyncMutex.unlock()
    }
}

/** Reads synced files back in after a pass brought changes from another device (Store.reloadSynced). */
fun ChartModel.reloadSynced(names: Set<String>) {
    if (names.isEmpty()) return
    if ("watchlists.json" in names) {
        val f = File(filesDir, "watchlists.json")
        readUser(f)?.let { t -> Core.take(Core.lib.cz_watchlists(t, java.util.UUID.randomUUID().toString().replace("-", "")))?.let { replaceWatchlists(it) } }
    }
    if ("portfolios.json" in names) initPortfolios()
    if ("themes.json" in names) { loadCustomThemes(); customThemesRevision.intValue++ }
    if ("prefs.json" in names) rereadPrefs()
    if ("strategies.json" in names || "prefs.json" in names) optionsRevision++
    if ("chart.json" in names) loadSettings(null)
    if ("chart.json" in names) loadExtrasLater()
    // layouts.json is read when the layouts menu opens.
    refresh()
    // What came in is no edit of the person's, and older steps keep it.
    callJson(JSONObject().put("fn", "syncShown").put("names", JSONArray(names)))
    rebaseEdits()
}

/** Starts the passes: now, and whenever the core says one is due ("syncWait": after a save, and every two minutes, those
 *  only while the app is in front). The same wait brings the notices of the user's files. */
@Composable
fun SyncEffect(model: ChartModel, demoFolder: Boolean) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) {
        if (demoFolder) {
            val dir = File(ctx.cacheDir, "sync-demo").apply { mkdirs() }
            model.syncCall(JSONObject().put("fn", "syncSet").put("enabled", true).put("folder", dir.absolutePath))
        }
        folderSyncState.value = model.syncCall(JSONObject().put("fn", "syncStatus"))
        model.runSync(ctx)
        while (true) {
            val r = withContext(Dispatchers.IO) { callJson(JSONObject().put("fn", "syncWait").put("localDir", model.filesDir.path)) } ?: break
            r.optJSONArray("notices")?.let { a -> fileNotices.value = fileNotices.value + List(a.length()) { a.getString(it) } }
            if (r.optString("due") == "saved" || r.has("due") && appForeground.value) model.runSync(ctx)
        }
    }
    // Back in front: what other devices saved meanwhile. A picked folder has no path the core can watch: its files' times
    // are looked at here (a cloud app answers, so less often than the core looks at a folder on the disk).
    LaunchedEffect(appForeground.value) {
        if (!appForeground.value) return@LaunchedEffect
        var seen: Map<String, Long>? = null
        while (true) {
            val now = withContext(Dispatchers.IO) { model.pickedTimes(ctx) }
            if (seen == null || now != seen) {
                model.runSync(ctx)
                seen = withContext(Dispatchers.IO) { model.pickedTimes(ctx) }
            }
            delay(30_000)
        }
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

/** What the last settings export / import did (the Sync section shows it). */
val settingsFileStatus = mutableStateOf("")

/** Debug hook settings_io=1 (CI): exports the settings document, then imports one holding a watchlist "Imported" and
 *  a right margin of 20 bars, through the same core calls as the buttons; the Sync section shows the outcome. */
fun ChartModel.settingsFileDemo(cacheDir: File) {
    val text = syncCall(JSONObject().put("fn", "syncExport")).optString("text")
    File(cacheDir, "Chartizer settings.json").writeText(text)
    val files = JSONObject(text).optJSONObject("files") ?: JSONObject()
    val wl = Core.take(Core.lib.cz_watchlist_apply(watchlistJson, JSONObject().put("op", "newList").put("name", "Imported").put("id", "B0000000-0000-4000-8000-0000000000AA").toString())) ?: watchlistJson
    val doc = JSONObject().put("chartizer", 1).put("files", JSONObject().put("watchlists.json", JSONObject(wl)).put("prefs.json", JSONObject().put("chart.rightMargin", 20)))
    val r = syncCall(JSONObject().put("fn", "syncImport").put("text", doc.toString()))
    val reload = r.optJSONArray("reload")
    reloadSynced((0 until (reload?.length() ?: 0)).map { reload!!.getString(it) }.toSet())
    settingsFileStatus.value = "Exported ${files.length()} files · " + if (r.has("error")) r.optString("error") else r.optString("text")
}

/** The Sync section of the Settings tab. */
@Composable
fun SyncSection(model: ChartModel) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val s = folderSyncState.value
    val on = s.optBoolean("enabled")
    val use = { uri: Uri? ->
        if (uri != null) {
            runCatching { ctx.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
            folderSyncState.value = model.syncCall(JSONObject().put("fn", "syncSet").put("folder", uri.toString()))
            scope.launch { model.runSync(ctx) }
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
                    val st = model.syncCall(JSONObject().put("fn", "syncSet").put("enabled", v))
                    folderSyncState.value = st
                    if (v) {
                        if (!st.optBoolean("canSync")) choosing = true else scope.launch { model.runSync(ctx) }
                    }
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
                        DropdownMenuItem({ Text(syncWord("chooseFile")) }, { choosing = false; filePicker.launch(arrayOf("application/json", "application/octet-stream", "text/plain")) })
                        DropdownMenuItem({ Text(syncWord("newFile")) }, { choosing = false; newFile.launch(syncWord("bundle")) })
                    }
                }
            },
        )
        // Export / import to a file (SyncSettings.swift): the Mac's document, merged in on import (cz_call syncExport /
        // syncImport).
        var fileStatus by settingsFileStatus
        val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = model.syncCall(JSONObject().put("fn", "syncExport")).optString("text")
                ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException(w("cantWrite", w("theFile")))
                syncWord("exported")
            }.getOrElse { it.message ?: it.toString() }
        }
        val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) } ?: throw IOException(w("cantRead", w("theFile")))
                val r = model.syncCall(JSONObject().put("fn", "syncImport").put("text", text))
                if (r.has("error")) r.optString("error") else {
                    val reload = r.optJSONArray("reload")
                    model.reloadSynced((0 until (reload?.length() ?: 0)).map { reload!!.getString(it) }.toSet())
                    r.optString("text")
                }
            }.getOrElse { it.message ?: it.toString() }
        }
        ListItem(
            headlineContent = { Text(syncWord("file")) },
            supportingContent = {
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { exporter.launch(syncWord("fileName") + ".json") }) { Text(syncWord("export")) }
                        OutlinedButton(onClick = { importer.launch(arrayOf("application/json", "application/octet-stream", "text/plain")) }) { Text(syncWord("import")) }
                    }
                    if (fileStatus.isNotEmpty()) Text(fileStatus)
                    Text(syncWord("fileFooter"), style = MaterialTheme.typography.bodySmall)
                }
            },
        )
        ListItem(
            headlineContent = { Text(syncWord("status")) },
            supportingContent = { Text(describeFolderSync(s)) },
            trailingContent = { TextButton(onClick = { scope.launch { model.runSync(ctx) } }, enabled = s.optBoolean("canSync")) { Text(syncWord("now")) } },
        )
    }
}
