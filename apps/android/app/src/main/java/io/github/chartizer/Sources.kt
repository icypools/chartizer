package io.github.chartizer

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

// Settings > Data Sources: brokerage accounts as read-only market-data sources. The page, its rows and texts, what each
// step of a sign-in does next and the keep-alive are the core's (chartizer-ffi/src/broker_call.rs).
//
// Secrets: the core names them (brokerStores); each is encrypted with an AES-256-GCM key that lives in the Android
// Keystore (it never leaves it), and only the ciphertext is kept, in private SharedPreferences. They are decrypted at
// start and handed to the core in memory, and what an answer lists as "saves" is written back (brokerCall). Never in
// settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in the browser (an ACTION_VIEW intent);
// no web view.
// Debug hook: popup=data-sources (with tab=settings). With demo on, the store is neither read nor written;
// fake_ended=<broker id> with demo shows a sign-in the broker ended.

/** Opens the Data sources dialog (the Settings entry, or the debug hook). */
val dataSourcesOpen = mutableStateOf(false)
/** Bumped when the core's broker list changes, so the dialog redraws. */
internal val dataSourcesRevision = mutableIntStateOf(0)

private const val BROKER_STORE_ALIAS = "chartizer.brokers"
private const val BROKER_STORE_PREFS = "chartizer_brokers"

/** The store the core's changed secrets go to; null in the demo. */
private var secretStore: Context? = null

/** A core call whose changed secrets go to the store. A failed save becomes the answer. */
private fun ChartModel.brokerCall(o: JSONObject): JSONObject {
    fun ask(o: JSONObject) = callJson(o) ?: JSONObject()
    val r = ask(o.put("localDir", filesDir.absolutePath))
    val ctx = secretStore ?: return r
    return runCatching {
        for (s in r.optJSONArray("saves").objects()) storeSet(ctx, s.optString("account"), if (s.isNull("secret")) null else s.optString("secret"))
        r
    }.getOrElse { ask(JSONObject().put("fn", "brokerSaveFailed").put("broker", o.opt("broker")).put("reason", it.message ?: "")) }
}

private fun ChartModel.brokerCall(fn: String, vararg args: Pair<String, Any?>) =
    brokerCall(JSONObject().put("fn", fn).apply { for ((k, v) in args) put(k, v) })

/** Opens a page in the browser; false when nothing can. */
private fun openPage(ctx: Context, url: String) = runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }.isSuccess

/** What the bar and a broker's card show of a sign-in on its way. */
private class SignIn(message: String = "", code: String? = null) {
    var message by mutableStateOf(message)
    /** The label of the field for what the broker's page gives back; null: not shown. */
    var codeLabel by mutableStateOf(code)
    var busy by mutableStateOf(false)

    /** Runs one "brokerDo" step off the UI thread and does what its answer says. */
    suspend fun step(model: ChartModel, ctx: Context, act: String, broker: String, vararg args: Pair<String, Any?>) {
        message = dataWord(if (act == "test") "testing" else "working")
        busy = true
        val v = Ci.io { model.brokerCall("brokerDo", "act" to act, "broker" to broker, *args) }
        busy = false
        message = v.optString("message")
        if (!v.isNull("open") && !openPage(ctx, v.optString("open"))) message = dataWord("noPage")
        if (v.optBoolean("paste")) codeLabel = v.optString("codeLabel")
        if (v.optBoolean("form")) dataSourcesOpen.value = true
        if (v.optBoolean("done")) {
            if (!v.optBoolean("failed")) codeLabel = null
            dataSourcesRevision.intValue++
        }
    }
}

/** The Keystore key that encrypts broker credentials (made on first use; it can't be exported). */
private fun brokerStoreKey(): SecretKey {
    val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (ks.getKey(BROKER_STORE_ALIAS, null) as? SecretKey)?.let { return it }
    val g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    g.init(
        KeyGenParameterSpec.Builder(BROKER_STORE_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
    )
    return g.generateKey()
}

/** One secure-store item, decrypted with the Keystore key. */
private fun storeGet(ctx: Context, item: String): String? {
    val enc = ctx.getSharedPreferences(BROKER_STORE_PREFS, Context.MODE_PRIVATE).getString(item, null) ?: return null
    return runCatching {
        val b = Base64.decode(enc, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, brokerStoreKey(), GCMParameterSpec(128, b, 0, 12))
        String(c.doFinal(b, 12, b.size - 12), Charsets.UTF_8)
    }.getOrNull()
}

private fun storeSet(ctx: Context, item: String, secret: String?) {
    val prefs = ctx.getSharedPreferences(BROKER_STORE_PREFS, Context.MODE_PRIVATE).edit()
    if (secret == null) return prefs.remove(item).apply()
    val c = Cipher.getInstance("AES/GCM/NoPadding")
    c.init(Cipher.ENCRYPT_MODE, brokerStoreKey())
    val out = c.iv + c.doFinal(secret.toByteArray(Charsets.UTF_8))
    prefs.putString(item, Base64.encodeToString(out, Base64.NO_WRAP)).apply()
}

/** At start: the order from prefs.json and the stored secrets into the core. */
@Composable
fun DataSourcesEffect(model: ChartModel, demo: Boolean, popup: String?, fakeEnded: String? = null) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) {
        if (demo) model.brokerCall("brokerLoad", "fakeEnded" to fakeEnded)
        else Ci.io {
            secretStore = ctx.applicationContext
            val stored = JSONObject()
            val accounts = model.brokerCall("brokerStores").optJSONArray("accounts") ?: JSONArray()
            for (i in 0 until accounts.length()) accounts.optString(i).let { a -> storeGet(ctx, a)?.let { stored.put(a, it) } }
            model.brokerCall("brokerLoad", "stored" to stored)
        }
        dataSourcesRevision.intValue++
        if (popup == "data-sources" || popup == "cache") dataSourcesOpen.value = true
        // The keep-alive (E*TRADE's renewal; a gateway reconnect noticed): at start, then as often as the core says.
        if (!demo) withContext(Dispatchers.IO) {
            while (true) {
                val r = model.brokerCall("brokerTick")
                withContext(Dispatchers.Main) { showPrompt(r) }
                kotlinx.coroutines.delay((r.optDouble("nextTick", 60.0) * 1000).toLong())
            }
        }
    }
    // Drawn here (always composed) rather than in the Settings list, whose rows exist only while scrolled into view.
    if (dataSourcesOpen.value) DataSourcesDialog(model, atEnd = popup == "cache") { dataSourcesOpen.value = false }
}

/** The one "Reconnect <broker>" prompt (the core's; null when none), refreshed by the keep-alive and the bar. */
private val reconnectPrompt = mutableStateOf<JSONObject?>(null)

/** "E*TRADE not connected" once the prompt was closed (the core's "warning"), else null: the red mark beside the
 *  chart's source label (SourceLabel), which opens the Data sources dialog. */
val brokerWarning = mutableStateOf<String?>(null)

private fun showPrompt(r: JSONObject) {
    reconnectPrompt.value = r.optJSONObject("prompt")
    brokerWarning.value = if (r.isNull("warning")) null else r.optString("warning")
}

/** "Reconnect <broker>" over the top of the chart while a broker has ended a sign-in (closed: until its next end).
 *  Reconnect opens the broker's page in the browser, then one paste field (E*TRADE's code, Schwab's address), or the
 *  Data sources dialog for a new key. */
@Composable
fun ReconnectBar(model: ChartModel, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    // Only while the app is in front (nothing asked in the background; at once when it comes back).
    val front = appForeground.value
    LaunchedEffect(front) {
        while (front) {
            val r = model.brokerCall("brokerPrompt")
            showPrompt(r)
            kotlinx.coroutines.delay((r.optDouble("nextPoll", 3.0) * 1000).toLong())
        }
    }
    val cur = reconnectPrompt.value ?: return
    val id = cur.optString("broker")
    val s = remember(id) { SignIn() }
    var code by remember(id) { mutableStateOf("") }
    fun step(act: String) = scope.launch {
        s.step(model, ctx, act, id, "code" to code)
        showPrompt(model.brokerCall("brokerPrompt"))
    }
    ElevatedCard(modifier.padding(horizontal = 12.dp, vertical = 8.dp).widthIn(max = 520.dp)) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Text(cur.optString("text"), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { showPrompt(model.brokerCall("brokerDismissPrompt", "broker" to id)) }) { Text(dataWord("close")) }
            }
            val label = s.codeLabel
            if (label != null) {
                OutlinedTextField(code, { code = it }, label = { Text(label) }, singleLine = true,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false), modifier = Modifier.fillMaxWidth())
                Button(enabled = !s.busy && code.isNotBlank(), onClick = { step("finish") }) { Text(dataWord("finish")) }
            } else {
                Button(enabled = !s.busy, onClick = { step("reconnect") }) { Text(cur.optString("button")) }
            }
            if (s.message.isNotEmpty()) Text(s.message, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** The core's words for Settings' own pages ("data", "sync"; settings_ui.rs). */
private val settingsWords: JSONObject by lazy {
    callJson(JSONObject().put("fn", "settingsUi").put("platform", "android").put("prefs", JSONObject())) ?: JSONObject()
}
fun settingsWord(page: String, key: String): String = settingsWords.optJSONObject(page)?.optString(key) ?: key
private fun dataWord(key: String) = settingsWord("data", key)

/** The Settings tab's way in: one row that opens the dialog (drawn by DataSourcesEffect). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DataSourcesEntry(@Suppress("UNUSED_PARAMETER") model: ChartModel) {
    ListItem(
        headlineContent = { Text(dataWord("title")) },
        supportingContent = { Text(dataWord("entry")) },
        modifier = Modifier.clickable { dataSourcesOpen.value = true },
    )
}

/** The cache (financials, chart events, SEC filings, market lists): its size, Clear cache and what it is. Settings,
 *  layouts and watchlists aren't in it. */
@Composable
private fun CacheEntry() {
    fun status() = callJson(JSONObject().put("fn", "cacheStatus"))?.optString("text") ?: ""
    var text by remember { mutableStateOf(status()) }
    ListItem(
        headlineContent = { Text(dataWord("cached")) },
        supportingContent = { Text(text) },
        trailingContent = {
            TextButton(onClick = { call(JSONObject().put("fn", "cacheClear")); forgetLogoMisses(); text = status() }) { Text(dataWord("clearCache")) }
        },
    )
    Text(dataWord("cacheFooter"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
}

/** Damaged copies of the user's files kept aside in the app's folder (chartizer_core::userfile: only the newest per
 *  file, gone after 30 days): a line while any is left, and Remove after a confirmation. "Clear Cache" doesn't touch
 *  them. */
@Composable
private fun DamagedFilesEntry(model: ChartModel) {
    fun ask(fn: String) = callJson(JSONObject().put("fn", fn).put("dir", model.filesDir.absolutePath))?.optString("text") ?: ""
    var text by remember { mutableStateOf(ask("swift.userFilesAside")) }
    var confirm by remember { mutableStateOf(false) }
    if (text.isEmpty()) return
    ListItem(
        headlineContent = { Text(text) },
        trailingContent = { TextButton(onClick = { confirm = true }) { Text(dataWord("asideRemove")) } },
    )
    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            title = { Text(dataWord("asideAsk")) },
            text = { Text(dataWord("asideDetail")) },
            confirmButton = {
                TextButton(onClick = { confirm = false; text = ask("swift.userFilesAsideRemove") }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(dataWord("remove")) }
            },
            dismissButton = { TextButton(onClick = { confirm = false }) { Text(dataWord("cancel")) } },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DataSourcesDialog(model: ChartModel, atEnd: Boolean, onDismiss: () -> Unit) {
    val rev = dataSourcesRevision.intValue
    val list = remember(rev) { model.brokerCall("brokerList") }
    var open by remember { mutableStateOf<String?>(null) }
    val scroll = rememberScrollState()
    if (atEnd) LaunchedEffect(scroll.maxValue) { if (scroll.maxValue < Int.MAX_VALUE) scroll.scrollTo(scroll.maxValue) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(dataWord("title"), style = MaterialTheme.typography.headlineSmall, modifier = Modifier.weight(1f))
                    TextButton(onClick = { model.brokerCall("brokerResetOrder"); dataSourcesRevision.intValue++ }) { Text(dataWord("resetOrder")) }
                    TextButton(onClick = onDismiss) { Text(dataWord("done")) }
                }
                Column(Modifier.weight(1f).verticalScroll(scroll).padding(bottom = 24.dp)) {
                    Text(
                        dataWord("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                    val rows = list.optJSONArray("sources") ?: JSONArray()
                    for (i in 0 until rows.length()) {
                        val r = rows.getJSONObject(i)
                        if (!r.isNull("heading")) {
                            Text(
                                r.optString("heading"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp),
                            )
                        }
                        key(r.optString("id")) {
                            BrokerCard(model, r, list, open == r.optString("id")) { open = if (open == r.optString("id")) null else r.optString("id") }
                        }
                    }
                    Text(dataWord("freeTitle"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp))
                    Text(dataWord("free"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
                    FredKeyCard(model)
                    Text(dataWord("cache"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp))
                    CacheEntry()
                    DamagedFilesEntry(model)
                }
            }
        }
    }
}

/** FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key. */
@Composable
private fun FredKeyCard(model: ChartModel) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var st by remember { mutableStateOf(model.brokerCall("fredStatus")) }
    var draft by remember { mutableStateOf("") }
    fun set(key: String) {
        draft = ""
        scope.launch { st = Ci.io { model.brokerCall("fredSetKey", "key" to key) } }
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(dataWord("fred"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Medium)
        Text(st.optString("blurb"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedTextField(
            value = draft, onValueChange = { draft = it }, singleLine = true,
            label = { Text(st.optString("title")) },
            placeholder = { Text(st.optString("placeholder")) },
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            modifier = Modifier.fillMaxWidth(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Button(onClick = { set(draft) }, enabled = draft.isNotBlank()) { Text(dataWord("save")) }
            if (st.optBoolean("hasKey")) OutlinedButton(onClick = { set("") }) { Text(dataWord("remove")) }
            TextButton(onClick = { openPage(ctx, st.optString("keyPage")) }) { Text(dataWord("fredGet")) }
        }
        Text(st.optString("message"), style = MaterialTheme.typography.bodySmall)
    }
}

private fun statusColor(tone: String, scheme: ColorScheme): Color = when (tone) {
    "good" -> moveColor(1)
    "bad" -> moveColor(-1)
    else -> scheme.onSurfaceVariant
}

/** One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BrokerCard(model: ChartModel, r: JSONObject, list: JSONObject, expanded: Boolean, toggle: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val id = r.optString("id")
    fun text(k: String) = r.optJSONObject("texts")?.optString(k) ?: ""
    val available = r.optBoolean("available", true)
    val st = r.optJSONObject("status") ?: JSONObject()
    var help by remember { mutableStateOf(false) }
    val s = remember { SignIn(code = if (r.optBoolean("signingIn")) r.optString("codeLabel") else null) }
    var code by remember { mutableStateOf("") }
    val fields = r.optJSONArray("fields") ?: JSONArray()
    val texts = remember { mutableStateMapOf<String, String>() }
    val toggles = remember { mutableStateMapOf<String, Boolean>() }
    fun reload() { dataSourcesRevision.intValue++ }
    fun values(): JSONObject {
        val o = JSONObject()
        for (i in 0 until fields.length()) {
            val f = fields.getJSONObject(i)
            val k = f.optString("key")
            if (f.optString("kind") == "toggle") o.put(k, toggles[k] == true) else o.put(k, texts[k] ?: f.optString("placeholder"))
        }
        return o
    }
    fun step(act: String) = scope.launch { s.step(model, ctx, act, id, "values" to if (act == "connect") values() else null, "code" to code) }

    ElevatedCard(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
        Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
                Switch(r.optBoolean("enabled"), { v ->
                    // Why it stays off, when the core refuses.
                    s.message = model.brokerCall("brokerSetEnabled", "broker" to id, "enabled" to v).optString("problem")
                    reload()
                }, enabled = available && r.optBoolean("switchable"))
                Column(Modifier.weight(1f).padding(start = 8.dp).clickable(enabled = available) { toggle() }) {
                    Text(r.optString("name"), fontWeight = FontWeight.Medium)
                    Text(
                        st.optString("label"),
                        style = MaterialTheme.typography.bodySmall, color = statusColor(st.optString("tone"), MaterialTheme.colorScheme),
                    )
                }
                IconButton(onClick = { help = true }) { Icon(Icons.Outlined.Info, contentDescription = text("helpLabel")) }
                if (!r.isNull("position")) {
                    IconButton(onClick = { model.brokerCall("brokerMove", "broker" to id, "delta" to -1); reload() }, enabled = r.optBoolean("canUp")) {
                        Icon(Icons.Filled.KeyboardArrowUp, contentDescription = dataWord("up"))
                    }
                    IconButton(onClick = { model.brokerCall("brokerMove", "broker" to id, "delta" to 1); reload() }, enabled = r.optBoolean("canDown")) {
                        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = dataWord("down"))
                    }
                }
            }
            if (expanded && available) {
                Column(Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(r.optString("blurb"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(text("serves"), style = MaterialTheme.typography.labelSmall)
                    if (!r.optBoolean("testedLive")) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(dataWord("untested"), style = MaterialTheme.typography.bodySmall, color = warnColor)
                            TextButton(onClick = { openPage(ctx, list.optString("issuesUrl")) }) { Text(dataWord("reportIssues")) }
                        }
                    }
                    for (i in 0 until fields.length()) {
                        val f = fields.getJSONObject(i)
                        val k = f.optString("key")
                        when (f.optString("kind")) {
                            "toggle" -> Row(verticalAlignment = Alignment.CenterVertically) {
                                Checkbox(toggles[k] == true, { toggles[k] = it })
                                Text(f.optString("label"), style = MaterialTheme.typography.bodyMedium)
                            }
                            // Masked and never filled back in: the core gets only what the Keystore decrypts.
                            "secret" -> OutlinedTextField(
                                texts[k] ?: "", { texts[k] = it }, label = { Text(f.optString("label")) }, singleLine = true,
                                visualTransformation = PasswordVisualTransformation(),
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                                modifier = Modifier.fillMaxWidth(),
                            )
                            else -> OutlinedTextField(
                                texts[k] ?: f.optString("placeholder"), { texts[k] = it }, label = { Text(f.optString("label")) }, singleLine = true,
                                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false), modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                    val setUp = r.optBoolean("setUp")
                    // Connected before, the broker ended the sign-in: Reconnect with the keys already saved.
                    if (r.optBoolean("reconnect")) Button(enabled = !s.busy, onClick = { step("reconnect") }) { Text(r.optString("reconnectLabel")) }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(enabled = !s.busy, onClick = { step("connect") }) { Text(r.optString("connectLabel")) }
                        if (setUp) OutlinedButton(enabled = !s.busy, onClick = { step("test") }) { Text(dataWord("test")) }
                    }
                    s.codeLabel?.let { label ->
                        OutlinedTextField(code, { code = it }, label = { Text(label) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                        Button(enabled = !s.busy && code.isNotBlank(), onClick = { step("finish") }) { Text(dataWord("finish")) }
                    }
                    if (setUp) {
                        TextButton(onClick = { step("disconnect") }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(text("disconnect")) }
                    }
                }
            }
            if (s.message.isNotEmpty()) Text(s.message, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 8.dp))
        }
    }
    if (help) {
        AlertDialog(
            onDismissRequest = { help = false },
            title = { Text(text("helpTitle")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!available) Text(st.optString("label"), color = MaterialTheme.colorScheme.error)
                    val steps = r.optJSONArray("steps") ?: JSONArray()
                    for (i in 0 until steps.length()) Text(steps.getString(i))
                    Text(dataWord("helpFooter"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = { TextButton(onClick = { help = false }) { Text(dataWord("close")) } },
            dismissButton = {
                TextButton(onClick = { openPage(ctx, r.optString("setupUrl")) }) { Text(text("devPage")) }
            },
        )
    }
}
