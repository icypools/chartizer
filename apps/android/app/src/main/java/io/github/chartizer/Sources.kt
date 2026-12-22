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

// Settings > Data sources: brokerage accounts as read-only market-data sources (DataSourcesView.swift). The brokers,
// their order and on / off, status, help, Connect / Sign in / Disconnect come from the core (cz_call broker*,
// chartizer-ffi/src/broker_call.rs), which also routes quotes, charts and option chains to them. Interactive Brokers
// is listed as desktop only (its gateway runs on a computer).
//
// Secrets: each broker's credential is encrypted with an AES-256-GCM key that lives in the Android Keystore (it never
// leaves it), and only the ciphertext is kept, in private SharedPreferences. It is decrypted at start and handed to
// the core in memory, and written when a connect or sign-in returns a new one. Never in settings files, the sync
// folder, logs or MCP. Sign-ins open the broker's page in the browser (an ACTION_VIEW intent); no web view.
// The optional FRED API key (FRED's series need it here: FRED's free download doesn't answer this app) is one more
// item, "fred.key", encrypted the same way and handed to the core (cz_call fredSetKey, chartizer-ffi/src/fred_call.rs).
// Sign-ins that end (chartizer-data broker/reconnect.rs decides; this renders): a keep-alive loop (brokerTick), a
// "Reconnect <broker>" bar over the top of the chart while the core has a prompt (ReconnectBar), and Reconnect in the
// broker's card. Credentials the core changes (a renewal's last use, an ended sign-in, a dismissed prompt) come back as
// "saves" and go to the store. IBKR never prompts here (desktop only).
// Debug hook: popup=data-sources (with tab=settings). With demo on, nothing is read from the store;
// fake_ended=<broker id> with demo hands the core a dummy credential (never stored) whose sign-in the broker ended.

/** Opens the Data sources dialog (the Settings entry, or the debug hook). */
val dataSourcesOpen = mutableStateOf(false)
/** Bumped when the core's broker list changes, so the dialog redraws. */
private val dataSourcesRevision = mutableIntStateOf(0)

private const val BROKER_STORE_ALIAS = "chartizer.brokers"
private const val BROKER_STORE_PREFS = "chartizer_brokers"
private val BROKER_IDS = listOf("etrade", "tastytrade", "schwab", "tradier", "alpaca", "ibkr", "public", "webull", "tradestation", "moomoo")

private fun ChartModel.brokerCall(o: JSONObject): JSONObject =
    call(o.put("localDir", filesDir.absolutePath).put("mobile", true))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()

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

private fun brokerStoreGet(ctx: Context, id: String): String? = storeGet(ctx, "broker.$id")

private fun brokerStoreSet(ctx: Context, id: String, secret: String) = storeSet(ctx, "broker.$id", secret)

private fun brokerStoreDelete(ctx: Context, id: String) = storeDelete(ctx, "broker.$id")

/** One secure-store item ("broker.<id>", "fred.key"): decrypted with the Keystore key. */
private fun storeGet(ctx: Context, item: String): String? {
    val enc = ctx.getSharedPreferences(BROKER_STORE_PREFS, Context.MODE_PRIVATE).getString(item, null) ?: return null
    return runCatching {
        val b = Base64.decode(enc, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, brokerStoreKey(), GCMParameterSpec(128, b, 0, 12))
        String(c.doFinal(b, 12, b.size - 12), Charsets.UTF_8)
    }.getOrNull()
}

private fun storeSet(ctx: Context, item: String, secret: String) {
    val c = Cipher.getInstance("AES/GCM/NoPadding")
    c.init(Cipher.ENCRYPT_MODE, brokerStoreKey())
    val out = c.iv + c.doFinal(secret.toByteArray(Charsets.UTF_8))
    ctx.getSharedPreferences(BROKER_STORE_PREFS, Context.MODE_PRIVATE).edit().putString(item, Base64.encodeToString(out, Base64.NO_WRAP)).apply()
}

private fun storeDelete(ctx: Context, item: String) {
    ctx.getSharedPreferences(BROKER_STORE_PREFS, Context.MODE_PRIVATE).edit().remove(item).apply()
}

private const val FRED_ITEM = "fred.key"

/** Reset to defaults: the shipped order, every broker off (connections are kept). */
fun ChartModel.resetDataSources() {
    brokerCall(JSONObject().put("fn", "brokerResetOrder"))
    dataSourcesRevision.intValue++
}

/** At start: the order from prefs.json and the stored credentials into the core. */
@Composable
fun DataSourcesEffect(model: ChartModel, demo: Boolean, openNow: Boolean, fakeEnded: String? = null) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) {
        val creds = JSONObject()
        var fred: String? = null
        if (!demo) Ci.io {
            for (id in BROKER_IDS) brokerStoreGet(ctx, id)?.let { creds.put(id, it) }
            fred = storeGet(ctx, FRED_ITEM)?.takeIf { it.isNotEmpty() }
        }
        if (demo && fakeEnded in BROKER_IDS) {
            val dummy = JSONObject()
            for (k in listOf("consumerKey", "consumerSecret", "token", "tokenSecret", "appKey", "appSecret", "refreshToken", "clientSecret", "keyID", "secret")) dummy.put(k, "dummy")
            creds.put(fakeEnded!!, dummy.put("gateway", "https://localhost:5000").put("signInEnded", "1").toString())
        }
        model.brokerCall(JSONObject().put("fn", "brokerLoad").put("credentials", creds))
        fred?.let { model.brokerCall(JSONObject().put("fn", "fredSetKey").put("key", it)) }
        dataSourcesRevision.intValue++
        if (openNow) dataSourcesOpen.value = true
        // The keep-alive (E*TRADE's renewal; a gateway reconnect noticed): at start, then as often as the core says.
        if (!demo) withContext(Dispatchers.IO) {
            while (true) {
                val r = model.brokerCall(JSONObject().put("fn", "brokerTick"))
                storeSaves(ctx, r)
                withContext(Dispatchers.Main) { reconnectPrompt.value = r.optJSONObject("prompt"); brokerWarning.value = warningOf(r) }
                kotlinx.coroutines.delay((r.optDouble("nextTick", 60.0).coerceIn(1.0, 600.0) * 1000).toLong())
            }
        }
    }
    // Drawn here (always composed) rather than in the Settings list, whose rows exist only while scrolled into view.
    if (dataSourcesOpen.value) DataSourcesDialog(model) { dataSourcesOpen.value = false }
}

/** The one "Reconnect <broker>" prompt (the core's; null when none), refreshed by the keep-alive and the bar. */
private val reconnectPrompt = mutableStateOf<JSONObject?>(null)

/** "E*TRADE not connected" once the prompt was closed (the core's "warning"), else null: the red mark beside the
 *  chart's source label (SourceLabel), which opens the Data sources dialog. */
val brokerWarning = mutableStateOf<String?>(null)
private fun warningOf(r: JSONObject): String? = if (r.isNull("warning")) null else r.optString("warning").ifEmpty { null }

/** The credentials the core changed ("saves"), into the store. */
private fun storeSaves(ctx: Context, r: JSONObject) {
    val a = r.optJSONArray("saves") ?: return
    for (i in 0 until a.length()) {
        val s = a.optJSONObject(i) ?: continue
        runCatching { brokerStoreSet(ctx, s.optString("broker"), s.optString("credential")) }
    }
}

/** "Reconnect <broker>" over the top of the chart while a broker has ended a sign-in (closed: until its next end).
 *  Reconnect opens the broker's page in the browser, then one paste field (E*TRADE's code, Schwab's address), or the
 *  Data sources dialog for a new key. */
@Composable
fun ReconnectBar(model: ChartModel, demo: Boolean, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var p by reconnectPrompt
    var step by remember { mutableStateOf<JSONObject?>(null) }
    var code by remember { mutableStateOf("") }
    var message by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    fun poll() {
        val r = model.brokerCall(JSONObject().put("fn", "brokerPrompt"))
        if (!demo) scope.launch(Dispatchers.IO) { storeSaves(ctx, r) }
        val np = r.optJSONObject("prompt")
        brokerWarning.value = warningOf(r)
        if (np?.optString("broker") != p?.optString("broker")) { step = null; code = ""; message = "" }
        p = np
    }
    // Only while the app is in front (nothing asked in the background; at once when it comes back).
    val front = appForeground.value
    LaunchedEffect(front) { while (front) { poll(); kotlinx.coroutines.delay(3000) } }
    val cur = p ?: return
    val id = cur.optString("broker")
    ElevatedCard(modifier.padding(horizontal = 12.dp, vertical = 8.dp).widthIn(max = 520.dp)) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Text(cur.optString("text"), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = {
                    val r = model.brokerCall(JSONObject().put("fn", "brokerDismissPrompt").put("broker", id))
                    if (!demo) scope.launch(Dispatchers.IO) { storeSaves(ctx, r) }
                    poll()
                }) { Text(dataWord("close")) }
            }
            if (step?.optString("finish") == "paste") {
                OutlinedTextField(code, { code = it }, label = { Text(step?.optString("codeLabel").orEmpty().ifEmpty { w("signInCode") }) }, singleLine = true,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false), modifier = Modifier.fillMaxWidth())
                Button(enabled = !busy && code.isNotBlank(), onClick = {
                    busy = true
                    scope.launch {
                        val v = Ci.io { model.brokerCall(JSONObject().put("fn", "brokerFinishOAuth").put("broker", id).put("code", code)) }
                        busy = false
                        if (v.has("error")) { message = v.optString("error"); return@launch }
                        val c = v.optString("credential")
                        if (c.isNotEmpty() && !demo) runCatching { brokerStoreSet(ctx, id, c) }
                        dataSourcesRevision.intValue++
                        poll()
                    }
                }) { Text(dataWord("finish")) }
            } else {
                Button(enabled = !busy, onClick = {
                    busy = true
                    message = dataWord("working")
                    scope.launch {
                        val v = Ci.io { model.brokerCall(JSONObject().put("fn", "brokerReconnect").put("broker", id)) }
                        busy = false
                        if (v.has("error")) { message = v.optString("error"); return@launch }
                        v.optString("authorizeUrl").takeIf { it.isNotEmpty() }?.let { u -> runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(u))) } }
                        message = v.optString("prompt")
                        if (v.optString("finish") == "form") dataSourcesOpen.value = true
                        step = v
                    }
                }) { Text(cur.optString("button", w("reconnect"))) }
            }
            if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** The core's words for Settings' own pages ("data", "sync"; settings_ui.rs). */
private val settingsWords: JSONObject by lazy {
    call(JSONObject().put("fn", "settingsUi").put("platform", "android").put("prefs", JSONObject()))?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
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

/** The cache (financials, chart events, SEC filings, market lists): its size and Clear cache. Settings, layouts and
 *  watchlists aren't in it. */
@Composable
fun CacheEntry() {
    fun status() = call(JSONObject().put("fn", "cacheStatus"))?.let { runCatching { JSONObject(it).optString("text") }.getOrNull() } ?: ""
    var text by remember { mutableStateOf(status()) }
    ListItem(
        headlineContent = { Text(dataWord("cached")) },
        supportingContent = { Text(text) },
        trailingContent = {
            TextButton(onClick = { call(JSONObject().put("fn", "cacheClear")); forgetLogoMisses(); text = status() }) { Text(dataWord("clearCache")) }
        },
    )
}

/** Damaged copies of the user's files kept aside in the app's folder (chartizer_core::userfile: only the newest per
 *  file, gone after 30 days): a line while any is left, and Remove after a confirmation. "Clear Cache" doesn't touch
 *  them. */
@Composable
fun DamagedFilesEntry(model: ChartModel) {
    fun ask(fn: String) = call(JSONObject().put("fn", fn).put("dir", model.filesDir.absolutePath))?.let { runCatching { JSONObject(it).optString("text") }.getOrNull() } ?: ""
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
private fun DataSourcesDialog(model: ChartModel, onDismiss: () -> Unit) {
    val rev = dataSourcesRevision.intValue
    val list = remember(rev) { model.brokerCall(JSONObject().put("fn", "brokerList")) }
    var open by remember { mutableStateOf<String?>(null) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(dataWord("title"), style = MaterialTheme.typography.headlineSmall, modifier = Modifier.weight(1f))
                    TextButton(onClick = { model.resetDataSources() }) { Text(dataWord("resetOrder")) }
                    TextButton(onClick = onDismiss) { Text(dataWord("done")) }
                }
                Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
                    Text(
                        dataWord("footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                    val rows = list.optJSONArray("sources") ?: JSONArray()
                    // Two sections: "Connected" (set up, ranked 1 … ranked) and "Not connected" (no rank).
                    val ranked = list.optInt("ranked")
                    for (i in 0 until rows.length()) {
                        val r = rows.getJSONObject(i)
                        if (!r.isNull("heading")) {
                            Text(
                                r.optString("heading"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp),
                            )
                        }
                        key(r.optString("id")) {
                            BrokerCard(model, r, list, ranked, open == r.optString("id")) { open = if (open == r.optString("id")) null else r.optString("id") }
                        }
                    }
                    Text(dataWord("freeTitle"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp))
                    Text(dataWord("free"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
                    FredKeyCard(model)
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
    var st by remember { mutableStateOf(model.brokerCall(JSONObject().put("fn", "fredStatus"))) }
    var draft by remember { mutableStateOf("") }
    fun set(key: String) {
        draft = ""
        st = model.brokerCall(JSONObject().put("fn", "fredSetKey").put("key", key))
        scope.launch(Dispatchers.IO) { if (key.isEmpty()) storeDelete(ctx, FRED_ITEM) else storeSet(ctx, FRED_ITEM, key) }
    }
    val has = st.optBoolean("hasKey")
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(dataWord("fred"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Medium)
        Text(st.optString("blurb"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedTextField(
            value = draft, onValueChange = { draft = it }, singleLine = true,
            label = { Text(st.optString("title", w("fredKey"))) },
            placeholder = { Text(if (has) dataWord("fredHave") else st.optString("placeholder")) },
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            modifier = Modifier.fillMaxWidth(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Button(onClick = { draft.trim().takeIf { it.isNotEmpty() }?.let { set(it) } }, enabled = draft.isNotBlank()) { Text(dataWord("save")) }
            if (has) OutlinedButton(onClick = { set("") }) { Text(dataWord("remove")) }
            TextButton(onClick = { runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(st.optString("keyPage")))) } }) { Text(dataWord("fredGet")) }
        }
        Text(dataWord(if (has) "fredSaved" else "fredNone"), style = MaterialTheme.typography.bodySmall)
    }
}

private fun statusColor(state: String, scheme: ColorScheme): Color = when (state) {
    "connected" -> Color(0xFF089981)
    "notSetUp" -> scheme.onSurfaceVariant
    else -> Color(0xFFF23645)
}

/** One broker: on / off, "2. Schwab", its status, help, order arrows, and (expanded) its setup. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BrokerCard(model: ChartModel, r: JSONObject, list: JSONObject, count: Int, expanded: Boolean, toggle: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val id = r.optString("id")
    val title = r.optString("title")
    fun text(k: String) = r.optJSONObject("texts")?.optString(k) ?: ""
    val available = r.optBoolean("available", true)
    val st = r.optJSONObject("status") ?: JSONObject()
    val pos = r.optInt("position", 0)
    var help by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var signingIn by remember { mutableStateOf(r.optBoolean("signingIn")) }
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
    fun blocking(req: JSONObject, done: (JSONObject) -> Unit) {
        busy = true
        scope.launch {
            val v = Ci.io { model.brokerCall(req) }
            busy = false
            done(v)
        }
    }
    fun saved(v: JSONObject) {
        val c = v.optString("credential")
        if (c.isNotEmpty()) {
            runCatching { brokerStoreSet(ctx, id, c) }.onFailure { message = "${dataWord("saveFailed")}: ${it.message}"; return }
        }
        message = v.optString("message", w("connected"))
        reload()
    }

    ElevatedCard(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
        Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
                Switch(r.optBoolean("enabled"), { v ->
                    model.brokerCall(JSONObject().put("fn", "brokerSetEnabled").put("broker", id).put("enabled", v)); reload()
                }, enabled = available && r.optBoolean("switchable"))
                Column(Modifier.weight(1f).padding(start = 8.dp).clickable(enabled = available) { toggle() }) {
                    Text(if (pos > 0) "$pos. $title" else title, fontWeight = FontWeight.Medium)
                    Text(
                        if (available) st.optString("label") else r.optString("unavailableReason"),
                        style = MaterialTheme.typography.bodySmall, color = statusColor(if (available) st.optString("state") else "notSetUp", MaterialTheme.colorScheme),
                    )
                }
                IconButton(onClick = { help = true }) { Icon(Icons.Outlined.Info, contentDescription = text("helpLabel")) }
                if (available && pos > 0) {
                    IconButton(onClick = { model.brokerCall(JSONObject().put("fn", "brokerMove").put("broker", id).put("delta", -1)); reload() }, enabled = pos > 1) {
                        Icon(Icons.Filled.KeyboardArrowUp, contentDescription = dataWord("up"))
                    }
                    IconButton(onClick = { model.brokerCall(JSONObject().put("fn", "brokerMove").put("broker", id).put("delta", 1)); reload() }, enabled = pos in 1 until count) {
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
                            Text(dataWord("untested"), style = MaterialTheme.typography.bodySmall, color = Color(0xFFE08A00))
                            TextButton(onClick = { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(list.optString("issuesUrl")))) }) { Text(dataWord("reportIssues")) }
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
                    val oauth = r.optString("flow") == "oauth1" || r.optString("flow") == "oauth2"
                    // Connected before, the broker ended the sign-in: Reconnect with the keys already saved.
                    if (r.optString("signIn") == "needsReconnect") {
                        Button(enabled = !busy, onClick = {
                            message = dataWord("working")
                            blocking(JSONObject().put("fn", "brokerReconnect").put("broker", id)) { v ->
                                if (v.has("error")) { message = v.optString("error"); return@blocking }
                                v.optString("authorizeUrl").takeIf { it.isNotEmpty() }?.let { u -> runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(u))) } }
                                if (v.optString("finish") == "paste") signingIn = true
                                message = v.optString("prompt")
                            }
                        }) { Text(r.optString("reconnectLabel", w("reconnect"))) }
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(enabled = !busy, onClick = {
                            message = dataWord("working")
                            blocking(JSONObject().put("fn", if (oauth) "brokerBeginOAuth" else "brokerConnect").put("broker", id).put("values", values())) { v ->
                                if (v.has("error")) { message = v.optString("error"); return@blocking }
                                if (!oauth) { saved(v); return@blocking }
                                runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(v.optString("authorizeUrl")))) }
                                signingIn = true
                                message = v.optString("prompt")
                            }
                        }) { Text(r.optString("connectLabel", w("connect"))) }
                        if (st.optString("state") != "notSetUp") {
                            OutlinedButton(enabled = !busy, onClick = {
                                message = dataWord("testing")
                                blocking(JSONObject().put("fn", "brokerTest").put("broker", id)) { v ->
                                    message = if (v.has("error")) v.optString("error") else v.optString("message")
                                    reload()
                                }
                            }) { Text(dataWord("test")) }
                        }
                    }
                    if (signingIn) {
                        OutlinedTextField(code, { code = it }, label = { Text(r.optString("codeLabel", w("signInCode"))) }, singleLine = true, modifier = Modifier.fillMaxWidth())
                        Button(enabled = !busy && code.isNotBlank(), onClick = {
                            blocking(JSONObject().put("fn", "brokerFinishOAuth").put("broker", id).put("code", code)) { v ->
                                if (v.has("error")) { message = v.optString("error"); return@blocking }
                                signingIn = false
                                code = ""
                                saved(v)
                            }
                        }) { Text(dataWord("finish")) }
                    }
                    if (st.optString("state") != "notSetUp") {
                        TextButton(onClick = {
                            val v = model.brokerCall(JSONObject().put("fn", "brokerDisconnect").put("broker", id))
                            if (v.optBoolean("deleteCredential")) brokerStoreDelete(ctx, id)
                            message = ""
                            reload()
                        }, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(text("disconnect")) }
                    }
                    if (message.isNotEmpty()) Text(message, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
    if (help) {
        AlertDialog(
            onDismissRequest = { help = false },
            title = { Text(text("helpTitle")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!available) Text(r.optString("unavailableReason"), color = MaterialTheme.colorScheme.error)
                    val steps = r.optJSONArray("steps") ?: JSONArray()
                    for (i in 0 until steps.length()) Text("${i + 1}. ${steps.getString(i)}")
                    Text(dataWord("helpFooter"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = { TextButton(onClick = { help = false }) { Text(dataWord("close")) } },
            dismissButton = {
                TextButton(onClick = { runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(r.optString("setupUrl")))) } }) { Text(text("devPage")) }
            },
        )
    }
}
