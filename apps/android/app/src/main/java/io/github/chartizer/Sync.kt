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
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.IOException

// Settings sync through a folder the person picks (the Storage Access Framework: Drive, Dropbox, Syncthing, a USB or
// network folder…): the same files and format as the Mac app's iCloud Drive/Chartizer folder, so a Mac and this app
// sharing a folder stay in step. The engine is the core's (cz_call sync*, chartizer-ffi/src/sync_call.rs); a picked
// folder's files are read and written here (DocumentsContract) and handed to it as `remote`. Runs on start, a few
// seconds after a local save, every two minutes while open and on Sync now, then reads back what changed.
// Debug hook: sync_demo=1 (on, with a plain folder in the app's cache; CI screenshots), popup=sync (Settings at Sync).

/** What the Settings tab's Sync section shows (cz_call syncStatus / syncNow / syncCommit). */
val folderSyncState = mutableStateOf(JSONObject())
private val folderSyncMutex = Mutex()
/** The core's count of saves and notices (userFileWait) when the last pass ended: the pass's own writes don't start
 *  another. */
private var folderSyncDone = 0L

fun ChartModel.syncCall(o: JSONObject): JSONObject =
    call(o.put("localDir", filesDir.absolutePath))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

/** Reset to defaults: sync back to off (the picked folder is kept). */
fun ChartModel.resetSync() {
    folderSyncState.value = syncCall(JSONObject().put("fn", "syncSet").put("reset", true))
}

/** For reading the picked sync folder outside a composable (readUser's restore). */
internal var appContext: Context? = null

/** The picked sync folder's copy of `name`, when sync is on with a picked folder (userfile.rs restores a damaged
 *  local file from it; a plain folder path the core reads itself). */
fun syncFolderCopy(localDir: File, name: String): String? {
    val ctx = appContext ?: return null
    val st = call(JSONObject().put("fn", "syncStatus").put("localDir", localDir.absolutePath))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return null
    if (!st.optBoolean("enabled")) return null
    val folder = st.optString("folder").takeIf { it.startsWith("content://") } ?: return null
    return runCatching { val pf = PickedFolder(ctx, Uri.parse(folder)); pf.list()[name]?.let { pf.read(it.first) } }.getOrNull()
}

/** A folder picked with OpenDocumentTree: its files by name, read and written through DocumentsContract. */
private class PickedFolder(private val ctx: Context, private val tree: Uri) {
    private val treeId = DocumentsContract.getTreeDocumentId(tree)
    private val parent = DocumentsContract.buildDocumentUriUsingTree(tree, treeId)

    /** Name → (document, modified in ms). */
    fun list(): Map<String, Pair<Uri, Long>> {
        val out = HashMap<String, Pair<Uri, Long>>()
        val cols = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_LAST_MODIFIED)
        ctx.contentResolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, treeId), cols, null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val name = c.getString(1) ?: continue
                out[name] = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0)) to (if (c.isNull(2)) 0L else c.getLong(2))
            }
        } ?: throw IOException("Can't read the sync folder")
        return out
    }

    fun read(doc: Uri): String? = ctx.contentResolver.openInputStream(doc)?.use { it.readBytes().toString(Charsets.UTF_8) }

    /** Writes a file, keeping the folder's previous copy as <name>.bak (as the Mac does). */
    fun write(files: Map<String, Pair<Uri, Long>>, name: String, text: String) {
        val doc = files[name]?.first
        if (doc != null) read(doc)?.let { old -> put(files["$name.bak"]?.first, "$name.bak", old, "application/octet-stream") }
        put(doc, name, text, "application/json")
    }

    private fun put(doc: Uri?, name: String, text: String, mime: String) {
        val target = doc ?: DocumentsContract.createDocument(ctx.contentResolver, parent, mime, name) ?: throw IOException("Can't create $name")
        ctx.contentResolver.openOutputStream(target, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException("Can't write $name")
    }
}

/** One pass (off the main thread), then the changed files read back in. */
suspend fun ChartModel.runSync(ctx: Context) {
    if (!folderSyncMutex.tryLock()) return
    try {
        val r = Ci.io {
            val st = syncCall(JSONObject().put("fn", "syncStatus"))
            val folder = if (st.isNull("folder")) null else st.optString("folder").takeIf { it.isNotEmpty() }
            if (!st.optBoolean("enabled") || folder == null || !folder.startsWith("content://")) {
                // Off, no folder yet, or a plain path (CHARTIZER_SYNC_DIR, the debug folder): the core does it all.
                return@io syncCall(JSONObject().put("fn", "syncNow"))
            }
            try {
                val pf = PickedFolder(ctx, Uri.parse(folder))
                val files = pf.list()
                val names = st.optJSONArray("files")
                val remote = JSONObject()
                for (i in 0 until (names?.length() ?: 0)) {
                    val n = names!!.getString(i)
                    val e = files[n]
                    remote.put(n, JSONObject().put("text", e?.let { pf.read(it.first) } ?: JSONObject.NULL).put("modified", e?.second ?: 0L))
                }
                val res = syncCall(JSONObject().put("fn", "syncNow").put("remote", remote))
                val writes = res.optJSONObject("writeRemote") ?: JSONObject()
                var err: String? = null
                try {
                    for (n in writes.keys()) pf.write(files, n, writes.getString(n))
                } catch (e: Exception) {
                    err = e.message ?: e.toString()
                }
                val commit = JSONObject().put("fn", "syncCommit")
                if (err != null) commit.put("error", err)
                syncCall(commit).put("reload", res.optJSONArray("reload")).put("stamp", res.optString("stamp"))
            } catch (e: Exception) {
                // The permission was revoked, the provider is gone…
                syncCall(JSONObject().put("fn", "syncCommit").put("error", e.message ?: e.toString()))
            }
        }
        folderSyncDone = userFileWait(null, 0)
        val reload = r.optJSONArray("reload")
        reloadSynced((0 until (reload?.length() ?: 0)).map { reload!!.getString(it) }.toSet())
        r.remove("reload")
        r.remove("stamp")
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
    if ("prefs.json" in names) {
        val f = File(filesDir, "prefs.json")
        readUser(f)?.let { runCatching { JSONObject(it) }.getOrNull() }?.let { applyPrefsAll(it) }
        loadStudyDefaults()
        loadCollapsed()
    }
    if ("chart.json" in names) loadSettings(null)
    // layouts.json is read when the layouts menu opens.
    refresh()
}

/** Starts the passes: now, after a local save (once the files have been still for two seconds: the core says when,
 *  `userFileWait`, so nothing runs while nothing is saved; the same wait brings the user-file notices), and every two
 *  minutes while the app is in front. */
@Composable
fun SyncEffect(model: ChartModel, demoFolder: Boolean) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) {
        if (demoFolder) {
            val dir = File(ctx.cacheDir, "sync-demo").apply { mkdirs() }
            model.syncCall(JSONObject().put("fn", "syncSet").put("enabled", true).put("folder", dir.absolutePath))
        }
        folderSyncState.value = model.syncCall(JSONObject().put("fn", "syncStatus"))
        var since = userFileWait(null, 0)
        model.runSync(ctx)
        while (true) {
            val n = userFileWait(since, 600_000)
            if (n == since) continue
            since = n
            while (true) {
                val m = userFileWait(since, 2_000)
                if (m == since) break
                since = m
            }
            if (since > folderSyncDone && folderSyncState.value.optBoolean("enabled")) model.runSync(ctx)
        }
    }
    val front = appForeground.value
    LaunchedEffect(front) {
        if (!front) return@LaunchedEffect
        while (true) {
            delay(120_000)
            model.runSync(ctx)
        }
    }
}

private fun folderLabel(s: JSONObject): String {
    if (s.isNull("folder") || s.optString("folder").isEmpty()) return "None chosen"
    val f = s.optString("folder")
    if (!f.startsWith("content://")) return f
    // "primary:Documents/Chartizer" → "Documents/Chartizer"
    val id = runCatching { DocumentsContract.getTreeDocumentId(Uri.parse(f)) }.getOrNull() ?: return f
    return id.substringAfter(':').ifEmpty { id }
}

/** "Synced 14:02 · last: watchlists.json ← folder", the error, or what's missing. */
private fun describeFolderSync(s: JSONObject): String = when (s.optString("state")) {
    "needsFolder" -> "Choose the folder to sync with."
    "error" -> "Sync error: " + s.optString("error", "unknown")
    "idle" -> if (s.isNull("lastSync") || !s.has("lastSync")) "Not synced yet" else {
        val t = java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(java.util.Date((s.optDouble("lastSync") * 1000).toLong()))
        val c = s.optJSONArray("lastChanges")
        val changes = (0 until (c?.length() ?: 0)).map { c!!.getString(it) }
        if (changes.isEmpty()) "Synced $t" else "Synced $t · last: ${changes.joinToString(", ")}"
    }
    else -> "Off"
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
    val c = r.optJSONArray("changed")
    settingsFileStatus.value = "Exported ${files.length()} files · " + if (r.has("error")) r.optString("error") else "Imported: " + (0 until (c?.length() ?: 0)).joinToString(", ") { c!!.getString(it) }
}

/** The Sync section of the Settings tab. */
@Composable
fun SyncSection(model: ChartModel) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val s = folderSyncState.value
    val on = s.optBoolean("enabled")
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            runCatching { ctx.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
            folderSyncState.value = model.syncCall(JSONObject().put("fn", "syncSet").put("folder", uri.toString()))
            scope.launch { model.runSync(ctx) }
        }
    }
    Column {
        Text("Sync", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 4.dp))
        Text(
            "Keeps watchlists, layouts, portfolios, option strategies, themes and settings the same on your devices through a folder they share (Drive, Dropbox, Syncthing…). A Mac uses the same files in iCloud Drive/Chartizer. What each screen shows (symbol, timeframe) stays on each device.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        )
        ListItem(
            headlineContent = { Text("Sync Through a Folder") },
            trailingContent = {
                Switch(on, { v ->
                    val st = model.syncCall(JSONObject().put("fn", "syncSet").put("enabled", v))
                    folderSyncState.value = st
                    if (v) {
                        if (st.isNull("folder")) picker.launch(null) else scope.launch { model.runSync(ctx) }
                    }
                })
            },
        )
        ListItem(
            headlineContent = { Text("Folder") },
            supportingContent = { Text(folderLabel(s)) },
            trailingContent = { TextButton(onClick = { picker.launch(null) }, enabled = !s.optBoolean("envFolder")) { Text("Choose…") } },
        )
        // Export / import to a file (SyncSettings.swift): the Mac's document, merged in on import (cz_call syncExport /
        // syncImport).
        var fileStatus by settingsFileStatus
        val exporter = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = model.syncCall(JSONObject().put("fn", "syncExport")).optString("text")
                ctx.contentResolver.openOutputStream(uri, "wt")?.use { it.write(text.toByteArray(Charsets.UTF_8)) } ?: throw IOException("Can't write the file")
                "Exported"
            }.getOrElse { it.message ?: it.toString() }
        }
        val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) fileStatus = runCatching {
                val text = ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) } ?: throw IOException("Can't read the file")
                val r = model.syncCall(JSONObject().put("fn", "syncImport").put("text", text))
                if (r.has("error")) r.optString("error") else {
                    val reload = r.optJSONArray("reload")
                    model.reloadSynced((0 until (reload?.length() ?: 0)).map { reload!!.getString(it) }.toSet())
                    val c = r.optJSONArray("changed")
                    val changed = (0 until (c?.length() ?: 0)).map { c!!.getString(it) }
                    if (changed.isEmpty()) "Nothing new to import" else "Imported: " + changed.joinToString(", ")
                }
            }.getOrElse { it.message ?: it.toString() }
        }
        ListItem(
            headlineContent = { Text("Settings File") },
            supportingContent = {
                Column {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { exporter.launch("Chartizer settings.json") }) { Text("Export Settings…") }
                        OutlinedButton(onClick = { importer.launch(arrayOf("application/json", "application/octet-stream", "text/plain")) }) { Text("Import…") }
                    }
                    if (fileStatus.isNotEmpty()) Text(fileStatus)
                }
            },
        )
        ListItem(
            headlineContent = { Text("Status") },
            supportingContent = { Text(describeFolderSync(s)) },
            trailingContent = { TextButton(onClick = { scope.launch { model.runSync(ctx) } }, enabled = on && !s.isNull("folder")) { Text("Sync Now") } },
        )
    }
}
