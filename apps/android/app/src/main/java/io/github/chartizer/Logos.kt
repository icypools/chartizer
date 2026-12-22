package io.github.chartizer

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayOutputStream

// Ticker logos (Logos.swift): which logo a symbol shows is the core's rule (chartizer_core::logo, "logoKind");
// the web ones are fetched, re-checked after a week and kept on disk by the core (chartizer-data logos.rs,
// "logoLookup" / "logoFetch" / "logoStore" / "logoMiss"); this downsamples them to 36 px and draws them.

private fun logoCall(o: JSONObject): JSONObject? = call(o)?.let { runCatching { JSONObject(it) }.getOrNull() }

private object LogoStore {
    val memory = LruCache<String, Bitmap>(600)
    /** The disc behind each logo on light and dark themes, from its pixels (the core's logo.rs `discs`). */
    val discs = HashMap<String, Pair<Color, Color>>()
    val misses = HashSet<String>()
    val kinds = LruCache<String, JSONObject>(2000)
    /** At most 4 downloads at a time. */
    val gate = Semaphore(4)
    /** Bumped per key when a background check replaced that logo, so rows showing it (only those) redraw. */
    val changed = mutableStateMapOf<String, Int>()

    fun kind(symbol: String): JSONObject = kinds.get(symbol) ?: (logoCall(JSONObject().put("fn", "logoKind").put("symbol", symbol)) ?: JSONObject().put("kind", "letter").put("text", symbol.take(1))).also { kinds.put(symbol, it) }

    /** Downsamples to `px` on the long side and re-encodes as PNG. */
    fun downsample(raw: ByteArray, px: Int = 36): ByteArray? {
        // A large source is decoded at a power-of-two fraction that still leaves it 4 × the target or more (a 1024 px
        // logo isn't held whole in memory to make 36 px).
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(raw, 0, raw.size, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= px * 4) sample *= 2
        val src = BitmapFactory.decodeByteArray(raw, 0, raw.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
        val s = px.toFloat() / maxOf(src.width, src.height)
        val small = if (s < 1f) Bitmap.createScaledBitmap(src, maxOf(1, (src.width * s).toInt()), maxOf(1, (src.height * s).toInt()), true) else src
        val png = ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        if (small !== src) src.recycle()
        small.recycle()
        return png
    }

    /** The core fetches (from `start`, the next source when an image doesn't decode) and decides; this downsamples
     *  and hands the image back to keep. */
    fun fetch(key: String, urls: org.json.JSONArray, check: Boolean): Bitmap? {
        var start = 0
        while (start < urls.length()) {
            val r = logoCall(JSONObject().put("fn", "logoFetch").put("key", key).put("urls", urls).put("start", start).put("check", check)) ?: return null
            if (r.has("unchanged") || !r.has("new")) return null
            val i = r.optInt("index", urls.length())
            val raw = Base64.decode(r.getString("new"), Base64.DEFAULT)
            val small = downsample(raw)
            val bmp = small?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
            if (bmp != null) {
                logoCall(JSONObject().put("fn", "logoStore").put("key", key).put("png", Base64.encodeToString(small, Base64.NO_WRAP))
                    .put("hash", r.optString("hash")).put("url", urls.optString(i)))
                return bmp
            }
            start = i + 1
        }
        if (!check) logoCall(JSONObject().put("fn", "logoMiss").put("key", key))
        return null
    }

    suspend fun load(key: String, urls: org.json.JSONArray): Bitmap? {
        memory.get(key)?.let { return it }
        if (key in misses) return null
        val l = Ci.io { logoCall(JSONObject().put("fn", "logoLookup").put("key", key)) } ?: JSONObject()
        val path = l.optString("png").takeIf { !l.isNull("png") && it.isNotEmpty() }
        path?.let { p -> Ci.io { BitmapFactory.decodeFile(p) } }?.let { bmp ->
            memory.put(key, bmp)
            if (l.optBoolean("due")) Ci.io {
                gate.withPermit { fetch(key, urls, check = true) }?.let { fresh -> memory.put(key, fresh); discs.remove(key); changed[key] = (changed[key] ?: 0) + 1 }
            }
            return memory.get(key)
        }
        if (l.optBoolean("miss")) { misses.add(key); return null }
        val bmp = Ci.io { gate.withPermit { fetch(key, urls, check = false) } }
        if (bmp != null) memory.put(key, bmp) else misses.add(key)
        return bmp
    }

    /** Measured once per logo on 24 × 24 pixels. */
    fun disc(key: String, bmp: Bitmap, dark: Boolean): Color {
        val (light, night) = discs.getOrPut(key) {
            val n = 24
            val s = Bitmap.createScaledBitmap(bmp, n, n, true)
            val px = IntArray(n * n)
            s.getPixels(px, 0, n, 0, 0, n, n)
            if (s !== bmp) s.recycle()
            val rgba = ByteArray(n * n * 4) { i -> (px[i / 4] ushr intArrayOf(16, 8, 0, 24)[i % 4]).toByte() }
            val r = logoCall(JSONObject().put("fn", "logoDiscs").put("px", Base64.encodeToString(rgba, Base64.NO_WRAP)))
            fun color(k: String) = r?.optJSONArray(k)?.let { Color(it.getInt(0), it.getInt(1), it.getInt(2), it.getInt(3)) } ?: Color.White
            color("light") to color("dark")
        }
        return if (dark) night else light
    }
}

/** Forgets the logos no source had ("Clear Cache"). */
fun forgetLogoMisses() = LogoStore.misses.clear()

private val ICONS: Map<String, ImageVector> = mapOf(
    "volatility" to Icons.Filled.MonitorHeart, "globe" to Icons.Filled.Public, "oil" to Icons.Filled.WaterDrop,
    "gas" to Icons.Filled.LocalFireDepartment, "grain" to Icons.Filled.Eco, "coffee" to Icons.Filled.Coffee,
    "cocoa" to Icons.Filled.EmojiFoodBeverage, "sugar" to Icons.Filled.ViewInAr, "cotton" to Icons.Filled.Cloud,
    "livestock" to Icons.Filled.Pets, "commodity" to Icons.Filled.Inventory2,
)

/** A symbol's logo on a circle of `size` (formulas: their first two legs overlapped in the same space). */
@Composable
fun TickerLogo(symbol: String, size: Dp = 28.dp, modifier: Modifier = Modifier) {
    val kind = remember(symbol) { LogoStore.kind(symbol) }
    Box(modifier.size(size)) { LogoView(kind, size) }
}

@Composable
private fun LogoView(k: JSONObject, size: Dp) {
    val fontScale = LocalDensity.current.fontScale
    fun sp(d: Dp) = (d.value / fontScale).sp
    when (k.optString("kind")) {
        "pair" -> Box(Modifier.size(size)) {
            Box(Modifier.size(size * 0.68f).clip(CircleShape)) { LogoView(k.optJSONObject("a") ?: JSONObject(), size * 0.68f) }
            Box(Modifier.offset(size * 0.32f, size * 0.32f).size(size * 0.68f).clip(CircleShape).border(1.dp, MaterialTheme.colorScheme.surface, CircleShape)) {
                LogoView(k.optJSONObject("b") ?: JSONObject(), size * 0.68f)
            }
        }
        "remote" -> RemoteLogo(k, size)
        "flag" -> Box(Modifier.size(size).clip(CircleShape).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.12f)), contentAlignment = Alignment.Center) {
            Text(k.optString("text"), fontSize = sp(size * 0.95f), softWrap = false, maxLines = 1)
        }
        "symbol" -> Box(Modifier.size(size).clip(CircleShape).background(hexColor(k.optString("color"))), contentAlignment = Alignment.Center) {
            Icon(ICONS[k.optString("icon")] ?: Icons.Filled.Inventory2, null, tint = Color.White, modifier = Modifier.size(size * 0.55f))
        }
        "metal" -> {
            val t = hexColor(k.optString("color"))
            Box(Modifier.size(size).clip(CircleShape).background(Brush.linearGradient(listOf(t.copy(alpha = 0.75f), t))), contentAlignment = Alignment.Center) {
                Text(k.optString("text"), color = Color.White, fontWeight = FontWeight.Bold, fontSize = sp(size * 0.42f))
            }
        }
        else -> LetterLogo(k.optString("text", "?"), size)
    }
}

@Composable
private fun LetterLogo(letter: String, size: Dp) {
    val fontScale = LocalDensity.current.fontScale
    Box(Modifier.size(size).clip(CircleShape).background(Color.Gray.copy(alpha = 0.45f)), contentAlignment = Alignment.Center) {
        Text(letter.uppercase(), color = Color.White, fontWeight = FontWeight.SemiBold,
            fontSize = (size.value * 0.5f / fontScale).sp)
    }
}

@Composable
private fun RemoteLogo(k: JSONObject, size: Dp) {
    val key = k.optString("key")
    val urls = k.optJSONArray("urls") ?: org.json.JSONArray()
    val changed = remember(key) { derivedStateOf { LogoStore.changed[key] ?: 0 } }.value
    var img by remember(key) { mutableStateOf(LogoStore.memory.get(key)) }
    LaunchedEffect(key, changed) { LogoStore.load(key, urls)?.let { img = it } }
    val bmp = img
    if (bmp == null) { LetterLogo(k.optString("text"), size); return }
    val dark = MaterialTheme.colorScheme.surface.let { (it.red + it.green + it.blue) / 3 < 0.5f }
    val disc = LogoStore.disc(key, bmp, dark)
    Box(Modifier.size(size).clip(CircleShape).background(disc), contentAlignment = Alignment.Center) {
        Image(bmp.asImageBitmap(), null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
    }
}
