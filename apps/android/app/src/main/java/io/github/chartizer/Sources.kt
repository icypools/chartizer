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
import kotlinx.coroutines.launch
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
// start and handed to the core in memory, and what the core changes is written back (keepSecrets). Never in
// settings files, the sync folder, logs or MCP. Sign-ins open the broker's page in the browser (an ACTION_VIEW intent);
// no web view.
// Debug hook: popup=data-sources (with tab=settings). With demo on, the store is neither read nor written;
// fake_ended=<broker id> with demo shows a sign-in the broker ended.

/** Opens the Data sources dialog (the Settings entry, or the debug hook). */
val dataSourcesOpen = mutableStateOf(false)

private const val BROKER_STORE_ALIAS = "chartizer.brokers"
private const val BROKER_STORE_PREFS = "chartizer_brokers"

/** Secrets the core changed, into the store; it is told of one that couldn't be kept. */
fun keepSecrets(ctx: Context, secrets: List<JSONObject>) {
    for (s in secrets) runCatching { storeSet(ctx, s.text("account"), if (s.isNull("secret")) null else s.optString("secret")) }
        .onFailure { core("secretFailed", "account" to s.text("account"), "reason" to (it.message ?: "")) }
}

/** Opens a page in the browser; false when nothing can. */
private fun openPage(ctx: Context, url: String) = runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }.isSuccess

/** One step of connecting a broker (the core's `brokerDo`), and what it leaves to the app: a page to open in the browser, or
 *  the broker's `form` to show. */
private fun brokerDo(model: ChartModel, ctx: Context, act: String, broker: String, vararg args: Pair<String, Any?>, form: () -> Unit) {
    model.runs {
        val r = Ci.io { core("brokerDo", "act" to act, "broker" to broker, *args) }
        if (r.optBoolean("form")) form()
        if (r.has("open") && !openPage(ctx, r.text("open"))) core("brokerDo", "act" to "noPage", "broker" to broker)
    }
}

/** The field for what the broker's page gives back, with Finish. */
@Composable
private fun BrokerCode(model: ChartModel, broker: String, label: String, busy: Boolean) {
    val ctx = LocalContext.current
    var code by remember(broker) { mutableStateOf("") }
    OutlinedTextField(code, { code = it }, label = { Text(label) }, singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false), modifier = Modifier.fillMaxWidth())
    Button(enabled = !busy, onClick = { brokerDo(model, ctx, "finish", broker, "code" to code) {} }) { Text(w("data.finish")) }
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

/** At start: the stored secrets into the core. */
@Composable
fun DataSourcesEffect(model: ChartModel, popup: String?, demo: Boolean, fakeEnded: String?) {
    val ctx = LocalContext.current
    LaunchedEffect(Unit) {
        if (demo) core("brokerLoad", "fakeEnded" to fakeEnded)
        else Ci.io {
            val stored = JSONObject()
            for (a in core("brokerStores").optJSONArray("accounts").strings()) storeGet(ctx, a)?.let { stored.put(a, it) }
            core("brokerLoad", "stored" to stored)
        }
        if (popup == "data-sources" || popup == "cache") dataSourcesOpen.value = true
    }
    // Drawn here (always composed) rather than in the Settings list, whose rows exist only while scrolled into view.
    if (dataSourcesOpen.value) DataSourcesDialog(model, atEnd = popup == "cache") { dataSourcesOpen.value = false }
}

/** "Reconnect <broker>" over the top of the chart while a broker has ended a sign-in (closed: until its next end).
 *  Reconnect opens the broker's page in the browser, then one paste field (E*TRADE's code, Schwab's address), or the
 *  Data sources dialog for a new key. */
@Composable
fun ReconnectBar(model: ChartModel, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    val cur = model.brokerPrompt ?: return
    val id = cur.text("broker")
    val busy = cur.optBoolean("busy")
    ElevatedCard(modifier.padding(horizontal = 12.dp, vertical = 8.dp).widthIn(max = 520.dp)) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                Text(cur.text("text"), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { core("brokerDismissPrompt", "broker" to id) }) { Text(w("close")) }
            }
            cur.text("button").ifEmpty { null }?.let {
                Button(enabled = !busy, onClick = { brokerDo(model, ctx, "reconnect", id) { dataSourcesOpen.value = true } }) { Text(it) }
            }
            cur.text("code").ifEmpty { null }?.let { BrokerCode(model, id, it, busy) }
        }
    }
}

/** The Settings tab's way in: one row that opens the dialog (drawn by DataSourcesEffect). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DataSourcesEntry(title: String) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(w("data.entry")) },
        modifier = Modifier.clickable { dataSourcesOpen.value = true },
    )
}

/** The cache (financials, chart events, SEC filings, market lists): its size, Clear cache and what it is. Settings,
 *  layouts and watchlists aren't in it. */
@Composable
private fun CacheEntry() {
    fun status() = core("cacheStatus").text("text")
    var text by remember { mutableStateOf(status()) }
    ListItem(
        headlineContent = { Text(w("data.cached")) },
        supportingContent = { Text(text) },
        trailingContent = {
            TextButton(onClick = { core("cacheClear"); text = status() }) { Text(w("data.clearCache")) }
        },
    )
    Text(w("data.cacheFooter"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
}

/** Damaged copies of the user's files kept aside in the app's folder (chartizer_core::userfile: only the newest per
 *  file, gone after 30 days): a line while any is left, and Remove after a confirmation. "Clear Cache" doesn't touch
 *  them. */
@Composable
private fun DamagedFilesEntry() {
    var aside by remember { mutableStateOf(core("userFilesAside")) }
    var confirm by remember { mutableStateOf(false) }
    if (aside.optString("text").isEmpty()) return
    ListItem(
        headlineContent = { Text(aside.optString("text")) },
        trailingContent = { TextButton(onClick = { confirm = true }) { Text(w("data.asideRemove")) } },
    )
    if (confirm) ConfirmDialog(aside.optJSONObject("ask") ?: JSONObject(), { confirm = false }) { aside = core("userFilesAsideRemove") }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DataSourcesDialog(model: ChartModel, atEnd: Boolean, onDismiss: () -> Unit) {
    val list = remember(model.revision("sources")) { core("brokerList") }
    var open by remember { mutableStateOf<String?>(null) }
    val scroll = rememberScrollState()
    if (atEnd) LaunchedEffect(scroll.maxValue) { if (scroll.maxValue < Int.MAX_VALUE) scroll.scrollTo(scroll.maxValue) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(w("data.title"), style = MaterialTheme.typography.headlineSmall, modifier = Modifier.weight(1f))
                    TextButton(onClick = { core("brokerResetOrder") }) { Text(w("resetOrder")) }
                    TextButton(onClick = onDismiss) { Text(w("done")) }
                }
                Column(Modifier.weight(1f).verticalScroll(scroll).padding(bottom = 24.dp)) {
                    Text(
                        w("data.footer"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                    for (r in list.optJSONArray("sources").objects()) {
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
                    Text(w("data.freeTitle"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp))
                    Text(w("data.free"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
                    FredKeyCard()
                    Text(w("data.cache"), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 2.dp))
                    CacheEntry()
                    DamagedFilesEntry()
                }
            }
        }
    }
}

/** FRED: the API key (masked, never shown again once saved), Remove, and FRED's page for a free key. */
@Composable
private fun FredKeyCard() {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var st by remember { mutableStateOf(core("fredStatus")) }
    var draft by remember { mutableStateOf("") }
    /** (null: forgotten.) */
    fun set(key: String?) {
        draft = ""
        scope.launch { st = Ci.io { core("fredSetKey", "key" to (key ?: JSONObject.NULL)) } }
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(w("data.fred"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Medium)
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
            Button(onClick = { set(draft) }) { Text(w("save")) }
            if (st.optBoolean("hasKey")) OutlinedButton(onClick = { set(null) }) { Text(w("remove")) }
            TextButton(onClick = { openPage(ctx, st.optString("keyPage")) }) { Text(w("data.fredGet")) }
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
    val id = r.optString("id")
    fun text(k: String) = r.optJSONObject("texts")?.optString(k) ?: ""
    val available = r.optBoolean("available")
    val st = r.optJSONObject("status") ?: JSONObject()
    var help by remember { mutableStateOf(false) }
    // Where connecting it stands moves on by itself, under what was typed here.
    val step = remember(r.toString(), model.revision("broker/$id")) { core("brokerStep", "broker" to id) }
    val typed = remember { mutableStateMapOf<String, String>() }

    ElevatedCard(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp)) {
        Column(Modifier.padding(horizontal = 8.dp, vertical = 6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // Off and disabled until the broker is connected (Connect / Sign in below switches it on).
                Switch(r.optBoolean("enabled"), { core("brokerSetEnabled", "broker" to id, "enabled" to it) }, enabled = r.optBoolean("switchable"))
                Column(Modifier.weight(1f).padding(start = 8.dp).clickable(enabled = available) { toggle() }) {
                    Text(r.optString("name"), fontWeight = FontWeight.Medium)
                    Text(
                        st.optString("label"),
                        style = MaterialTheme.typography.bodySmall, color = statusColor(st.optString("tone"), MaterialTheme.colorScheme),
                    )
                }
                IconButton(onClick = { help = true }) { Icon(Icons.Outlined.Info, contentDescription = text("helpLabel")) }
                if (!r.isNull("position")) {
                    IconButton(onClick = { core("brokerMove", "broker" to id, "delta" to -1) }, enabled = r.optBoolean("canUp")) {
                        Icon(Icons.Filled.KeyboardArrowUp, contentDescription = w("data.up"))
                    }
                    IconButton(onClick = { core("brokerMove", "broker" to id, "delta" to 1) }, enabled = r.optBoolean("canDown")) {
                        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = w("data.down"))
                    }
                }
            }
            Column(Modifier.padding(horizontal = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (expanded && available) {
                    Text(r.optString("blurb"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(text("serves"), style = MaterialTheme.typography.labelSmall)
                    if (!r.optBoolean("testedLive")) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(w("data.untested"), style = MaterialTheme.typography.bodySmall, color = warnColor)
                            TextButton(onClick = { openPage(ctx, list.optString("issuesUrl")) }) { Text(w("data.reportIssues")) }
                        }
                    }
                    for (f in r.optJSONArray("fields").objects()) {
                        val k = f.text("key")
                        if (f.text("kind") == "toggle") Row(verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(typed[k] == "1", { typed[k] = if (it) "1" else "" })
                            Text(f.text("label"), style = MaterialTheme.typography.bodyMedium)
                        } else {
                            // (Masked, and never filled back in: the core gets only what the Keystore decrypts.)
                            val secret = f.text("kind") == "secret"
                            OutlinedTextField(
                                typed[k] ?: "", { typed[k] = it }, label = { Text(f.text("label")) }, placeholder = { Text(f.text("placeholder")) }, singleLine = true,
                                visualTransformation = if (secret) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
                                keyboardOptions = KeyboardOptions(keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text, autoCorrectEnabled = false),
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
                // Folded, only Reconnect shows: the broker ended the sign-in, the keys are saved.
                for (b in step.optJSONArray("buttons").objects().filter { expanded || it.text("id") == "reconnect" }) {
                    val act = { brokerDo(model, ctx, b.text("id"), id, "values" to JSONObject(typed as Map<*, *>)) { if (!expanded) toggle() } }
                    val enabled = !step.optBoolean("busy")
                    when (b.text("look")) {
                        "main" -> Button(act, enabled = enabled) { Text(b.text("label")) }
                        "danger" -> TextButton(act, enabled = enabled, colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error)) { Text(b.text("label")) }
                        else -> OutlinedButton(act, enabled = enabled) { Text(b.text("label")) }
                    }
                }
                step.text("code").ifEmpty { null }?.let { BrokerCode(model, id, it, step.optBoolean("busy")) }
                step.text("message").ifEmpty { null }?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
            }
        }
    }
    if (help) {
        AlertDialog(
            onDismissRequest = { help = false },
            title = { Text(text("helpTitle")) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!available) Text(st.optString("label"), color = MaterialTheme.colorScheme.error)
                    for (step in r.optJSONArray("steps").strings()) Text(step)
                    Text(w("data.helpFooter"), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            confirmButton = { TextButton(onClick = { help = false }) { Text(w("close")) } },
            dismissButton = {
                TextButton(onClick = { openPage(ctx, r.optString("setupUrl")) }) { Text(text("devPage")) }
            },
        )
    }
}
