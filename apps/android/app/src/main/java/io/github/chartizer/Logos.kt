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
import org.json.JSONObject
import java.io.ByteArrayOutputStream

// Ticker logos: which one a symbol shows, its image file and the disc behind it are the core's (`logo`), which also
// fetches and keeps them; the images it hands over are decoded and scaled down here (`keepLogo`).

/** The images on the screen, by file and turn. */
private val images = LruCache<String, Bitmap>(600)

/** Decodes an image the core fetched, scales it to "px" on its long side and hands it back to keep (nothing: it
 *  doesn't decode), with its pixels at "dots" × "dots" for the discs. */
fun keepLogo(image: JSONObject) {
    val (key, px, n) = Triple("key" to image.text("key"), image.optInt("px"), image.optInt("dots"))
    val raw = Base64.decode(image.text("data"), Base64.DEFAULT)
    // A large source is decoded at a power-of-two fraction that still leaves it 4 × the target or more (a 1024 px
    // logo isn't held whole in memory to make a small one).
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(raw, 0, raw.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= px * 4) sample *= 2
    val src = BitmapFactory.decodeByteArray(raw, 0, raw.size, BitmapFactory.Options().apply { inSampleSize = sample })
    if (src == null) { core("logoKeep", key); return }
    val s = px.toFloat() / maxOf(src.width, src.height)
    val small = if (s < 1f) Bitmap.createScaledBitmap(src, maxOf(1, (src.width * s).toInt()), maxOf(1, (src.height * s).toInt()), true) else src
    val png = ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    val dots = IntArray(n * n).also { Bitmap.createScaledBitmap(small, n, n, true).getPixels(it, 0, n, 0, 0, n, n) }
    val rgba = ByteArray(n * n * 4) { i -> (dots[i / 4] ushr intArrayOf(16, 8, 0, 24)[i % 4]).toByte() }
    core("logoKeep", key, "png" to Base64.encodeToString(png, Base64.NO_WRAP), "px" to Base64.encodeToString(rgba, Base64.NO_WRAP))
}

private val ICONS: Map<String, ImageVector> = mapOf(
    "volatility" to Icons.Filled.MonitorHeart, "globe" to Icons.Filled.Public, "oil" to Icons.Filled.WaterDrop,
    "gas" to Icons.Filled.LocalFireDepartment, "grain" to Icons.Filled.Eco, "coffee" to Icons.Filled.Coffee,
    "cocoa" to Icons.Filled.EmojiFoodBeverage, "sugar" to Icons.Filled.ViewInAr, "cotton" to Icons.Filled.Cloud,
    "livestock" to Icons.Filled.Pets, "commodity" to Icons.Filled.Inventory2,
)

/** A symbol's logo on a circle of `size` (formulas: their first two legs overlapped in the same space). */
@Composable
fun TickerLogo(model: ChartModel, symbol: String, size: Dp = 28.dp, modifier: Modifier = Modifier) {
    // (Asked again when the core has another image for it.)
    val kind = remember(symbol) {
        derivedStateOf {
            core("logo", "symbol" to symbol).also { k -> for (p in listOf(k, k.optJSONObject("a"), k.optJSONObject("b"))) p?.text("key")?.ifEmpty { null }?.let { p.put("turn", model.revision("logo/$it")) } }
        }
    }.value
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
    val file = k.text("png")
    val key = "$file ${k.optInt("turn")}"
    var img by remember(key) { mutableStateOf(images.get(key)) }
    LaunchedEffect(key) { if (img == null && file.isNotEmpty()) img = Ci.io { BitmapFactory.decodeFile(file) }?.also { images.put(key, it) } }
    val bmp = img
    if (bmp == null) { LetterLogo(k.optString("text"), size); return }
    val dark = MaterialTheme.colorScheme.surface.let { (it.red + it.green + it.blue) / 3 < 0.5f }
    val disc = k.optJSONArray(if (dark) "dark" else "light")?.let { Color(it.getInt(0), it.getInt(1), it.getInt(2), it.getInt(3)) } ?: Color.White
    Box(Modifier.size(size).clip(CircleShape).background(disc), contentAlignment = Alignment.Center) {
        Image(bmp.asImageBitmap(), null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
    }
}
