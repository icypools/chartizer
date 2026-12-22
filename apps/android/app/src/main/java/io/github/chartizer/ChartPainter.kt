package io.github.chartizer

import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import org.json.JSONArray
import org.json.JSONObject

/** Paints the core's draw list (session::ops_json) on an Android canvas; one chart point is `scale` pixels. */
object ChartPainter {
    private fun color(a: JSONArray): Int {
        fun c(i: Int) = (a.getDouble(i).coerceIn(0.0, 1.0) * 255 + 0.5).toInt()
        return android.graphics.Color.argb(c(3), c(0), c(1), c(2))
    }

    private fun path(p: JSONArray): Path {
        val path = Path()
        var i = 0
        var open = false
        fun v(k: Int) = p.getDouble(i + k).toFloat()
        while (i < p.length()) {
            when (p.getInt(i)) {
                0 -> { path.moveTo(v(1), v(2)); open = true; i += 3 }
                1 -> { if (open) path.lineTo(v(1), v(2)) else { path.moveTo(v(1), v(2)); open = true }; i += 3 }
                2 -> { path.addRect(v(1), v(2), v(1) + maxOf(0f, v(3)), v(2) + maxOf(0f, v(4)), Path.Direction.CW); i += 5 }
                3 -> { path.addOval(RectF(v(1), v(2), v(1) + v(3), v(2) + v(4)), Path.Direction.CW); i += 5 }
                4 -> { path.close(); open = false; i += 1 }
                else -> i = p.length()
            }
        }
        return path
    }

    /** The core's text style on a paint: `weight` 0 regular to 3 bold, `face` 0 plain, 1 even-width digits, 2 monospaced. */
    private fun style(p: Paint, size: Double, weight: Int, face: Int) {
        p.textSize = size.toFloat()
        p.typeface = Typeface.create(if (face == 2) Typeface.MONOSPACE else Typeface.SANS_SERIF, 400 + 100 * weight, false)
        p.fontFeatureSettings = if (face == 1) "tnum" else null
    }

    /** A text's width and height as `paint` draws it. */
    fun measure(text: String, size: Double, weight: Int, face: Int): DoubleArray {
        val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.LINEAR_TEXT_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
        style(p, size, weight, face)
        return doubleArrayOf(p.measureText(text).toDouble(), p.fontMetrics.let { it.descent - it.ascent }.toDouble())
    }

    fun paint(canvas: android.graphics.Canvas, json: String, scale: Float) {
        val ops = JSONArray(json)
        canvas.save()
        canvas.scale(scale, scale)
        val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
        val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.BUTT }
        val text = Paint(Paint.ANTI_ALIAS_FLAG)
        var clips = 0
        for (k in 0 until ops.length()) {
            val op: JSONObject = ops.getJSONObject(k)
            when (op.getString("k")) {
                "f" -> { fill.shader = null; fill.color = color(op.getJSONArray("c")); canvas.drawPath(path(op.getJSONArray("p")), fill) }
                "s" -> {
                    stroke.color = color(op.getJSONArray("c"))
                    stroke.strokeWidth = op.getDouble("w").toFloat()
                    val d = op.getJSONArray("d")
                    stroke.pathEffect = if (d.length() > 0) DashPathEffect(FloatArray(d.length()) { d.getDouble(it).toFloat() }, 0f) else null
                    canvas.drawPath(path(op.getJSONArray("p")), stroke)
                }
                "g" -> {
                    fill.shader = LinearGradient(0f, op.getDouble("y0").toFloat(), 0f, op.getDouble("y1").toFloat(),
                        color(op.getJSONArray("t")), color(op.getJSONArray("b")), Shader.TileMode.CLAMP)
                    canvas.drawPath(path(op.getJSONArray("p")), fill)
                    fill.shader = null
                }
                "t" -> {
                    text.color = color(op.getJSONArray("c"))
                    style(text, op.getDouble("z"), op.getInt("w"), op.getInt("f"))
                    text.textAlign = if (op.getInt("a") == 1) Paint.Align.CENTER else Paint.Align.LEFT
                    val fm = text.fontMetrics
                    val y = op.getDouble("y").toFloat() - (fm.ascent + fm.descent) / 2
                    canvas.drawText(op.getString("s"), op.getDouble("x").toFloat(), y, text)
                }
                "c" -> {
                    val r = op.getJSONArray("r")
                    canvas.save(); clips++
                    val x = r.getDouble(1).toFloat(); val y = r.getDouble(2).toFloat()
                    canvas.clipRect(x, y, x + r.getDouble(3).toFloat(), y + r.getDouble(4).toFloat())
                }
                "u" -> if (clips > 0) { canvas.restore(); clips-- }
            }
        }
        while (clips-- > 0) canvas.restore()
        canvas.restore()
    }
}
